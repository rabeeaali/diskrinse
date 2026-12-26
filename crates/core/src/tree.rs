//! The disk map: a size tree of a folder, kept in memory so the UI can drill
//! in and out without touching the disk again.

use crate::fsx::{self, Ctx};
use rayon::prelude::*;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

/// Files below this are pooled into their folder's "small files" node.
const FILE_MIN: u64 = 4 << 20;
/// Folders below this are pooled too; the map could not draw them anyway.
const DIR_MIN: u64 = 1 << 20;

/// Folder names that usually hold regenerable data. The map hatches them.
const JUNK_NAMES: &[&str] = &[
    "node_modules",
    "DerivedData",
    "Caches",
    "Cache",
    "Logs",
    ".npm",
    ".gradle",
    ".Trash",
    "Pods",
    "iOS DeviceSupport",
    "CoreSimulator",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Dir,
    File,
    Package,
    /// Everything in a folder too small to show on its own.
    Rest,
}

#[derive(Debug, Clone)]
pub struct Node {
    pub name: String,
    pub size: u64,
    pub files: u64,
    pub kind: Kind,
    pub children: Vec<Node>,
}

pub struct Tree {
    pub root_path: PathBuf,
    pub root: Node,
}

pub fn scan(root: &Path, ctx: &Ctx) -> Tree {
    let dev = std::fs::symlink_metadata(root).map(|m| std::os::unix::fs::MetadataExt::dev(&m)).unwrap_or(0);
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.to_string_lossy().into_owned());
    Tree { root_path: root.to_path_buf(), root: build(root, name, dev, ctx) }
}

fn build(dir: &Path, name: String, dev: u64, ctx: &Ctx) -> Node {
    let mut node = Node { name, size: 0, files: 0, kind: Kind::Dir, children: Vec::new() };
    if ctx.cancelled() {
        return node;
    }
    let Ok(kids) = fsx::children(dir) else { return node };
    ctx.note(dir);

    let mut rest = Node { name: String::new(), size: 0, files: 0, kind: Kind::Rest, children: Vec::new() };
    let mut subdirs = Vec::new();
    let mut own_bytes = 0;
    for kid in kids {
        if kid.is_dir() {
            if std::os::unix::fs::MetadataExt::dev(&kid.md) == dev {
                subdirs.push(kid);
            }
            continue;
        }
        let size = if ctx.first_sight(&kid.md) { fsx::allocated(&kid.md) } else { 0 };
        own_bytes += size;
        node.files += 1;
        if size >= FILE_MIN {
            node.children.push(Node { name: kid.name, size, files: 1, kind: Kind::File, children: Vec::new() });
        } else {
            rest.size += size;
            rest.files += 1;
        }
    }
    ctx.files.fetch_add(node.files, Relaxed);
    ctx.bytes.fetch_add(own_bytes, Relaxed);
    node.size = own_bytes;

    let built: Vec<Node> = subdirs
        .into_par_iter()
        .map(|kid| {
            if fsx::is_package(&kid.name) {
                Node {
                    size: fsx::dir_size(&kid.path, ctx),
                    name: kid.name,
                    files: 1,
                    kind: Kind::Package,
                    children: Vec::new(),
                }
            } else {
                let mut sub = build(&kid.path, kid.name, dev, ctx);
                sub.size += fsx::allocated(&kid.md);
                sub
            }
        })
        .collect();

    for sub in built {
        node.size += sub.size;
        node.files += sub.files;
        if sub.size >= DIR_MIN {
            node.children.push(sub);
        } else {
            rest.size += sub.size;
            rest.files += sub.files;
        }
    }
    if rest.files > 0 {
        node.children.push(rest);
    }
    node.children.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
    node
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub files: u64,
    /// "dir" | "file" | "package" | "rest"
    pub kind: &'static str,
    pub junk: bool,
    pub children: Vec<View>,
}

impl Tree {
    fn find(&self, rel: &[String]) -> Option<&Node> {
        let mut node = &self.root;
        for name in rel {
            node = node.children.iter().find(|c| c.kind != Kind::Rest && &c.name == name)?;
        }
        Some(node)
    }

    /// What the map draws for the folder at `rel`: its biggest children, and
    /// theirs, with the long tail folded into one "rest" tile per level.
    pub fn view(&self, rel: &[String], breadth: usize, inner_breadth: usize) -> Option<View> {
        let node = self.find(rel)?;
        let mut path = self.root_path.clone();
        path.extend(rel);
        Some(to_view(node, &path, &[breadth, inner_breadth]))
    }

    /// Drop a node after it was deleted, fixing the sizes above it.
    pub fn forget(&mut self, rel: &[String]) -> Option<u64> {
        let (last, parents) = rel.split_last()?;
        fn go(node: &mut Node, parents: &[String], last: &str) -> Option<(u64, u64)> {
            let removed = match parents.split_first() {
                Some((next, deeper)) => {
                    let child = node.children.iter_mut().find(|c| c.kind != Kind::Rest && &c.name == next)?;
                    go(child, deeper, last)?
                }
                None => {
                    let at = node.children.iter().position(|c| c.kind != Kind::Rest && c.name == last)?;
                    let gone = node.children.remove(at);
                    (gone.size, gone.files)
                }
            };
            node.size = node.size.saturating_sub(removed.0);
            node.files = node.files.saturating_sub(removed.1);
            node.children.sort_by_key(|c| std::cmp::Reverse(c.size));
            Some(removed)
        }
        go(&mut self.root, parents, last).map(|(size, _)| size)
    }
}

fn to_view(node: &Node, path: &Path, breadth: &[usize]) -> View {
    let mut view = View {
        name: node.name.clone(),
        path: path.to_string_lossy().into_owned(),
        size: node.size,
        files: node.files,
        kind: match node.kind {
            Kind::Dir => "dir",
            Kind::File => "file",
            Kind::Package => "package",
            Kind::Rest => "rest",
        },
        junk: node.kind == Kind::Dir && JUNK_NAMES.contains(&node.name.as_str()),
        children: Vec::new(),
    };
    let Some((&limit, deeper)) = breadth.split_first() else {
        return view;
    };
    if limit == 0 {
        return view;
    }

    let mut rest = View {
        name: String::new(),
        path: view.path.clone(),
        size: 0,
        files: 0,
        kind: "rest",
        junk: false,
        children: Vec::new(),
    };
    for child in &node.children {
        if child.kind == Kind::Rest || view.children.len() >= limit {
            rest.size += child.size;
            rest.files += child.files;
        } else {
            view.children.push(to_view(child, &path.join(&child.name), deeper));
        }
    }
    if rest.size > 0 {
        view.children.push(rest);
    }
    view
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io::Write;

    fn write(path: &Path, kb: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        File::create(path).unwrap().write_all(&vec![5; kb * 1024]).unwrap();
    }

    fn sample() -> (tempfile::TempDir, Tree) {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap().join("home");
        write(&root.join("Movies/film.mkv"), 6 * 1024);
        write(&root.join("Movies/notes.txt"), 4);
        write(&root.join("code/app/node_modules/dep/index.js"), 2 * 1024);
        write(&root.join("code/app/src/main.rs"), 8);
        write(&root.join("VMs/Linux.utm/disk.img"), 3 * 1024);
        write(&root.join("tiny/a.txt"), 1);
        let tree = scan(&root, &Ctx::new());
        (tmp, tree)
    }

    fn names(view: &View) -> Vec<&str> {
        view.children.iter().map(|c| c.name.as_str()).collect()
    }

    #[test]
    fn sizes_add_up_and_small_things_are_pooled() {
        let (_tmp, tree) = sample();
        let top = tree.view(&[], 40, 12).unwrap();

        assert_eq!(names(&top), ["Movies", "VMs", "code", ""]);
        let child_sum: u64 = top.children.iter().map(|c| c.size).sum();
        assert!(top.size >= child_sum && top.size - child_sum < 64 * 1024, "{} vs {child_sum}", top.size);
        assert_eq!(top.files, 6);

        let movies = &top.children[0];
        assert_eq!(names(movies), ["film.mkv", ""]);
        assert_eq!((movies.children[0].kind, movies.children[1].kind), ("file", "rest"));

        let vms = &top.children[1];
        assert_eq!((vms.children[0].name.as_str(), vms.children[0].kind), ("Linux.utm", "package"));
        assert!(vms.children[0].children.is_empty(), "packages are opaque");
    }

    #[test]
    fn drills_down_and_marks_regenerable_folders() {
        let (_tmp, tree) = sample();
        let app = tree.view(&["code".into(), "app".into()], 40, 12).unwrap();
        assert!(app.path.ends_with("home/code/app"));
        let modules = &app.children[0];
        assert_eq!(modules.name, "node_modules");
        assert!(modules.junk);
        assert!(tree.view(&["nope".into()], 40, 12).is_none());
    }

    #[test]
    fn breadth_limit_folds_the_tail() {
        let (_tmp, tree) = sample();
        let top = tree.view(&[], 1, 0).unwrap();
        assert_eq!(names(&top), ["Movies", ""]);
        assert!(top.children[1].size > 5 * 1024 * 1024);
        assert!(top.children[0].children.is_empty());
    }

    #[test]
    fn forgetting_a_node_shrinks_its_ancestors() {
        let (_tmp, mut tree) = sample();
        let before = tree.root.size;
        let gone = tree.forget(&["code".into(), "app".into(), "node_modules".into()]).unwrap();
        assert!(gone >= 2 * 1024 * 1024);
        assert_eq!(tree.root.size, before - gone);
        let app = tree.view(&["code".into(), "app".into()], 40, 12);
        assert!(app.is_none_or(|v| v.children.iter().all(|c| c.name != "node_modules")));
        assert!(tree.forget(&["code".into(), "missing".into()]).is_none());
    }
}

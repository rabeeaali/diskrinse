//! Byte-identical files.
//!
//! Three passes, each cheaper than the next and each only on what the
//! previous one could not tell apart: same length → same first 64 KiB →
//! same BLAKE3 of the whole file.

use crate::fsx::{self, Ctx};
use crate::kinds;
use rayon::prelude::*;
use serde::Serialize;
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Mutex;

const HEAD: usize = 64 * 1024;
const KEEP_GROUPS: usize = 400;
const SKIP_DIRS: &[&str] = &["node_modules", "Pods", "DerivedData", "Library"];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DupFile {
    pub path: String,
    pub name: String,
    pub modified: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DupGroup {
    pub id: String,
    /// Size of one copy.
    pub size: u64,
    /// Space recovered by keeping a single copy.
    pub wasted: u64,
    pub kind: &'static str,
    pub files: Vec<DupFile>,
}

struct Candidate {
    path: PathBuf,
    len: u64,
    allocated: u64,
    modified: i64,
}

/// `stage` is told which pass is running: "listing", "comparing", "verifying".
pub fn scan(root: &Path, min_size: u64, ctx: &Ctx, stage: &(dyn Fn(&'static str) + Sync)) -> Vec<DupGroup> {
    stage("listing");
    let Ok(md) = std::fs::symlink_metadata(root) else {
        return Vec::new();
    };
    let listed = Mutex::new(Vec::new());
    collect(root, md.dev(), min_size, ctx, &listed);
    let listed = listed.into_inner().unwrap_or_default();

    stage("comparing");
    let by_len = group_by(listed, |c| Some(c.len));
    let by_head =
        by_len.into_par_iter().flat_map(|group| group_by(group, |c| head_hash(&c.path, ctx))).collect::<Vec<_>>();

    stage("verifying");
    let mut groups: Vec<DupGroup> = by_head
        .into_par_iter()
        .flat_map(|group| {
            // A file no bigger than the head was already compared in full.
            if group[0].len <= HEAD as u64 {
                return vec![group];
            }
            group_by(group, |c| full_hash(&c.path, ctx))
        })
        .filter_map(to_group)
        .collect();

    groups.sort_by(|a, b| b.wasted.cmp(&a.wasted).then_with(|| a.id.cmp(&b.id)));
    groups.truncate(KEEP_GROUPS);
    groups
}

fn collect(dir: &Path, dev: u64, min: u64, ctx: &Ctx, out: &Mutex<Vec<Candidate>>) {
    if ctx.cancelled() {
        return;
    }
    let Ok(kids) = fsx::children(dir) else { return };
    ctx.note(dir);

    let mut mine = Vec::new();
    let mut descend = Vec::new();
    for kid in kids {
        if kid.is_dir() {
            let skip = kid.md.dev() != dev
                || kid.name.starts_with('.')
                || SKIP_DIRS.contains(&kid.name.as_str())
                || fsx::is_package(&kid.name);
            if !skip {
                descend.push(kid.path);
            }
        } else if kid.md.is_file()
            && kid.md.len() >= min
            && !fsx::is_dataless(&kid.md)
            // Hard links share their blocks; removing one frees nothing.
            && ctx.first_sight(&kid.md)
        {
            mine.push(Candidate {
                len: kid.md.len(),
                allocated: fsx::allocated(&kid.md),
                modified: kid.md.mtime(),
                path: kid.path,
            });
        }
    }
    if !mine.is_empty() {
        if let Ok(mut all) = out.lock() {
            all.extend(mine);
        }
    }
    descend.par_iter().for_each(|d| collect(d, dev, min, ctx, out));
}

/// Split into groups sharing a key, dropping singletons and unreadable files.
fn group_by<K: std::hash::Hash + Eq + Send>(
    items: Vec<Candidate>,
    key: impl Fn(&Candidate) -> Option<K> + Sync,
) -> Vec<Vec<Candidate>> {
    let keyed: Vec<(K, Candidate)> = items.into_par_iter().filter_map(|c| key(&c).map(|k| (k, c))).collect();
    let mut map: HashMap<K, Vec<Candidate>> = HashMap::new();
    for (k, c) in keyed {
        map.entry(k).or_default().push(c);
    }
    map.into_values().filter(|g| g.len() > 1).collect()
}

fn head_hash(path: &Path, ctx: &Ctx) -> Option<[u8; 32]> {
    if ctx.cancelled() {
        return None;
    }
    let mut buf = vec![0u8; HEAD];
    let mut file = File::open(path).ok()?;
    let mut filled = 0;
    while filled < HEAD {
        match file.read(&mut buf[filled..]).ok()? {
            0 => break,
            n => filled += n,
        }
    }
    ctx.files.fetch_add(1, Relaxed);
    Some(*blake3::hash(&buf[..filled]).as_bytes())
}

fn full_hash(path: &Path, ctx: &Ctx) -> Option<[u8; 32]> {
    let mut file = File::open(path).ok()?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if ctx.cancelled() {
            return None;
        }
        match file.read(&mut buf).ok()? {
            0 => break,
            n => {
                hasher.update(&buf[..n]);
                ctx.bytes.fetch_add(n as u64, Relaxed);
            }
        }
    }
    Some(*hasher.finalize().as_bytes())
}

fn to_group(mut files: Vec<Candidate>) -> Option<DupGroup> {
    if files.len() < 2 {
        return None;
    }
    // Oldest first: the original tends to be the one worth keeping.
    files.sort_by(|a, b| a.modified.cmp(&b.modified).then_with(|| a.path.cmp(&b.path)));
    let size = files[0].allocated.max(files[0].len);
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Some(DupGroup {
        id: blake3::hash(files[0].path.to_string_lossy().as_bytes()).to_hex()[..16].to_string(),
        size,
        wasted: size * (files.len() as u64 - 1),
        kind: kinds::of(&name(&files[0].path)),
        files: files
            .iter()
            .map(|c| DupFile { path: c.path.to_string_lossy().into_owned(), name: name(&c.path), modified: c.modified })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;

    fn write(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        File::create(path).unwrap().write_all(bytes).unwrap();
    }

    #[test]
    fn groups_identical_files_only() {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let video = vec![9u8; 300 * 1024];
        let mut tail_differs = video.clone();
        *tail_differs.last_mut().unwrap() = 0;
        let mut head_differs = video.clone();
        head_differs[0] = 0;

        write(&root.join("Movies/trip.mov"), &video);
        write(&root.join("Downloads/trip copy.mov"), &video);
        write(&root.join("Desktop/trip (1).mov"), &video);
        write(&root.join("Movies/same-size-other-tail.mov"), &tail_differs);
        write(&root.join("Movies/same-size-other-head.mov"), &head_differs);
        write(&root.join("Documents/small-a.txt"), b"tiny");
        write(&root.join("Documents/small-b.txt"), b"tiny");
        write(&root.join("code/node_modules/a/trip.mov"), &video);
        write(&root.join("Library/x/trip.mov"), &video);
        fs::hard_link(root.join("Movies/trip.mov"), root.join("Movies/hardlink.mov")).unwrap();

        let groups = scan(&root, 100 * 1024, &Ctx::new(), &|_| {});
        assert_eq!(groups.len(), 1, "{groups:#?}");
        let group = &groups[0];
        assert_eq!(group.files.len(), 3);
        assert_eq!(group.wasted, group.size * 2);
        assert_eq!(group.kind, "video");
        assert!(group.files.iter().all(|f| f.name.contains("trip") || f.name.contains("hardlink")));
        assert!(group.files.iter().all(|f| !f.path.contains("node_modules") && !f.path.contains("Library")));
    }
}

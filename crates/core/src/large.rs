//! The biggest single files (and file-like packages) in the home folder.

use crate::fsx::{self, Ctx};
use crate::kinds;
use rayon::prelude::*;
use serde::Serialize;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Mutex;

/// Not searched: already covered by the junk scan, managed by another view,
/// or off limits to deletion anyway (see `safety::VAULT`).
const SKIP: &[&str] = &[
    ".Trash",
    ".ssh",
    ".gnupg",
    "Library/Caches",
    "Library/Developer/CoreSimulator",
    "Library/Developer/Xcode/DerivedData",
    "Library/Application Support/MobileSync",
    "Library/Mobile Documents",
    "Library/CloudStorage",
    "Library/Mail",
    "Library/Messages",
    "Library/Keychains",
    "Library/Safari",
];

const KEEP_TOP: usize = 1500;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BigFile {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub modified: i64,
    pub accessed: i64,
    pub kind: &'static str,
    /// A folder Finder shows as one file (VM bundle, photo library…).
    pub package: bool,
}

pub fn scan(home: &Path, min_size: u64, ctx: &Ctx) -> Vec<BigFile> {
    let Ok(md) = std::fs::symlink_metadata(home) else {
        return Vec::new();
    };
    let out = Mutex::new(Vec::new());
    walk(home, home, md.dev(), min_size, ctx, &out);
    let mut files = out.into_inner().unwrap_or_default();
    files.sort_by(|a: &BigFile, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    files.truncate(KEEP_TOP);
    files
}

fn walk(dir: &Path, home: &Path, dev: u64, min: u64, ctx: &Ctx, out: &Mutex<Vec<BigFile>>) {
    if ctx.cancelled() {
        return;
    }
    let Ok(kids) = fsx::children(dir) else { return };
    ctx.note(dir);
    ctx.files.fetch_add(kids.len() as u64, Relaxed);

    let mut hits = Vec::new();
    let mut descend = Vec::new();
    let mut packages = Vec::new();
    for kid in &kids {
        if kid.is_dir() {
            if kid.md.dev() != dev || kid.name == "node_modules" || kid.name == ".git" {
                continue;
            }
            if fsx::is_package(&kid.name) {
                // Apps belong to the uninstaller; other packages count as files.
                if fsx::extension(&kid.name).as_deref() != Some("app") {
                    packages.push(kid);
                }
            } else if !skipped(&kid.path, home) {
                descend.push(kid);
            }
        } else if kid.md.is_file() {
            let size = fsx::allocated(&kid.md);
            if size >= min && ctx.first_sight(&kid.md) {
                hits.push(big(kid, size, false));
            }
        }
    }

    hits.extend(
        packages
            .par_iter()
            .filter_map(|kid| {
                let size = fsx::dir_size(&kid.path, ctx);
                (size >= min).then(|| big(kid, size, true))
            })
            .collect::<Vec<_>>(),
    );

    if !hits.is_empty() {
        if let Ok(mut all) = out.lock() {
            all.extend(hits);
        }
    }
    descend.par_iter().for_each(|kid| walk(&kid.path, home, dev, min, ctx, out));
}

fn skipped(path: &Path, home: &Path) -> bool {
    path.strip_prefix(home).is_ok_and(|rel| SKIP.iter().any(|s| rel == Path::new(s)))
}

fn big(kid: &fsx::Child, size: u64, package: bool) -> BigFile {
    BigFile {
        path: kid.path.to_string_lossy().into_owned(),
        name: kid.name.clone(),
        size,
        modified: kid.md.mtime(),
        accessed: kid.md.atime(),
        kind: kinds::of(&kid.name),
        package,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io::Write;

    fn write(path: &Path, kb: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        File::create(path).unwrap().write_all(&vec![3; kb * 1024]).unwrap();
    }

    #[test]
    fn lists_big_files_and_packages_but_not_junk_or_vaults() {
        let tmp = tempfile::tempdir().unwrap();
        let home = fs::canonicalize(tmp.path()).unwrap();
        write(&home.join("Movies/holiday.mov"), 900);
        write(&home.join("Movies/clip.mov"), 40);
        write(&home.join("VMs/Linux.utm/Data/disk.qcow2"), 700);
        write(&home.join("Library/Caches/app/huge.cache"), 900);
        write(&home.join("Library/Mobile Documents/com~apple~CloudDocs/huge.zip"), 900);
        write(&home.join("code/app/node_modules/pkg/huge.node"), 900);
        write(&home.join("Applications/Editor.app/Contents/MacOS/Editor"), 900);

        let found = scan(&home, 500 * 1024, &Ctx::new());
        let names: Vec<_> = found.iter().map(|f| (f.name.as_str(), f.kind, f.package)).collect();
        assert_eq!(names, [("holiday.mov", "video", false), ("Linux.utm", "vm", true)]);
    }
}

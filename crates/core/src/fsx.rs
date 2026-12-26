//! Filesystem primitives shared by every scanner.

use rayon::prelude::*;
use std::collections::HashSet;
use std::fs::{self, Metadata};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;

/// Shared state of one scan: cancellation, live counters for the progress
/// ticker, and the set of hard-linked inodes already counted.
#[derive(Default)]
pub struct Ctx {
    cancel: AtomicBool,
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    current: Mutex<String>,
    seen: Mutex<HashSet<(u64, u64)>>,
}

impl Ctx {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Relaxed)
    }

    /// Record the directory being read. Best effort: skipped under contention
    /// so the walkers never wait on the progress display.
    pub fn note(&self, path: &Path) {
        if let Ok(mut cur) = self.current.try_lock() {
            cur.clear();
            cur.push_str(&path.to_string_lossy());
        }
    }

    pub fn current(&self) -> String {
        self.current.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// False when this file is a hard link to an inode that was already
    /// counted, so its blocks are not added twice.
    pub fn first_sight(&self, md: &Metadata) -> bool {
        if md.nlink() <= 1 || md.is_dir() {
            return true;
        }
        self.seen.lock().map(|mut s| s.insert((md.dev(), md.ino()))).unwrap_or(true)
    }
}

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").expect("HOME is not set"))
}

/// Bytes actually allocated on disk. Differs from the logical length for
/// sparse files (VM images, Docker.raw) and for tiny files.
pub fn allocated(md: &Metadata) -> u64 {
    md.blocks() * 512
}

pub struct Child {
    pub path: PathBuf,
    pub name: String,
    pub md: Metadata,
}

impl Child {
    /// A real directory — never a symlink to one.
    pub fn is_dir(&self) -> bool {
        self.md.is_dir()
    }
}

/// Entries of `dir` with their own (never followed) metadata. Entries that
/// vanish or cannot be stat'ed are skipped.
pub fn children(dir: &Path) -> io::Result<Vec<Child>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir)? {
        let Ok(entry) = entry else { continue };
        let Ok(md) = entry.metadata() else { continue };
        out.push(Child { name: entry.file_name().to_string_lossy().into_owned(), path: entry.path(), md });
    }
    Ok(out)
}

/// Allocated size of a file or a whole directory tree. Stays on one volume
/// and never follows symlinks.
pub fn dir_size(path: &Path, ctx: &Ctx) -> u64 {
    match fs::symlink_metadata(path) {
        Ok(md) if md.is_dir() => allocated(&md) + walk_size(path, md.dev(), ctx),
        Ok(md) if ctx.first_sight(&md) => {
            let size = allocated(&md);
            ctx.files.fetch_add(1, Relaxed);
            ctx.bytes.fetch_add(size, Relaxed);
            size
        }
        _ => 0,
    }
}

fn walk_size(dir: &Path, dev: u64, ctx: &Ctx) -> u64 {
    if ctx.cancelled() {
        return 0;
    }
    let Ok(kids) = children(dir) else { return 0 };
    ctx.note(dir);

    let mut own = 0u64;
    let mut files = 0u64;
    let mut subdirs = Vec::new();
    for kid in kids {
        if kid.is_dir() {
            if kid.md.dev() == dev {
                own += allocated(&kid.md);
                subdirs.push(kid.path);
            }
        } else {
            files += 1;
            if ctx.first_sight(&kid.md) {
                own += allocated(&kid.md);
            }
        }
    }
    ctx.files.fetch_add(files, Relaxed);
    ctx.bytes.fetch_add(own, Relaxed);

    own + subdirs.par_iter().map(|d| walk_size(d, dev, ctx)).sum::<u64>()
}

/// True for iCloud files whose contents are not on this Mac. Reading one
/// would make macOS download it, so content scanners must skip them.
pub fn is_dataless(md: &Metadata) -> bool {
    use std::os::macos::fs::MetadataExt as _;
    const SF_DATALESS: u32 = 0x4000_0000;
    md.st_flags() & SF_DATALESS != 0
}

/// Directories Finder presents as a single file. Scanners treat them as one
/// item and never list what is inside.
pub fn is_package(name: &str) -> bool {
    const EXT: &[&str] = &[
        "app",
        "appex",
        "band",
        "bundle",
        "dsym",
        "fcpbundle",
        "framework",
        "imovielibrary",
        "kext",
        "logicx",
        "musiclibrary",
        "photoslibrary",
        "plugin",
        "pvm",
        "sparsebundle",
        "tvlibrary",
        "utm",
        "vmwarevm",
        "xcarchive",
        "xcframework",
        "xcodeproj",
        "xcworkspace",
    ];
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => EXT.iter().any(|e| ext.eq_ignore_ascii_case(e)),
        _ => false,
    }
}

pub fn extension(name: &str) -> Option<String> {
    name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()).map(|(_, ext)| ext.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;

    #[test]
    fn sizes_a_tree_and_counts_hard_links_once() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("a");
        fs::create_dir_all(a.join("nested")).unwrap();
        let big = a.join("nested/big.bin");
        File::create(&big).unwrap().write_all(&vec![7u8; 256 * 1024]).unwrap();

        let single = dir_size(&a, &Ctx::new());
        assert!(single >= 256 * 1024, "got {single}");

        fs::hard_link(&big, a.join("link.bin")).unwrap();
        let linked = dir_size(&a, &Ctx::new());
        assert!(linked < single + 64 * 1024, "hard link was counted twice: {single} -> {linked}");
    }

    #[test]
    fn does_not_follow_symlinks() {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tmp.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        File::create(outside.join("big.bin")).unwrap().write_all(&vec![1u8; 512 * 1024]).unwrap();
        let inside = tmp.path().join("inside");
        fs::create_dir_all(&inside).unwrap();
        std::os::unix::fs::symlink(&outside, inside.join("jump")).unwrap();

        assert!(dir_size(&inside, &Ctx::new()) < 64 * 1024);
    }

    #[test]
    fn recognises_packages() {
        assert!(is_package("Xcode.app"));
        assert!(is_package("Photos Library.photoslibrary"));
        assert!(is_package("Mac.UTM"));
        assert!(!is_package("src"));
        assert!(!is_package(".app"));
    }
}

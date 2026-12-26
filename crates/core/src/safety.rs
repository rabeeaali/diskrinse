//! The only module allowed to delete anything.
//!
//! A cleaner is one bug away from being a data-loss tool, so every removal is
//! vetted here against rules that do not depend on what the caller believes
//! the path to be:
//!
//! * the path must be absolute and free of `.` / `..`;
//! * after resolving symlinks in its parent, it must still sit inside the
//!   user's home (or, for the Trash only, be an app bundle in /Applications);
//! * it must not be the home folder, one of its standard folders, a direct
//!   child of `~/Library`, or anything inside a vault of credentials, mail,
//!   messages or cloud-synced files;
//! * permanent deletion additionally refuses anything directly in `~`.
//!
//! One wider door exists, for uninstalling an app only: [`Guard::trash_support`]
//! may also move to the Trash an entry directly inside one of the system-wide
//! support folders in [`SYSTEM_SUPPORT`]. Nothing else outside the home
//! folder can be reached, and nothing there is ever deleted permanently.

use crate::fsx;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Recoverable: the item is moved to the user's Trash.
    Trash,
    /// Unlinked immediately. Only for data that tools regenerate.
    Permanent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    NotAbsolute,
    Traversal,
    Missing,
    OutsideHome,
    Protected(&'static str),
    TooShallow,
    /// Its folder cannot be listed, so its real name cannot be checked.
    Unverifiable,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::NotAbsolute => write!(f, "refused: path is not absolute"),
            Refusal::Traversal => write!(f, "refused: path contains . or .."),
            Refusal::Missing => write!(f, "already gone"),
            Refusal::OutsideHome => write!(f, "refused: outside your home folder"),
            Refusal::Protected(why) => write!(f, "refused: {why}"),
            Refusal::TooShallow => {
                write!(f, "refused: items directly in your home folder are never deleted permanently")
            }
            Refusal::Unverifiable => write!(f, "refused: its folder cannot be read to check what it is"),
        }
    }
}

/// Folders (relative to home) whose contents are never touched in any mode.
const VAULT: &[(&str, &str)] = &[
    (".ssh", "SSH keys"),
    (".gnupg", "GPG keys"),
    (".aws", "cloud credentials"),
    (".kube", "cluster credentials"),
    (".config", "tool configuration"),
    ("Library/Keychains", "keychains"),
    ("Library/Mail", "mail store"),
    ("Library/Messages", "messages"),
    ("Library/Accounts", "accounts"),
    ("Library/Calendars", "calendars"),
    ("Library/Passes", "Wallet passes"),
    ("Library/Safari", "Safari history and bookmarks"),
    ("Library/Mobile Documents", "iCloud Drive (deletes on every device)"),
    ("Library/CloudStorage", "cloud-synced storage (deletes on every device)"),
    ("Library/Application Support/AddressBook", "contacts"),
];

/// Exact folders that may be emptied but never removed themselves.
const KEEP: &[&str] = &[
    "Desktop",
    "Documents",
    "Downloads",
    "Library",
    "Movies",
    "Music",
    "Pictures",
    "Public",
    "Applications",
    "Sites",
    ".Trash",
    "Library/Developer/Xcode",
    "Library/Developer/CoreSimulator",
    "Library/Developer/CoreSimulator/Devices",
    "Library/Application Support/MobileSync",
];

/// Folders of `/Library` that apps install their own support files into. An
/// uninstall may trash an entry directly inside one of them — never the
/// folder, and never anything deeper.
pub const SYSTEM_SUPPORT: &[&str] =
    &["Application Support", "Caches", "LaunchAgents", "LaunchDaemons", "Logs", "Preferences", "PrivilegedHelperTools"];

pub struct Guard {
    home: PathBuf,
    app_dirs: Vec<PathBuf>,
    /// The system-wide Library whose support folders an uninstall may reach.
    system_library: Option<PathBuf>,
}

impl Guard {
    /// Guard for an arbitrary home root. Tests use a temp directory.
    pub fn new(home: &Path) -> Self {
        Guard {
            home: fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf()),
            app_dirs: Vec::new(),
            system_library: None,
        }
    }

    /// Guard for the logged-in user, which may also trash apps in
    /// /Applications and, when uninstalling one, its files in /Library.
    pub fn for_user() -> Self {
        let mut guard = Guard::new(&fsx::home()).with_system_library(Path::new("/Library"));
        guard.app_dirs.push(PathBuf::from("/Applications"));
        guard
    }

    /// Let [`Guard::trash_support`] reach the support folders of this
    /// system-wide Library. Tests pass a throwaway directory.
    pub fn with_system_library(mut self, library: &Path) -> Self {
        self.system_library = Some(fs::canonicalize(library).unwrap_or_else(|_| library.to_path_buf()));
        self
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    /// Decide whether `path` may be removed in `mode`. Returns the path with
    /// its parent fully resolved, which is what must then be acted on.
    pub fn vet(&self, path: &Path, mode: Mode) -> Result<PathBuf, Refusal> {
        if !path.is_absolute() {
            return Err(Refusal::NotAbsolute);
        }
        if path.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)) {
            return Err(Refusal::Traversal);
        }
        if fs::symlink_metadata(path).is_err() {
            return Err(Refusal::Missing);
        }
        let (Some(parent), Some(leaf)) = (path.parent(), path.file_name()) else {
            return Err(Refusal::Protected("a volume root"));
        };
        // Resolve the parent only: a symlink leaf is removed as a link, but a
        // symlinked parent must not smuggle the path out of the allowed zone.
        let parent = fs::canonicalize(parent).map_err(|_| Refusal::Missing)?;
        let real = parent.join(leaf);

        if let Ok(rel) = real.strip_prefix(&self.home) {
            // The rules go by name, so it is judged under the name it has on
            // disk: a volume that ignores case opens `Documents` when asked
            // for `documents`.
            let stored = match stored_name(&parent, leaf) {
                Ok(stored) => stored,
                // The name could not be checked. If it is refused even as
                // asked for, that is the reason worth giving.
                Err(unchecked) => return Err(self.vet_in_home(rel, mode).err().unwrap_or(unchecked)),
            };
            let real = parent.join(stored);
            let rel = real.strip_prefix(&self.home).map_err(|_| Refusal::OutsideHome)?;
            return self.vet_in_home(rel, mode).map(|()| real);
        }

        if mode == Mode::Trash {
            let is_app = leaf.to_str().is_some_and(|n| n.len() > 4 && n.to_ascii_lowercase().ends_with(".app"));
            if is_app && self.app_dirs.iter().any(|d| real.starts_with(d) && real != *d) {
                return Ok(real);
            }
        }
        Err(Refusal::OutsideHome)
    }

    fn vet_in_home(&self, rel: &Path, mode: Mode) -> Result<(), Refusal> {
        let depth = rel.components().count();
        if depth == 0 {
            return Err(Refusal::Protected("your home folder"));
        }
        for (vault, what) in VAULT {
            if rel.starts_with(vault) {
                return Err(Refusal::Protected(what));
            }
        }
        if KEEP.iter().any(|k| rel == Path::new(k)) {
            return Err(Refusal::Protected("a folder macOS or Xcode needs"));
        }
        if rel.starts_with("Library") && depth < 3 {
            return Err(Refusal::Protected("a top-level Library folder"));
        }
        match mode {
            Mode::Permanent if depth < 2 => Err(Refusal::TooShallow),
            Mode::Trash if rel.starts_with(".Trash") => Err(Refusal::Protected("already in the Trash")),
            _ => Ok(()),
        }
    }

    /// Unlink `path` for good.
    pub fn destroy(&self, path: &Path) -> Result<(), String> {
        match self.vet(path, Mode::Permanent) {
            Ok(real) => remove(&real).map_err(|e| e.to_string()),
            Err(Refusal::Missing) => Ok(()),
            Err(refusal) => Err(refusal.to_string()),
        }
    }

    /// Move `path` to the Trash.
    pub fn trash(&self, path: &Path) -> Result<(), String> {
        match self.vet(path, Mode::Trash) {
            Ok(real) => crate::macos::trash(&real),
            Err(Refusal::Missing) => Ok(()),
            Err(refusal) => Err(refusal.to_string()),
        }
    }

    /// Decide whether `path`, a support file an uninstall found, may go to
    /// the Trash: whatever [`Guard::vet`] allows, or an entry directly inside
    /// one of the system-wide support folders. The flag says it is the latter.
    pub fn vet_support(&self, path: &Path) -> Result<(PathBuf, bool), Refusal> {
        match self.vet(path, Mode::Trash) {
            Ok(real) => Ok((real, false)),
            Err(Refusal::OutsideHome) => {
                let (Some(library), Some(parent), Some(leaf)) = (&self.system_library, path.parent(), path.file_name())
                else {
                    return Err(Refusal::OutsideHome);
                };
                let parent = fs::canonicalize(parent).map_err(|_| Refusal::Missing)?;
                let allowed = SYSTEM_SUPPORT.iter().any(|folder| parent == library.join(folder));
                if !allowed {
                    return Err(Refusal::OutsideHome);
                }
                let leaf = stored_name(&parent, leaf)?;
                // Whatever an app installed, it was not macOS's own.
                if leaf.to_string_lossy().starts_with("com.apple.") {
                    return Err(Refusal::Protected("a part of macOS"));
                }
                Ok((parent.join(leaf), true))
            }
            Err(refusal) => Err(refusal),
        }
    }

    /// Whether Finder can get a support file moved once moving it directly
    /// has failed. What Finder adds is an administrator's password, which
    /// helps with what root owns and with the system-wide folders. It does
    /// nothing for what macOS protects from other apps: there Finder is
    /// refused as well, after asking for the password anyway.
    fn worth_asking_finder(&self, real: &Path, in_system: bool) -> bool {
        let Ok(item) = fs::symlink_metadata(real) else { return false };
        in_system || fs::metadata(&self.home).is_ok_and(|home| home.uid() != item.uid())
    }

    /// Move the support files an uninstall found to the Trash, one result
    /// per path. Only for paths a leftover scan produced.
    ///
    /// Each is moved directly. Those that take an administrator are then
    /// handed to Finder together, so it asks for a password once. The rest
    /// of what would not move is reported as it stands.
    pub fn trash_support(&self, paths: &[&Path]) -> Vec<Result<(), String>> {
        let mut results: Vec<Result<(), String>> = Vec::with_capacity(paths.len());
        let mut for_finder: Vec<(usize, PathBuf)> = Vec::new();
        for (i, path) in paths.iter().enumerate() {
            results.push(match self.vet_support(path) {
                Ok((real, in_system)) => crate::macos::trash_directly(&real).inspect_err(|_| {
                    if self.worth_asking_finder(&real, in_system) {
                        for_finder.push((i, real));
                    }
                }),
                Err(Refusal::Missing) => Ok(()),
                Err(refusal) => Err(refusal.to_string()),
            });
        }
        if !for_finder.is_empty() {
            let batch: Vec<&Path> = for_finder.iter().map(|(_, path)| path.as_path()).collect();
            let asked = crate::macos::finder_trash(&batch);
            for (i, path) in &for_finder {
                // Finder reports on the batch; what counts is what is gone.
                if fs::symlink_metadata(path).is_err() {
                    results[*i] = Ok(());
                } else if let Err(why) = &asked {
                    results[*i] = Err(why.clone());
                }
            }
        }
        results
    }
}

/// How `leaf` is spelled on disk inside `parent`, which may differ from how
/// it was asked for wherever the volume ignores case or accent composition.
/// `parent` must already be resolved.
fn stored_name(parent: &Path, leaf: &OsStr) -> Result<OsString, Refusal> {
    let asked = parent.join(leaf);
    let wanted = fs::symlink_metadata(&asked).map_err(|_| Refusal::Missing)?;
    // Resolving a path spells every part of it as stored, so getting the
    // same path back means it was asked for exactly. That says nothing about
    // a symlink, which resolving follows.
    if !wanted.file_type().is_symlink() && fs::canonicalize(&asked).is_ok_and(|resolved| resolved == asked) {
        return Ok(leaf.to_os_string());
    }
    // Otherwise find it among its siblings: the entry spelled exactly so, or
    // failing that the entry that is the same file. Neither follows a
    // symlink: the link itself is what would be removed.
    let entries = || fs::read_dir(parent).map(|dir| dir.flatten()).map_err(|_| Refusal::Unverifiable);
    if entries()?.any(|entry| entry.file_name() == leaf) {
        return Ok(leaf.to_os_string());
    }
    let same =
        |entry: &fs::DirEntry| entry.metadata().is_ok_and(|m| m.dev() == wanted.dev() && m.ino() == wanted.ino());
    entries()?.find(same).map(|entry| entry.file_name()).ok_or(Refusal::Missing)
}

fn remove(path: &Path) -> io::Result<()> {
    let md = fs::symlink_metadata(path)?;
    if !md.is_dir() {
        return fs::remove_file(path);
    }
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            // Some caches (Go modules, Nix-style stores) ship read-only
            // directories; their entries cannot be unlinked until writable.
            unlock(path);
            fs::remove_dir_all(path)
        }
        other => other,
    }
}

fn unlock(dir: &Path) {
    let Ok(md) = fs::symlink_metadata(dir) else { return };
    if !md.is_dir() {
        return;
    }
    let mut perms = md.permissions();
    perms.set_mode(perms.mode() | 0o700);
    let _ = fs::set_permissions(dir, perms);
    if let Ok(kids) = fsx::children(dir) {
        for kid in kids.iter().filter(|k| k.is_dir()) {
            unlock(&kid.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    struct Home {
        _tmp: tempfile::TempDir,
        root: PathBuf,
        guard: Guard,
    }

    fn home() -> Home {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap().join("home");
        fs::create_dir_all(&root).unwrap();
        Home { guard: Guard::new(&root), root, _tmp: tmp }
    }

    fn touch(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        File::create(path).unwrap();
    }

    #[test]
    fn finder_is_asked_only_where_a_password_can_help() {
        let h = home();
        let mine = h.root.join("Library/Group Containers/group.com.acme.App");
        touch(&mine.join("shared"));

        // The user's own folder that would not move is one macOS protects
        // from other apps. Finder is refused the same way, and says so in a
        // dialog after asking for a password that changes nothing.
        assert!(!h.guard.worth_asking_finder(&mine, false));
        // Root's, wherever it sits, is what the password is for.
        assert!(h.guard.worth_asking_finder(Path::new("/"), false));
        // So is anything in the system-wide folders, whoever owns the file:
        // only an administrator may change those folders.
        assert!(h.guard.worth_asking_finder(&mine, true));
        // What is gone needs nobody.
        assert!(!h.guard.worth_asking_finder(&h.root.join("Library/Caches/gone"), false));
    }

    #[test]
    fn refuses_malformed_paths() {
        let h = home();
        assert_eq!(h.guard.vet(Path::new("Library/Caches/x"), Mode::Trash), Err(Refusal::NotAbsolute));
        touch(&h.root.join("Library/Caches/x/f"));
        let sneaky = h.root.join("Library/Caches/x/../../..");
        assert_eq!(h.guard.vet(&sneaky, Mode::Permanent), Err(Refusal::Traversal));
    }

    #[test]
    fn refuses_home_and_its_standard_folders() {
        let h = home();
        for dir in ["Documents", "Desktop", "Library", "Pictures", ".Trash"] {
            fs::create_dir_all(h.root.join(dir)).unwrap();
            for mode in [Mode::Trash, Mode::Permanent] {
                assert!(
                    matches!(h.guard.vet(&h.root.join(dir), mode), Err(Refusal::Protected(_))),
                    "{dir} must be protected in {mode:?}"
                );
            }
        }
        assert!(h.guard.vet(&h.root, Mode::Trash).is_err());
    }

    #[test]
    fn refuses_top_level_library_folders_but_allows_their_contents() {
        let h = home();
        touch(&h.root.join("Library/Caches/com.example.app/blob"));
        assert!(matches!(h.guard.vet(&h.root.join("Library/Caches"), Mode::Permanent), Err(Refusal::Protected(_))));
        assert!(h.guard.vet(&h.root.join("Library/Caches/com.example.app"), Mode::Permanent).is_ok());
    }

    #[test]
    fn vaults_are_untouchable_in_every_mode() {
        let h = home();
        for file in [
            ".ssh/id_ed25519",
            "Library/Keychains/login.keychain-db",
            "Library/Mobile Documents/com~apple~CloudDocs/thesis.pdf",
            "Library/Mail/V10/big.mbox",
        ] {
            touch(&h.root.join(file));
            for mode in [Mode::Trash, Mode::Permanent] {
                assert!(
                    matches!(h.guard.vet(&h.root.join(file), mode), Err(Refusal::Protected(_))),
                    "{file} must be protected in {mode:?}"
                );
            }
        }
    }

    /// What the guard must say about `path`, a protected item spelled in a
    /// way that only a case-insensitive volume resolves.
    fn assert_protected_if_it_resolves(guard: &Guard, path: &Path) {
        for mode in [Mode::Trash, Mode::Permanent] {
            let verdict = guard.vet(path, mode);
            if fs::symlink_metadata(path).is_ok() {
                assert!(matches!(verdict, Err(Refusal::Protected(_))), "{} in {mode:?}: {verdict:?}", path.display());
            } else {
                // A case-sensitive volume: no such item, nothing to protect.
                assert_eq!(verdict, Err(Refusal::Missing), "{} in {mode:?}", path.display());
            }
        }
    }

    #[test]
    fn a_protected_folder_is_protected_however_its_name_is_spelled() {
        let h = home();
        for dir in [
            "Documents",
            "Library",
            ".Trash",
            ".ssh",
            "Library/Keychains",
            "Library/Application Support/AddressBook",
            "Library/Application Support/MobileSync",
            "Library/Developer/Xcode",
        ] {
            fs::create_dir_all(h.root.join(dir)).unwrap();
        }
        for spelled in [
            "documents",
            "LIBRARY",
            ".trash",
            ".SSH",
            "Library/keychains",
            "Library/Application Support/addressbook",
            "Library/Application Support/MOBILESYNC",
            "Library/Developer/xcode",
        ] {
            assert_protected_if_it_resolves(&h.guard, &h.root.join(spelled));
        }
    }

    #[test]
    fn what_is_inside_a_vault_is_protected_however_the_vault_is_spelled() {
        let h = home();
        touch(&h.root.join("Library/Mail/V10/big.mbox"));
        touch(&h.root.join(".ssh/id_ed25519"));
        assert_protected_if_it_resolves(&h.guard, &h.root.join("library/mail/V10/big.mbox"));
        assert_protected_if_it_resolves(&h.guard, &h.root.join(".SSH/ID_ED25519"));
    }

    #[test]
    fn a_protected_name_spelled_otherwise_is_protected_even_as_a_symlink() {
        let h = home();
        let elsewhere = h.root.join("Library/Caches/keys");
        fs::create_dir_all(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, h.root.join(".aws")).unwrap();
        assert_protected_if_it_resolves(&h.guard, &h.root.join(".AWS"));
    }

    #[test]
    fn the_path_to_act_on_is_spelled_as_the_disk_spells_it() {
        let h = home();
        touch(&h.root.join("Library/Caches/com.example.App/blob"));
        let loud = h.root.join("Library/Caches/COM.EXAMPLE.APP");
        if fs::symlink_metadata(&loud).is_ok() {
            assert_eq!(h.guard.vet(&loud, Mode::Permanent), Ok(h.root.join("Library/Caches/com.example.App")));
        }
        // Spelled as stored, it comes back unchanged.
        let exact = h.root.join("Library/Caches/com.example.App");
        assert_eq!(h.guard.vet(&exact, Mode::Permanent), Ok(exact.clone()));
    }

    /// Run `ask` while `dir` can be entered but not listed.
    fn unlistable<T>(dir: &Path, ask: impl FnOnce() -> T) -> T {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o300)).unwrap();
        let answer = ask();
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
        answer
    }

    #[test]
    fn a_name_it_cannot_check_is_refused_but_an_exact_one_needs_no_checking() {
        let h = home();
        let locked = h.root.join("Library/Caches/locked");
        touch(&locked.join("blob"));
        let exact = unlistable(&locked, || h.guard.vet(&locked.join("blob"), Mode::Trash));
        assert_eq!(exact, Ok(locked.join("blob")));

        let loud = locked.join("BLOB");
        if fs::symlink_metadata(&loud).is_ok() {
            let verdict = unlistable(&locked, || h.guard.vet(&loud, Mode::Trash));
            assert_eq!(verdict, Err(Refusal::Unverifiable));
        }
    }

    #[test]
    fn a_vault_it_cannot_list_still_says_why_it_refuses() {
        let h = home();
        let vault = h.root.join(".ssh");
        touch(&vault.join("id_ed25519"));
        for name in ["id_ed25519", "ID_ED25519"] {
            if fs::symlink_metadata(vault.join(name)).is_ok() {
                let verdict = unlistable(&vault, || h.guard.vet(&vault.join(name), Mode::Trash));
                assert_eq!(verdict, Err(Refusal::Protected("SSH keys")), "{name}");
            }
        }
    }

    #[test]
    fn each_name_of_a_hard_linked_file_is_judged_as_itself() {
        let h = home();
        let first = h.root.join("Library/Caches/app/first");
        let second = h.root.join("Library/Caches/app/second");
        touch(&first);
        fs::hard_link(&first, &second).unwrap();
        assert_eq!(h.guard.vet(&first, Mode::Permanent), Ok(first.clone()));
        assert_eq!(h.guard.vet(&second, Mode::Permanent), Ok(second.clone()));
    }

    #[test]
    fn a_symlink_spelled_otherwise_is_still_removed_as_a_link() {
        let h = home();
        let target = h.root.join("Library/Caches/real/data");
        touch(&target);
        let link = h.root.join("Library/Caches/shortcut");
        std::os::unix::fs::symlink(target.parent().unwrap(), &link).unwrap();
        let loud = h.root.join("Library/Caches/SHORTCUT");
        if fs::symlink_metadata(&loud).is_ok() {
            assert_eq!(h.guard.vet(&loud, Mode::Permanent), Ok(link.clone()));
            h.guard.destroy(&loud).unwrap();
            assert!(fs::symlink_metadata(&link).is_err(), "the link is gone");
            assert!(target.exists(), "what it pointed at is untouched");
        }
    }

    #[test]
    fn permanent_mode_never_acts_directly_in_home() {
        let h = home();
        touch(&h.root.join("movie.mkv"));
        assert_eq!(h.guard.vet(&h.root.join("movie.mkv"), Mode::Permanent), Err(Refusal::TooShallow));
        assert!(h.guard.vet(&h.root.join("movie.mkv"), Mode::Trash).is_ok());
    }

    #[test]
    fn refuses_everything_outside_home() {
        let h = home();
        let outside = h.root.parent().unwrap().join("elsewhere/file");
        touch(&outside);
        assert_eq!(h.guard.vet(&outside, Mode::Trash), Err(Refusal::OutsideHome));
        assert_eq!(h.guard.vet(Path::new("/usr/bin/env"), Mode::Trash), Err(Refusal::OutsideHome));
        assert_eq!(h.guard.vet(Path::new("/etc"), Mode::Permanent), Err(Refusal::OutsideHome));
    }

    #[test]
    fn a_symlinked_parent_cannot_escape_home() {
        let h = home();
        let outside = h.root.parent().unwrap().join("precious");
        touch(&outside.join("data/file"));
        fs::create_dir_all(h.root.join("proj")).unwrap();
        std::os::unix::fs::symlink(&outside, h.root.join("proj/link")).unwrap();

        let through_link = h.root.join("proj/link/data");
        assert_eq!(h.guard.vet(&through_link, Mode::Permanent), Err(Refusal::OutsideHome));
        assert!(h.guard.destroy(&through_link).is_err());
        assert!(outside.join("data/file").exists());
    }

    #[test]
    fn destroying_a_symlink_removes_the_link_only() {
        let h = home();
        let target = h.root.join("proj/real");
        touch(&target.join("keep.txt"));
        let link = h.root.join("proj/node_modules");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        h.guard.destroy(&link).unwrap();
        assert!(fs::symlink_metadata(&link).is_err());
        assert!(target.join("keep.txt").exists());
    }

    #[test]
    fn destroy_handles_read_only_directories() {
        let h = home();
        let cache = h.root.join("Library/Caches/tool");
        touch(&cache.join("ro/file"));
        fs::set_permissions(cache.join("ro"), fs::Permissions::from_mode(0o500)).unwrap();

        h.guard.destroy(&cache).unwrap();
        assert!(!cache.exists());
    }

    #[test]
    fn a_missing_path_counts_as_already_clean() {
        let h = home();
        fs::create_dir_all(h.root.join("Library/Caches")).unwrap();
        assert!(h.guard.destroy(&h.root.join("Library/Caches/gone")).is_ok());
    }

    #[test]
    fn only_app_bundles_may_be_trashed_outside_home() {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let apps = root.join("Applications");
        fs::create_dir_all(apps.join("Thing.app/Contents")).unwrap();
        fs::create_dir_all(apps.join("Utilities")).unwrap();
        fs::create_dir_all(root.join("home")).unwrap();

        let mut guard = Guard::new(&root.join("home"));
        guard.app_dirs.push(apps.clone());

        assert!(guard.vet(&apps.join("Thing.app"), Mode::Trash).is_ok());
        assert_eq!(guard.vet(&apps.join("Thing.app"), Mode::Permanent), Err(Refusal::OutsideHome));
        assert_eq!(guard.vet(&apps.join("Utilities"), Mode::Trash), Err(Refusal::OutsideHome));
        assert_eq!(guard.vet(&apps, Mode::Trash), Err(Refusal::OutsideHome));
    }

    #[test]
    fn an_uninstall_reaches_system_support_folders_and_nothing_else() {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let library = root.join("Library");
        fs::create_dir_all(root.join("home/Library/Caches")).unwrap();
        for file in [
            "LaunchDaemons/com.acme.agent.plist",
            "LaunchDaemons/com.apple.bluetoothd.plist",
            "PrivilegedHelperTools/com.acme.agent",
            "Application Support/com.acme.App/deep/file",
            "Extensions/com.acme.driver.kext/Info.plist",
            "Keychains/System.keychain",
        ] {
            touch(&library.join(file));
        }
        touch(&root.join("home/Library/Caches/com.acme.App/blob"));
        touch(&root.join("etc/hosts"));

        let guard = Guard::new(&root.join("home")).with_system_library(&library);
        let support = |rel: &str| guard.vet_support(&library.join(rel));

        assert_eq!(
            support("LaunchDaemons/com.acme.agent.plist"),
            Ok((library.join("LaunchDaemons/com.acme.agent.plist"), true))
        );
        assert!(support("PrivilegedHelperTools/com.acme.agent").is_ok());
        assert!(support("Application Support/com.acme.App").is_ok());
        // Not the folders themselves, nothing deeper, nothing of macOS's own.
        assert_eq!(support("LaunchDaemons"), Err(Refusal::OutsideHome));
        assert_eq!(support("Application Support/com.acme.App/deep"), Err(Refusal::OutsideHome));
        assert!(matches!(support("LaunchDaemons/com.apple.bluetoothd.plist"), Err(Refusal::Protected(_))));
        // No other part of the system Library, and nowhere else on the disk.
        assert_eq!(support("Extensions/com.acme.driver.kext"), Err(Refusal::OutsideHome));
        assert_eq!(support("Keychains/System.keychain"), Err(Refusal::OutsideHome));
        assert_eq!(guard.vet_support(&root.join("etc/hosts")), Err(Refusal::OutsideHome));
        assert_eq!(guard.vet_support(&library), Err(Refusal::OutsideHome));
        // Inside the home folder the usual rules still decide.
        assert_eq!(
            guard.vet_support(&root.join("home/Library/Caches/com.acme.App")),
            Ok((root.join("home/Library/Caches/com.acme.App"), false))
        );
        assert!(matches!(guard.vet_support(&root.join("home/Library/Caches")), Err(Refusal::Protected(_))));

        // The ordinary door stays shut, and so does a guard never given a system Library.
        assert_eq!(
            guard.vet(&library.join("LaunchDaemons/com.acme.agent.plist"), Mode::Trash),
            Err(Refusal::OutsideHome)
        );
        let plain = Guard::new(&root.join("home"));
        assert_eq!(plain.vet_support(&library.join("LaunchDaemons/com.acme.agent.plist")), Err(Refusal::OutsideHome));
    }

    #[test]
    fn apples_system_files_are_protected_however_the_name_is_spelled() {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let library = root.join("Library");
        fs::create_dir_all(root.join("home")).unwrap();
        touch(&library.join("Preferences/com.apple.security.plist"));
        let guard = Guard::new(&root.join("home")).with_system_library(&library);

        let loud = library.join("Preferences/COM.APPLE.security.plist");
        let verdict = guard.vet_support(&loud);
        if fs::symlink_metadata(&loud).is_ok() {
            assert_eq!(verdict, Err(Refusal::Protected("a part of macOS")));
        } else {
            assert_eq!(verdict, Err(Refusal::Missing));
        }
    }

    #[test]
    fn a_symlinked_folder_cannot_pose_as_system_support() {
        let tmp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(tmp.path()).unwrap();
        let library = root.join("Library");
        touch(&root.join("precious/com.acme.agent.plist"));
        fs::create_dir_all(&library).unwrap();
        fs::create_dir_all(root.join("home")).unwrap();
        std::os::unix::fs::symlink(root.join("precious"), library.join("LaunchDaemons")).unwrap();

        let guard = Guard::new(&root.join("home")).with_system_library(&library);
        assert_eq!(guard.vet_support(&library.join("LaunchDaemons/com.acme.agent.plist")), Err(Refusal::OutsideHome));
    }
}

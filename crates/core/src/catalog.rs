//! What counts as junk.
//!
//! Every entry here is data some tool will rebuild or re-download on its own.
//! Anything a person might have made by hand does not belong in this file.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    System,
    Browsers,
    Xcode,
    Packages,
}

impl Group {
    pub fn id(self) -> &'static str {
        match self {
            Group::System => "system",
            Group::Browsers => "browsers",
            Group::Xcode => "xcode",
            Group::Packages => "packages",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Risk {
    /// Rebuilt automatically; nobody notices beyond a slower first launch.
    Safe,
    /// Regenerable or disposable, but worth a look first. Never preselected.
    Review,
}

#[derive(Debug, Clone)]
pub enum Root {
    /// The path itself is one item.
    Whole(PathBuf),
    /// Each entry directly inside is an item.
    Children(PathBuf),
    /// Each entry two levels down is an item (`Archives/<date>/<archive>`).
    Grandchildren(PathBuf),
    /// Entries directly inside with one of these extensions.
    ChildrenWithExt(PathBuf, &'static [&'static str]),
}

impl Root {
    pub fn path(&self) -> &Path {
        match self {
            Root::Whole(p) | Root::Children(p) | Root::Grandchildren(p) | Root::ChildrenWithExt(p, _) => p,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Target {
    pub id: &'static str,
    pub group: Group,
    pub title: &'static str,
    pub blurb: &'static str,
    pub risk: Risk,
    pub roots: Vec<Root>,
}

/// Entries of `~/Library/Caches` that are left alone: sync and account
/// daemons that answer a wiped cache by re-downloading everything.
pub const CACHE_KEEP: &[&str] = &[
    "CloudKit",
    "FamilyCircle",
    "com.apple.AppleMediaServices",
    "com.apple.HomeKit",
    "com.apple.akd",
    "com.apple.bird",
    "com.apple.cloudd",
    "com.apple.containermanagerd",
    "com.apple.homed",
    "com.apple.iCloudHelper",
    "com.apple.nsurlsessiond",
    "local.diskrinse.app",
];

pub fn targets(home: &Path) -> Vec<Target> {
    let h = |rel: &str| home.join(rel);
    let whole = |rel: &str| Root::Whole(h(rel));
    let kids = |rel: &str| Root::Children(h(rel));
    let t = |id, group, title, blurb, risk, roots| Target { id, group, title, blurb, risk, roots };
    use Group::*;
    use Risk::*;

    vec![
        // ── System ────────────────────────────────────────────────
        t(
            "app-caches",
            System,
            "App caches",
            "Temporary data apps keep to launch faster. Rebuilt as you use them.",
            Safe,
            vec![kids("Library/Caches")],
        ),
        t(
            "logs",
            System,
            "Logs and crash reports",
            "Diagnostic text nobody reads after the fact.",
            Safe,
            vec![kids("Library/Logs")],
        ),
        t(
            "ios-updates",
            System,
            "iOS update downloads",
            "Firmware installers already applied to your devices.",
            Safe,
            vec![kids("Library/iTunes/iPhone Software Updates"), kids("Library/iTunes/iPad Software Updates")],
        ),
        t(
            "trash",
            System,
            "Trash",
            "Everything waiting in the Trash. Emptying cannot be undone.",
            Review,
            vec![kids(".Trash")],
        ),
        t(
            "installers",
            System,
            "Installers in Downloads",
            "Disk images and packages, usually already installed.",
            Review,
            vec![Root::ChildrenWithExt(h("Downloads"), &["dmg", "pkg", "ipsw", "xip"])],
        ),
        t(
            "ios-backups",
            System,
            "iPhone and iPad backups",
            "Local device backups. Keep the latest one unless you back up to iCloud.",
            Review,
            vec![kids("Library/Application Support/MobileSync/Backup")],
        ),
        t(
            "mail-downloads",
            System,
            "Mail attachment downloads",
            "Copies of attachments you opened. The originals stay in your mailbox.",
            Review,
            vec![kids("Library/Containers/com.apple.mail/Data/Library/Mail Downloads")],
        ),
        // ── Browsers ──────────────────────────────────────────────
        t(
            "safari-cache",
            Browsers,
            "Safari cache",
            "Cached pages and media. History, tabs and logins are untouched.",
            Safe,
            vec![
                whole("Library/Caches/com.apple.Safari"),
                kids("Library/Containers/com.apple.Safari/Data/Library/Caches"),
            ],
        ),
        t(
            "chrome-cache",
            Browsers,
            "Chrome cache",
            "Cached pages and compiled scripts, per profile.",
            Safe,
            vec![kids("Library/Caches/Google/Chrome")],
        ),
        t(
            "firefox-cache",
            Browsers,
            "Firefox cache",
            "Cached pages and media, per profile.",
            Safe,
            vec![kids("Library/Caches/Firefox/Profiles")],
        ),
        t(
            "other-browser-caches",
            Browsers,
            "Arc, Edge and Brave caches",
            "Cached pages and media.",
            Safe,
            vec![
                whole("Library/Caches/Arc"),
                whole("Library/Caches/company.thebrowser.Browser"),
                kids("Library/Caches/Microsoft Edge"),
                kids("Library/Caches/BraveSoftware/Brave-Browser"),
            ],
        ),
        // ── Xcode ─────────────────────────────────────────────────
        t(
            "derived-data",
            Xcode,
            "Derived Data",
            "Build products and indexes. Xcode rebuilds them on the next build.",
            Safe,
            vec![kids("Library/Developer/Xcode/DerivedData")],
        ),
        t(
            "device-support",
            Xcode,
            "Device support files",
            "Debug symbols per OS version. Re-copied when a device connects.",
            Safe,
            vec![
                kids("Library/Developer/Xcode/iOS DeviceSupport"),
                kids("Library/Developer/Xcode/watchOS DeviceSupport"),
                kids("Library/Developer/Xcode/tvOS DeviceSupport"),
                kids("Library/Developer/Xcode/visionOS DeviceSupport"),
            ],
        ),
        t(
            "xcode-caches",
            Xcode,
            "Xcode and Simulator caches",
            "Module caches, preview devices and dyld caches.",
            Safe,
            vec![
                whole("Library/Caches/com.apple.dt.Xcode"),
                whole("Library/Developer/CoreSimulator/Caches"),
                kids("Library/Developer/Xcode/UserData/Previews"),
                whole("Library/Developer/Xcode/DocumentationCache"),
            ],
        ),
        t(
            "swift-packages",
            Xcode,
            "Swift package caches",
            "Downloaded SwiftPM, CocoaPods and Carthage sources.",
            Safe,
            vec![
                whole("Library/Caches/org.swift.swiftpm"),
                whole("Library/Caches/CocoaPods"),
                whole("Library/Caches/org.carthage.CarthageKit"),
            ],
        ),
        t(
            "device-logs",
            Xcode,
            "Device and Simulator logs",
            "Console output captured from devices and simulators.",
            Safe,
            vec![kids("Library/Developer/Xcode/iOS Device Logs"), kids("Library/Logs/CoreSimulator")],
        ),
        t(
            "xcode-archives",
            Xcode,
            "Archives",
            "Past release builds with their dSYMs. Needed to symbolicate old crashes.",
            Review,
            vec![Root::Grandchildren(h("Library/Developer/Xcode/Archives"))],
        ),
        // ── Package managers ──────────────────────────────────────
        t(
            "npm",
            Packages,
            "npm cache",
            "Downloaded packages. npm fetches them again when needed.",
            Safe,
            vec![whole(".npm/_cacache"), whole(".npm/_npx"), whole(".npm/_logs")],
        ),
        t(
            "yarn",
            Packages,
            "Yarn cache",
            "Downloaded packages.",
            Safe,
            vec![whole("Library/Caches/Yarn"), whole(".yarn/berry/cache")],
        ),
        t(
            "pnpm",
            Packages,
            "pnpm store",
            "Content-addressed package store.",
            Safe,
            vec![whole("Library/pnpm/store"), whole("Library/Caches/pnpm")],
        ),
        t("bun", Packages, "Bun cache", "Downloaded packages.", Safe, vec![whole(".bun/install/cache")]),
        t(
            "homebrew",
            Packages,
            "Homebrew downloads",
            "Bottles and source archives of installed formulae.",
            Safe,
            vec![whole("Library/Caches/Homebrew")],
        ),
        t(
            "cargo",
            Packages,
            "Cargo registry",
            "Downloaded crates and their unpacked sources.",
            Safe,
            vec![whole(".cargo/registry/cache"), whole(".cargo/registry/src")],
        ),
        t(
            "gradle",
            Packages,
            "Gradle caches",
            "Dependency and build caches, plus daemon logs.",
            Safe,
            vec![whole(".gradle/caches"), whole(".gradle/daemon")],
        ),
        t(
            "composer",
            Packages,
            "Composer cache",
            "Downloaded PHP packages.",
            Safe,
            vec![whole(".composer/cache"), whole("Library/Caches/composer")],
        ),
        t("pip", Packages, "pip cache", "Downloaded wheels and HTTP cache.", Safe, vec![whole("Library/Caches/pip")]),
        t(
            "go-build",
            Packages,
            "Go build cache",
            "Compiled package objects.",
            Safe,
            vec![whole("Library/Caches/go-build")],
        ),
        t(
            "node-tooling",
            Packages,
            "Node tooling caches",
            "node-gyp headers, Electron and TypeScript downloads.",
            Safe,
            vec![
                whole("Library/Caches/node-gyp"),
                whole("Library/Caches/electron"),
                whole("Library/Caches/typescript"),
                whole("Library/Caches/deno"),
            ],
        ),
        t(
            "test-browsers",
            Packages,
            "Test browser downloads",
            "Chromium, Firefox and WebKit builds for Playwright, Puppeteer and Cypress.",
            Review,
            vec![whole("Library/Caches/ms-playwright"), whole("Library/Caches/Cypress"), whole(".cache/puppeteer")],
        ),
        t(
            "pub-cache",
            Packages,
            "Dart and Flutter packages",
            "Hosted packages. Projects need `pub get` again afterwards.",
            Review,
            vec![whole(".pub-cache/hosted")],
        ),
        t(
            "maven",
            Packages,
            "Maven repository",
            "Downloaded JVM artifacts. Large projects take a while to refill it.",
            Review,
            vec![whole(".m2/repository")],
        ),
        t(
            "android-avd",
            Packages,
            "Android emulators",
            "Virtual devices and their data.",
            Review,
            vec![whole(".android/cache"), Root::ChildrenWithExt(h(".android/avd"), &["avd"])],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// Folders junk is allowed to live under. A catalog entry outside these
    /// is a bug, however reasonable it looked when it was added.
    const ALLOWED: &[&str] = &[
        "Library/Caches",
        "Library/Logs",
        "Library/Developer/Xcode",
        "Library/Developer/CoreSimulator/Caches",
        "Library/iTunes",
        "Library/pnpm",
        "Library/Application Support/MobileSync/Backup",
        "Library/Containers/com.apple.mail/Data/Library/Mail Downloads",
        "Library/Containers/com.apple.Safari/Data/Library/Caches",
        ".Trash",
        ".npm",
        ".yarn",
        ".bun/install",
        ".cargo/registry",
        ".gradle",
        ".composer",
        ".cache",
        ".pub-cache",
        ".m2",
        ".android",
        "Downloads",
    ];

    #[test]
    fn every_root_is_inside_an_allowed_folder() {
        let home = Path::new("/Users/someone");
        for target in targets(home) {
            for root in &target.roots {
                let rel = root.path().strip_prefix(home).unwrap();
                assert!(
                    ALLOWED.iter().any(|a| rel.starts_with(a)),
                    "{} reaches outside the allowed folders: {}",
                    target.id,
                    rel.display()
                );
            }
        }
    }

    #[test]
    fn whole_roots_are_deep_enough_to_delete() {
        let home = Path::new("/Users/someone");
        for target in targets(home) {
            for root in &target.roots {
                if let Root::Whole(p) = root {
                    let depth = p.strip_prefix(home).unwrap().components().count();
                    assert!(depth >= 2, "{}: {} is too shallow", target.id, p.display());
                }
            }
        }
    }

    #[test]
    fn nothing_personal_is_filtered_only_by_location() {
        // Downloads is only ever scanned through an extension filter.
        let home = Path::new("/Users/someone");
        for target in targets(home) {
            for root in &target.roots {
                if root.path().starts_with(home.join("Downloads")) {
                    assert!(matches!(root, Root::ChildrenWithExt(..)), "{}", target.id);
                    assert_eq!(target.risk, Risk::Review);
                }
            }
        }
    }

    #[test]
    fn ids_are_unique() {
        let all = targets(Path::new("/Users/someone"));
        let ids: HashSet<_> = all.iter().map(|t| t.id).collect();
        assert_eq!(ids.len(), all.len());
    }
}

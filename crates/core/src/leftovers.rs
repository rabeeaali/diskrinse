//! What an app leaves around the Mac once its bundle is gone.
//!
//! Nothing is claimed on a loose guess. A file belongs to an app when its
//! name is the app's bundle identifier, the identifier of a helper the
//! bundle ships, an app group its signature is entitled to, a launch item
//! that runs something inside the bundle, or — in the few folders where apps
//! name things after themselves — the app's own name. Whatever only looks
//! related is reported as uncertain, and the UI leaves it unticked.

use crate::apps::AppInfo;
use crate::fsx::{self, Ctx};
use rayon::prelude::*;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// What a leftover is for. The UI groups by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Data,
    Containers,
    Caches,
    Preferences,
    Logs,
    /// Launch agents, daemons and privileged helpers: code that keeps running.
    Background,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Leftover {
    pub id: String,
    pub kind: Kind,
    /// Where it was found, e.g. "Application Support".
    pub place: String,
    pub path: String,
    pub size: u64,
    /// False when it only looks related: listed, but never preselected.
    pub certain: bool,
    /// Outside the home folder, where removing it takes an administrator.
    pub admin: bool,
    /// In a folder macOS keeps closed to this app until it has Full Disk
    /// Access: it can be seen, but neither measured nor moved.
    pub locked: bool,
}

/// Where to look. Tests point both at throwaway folders.
pub struct Roots {
    pub home: PathBuf,
    /// The system-wide Library, `/Library`.
    pub system: PathBuf,
    /// Whether macOS is keeping other apps' containers closed to this
    /// process, which it does until the user grants Full Disk Access.
    pub sealed: bool,
}

impl Roots {
    pub fn for_home(home: &Path) -> Self {
        Roots { home: home.to_path_buf(), system: PathBuf::from("/Library"), sealed: false }
    }

    /// Say whether macOS keeps other apps' containers closed to this process.
    pub fn sealed(mut self, sealed: bool) -> Self {
        self.sealed = sealed;
        self
    }
}

/// Folders of `~/Library` that hold one entry per app: the folder, the label
/// shown for it, what its entries are, and whether an entry there may be
/// named after the app instead of its identifier.
const HOME_PLACES: &[(&str, &str, Kind, bool)] = &[
    ("Application Support", "Application Support", Kind::Data, true),
    ("Autosave Information", "Autosave Information", Kind::Data, false),
    ("Containers", "Containers", Kind::Containers, false),
    ("Group Containers", "Group Containers", Kind::Containers, false),
    ("Application Scripts", "Application Scripts", Kind::Containers, false),
    ("Caches", "Caches", Kind::Caches, true),
    ("HTTPStorages", "HTTPStorages", Kind::Caches, false),
    ("WebKit", "WebKit", Kind::Caches, false),
    ("Cookies", "Cookies", Kind::Caches, false),
    ("Caches/com.apple.nsurlsessiond/Downloads", "Background downloads", Kind::Caches, false),
    ("Preferences", "Preferences", Kind::Preferences, false),
    ("Preferences/ByHost", "Preferences", Kind::Preferences, false),
    ("Saved Application State", "Saved Application State", Kind::Preferences, false),
    (
        "Application Support/com.apple.sharedfilelist/com.apple.LSSharedFileList.ApplicationRecentDocuments",
        "Recent documents",
        Kind::Preferences,
        false,
    ),
    ("Logs", "Logs", Kind::Logs, true),
    ("Caches/com.plausiblelabs.crashreporter.data", "Crash reports", Kind::Logs, false),
    ("LaunchAgents", "LaunchAgents", Kind::Background, false),
];

/// Folders of `/Library` an app may install into. Entries here are matched
/// by identifier only, and each must be one `safety::SYSTEM_SUPPORT` allows.
const SYSTEM_PLACES: &[(&str, Kind)] = &[
    ("Application Support", Kind::Data),
    ("Caches", Kind::Caches),
    ("Preferences", Kind::Preferences),
    ("Logs", Kind::Logs),
    ("LaunchAgents", Kind::Background),
    ("LaunchDaemons", Kind::Background),
    ("PrivilegedHelperTools", Kind::Background),
];

/// Folders of `~/Library` whose entries macOS keeps closed to every other
/// app until the user grants it Full Disk Access.
const SEALED_PLACES: &[&str] = &["Containers", "Group Containers"];

/// Where the app-group containers of an entitlement show up.
const GROUP_PLACES: &[&str] = &["Group Containers", "Application Scripts", "Preferences"];

/// Identifiers many unrelated apps ship — updaters, crash reporters, the
/// stock Electron helper. Their files are nobody's in particular.
const COMMON_IDS: &[&str] = &[
    "com.apple.",
    "org.sparkle-project.",
    "com.github.Electron",
    "com.github.Squirrel",
    "com.electron.",
    "org.chromium.",
    "com.google.Keystone",
    "com.microsoft.autoupdate",
    "io.sentry.",
    "com.crashlytics.",
    "com.bugsnag.",
];

/// Names too generic to tell one app's folder from another's.
const COMMON_NAMES: &[&str] =
    &["app", "application", "electron", "helper", "launcher", "updater", "update", "main", "java", "python", "node"];

const SEPARATORS: [char; 4] = [' ', '-', '_', '.'];

/// `name` is `key` itself or `key` followed by a dot and more.
fn claims(key: &str, name: &str) -> bool {
    name.strip_prefix(key).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// Shared containers and their preferences prefix the identifier with the
/// developer's team (`ABCDE12345.`), with `group.`, or with both.
fn without_signing_prefix(name: &str) -> &str {
    let mut rest = name;
    if let Some((team, tail)) = rest.split_once('.') {
        if team.len() == 10 && team.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) {
            rest = tail;
        }
    }
    rest.strip_prefix("group.").unwrap_or(rest)
}

fn lower(text: &str) -> String {
    text.to_lowercase()
}

/// Every name an app's own folders may carry, lowercased.
fn folder_names(app: &AppInfo) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for name in std::iter::once(&app.name).chain(&app.identity.names) {
        let name = lower(name);
        if name.chars().count() >= 3 && !COMMON_NAMES.contains(&name.as_str()) && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// Every name the app's processes may crash under. An executable called
/// plain "Electron" says nothing about which app it was.
fn process_names(app: &AppInfo) -> Vec<&str> {
    let mut names: Vec<&str> = Vec::new();
    let all = [app.name.as_str(), app.identity.executable.as_str()];
    for name in all.into_iter().chain(app.identity.names.iter().map(String::as_str)) {
        let common = COMMON_NAMES.contains(&lower(name).as_str());
        if name.chars().count() >= 3 && !common && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// `com.google.Chrome` keeps its data in `Google/Chrome`: the vendor folder
/// (the identifier's second label) and the names its folder there may carry.
fn vendor_folder(app: &AppInfo) -> Option<(String, Vec<String>)> {
    let labels: Vec<&str> = app.bundle_id.split('.').collect();
    if labels.len() < 3 || labels[1].len() < 3 {
        return None;
    }
    let vendor = lower(labels[1]);
    let mut inside = vec![lower(labels[labels.len() - 1])];
    for name in folder_names(app) {
        let short = name.strip_prefix(&format!("{vendor} ")).map(str::to_string);
        for candidate in [Some(name.clone()), short].into_iter().flatten() {
            if !inside.contains(&candidate) {
                inside.push(candidate);
            }
        }
    }
    inside.retain(|n| n.chars().count() >= 3);
    Some((vendor, inside))
}

/// One app's claim on the files around it, weighed against every other
/// installed app so that nothing two apps share is taken.
struct Owner<'a> {
    app: &'a AppInfo,
    /// Its identifier, then the helpers only it ships.
    ids: Vec<&'a str>,
    /// The app groups only it is entitled to.
    groups: Vec<&'a str>,
    names: Vec<String>,
    processes: Vec<&'a str>,
    vendor: Option<(String, Vec<String>)>,
    taken_ids: Vec<&'a str>,
    taken_names: Vec<String>,
    taken_processes: Vec<&'a str>,
    taken_vendor: Vec<(String, Vec<String>)>,
}

impl<'a> Owner<'a> {
    fn new(app: &'a AppInfo, installed: &'a [AppInfo]) -> Self {
        let others: Vec<&'a AppInfo> = installed.iter().filter(|other| other.path != app.path).collect();
        let taken_ids: Vec<&str> = others
            .iter()
            .copied()
            .flat_map(|o| std::iter::once(o.bundle_id.as_str()).chain(o.identity.helpers.iter().map(String::as_str)))
            .collect();
        let taken_groups: Vec<&str> =
            others.iter().copied().flat_map(|o| o.identity.groups.iter().map(String::as_str)).collect();

        let mut ids = vec![app.bundle_id.as_str()];
        for helper in &app.identity.helpers {
            let helper = helper.as_str();
            let common = COMMON_IDS.iter().any(|c| helper.starts_with(c));
            if !common && !taken_ids.contains(&helper) && !ids.contains(&helper) {
                ids.push(helper);
            }
        }
        let groups = app
            .identity
            .groups
            .iter()
            .map(String::as_str)
            // Apple's own groups are shared with parts of macOS itself.
            .filter(|g| !g.contains("com.apple.") && !taken_groups.contains(g))
            .collect();

        Owner {
            app,
            ids,
            groups,
            names: folder_names(app),
            processes: process_names(app),
            vendor: vendor_folder(app),
            taken_ids,
            taken_names: others.iter().copied().flat_map(folder_names).collect(),
            taken_processes: others.iter().copied().flat_map(process_names).collect(),
            taken_vendor: others.iter().copied().filter_map(vendor_folder).collect(),
        }
    }

    /// Named after one of its identifiers, and not after a more specific
    /// identifier that another installed app answers to.
    fn owns_id(&self, name: &str) -> bool {
        let bare = without_signing_prefix(name);
        [name, bare].into_iter().any(|name| {
            self.ids.iter().any(|id| {
                claims(id, name)
                    && !self
                        .taken_ids
                        .iter()
                        .any(|other| other.len() > id.len() && claims(id, other) && claims(other, name))
            })
        })
    }

    fn owns_group(&self, name: &str) -> bool {
        self.groups.iter().any(|group| claims(group, name))
    }

    /// Named after the app. `Some(true)` when the name is exactly its own and
    /// no other app's; `Some(false)` when it only starts like it.
    fn owns_name(&self, name: &str) -> Option<bool> {
        let name = lower(name);
        if self.names.contains(&name) {
            return Some(!self.taken_names.contains(&name));
        }
        let extends = |base: &str| name.strip_prefix(base).is_some_and(|rest| rest.starts_with(SEPARATORS));
        let mine = self.names.iter().filter(|n| n.chars().count() >= 4).find(|n| extends(n))?;
        // "Sketchpad Pro Helper" is Sketchpad Pro's, if that is installed.
        let better = self.taken_names.iter().any(|t| t.len() > mine.len() && (name == *t || extends(t)));
        (!better).then_some(false)
    }

    /// `<process>_<UUID>.plist`, as CrashReporter files them.
    fn owns_crash_record(&self, name: &str) -> Option<bool> {
        let (process, id) = name.strip_suffix(".plist")?.rsplit_once('_')?;
        let is_uuid = id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
        (is_uuid && self.processes.contains(&process)).then(|| !self.taken_processes.contains(&process))
    }

    /// `<process>-2026-12-20-101010.ips` and its older spellings.
    fn owns_crash_log(&self, name: &str) -> Option<bool> {
        if !matches!(fsx::extension(name).as_deref(), Some("ips" | "crash" | "diag" | "hang" | "spin")) {
            return None;
        }
        let dated = |process: &str| {
            name.strip_prefix(process).is_some_and(|rest| {
                let mut chars = rest.chars();
                matches!(chars.next(), Some('-' | '_')) && chars.next().is_some_and(|c| c.is_ascii_digit())
            })
        };
        let process = self.processes.iter().find(|p| dated(p))?;
        Some(!self.taken_processes.iter().any(|t| t.len() > process.len() && dated(t)))
    }

    /// The first thing a launch item runs lives inside the bundle.
    fn runs_from_bundle(&self, plist_path: &Path) -> bool {
        if plist_path.extension().is_none_or(|ext| ext != "plist") {
            return false;
        }
        let Ok(value) = plist::Value::from_file(plist_path) else { return false };
        let Some(job) = value.as_dictionary() else { return false };
        let program = job
            .get("Program")
            .and_then(|p| p.as_string())
            .or_else(|| job.get("ProgramArguments")?.as_array()?.first()?.as_string());
        program.is_some_and(|p| Path::new(p).starts_with(&self.app.path))
    }
}

struct Found {
    path: PathBuf,
    kind: Kind,
    place: String,
    certain: bool,
    admin: bool,
}

/// Everything `app` left on this Mac. `installed` is every installed app,
/// `app` included: what another of them also answers to is left alone.
pub fn find(roots: &Roots, app: &AppInfo, installed: &[AppInfo], ctx: &Ctx) -> Vec<Leftover> {
    let owner = Owner::new(app, installed);
    let library = roots.home.join("Library");
    let mut found: Vec<Found> = Vec::new();
    let mut add = |path: PathBuf, kind: Kind, place: &str, certain: bool, admin: bool| {
        found.push(Found { path, kind, place: place.to_string(), certain, admin });
    };

    for (rel, label, kind, by_name) in HOME_PLACES {
        let Ok(kids) = fsx::children(&library.join(rel)) else { continue };
        for kid in kids {
            let name = kid.name.as_str();
            let owned = owner.owns_id(name)
                || (GROUP_PLACES.contains(rel) && owner.owns_group(name))
                || (*kind == Kind::Background && owner.runs_from_bundle(&kid.path));
            let certain = if owned {
                Some(true)
            } else if *by_name {
                owner.owns_name(name)
            } else {
                None
            };
            if let Some(certain) = certain {
                add(kid.path, *kind, label, certain, false);
            }
        }
    }

    // Crash reports are filed under the process name.
    for (rel, records) in [("Application Support/CrashReporter", true), ("Logs/DiagnosticReports", false)] {
        let Ok(kids) = fsx::children(&library.join(rel)) else { continue };
        for kid in kids.into_iter().filter(|k| !k.is_dir()) {
            let certain = if records { owner.owns_crash_record(&kid.name) } else { owner.owns_crash_log(&kid.name) };
            if let Some(certain) = certain {
                add(kid.path, Kind::Logs, "Crash reports", certain, false);
            }
        }
    }

    // `Application Support/Google/Chrome`: a folder under the vendor's.
    if let Some((vendor, inside)) = &owner.vendor {
        for (rel, kind) in [("Application Support", Kind::Data), ("Caches", Kind::Caches)] {
            let Ok(vendors) = fsx::children(&library.join(rel)) else { continue };
            for vendor_dir in vendors.into_iter().filter(|v| v.is_dir() && lower(&v.name) == *vendor) {
                let Ok(kids) = fsx::children(&vendor_dir.path) else { continue };
                for kid in kids {
                    let name = lower(&kid.name);
                    if !inside.contains(&name) {
                        continue;
                    }
                    let contested = owner.taken_vendor.iter().any(|(v, theirs)| v == vendor && theirs.contains(&name));
                    add(kid.path, kind, &format!("{rel}/{}", vendor_dir.name), !contested, false);
                }
            }
        }
    }

    // `~/.name`, where command-line companions keep their state. Only ever a
    // suggestion: tools that outlive the app use these too.
    if let Ok(kids) = fsx::children(&roots.home) {
        let slugs: Vec<String> = owner.names.iter().map(|n| n.replace(' ', "")).filter(|n| n.len() >= 4).collect();
        let taken: Vec<String> = owner.taken_names.iter().map(|n| n.replace(' ', "")).collect();
        for kid in kids.into_iter().filter(|k| k.is_dir()) {
            let Some(bare) = kid.name.strip_prefix('.') else { continue };
            let bare = lower(bare);
            if slugs.contains(&bare) && !taken.contains(&bare) {
                add(kid.path, Kind::Data, "Home folder", false, false);
            }
        }
    }

    for (rel, kind) in SYSTEM_PLACES {
        let Ok(kids) = fsx::children(&roots.system.join(rel)) else { continue };
        // What Apple names after itself out here is macOS's to manage, and
        // the guard would refuse it: not worth offering.
        for kid in kids.into_iter().filter(|k| !k.name.starts_with("com.apple.")) {
            if owner.owns_id(&kid.name) || (*kind == Kind::Background && owner.runs_from_bundle(&kid.path)) {
                add(kid.path, *kind, &format!("/Library/{rel}"), true, true);
            }
        }
    }

    // One entry per path, and nothing that sits inside another entry.
    found.sort_by(|a, b| a.path.cmp(&b.path).then(b.certain.cmp(&a.certain)));
    found.dedup_by(|later, first| later.path == first.path);
    let paths: Vec<PathBuf> = found.iter().map(|f| f.path.clone()).collect();
    found.retain(|f| !paths.iter().any(|p| *p != f.path && f.path.starts_with(p)));

    let sealed: Vec<PathBuf> = SEALED_PLACES.iter().filter(|_| roots.sealed).map(|place| library.join(place)).collect();
    let mut out: Vec<Leftover> = found
        .par_iter()
        .map(|f| {
            let locked = f.path.parent().is_some_and(|parent| sealed.iter().any(|place| place == parent));
            Leftover {
                id: String::new(),
                kind: f.kind,
                place: f.place.clone(),
                path: f.path.to_string_lossy().into_owned(),
                // A locked folder is not even measured: macOS would refuse,
                // and count the attempt against the app.
                size: if locked { 0 } else { fsx::dir_size(&f.path, ctx) },
                certain: f.certain,
                admin: f.admin,
                locked,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.certain.cmp(&a.certain).then(a.kind.cmp(&b.kind)).then(b.size.cmp(&a.size)).then(a.path.cmp(&b.path))
    });
    for (i, left) in out.iter_mut().enumerate() {
        left.id = format!("leftover#{i}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::Identity;
    use std::fs::{self, File};
    use std::io::Write;

    struct Mac {
        _tmp: tempfile::TempDir,
        roots: Roots,
    }

    impl Mac {
        fn new() -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let root = fs::canonicalize(tmp.path()).unwrap();
            let roots = Roots { home: root.join("home"), system: root.join("Library"), sealed: false };
            fs::create_dir_all(roots.home.join("Library")).unwrap();
            fs::create_dir_all(&roots.system).unwrap();
            Mac { _tmp: tmp, roots }
        }

        fn user(&self, rels: &[&str]) {
            for rel in rels {
                touch(&self.roots.home.join("Library").join(rel));
            }
        }

        fn system(&self, rels: &[&str]) {
            for rel in rels {
                touch(&self.roots.system.join(rel));
            }
        }

        /// What was found, as paths relative to the fixture root, sorted.
        fn found(&self, app: &AppInfo, installed: &[AppInfo]) -> Vec<Leftover> {
            let mut all = installed.to_vec();
            if !all.iter().any(|a| a.path == app.path) {
                all.push(app.clone());
            }
            find(&self.roots, app, &all, &Ctx::new())
        }

        fn rel(&self, left: &Leftover) -> String {
            let root = self.roots.home.parent().unwrap();
            Path::new(&left.path).strip_prefix(root).unwrap().to_string_lossy().into_owned()
        }

        fn paths(&self, list: &[Leftover], keep: impl Fn(&Leftover) -> bool) -> Vec<String> {
            let mut out: Vec<String> = list.iter().filter(|l| keep(l)).map(|l| self.rel(l)).collect();
            out.sort();
            out
        }
    }

    fn touch(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        File::create(path).unwrap();
    }

    fn app(name: &str, bundle_id: &str) -> AppInfo {
        AppInfo {
            path: format!("/Applications/{name}.app"),
            name: name.into(),
            bundle_id: bundle_id.into(),
            version: "1.0".into(),
            size: 0,
            last_used: None,
            from_app_store: false,
            running: false,
            identity: Identity::default(),
        }
    }

    #[test]
    fn finds_leftovers_without_claiming_a_sibling_apps_data() {
        let mac = Mac::new();
        mac.user(&[
            "Application Support/Sketchpad/db.sqlite",
            "Caches/com.acme.Sketchpad/blob",
            "Caches/com.acme.Sketchpad.ShipIt/update.zip",
            "Preferences/com.acme.Sketchpad.plist",
            "Preferences/com.acme.Sketchpad.helper.plist",
            "Containers/com.acme.Sketchpad/Data/file",
            "Group Containers/ABCDE12345.com.acme.Sketchpad/shared",
            "Saved Application State/com.acme.Sketchpad.savedState/window.data",
            "HTTPStorages/com.acme.Sketchpad.binarycookies",
            // Another app's, however alike the names.
            "Caches/com.acme.SketchpadViewer/blob",
            "Caches/com.acme.Sketchpad.beta/blob",
            "Caches/com.acme.Sketchpad-nightly/blob",
            "Preferences/com.acme.Sketchpad.beta.plist",
            "Preferences/com.other.App.plist",
        ]);
        let installed = [app("Sketchpad Beta", "com.acme.Sketchpad.beta")];
        let found = mac.found(&app("Sketchpad", "com.acme.Sketchpad"), &installed);

        assert_eq!(
            mac.paths(&found, |l| l.certain),
            [
                "home/Library/Application Support/Sketchpad",
                "home/Library/Caches/com.acme.Sketchpad",
                "home/Library/Caches/com.acme.Sketchpad.ShipIt",
                "home/Library/Containers/com.acme.Sketchpad",
                "home/Library/Group Containers/ABCDE12345.com.acme.Sketchpad",
                "home/Library/HTTPStorages/com.acme.Sketchpad.binarycookies",
                "home/Library/Preferences/com.acme.Sketchpad.helper.plist",
                "home/Library/Preferences/com.acme.Sketchpad.plist",
                "home/Library/Saved Application State/com.acme.Sketchpad.savedState",
            ]
        );
        assert!(found.iter().all(|l| !l.admin));
    }

    #[test]
    fn once_the_sibling_is_gone_its_data_is_claimed() {
        let mac = Mac::new();
        mac.user(&["Caches/com.acme.Sketchpad.beta/blob"]);
        let found = mac.found(&app("Sketchpad", "com.acme.Sketchpad"), &[]);
        assert_eq!(mac.paths(&found, |l| l.certain), ["home/Library/Caches/com.acme.Sketchpad.beta"]);
    }

    #[test]
    fn claims_the_files_of_helpers_only_this_app_ships() {
        let mac = Mac::new();
        mac.user(&[
            "Preferences/com.acme.SketchpadMenu.plist",
            "HTTPStorages/com.acme.SketchpadMenu/cache",
            "Containers/com.acme.render-service/Data/file",
            "Preferences/org.sparkle-project.Sparkle.Autoupdate.plist",
            "Preferences/com.shared.Kit.plist",
        ]);
        let mut sketchpad = app("Sketchpad", "com.acme.Sketchpad");
        sketchpad.identity.helpers = vec![
            "com.acme.SketchpadMenu".into(),
            "com.acme.render-service".into(),
            "org.sparkle-project.Sparkle.Autoupdate".into(),
            "com.shared.Kit".into(),
        ];
        let mut other = app("Other", "com.other.App");
        other.identity.helpers = vec!["com.shared.Kit".into()];

        let found = mac.found(&sketchpad, &[other]);
        assert_eq!(
            mac.paths(&found, |l| l.certain),
            [
                "home/Library/Containers/com.acme.render-service",
                "home/Library/HTTPStorages/com.acme.SketchpadMenu",
                "home/Library/Preferences/com.acme.SketchpadMenu.plist",
            ]
        );
    }

    #[test]
    fn claims_app_groups_unless_another_app_shares_them() {
        let mac = Mac::new();
        mac.user(&[
            "Group Containers/ABCDE12345.Sketch/shared",
            "Application Scripts/ABCDE12345.Sketch/script",
            "Preferences/ABCDE12345.Sketch.plist",
            "Group Containers/ABCDE12345.group.com.acme.suite/shared",
            "Group Containers/group.com.apple.notes/shared",
            "Preferences/group.com.acme.Sketchpad.plist",
        ]);
        let mut sketchpad = app("Sketchpad", "com.acme.Sketchpad");
        sketchpad.identity.groups =
            vec!["ABCDE12345.Sketch".into(), "ABCDE12345.group.com.acme.suite".into(), "group.com.apple.notes".into()];
        let mut suite = app("Suite", "com.acme.Suite");
        suite.identity.groups = vec!["ABCDE12345.group.com.acme.suite".into()];

        let found = mac.found(&sketchpad, &[suite]);
        assert_eq!(
            mac.paths(&found, |l| l.certain),
            [
                "home/Library/Application Scripts/ABCDE12345.Sketch",
                "home/Library/Group Containers/ABCDE12345.Sketch",
                "home/Library/Preferences/ABCDE12345.Sketch.plist",
                "home/Library/Preferences/group.com.acme.Sketchpad.plist",
            ]
        );
    }

    #[test]
    fn finds_crash_reports_and_recent_documents() {
        let mac = Mac::new();
        let recents =
            "Application Support/com.apple.sharedfilelist/com.apple.LSSharedFileList.ApplicationRecentDocuments";
        mac.user(&[
            "Application Support/CrashReporter/sketchpad-bin_7689708D-2C7B-53A1-AD37-2263D1A679A3.plist",
            "Application Support/CrashReporter/Sketchpad Pro_7689708D-2C7B-53A1-AD37-2263D1A679A3.plist",
            "Application Support/CrashReporter/Sketchpad_notes.plist",
            "Logs/DiagnosticReports/Sketchpad-2026-12-20-101010.ips",
            "Logs/DiagnosticReports/Sketchpad Pro-2026-12-20-101010.ips",
            "Logs/DiagnosticReports/Sketchpad-notes.txt",
            &format!("{recents}/com.acme.Sketchpad.sfl3"),
            &format!("{recents}/com.acme.Other.sfl3"),
        ]);
        let mut sketchpad = app("Sketchpad", "com.acme.Sketchpad");
        sketchpad.identity.executable = "sketchpad-bin".into();

        let found = mac.found(&sketchpad, &[]);
        assert_eq!(
            mac.paths(&found, |l| l.certain),
            [
                "home/Library/Application Support/CrashReporter/sketchpad-bin_7689708D-2C7B-53A1-AD37-2263D1A679A3.plist",
                format!("home/Library/{recents}/com.acme.Sketchpad.sfl3").as_str(),
                "home/Library/Logs/DiagnosticReports/Sketchpad-2026-12-20-101010.ips",
            ]
        );
    }

    #[test]
    fn finds_the_folder_under_the_vendors_name() {
        let mac = Mac::new();
        mac.user(&[
            "Application Support/Google/Chrome/Default/History",
            "Application Support/Google/Chrome Canary/Default/History",
            "Application Support/Google/GoogleUpdater/log",
            "Caches/Google/Chrome/Default/Cache/data",
        ]);
        let chrome = app("Google Chrome", "com.google.Chrome");
        let canary = app("Google Chrome Canary", "com.google.Chrome.canary");

        let found = mac.found(&chrome, std::slice::from_ref(&canary));
        assert_eq!(
            mac.paths(&found, |l| l.certain),
            ["home/Library/Application Support/Google/Chrome", "home/Library/Caches/Google/Chrome"]
        );
        let found = mac.found(&canary, &[chrome]);
        assert_eq!(mac.paths(&found, |_| true), ["home/Library/Application Support/Google/Chrome Canary"]);
    }

    #[test]
    fn what_only_looks_related_is_offered_but_not_certain() {
        let mac = Mac::new();
        mac.user(&[
            "Application Support/Sketchpad_Monitor/state",
            "Caches/sketchpad-compile-cache/blob",
            "Application Support/Sketchpad Pro/db.sqlite",
            "Application Support/Sketchpads/db.sqlite",
            "Application Support/Electron/db.sqlite",
        ]);
        fs::create_dir_all(mac.roots.home.join(".sketchpad/extensions")).unwrap();
        fs::create_dir_all(mac.roots.home.join(".ssh")).unwrap();
        let mut sketchpad = app("Sketchpad", "com.acme.Sketchpad");
        sketchpad.identity.names = vec!["Electron".into()];

        let alone = mac.found(&sketchpad, &[]);
        assert!(mac.paths(&alone, |l| l.certain).is_empty());
        assert_eq!(
            mac.paths(&alone, |l| !l.certain),
            [
                "home/.sketchpad",
                "home/Library/Application Support/Sketchpad Pro",
                "home/Library/Application Support/Sketchpad_Monitor",
                "home/Library/Caches/sketchpad-compile-cache",
            ]
        );

        // With Sketchpad Pro installed, its folder is not even suggested.
        let beside_pro = mac.found(&sketchpad, &[app("Sketchpad Pro", "com.acme.SketchpadPro")]);
        assert!(!mac
            .paths(&beside_pro, |_| true)
            .contains(&"home/Library/Application Support/Sketchpad Pro".to_string()));
    }

    #[test]
    fn a_name_two_apps_share_is_never_certain() {
        let mac = Mac::new();
        mac.user(&["Application Support/Sketchpad/db.sqlite"]);
        let mut twin = app("Sketchpad Classic", "com.old.Sketchpad");
        twin.identity.names = vec!["Sketchpad".into()];
        let found = mac.found(&app("Sketchpad", "com.acme.Sketchpad"), &[twin]);
        assert_eq!(mac.paths(&found, |l| !l.certain), ["home/Library/Application Support/Sketchpad"]);
        assert!(mac.paths(&found, |l| l.certain).is_empty());
    }

    #[test]
    fn finds_what_was_installed_system_wide() {
        let mac = Mac::new();
        mac.system(&[
            "LaunchDaemons/com.acme.Sketchpad.Agent.plist",
            "PrivilegedHelperTools/com.acme.Sketchpad.Agent",
            "Application Support/com.acme.Sketchpad/license",
            "Application Support/Sketchpad/shared",
            "LaunchDaemons/com.other.daemon.plist",
            "Extensions/com.acme.Sketchpad.kext/Info.plist",
        ]);
        // Named after something else entirely, but it runs the app's binary.
        let job = mac.roots.system.join("LaunchAgents/io.updates.check.plist");
        fs::create_dir_all(job.parent().unwrap()).unwrap();
        write!(
            File::create(&job).unwrap(),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>Label</key><string>io.updates.check</string>
<key>ProgramArguments</key><array><string>/Applications/Sketchpad.app/Contents/MacOS/updater</string><string>--check</string></array>
</dict></plist>"#
        )
        .unwrap();

        let found = mac.found(&app("Sketchpad", "com.acme.Sketchpad"), &[]);
        assert_eq!(
            mac.paths(&found, |l| l.admin && l.certain),
            [
                "Library/Application Support/com.acme.Sketchpad",
                "Library/LaunchAgents/io.updates.check.plist",
                "Library/LaunchDaemons/com.acme.Sketchpad.Agent.plist",
                "Library/PrivilegedHelperTools/com.acme.Sketchpad.Agent",
            ]
        );
        assert_eq!(found.len(), 4, "system folders are matched by identifier only");
        let daemon = found.iter().find(|l| l.path.ends_with("Agent.plist")).unwrap();
        assert_eq!((daemon.kind, daemon.place.as_str()), (Kind::Background, "/Library/LaunchDaemons"));
    }

    #[test]
    fn apples_own_system_files_are_not_offered() {
        let mac = Mac::new();
        mac.user(&["Preferences/com.apple.dt.Sketch.plist"]);
        mac.system(&["Preferences/com.apple.dt.Sketch.plist", "Caches/com.apple.dt.Sketch/blob"]);
        let found = mac.found(&app("Sketch", "com.apple.dt.Sketch"), &[]);
        assert_eq!(mac.paths(&found, |_| true), ["home/Library/Preferences/com.apple.dt.Sketch.plist"]);
    }

    #[test]
    fn a_stock_executable_name_claims_no_crash_reports() {
        let mac = Mac::new();
        mac.user(&[
            "Application Support/CrashReporter/Electron_7689708D-2C7B-53A1-AD37-2263D1A679A3.plist",
            "Logs/DiagnosticReports/Electron-2026-12-20-101010.ips",
        ]);
        let mut sketchpad = app("Sketchpad", "com.acme.Sketchpad");
        sketchpad.identity.executable = "Electron".into();
        assert!(mac.found(&sketchpad, &[]).is_empty());
    }

    /// A Mac where Sketchpad keeps real bytes in a container, a group
    /// container and a cache.
    fn mac_with_containers() -> Mac {
        let mac = Mac::new();
        for rel in [
            "Containers/com.acme.Sketchpad/Data/file",
            "Group Containers/ABCDE12345.com.acme.Sketchpad/shared",
            "Caches/com.acme.Sketchpad/blob",
        ] {
            let path = mac.roots.home.join("Library").join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, [7u8; 4096]).unwrap();
        }
        mac
    }

    #[test]
    fn containers_macos_keeps_closed_are_marked_locked() {
        let mut mac = mac_with_containers();
        mac.roots.sealed = true;
        let found = mac.found(&app("Sketchpad", "com.acme.Sketchpad"), &[]);

        assert_eq!(
            mac.paths(&found, |l| l.locked),
            [
                "home/Library/Containers/com.acme.Sketchpad",
                "home/Library/Group Containers/ABCDE12345.com.acme.Sketchpad",
            ]
        );
        // Everything else is as reachable as ever.
        assert_eq!(mac.paths(&found, |l| !l.locked), ["home/Library/Caches/com.acme.Sketchpad"]);
    }

    #[test]
    fn a_locked_container_is_listed_without_being_opened() {
        let mut mac = mac_with_containers();
        mac.roots.sealed = true;
        let found = mac.found(&app("Sketchpad", "com.acme.Sketchpad"), &[]);

        // Measuring it would mean reading what macOS said not to.
        let locked: Vec<&Leftover> = found.iter().filter(|l| l.locked).collect();
        assert_eq!(locked.len(), 2);
        assert!(locked.iter().all(|l| l.size == 0 && l.certain));
        assert!(found.iter().filter(|l| !l.locked).all(|l| l.size > 0));
    }

    #[test]
    fn nothing_is_locked_once_macos_lets_the_app_in() {
        let mac = mac_with_containers();
        let found = mac.found(&app("Sketchpad", "com.acme.Sketchpad"), &[]);

        assert_eq!(found.len(), 3);
        assert!(found.iter().all(|l| !l.locked && l.size > 0));
    }

    #[test]
    fn every_system_place_is_one_the_guard_allows() {
        for (place, _) in SYSTEM_PLACES {
            assert!(crate::safety::SYSTEM_SUPPORT.contains(place), "{place} is not in safety::SYSTEM_SUPPORT");
        }
    }

    #[test]
    fn ids_are_stable_and_certain_items_come_first() {
        let mac = Mac::new();
        mac.user(&[
            "Caches/com.acme.Sketchpad/blob",
            "Application Support/Sketchpad Pro/db",
            "Preferences/com.acme.Sketchpad.plist",
        ]);
        let found = mac.found(&app("Sketchpad", "com.acme.Sketchpad"), &[]);
        let ids: Vec<&str> = found.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(ids, ["leftover#0", "leftover#1", "leftover#2"]);
        assert_eq!(found.iter().map(|l| l.certain).collect::<Vec<_>>(), [true, true, false]);
    }
}

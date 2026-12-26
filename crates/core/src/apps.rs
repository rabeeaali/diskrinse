//! Installed applications, and removing one together with what it left behind.

use crate::fsx::{self, Ctx};
use crate::leftovers::Leftover;
use crate::macos;
use crate::safety::Guard;
use crate::simulators::parse_iso8601;
use crate::{Failure, Outcome};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// Apps macOS will not let anyone remove; listing them would only mislead.
const FIXED: &[&str] = &["com.apple.Safari", "local.diskrinse.app"];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub path: String,
    pub name: String,
    pub bundle_id: String,
    pub version: String,
    pub size: u64,
    /// Unix seconds, from Spotlight. `None` if never opened or unknown.
    pub last_used: Option<i64>,
    pub from_app_store: bool,
    pub running: bool,
    /// What the bundle says is part of it. Used to find its leftovers; the
    /// UI has no use for it.
    #[serde(skip)]
    pub identity: Identity,
}

/// What an app bundle declares about itself beyond its bundle identifier.
/// Leftovers are matched against this, so nothing is claimed on a guess.
#[derive(Debug, Clone, Default)]
pub struct Identity {
    /// Other names its files may carry: the bundle's file name and
    /// `CFBundleName`, where they differ from the display name.
    pub names: Vec<String>,
    /// The process name, which crash reports are filed under.
    pub executable: String,
    /// Bundle identifiers of the helper apps, extensions and services
    /// shipped inside the bundle.
    pub helpers: Vec<String>,
    /// App groups its code signature entitles it to share containers through.
    pub groups: Vec<String>,
}

pub fn list(home: &Path, ctx: &Ctx) -> Vec<AppInfo> {
    let mut bundles = Vec::new();
    for dir in [PathBuf::from("/Applications"), home.join("Applications")] {
        find_bundles(&dir, 1, &mut bundles);
    }
    let mut apps: Vec<AppInfo> = bundles.par_iter().filter_map(|b| describe(b, ctx)).collect();
    apps.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
    apps
}

fn find_bundles(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(kids) = fsx::children(dir) else { return };
    for kid in kids.into_iter().filter(|k| k.is_dir()) {
        if fsx::extension(&kid.name).as_deref() == Some("app") {
            out.push(kid.path);
        } else if depth > 0 && !kid.name.starts_with('.') {
            find_bundles(&kid.path, depth - 1, out);
        }
    }
}

fn describe(bundle: &Path, ctx: &Ctx) -> Option<AppInfo> {
    // iOS apps on Apple silicon keep their Info.plist one level down.
    let info = ["Contents/Info.plist", "WrappedBundle/Info.plist"]
        .iter()
        .find_map(|rel| plist::Value::from_file(bundle.join(rel)).ok())?;
    let dict = info.as_dictionary()?;
    let text = |key: &str| dict.get(key).and_then(|v| v.as_string()).map(str::to_string);

    let bundle_id = text("CFBundleIdentifier")?;
    if FIXED.contains(&bundle_id.as_str()) {
        return None;
    }
    let file_stem = bundle.file_stem()?.to_string_lossy().into_owned();
    let name = text("CFBundleDisplayName")
        .or_else(|| text("CFBundleName"))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| file_stem.clone());
    let mut names: Vec<String> = Vec::new();
    for other in [Some(file_stem), text("CFBundleName")].into_iter().flatten() {
        if !other.is_empty() && other != name && !names.contains(&other) {
            names.push(other);
        }
    }
    let identity = Identity {
        names,
        executable: text("CFBundleExecutable").unwrap_or_default(),
        helpers: embedded_ids(bundle, &bundle_id),
        groups: entitled_groups(bundle),
    };
    Some(AppInfo {
        name,
        identity,
        version: text("CFBundleShortVersionString").unwrap_or_default(),
        size: fsx::dir_size(bundle, ctx),
        last_used: last_used(bundle),
        from_app_store: bundle.join("Contents/_MASReceipt").exists(),
        running: macos::is_running(&bundle_id),
        path: bundle.to_string_lossy().into_owned(),
        bundle_id,
    })
}

fn last_used(bundle: &Path) -> Option<i64> {
    let out = Command::new("/usr/bin/mdls").args(["-raw", "-name", "kMDItemLastUsedDate"]).arg(bundle).output().ok()?;
    // "2026-12-20 10:22:33 +0000", or "(null)".
    let text = String::from_utf8_lossy(&out.stdout).replacen(' ', "T", 1);
    parse_iso8601(&text)
}

/// Folders inside a bundle that hold the executables it ships besides its own.
const NESTS: &[&str] = &[
    "Contents/Library/LoginItems",
    "Contents/Helpers",
    "Contents/XPCServices",
    "Contents/PlugIns",
    "Contents/Extensions",
    "Contents/MacOS",
    "Contents/Frameworks",
    "Contents/Resources",
    "Contents/SharedSupport",
    "Contents/Applications",
];

/// Bundle identifiers of the helper apps, extensions and XPC services inside
/// `bundle`. These keep their own preferences, caches and containers, under
/// names that need not start with the app's identifier.
fn embedded_ids(bundle: &Path, own_id: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    let mut add = |id: String| {
        if !id.is_empty() && id != own_id && !ids.contains(&id) {
            ids.push(id);
        }
    };
    for nest in NESTS {
        let Ok(kids) = fsx::children(&bundle.join(nest)) else { continue };
        for kid in kids.into_iter().filter(|k| k.is_dir()) {
            if !matches!(fsx::extension(&kid.name).as_deref(), Some("app" | "appex" | "xpc")) {
                continue;
            }
            let id = plist::Value::from_file(kid.path.join("Contents/Info.plist"))
                .ok()
                .and_then(|info| info.as_dictionary()?.get("CFBundleIdentifier")?.as_string().map(str::to_string));
            if let Some(id) = id {
                add(id);
            }
        }
    }
    // Privileged helper tools are bare executables named by their identifier.
    if let Ok(kids) = fsx::children(&bundle.join("Contents/Library/LaunchServices")) {
        for kid in kids.into_iter().filter(|k| !k.is_dir() && k.name.matches('.').count() >= 2) {
            add(kid.name);
        }
    }
    ids.sort();
    ids
}

/// The app groups in the bundle's code signature. A group's container is
/// named after the group, not the app, so this is the only reliable way to
/// know which ones are its own.
fn entitled_groups(bundle: &Path) -> Vec<String> {
    let Ok(out) = Command::new("/usr/bin/codesign").args(["-d", "--entitlements", "-", "--xml"]).arg(bundle).output()
    else {
        return Vec::new();
    };
    parse_groups(&out.stdout)
}

fn parse_groups(entitlements: &[u8]) -> Vec<String> {
    let Ok(value) = plist::Value::from_reader_xml(entitlements) else { return Vec::new() };
    let mut groups: Vec<String> = value
        .as_dictionary()
        .and_then(|d| d.get("com.apple.security.application-groups"))
        .and_then(|v| v.as_array())
        .map(|list| list.iter().filter_map(|g| g.as_string().map(str::to_string)).collect())
        .unwrap_or_default();
    groups.retain(|g| !g.is_empty());
    groups.sort();
    groups.dedup();
    groups
}

/// How long a running app is given to quit before the uninstall gives up.
const QUIT_WAIT: Duration = Duration::from_secs(8);
const HELPER_QUIT_WAIT: Duration = Duration::from_secs(2);

/// The chosen leftovers, as those an uninstall may move and those macOS
/// keeps closed to this app, which are not worth an attempt.
fn sort_chosen<'a>(leftovers: &'a [Leftover], chosen: &HashSet<String>) -> (Vec<&'a Leftover>, Vec<&'a Leftover>) {
    leftovers.iter().filter(|l| chosen.contains(&l.id)).partition(|l| !l.locked)
}

/// Move the app bundle and the chosen leftovers to the Trash.
///
/// A running app is only uninstalled when `quit` says it may be asked to
/// quit first; it is never forced, so unsaved work gets its usual dialog.
pub fn uninstall(
    guard: &Guard,
    app: &AppInfo,
    leftovers: &[Leftover],
    chosen: &HashSet<String>,
    quit: bool,
) -> Outcome {
    let mut outcome = Outcome::default();
    let refuse = |outcome: &mut Outcome, error: &str| {
        outcome.failures.push(Failure { label: app.name.clone(), path: app.path.clone(), error: error.into() });
    };
    if macos::is_running(&app.bundle_id) {
        if !quit {
            refuse(&mut outcome, "the app is running — quit it first");
            return outcome;
        }
        if !macos::quit(&app.bundle_id, QUIT_WAIT) {
            refuse(&mut outcome, "the app did not quit — it may be waiting for you to save or confirm something");
            return outcome;
        }
    }
    // Menu bar helpers and login items would otherwise outlive the app.
    macos::quit_inside(Path::new(&app.path), HELPER_QUIT_WAIT);

    // The bundle goes first: if it cannot be removed, its data stays put.
    match guard.trash(Path::new(&app.path)) {
        Ok(()) => {
            outcome.freed += app.size;
            outcome.done += 1;
        }
        Err(error) => {
            outcome.failures.push(Failure { label: app.name.clone(), path: app.path.clone(), error });
            return outcome;
        }
    }

    let (picked, locked) = sort_chosen(leftovers, chosen);
    // macOS would refuse these, and asking Finder instead only earns the
    // user a password prompt and an error.
    for left in locked {
        outcome.failures.push(Failure {
            label: left.place.clone(),
            path: left.path.clone(),
            error: "locked by macOS — turn on Full Disk Access to remove it".into(),
        });
    }
    // Background items stop now, not at the next login.
    for left in picked.iter().filter(|l| l.kind == crate::leftovers::Kind::Background && !l.admin) {
        macos::stop_launch_agent(Path::new(&left.path));
    }
    let paths: Vec<&Path> = picked.iter().map(|l| Path::new(l.path.as_str())).collect();
    for (left, result) in picked.iter().zip(guard.trash_support(&paths)) {
        match result {
            Ok(()) => {
                outcome.freed += left.size;
                outcome.done += 1;
            }
            Err(error) => outcome.failures.push(Failure { label: left.place.clone(), path: left.path.clone(), error }),
        }
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io::Write;

    fn info_plist(dir: &Path, id: &str) {
        fs::create_dir_all(dir.join("Contents")).unwrap();
        let mut file = File::create(dir.join("Contents/Info.plist")).unwrap();
        write!(
            file,
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{id}</string></dict></plist>"#
        )
        .unwrap();
    }

    #[test]
    fn a_locked_leftover_is_set_aside_instead_of_attempted() {
        let left = |id: &str, locked: bool| Leftover {
            id: id.into(),
            kind: crate::leftovers::Kind::Containers,
            place: "Containers".into(),
            path: format!("/nowhere/{id}"),
            size: 1,
            certain: true,
            admin: false,
            locked,
        };
        let all = [left("open", false), left("shut", true), left("unticked", false), left("shut-unticked", true)];
        let chosen: HashSet<String> = ["open", "shut"].map(String::from).into();
        let ids = |list: Vec<&Leftover>| list.iter().map(|l| l.id.clone()).collect::<Vec<_>>();

        let (movable, locked) = sort_chosen(&all, &chosen);
        assert_eq!(ids(movable), ["open"]);
        assert_eq!(ids(locked), ["shut"]);
    }

    #[test]
    fn reads_the_helpers_a_bundle_ships() {
        let tmp = tempfile::tempdir().unwrap();
        let bundle = tmp.path().join("Sketchpad.app");
        info_plist(&bundle, "com.acme.Sketchpad");
        info_plist(&bundle.join("Contents/Library/LoginItems/Launcher.app"), "com.acme.SketchpadLauncher");
        info_plist(&bundle.join("Contents/PlugIns/Share.appex"), "com.acme.Sketchpad.Share");
        info_plist(&bundle.join("Contents/XPCServices/Render.xpc"), "com.acme.render-service");
        // Not executables of its own: a resource bundle and a framework.
        info_plist(&bundle.join("Contents/Resources/Assets.bundle"), "com.acme.assets");
        info_plist(&bundle.join("Contents/Frameworks/Kit.framework"), "com.other.Kit");
        let tools = bundle.join("Contents/Library/LaunchServices");
        fs::create_dir_all(&tools).unwrap();
        File::create(tools.join("com.acme.Sketchpad.Agent")).unwrap();
        File::create(tools.join("readme")).unwrap();

        assert_eq!(
            embedded_ids(&bundle, "com.acme.Sketchpad"),
            [
                "com.acme.Sketchpad.Agent",
                "com.acme.Sketchpad.Share",
                "com.acme.SketchpadLauncher",
                "com.acme.render-service",
            ]
        );
    }

    #[test]
    fn reads_app_groups_from_entitlements() {
        let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>com.apple.security.app-sandbox</key><true/>
<key>com.apple.security.application-groups</key>
<array><string>ABCDE12345.group.com.acme</string><string>group.com.acme.shared</string><string>ABCDE12345.group.com.acme</string></array>
</dict></plist>"#;
        assert_eq!(parse_groups(xml), ["ABCDE12345.group.com.acme", "group.com.acme.shared"]);
        assert!(parse_groups(b"").is_empty(), "an unsigned app has no entitlements");
        assert!(parse_groups(b"not a plist").is_empty());
    }
}

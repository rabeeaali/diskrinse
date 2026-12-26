//! Scan and clean everything in the [`catalog`](crate::catalog), plus
//! simulators whose runtime is missing.

use crate::catalog::{self, Group, Risk, Root, Target};
use crate::fsx::{self, Ctx};
use crate::safety::Guard;
use crate::simulators::{self, SimDevice};
use crate::{Failure, Outcome};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JunkItem {
    pub id: String,
    pub label: String,
    pub path: String,
    pub size: u64,
    pub modified: i64,
    #[serde(skip)]
    action: Action,
}

#[derive(Debug, Clone)]
enum Action {
    Remove(PathBuf),
    DeleteSimulator(SimDevice),
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JunkTarget {
    pub id: String,
    pub group: &'static str,
    pub title: String,
    pub blurb: String,
    /// "safe" targets are preselected; "review" ones never are.
    pub risk: &'static str,
    /// True when macOS refused to list a folder (Full Disk Access is off).
    pub locked: bool,
    pub size: u64,
    pub items: Vec<JunkItem>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JunkReport {
    pub targets: Vec<JunkTarget>,
    pub total: u64,
}

impl JunkReport {
    fn recount(&mut self) {
        for target in &mut self.targets {
            target.size = target.items.iter().map(|i| i.size).sum();
        }
        self.targets.retain(|t| !t.items.is_empty() || t.locked);
        self.total = self.targets.iter().map(|t| t.size).sum();
    }
}

/// Scan every catalog target. `on_target` fires as each one finishes so the
/// UI can fill in while the slow ones are still being measured.
///
/// `with_simulators` adds simulators whose runtime is missing, which means
/// asking the real CoreSimulator service; tests leave it off.
pub fn scan(home: &Path, ctx: &Ctx, with_simulators: bool, on_target: &(dyn Fn(&JunkTarget) + Sync)) -> JunkReport {
    let targets = catalog::targets(home);

    let mut found: Vec<JunkTarget> = targets
        .par_iter()
        .filter_map(|target| {
            let scanned = scan_target(target, &targets, ctx)?;
            on_target(&scanned);
            Some(scanned)
        })
        .collect();

    if with_simulators {
        for target in unbootable_simulators(ctx) {
            on_target(&target);
            found.push(target);
        }
    }

    // Catalog order within each group, so the ledger never reshuffles.
    let order = |id: &str| targets.iter().position(|t| t.id == id).unwrap_or(usize::MAX);
    found.sort_by_key(|t| order(&t.id));

    let mut report = JunkReport { targets: found, total: 0 };
    report.recount();
    report
}

fn scan_target(target: &Target, all: &[Target], ctx: &Ctx) -> Option<JunkTarget> {
    let mut candidates: Vec<(String, PathBuf)> = Vec::new();
    let mut locked = false;

    for root in &target.roots {
        let listed = match root {
            Root::Whole(path) => {
                if fs::symlink_metadata(path).is_ok() {
                    candidates.push((whole_label(path), path.clone()));
                }
                Ok(())
            }
            Root::Children(path) => {
                let claimed = claimed_by_others(path, target, all);
                list(path, &mut candidates, |name, p| {
                    !claimed.contains(p) && !(path.ends_with("Library/Caches") && catalog::CACHE_KEEP.contains(&name))
                })
            }
            Root::Grandchildren(path) => {
                let mut dirs = Vec::new();
                let res = list(path, &mut dirs, |_, _| true);
                for (_, dir) in dirs {
                    let _ = list(&dir, &mut candidates, |_, _| true);
                }
                res
            }
            Root::ChildrenWithExt(path, exts) => {
                list(path, &mut candidates, |name, _| fsx::extension(name).is_some_and(|e| exts.contains(&e.as_str())))
            }
        };
        if matches!(listed, Err(e) if e.kind() == io::ErrorKind::PermissionDenied) {
            locked = true;
        }
    }

    let mut items: Vec<JunkItem> = candidates
        .par_iter()
        .filter_map(|(label, path)| {
            let size = fsx::dir_size(path, ctx);
            (size > 0).then(|| JunkItem {
                id: String::new(),
                label: pretty_label(target.id, label, path),
                path: path.to_string_lossy().into_owned(),
                size,
                modified: fs::symlink_metadata(path).map(|m| m.mtime()).unwrap_or(0),
                action: Action::Remove(path.clone()),
            })
        })
        .collect();

    if items.is_empty() && !locked {
        return None;
    }
    items.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    for (i, item) in items.iter_mut().enumerate() {
        item.id = format!("{}#{i}", target.id);
    }
    Some(JunkTarget {
        id: target.id.to_string(),
        group: target.group.id(),
        title: target.title.to_string(),
        blurb: target.blurb.to_string(),
        risk: match target.risk {
            Risk::Safe => "safe",
            Risk::Review => "review",
        },
        locked,
        size: items.iter().map(|i| i.size).sum(),
        items,
    })
}

/// Entries of `dir` that pass `keep`, as (name, path).
fn list(dir: &Path, out: &mut Vec<(String, PathBuf)>, keep: impl Fn(&str, &Path) -> bool) -> io::Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == ".DS_Store" || name == ".localized" {
            continue;
        }
        let path = entry.path();
        if keep(&name, &path) {
            out.push((name, path));
        }
    }
    Ok(())
}

/// Entries directly inside `dir` that another target (or another root of the
/// same catalog) accounts for, so nothing is listed twice.
fn claimed_by_others(dir: &Path, me: &Target, all: &[Target]) -> HashSet<PathBuf> {
    all.iter()
        .filter(|t| t.id != me.id)
        .flat_map(|t| t.roots.iter())
        .filter_map(|root| {
            let rel = root.path().strip_prefix(dir).ok()?;
            let first = rel.components().next()?;
            Some(dir.join(first))
        })
        .collect()
}

fn whole_label(path: &Path) -> String {
    // `.npm/_cacache` reads better than `_cacache`.
    let mut parts: Vec<_> =
        path.components().rev().take(2).map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    parts.reverse();
    parts.join("/")
}

fn pretty_label(target: &str, name: &str, path: &Path) -> String {
    match target {
        // `MyApp-bqkzfhwjvxlpmdeanrgctsoiuyhq` → `MyApp`
        "derived-data" => match name.rsplit_once('-') {
            Some((project, hash)) if hash.len() == 28 && hash.bytes().all(|b| b.is_ascii_lowercase()) => {
                project.to_string()
            }
            _ => name.to_string(),
        },
        "ios-backups" => backup_label(path).unwrap_or_else(|| name.to_string()),
        _ => name.to_string(),
    }
}

fn backup_label(dir: &Path) -> Option<String> {
    let info = plist::Value::from_file(dir.join("Info.plist")).ok()?;
    let dict = info.as_dictionary()?;
    let device = dict.get("Device Name")?.as_string()?;
    match dict.get("Product Name").and_then(|v| v.as_string()) {
        Some(model) => Some(format!("{device} ({model})")),
        None => Some(device.to_string()),
    }
}

/// A simulator that cannot boot and has sat untouched this long is treated
/// as abandoned.
const SIMULATOR_IDLE_DAYS: i64 = 90;

fn unbootable_simulators(ctx: &Ctx) -> Vec<JunkTarget> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    simulator_targets(simulators::list(ctx).unwrap_or_default(), now)
}

/// Sort the simulators that cannot boot into what is safe to drop and what
/// the user has to decide on.
///
/// "Cannot boot" only means the OS runtime is not installed *right now*.
/// Runtimes get removed to save space and installed again later, and a
/// simulator then comes back with every app and its data. So only those
/// nobody has opened in months are offered as safe; one used recently is a
/// device its owner is probably still working with.
fn simulator_targets(devices: Vec<SimDevice>, now: i64) -> Vec<JunkTarget> {
    let cutoff = now - SIMULATOR_IDLE_DAYS * 86_400;
    let (old, recent): (Vec<SimDevice>, Vec<SimDevice>) = devices
        .into_iter()
        .filter(|d| !d.available && d.size > 0)
        .partition(|d| d.last_used.is_none_or(|used| used < cutoff));

    let target = |id: &str, title: &str, blurb: &str, risk: &'static str, devices: Vec<SimDevice>| {
        let items: Vec<JunkItem> = devices
            .into_iter()
            .enumerate()
            .map(|(i, dev)| JunkItem {
                id: format!("{id}#{i}"),
                label: format!("{} · {}", dev.name, dev.runtime),
                path: dev.path.clone(),
                size: dev.size,
                modified: dev.last_used.unwrap_or(0),
                action: Action::DeleteSimulator(dev),
            })
            .collect();
        JunkTarget {
            id: id.into(),
            group: Group::Xcode.id(),
            title: title.into(),
            blurb: blurb.into(),
            risk,
            locked: false,
            size: items.iter().map(|i| i.size).sum(),
            items,
        }
    };

    let mut targets = Vec::new();
    if !old.is_empty() {
        targets.push(target(
            "dead-simulators",
            "Old simulators that can't boot",
            "Their OS runtime is not installed and nobody has opened them in three months. Xcode makes fresh ones when you need them.",
            "safe",
            old,
        ));
    }
    if !recent.is_empty() {
        targets.push(target(
            "stranded-simulators",
            "Simulators missing their runtime",
            "Used in the last three months, but their OS runtime is not installed right now. Installing it again in Xcode brings them back with their apps and data.",
            "review",
            recent,
        ));
    }
    targets
}

/// Delete the items with these ids and drop them from `report`. `tick` is
/// called with (done, total) as work completes.
pub fn clean(
    report: &mut JunkReport,
    ids: &HashSet<String>,
    guard: &Guard,
    tick: &(dyn Fn(usize, usize) + Sync),
) -> Outcome {
    let chosen: Vec<&JunkItem> =
        report.targets.iter().flat_map(|t| t.items.iter()).filter(|i| ids.contains(&i.id)).collect();
    let total = chosen.len();
    let done = std::sync::atomic::AtomicUsize::new(0);
    let step = || tick(done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1, total);

    let (sims, paths): (Vec<&JunkItem>, Vec<&JunkItem>) =
        chosen.iter().copied().partition(|i| matches!(i.action, Action::DeleteSimulator(_)));

    // (item id, bytes freed, error)
    let mut results: Vec<(String, u64, Option<String>)> = paths
        .par_iter()
        .map(|item| {
            let Action::Remove(path) = &item.action else { unreachable!() };
            let result = match guard.destroy(path) {
                Ok(()) => (item.id.clone(), item.size, None),
                Err(error) => {
                    let left = fsx::dir_size(path, &Ctx::new());
                    (item.id.clone(), item.size.saturating_sub(left), Some(error))
                }
            };
            step();
            result
        })
        .collect();

    for item in sims {
        let Action::DeleteSimulator(dev) = &item.action else { unreachable!() };
        let sim = simulators::delete(std::slice::from_ref(dev), &|_, _| {});
        let error = sim.failures.into_iter().next().map(|f| f.error);
        results.push((item.id.clone(), sim.freed, error));
        step();
    }

    let mut outcome = Outcome::default();
    let mut removed = HashSet::new();
    for (id, freed, error) in results {
        outcome.freed += freed;
        match error {
            None => {
                outcome.done += 1;
                removed.insert(id);
            }
            Some(error) => {
                if let Some(item) = chosen.iter().find(|i| i.id == id) {
                    outcome.failures.push(Failure { label: item.label.clone(), path: item.path.clone(), error });
                }
            }
        }
    }

    for target in &mut report.targets {
        target.items.retain(|i| !removed.contains(&i.id));
    }
    report.recount();
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;

    fn write(path: &Path, kb: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        File::create(path).unwrap().write_all(&vec![0xA5; kb * 1024]).unwrap();
    }

    fn fake_home() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let home = fs::canonicalize(tmp.path()).unwrap().join("home");
        write(&home.join("Library/Caches/com.example.editor/blob"), 300);
        write(&home.join("Library/Caches/com.apple.bird/session"), 50);
        write(&home.join("Library/Caches/Homebrew/downloads/a.tar.gz"), 200);
        write(&home.join("Library/Developer/Xcode/DerivedData/Shop-abcdefghijklmnopqrstuvwxyzab/Build/x.o"), 400);
        write(&home.join("Library/Developer/Xcode/Archives/2026-01-02/Shop.xcarchive/Info.plist"), 20);
        write(&home.join(".npm/_cacache/content/aa"), 100);
        write(&home.join("Downloads/Installer.dmg"), 150);
        write(&home.join("Downloads/thesis-final.pdf"), 150);
        write(&home.join("Documents/notes.txt"), 10);
        (tmp, home)
    }

    fn target<'a>(report: &'a JunkReport, id: &str) -> &'a JunkTarget {
        report.targets.iter().find(|t| t.id == id).unwrap_or_else(|| panic!("no target {id}"))
    }

    fn simulator(name: &str, available: bool, size: u64, last_used: Option<i64>) -> SimDevice {
        SimDevice {
            udid: String::new(),
            name: name.into(),
            runtime: "iOS 26.4".into(),
            state: "Shutdown".into(),
            available,
            size,
            last_used,
            path: String::new(),
        }
    }

    #[test]
    fn only_long_idle_simulators_are_offered_as_safe() {
        let day = 86_400;
        let now = 2_000 * day;
        let targets = simulator_targets(
            vec![
                simulator("works", true, 10, Some(now - 400 * day)),
                simulator("used last week", false, 20, Some(now - 7 * day)),
                simulator("used last quarter", false, 30, Some(now - 89 * day)),
                simulator("idle for months", false, 40, Some(now - 91 * day)),
                simulator("never booted", false, 50, None),
                simulator("empty", false, 0, None),
            ],
            now,
        );
        let labels = |t: &JunkTarget| t.items.iter().map(|i| i.label.clone()).collect::<Vec<_>>();

        assert_eq!(targets.len(), 2);
        assert_eq!((targets[0].id.as_str(), targets[0].risk, targets[0].size), ("dead-simulators", "safe", 90));
        assert_eq!(labels(&targets[0]), ["idle for months · iOS 26.4", "never booted · iOS 26.4"]);
        assert_eq!((targets[1].id.as_str(), targets[1].risk, targets[1].size), ("stranded-simulators", "review", 50));
        assert_eq!(labels(&targets[1]), ["used last week · iOS 26.4", "used last quarter · iOS 26.4"]);

        // Nothing unbootable, nothing reported.
        assert!(simulator_targets(vec![simulator("works", true, 10, None)], now).is_empty());
    }

    #[test]
    fn finds_junk_and_nothing_else() {
        let (_tmp, home) = fake_home();
        let report = scan(&home, &Ctx::new(), false, &|_| {});

        let caches = target(&report, "app-caches");
        let labels: Vec<_> = caches.items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["com.example.editor"], "sync daemons and claimed folders stay out");

        assert_eq!(target(&report, "homebrew").items.len(), 1);
        assert_eq!(target(&report, "derived-data").items[0].label, "Shop");
        assert_eq!(target(&report, "xcode-archives").items[0].label, "Shop.xcarchive");
        assert_eq!(target(&report, "npm").items[0].label, ".npm/_cacache");

        let installers = target(&report, "installers");
        assert_eq!(installers.items.len(), 1);
        assert!(installers.items[0].path.ends_with("Installer.dmg"));
        assert_eq!(installers.risk, "review");

        let every_path: Vec<_> = report.targets.iter().flat_map(|t| &t.items).map(|i| &i.path).collect();
        assert!(every_path.iter().all(|p| !p.contains("Documents") && !p.contains("thesis")));
        assert_eq!(report.total, report.targets.iter().map(|t| t.size).sum::<u64>());
    }

    #[test]
    fn cleans_only_what_was_selected() {
        let (_tmp, home) = fake_home();
        let guard = Guard::new(&home);
        let mut report = scan(&home, &Ctx::new(), false, &|_| {});
        let before = report.total;

        let ids: HashSet<String> = ["derived-data", "npm"]
            .iter()
            .flat_map(|id| target(&report, id).items.iter().map(|i| i.id.clone()))
            .collect();
        let outcome = clean(&mut report, &ids, &guard, &|_, _| {});

        assert_eq!(outcome.done, 2);
        assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
        assert!(outcome.freed >= 500 * 1024);
        assert_eq!(report.total, before - outcome.freed);
        assert!(report.targets.iter().all(|t| t.id != "derived-data" && t.id != "npm"));

        assert!(!home.join("Library/Developer/Xcode/DerivedData/Shop-abcdefghijklmnopqrstuvwxyzab").exists());
        assert!(!home.join(".npm/_cacache").exists());
        // Unselected junk and personal files are still there.
        assert!(home.join("Library/Caches/com.example.editor/blob").exists());
        assert!(home.join("Downloads/Installer.dmg").exists());
        assert!(home.join("Downloads/thesis-final.pdf").exists());
        assert!(home.join("Documents/notes.txt").exists());
        // The folders junk lived in survive, emptied.
        assert!(home.join("Library/Developer/Xcode/DerivedData").is_dir());
    }

    #[test]
    fn unknown_ids_delete_nothing() {
        let (_tmp, home) = fake_home();
        let mut report = scan(&home, &Ctx::new(), false, &|_| {});
        let before = report.total;
        let ids: HashSet<String> = ["/etc/passwd", "app-caches#999", "../../x"].iter().map(|s| s.to_string()).collect();

        let outcome = clean(&mut report, &ids, &Guard::new(&home), &|_, _| {});
        assert_eq!((outcome.done, outcome.freed), (0, 0));
        assert_eq!(report.total, before);
    }
}

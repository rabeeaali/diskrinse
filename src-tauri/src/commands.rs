//! Commands the UI can invoke. Each is a thin wrapper: take the request,
//! run the core on a blocking thread, keep the result in [`AppState`].

use crate::state::AppState;
use base64::Engine;
use diskrinse_core::fsx::{self, Ctx};
use diskrinse_core::history::Summary;
use diskrinse_core::leftovers::{self, Leftover, Roots};
use diskrinse_core::macos::{self, Volume};
use diskrinse_core::simulators::SimDevice;
use diskrinse_core::{apps, duplicates, junk, large, projects, simulators, tree, Failure, Outcome};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

type Cmd<T> = Result<T, String>;

/// Scans and deletions take seconds to minutes; keep them off the async
/// runtime so the window stays responsive.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Cmd<T> + Send + 'static) -> Cmd<T> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())?
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    scan: &'static str,
    files: u64,
    bytes: u64,
    current: String,
}

/// Run `work` while a side thread reports the scan's counters ten times a
/// second as `scan:progress` events.
fn ticking<T>(app: &AppHandle, scan: &'static str, ctx: &Ctx, work: impl FnOnce() -> T) -> T {
    struct Stop<'a>(&'a AtomicBool);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Relaxed);
        }
    }

    let done = AtomicBool::new(false);
    std::thread::scope(|threads| {
        threads.spawn(|| {
            while !done.load(Relaxed) {
                let _ = app.emit(
                    "scan:progress",
                    Progress {
                        scan,
                        files: ctx.files.load(Relaxed),
                        bytes: ctx.bytes.load(Relaxed),
                        current: ctx.current(),
                    },
                );
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        let _stop = Stop(&done);
        work()
    })
}

fn clean_tick(app: &AppHandle) -> impl Fn(usize, usize) + Sync + '_ {
    move |done, total| {
        let _ = app.emit("clean:progress", (done, total));
    }
}

fn finished<T>(ctx: &Ctx, value: T) -> Cmd<T> {
    if ctx.cancelled() {
        Err("cancelled".into())
    } else {
        Ok(value)
    }
}

/// A clean's result together with what is left to show afterwards.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cleaned<T> {
    outcome: Outcome,
    remaining: T,
}

// ── Overview ────────────────────────────────────────────────────────────

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    volume: Option<Volume>,
    full_disk_access: bool,
    history: Summary,
    home: String,
}

#[tauri::command]
pub async fn overview(app: AppHandle) -> Cmd<Overview> {
    blocking(move || {
        let state = app.state::<AppState>();
        Ok(Overview {
            volume: macos::volume(Path::new("/System/Volumes/Data")),
            full_disk_access: macos::full_disk_access(&state.home),
            history: state.history.summary(),
            home: state.home.to_string_lossy().into_owned(),
        })
    })
    .await
}

#[tauri::command]
pub fn cancel_scan(app: AppHandle, kind: String) {
    app.state::<AppState>().cancel(&kind);
}

// ── Junk ────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn scan_junk(app: AppHandle) -> Cmd<junk::JunkReport> {
    blocking(move || {
        let state = app.state::<AppState>();
        let ctx = state.begin("junk");
        let report = ticking(&app, "junk", &ctx, || {
            junk::scan(&state.home, &ctx, true, &|target| {
                let _ = app.emit("junk:target", target);
            })
        });
        let report = finished(&ctx, report)?;
        *state.junk() = report.clone();
        Ok(report)
    })
    .await
}

#[tauri::command]
pub async fn clean_junk(app: AppHandle, ids: Vec<String>) -> Cmd<Cleaned<junk::JunkReport>> {
    blocking(move || {
        let state = app.state::<AppState>();
        let ids: HashSet<String> = ids.into_iter().collect();
        let mut report = state.junk();
        let outcome = junk::clean(&mut report, &ids, &state.guard, &clean_tick(&app));
        state.history.record("junk", outcome.freed);
        Ok(Cleaned { outcome, remaining: report.clone() })
    })
    .await
}

// ── Simulators ──────────────────────────────────────────────────────────

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Simulators {
    /// False when Xcode's command-line tools are missing.
    xcode: bool,
    devices: Vec<SimDevice>,
}

fn refresh_simulators(state: &AppState) -> Simulators {
    let found = simulators::list(&Ctx::new());
    let devices = found.clone().unwrap_or_default();
    *state.simulators() = devices.clone();
    Simulators { xcode: found.is_some(), devices }
}

#[tauri::command]
pub async fn list_simulators(app: AppHandle) -> Cmd<Simulators> {
    blocking(move || Ok(refresh_simulators(&app.state::<AppState>()))).await
}

#[tauri::command]
pub async fn delete_simulators(app: AppHandle, udids: Vec<String>) -> Cmd<Cleaned<Simulators>> {
    blocking(move || {
        let state = app.state::<AppState>();
        let wanted: HashSet<String> = udids.into_iter().collect();
        let chosen: Vec<SimDevice> = state.simulators().iter().filter(|d| wanted.contains(&d.udid)).cloned().collect();
        let outcome = simulators::delete(&chosen, &clean_tick(&app));
        state.history.record("simulators", outcome.freed);
        Ok(Cleaned { outcome, remaining: refresh_simulators(&state) })
    })
    .await
}

// ── Project builds ──────────────────────────────────────────────────────

#[tauri::command]
pub async fn scan_projects(app: AppHandle) -> Cmd<Vec<projects::Project>> {
    blocking(move || {
        let state = app.state::<AppState>();
        let ctx = state.begin("projects");
        let found = ticking(&app, "projects", &ctx, || projects::scan(&state.home, &ctx));
        let found = finished(&ctx, found)?;
        *state.projects() = found.clone();
        Ok(found)
    })
    .await
}

#[tauri::command]
pub async fn clean_projects(app: AppHandle, ids: Vec<String>) -> Cmd<Cleaned<Vec<projects::Project>>> {
    blocking(move || {
        let state = app.state::<AppState>();
        let ids: HashSet<String> = ids.into_iter().collect();
        let mut found = state.projects();
        let outcome = projects::clean(&mut found, &ids, &state.guard, &clean_tick(&app));
        state.history.record("projects", outcome.freed);
        Ok(Cleaned { outcome, remaining: found.clone() })
    })
    .await
}

// ── Large files and duplicates ──────────────────────────────────────────

#[tauri::command]
pub async fn scan_large(app: AppHandle, min_size: u64) -> Cmd<Vec<large::BigFile>> {
    blocking(move || {
        let state = app.state::<AppState>();
        let ctx = state.begin("large");
        let found = ticking(&app, "large", &ctx, || large::scan(&state.home, min_size, &ctx));
        finished(&ctx, found)
    })
    .await
}

#[tauri::command]
pub async fn scan_duplicates(app: AppHandle, min_size: u64) -> Cmd<Vec<duplicates::DupGroup>> {
    blocking(move || {
        let state = app.state::<AppState>();
        let ctx = state.begin("duplicates");
        let found = ticking(&app, "duplicates", &ctx, || {
            duplicates::scan(&state.home, min_size, &ctx, &|stage| {
                let _ = app.emit("scan:stage", ("duplicates", stage));
            })
        });
        finished(&ctx, found)
    })
    .await
}

/// Move files the user picked to the Trash. These paths come from the UI,
/// which is why this can only ever trash — and only what the guard allows.
#[tauri::command]
pub async fn trash_paths(app: AppHandle, paths: Vec<String>) -> Cmd<Outcome> {
    blocking(move || {
        let state = app.state::<AppState>();
        let tick = clean_tick(&app);
        let mut outcome = Outcome::default();
        for (i, raw) in paths.iter().enumerate() {
            let path = Path::new(raw);
            let size = fsx::dir_size(path, &Ctx::new());
            match state.guard.trash(path) {
                Ok(()) => {
                    outcome.freed += size;
                    outcome.done += 1;
                }
                Err(error) => outcome.failures.push(Failure {
                    label: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    path: raw.clone(),
                    error,
                }),
            }
            tick(i + 1, paths.len());
        }
        state.history.record("files", outcome.freed);
        Ok(outcome)
    })
    .await
}

// ── Disk map ────────────────────────────────────────────────────────────

const MAP_BREADTH: usize = 48;
const MAP_INNER_BREADTH: usize = 14;

#[tauri::command]
pub async fn scan_tree(app: AppHandle, root: String) -> Cmd<tree::View> {
    blocking(move || {
        let state = app.state::<AppState>();
        let path = match root.as_str() {
            "disk" => PathBuf::from("/System/Volumes/Data"),
            _ => state.home.clone(),
        };
        let ctx = state.begin("tree");
        let scanned = ticking(&app, "tree", &ctx, || tree::scan(&path, &ctx));
        let scanned = finished(&ctx, scanned)?;
        let view = scanned.view(&[], MAP_BREADTH, MAP_INNER_BREADTH);
        *state.tree() = Some(scanned);
        view.ok_or_else(|| "nothing to show".into())
    })
    .await
}

#[tauri::command]
pub fn tree_view(app: AppHandle, rel: Vec<String>) -> Cmd<tree::View> {
    let state = app.state::<AppState>();
    let tree = state.tree();
    tree.as_ref()
        .and_then(|t| t.view(&rel, MAP_BREADTH, MAP_INNER_BREADTH))
        .ok_or_else(|| "that folder is no longer in the map".into())
}

#[tauri::command]
pub async fn tree_trash(app: AppHandle, rel: Vec<String>) -> Cmd<Outcome> {
    blocking(move || {
        let state = app.state::<AppState>();
        let mut tree = state.tree();
        let tree = tree.as_mut().ok_or("scan the disk first")?;
        if rel.is_empty() {
            return Err("refused: the scanned folder itself".into());
        }
        let mut path = tree.root_path.clone();
        path.extend(&rel);

        let mut outcome = Outcome::default();
        match state.guard.trash(&path) {
            Ok(()) => {
                outcome.freed = tree.forget(&rel).unwrap_or(0);
                outcome.done = 1;
            }
            Err(error) => outcome.failures.push(Failure {
                label: rel.last().cloned().unwrap_or_default(),
                path: path.to_string_lossy().into_owned(),
                error,
            }),
        }
        state.history.record("files", outcome.freed);
        Ok(outcome)
    })
    .await
}

// ── Applications ────────────────────────────────────────────────────────

#[tauri::command]
pub async fn list_apps(app: AppHandle) -> Cmd<Vec<apps::AppInfo>> {
    blocking(move || {
        let state = app.state::<AppState>();
        let ctx = state.begin("apps");
        let found = ticking(&app, "apps", &ctx, || apps::list(&state.home, &ctx));
        *state.apps() = found.clone();
        Ok(found)
    })
    .await
}

#[tauri::command]
pub async fn app_icon(path: String) -> Cmd<Option<String>> {
    blocking(move || {
        Ok(macos::icon_png(Path::new(&path), 128)
            .map(|png| format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png))))
    })
    .await
}

fn known_app(state: &AppState, path: &str) -> Cmd<apps::AppInfo> {
    state
        .apps()
        .iter()
        .find(|a| a.path == path)
        .cloned()
        .ok_or_else(|| "that app is not in the list any more".to_string())
}

/// Whether the app is running right now; the list only knows what was true
/// when it was made.
#[tauri::command]
pub async fn app_running(app: AppHandle, path: String) -> Cmd<bool> {
    blocking(move || {
        let state = app.state::<AppState>();
        let target = known_app(&state, &path)?;
        Ok(macos::is_running(&target.bundle_id))
    })
    .await
}

#[tauri::command]
pub async fn app_leftovers(app: AppHandle, path: String) -> Cmd<Vec<Leftover>> {
    blocking(move || {
        let state = app.state::<AppState>();
        let target = known_app(&state, &path)?;
        let installed = state.apps().clone();
        // Without Full Disk Access macOS keeps other apps' containers shut.
        let roots = Roots::for_home(&state.home).sealed(!macos::full_disk_access(&state.home));
        let found = leftovers::find(&roots, &target, &installed, &Ctx::new());
        state.leftovers().insert(path, found.clone());
        Ok(found)
    })
    .await
}

/// `quit` allows a running app to be asked to quit first; without it a
/// running app is left alone.
#[tauri::command]
pub async fn uninstall_app(
    app: AppHandle,
    path: String,
    leftover_ids: Vec<String>,
    quit: Option<bool>,
) -> Cmd<Outcome> {
    blocking(move || {
        let state = app.state::<AppState>();
        let target = known_app(&state, &path)?;
        let leftovers = state.leftovers().get(&path).cloned().unwrap_or_default();
        let chosen: HashSet<String> = leftover_ids.into_iter().collect();

        let outcome = apps::uninstall(&state.guard, &target, &leftovers, &chosen, quit.unwrap_or(false));
        if !Path::new(&path).exists() {
            state.apps().retain(|a| a.path != path);
            state.leftovers().remove(&path);
        }
        state.history.record("apps", outcome.freed);
        Ok(outcome)
    })
    .await
}

// ── Finder and System Settings ──────────────────────────────────────────

#[tauri::command]
pub fn reveal(path: String) {
    macos::reveal_in_finder(Path::new(&path));
}

#[tauri::command]
pub fn open_privacy_settings() {
    macos::open_full_disk_access_settings();
}

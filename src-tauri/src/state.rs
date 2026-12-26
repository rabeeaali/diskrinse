//! What the app remembers between commands.
//!
//! Scan results live here rather than in the UI so that a clean request can
//! name items by id: the paths that get deleted are always the ones a scan
//! produced, never ones the webview sent.

use diskrinse_core::apps::AppInfo;
use diskrinse_core::fsx::{self, Ctx};
use diskrinse_core::history::History;
use diskrinse_core::junk::JunkReport;
use diskrinse_core::leftovers::Leftover;
use diskrinse_core::projects::Project;
use diskrinse_core::safety::Guard;
use diskrinse_core::simulators::SimDevice;
use diskrinse_core::tree::Tree;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

pub struct AppState {
    pub home: PathBuf,
    pub guard: Guard,
    pub history: History,
    running: Mutex<HashMap<String, Arc<Ctx>>>,
    junk: Mutex<JunkReport>,
    simulators: Mutex<Vec<SimDevice>>,
    projects: Mutex<Vec<Project>>,
    tree: Mutex<Option<Tree>>,
    apps: Mutex<Vec<AppInfo>>,
    leftovers: Mutex<HashMap<String, Vec<Leftover>>>,
}

/// A poisoned lock only means an earlier command panicked; the data is still
/// the best we have, so keep serving it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl AppState {
    pub fn new(data_dir: PathBuf) -> Self {
        AppState {
            home: fsx::home(),
            guard: Guard::for_user(),
            history: History::new(data_dir),
            running: Mutex::default(),
            junk: Mutex::default(),
            simulators: Mutex::default(),
            projects: Mutex::default(),
            tree: Mutex::default(),
            apps: Mutex::default(),
            leftovers: Mutex::default(),
        }
    }

    /// Start a scan of this kind, cancelling one already in flight.
    pub fn begin(&self, kind: &str) -> Arc<Ctx> {
        let ctx = Arc::new(Ctx::new());
        if let Some(previous) = lock(&self.running).insert(kind.to_string(), ctx.clone()) {
            previous.cancel();
        }
        ctx
    }

    pub fn cancel(&self, kind: &str) {
        if let Some(ctx) = lock(&self.running).get(kind) {
            ctx.cancel();
        }
    }

    pub fn junk(&self) -> MutexGuard<'_, JunkReport> {
        lock(&self.junk)
    }

    pub fn simulators(&self) -> MutexGuard<'_, Vec<SimDevice>> {
        lock(&self.simulators)
    }

    pub fn projects(&self) -> MutexGuard<'_, Vec<Project>> {
        lock(&self.projects)
    }

    pub fn tree(&self) -> MutexGuard<'_, Option<Tree>> {
        lock(&self.tree)
    }

    pub fn apps(&self) -> MutexGuard<'_, Vec<AppInfo>> {
        lock(&self.apps)
    }

    pub fn leftovers(&self) -> MutexGuard<'_, HashMap<String, Vec<Leftover>>> {
        lock(&self.leftovers)
    }
}

//! DiskRinse core: everything that touches the disk.
//!
//! The GUI shell is a thin layer over this crate. Nothing in here depends on
//! Tauri, so the scanners and — more importantly — the deletion rules can be
//! tested against throwaway directories.
//!
//! Two rules hold everywhere:
//!
//! * Every deletion goes through [`safety::Guard`]. There is no other code
//!   path that removes a file.
//! * Permanent deletion only ever acts on paths the scanners themselves
//!   produced. Paths that arrive from the UI can only be moved to the Trash.

pub mod apps;
pub mod catalog;
pub mod duplicates;
pub mod fsx;
pub mod history;
pub mod junk;
pub mod kinds;
pub mod large;
pub mod leftovers;
pub mod macos;
pub mod projects;
pub mod safety;
pub mod simulators;
pub mod tree;

use serde::Serialize;

/// Result of a clean / trash / uninstall run.
#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    /// Bytes that are actually gone (or in the Trash).
    pub freed: u64,
    /// Number of items handled without error.
    pub done: usize,
    pub failures: Vec<Failure>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub label: String,
    pub path: String,
    pub error: String,
}

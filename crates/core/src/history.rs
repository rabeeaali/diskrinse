//! A small ledger of what was reclaimed and when.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const KEEP: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub at: i64,
    pub freed: u64,
    /// "junk" | "simulators" | "projects" | "files" | "apps"
    pub what: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub lifetime: u64,
    pub runs: usize,
    pub last: Option<Entry>,
}

pub struct History {
    file: PathBuf,
}

impl History {
    pub fn new(data_dir: PathBuf) -> Self {
        History { file: data_dir.join("history.json") }
    }

    fn load(&self) -> Vec<Entry> {
        fs::read(&self.file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    pub fn record(&self, what: &str, freed: u64) {
        if freed == 0 {
            return;
        }
        let mut entries = self.load();
        entries.push(Entry {
            at: SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0),
            freed,
            what: what.to_string(),
        });
        // Fold the oldest runs into one so the lifetime total survives.
        if entries.len() > KEEP {
            let cut = entries.len() - KEEP;
            let folded: u64 = entries.drain(..=cut).map(|e| e.freed).sum();
            entries.insert(0, Entry { at: 0, freed: folded, what: "earlier".into() });
        }
        if let Some(dir) = self.file.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_vec(&entries) {
            let _ = fs::write(&self.file, json);
        }
    }

    pub fn summary(&self) -> Summary {
        let entries = self.load();
        Summary {
            lifetime: entries.iter().map(|e| e.freed).sum(),
            runs: entries.iter().filter(|e| e.at > 0).count(),
            last: entries.last().cloned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totals_survive_trimming() {
        let tmp = tempfile::tempdir().unwrap();
        let history = History::new(tmp.path().join("nested"));
        assert_eq!(history.summary().lifetime, 0);

        history.record("junk", 0);
        assert_eq!(history.summary().runs, 0, "empty runs are not recorded");

        for _ in 0..(KEEP + 20) {
            history.record("junk", 10);
        }
        let summary = history.summary();
        assert_eq!(summary.lifetime, (KEEP as u64 + 20) * 10);
        assert!(history.load().len() <= KEEP);
        assert_eq!(summary.last.unwrap().what, "junk");
    }
}

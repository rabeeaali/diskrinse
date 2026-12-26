//! Build output and installed dependencies inside project folders:
//! `node_modules`, Cargo `target`, `Pods`, `vendor` and friends.
//!
//! A directory only counts when its sibling marker file proves what made it —
//! a `target` folder with no `Cargo.toml` beside it is left alone.

use crate::fsx::{self, Child, Ctx};
use crate::safety::Guard;
use crate::{Failure, Outcome};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

struct Rule {
    dir: &'static str,
    tool: &'static str,
    /// Any one of these beside the directory confirms the match. A leading
    /// `*.` matches by extension.
    markers: &'static [&'static str],
}

const RULES: &[Rule] = &[
    Rule { dir: "node_modules", tool: "Node", markers: &["package.json"] },
    Rule { dir: "target", tool: "Cargo", markers: &["Cargo.toml"] },
    Rule { dir: "Pods", tool: "CocoaPods", markers: &["Podfile"] },
    Rule { dir: ".build", tool: "SwiftPM", markers: &["Package.swift"] },
    Rule { dir: "DerivedData", tool: "Xcode", markers: &["*.xcodeproj", "*.xcworkspace"] },
    Rule { dir: "vendor", tool: "Composer", markers: &["composer.json"] },
    Rule { dir: "build", tool: "Gradle", markers: &["build.gradle", "build.gradle.kts"] },
    Rule { dir: "build", tool: "Flutter", markers: &["pubspec.yaml"] },
    Rule {
        dir: ".gradle",
        tool: "Gradle",
        markers: &["build.gradle", "build.gradle.kts", "settings.gradle", "settings.gradle.kts"],
    },
    Rule { dir: ".dart_tool", tool: "Flutter", markers: &["pubspec.yaml"] },
    Rule { dir: ".next", tool: "Next.js", markers: &["package.json"] },
    Rule { dir: ".nuxt", tool: "Nuxt", markers: &["package.json"] },
    Rule { dir: ".svelte-kit", tool: "SvelteKit", markers: &["package.json"] },
    Rule { dir: ".turbo", tool: "Turborepo", markers: &["package.json"] },
    Rule { dir: ".parcel-cache", tool: "Parcel", markers: &["package.json"] },
    Rule { dir: ".angular", tool: "Angular", markers: &["angular.json"] },
    Rule { dir: ".expo", tool: "Expo", markers: &["package.json"] },
];

/// Never descended into from the home folder: not where projects live, and
/// reading them only triggers permission prompts.
const SKIP_AT_HOME: &[&str] = &["Library", "Applications", "Pictures", "Music", "Movies", "Public"];

const MAX_DEPTH: usize = 9;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Artifact {
    pub id: String,
    /// Directory name, e.g. `node_modules`.
    pub dir: String,
    pub tool: String,
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub name: String,
    pub path: String,
    /// Newest change to the project's own files (not its artifacts), Unix
    /// seconds. How long the project has been sitting untouched.
    pub last_touched: i64,
    pub size: u64,
    pub artifacts: Vec<Artifact>,
}

struct Found {
    project: PathBuf,
    last_touched: i64,
    path: PathBuf,
    rule: &'static Rule,
}

pub fn scan(root: &Path, ctx: &Ctx) -> Vec<Project> {
    let found = Mutex::new(Vec::new());
    walk(root, 0, ctx, &found);
    let found = found.into_inner().unwrap_or_default();

    let sized: Vec<(Found, u64)> = found
        .into_par_iter()
        .map(|f| {
            let size = fsx::dir_size(&f.path, ctx);
            (f, size)
        })
        .filter(|(_, size)| *size > 0)
        .collect();

    let mut by_project: BTreeMap<PathBuf, Project> = BTreeMap::new();
    for (f, size) in sized {
        let project = by_project.entry(f.project.clone()).or_insert_with(|| Project {
            name: f.project.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            path: f.project.to_string_lossy().into_owned(),
            last_touched: f.last_touched,
            size: 0,
            artifacts: Vec::new(),
        });
        project.size += size;
        project.artifacts.push(Artifact {
            id: String::new(),
            dir: f.rule.dir.to_string(),
            tool: f.rule.tool.to_string(),
            path: f.path.to_string_lossy().into_owned(),
            size,
        });
    }

    let mut projects: Vec<Project> = by_project.into_values().collect();
    projects.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    let mut next = 0;
    for project in &mut projects {
        project.artifacts.sort_by_key(|a| std::cmp::Reverse(a.size));
        for artifact in &mut project.artifacts {
            artifact.id = format!("artifact#{next}");
            next += 1;
        }
    }
    projects
}

fn walk(dir: &Path, depth: usize, ctx: &Ctx, found: &Mutex<Vec<Found>>) {
    if depth > MAX_DEPTH || ctx.cancelled() {
        return;
    }
    let Ok(kids) = fsx::children(dir) else { return };
    ctx.note(dir);
    ctx.files.fetch_add(kids.len() as u64, std::sync::atomic::Ordering::Relaxed);

    let mut artifacts: Vec<(&Child, &'static Rule)> = Vec::new();
    let mut descend: Vec<&Child> = Vec::new();
    for kid in kids.iter().filter(|k| k.is_dir()) {
        if let Some(rule) = matching_rule(&kid.name, &kids) {
            artifacts.push((kid, rule));
        } else if !skip(&kid.name, depth) {
            descend.push(kid);
        }
    }

    if !artifacts.is_empty() {
        let artifact_names: HashSet<&str> = artifacts.iter().map(|(k, _)| k.name.as_str()).collect();
        let last_touched = kids
            .iter()
            .filter(|k| !artifact_names.contains(k.name.as_str()) && k.name != ".DS_Store")
            .map(|k| k.md.mtime())
            .max()
            .unwrap_or(0);
        if let Ok(mut out) = found.lock() {
            for (kid, rule) in artifacts {
                out.push(Found { project: dir.to_path_buf(), last_touched, path: kid.path.clone(), rule });
            }
        }
    }

    descend.par_iter().for_each(|kid| walk(&kid.path, depth + 1, ctx, found));
}

fn matching_rule(name: &str, siblings: &[Child]) -> Option<&'static Rule> {
    RULES.iter().find(|rule| {
        rule.dir == name
            && rule.markers.iter().any(|marker| match marker.strip_prefix("*.") {
                Some(ext) => siblings.iter().any(|s| fsx::extension(&s.name).as_deref() == Some(ext)),
                None => siblings.iter().any(|s| s.name == *marker && !s.is_dir()),
            })
    })
}

fn skip(name: &str, depth: usize) -> bool {
    name.starts_with('.')
        || name == "node_modules"
        || fsx::is_package(name)
        || (depth == 0 && SKIP_AT_HOME.contains(&name))
}

/// Permanently delete the artifacts with these ids. Each path is re-checked:
/// it must still be a directory a rule names, and pass the guard.
pub fn clean(
    projects: &mut Vec<Project>,
    ids: &HashSet<String>,
    guard: &Guard,
    tick: &(dyn Fn(usize, usize) + Sync),
) -> Outcome {
    let chosen: Vec<&Artifact> =
        projects.iter().flat_map(|p| p.artifacts.iter()).filter(|a| ids.contains(&a.id)).collect();
    let total = chosen.len();
    let done = std::sync::atomic::AtomicUsize::new(0);

    let results: Vec<(String, u64, Option<String>)> = chosen
        .par_iter()
        .map(|artifact| {
            let path = Path::new(&artifact.path);
            let named_by_rule =
                path.file_name().and_then(|n| n.to_str()).is_some_and(|n| RULES.iter().any(|r| r.dir == n));
            let result = if !named_by_rule {
                Err("refused: not a known build directory".to_string())
            } else {
                guard.destroy(path)
            };
            tick(done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1, total);
            match result {
                Ok(()) => (artifact.id.clone(), artifact.size, None),
                Err(e) => {
                    let left = fsx::dir_size(path, &Ctx::new());
                    (artifact.id.clone(), artifact.size.saturating_sub(left), Some(e))
                }
            }
        })
        .collect();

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
                if let Some(a) = chosen.iter().find(|a| a.id == id) {
                    outcome.failures.push(Failure { label: a.dir.clone(), path: a.path.clone(), error });
                }
            }
        }
    }

    for project in projects.iter_mut() {
        project.artifacts.retain(|a| !removed.contains(&a.id));
        project.size = project.artifacts.iter().map(|a| a.size).sum();
    }
    projects.retain(|p| !p.artifacts.is_empty());
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::io::Write;

    fn write(path: &Path, kb: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        File::create(path).unwrap().write_all(&vec![1; kb * 1024]).unwrap();
    }

    fn fake_home() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let home = fs::canonicalize(tmp.path()).unwrap().join("home");
        // A web app.
        write(&home.join("code/shop/package.json"), 1);
        write(&home.join("code/shop/src/index.ts"), 1);
        write(&home.join("code/shop/node_modules/left-pad/index.js"), 300);
        write(&home.join("code/shop/node_modules/left-pad/node_modules/x/package.json"), 1);
        write(&home.join("code/shop/.next/cache/blob"), 100);
        // A Rust crate.
        write(&home.join("code/tool/Cargo.toml"), 1);
        write(&home.join("code/tool/target/debug/tool"), 500);
        // A Laravel app.
        write(&home.join("Sites/blog/composer.json"), 1);
        write(&home.join("Sites/blog/vendor/laravel/framework/a.php"), 200);
        // Look-alikes that must be ignored.
        write(&home.join("Documents/shooting/target/bullseye.jpg"), 400);
        write(&home.join("code/goapp/go.mod"), 1);
        write(&home.join("code/goapp/vendor/dep/dep.go"), 400);
        write(&home.join("Library/thing/package.json"), 1);
        write(&home.join("Library/thing/node_modules/a/b.js"), 400);
        (tmp, home)
    }

    #[test]
    fn finds_artifacts_only_beside_their_marker() {
        let (_tmp, home) = fake_home();
        let projects = scan(&home, &Ctx::new());

        let names: Vec<_> = projects.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["tool", "shop", "blog"], "sorted by size");

        let shop = &projects[1];
        let dirs: Vec<_> = shop.artifacts.iter().map(|a| a.dir.as_str()).collect();
        assert_eq!(dirs, ["node_modules", ".next"], "nested node_modules is not listed separately");
        assert_eq!(shop.size, shop.artifacts.iter().map(|a| a.size).sum::<u64>());
        assert_eq!(projects[2].artifacts[0].tool, "Composer");

        let all: Vec<_> = projects.iter().flat_map(|p| &p.artifacts).map(|a| a.path.as_str()).collect();
        assert!(all.iter().all(|p| !p.contains("shooting") && !p.contains("goapp") && !p.contains("Library")));
    }

    #[test]
    fn cleans_selected_artifacts_and_keeps_sources() {
        let (_tmp, home) = fake_home();
        let mut projects = scan(&home, &Ctx::new());
        let ids: HashSet<String> = projects
            .iter()
            .filter(|p| p.name == "shop")
            .flat_map(|p| p.artifacts.iter().map(|a| a.id.clone()))
            .collect();

        let outcome = clean(&mut projects, &ids, &Guard::new(&home), &|_, _| {});
        assert_eq!(outcome.done, 2);
        assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);

        assert!(!home.join("code/shop/node_modules").exists());
        assert!(!home.join("code/shop/.next").exists());
        assert!(home.join("code/shop/src/index.ts").exists());
        assert!(home.join("code/shop/package.json").exists());
        assert!(home.join("code/tool/target/debug/tool").exists());
        assert!(projects.iter().all(|p| p.name != "shop"));
    }
}

use crate::config::{Config, Rule};
use crate::rules::{match_all, Match};
use anyhow::{Context, Result};
use notify::event::ModifyKind;
use notify::{EventKind, RecursiveMode, Watcher};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// Turns one changed path into the matches it can cause, without a walk.
pub struct Filter {
    roots: Vec<(PathBuf, usize)>,
    ignore: Vec<PathBuf>,
    prune: HashSet<String>,
    /// Markers and tag files: a new one makes its own dir worth a check.
    names: HashSet<String>,
    tags: HashSet<String>,
    rules: Vec<Rule>,
}

// FSEvents reports real paths (/private/var/…, not /var/…).
fn real(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

impl Filter {
    pub fn new(cfg: &Config) -> Self {
        Filter {
            roots: cfg
                .roots
                .iter()
                .map(|r| (real(&r.path), r.max_depth))
                .collect(),
            ignore: cfg.ignore.iter().map(|p| real(p)).collect(),
            prune: cfg.target_names(),
            names: cfg
                .rules
                .iter()
                .flat_map(|r| r.markers.iter().chain(&r.contains).cloned())
                .collect(),
            tags: cfg.tag_names(),
            rules: cfg.rules.clone(),
        }
    }

    pub fn matches(&self, p: &Path) -> Vec<Match> {
        let Some((rel, depth)) = self
            .roots
            .iter()
            .find_map(|(r, d)| Some((p.strip_prefix(r).ok()?, *d)))
        else {
            return vec![];
        };
        if self.ignore.iter().any(|i| p.starts_with(i)) {
            return vec![];
        }
        let names: Vec<&str> = rel.iter().filter_map(|c| c.to_str()).collect();
        let (Some((last, mut inside)), Some(parent)) = (names.split_last(), p.parent()) else {
            return vec![]; // the root itself
        };
        // A tag file counts in its own dir even when that dir is a target (a `.venv`).
        if self.tags.contains(*last) {
            inside = inside.split_last().map_or(inside, |(_, outer)| outer);
        }
        // Same bounds as a scan: not past max_depth, not in .git, not in a target.
        if names.len() > depth + 1
            || names.contains(&".git")
            || inside.iter().any(|n| self.prune.contains(*n))
        {
            return vec![];
        }
        if self.names.contains(*last) {
            match_all([parent], &self.rules)
        } else if p.is_dir() {
            // A new target (parent has the marker) or a tagged dir moved in.
            match_all([parent, p], &self.rules)
        } else {
            vec![]
        }
    }
}

/// Watch every root via FSEvents and call `on_match` for each match. Blocks.
pub fn watch(cfg: &Config, mut on_match: impl FnMut(&Match)) -> Result<()> {
    let filter = Filter::new(cfg);
    let (tx, rx) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(tx).context("starting FSEvents watcher")?;
    for root in &cfg.roots {
        if let Err(e) = watcher.watch(&root.path, RecursiveMode::Recursive) {
            eprintln!("warn: not watching {}: {}", root.path.display(), e);
        }
    }
    // shortcut: FSEvents rescan events (dropped history) are ignored, so a dir
    // made then can wait for the next restart's full scan. Add a rescan if seen in logs.
    for res in rx {
        match res {
            Ok(ev)
                if ev.kind.is_create()
                    || matches!(ev.kind, EventKind::Modify(ModifyKind::Name(_))) =>
            {
                for p in &ev.paths {
                    filter.matches(p).iter().for_each(&mut on_match);
                }
            }
            Ok(_) => {}
            Err(e) => eprintln!("warn: watch: {}", e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn filter_maps_paths_to_matches() {
        let d = tempdir().unwrap();
        let base = real(d.path());
        let proj = base.join("proj");
        fs::create_dir_all(proj.join("node_modules/pkg")).unwrap();
        fs::create_dir_all(proj.join(".git/objects")).unwrap();
        fs::create_dir_all(proj.join("venv")).unwrap();
        fs::write(proj.join("venv/pyvenv.cfg"), "").unwrap();
        fs::create_dir_all(proj.join(".venv/lib")).unwrap();
        fs::write(proj.join(".venv/pyvenv.cfg"), "").unwrap();
        fs::write(proj.join("src.rs"), "").unwrap();
        let yaml = format!("roots:\n  - path: {}\n    max_depth: 3\n", base.display());
        let f = Filter::new(&Config::from_yaml_str(&yaml).unwrap());
        let paths =
            |p: &Path| -> Vec<PathBuf> { f.matches(p).into_iter().map(|m| m.path).collect() };

        // New target dir: parent checked.
        assert_eq!(
            paths(&proj.join("node_modules")),
            vec![proj.join("node_modules")]
        );
        // New tag file: its dir matches itself.
        assert_eq!(
            paths(&proj.join("venv/pyvenv.cfg")),
            vec![proj.join("venv")]
        );
        // ...even when that dir is a target name with no marker beside it.
        assert_eq!(
            paths(&proj.join(".venv/pyvenv.cfg")),
            vec![proj.join(".venv")]
        );
        // Inside a target, inside .git, a plain file, outside roots: nothing.
        assert!(paths(&proj.join("node_modules/pkg")).is_empty());
        assert!(paths(&proj.join(".venv/lib")).is_empty());
        assert!(paths(&proj.join(".git/objects")).is_empty());
        assert!(paths(&proj.join("src.rs")).is_empty());
        assert!(paths(Path::new("/elsewhere/node_modules")).is_empty());
    }
}

use crate::config::{Config, Rule};
use crate::rules::{match_all, Match};
use anyhow::{Context, Result};
use notify::event::ModifyKind;
use notify::{EventKind, RecursiveMode, Watcher};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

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

/// After FSEvents drops events, wait this long so a burst of drops shares one scan.
const RESCAN_DELAY: Duration = Duration::from_secs(10);

/// Watch every root via FSEvents and call `on_match` for each match. Blocks.
/// `full_scan` runs once the watch is live (events from meanwhile queue up),
/// then every `every` and soon after FSEvents drops events, to catch what it missed.
pub fn watch(
    cfg: &Config,
    every: Duration,
    mut full_scan: impl FnMut() -> Result<()>,
    mut on_match: impl FnMut(&Match),
) -> Result<()> {
    let filter = Filter::new(cfg);
    let (tx, rx) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(tx).context("starting FSEvents watcher")?;
    for root in &cfg.roots {
        if let Err(e) = watcher.watch(&root.path, RecursiveMode::Recursive) {
            eprintln!("warn: not watching {}: {}", root.path.display(), e);
        }
    }
    full_scan()?;
    let mut next_scan = Instant::now() + every;
    loop {
        // Checked on every pass: a busy tree may never let recv time out.
        if Instant::now() >= next_scan {
            if let Err(e) = full_scan() {
                eprintln!("warn: watch: full scan: {}", e);
            }
            next_scan = Instant::now() + every;
        }
        match rx.recv_timeout(next_scan.saturating_duration_since(Instant::now())) {
            Ok(Ok(ev)) if ev.need_rescan() => {
                let soon = Instant::now() + RESCAN_DELAY;
                if next_scan > soon {
                    eprintln!("warn: watch: FSEvents dropped events, full scan in 10s");
                    next_scan = soon;
                }
            }
            Ok(Ok(ev))
                if ev.kind.is_create()
                    || matches!(ev.kind, EventKind::Modify(ModifyKind::Name(_))) =>
            {
                for p in &ev.paths {
                    filter.matches(p).iter().for_each(&mut on_match);
                }
            }
            Ok(Ok(_)) | Err(RecvTimeoutError::Timeout) => {}
            Ok(Err(e)) => eprintln!("warn: watch: {}", e),
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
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

    #[test]
    fn dir_made_during_startup_is_caught() {
        let d = tempdir().unwrap();
        let base = real(d.path());
        let nm = base.join("proj/node_modules");
        let yaml = format!("roots:\n  - path: {}\n", base.display());
        let cfg = Config::from_yaml_str(&yaml).unwrap();
        let (tx, rx) = mpsc::channel();
        let made = nm.clone();
        // watch() never returns; the thread ends with the test process.
        std::thread::spawn(move || {
            // A slow scan: FSEvents still reports events from just before a subscribe.
            let startup = || {
                fs::create_dir_all(&made)?;
                std::thread::sleep(std::time::Duration::from_secs(2));
                Ok(())
            };
            watch(&cfg, Duration::from_secs(3600), startup, |m| {
                tx.send(m.path.clone()).unwrap()
            })
        });
        let got = rx.recv_timeout(std::time::Duration::from_secs(10));
        assert_eq!(got.ok(), Some(nm));
    }

    #[test]
    fn full_scan_repeats_on_interval() {
        let d = tempdir().unwrap();
        let yaml = format!("roots:\n  - path: {}\n", real(d.path()).display());
        let cfg = Config::from_yaml_str(&yaml).unwrap();
        let (tx, rx) = mpsc::channel();
        // watch() never returns; the thread ends with the test process.
        std::thread::spawn(move || {
            let scan = || tx.send(()).map_err(Into::into);
            watch(&cfg, Duration::from_millis(100), scan, |_| {})
        });
        for _ in 0..3 {
            assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok());
        }
    }
}

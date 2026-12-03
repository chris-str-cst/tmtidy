use crate::config::Root;
use crate::rules::has_tag;
use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::PathBuf;
use walkdir::WalkDir;

/// Dirs found, plus paths we couldn't read due to EPERM. On macOS a
/// PermissionDenied on a dir you own signals TCC (Full Disk Access) gating —
/// e.g. ~/Documents, ~/Desktop. Callers surface `denied` as an FDA hint.
#[derive(Default)]
pub struct WalkOutcome {
    pub dirs: Vec<PathBuf>,
    pub denied: Vec<PathBuf>,
}

/// Yields every dir under `root`, parents before children. Build dirs are not
/// descended: a dir named in `prune_names` (a rule target; its parent's
/// match_dir finds it) or holding a file from `tag_names`. A target-named dir
/// is yielded only when tagged, so match_dir can match it by its content
/// (e.g. a `.venv` with no project marker next to it). `.git` and `ignore`d
/// paths are neither yielded nor descended.
pub fn walk_root(
    root: &Root,
    prune_names: &HashSet<String>,
    tag_names: &HashSet<String>,
    ignore: &HashSet<PathBuf>,
) -> WalkOutcome {
    let mut out = WalkOutcome::default();
    let mut walker = WalkDir::new(&root.path)
        .max_depth(root.max_depth)
        .into_iter()
        .filter_entry(|e| !ignore.contains(e.path()) && e.file_name() != ".git");
    while let Some(result) = walker.next() {
        match result {
            Ok(entry) => {
                if !entry.file_type().is_dir() {
                    continue;
                }
                let path = entry.path();
                let inner = entry.depth() > 0;
                let pruned = inner
                    && entry
                        .file_name()
                        .to_str()
                        .is_some_and(|n| prune_names.contains(n));
                let tagged = inner && tag_names.iter().any(|t| has_tag(path, t));
                if !pruned || tagged {
                    out.dirs.push(path.to_path_buf());
                }
                if pruned || tagged {
                    walker.skip_current_dir();
                }
            }
            Err(err) => {
                // EPERM reading a dir we own => TCC/Full Disk Access denial.
                // Anything else (a race delete, etc.) is swallowed as before.
                let denied = err
                    .io_error()
                    .map(|e| e.kind() == ErrorKind::PermissionDenied)
                    .unwrap_or(false);
                if denied {
                    if let Some(p) = err.path() {
                        out.denied.push(p.to_path_buf());
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Root;
    use std::collections::HashSet;
    use std::fs;
    use tempfile::tempdir;

    fn set(items: &[&str]) -> HashSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn prunes_build_dirs_and_skips_ignore_and_git() {
        let d = tempdir().unwrap();
        let base = d.path();
        fs::create_dir_all(base.join("proj/node_modules/deep")).unwrap();
        fs::create_dir_all(base.join("proj/src")).unwrap();
        fs::create_dir_all(base.join("proj/.git/objects")).unwrap();
        fs::create_dir_all(base.join("skip/inner")).unwrap();
        fs::create_dir_all(base.join("proj/venv/lib")).unwrap();
        fs::write(base.join("proj/venv/pyvenv.cfg"), "").unwrap();
        fs::create_dir_all(base.join("req/.venv/lib")).unwrap();
        fs::write(base.join("req/.venv/pyvenv.cfg"), "").unwrap();

        let root = Root {
            path: base.to_path_buf(),
            max_depth: 8,
        };
        let ignore: HashSet<PathBuf> = [base.join("skip")].into_iter().collect();

        let dirs = walk_root(
            &root,
            &set(&["node_modules", ".venv"]),
            &set(&["pyvenv.cfg"]),
            &ignore,
        )
        .dirs;

        // The parent holding the marker is yielded: match_dir inspects it.
        assert!(dirs.contains(&base.join("proj")));
        assert!(dirs.contains(&base.join("proj/src")));

        // A plain target is neither yielded nor descended.
        assert!(!dirs.contains(&base.join("proj/node_modules")));
        assert!(!dirs.contains(&base.join("proj/node_modules/deep")));
        // Tagged dirs are yielded (target-named or not), never descended.
        assert!(dirs.contains(&base.join("proj/venv")));
        assert!(!dirs.contains(&base.join("proj/venv/lib")));
        assert!(dirs.contains(&base.join("req/.venv")));
        assert!(!dirs.contains(&base.join("req/.venv/lib")));

        // .git and ignored subtrees fully absent.
        assert!(!dirs.iter().any(|p| p.ends_with(".git")));
        assert!(!dirs.contains(&base.join("proj/.git/objects")));
        assert!(!dirs.contains(&base.join("skip")));
        assert!(!dirs.contains(&base.join("skip/inner")));
    }

    #[test]
    #[cfg(unix)]
    fn unreadable_dir_is_reported_as_denied() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempdir().unwrap();
        let base = d.path();
        let locked = base.join("locked");
        fs::create_dir(&locked).unwrap();
        // chmod 000: owner (non-root) can no longer list it -> EPERM/EACCES,
        // which walkdir surfaces as ErrorKind::PermissionDenied. Same kind TCC
        // raises on a protected dir without Full Disk Access.
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();

        let root = Root {
            path: base.to_path_buf(),
            max_depth: 8,
        };
        let out = walk_root(&root, &HashSet::new(), &HashSet::new(), &HashSet::new());

        // Restore perms so tempdir cleanup can remove it.
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

        assert!(
            out.denied.iter().any(|p| p == &locked),
            "expected {:?} in denied, got {:?}",
            locked,
            out.denied
        );
    }
}

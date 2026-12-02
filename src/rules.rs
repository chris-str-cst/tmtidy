use crate::config::Rule;
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};

pub struct Match {
    pub path: PathBuf,
    pub rule: String,
}

const CACHEDIR_TAG: &str = "CACHEDIR.TAG";
const CACHEDIR_SIG: &[u8; 43] = b"Signature: 8a477f597d28d172789f06886806bc55";

/// True if `dir` holds the file `name`. A CACHEDIR.TAG only counts with the
/// standard signature, as the spec asks (https://bford.info/cachedir/).
pub fn has_tag(dir: &Path, name: &str) -> bool {
    let p = dir.join(name);
    if name != CACHEDIR_TAG {
        return p.is_file();
    }
    let mut head = [0u8; 43];
    std::fs::File::open(p)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok_and(|_| &head == CACHEDIR_SIG)
}

pub fn match_dir(dir: &Path, rules: &[Rule]) -> Vec<Match> {
    let mut out = Vec::new();
    for rule in rules {
        if rule.contains.iter().any(|f| has_tag(dir, f)) {
            out.push(Match {
                path: dir.to_path_buf(),
                rule: rule.name.clone(),
            });
        }
        // No markers = the targets match in every dir.
        let has_marker =
            rule.markers.is_empty() || rule.markers.iter().any(|m| dir.join(m).is_file());
        if !has_marker {
            continue;
        }
        for target in &rule.targets {
            let p = dir.join(target);
            if p.is_dir() {
                out.push(Match {
                    path: p,
                    rule: rule.name.clone(),
                });
            }
        }
    }
    out
}

/// match_dir over many dirs, each path once: the first rule to match it wins
/// (a parent's marker rule, since walks yield parents first).
pub fn match_all<'a>(dirs: impl IntoIterator<Item = &'a Path>, rules: &[Rule]) -> Vec<Match> {
    let mut seen = HashSet::new();
    dirs.into_iter()
        .flat_map(|d| match_dir(d, rules))
        .filter(|m| seen.insert(m.path.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Rule;
    use std::fs;
    use tempfile::tempdir;

    fn rule(name: &str, markers: &[&str], targets: &[&str]) -> Rule {
        Rule {
            name: name.into(),
            markers: markers.iter().map(|s| s.to_string()).collect(),
            targets: targets.iter().map(|s| s.to_string()).collect(),
            contains: vec![],
        }
    }

    fn tagged(name: &str, file: &str) -> Rule {
        Rule {
            contains: vec![file.into()],
            ..rule(name, &[], &[])
        }
    }

    #[test]
    fn matches_when_marker_present_and_target_dir_exists() {
        let d = tempdir().unwrap();
        fs::write(d.path().join("Cargo.toml"), "").unwrap();
        fs::create_dir(d.path().join("target")).unwrap();
        let rules = vec![rule("rust", &["Cargo.toml"], &["target"])];
        let m = match_dir(d.path(), &rules);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].path, d.path().join("target"));
        assert_eq!(m[0].rule, "rust");
    }

    #[test]
    fn no_match_without_marker() {
        let d = tempdir().unwrap();
        fs::create_dir(d.path().join("target")).unwrap(); // target but no Cargo.toml
        let rules = vec![rule("rust", &["Cargo.toml"], &["target"])];
        assert!(match_dir(d.path(), &rules).is_empty());
    }

    #[test]
    fn no_match_when_target_missing_or_is_file() {
        let d = tempdir().unwrap();
        fs::write(d.path().join("Cargo.toml"), "").unwrap();
        fs::write(d.path().join("target"), "").unwrap(); // a FILE named target
        let rules = vec![rule("rust", &["Cargo.toml"], &["target"])];
        assert!(match_dir(d.path(), &rules).is_empty());
    }

    #[test]
    fn markerless_rule_matches_anywhere() {
        let d = tempdir().unwrap();
        fs::create_dir(d.path().join("node_modules")).unwrap();
        let rules = vec![rule("node_modules", &[], &["node_modules"])];
        let m = match_dir(d.path(), &rules);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].path, d.path().join("node_modules"));
    }

    #[test]
    fn dir_with_tag_file_matches_itself() {
        let d = tempdir().unwrap();
        fs::write(d.path().join("pyvenv.cfg"), "home = /usr/bin\n").unwrap();
        let m = match_dir(d.path(), &[tagged("venv", "pyvenv.cfg")]);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].path, d.path());
        assert_eq!(m[0].rule, "venv");
    }

    #[test]
    fn cachedir_tag_needs_signature() {
        let rules = [tagged("cachedir", CACHEDIR_TAG)];
        let good = tempdir().unwrap();
        fs::write(
            good.path().join(CACHEDIR_TAG),
            "Signature: 8a477f597d28d172789f06886806bc55\n# made by cargo\n",
        )
        .unwrap();
        assert_eq!(match_dir(good.path(), &rules).len(), 1);

        let bad = tempdir().unwrap();
        fs::write(bad.path().join(CACHEDIR_TAG), "not a cache\n").unwrap();
        assert!(match_dir(bad.path(), &rules).is_empty());
    }

    #[test]
    fn match_all_keeps_first_rule_per_path() {
        let d = tempdir().unwrap();
        let venv = d.path().join(".venv");
        fs::create_dir(&venv).unwrap();
        fs::write(d.path().join("pyproject.toml"), "").unwrap();
        fs::write(venv.join("pyvenv.cfg"), "").unwrap();
        let rules = vec![
            rule("python", &["pyproject.toml"], &[".venv"]),
            tagged("venv", "pyvenv.cfg"),
        ];
        let m = match_all([d.path(), venv.as_path()], &rules);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].rule, "python");
    }
}

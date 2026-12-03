use crate::config::Rule;

pub fn default_rules() -> Vec<Rule> {
    fn r(name: &str, markers: &[&str], targets: &[&str]) -> Rule {
        Rule {
            name: name.into(),
            markers: markers.iter().map(|s| s.to_string()).collect(),
            targets: targets.iter().map(|s| s.to_string()).collect(),
            contains: vec![],
        }
    }
    // A dir that identifies itself by a file inside it; no project marker needed.
    fn tagged(name: &str, file: &str) -> Rule {
        Rule {
            contains: vec![file.into()],
            ..r(name, &[], &[])
        }
    }
    vec![
        r("rust", &["Cargo.toml"], &["target"]),
        r(
            "node",
            &["package.json"],
            &["node_modules", ".next", "dist"],
        ),
        r(
            "python",
            &["pyproject.toml", "setup.py"],
            &[".venv", "__pycache__", "build"],
        ),
        // Go's build cache is global (~/Library/Caches/go-build), so there's
        // nothing to exclude per-project.
        r("go", &["go.mod"], &[]),
        // Real Xcode DerivedData lives at ~/Library/Developer/Xcode/DerivedData
        // (global, out of scope for per-project rules). This rule matches
        // SwiftPM's local .build dir instead.
        r("swiftpm", &["Package.swift"], &[".build"]),
        r(
            "gradle",
            &["build.gradle", "build.gradle.kts"],
            &["build", ".gradle"],
        ),
        r("maven", &["pom.xml"], &["target"]),
        // .terraform.lock.hcl is written by `init` alongside the .terraform
        // provider/module cache; also covers OpenTofu (same dir + lockfile).
        r("terraform", &[".terraform.lock.hcl"], &[".terraform"]),
        r(
            "terragrunt",
            &["terragrunt.hcl", "root.hcl"],
            &[".terragrunt-cache"],
        ),
        // No markers: any node_modules, even without a package.json next to it.
        r("node_modules", &[], &["node_modules"]),
        // venv, virtualenv and uv all write pyvenv.cfg, whatever the dir is named.
        tagged("venv", "pyvenv.cfg"),
        // https://bford.info/cachedir/ — Cargo's target has one, among others.
        tagged("cachedir", "CACHEDIR.TAG"),
    ]
}

//! Documentation and release-contract checks.
//!
//! These tests keep the human-facing surfaces honest: every relative link in
//! the README/docs must resolve, stale product language must stay out, the six
//! release assets must agree across `release-targets.json`, installers and npm
//! platform packages, and CONTRIBUTING must describe the checks CI actually
//! runs.
//!
//! The test is dependency-free (std only). Checks that depend on artifacts
//! owned by the release tooling skip gracefully while those files do not exist
//! yet, so a partially landed workspace still reports useful information.

use std::fs;
use std::path::{Path, PathBuf};

const RELEASE_ASSETS: [&str; 6] = [
    "enva-linux-x86_64",
    "enva-linux-aarch64",
    "enva-macos-x86_64",
    "enva-macos-aarch64",
    "enva-windows-x86_64.exe",
    "enva-windows-aarch64.exe",
];

const RELEASE_TRIPLES: [&str; 6] = [
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-apple-darwin",
    "aarch64-apple-darwin",
    "x86_64-pc-windows-msvc",
    "aarch64-pc-windows-msvc",
];

const RELEASE_RUNNERS: [&str; 6] = [
    "ubuntu-latest",
    "ubuntu-24.04-arm",
    "macos-15-intel",
    "macos-15",
    "windows-latest",
    "windows-11-arm",
];

const NPM_PLATFORM_PACKAGES: [&str; 6] = [
    "npm/enva-linux-x64/package.json",
    "npm/enva-linux-arm64/package.json",
    "npm/enva-darwin-x64/package.json",
    "npm/enva-darwin-arm64/package.json",
    "npm/enva-win32-x64/package.json",
    "npm/enva-win32-arm64/package.json",
];

const STALE_STRINGS: [&str; 6] = [
    "RustWebAppCommon",
    "/home/agent",
    "common_alignment",
    "migration_adoption",
    "Click",
    "shell hook",
];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/ parent")
        .parent()
        .expect("workspace root")
        .to_path_buf()
}

fn read_file(root: &Path, relative: &str) -> String {
    fs::read_to_string(root.join(relative))
        .unwrap_or_else(|error| panic!("failed to read {relative}: {error}"))
}

fn optional_file(root: &Path, relative: &str) -> Option<String> {
    fs::read_to_string(root.join(relative)).ok()
}

/// README plus every Markdown file under docs/ (recursively).
fn markdown_files(root: &Path) -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    let readme = root.join("README.md");
    if let Ok(content) = fs::read_to_string(&readme) {
        files.push((PathBuf::from("README.md"), content));
    }
    collect_markdown(root, Path::new("docs"), &mut files);
    files
}

fn collect_markdown(root: &Path, relative_dir: &Path, out: &mut Vec<(PathBuf, String)>) {
    let dir = root.join(relative_dir);
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let relative = relative_dir.join(entry.file_name());
        if path.is_dir() {
            collect_markdown(root, &relative, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("md") {
            if let Ok(content) = fs::read_to_string(&path) {
                out.push((relative, content));
            }
        }
    }
}

/// Extracts relative Markdown link targets from one document, skipping fenced
/// code blocks, external URLs, in-page anchors, and absolute paths.
fn relative_links(content: &str) -> Vec<String> {
    let mut links = Vec::new();
    let mut in_fence = false;
    for line in content.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let bytes = line.as_bytes();
        let mut index = 0;
        while let Some(found) = line[index..].find("](") {
            let start = index + found + 2;
            let Some(close) = line[start..].find(')') else {
                break;
            };
            let mut target = line[start..start + close].trim();
            if let Some(stripped) = target.strip_prefix('<') {
                if let Some(end) = stripped.find('>') {
                    target = &stripped[..end];
                }
            } else if let Some(space) = target.find(char::is_whitespace) {
                target = &target[..space];
            }
            let target = target.trim();
            let is_external = target.starts_with("http://")
                || target.starts_with("https://")
                || target.starts_with("mailto:")
                || target.starts_with('#')
                || target.starts_with('/');
            if !target.is_empty() && !is_external {
                let without_anchor = target.split('#').next().unwrap_or(target);
                if !without_anchor.is_empty() && !without_anchor.contains('{') {
                    links.push(without_anchor.to_string());
                }
            }
            index = start + close + 1;
            if index >= bytes.len() {
                break;
            }
        }
    }
    links
}

#[test]
fn readme_and_docs_relative_links_resolve() {
    let root = repo_root();
    let mut failures = Vec::new();
    let mut checked = 0usize;

    for (relative, content) in markdown_files(&root) {
        let parent = relative.parent().unwrap_or(Path::new(""));
        for target in relative_links(&content) {
            let resolved = parent.join(&target);
            checked += 1;
            if !root.join(&resolved).exists() {
                failures.push(format!(
                    "{} -> {target} (resolved: {})",
                    relative.display(),
                    resolved.display()
                ));
            }
        }
    }

    assert!(
        checked > 20,
        "expected many documentation links, found {checked}"
    );
    assert!(
        failures.is_empty(),
        "relative documentation links do not resolve:\n{}",
        failures.join("\n")
    );
}

#[test]
fn readme_and_docs_use_current_product_language() {
    let root = repo_root();
    let mut failures = Vec::new();
    for (relative, content) in markdown_files(&root) {
        for stale in STALE_STRINGS {
            if content.contains(stale) {
                failures.push(format!(
                    "{} contains stale string {stale:?}",
                    relative.display()
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "stale product language remains:\n{}",
        failures.join("\n")
    );
}

#[test]
fn stale_design_docs_and_rule_compiler_are_removed() {
    let root = repo_root();
    for path in ["docs/design", "docs/assets/screenshots", ".rules"] {
        assert!(
            !root.join(path).exists(),
            "{path} should not exist after the docs cleanup"
        );
    }
    assert!(
        !root
            .join("crates/enva/tests/reimplementation_oracle.rs")
            .exists(),
        "reimplementation_oracle.rs was replaced by release_contract.rs"
    );
}

#[test]
fn readme_documents_six_platforms() {
    let root = repo_root();
    let readme = read_file(&root, "README.md");
    for asset in RELEASE_ASSETS {
        assert!(
            readme.contains(asset),
            "README must document release asset {asset}"
        );
    }
    for os in ["Linux", "macOS", "Windows"] {
        assert!(readme.contains(os), "README must mention {os}");
    }
}

fn json_string_values(text: &str, key: &str) -> Vec<String> {
    let mut values = Vec::new();
    let needle = format!("\"{key}\"");
    let mut rest = text;
    while let Some(found) = rest.find(&needle) {
        rest = &rest[found + needle.len()..];
        let trimmed = rest.trim_start();
        let Some(after_colon) = trimmed.strip_prefix(':') else {
            continue;
        };
        let trimmed = after_colon.trim_start();
        let Some(after_quote) = trimmed.strip_prefix('"') else {
            continue;
        };
        let Some(end) = after_quote.find('"') else {
            break;
        };
        values.push(after_quote[..end].to_string());
        rest = &after_quote[end + 1..];
    }
    values
}

#[test]
fn release_targets_contract_matches_installers_and_npm() {
    let root = repo_root();
    let Some(targets_text) = optional_file(&root, "release-targets.json") else {
        eprintln!(
            "skipping release-targets.json assertions: the file does not exist yet (release tooling owns it)"
        );
        return;
    };

    let assets = json_string_values(&targets_text, "asset");
    assert_eq!(
        assets, RELEASE_ASSETS,
        "release-targets.json assets must be exactly the six expected asset names in order"
    );

    let triples = json_string_values(&targets_text, "triple");
    assert_eq!(
        triples, RELEASE_TRIPLES,
        "release-targets.json triples must match the six supported targets"
    );

    let runners = json_string_values(&targets_text, "runner");
    assert_eq!(
        runners, RELEASE_RUNNERS,
        "release-targets.json runners must be the current native GitHub-hosted runner labels"
    );

    let os_values = json_string_values(&targets_text, "os");
    assert_eq!(
        os_values,
        ["linux", "linux", "macos", "macos", "windows", "windows"]
    );
    let arch_values = json_string_values(&targets_text, "arch");
    assert_eq!(
        arch_values,
        ["x86_64", "aarch64", "x86_64", "aarch64", "x86_64", "aarch64"]
    );

    // The build release script and CI must consume the target manifest rather
    // than duplicating the list.
    let mut consumers: Vec<String> = Vec::new();
    for relative in [
        ".github/workflows/release.yml",
        "scripts/package-release.sh",
    ] {
        if let Some(content) = optional_file(&root, relative) {
            consumers.push(content);
        }
    }
    if let Ok(entries) = fs::read_dir(root.join("scripts")) {
        for entry in entries.flatten() {
            let path = entry.path();
            let is_script = matches!(
                path.extension().and_then(|ext| ext.to_str()),
                Some("sh") | Some("ps1") | Some("py")
            );
            if !is_script {
                continue;
            }
            let relative = format!("scripts/{}", entry.file_name().to_string_lossy());
            if let Some(content) = optional_file(&root, &relative) {
                consumers.push(content);
            }
        }
    }
    assert!(
        consumers
            .iter()
            .any(|content| content.contains("release-targets.json")),
        "release workflow/scripts must derive targets from release-targets.json"
    );

    for relative in NPM_PLATFORM_PACKAGES {
        assert!(
            root.join(relative).exists(),
            "missing npm platform package manifest {relative}"
        );
    }

    assert!(
        !root.join("build.sh").exists(),
        "build.sh was replaced by scripts/package-release.sh"
    );
    assert!(
        !root.join("scripts/test-macos.sh").exists(),
        "scripts/test-macos.sh was replaced by per-target smoke scripts"
    );
}

#[test]
fn installers_reference_the_release_asset_names() {
    let root = repo_root();

    let unix = read_file(&root, "scripts/install.sh");
    for asset in [
        "enva-linux-x86_64",
        "enva-linux-aarch64",
        "enva-macos-x86_64",
        "enva-macos-aarch64",
    ] {
        assert!(unix.contains(asset), "install.sh must reference {asset}");
    }
    assert!(
        unix.contains("SHA256SUMS"),
        "install.sh must verify the SHA256SUMS manifest"
    );
    assert!(
        unix.contains("install.ps1"),
        "install.sh must redirect Windows shells to install.ps1"
    );

    let windows = read_file(&root, "scripts/install.ps1");
    for asset in ["enva-windows-x86_64.exe", "enva-windows-aarch64.exe"] {
        assert!(
            windows.contains(asset),
            "install.ps1 must reference {asset}"
        );
    }
    assert!(
        windows.to_ascii_lowercase().contains("sha256sums"),
        "install.ps1 must verify the SHA256SUMS manifest"
    );
    assert!(
        windows.contains("Get-FileHash"),
        "install.ps1 must compute SHA-256 via Get-FileHash"
    );
}

#[test]
fn contributing_describes_the_real_ci_gates() {
    let root = repo_root();
    let contributing = read_file(&root, "CONTRIBUTING.md");

    for gate in [
        "cargo fmt --all -- --check",
        "cargo clippy --workspace --all-targets -- -D warnings",
        "cargo test --workspace --all-targets",
        "cargo deny check",
        "cargo bench --workspace --no-run",
        "cargo-llvm-cov",
        "llvm-tools-preview",
        "scripts/check-coverage.sh",
    ] {
        assert!(
            contributing.contains(gate),
            "CONTRIBUTING.md must document the CI gate {gate:?}"
        );
    }

    let lower = contributing.to_ascii_lowercase();
    for os in ["linux", "macos", "windows"] {
        assert!(
            lower.contains(os),
            "CONTRIBUTING.md must describe the multi-OS CI matrix ({os})"
        );
    }
    assert!(
        !lower.contains("htmlhint-only"),
        "CONTRIBUTING.md must not describe HTML linting as the only gate"
    );

    let template = read_file(&root, ".github/PULL_REQUEST_TEMPLATE.md");
    for gate in [
        "cargo fmt --all -- --check",
        "cargo clippy --workspace --all-targets -- -D warnings",
        "cargo test --workspace --all-targets",
        "cargo deny check",
        "cargo bench --workspace --no-run",
    ] {
        assert!(
            template.contains(gate),
            "PR template must list the CI gate {gate:?}"
        );
    }
}

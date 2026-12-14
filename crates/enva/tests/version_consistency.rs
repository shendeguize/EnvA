use std::fs;
use std::path::PathBuf;

fn repository_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|path| path.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn read_package_version() -> String {
    let manifest = fs::read_to_string(repository_root().join("Cargo.toml"))
        .expect("read workspace Cargo.toml");
    manifest
        .lines()
        .find_map(|line| {
            let value = line.strip_prefix("version = \"")?;
            value.strip_suffix('"').map(str::to_owned)
        })
        .expect("workspace version")
}

#[test]
fn release_surfaces_use_workspace_version() {
    let root = repository_root();
    let version = read_package_version();

    // The internal path dependency pins enva-core's published version; release
    // bumps must update it or Cargo cannot resolve the workspace.
    let enva_manifest = fs::read_to_string(root.join("crates/enva/Cargo.toml"))
        .expect("read crates/enva/Cargo.toml");
    let internal_dep =
        format!("enva-core = {{ path = \"../enva-core\", version = \"{version}\" }}");
    assert!(
        enva_manifest.contains(&internal_dep),
        "crates/enva/Cargo.toml enva-core dependency is not pinned to {version}"
    );

    for relative in [
        "site/index.html",
        "site/demo.html",
        "site/assets/readme-banner.svg",
        "crates/enva/web/index.html",
    ] {
        let content =
            fs::read_to_string(root.join(relative)).unwrap_or_else(|_| panic!("read {relative}"));
        assert!(
            content.contains(&version),
            "{relative} does not contain {version}"
        );
    }

    let npm_root = root.join("npm");
    let mut manifests: Vec<PathBuf> = fs::read_dir(&npm_root)
        .expect("read npm directory")
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let manifest = entry.path().join("package.json");
            manifest.is_file().then_some(manifest)
        })
        .collect();
    manifests.sort();
    assert!(
        manifests.len() >= 7,
        "expected the main package plus six platform packages, found {}",
        manifests.len()
    );

    for manifest in manifests {
        let relative = manifest
            .strip_prefix(&root)
            .unwrap_or(&manifest)
            .display()
            .to_string();
        let content = fs::read_to_string(&manifest).unwrap_or_else(|_| panic!("read {relative}"));
        let package: serde_json::Value =
            serde_json::from_str(&content).unwrap_or_else(|_| panic!("parse {relative}"));
        assert_eq!(
            package.get("version").and_then(serde_json::Value::as_str),
            Some(version.as_str()),
            "{relative} version is out of sync"
        );
    }
}

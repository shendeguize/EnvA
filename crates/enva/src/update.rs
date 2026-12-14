use std::fmt::Write as _;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use std::io::Read as _;

use semver::Version;
use serde::Deserialize;
use serde::Serialize;
use sha2::{Digest, Sha256};
use thiserror::Error;
use ureq::Agent;

const API_BASE: &str = "https://api.github.com";
/// Default release repository for local builds. Release builds set
/// `ENVA_RELEASE_REPO` at compile time so binaries from a fork update from the
/// fork they were published in.
const DEFAULT_RELEASE_REPO: &str = "shendeguize/EnvA";
const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Serialize)]
pub struct UpdateCheck {
    pub current_version: String,
    pub target_version: String,
    pub release_url: String,
    pub asset_name: String,
    pub needs_update: bool,
}

#[derive(Debug, Clone)]
pub struct UpdateResult {
    pub updated_version: String,
}

#[derive(Debug, Clone)]
pub enum UpdateOutcome {
    Updated(UpdateResult),
    AlreadyUpToDate { current_version: String },
}

#[derive(Debug, Error)]
pub enum UpdateError {
    #[error("unsupported platform '{os}-{arch}' for self-update")]
    UnsupportedPlatform { os: String, arch: String },
    #[error("failed to contact GitHub Releases API: {source}")]
    Network {
        #[source]
        source: Box<ureq::Error>,
    },
    #[error("release not found: {tag}")]
    ReleaseNotFound { tag: String },
    #[error("GitHub API returned {status} for {url}")]
    ApiStatus { status: u16, url: String },
    #[error("release {tag} does not contain asset '{asset_name}'")]
    AssetMissing { tag: String, asset_name: String },
    #[error("download verification failed: {details}")]
    Verification { details: String },
    #[error("refusing to downgrade from {current} to {target} without --force")]
    DowngradeRequiresForce { current: String, target: String },
    #[error("failed to replace '{path}': permission denied ({source})")]
    PermissionDenied {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("I/O error while updating '{path}': {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid release payload: {details}")]
    InvalidPayload { details: String },
    #[cfg(target_os = "macos")]
    #[error("failed to ad-hoc sign updated binary '{path}': {details}")]
    Signing { path: String, details: String },
}

impl UpdateError {
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Network { .. } | Self::ApiStatus { .. } => 4,
            Self::ReleaseNotFound { .. } => 5,
            Self::AssetMissing { .. } => 6,
            Self::PermissionDenied { .. } => 7,
            Self::Verification { .. } => 8,
            Self::UnsupportedPlatform { .. }
            | Self::DowngradeRequiresForce { .. }
            | Self::InvalidPayload { .. }
            | Self::Io { .. } => 1,
            #[cfg(target_os = "macos")]
            Self::Signing { .. } => 1,
        }
    }
}

#[derive(Debug, Deserialize, Clone)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Debug, Deserialize, Clone)]
struct Release {
    tag_name: String,
    html_url: String,
    assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone)]
struct ResolvedRelease {
    release: Release,
    asset: ReleaseAsset,
    current_version: Version,
    target_version: Version,
}

pub fn check_for_update(version: Option<&str>) -> Result<UpdateCheck, UpdateError> {
    let resolved = resolve_release(version)?;
    Ok(UpdateCheck {
        current_version: format_version(&resolved.current_version),
        target_version: format_version(&resolved.target_version),
        release_url: resolved.release.html_url,
        asset_name: resolved.asset.name,
        needs_update: resolved.target_version > resolved.current_version,
    })
}

pub fn update_binary(version: Option<&str>, force: bool) -> Result<UpdateOutcome, UpdateError> {
    let binary_path = current_executable_path()?;
    if !force && is_npm_managed_path(&binary_path) {
        eprintln!(
            "Warning: this Enva binary is managed by npm. Prefer `npm update -g @shendeguize/enva`; \
             use `enva update --force` only when you intentionally want to replace it directly."
        );
    }

    let resolved = resolve_release(version)?;
    if !force {
        if resolved.target_version == resolved.current_version {
            return Ok(UpdateOutcome::AlreadyUpToDate {
                current_version: format_version(&resolved.current_version),
            });
        }
        if resolved.target_version < resolved.current_version {
            return Err(UpdateError::DowngradeRequiresForce {
                current: format_version(&resolved.current_version),
                target: format_version(&resolved.target_version),
            });
        }
    }

    let client = http_client();
    let bytes = download_verified_asset(&client, &resolved.release, &resolved.asset)?;
    atomically_replace_binary(&binary_path, &bytes)?;

    Ok(UpdateOutcome::Updated(UpdateResult {
        updated_version: format_version(&resolved.target_version),
    }))
}

fn resolve_release(version: Option<&str>) -> Result<ResolvedRelease, UpdateError> {
    let client = http_client();
    let asset_name = platform_asset_name()?;
    let current_version = parse_version(CURRENT_VERSION)?;
    let requested_tag = version.map(normalize_tag);
    let release = if let Some(ref tag) = requested_tag {
        fetch_release_by_tag(&client, tag)?
    } else {
        fetch_latest_release(&client)?
    };
    let target_version = parse_tag_version(&release.tag_name)?;
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == asset_name)
        .cloned()
        .ok_or_else(|| UpdateError::AssetMissing {
            tag: release.tag_name.clone(),
            asset_name: asset_name.clone(),
        })?;

    Ok(ResolvedRelease {
        release,
        asset,
        current_version,
        target_version,
    })
}

/// Release repository: `ENVA_UPDATE_REPO` (runtime override) or the
/// `ENVA_RELEASE_REPO` value embedded at build time, falling back to the
/// default project repository.
fn release_repo() -> String {
    std::env::var("ENVA_UPDATE_REPO")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| option_env!("ENVA_RELEASE_REPO").map(str::to_owned))
        .unwrap_or_else(|| DEFAULT_RELEASE_REPO.to_string())
}

fn fetch_latest_release(client: &Agent) -> Result<Release, UpdateError> {
    let url = format!("{}/repos/{}/releases/latest", api_base(), release_repo());
    fetch_release(client, &url, "latest".to_string())
}

fn fetch_release_by_tag(client: &Agent, tag: &str) -> Result<Release, UpdateError> {
    let url = format!(
        "{}/repos/{}/releases/tags/{tag}",
        api_base(),
        release_repo()
    );
    fetch_release(client, &url, tag.to_string())
}

fn fetch_release(client: &Agent, url: &str, tag: String) -> Result<Release, UpdateError> {
    let response = match client.get(url).call() {
        Ok(response) => response,
        Err(ureq::Error::Status(404, _)) => {
            return Err(UpdateError::ReleaseNotFound { tag });
        }
        Err(ureq::Error::Status(status, _)) => {
            return Err(UpdateError::ApiStatus {
                status,
                url: url.to_string(),
            });
        }
        Err(source) => {
            return Err(UpdateError::Network {
                source: Box::new(source),
            })
        }
    };

    let body = response.into_string().map_err(|source| UpdateError::Io {
        path: url.to_string(),
        source,
    })?;
    serde_json::from_str::<Release>(&body).map_err(|err| UpdateError::InvalidPayload {
        details: err.to_string(),
    })
}

/// Downloads the release asset and verifies it against the release's
/// `SHA256SUMS` manifest when present. GitHub's per-asset `digest` (and the
/// declared size) remain as fallbacks for older releases.
fn download_verified_asset(
    client: &Agent,
    release: &Release,
    asset: &ReleaseAsset,
) -> Result<Vec<u8>, UpdateError> {
    let bytes = download_asset(client, asset)?;
    if let Some(sums_asset) = release
        .assets
        .iter()
        .find(|candidate| candidate.name == "SHA256SUMS")
    {
        let manifest = download_asset(client, sums_asset)?;
        let expected = checksum_for_asset(&manifest, &asset.name).ok_or_else(|| {
            UpdateError::Verification {
                details: format!(
                    "SHA256SUMS for release {} has no entry for {}",
                    release.tag_name, asset.name
                ),
            }
        })?;
        verify_sha256(&bytes, &expected)?;
    }
    Ok(bytes)
}

/// Extracts the lowercase hex digest for `asset_name` from a `SHA256SUMS`
/// manifest (`<hex>  <name>` or `<hex> *<name>` lines).
fn checksum_for_asset(manifest: &[u8], asset_name: &str) -> Option<String> {
    let text = std::str::from_utf8(manifest).ok()?;
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        let Some(digest) = fields.next() else {
            continue;
        };
        let Some(name) = fields.next() else {
            continue;
        };
        if digest.len() == 64 && name.trim_start_matches('*') == asset_name {
            return Some(digest.to_ascii_lowercase());
        }
    }
    None
}

fn verify_sha256(bytes: &[u8], expected_hex: &str) -> Result<(), UpdateError> {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let mut actual = String::with_capacity(64);
    for byte in hasher.finalize() {
        let _ = write!(&mut actual, "{byte:02x}");
    }
    if actual != expected_hex.to_ascii_lowercase() {
        return Err(UpdateError::Verification {
            details: format!("sha256 mismatch (expected {expected_hex}, got {actual})"),
        });
    }
    Ok(())
}

fn download_asset(client: &Agent, asset: &ReleaseAsset) -> Result<Vec<u8>, UpdateError> {
    let response = match client
        .get(&asset.browser_download_url)
        .set("Accept", "application/octet-stream")
        .call()
    {
        Ok(response) => response,
        Err(ureq::Error::Status(status, _)) => {
            return Err(UpdateError::ApiStatus {
                status,
                url: asset.browser_download_url.clone(),
            });
        }
        Err(source) => {
            return Err(UpdateError::Network {
                source: Box::new(source),
            })
        }
    };

    let mut bytes = Vec::with_capacity(asset.size as usize);
    response
        .into_reader()
        .read_to_end(&mut bytes)
        .map_err(|source| UpdateError::Io {
            path: asset.name.clone(),
            source,
        })?;
    if bytes.len() as u64 != asset.size {
        return Err(UpdateError::Verification {
            details: format!(
                "expected {} bytes for {}, downloaded {} bytes",
                asset.size,
                asset.name,
                bytes.len(),
            ),
        });
    }

    if let Some(digest) = asset.digest.as_deref() {
        verify_digest(&bytes, digest)?;
    }

    Ok(bytes)
}

fn verify_digest(bytes: &[u8], digest: &str) -> Result<(), UpdateError> {
    let Some(expected) = digest.strip_prefix("sha256:") else {
        return Err(UpdateError::Verification {
            details: format!("unsupported digest format '{digest}'"),
        });
    };

    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let mut actual = String::with_capacity(expected.len());
    for byte in hasher.finalize() {
        let _ = write!(&mut actual, "{byte:02x}");
    }

    if actual != expected {
        return Err(UpdateError::Verification {
            details: format!("sha256 mismatch (expected {expected}, got {actual})"),
        });
    }

    Ok(())
}

fn atomically_replace_binary(target_path: &Path, bytes: &[u8]) -> Result<(), UpdateError> {
    let target_display = target_path.display().to_string();
    let parent = target_path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|source| map_io_error(target_display.clone(), source))?;

    cleanup_stale_backups(target_path);

    let mut temp_file = tempfile::NamedTempFile::new_in(parent)
        .map_err(|source| map_io_error(target_display.clone(), source))?;
    temp_file
        .write_all(bytes)
        .map_err(|source| map_io_error(target_display.clone(), source))?;
    temp_file
        .flush()
        .map_err(|source| map_io_error(target_display.clone(), source))?;
    temp_file
        .as_file()
        .sync_all()
        .map_err(|source| map_io_error(target_display.clone(), source))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if target_path.exists() {
            fs::metadata(target_path)
                .map(|metadata| metadata.permissions().mode())
                .unwrap_or(0o755)
        } else {
            0o755
        };
        fs::set_permissions(temp_file.path(), fs::Permissions::from_mode(mode))
            .map_err(|source| map_io_error(target_display.clone(), source))?;
        #[cfg(target_os = "macos")]
        if macho_magic(bytes) {
            adhoc_sign(temp_file.path())?;
        }
        temp_file
            .persist(target_path)
            .map_err(|error| map_io_error(target_display, error.error))?;
    }

    #[cfg(windows)]
    {
        replace_running_binary(target_path, temp_file)
            .map_err(|source| map_io_error(target_display, source))?;
    }

    Ok(())
}

#[cfg(target_os = "macos")]
fn macho_magic(bytes: &[u8]) -> bool {
    matches!(
        bytes.get(..4),
        Some([0xcf, 0xfa, 0xed, 0xfe])
            | Some([0xce, 0xfa, 0xed, 0xfe])
            | Some([0xfe, 0xed, 0xfa, 0xcf])
            | Some([0xfe, 0xed, 0xfa, 0xce])
            | Some([0xca, 0xfe, 0xba, 0xbe])
            | Some([0xbe, 0xba, 0xfe, 0xca])
    )
}

/// Ad-hoc sign the replacement before it is persisted. A downloaded Mach-O
/// without a fresh signature can fail to respawn under launchd with a code
/// signing error even though the bytes are intact.
#[cfg(target_os = "macos")]
fn adhoc_sign(path: &Path) -> Result<(), UpdateError> {
    let output = std::process::Command::new("/usr/bin/codesign")
        .args(["--force", "--sign", "-"])
        .arg(path)
        .output()
        .map_err(|source| UpdateError::Signing {
            path: path.display().to_string(),
            details: source.to_string(),
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(UpdateError::Signing {
            path: path.display().to_string(),
            details: if stderr.trim().is_empty() {
                format!("codesign exited with {}", output.status)
            } else {
                stderr.trim().to_string()
            },
        });
    }
    let verify = std::process::Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict"])
        .arg(path)
        .output()
        .map_err(|source| UpdateError::Signing {
            path: path.display().to_string(),
            details: source.to_string(),
        })?;
    if verify.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&verify.stderr);
    Err(UpdateError::Signing {
        path: path.display().to_string(),
        details: if stderr.trim().is_empty() {
            format!("codesign --verify exited with {}", verify.status)
        } else {
            stderr.trim().to_string()
        },
    })
}

/// Removes backups left behind by a previous Windows self-update.
fn cleanup_stale_backups(target_path: &Path) {
    let Some(parent) = target_path.parent() else {
        return;
    };
    let Some(name) = target_path.file_name().and_then(|value| value.to_str()) else {
        return;
    };
    let prefix = format!("{name}.old-");
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let file_name = file_name.to_string_lossy();
        if file_name.starts_with(&prefix) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Windows cannot overwrite a running executable in place. Rename the running
/// image out of the way first, move the new binary into place, then delete the
/// backup once the OS releases it.
#[cfg(windows)]
fn replace_running_binary(
    target_path: &Path,
    temp_file: tempfile::NamedTempFile,
) -> std::io::Result<()> {
    let backup = target_path.with_file_name(format!(
        "{}.old-{}",
        target_path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("enva.exe"),
        std::process::id()
    ));
    let temp_path = temp_file.into_temp_path();
    if target_path.exists() {
        fs::rename(target_path, &backup)?;
        if let Err(error) = fs::rename(&*temp_path, target_path) {
            let _ = fs::rename(&backup, target_path);
            return Err(error);
        }
        let _ = fs::remove_file(&backup);
    } else {
        fs::rename(&*temp_path, target_path)?;
    }
    Ok(())
}

fn map_io_error(path: String, source: std::io::Error) -> UpdateError {
    if source.kind() == std::io::ErrorKind::PermissionDenied {
        UpdateError::PermissionDenied { path, source }
    } else {
        UpdateError::Io { path, source }
    }
}

fn http_client() -> Agent {
    ureq::AgentBuilder::new()
        .user_agent(&format!("enva/{CURRENT_VERSION}"))
        .timeout(std::time::Duration::from_secs(60))
        .build()
}

fn api_base() -> String {
    std::env::var("ENVA_UPDATE_API_BASE")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| API_BASE.to_string())
        .trim_end_matches('/')
        .to_string()
}

fn current_executable_path() -> Result<PathBuf, UpdateError> {
    if let Some(path) = std::env::var_os("ENVA_UPDATE_BIN_PATH") {
        return Ok(PathBuf::from(path));
    }

    std::env::current_exe().map_err(|source| UpdateError::Io {
        path: "<current-exe>".into(),
        source,
    })
}

fn is_npm_managed_path(path: &Path) -> bool {
    path.components()
        .any(|component| component.as_os_str() == "node_modules")
}

fn platform_asset_name() -> Result<String, UpdateError> {
    asset_name_for(std::env::consts::OS, std::env::consts::ARCH)
        .map(str::to_owned)
        .ok_or_else(|| UpdateError::UnsupportedPlatform {
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
        })
}

fn asset_name_for(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("linux", "x86_64") => Some("enva-linux-x86_64"),
        ("linux", "aarch64") => Some("enva-linux-aarch64"),
        ("macos", "x86_64") => Some("enva-macos-x86_64"),
        ("macos", "aarch64") => Some("enva-macos-aarch64"),
        ("windows", "x86_64") => Some("enva-windows-x86_64.exe"),
        ("windows", "aarch64") => Some("enva-windows-aarch64.exe"),
        _ => None,
    }
}

fn normalize_tag(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with('v') {
        trimmed.to_string()
    } else {
        format!("v{trimmed}")
    }
}

fn parse_tag_version(tag: &str) -> Result<Version, UpdateError> {
    parse_version(tag.strip_prefix('v').unwrap_or(tag))
}

fn parse_version(raw: &str) -> Result<Version, UpdateError> {
    Version::parse(raw).map_err(|err| UpdateError::InvalidPayload {
        details: format!("invalid version '{raw}': {err}"),
    })
}

fn format_version(version: &Version) -> String {
    format!("v{version}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_tag_adds_prefix_when_missing() {
        assert_eq!(normalize_tag("0.3.0"), "v0.3.0");
    }

    #[test]
    fn normalize_tag_keeps_existing_prefix() {
        assert_eq!(normalize_tag("v0.3.0"), "v0.3.0");
    }

    #[test]
    fn verify_digest_accepts_matching_sha256() {
        verify_digest(
            b"abc",
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        )
        .unwrap();
    }

    #[test]
    fn checksum_manifest_extracts_matching_entry() {
        let first = "a".repeat(64);
        let second = "b".repeat(64);
        let manifest = format!("{first}  enva-linux-x86_64\n{second} *enva-windows-x86_64.exe\n");
        assert_eq!(
            checksum_for_asset(manifest.as_bytes(), "enva-linux-x86_64"),
            Some(first)
        );
        assert_eq!(
            checksum_for_asset(manifest.as_bytes(), "enva-windows-x86_64.exe"),
            Some(second)
        );
        assert_eq!(
            checksum_for_asset(manifest.as_bytes(), "enva-macos-aarch64"),
            None
        );
    }

    #[test]
    fn verify_sha256_accepts_matching_hex() {
        verify_sha256(
            b"abc",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        )
        .unwrap();
    }

    #[test]
    fn verify_sha256_rejects_mismatched_hex() {
        let error = verify_sha256(b"abc", &"0".repeat(64)).unwrap_err();
        assert!(matches!(error, UpdateError::Verification { .. }));
    }

    #[test]
    fn verify_digest_rejects_mismatched_sha256() {
        let error = verify_digest(
            b"abc",
            "sha256:0000000000000000000000000000000000000000000000000000000000000000",
        )
        .unwrap_err();
        assert!(matches!(error, UpdateError::Verification { .. }));
    }

    #[test]
    fn asset_names_cover_six_release_targets() {
        for (os, arch, expected) in [
            ("linux", "x86_64", "enva-linux-x86_64"),
            ("linux", "aarch64", "enva-linux-aarch64"),
            ("macos", "x86_64", "enva-macos-x86_64"),
            ("macos", "aarch64", "enva-macos-aarch64"),
            ("windows", "x86_64", "enva-windows-x86_64.exe"),
            ("windows", "aarch64", "enva-windows-aarch64.exe"),
        ] {
            assert_eq!(asset_name_for(os, arch), Some(expected));
        }
        assert_eq!(asset_name_for("linux", "armv7"), None);
    }

    #[test]
    fn atomically_replace_binary_installs_a_new_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("enva-test-bin");
        std::fs::write(&target, b"old").unwrap();
        atomically_replace_binary(&target, b"new-binary").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new-binary");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macho_magic_accepts_thin_and_universal_headers() {
        assert!(macho_magic(&[0xcf, 0xfa, 0xed, 0xfe, 0, 0, 0, 0]));
        assert!(macho_magic(&[0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 0]));
        assert!(!macho_magic(b"#!/bin/sh"));
        assert!(!macho_magic(b"new-binary"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn atomically_replace_binary_re_signs_macho_macos() {
        let source = std::env::current_exe().unwrap();
        let bytes = std::fs::read(source).unwrap();
        assert!(macho_magic(&bytes));
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("enva-test-bin");
        std::fs::write(&target, b"old").unwrap();
        atomically_replace_binary(&target, &bytes).unwrap();
        let installed = std::fs::read(&target).unwrap();
        assert_eq!(&installed[..4], &bytes[..4]);
        let verify = std::process::Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict"])
            .arg(&target)
            .status()
            .unwrap();
        assert!(verify.success());
    }

    #[test]
    fn npm_managed_paths_are_detected() {
        assert!(is_npm_managed_path(Path::new(
            "/usr/local/lib/node_modules/@shendeguize/enva/bin/enva"
        )));
        assert!(!is_npm_managed_path(Path::new("/usr/local/bin/enva")));
    }
}

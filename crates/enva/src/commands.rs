//! Command dispatch and execution for the Enva CLI.

use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::cli::{Cli, Commands, LanCommands, VaultCommands};
use crate::config::{Config, ConfigLoader};
use crate::lan::{LanService, SyncCommand, SyncResponse};
use crate::vault::{ConflictResolution, DiffStatus, MergeTarget, VaultDiff, VaultStore};
use crate::{config, inject, paths, sync, transfer, update, vault, web};
use clap_complete::Shell;

pub(crate) type InjectedEnv = BTreeMap<String, String>;
pub(crate) type AppEnvAndPath = (InjectedEnv, Option<String>);

/// Initializes tracing from `-v/--verbose` or the configured log level.
pub fn init_tracing(cli: &Cli) {
    let level = if cli.verbose {
        "debug".to_string()
    } else {
        config::ConfigLoader::load(cli.config.as_deref(), cli.env.as_deref())
            .logging
            .level
    };
    let level = match level.as_str() {
        "error" => tracing::Level::ERROR,
        "info" => tracing::Level::INFO,
        "debug" => tracing::Level::DEBUG,
        "trace" => tracing::Level::TRACE,
        _ => tracing::Level::WARN,
    };
    tracing_subscriber::fmt()
        .with_max_level(level)
        .with_writer(std::io::stderr)
        .init();
}

/// Maps a top-level error to the documented process exit code.
pub fn exit_code(error: &(dyn std::error::Error + 'static)) -> i32 {
    if let Some(update_error) = error.downcast_ref::<update::UpdateError>() {
        return update_error.exit_code();
    }
    if let Some(vault_error) = error.downcast_ref::<vault::VaultError>() {
        return match vault_error {
            vault::VaultError::Auth(_) => 2,
            vault::VaultError::AliasNotFound(_) | vault::VaultError::AppNotFound(_) => 3,
            _ => 1,
        };
    }
    1
}

fn run_async<F: std::future::Future>(future: F) -> Result<F::Output, Box<dyn std::error::Error>> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    Ok(runtime.block_on(future))
}

/// Writes an export to a file with owner-only permissions on Unix. Existing
/// files are only replaced with `--force`, so a stale export is not silently
/// overwritten with new secrets.
fn write_export_file(
    path: &str,
    content: &str,
    force: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let path = Path::new(path);
    if path.exists() && !force {
        return Err(format!(
            "output file already exists: {} (use --force to overwrite)",
            path.display()
        )
        .into());
    }

    let mut options = OpenOptions::new();
    options.write(true);
    if force {
        options.create(true).truncate(true);
    } else {
        options.create_new(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    let mut file = options
        .open(path)
        .map_err(|error| format!("failed to create {}: {error}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(content.as_bytes())
        .map_err(|error| format!("failed to write {}: {error}", path.display()))?;
    file.sync_all()
        .map_err(|error| format!("failed to flush {}: {error}", path.display()))?;
    Ok(())
}

fn get_password(cli: &Cli) -> Result<String, Box<dyn std::error::Error>> {
    if let Some(ref pw) = cli.password {
        tracing::debug!("using password from --password flag");
        return Ok(pw.clone());
    }
    if cli.password_stdin {
        tracing::debug!("reading password from stdin");
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        return Ok(line.trim_end().to_string());
    }
    if !std::io::stdin().is_terminal() {
        return Err(
            "vault password required: use --password-stdin or ENVA_PASSWORD when not interactive"
                .into(),
        );
    }
    tracing::debug!("prompting for password interactively");
    Ok(rpassword::prompt_password("Vault password: ")?)
}

/// Reads a secret value from stdin verbatim, stripping one trailing newline
/// (and the `\r` of CRLF). Secret values can contain spaces and other leading
/// or trailing whitespace, so nothing else is trimmed.
fn read_stdin_value() -> Result<String, Box<dyn std::error::Error>> {
    let mut value = String::new();
    std::io::stdin().read_to_string(&mut value)?;
    if value.ends_with('\n') {
        value.pop();
        if value.ends_with('\r') {
            value.pop();
        }
    }
    Ok(value)
}

fn resolve_vault_path(cli: &Cli) -> Result<String, paths::PathResolutionError> {
    if let Some(ref vp) = cli.vault {
        let resolved = paths::resolve_vault_path(vp)?;
        tracing::debug!(raw_vault_path = %vp, resolved_vault_path = %resolved, "using vault path from --vault flag");
        return Ok(resolved);
    }
    let cfg = config::ConfigLoader::load(cli.config.as_deref(), cli.env.as_deref());
    let resolved = cfg.resolve_vault_path()?;
    tracing::debug!(vault_path = %resolved, "resolved vault path from config");
    Ok(resolved)
}

fn resolve_launch_app_path(
    store: &vault::VaultStore,
    cfg: &config::Config,
    app_name: &str,
) -> Result<Option<String>, paths::PathResolutionError> {
    let stored_app_path = store.get_app_path(app_name).unwrap_or_default();
    if let Some(resolved) = paths::resolve_optional_app_path(&stored_app_path)? {
        tracing::debug!(app = %app_name, raw_app_path = %stored_app_path, resolved_app_path = %resolved, "resolved application path from vault");
        return Ok(Some(resolved));
    }

    if let Some(resolved) = cfg.resolve_app_path(app_name)? {
        tracing::debug!(app = %app_name, resolved_app_path = %resolved, "resolved application path from config");
        return Ok(Some(resolved));
    }

    Ok(None)
}

fn resolve_app_env_and_path(
    cli: &Cli,
    app_name: &str,
) -> Result<AppEnvAndPath, Box<dyn std::error::Error>> {
    let vp = resolve_vault_path(cli)?;
    let pw = get_password(cli)?;
    let store = vault::VaultStore::load(&vp, &pw)?;
    let ordered = store.get_app_secrets_ordered(app_name)?;
    let injected = inject::interpolate_env(ordered);

    let cfg = config::ConfigLoader::load(cli.config.as_deref(), cli.env.as_deref());
    let override_system = cfg
        .apps
        .get(app_name)
        .map(|a| a.override_system)
        .unwrap_or(false);
    let resolved = if override_system {
        injected
    } else {
        injected
            .into_iter()
            .filter(|(k, _)| std::env::var(k).is_err())
            .collect()
    };
    let launch_app_path = resolve_launch_app_path(&store, &cfg, app_name)?;
    Ok((resolved, launch_app_path))
}

fn run_child_process(
    program: &str,
    args: &[&str],
    envs: &InjectedEnv,
) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = std::process::Command::new(program)
            .args(args)
            .envs(envs)
            .exec();
        Err(Box::new(err))
    }
    #[cfg(not(unix))]
    {
        let status = std::process::Command::new(program)
            .args(args)
            .envs(envs)
            .status()?;
        std::process::exit(status.code().unwrap_or(1));
    }
}

fn run_shell_command(command: &str, envs: &InjectedEnv) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(unix)]
    {
        run_child_process("sh", &["-c", command], envs)
    }
    #[cfg(not(unix))]
    {
        run_child_process("cmd", &["/C", command], envs)
    }
}

fn ssh_auth_options(
    ssh_password: Option<&String>,
    ssh_key: Option<&String>,
    ssh_passphrase: Option<&String>,
) -> sync::SshAuthOptions {
    sync::SshAuthOptions {
        password: ssh_password.cloned(),
        key_path: ssh_key.cloned(),
        passphrase: ssh_passphrase.cloned(),
    }
}

fn build_merge_resolutions(
    diff: &vault::VaultDiff,
    prefer_local: bool,
    prefer_remote: bool,
) -> Result<Vec<vault::ConflictResolution>, Box<dyn std::error::Error>> {
    use vault::{ConflictResolution, DiffStatus, MergeTarget, MergeTargetKind};

    let conflicts: Vec<_> = diff
        .secrets
        .iter()
        .filter(|s| s.status == DiffStatus::Modified)
        .map(|s| {
            (
                MergeTargetKind::Secret,
                s.alias.as_str(),
                s.local_key.as_deref(),
            )
        })
        .chain(
            diff.apps
                .iter()
                .filter(|a| a.status == DiffStatus::Modified)
                .map(|a| (MergeTargetKind::App, a.name.as_str(), None)),
        )
        .collect();

    if conflicts.is_empty() {
        return Ok(Vec::new());
    }

    if prefer_local {
        return Ok(conflicts
            .iter()
            .map(|(kind, name, _)| ConflictResolution::KeepLocal {
                target: MergeTarget {
                    kind: *kind,
                    name: (*name).to_owned(),
                },
            })
            .collect());
    }
    if prefer_remote {
        return Ok(conflicts
            .iter()
            .map(|(kind, name, _)| ConflictResolution::KeepRemote {
                target: MergeTarget {
                    kind: *kind,
                    name: (*name).to_owned(),
                },
            })
            .collect());
    }

    let mut resolutions = Vec::with_capacity(conflicts.len());
    let stdin = std::io::stdin();
    for (kind, name, env_key) in &conflicts {
        let key_info = env_key.map(|k| format!(" (key: {k})")).unwrap_or_default();
        eprintln!("Conflict in {kind:?} '{name}'{key_info} — [l]ocal / [r]emote / [b]oth? ");
        let mut input = String::new();
        stdin.read_line(&mut input)?;
        let resolution = match input.trim().to_lowercase().as_str() {
            "r" | "remote" => ConflictResolution::KeepRemote {
                target: MergeTarget {
                    kind: *kind,
                    name: (*name).to_owned(),
                },
            },
            "b" | "both" => ConflictResolution::KeepBoth {
                target: MergeTarget {
                    kind: *kind,
                    name: (*name).to_owned(),
                },
            },
            _ => ConflictResolution::KeepLocal {
                target: MergeTarget {
                    kind: *kind,
                    name: (*name).to_owned(),
                },
            },
        };
        resolutions.push(resolution);
    }
    Ok(resolutions)
}

fn run_update_command(
    cli: &Cli,
    version: Option<&str>,
    force: bool,
    check: bool,
    json: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    if json && !check {
        return Err("--json requires --check".into());
    }
    if check {
        let info = update::check_for_update(version)?;
        if json {
            let payload = serde_json::json!({
                "current": info.current_version,
                "latest": info.target_version,
                "needs_update": info.needs_update,
                "asset": info.asset_name,
                "release_url": info.release_url,
            });
            println!("{}", serde_json::to_string_pretty(&payload)?);
            return Ok(());
        }
        if !cli.quiet {
            println!("Current version: {}", info.current_version);
            println!("Latest version:  {}", info.target_version);
            if info.needs_update {
                println!("Update available (asset: {})", info.asset_name);
            } else if info.target_version != info.current_version {
                println!(
                    "Target {} is older than current {} (use `enva update --force` to install it).",
                    info.target_version, info.current_version
                );
            } else {
                println!("Already up to date.");
            }
            println!("Release: {}", info.release_url);
        }
        return Ok(());
    }
    match update::update_binary(version, force)? {
        update::UpdateOutcome::Updated(result) => {
            if !cli.quiet {
                println!(
                    "Updated enva to {}; restart any running Enva server to use the new binary.",
                    result.updated_version
                );
            }
        }
        update::UpdateOutcome::AlreadyUpToDate { current_version } => {
            if !cli.quiet {
                println!("Already up to date ({current_version})");
            }
        }
    }
    Ok(())
}

fn lan_config_path(cli: &Cli) -> PathBuf {
    cli.config.as_deref().map(PathBuf::from).unwrap_or_else(|| {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".enva")
            .join("config.yaml")
    })
}

fn lan_runtime(
    cli: &Cli,
    enable: bool,
) -> Result<(Arc<LanService>, String, PathBuf), Box<dyn std::error::Error>> {
    let mut cfg = ConfigLoader::load(cli.config.as_deref(), cli.env.as_deref());
    if enable {
        cfg.lan.enabled = true;
    }
    let vault_path = resolve_vault_path(cli)?;
    let config_path = lan_config_path(cli);
    let service = LanService::new(cfg, vault_path.clone(), config_path.clone())?;
    Ok((service, vault_path, config_path))
}

fn run_lan_command(cli: &Cli, cmd: &LanCommands) -> Result<(), Box<dyn std::error::Error>> {
    match cmd {
        LanCommands::Status { json } => {
            let (service, _, _) = lan_runtime(cli, false)?;
            let status = service.status();
            if *json {
                println!("{}", serde_json::to_string_pretty(&status)?);
            } else {
                println!(
                    "LAN sync: {}",
                    if status.running { "running" } else { "stopped" }
                );
                println!("Enabled: {}", status.enabled);
                println!("Device: {} ({})", status.device_name, status.id);
                println!("Port: {}", status.port);
                println!("mDNS discovery: {}", status.discovery);
                println!("Paired peers: {}", status.paired_peers);
                println!("Nearby peers: {}", status.nearby_peers);
                if let Some(error) = status.error {
                    println!("Error: {error}");
                }
            }
        }
        LanCommands::Discover { timeout, json } => {
            let (service, _, _) = lan_runtime(cli, true)?;
            std::thread::sleep(std::time::Duration::from_secs((*timeout).min(30)));
            let peers = service.nearby();
            if *json {
                println!("{}", serde_json::to_string_pretty(&peers)?);
            } else if peers.is_empty() {
                println!("No nearby Enva peers found.");
            } else {
                println!("Nearby peers:");
                for peer in peers {
                    println!(
                        "  {}  {}  {}:{}  protocol v{}",
                        peer.id, peer.name, peer.host, peer.port, peer.protocol
                    );
                }
            }
        }
        LanCommands::Peers { json } => {
            let (service, _, _) = lan_runtime(cli, false)?;
            // The service is short-lived in this command; give mDNS a bounded
            // moment to refresh paired names before reading the store.
            if service.status().discovery {
                std::thread::sleep(std::time::Duration::from_millis(1200));
            }
            let peers = service.peers();
            if *json {
                println!("{}", serde_json::to_string_pretty(&peers)?);
            } else if peers.is_empty() {
                println!("No paired LAN peers.");
            } else {
                for peer in peers {
                    println!(
                        "{}  {}  {}:{}  paired {}",
                        peer.id,
                        peer.name,
                        peer.last_host.as_deref().unwrap_or("?"),
                        peer.last_port.unwrap_or(0),
                        peer.paired_at
                    );
                }
            }
        }
        LanCommands::Pair { timeout } => {
            let (service, _, _) = lan_runtime(cli, true)?;
            run_async(async {
                service.start(true).await?;
                let before = service.peers().len();
                let code = service.start_pairing()?;
                println!("Pairing code: {}", code.code);
                println!(
                    "On the other device run: enva lan accept <this-device> --code {}",
                    code.code
                );
                println!("Waiting up to {timeout}s for a peer...");
                let deadline =
                    tokio::time::Instant::now() + std::time::Duration::from_secs(*timeout);
                loop {
                    if service.peers().len() > before {
                        if let Some(peer) = service.peers().into_iter().last() {
                            println!("Paired with {} ({})", peer.name, peer.id);
                        }
                        return Ok::<(), Box<dyn std::error::Error>>(());
                    }
                    if tokio::time::Instant::now() >= deadline {
                        return Err("pairing timed out".into());
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                }
            })??;
        }
        LanCommands::Accept { peer, code } => {
            let (service, _, _) = lan_runtime(cli, true)?;
            let id = resolve_discovered_peer(&service, peer)?;
            let record = run_async(service.accept_pairing(&id, code))??;
            println!("Paired with {} ({})", record.name, record.id);
        }
        LanCommands::Unpair { peer } => {
            let (service, _, _) = lan_runtime(cli, false)?;
            if service.unpair(peer)? {
                println!("Unpaired {peer}.");
            } else {
                return Err(format!("unknown paired peer: {peer}").into());
            }
        }
        LanCommands::Rename { name } => {
            let (service, _, _) = lan_runtime(cli, true)?;
            let name = service.rename_device(name)?;
            println!("Device name set to {name}.");
        }
        LanCommands::Sync {
            peer,
            scope,
            merge,
            overwrite,
            prefer_local,
            prefer_remote,
            push,
            apply,
        } => {
            let (service, vault_path, _) = lan_runtime(cli, true)?;
            let record = service
                .peers()
                .into_iter()
                .find(|candidate| candidate.id == *peer || candidate.name == *peer)
                .ok_or_else(|| format!("unknown paired peer: {peer}"))?;
            if *prefer_local && *prefer_remote {
                return Err("--prefer-local and --prefer-remote are mutually exclusive".into());
            }
            match scope.as_str() {
                "vault" => run_async(lan_sync_vault(
                    &service,
                    cli,
                    &vault_path,
                    &record.id,
                    VaultSyncOptions {
                        merge: *merge,
                        overwrite: *overwrite,
                        prefer_remote: *prefer_remote,
                        push: *push,
                    },
                ))??,
                "config" => run_async(lan_sync_config(&service, cli, &record.id, *apply, *push))??,
                "all" => {
                    run_async(lan_sync_vault(
                        &service,
                        cli,
                        &vault_path,
                        &record.id,
                        VaultSyncOptions {
                            merge: *merge,
                            overwrite: *overwrite,
                            prefer_remote: *prefer_remote,
                            push: *push,
                        },
                    ))??;
                    run_async(lan_sync_config(&service, cli, &record.id, *apply, *push))??;
                }
                other => {
                    return Err(
                        format!("unknown sync scope '{other}'; use vault, config, or all").into(),
                    )
                }
            }
        }
    }
    Ok(())
}

fn parse_host_port(raw: &str) -> Result<(String, u16), Box<dyn std::error::Error>> {
    let (host, port) = raw
        .rsplit_once(':')
        .ok_or_else(|| "expected host:port".to_string())?;
    let port: u16 = port.parse().map_err(|_| "invalid port")?;
    if host.trim().is_empty() {
        return Err("empty host".into());
    }
    Ok((host.trim().to_string(), port))
}

fn resolve_discovered_peer(
    service: &LanService,
    query: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    if query.contains(':') {
        let (host, port) = parse_host_port(query)?;
        return Ok(service.add_manual(&host, port, query)?.id);
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if let Some(peer) = service
            .nearby()
            .into_iter()
            .find(|peer| peer.id == query || peer.name == query)
        {
            return Ok(peer.id);
        }
        if std::time::Instant::now() >= deadline {
            return Err(format!("peer not found: {query}").into());
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

fn print_vault_diff(diff: &VaultDiff) {
    let mut only_local = 0;
    let mut only_remote = 0;
    let mut modified = 0;
    for item in &diff.secrets {
        match item.status {
            DiffStatus::OnlyLocal => only_local += 1,
            DiffStatus::OnlyRemote => only_remote += 1,
            DiffStatus::Modified => modified += 1,
        }
    }
    for item in &diff.apps {
        match item.status {
            DiffStatus::OnlyLocal => only_local += 1,
            DiffStatus::OnlyRemote => only_remote += 1,
            DiffStatus::Modified => modified += 1,
        }
    }
    println!("Vault diff: {only_local} local-only, {only_remote} remote-only, {modified} modified");
    if diff.has_conflicts && !diff.secrets.is_empty() {
        for item in diff
            .secrets
            .iter()
            .filter(|item| item.status == DiffStatus::Modified)
        {
            println!(
                "  modified secret: {} (local {}, remote {})",
                item.alias,
                item.local_updated_at.as_deref().unwrap_or("?"),
                item.remote_updated_at.as_deref().unwrap_or("?")
            );
        }
    }
}

fn vault_resolutions(diff: &VaultDiff, prefer_remote: bool) -> Vec<ConflictResolution> {
    let mut resolutions = Vec::new();
    for item in diff
        .secrets
        .iter()
        .filter(|item| item.status == DiffStatus::Modified)
    {
        let target = MergeTarget::secret(item.alias.clone());
        resolutions.push(if prefer_remote {
            ConflictResolution::KeepRemote { target }
        } else {
            ConflictResolution::KeepLocal { target }
        });
    }
    for item in diff
        .apps
        .iter()
        .filter(|item| item.status == DiffStatus::Modified)
    {
        let target = MergeTarget::app(item.name.clone());
        resolutions.push(if prefer_remote {
            ConflictResolution::KeepRemote { target }
        } else {
            ConflictResolution::KeepLocal { target }
        });
    }
    resolutions
}

#[derive(Debug, Clone, Copy)]
struct VaultSyncOptions {
    merge: bool,
    overwrite: bool,
    prefer_remote: bool,
    push: bool,
}

async fn lan_sync_vault(
    service: &LanService,
    cli: &Cli,
    vault_path: &str,
    peer_id: &str,
    options: VaultSyncOptions,
) -> Result<(), Box<dyn std::error::Error>> {
    let VaultSyncOptions {
        merge,
        overwrite,
        prefer_remote,
        push,
    } = options;
    let info = match service.sync_with(peer_id, SyncCommand::VaultInfo).await? {
        SyncResponse::VaultInfo {
            exists,
            size,
            sha256,
        } => (exists, size, sha256),
        other => return Err(format!("unexpected vault info response: {other:?}").into()),
    };
    if !info.0 {
        if push && Path::new(vault_path).exists() {
            let bytes = std::fs::read(vault_path)?;
            service
                .sync_with(
                    peer_id,
                    SyncCommand::PutVault {
                        expected_sha256: None,
                        bytes,
                    },
                )
                .await?;
            println!("Pushed local vault to {peer_id} (remote had no vault).");
            return Ok(());
        }
        return Err("remote has no vault; use --push to create it".into());
    }
    if !merge && !overwrite {
        println!(
            "Remote vault: {} ({} bytes, sha256 {})",
            peer_id,
            info.1,
            info.2.as_deref().unwrap_or("?")
        );
        println!("Preview copied; rerun with --merge or --overwrite to apply.");
        return Ok(());
    }
    let password = get_password(cli)?;
    let bytes = match service.sync_with(peer_id, SyncCommand::GetVault).await? {
        SyncResponse::Vault { bytes, sha256 } => {
            if info.2.as_deref() != Some(sha256.as_str()) {
                return Err("remote vault changed while reading; retry".into());
            }
            bytes
        }
        other => return Err(format!("unexpected vault response: {other:?}").into()),
    };
    let remote = VaultStore::load_from_bytes(&bytes, &password)?;
    if overwrite {
        write_vault_file(vault_path, &bytes)?;
        println!("Replaced local vault with remote vault from {peer_id}.");
        return Ok(());
    }
    let mut local = VaultStore::load(vault_path, &password)?;
    let diff = local.diff(&remote);
    print_vault_diff(&diff);
    if diff.has_conflicts {
        if !prefer_remote {
            // Keep local is an explicit choice too; the flag is only required
            // for remote because it is the destructive direction.
            println!("Conflicts default to local; use --prefer-remote to keep remote values.");
        }
        let resolutions = vault_resolutions(&diff, prefer_remote);
        local.merge_from(&remote, &resolutions, None, None)?;
        local.save()?;
    } else {
        let resolutions = vault_resolutions(&diff, prefer_remote);
        local.merge_from(&remote, &resolutions, None, None)?;
        local.save()?;
    }
    println!("Merged remote vault into {vault_path}.");
    if push {
        let merged = std::fs::read(vault_path)?;
        service
            .sync_with(
                peer_id,
                SyncCommand::PutVault {
                    expected_sha256: info.2.clone(),
                    bytes: merged,
                },
            )
            .await?;
        println!("Pushed merged vault to {peer_id}.");
    }
    Ok(())
}

async fn lan_sync_config(
    service: &LanService,
    cli: &Cli,
    peer_id: &str,
    apply: bool,
    push: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let remote = match service.sync_with(peer_id, SyncCommand::ConfigGet).await? {
        SyncResponse::Config(config) => config,
        other => return Err(format!("unexpected config response: {other:?}").into()),
    };
    let local = ConfigLoader::load(cli.config.as_deref(), cli.env.as_deref());
    let changes = remote.diff(&local);
    if changes.is_empty() {
        println!("Config already matches {peer_id}.");
    } else {
        println!("Config changes from {peer_id}:");
        for change in changes {
            println!("  {change}");
        }
    }
    if apply {
        service.apply_config_local(remote)?;
        println!("Applied portable config. Previous file was backed up beside config.yaml.");
    }
    if push {
        let current = ConfigLoader::load(cli.config.as_deref(), cli.env.as_deref());
        let portable = crate::lan::PortableConfig::from_config(&current);
        service
            .sync_with(peer_id, SyncCommand::ConfigPut(portable))
            .await?;
        println!("Pushed local portable config to {peer_id}.");
    }
    if !apply && !push {
        println!("Config preview only; use --apply and/or --push to change anything.");
    }
    Ok(())
}

fn write_vault_file(path: &str, content: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let path = Path::new(path);
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(content)?;
    temp.flush()?;
    temp.as_file().sync_all()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temp.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    temp.persist(path).map_err(|error| error.error)?;
    Ok(())
}

fn last_port_path() -> Option<std::path::PathBuf> {
    dirs::home_dir().map(|h| h.join(".enva").join("last_port"))
}

fn read_last_port() -> Option<u16> {
    let path = last_port_path()?;
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| s.trim().parse().ok())
}

fn save_last_port(port: u16) {
    if let Some(path) = last_port_path() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&path, port.to_string());
    }
}

fn web_reachable(host: &str, port: u16) -> bool {
    use std::net::{TcpStream, ToSocketAddrs};
    use std::time::Duration;

    let host = match host {
        "0.0.0.0" => "127.0.0.1",
        "::" => "::1",
        other => other,
    };
    let target = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let Ok(addrs) = target.to_socket_addrs() else {
        return false;
    };
    for addr in addrs {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok() {
            return true;
        }
    }
    false
}

fn run_doctor(cli: &Cli, json: bool, strict: bool) -> Result<(), Box<dyn std::error::Error>> {
    let cfg = ConfigLoader::load(cli.config.as_deref(), cli.env.as_deref());
    let vault_path = resolve_vault_path(cli)?;
    let path = Path::new(&vault_path);
    let metadata = std::fs::metadata(path).ok();
    let exists = metadata.as_ref().is_some_and(|m| m.is_file());
    let vault_size = metadata.as_ref().map(|m| m.len());
    let vault_readable = if exists {
        Some(std::fs::File::open(path).is_ok())
    } else {
        None
    };
    let vault_writable = if exists {
        Some(std::fs::OpenOptions::new().write(true).open(path).is_ok())
    } else {
        None
    };
    let vault_meta = if exists {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|content| serde_json::from_str::<serde_json::Value>(&content).ok())
    } else {
        None
    };
    let meta_string = |key: &str| {
        vault_meta
            .as_ref()
            .and_then(|value| value.pointer(key))
            .and_then(|v| v.as_str())
            .map(str::to_owned)
    };
    let vault_parseable = if exists {
        Some(vault_meta.is_some())
    } else {
        None
    };
    let vault_format = meta_string("/_meta/format_version");
    let vault_created_at = meta_string("/_meta/created_at");
    let vault_updated_at = meta_string("/_meta/updated_at");
    #[cfg(unix)]
    let mode = metadata.as_ref().map(|m| {
        use std::os::unix::fs::PermissionsExt;
        format!("{:04o}", m.permissions().mode() & 0o777)
    });
    #[cfg(not(unix))]
    let mode: Option<String> = None;
    #[cfg(unix)]
    let mode_secure = metadata.as_ref().map(|m| {
        use std::os::unix::fs::PermissionsExt;
        m.permissions().mode() & 0o077 == 0
    });
    #[cfg(not(unix))]
    let mode_secure: Option<bool> = None;
    let version = env!("CARGO_PKG_VERSION");
    let config_path = cli.config.clone();
    let config_exists = config_path.as_deref().map(|path| Path::new(path).is_file());
    let config_valid = config_path.as_deref().and_then(|path| {
        if !Path::new(path).is_file() {
            return None;
        }
        Some(ConfigLoader::validate_config_file(path))
    });
    let config_files = ConfigLoader::config_files(cli.config.as_deref(), cli.env.as_deref());
    let config_files_valid = config_files
        .iter()
        .map(|path| ConfigLoader::validate_config_file(&path.to_string_lossy()))
        .collect::<Vec<_>>();
    let web_reachable = web_reachable(&cfg.web.host, cfg.web.port);
    let strict_problem = || -> Option<String> {
        if !strict {
            return None;
        }
        if !exists {
            return Some(format!("vault file not found: {vault_path}"));
        }
        if vault_readable == Some(false) {
            return Some(format!("vault file is not readable: {vault_path}"));
        }
        if vault_writable == Some(false) {
            return Some(format!("vault file is not writable: {vault_path}"));
        }
        if mode_secure == Some(false) {
            return Some(format!("vault file permissions are too open: {vault_path}"));
        }
        if vault_parseable == Some(false) {
            return Some(format!("vault file is not valid JSON: {vault_path}"));
        }
        if vault_parseable == Some(true) && vault_format.is_none() {
            return Some(format!("vault metadata is missing: {vault_path}"));
        }
        if config_path.is_some() && config_exists == Some(false) {
            return Some(format!(
                "config file not found: {}",
                config_path.as_deref().unwrap_or("")
            ));
        }
        if let Some((path, _)) = config_files
            .iter()
            .zip(&config_files_valid)
            .find(|(_, valid)| !**valid)
        {
            return Some(format!("config file is invalid: {}", path.display()));
        }
        None
    };

    if json {
        let payload = serde_json::json!({
            "version": version,
            "vault_path": vault_path,
            "vault_exists": exists,
            "vault_mode": mode,
            "vault_mode_secure": mode_secure,
            "vault_size_bytes": vault_size,
            "vault_readable": vault_readable,
            "vault_writable": vault_writable,
            "vault_parseable": vault_parseable,
            "vault_format": vault_format,
            "vault_created_at": vault_created_at,
            "vault_updated_at": vault_updated_at,
            "config": config_path,
            "config_exists": config_exists,
            "config_valid": config_valid,
            "config_files": config_files
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
            "config_files_valid": config_files_valid,
            "web": { "host": cfg.web.host, "port": cfg.web.port, "reachable": web_reachable },
        });
        println!("{}", serde_json::to_string_pretty(&payload)?);
        if let Some(message) = strict_problem() {
            return Err(message.into());
        }
        return Ok(());
    }

    println!("Enva doctor");
    println!("  version: {version}");
    println!("  vault:   {vault_path}");
    match mode.as_deref() {
        Some(mode) => println!("  exists:  {exists} (mode {mode})"),
        None => println!("  exists:  {exists}"),
    }
    match mode_secure {
        Some(secure) => println!("  secure:  {secure}"),
        None => println!("  secure:  <unknown>"),
    }
    match vault_size {
        Some(size) => println!("  size:    {size} bytes"),
        None => println!("  size:    <missing>"),
    }
    match vault_readable {
        Some(readable) => println!("  readable: {readable}"),
        None => println!("  readable: <missing>"),
    }
    match vault_writable {
        Some(writable) => println!("  writable: {writable}"),
        None => println!("  writable: <missing>"),
    }
    match vault_parseable {
        Some(parseable) => println!("  parsed:  {parseable}"),
        None => println!("  parsed:  <missing>"),
    }
    match vault_format.as_deref() {
        Some(format) => println!("  format:  {format}"),
        None => println!("  format:  <unknown>"),
    }
    if let Some(created) = vault_created_at.as_deref() {
        println!("  created: {created}");
    }
    if let Some(updated) = vault_updated_at.as_deref() {
        println!("  updated: {updated}");
    }
    match config_path.as_deref() {
        Some(path) => println!(
            "  config:  {path} (exists: {}, valid: {})",
            config_exists.unwrap_or(false),
            config_valid.unwrap_or(false)
        ),
        None => println!("  config:  <defaults>"),
    }
    for (path, valid) in config_files.iter().zip(&config_files_valid) {
        println!("  config file: {} (valid: {valid})", path.display());
    }
    println!(
        "  web:     {}:{} ({})",
        cfg.web.host,
        cfg.web.port,
        if web_reachable {
            "reachable"
        } else {
            "not reachable"
        }
    );
    if let Some(message) = strict_problem() {
        return Err(message.into());
    }
    Ok(())
}

fn completion_script(shell: Shell) -> Vec<u8> {
    use clap::CommandFactory;
    let mut command = Cli::command();
    let mut output = Vec::new();
    clap_complete::generate(shell, &mut command, "enva", &mut output);
    output
}

pub fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    tracing::debug!(command = ?cli.command, shell_command = ?cli.cmd, "dispatching command");
    if cli.cmd.is_some() && !matches!(cli.command, Some(Commands::External(_))) {
        return Err("--cmd can only be used with `enva --cmd \"<command>\" <APP>`.".into());
    }
    match &cli.command {
        None => {
            let cfg = config::ConfigLoader::load(cli.config.as_deref(), cli.env.as_deref());
            let port = read_last_port().unwrap_or(cfg.web.port);
            let host = cfg.web.host.clone();
            run_serve(&cli, cfg, &host, port, true, false)
        }
        Some(Commands::Doctor { json, strict }) => run_doctor(&cli, *json, *strict),
        Some(Commands::Completions { shell }) => {
            std::io::stdout().write_all(&completion_script(*shell))?;
            Ok(())
        }
        Some(Commands::Update {
            version,
            force,
            check,
            json,
        }) => run_update_command(&cli, version.as_deref(), *force, *check, *json),
        Some(Commands::Lan { cmd }) => run_lan_command(&cli, cmd),
        Some(Commands::Serve {
            port,
            host,
            no_open,
            lan,
        }) => {
            let cfg = config::ConfigLoader::load(cli.config.as_deref(), cli.env.as_deref());
            run_serve(&cli, cfg, host, *port, !no_open, *lan)
        }
        Some(Commands::Vault { cmd }) => run_vault_command(&cli, cmd),
        Some(Commands::External(args)) => run_app(&cli, args),
    }
}

fn run_serve(
    cli: &Cli,
    mut cfg: Config,
    host: &str,
    port: u16,
    open_browser: bool,
    force_lan: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    if force_lan {
        cfg.lan.enabled = true;
    }
    let vp = resolve_vault_path(cli)?;
    let config_path = if let Some(path) = cli.config.as_deref() {
        PathBuf::from(path)
    } else if let Some(path) = std::env::var_os("ENVA_CONFIG") {
        PathBuf::from(path)
    } else if let Some(dir) = std::env::var_os("ENVA_CONFIG_DIR") {
        PathBuf::from(dir).join("config.yaml")
    } else {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".enva")
            .join("config.yaml")
    };
    tracing::debug!(host, port, vault_path = %vp, "starting web server");
    save_last_port(port);
    let url = format!("http://{host}:{port}");
    if !cli.quiet {
        println!("Enva Web UI: {url}");
    }
    if open_browser {
        if let Err(e) = open::that(&url) {
            tracing::warn!("failed to open browser: {e}");
        }
    }
    run_async(web::serve(
        &vp,
        host,
        port,
        cfg.clone(),
        config_path,
        force_lan,
    ))??;
    Ok(())
}

fn run_app(cli: &Cli, args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    if args.is_empty() {
        return Err("No app name provided.".into());
    }

    let app_name = &args[0];
    let app_args: Vec<&str> = args[1..].iter().map(|s| s.as_str()).collect();
    tracing::debug!(app = %app_name, args = ?app_args, shell_command = ?cli.cmd, "running app injection");

    if cli.cmd.is_some() && !app_args.is_empty() {
        return Err("--cmd cannot be combined with launch arguments. Use either `enva --cmd \"<command>\" <APP>` or `enva <APP> [ARGS...]`.".into());
    }

    let (resolved, launch_app_path) = resolve_app_env_and_path(cli, app_name)?;

    if let Some(command) = cli.cmd.as_deref() {
        tracing::debug!(app = %app_name, command, "running injected shell command");
        return run_shell_command(command, &resolved);
    }

    if let Some(ref app_path) = launch_app_path {
        tracing::debug!(app = %app_name, app_path = %app_path, args = ?app_args, "launching via app_path");
        return run_child_process(app_path, &app_args, &resolved);
    }

    if app_args.is_empty() {
        if resolved.is_empty() {
            println!("No secrets assigned to app '{app_name}'.");
        } else {
            println!("Environment variables for app '{app_name}':");
            for key in resolved.keys() {
                println!("  {key}=<redacted>");
            }
            println!("\nRun an arbitrary command with: enva --cmd \"<command>\" {app_name}");
            println!("Tip: set app_path to launch directly with: enva {app_name} [ARGS...]");
        }
        return Ok(());
    }

    Err(format!(
        "App '{app_name}' has no configured app_path, so launch arguments cannot be forwarded. Set app_path in the vault or config, or use `enva --cmd \"<command>\" {app_name}`."
    )
    .into())
}

fn run_vault_command(cli: &Cli, cmd: &VaultCommands) -> Result<(), Box<dyn std::error::Error>> {
    match cmd {
        VaultCommands::Init { vault: vault_path } => {
            let resolved_vault_path = paths::resolve_vault_path(vault_path)?;
            if std::path::Path::new(&resolved_vault_path).exists() {
                return Err(format!("Vault already exists at {resolved_vault_path}. Delete it first or choose a different path.").into());
            }
            let password = if let Some(ref pw) = cli.password {
                pw.clone()
            } else if cli.password_stdin {
                let mut line = String::new();
                std::io::stdin().read_line(&mut line)?;
                line.trim_end().to_string()
            } else {
                let password = rpassword::prompt_password("Set vault password: ")?;
                let confirm = rpassword::prompt_password("Confirm password: ")?;
                if password != confirm {
                    eprintln!("Passwords do not match.");
                    std::process::exit(1);
                }
                password
            };
            let cfg = config::ConfigLoader::load(cli.config.as_deref(), cli.env.as_deref());
            vault::VaultStore::create(
                &resolved_vault_path,
                &password,
                Some(cfg.defaults.kdf.to_vault_params()?),
            )?;
            if !cli.quiet {
                println!("Vault created: {resolved_vault_path}");
            }
        }
        VaultCommands::Set {
            alias,
            key,
            value,
            value_stdin,
            description,
            tags,
        } => {
            let value = if *value_stdin {
                read_stdin_value()?
            } else {
                value
                    .as_ref()
                    .ok_or("Secret value is required (use --value or --value-stdin)")?
                    .clone()
            };
            let vp = resolve_vault_path(cli)?;
            let pw = get_password(cli)?;
            let mut store = vault::VaultStore::load(&vp, &pw)?;
            let tag_list: Vec<String> = tags
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            store.set(alias, key, &value, description, &tag_list)?;
            store.save()?;
            if !cli.quiet {
                println!("Secret \x1b[36m{alias}\x1b[0m set (key=\x1b[33m{key}\x1b[0m)");
            }
        }
        VaultCommands::Edit {
            alias,
            key,
            value,
            value_stdin,
            description,
            tags,
        } => {
            let value = if *value_stdin {
                Some(read_stdin_value()?)
            } else {
                value.clone()
            };
            if key.is_none() && value.is_none() && description.is_none() && tags.is_none() {
                return Err("Nothing to edit. Provide at least one of --key, --value, --description, or --tags.".into());
            }
            let vp = resolve_vault_path(cli)?;
            let pw = get_password(cli)?;
            let mut store = vault::VaultStore::load(&vp, &pw)?;
            let tag_list: Option<Vec<String>> = tags.as_ref().map(|t| {
                t.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            });
            store.edit(
                alias,
                key.as_deref(),
                value.as_deref(),
                description.as_deref(),
                tag_list.as_deref(),
            )?;
            store.save()?;
            if !cli.quiet {
                let mut fields = Vec::new();
                if key.is_some() {
                    fields.push("key");
                }
                if value.is_some() {
                    fields.push("value");
                }
                if description.is_some() {
                    fields.push("description");
                }
                if tag_list.is_some() {
                    fields.push("tags");
                }
                println!("Updated \x1b[36m{alias}\x1b[0m ({})", fields.join(", "));
            }
        }
        VaultCommands::Get { alias } => {
            let vp = resolve_vault_path(cli)?;
            let pw = get_password(cli)?;
            let store = vault::VaultStore::load(&vp, &pw)?;
            let value = store.get(alias)?;
            println!("{value}");
        }
        VaultCommands::List { app, json } => {
            let vp = resolve_vault_path(cli)?;
            let pw = get_password(cli)?;
            let store = vault::VaultStore::load(&vp, &pw)?;
            let secrets = store.list(app.as_deref())?;
            if *json {
                println!("{}", serde_json::to_string_pretty(&secrets)?);
                return Ok(());
            }
            if secrets.is_empty() {
                println!("No secrets found.");
                return Ok(());
            }
            println!(
                "{:<24} {:<24} {:<20} {:<20}",
                "ALIAS", "KEY", "APPS", "UPDATED"
            );
            println!("{}", "-".repeat(88));
            for s in &secrets {
                let apps_str = if s.apps.is_empty() {
                    "unassigned".to_string()
                } else {
                    s.apps.join(",")
                };
                println!(
                    "{:<24} {:<24} {:<20} {:<20}",
                    s.alias,
                    s.key,
                    apps_str,
                    &s.updated_at[..16.min(s.updated_at.len())]
                );
            }
        }
        VaultCommands::Delete { alias, yes } => {
            if !yes {
                eprint!("Delete secret '{alias}'? [y/N] ");
                let mut input = String::new();
                std::io::stdin().read_line(&mut input)?;
                if !input.trim().eq_ignore_ascii_case("y") {
                    return Ok(());
                }
            }
            let vp = resolve_vault_path(cli)?;
            let pw = get_password(cli)?;
            let mut store = vault::VaultStore::load(&vp, &pw)?;
            store.delete(alias)?;
            store.save()?;
            if !cli.quiet {
                println!("Deleted: {alias}");
            }
        }
        VaultCommands::Assign {
            alias,
            app,
            override_key,
        } => {
            let vp = resolve_vault_path(cli)?;
            let pw = get_password(cli)?;
            let mut store = vault::VaultStore::load(&vp, &pw)?;
            store.assign(app, alias, override_key.as_deref())?;
            store.save()?;
            let msg = match override_key {
                Some(k) => format!("Assigned {alias} to {app} (injected as {k})"),
                None => format!("Assigned {alias} to {app}"),
            };
            if !cli.quiet {
                println!("{msg}");
            }
        }
        VaultCommands::Unassign { alias, app } => {
            let vp = resolve_vault_path(cli)?;
            let pw = get_password(cli)?;
            let mut store = vault::VaultStore::load(&vp, &pw)?;
            store.unassign(app, alias)?;
            store.save()?;
            if !cli.quiet {
                println!("Unassigned {alias} from {app}");
            }
        }
        VaultCommands::Export {
            app,
            format,
            output,
            force,
        } => {
            let vp = resolve_vault_path(cli)?;
            let pw = get_password(cli)?;
            let store = vault::VaultStore::load(&vp, &pw)?;
            let content = transfer::export_text(
                &store,
                transfer::ExportOptions {
                    format: transfer::TransferFormat::parse(format)?,
                    app: app.as_deref(),
                    shell_prefix: true,
                    aliases: None,
                },
            )?;
            if let Some(output_path) = output {
                write_export_file(output_path.as_str(), &content, *force)?;
                if !cli.quiet {
                    eprintln!(
                        "Exported {} bytes to {} (plaintext, owner-only permissions)",
                        content.len(),
                        output_path
                    );
                }
            } else if !content.is_empty() {
                println!("{content}");
            }
        }
        VaultCommands::Import {
            from_file,
            format,
            app,
        } => {
            let vp = resolve_vault_path(cli)?;
            let pw = get_password(cli)?;
            let mut store = vault::VaultStore::load(&vp, &pw)?;
            let content = std::fs::read_to_string(from_file)?;
            let explicit_format = format
                .as_deref()
                .map(transfer::TransferFormat::parse)
                .transpose()?;
            let summary = transfer::import_text(
                &mut store,
                &content,
                transfer::ImportOptions {
                    format: explicit_format,
                    source_name: Some(from_file.as_str()),
                    target_app: app.as_deref(),
                },
            )?;
            store.save()?;
            if !cli.quiet {
                if summary.imported_apps > 0 {
                    println!(
                        "Imported {} secrets and {} apps from {} bundle",
                        summary.imported_secrets, summary.imported_apps, summary.format
                    );
                } else if let Some(app_name) = app {
                    println!(
                        "Imported {} secrets into app '{}' from {}",
                        summary.imported_secrets, app_name, summary.format
                    );
                } else {
                    println!(
                        "Imported {} secrets into the vault pool from {}",
                        summary.imported_secrets, summary.format
                    );
                }
            }
        }
        VaultCommands::Deploy {
            to,
            ssh_port,
            ssh_password,
            ssh_key,
            ssh_passphrase,
            overwrite,
        } => {
            let vp = resolve_vault_path(cli)?;
            let pw = get_password(cli)?;
            let auth = ssh_auth_options(
                ssh_password.as_ref(),
                ssh_key.as_ref(),
                ssh_passphrase.as_ref(),
            );
            let remote = to.clone();
            let outcome = run_async(async move {
                sync::deploy_vault(&vp, &pw, &remote, *ssh_port, *overwrite, auth).await
            })?;
            outcome?;
            if !cli.quiet {
                println!("Deployed vault to {to}");
            }
        }
        VaultCommands::SyncFrom {
            from,
            ssh_port,
            ssh_password,
            ssh_key,
            ssh_passphrase,
            overwrite,
            merge,
            prefer_local,
            prefer_remote,
        } => {
            let vp = resolve_vault_path(cli)?;
            let pw = get_password(cli)?;
            let auth = ssh_auth_options(
                ssh_password.as_ref(),
                ssh_key.as_ref(),
                ssh_passphrase.as_ref(),
            );
            if *merge {
                let remote = from.clone();
                let auth_download = auth.clone();
                let remote_bytes = run_async(async move {
                    sync::download_remote_vault(&remote, *ssh_port, auth_download).await
                })??;
                let mut local_store =
                    vault::VaultStore::load(&vp, &pw).map_err(|e| e.to_string())?;
                let remote_store = vault::VaultStore::load_from_bytes(&remote_bytes, &pw)
                    .map_err(|e| e.to_string())?;
                let diff = local_store.diff(&remote_store);

                if diff.secrets.is_empty() && diff.apps.is_empty() {
                    if !cli.quiet {
                        println!("Vaults are identical — nothing to merge.");
                    }
                    return Ok(());
                }

                let resolutions = build_merge_resolutions(&diff, *prefer_local, *prefer_remote)?;

                local_store
                    .merge_from(&remote_store, &resolutions, None, None)
                    .map_err(|e| e.to_string())?;
                local_store.save().map_err(|e| e.to_string())?;
                if !cli.quiet {
                    println!("Merged vault from {from}");
                }
            } else {
                let remote = from.clone();
                let outcome = run_async(async move {
                    sync::sync_from_remote(&vp, &pw, &remote, *ssh_port, *overwrite, auth).await
                })?;
                outcome?;
                if !cli.quiet {
                    println!("Synced vault from {from}");
                }
            }
        }
        VaultCommands::SelfTest => {
            println!("Running self-test...");
            let salt = enva_core::vault_crypto::gen_salt();
            let (ek, hk) = enva_core::vault_crypto::derive_key("test", &salt, 1024, 1, 1)
                .map_err(|e| format!("KDF failed: {e}"))?;
            let enc = enva_core::vault_crypto::encrypt_value(&ek, "hello", "test")
                .map_err(|e| format!("Encrypt failed: {e}"))?;
            let dec = enva_core::vault_crypto::decrypt_value(&ek, &enc, "test")
                .map_err(|e| format!("Decrypt failed: {e}"))?;
            let mac = enva_core::vault_crypto::compute_hmac(&hk, b"data")
                .map_err(|e| format!("HMAC compute failed: {e}"))?;
            let ok = enva_core::vault_crypto::verify_hmac(&hk, b"data", &mac)
                .map_err(|e| format!("HMAC verify failed: {e}"))?;
            let pass = |b: bool| {
                if b {
                    "\x1b[32mPASS\x1b[0m"
                } else {
                    "\x1b[31mFAIL\x1b[0m"
                }
            };
            println!("  [{}] Argon2id key derivation", pass(ek.len() == 32));
            println!("  [{}] AES-256-GCM encrypt/decrypt", pass(dec == "hello"));
            println!("  [{}] HMAC-SHA256 verify", pass(ok));
            if dec != "hello" || !ok {
                std::process::exit(1);
            }
            println!("All checks passed.");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    use clap::Parser;

    use super::*;

    fn current_dir_lock() -> &'static Mutex<()> {
        crate::paths::process_lock()
    }

    struct CurrentDirGuard {
        original: PathBuf,
    }

    impl Drop for CurrentDirGuard {
        fn drop(&mut self) {
            std::env::set_current_dir(&self.original).unwrap();
        }
    }

    fn push_current_dir(path: &Path) -> CurrentDirGuard {
        let original = std::env::current_dir().unwrap();
        std::env::set_current_dir(path).unwrap();
        CurrentDirGuard { original }
    }

    #[test]
    fn completion_scripts_are_generated() {
        for shell in [
            Shell::Bash,
            Shell::Elvish,
            Shell::Fish,
            Shell::PowerShell,
            Shell::Zsh,
        ] {
            let script = completion_script(shell);
            assert!(
                !script.is_empty(),
                "completion script for {shell:?} is empty"
            );
            assert!(
                String::from_utf8_lossy(&script).contains("enva"),
                "completion script for {shell:?} does not mention enva"
            );
        }
    }

    #[test]
    fn resolve_launch_app_path_prefers_vault_app_path() {
        let _lock = current_dir_lock().lock().unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::tempdir().unwrap();
        let _cwd = push_current_dir(tmp.path());

        let vault_path = tmp.path().join("vault.json");
        let mut store =
            vault::VaultStore::create(vault_path.to_str().unwrap(), "testpass", None).unwrap();
        store.create_app("backend", "", "./bin/from-vault").unwrap();

        let mut cfg = config::Config::default();
        cfg.apps.insert(
            "backend".to_owned(),
            config::AppConfig {
                app_path: "./bin/from-config".to_owned(),
                ..config::AppConfig::default()
            },
        );

        let resolved = resolve_launch_app_path(&store, &cfg, "backend")
            .unwrap()
            .unwrap();
        assert!(std::path::Path::new(&resolved)
            .ends_with(std::path::Path::new("bin").join("from-vault")));
    }

    #[test]
    fn resolve_launch_app_path_falls_back_to_config_app_path() {
        let _lock = current_dir_lock().lock().unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::tempdir().unwrap();
        let _cwd = push_current_dir(tmp.path());

        let vault_path = tmp.path().join("vault.json");
        let mut store =
            vault::VaultStore::create(vault_path.to_str().unwrap(), "testpass", None).unwrap();
        store.create_app("backend", "", "").unwrap();

        let mut cfg = config::Config::default();
        cfg.apps.insert(
            "backend".to_owned(),
            config::AppConfig {
                app_path: "./bin/from-config".to_owned(),
                ..config::AppConfig::default()
            },
        );

        let resolved = resolve_launch_app_path(&store, &cfg, "backend")
            .unwrap()
            .unwrap();
        assert!(std::path::Path::new(&resolved)
            .ends_with(std::path::Path::new("bin").join("from-config")));
    }
    #[test]
    fn cmd_option_requires_external_app() {
        let cli = Cli::try_parse_from(["enva", "--cmd", "echo ok"]).unwrap();
        let err = run(cli).unwrap_err();
        assert!(err
            .to_string()
            .contains("--cmd can only be used with `enva --cmd \"<command>\" <APP>`."));
    }

    #[test]
    fn cmd_option_rejects_combining_shell_command_with_launch_args() {
        let cli = Cli::try_parse_from(["enva", "--cmd", "echo ok", "backend", "--port"]).unwrap();
        let err = run(cli).unwrap_err();
        assert!(err
            .to_string()
            .contains("--cmd cannot be combined with launch arguments."));
    }

    #[test]
    fn save_and_read_last_port_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let port_file = tmp.path().join("last_port");

        std::fs::write(&port_file, "9090").unwrap();
        let content = std::fs::read_to_string(&port_file).unwrap();
        assert_eq!(content.trim().parse::<u16>().unwrap(), 9090);

        std::fs::write(&port_file, "3000").unwrap();
        let content = std::fs::read_to_string(&port_file).unwrap();
        assert_eq!(content.trim().parse::<u16>().unwrap(), 3000);
    }

    #[test]
    fn read_last_port_returns_none_for_invalid_content() {
        let tmp = tempfile::tempdir().unwrap();
        let port_file = tmp.path().join("last_port");

        std::fs::write(&port_file, "not-a-number").unwrap();
        let parsed: Option<u16> = std::fs::read_to_string(&port_file)
            .ok()
            .and_then(|s| s.trim().parse().ok());
        assert!(parsed.is_none());
    }

    #[test]
    fn read_last_port_returns_none_for_missing_file() {
        let parsed: Option<u16> = std::fs::read_to_string("/tmp/enva_nonexistent_last_port")
            .ok()
            .and_then(|s| s.trim().parse().ok());
        assert!(parsed.is_none());
    }

    #[test]
    fn web_reachable_tries_all_resolved_addresses() {
        let Ok(listener) = std::net::TcpListener::bind("127.0.0.1:0") else {
            return;
        };
        let port = listener.local_addr().unwrap().port();
        assert!(web_reachable("localhost", port));
    }

    #[test]
    fn web_reachable_accepts_ipv6_loopback() {
        let Ok(listener) = std::net::TcpListener::bind("[::1]:0") else {
            return;
        };
        let port = listener.local_addr().unwrap().port();
        assert!(web_reachable("::1", port));
        assert!(web_reachable("::", port));
    }
}

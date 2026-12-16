mod common;

use common::{create_test_vault, enva_cmd, vault_assign, vault_assign_with_override, vault_set};
#[cfg(unix)]
use common::{rename_app_in_vault, rename_secret_in_vault};
use mockito::Server;
use predicates::prelude::*;
use sha2::{Digest, Sha256};
use std::fs;

#[test]
fn help_shows_enva_branding() {
    enva_cmd()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("Enva"))
        .stdout(predicate::str::contains("enva <APP>"))
        .stdout(predicate::str::contains("--cmd"))
        .stdout(predicate::str::contains("vault"));
}

#[test]
fn serve_help_shows_short_port_flag() {
    enva_cmd()
        .args(["serve", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("-p, --port"))
        .stdout(predicate::str::contains("--host"));
}

#[test]
fn vault_init_creates_file() {
    let tmp = tempfile::tempdir().unwrap();
    let vault_path = create_test_vault(tmp.path(), "testpass123");
    assert!(vault_path.exists());
    let content = fs::read_to_string(&vault_path).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&content).unwrap();
    assert!(parsed.get("_meta").is_some());
    assert!(parsed.get("secrets").is_some());
    assert!(parsed.get("apps").is_some());
}

#[cfg(unix)]
#[test]
fn vault_init_expands_tilde_path() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    fs::create_dir_all(&home).unwrap();

    enva_cmd()
        .current_dir(tmp.path())
        .env("HOME", &home)
        .args([
            "vault",
            "init",
            "--vault",
            "~/tilde.vault.json",
            "--password-stdin",
        ])
        .write_stdin("testpass123\n")
        .assert()
        .success();

    assert!(home.join("tilde.vault.json").exists());
}

#[test]
fn vault_init_uses_configured_kdf_parameters() {
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path().join("config.yaml");
    fs::write(
        &config,
        "defaults:\n  kdf:\n    memory_cost: 8192\n    time_cost: 1\n    parallelism: 1\n",
    )
    .unwrap();
    let vault_path = tmp.path().join("kdf.vault.json");

    enva_cmd()
        .args([
            "vault",
            "init",
            "--vault",
            vault_path.to_str().unwrap(),
            "--config",
            config.to_str().unwrap(),
            "--password-stdin",
        ])
        .write_stdin("testpass123\n")
        .assert()
        .success();

    let parsed: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&vault_path).unwrap()).unwrap();
    assert_eq!(parsed["_meta"]["kdf"]["memory_cost"], 8192);
    assert_eq!(parsed["_meta"]["kdf"]["time_cost"], 1);
    assert_eq!(parsed["_meta"]["kdf"]["parallelism"], 1);
}

#[test]
fn vault_set_get_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(vps, "testpass", "my-secret", "MY_VAR", "secret_value");

    enva_cmd()
        .args(["vault", "get", "my-secret"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("secret_value"));
}

#[test]
fn vault_list_shows_secrets() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(
        vps,
        "testpass",
        "db-url",
        "DATABASE_URL",
        "postgres://localhost",
    );

    enva_cmd()
        .args(["vault", "list"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("db-url"))
        .stdout(predicate::str::contains("DATABASE_URL"));
}

#[test]
fn doctor_reports_vault_and_web_settings() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    let output = enva_cmd()
        .args(["doctor", "--vault", vps, "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(parsed["vault_path"], vps);
    assert_eq!(parsed["vault_exists"], true);
    assert!(parsed["version"].as_str().unwrap().starts_with("2."));
    assert!(parsed["vault_size_bytes"].as_u64().unwrap() > 0);
    assert_eq!(parsed["vault_format"], "2.1");
    assert!(parsed["vault_created_at"].as_str().is_some());
    assert!(parsed["vault_updated_at"].as_str().is_some());
    assert_eq!(parsed["vault_readable"], true);
    assert_eq!(parsed["vault_writable"], true);
    assert_eq!(parsed["vault_parseable"], true);
    #[cfg(unix)]
    assert_eq!(parsed["vault_mode_secure"], true);
    #[cfg(not(unix))]
    assert!(parsed["vault_mode_secure"].is_null());
    assert!(parsed["web"]["port"].as_u64().unwrap() > 0);
    assert!(parsed["web"]["reachable"].is_boolean());
}

#[test]
fn doctor_human_output_includes_paths_and_web_settings() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    enva_cmd()
        .args(["doctor", "--vault", vps])
        .assert()
        .success()
        .stdout(predicate::str::contains("Enva doctor"))
        .stdout(predicate::str::contains(vps))
        .stdout(predicate::str::contains("web:"))
        .stdout(predicate::str::contains("exists:  true"));
}

#[test]
fn non_interactive_vault_password_error() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");

    enva_cmd()
        .args(["vault", "list", "--json", "--vault"])
        .arg(&vp)
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "use --password-stdin or ENVA_PASSWORD",
        ));
}

#[test]
fn doctor_reports_config_file_existence() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let config = tmp.path().join("enva.yaml");
    fs::write(&config, "").unwrap();

    let output = enva_cmd()
        .args(["doctor", "--json", "--vault"])
        .arg(&vp)
        .args(["--config"])
        .arg(&config)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(parsed["config_exists"], true);
    assert_eq!(parsed["config_valid"], true);
    assert_eq!(
        parsed["config_files"].as_array().unwrap().last().unwrap(),
        config.to_string_lossy().as_ref()
    );
    assert_eq!(
        parsed["config_files_valid"]
            .as_array()
            .unwrap()
            .last()
            .unwrap(),
        true
    );
}

#[test]
fn doctor_reports_unreachable_web_port() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let config = tmp.path().join("enva.yaml");
    fs::write(&config, "web:\n  host: \"127.0.0.1\"\n  port: 1\n").unwrap();

    let output = enva_cmd()
        .args(["doctor", "--json", "--vault"])
        .arg(&vp)
        .args(["--config"])
        .arg(&config)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(parsed["web"]["port"], 1);
    assert_eq!(parsed["web"]["reachable"], false);
}

#[test]
fn doctor_reports_reachable_web_port() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let config = tmp.path().join("enva.yaml");
    fs::write(
        &config,
        format!("web:\n  host: \"127.0.0.1\"\n  port: {port}\n"),
    )
    .unwrap();

    let output = enva_cmd()
        .args(["doctor", "--json", "--vault"])
        .arg(&vp)
        .args(["--config"])
        .arg(&config)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(parsed["web"]["port"], port);
    assert_eq!(parsed["web"]["reachable"], true);
}

#[test]
fn doctor_treats_a_directory_as_missing_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let output = enva_cmd()
        .args(["doctor", "--json", "--vault"])
        .arg(dir)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(parsed["vault_exists"], false);

    enva_cmd()
        .args(["doctor", "--strict", "--vault"])
        .arg(dir)
        .assert()
        .failure();
}

#[test]
fn doctor_deduplicates_explicit_global_config() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let config_dir = tmp.path().join("config");
    fs::create_dir_all(&config_dir).unwrap();
    let config = config_dir.join("config.yaml");
    fs::write(&config, "").unwrap();

    let output = enva_cmd()
        .env("ENVA_CONFIG_DIR", &config_dir)
        .args(["doctor", "--json", "--vault"])
        .arg(&vp)
        .args(["--config"])
        .arg(&config)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(parsed["config_files"].as_array().unwrap().len(), 1);
    assert_eq!(parsed["config_files_valid"][0], true);
}

#[test]
fn doctor_reports_config_precedence() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let project = tmp.path().join("project");
    fs::create_dir_all(&project).unwrap();
    let global_dir = tmp.path().join("global");
    fs::create_dir_all(&global_dir).unwrap();
    let global = global_dir.join("config.yaml");
    let project_config = project.join(".enva.yaml");
    let env_config = project.join(".enva.staging.yaml");
    let explicit = tmp.path().join("explicit.yaml");
    for path in [&global, &project_config, &env_config, &explicit] {
        fs::write(path, "").unwrap();
    }

    let output = enva_cmd()
        .current_dir(&project)
        .env("ENVA_CONFIG_DIR", &global_dir)
        .args(["doctor", "--json", "--env", "staging", "--vault"])
        .arg(&vp)
        .args(["--config"])
        .arg(&explicit)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    let canonical = |path: &str| {
        fs::canonicalize(path)
            .unwrap()
            .to_string_lossy()
            .into_owned()
    };
    let files: Vec<String> = parsed["config_files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| canonical(v.as_str().unwrap()))
        .collect();
    let expected: Vec<String> = [&global, &project_config, &env_config, &explicit]
        .iter()
        .map(|path| canonical(path.to_str().unwrap()))
        .collect();
    assert_eq!(files, expected);
    assert!(parsed["config_files_valid"]
        .as_array()
        .unwrap()
        .iter()
        .all(|v| v == true));
}

#[test]
fn doctor_reports_global_config_file() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let config_dir = tmp.path().join("config");
    fs::create_dir_all(&config_dir).unwrap();
    let config = config_dir.join("config.yaml");
    fs::write(&config, "web: []\n").unwrap();

    let output = enva_cmd()
        .env("ENVA_CONFIG_DIR", &config_dir)
        .args(["doctor", "--json", "--vault"])
        .arg(&vp)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(parsed["config_files"][0], config.to_string_lossy().as_ref());
    assert_eq!(parsed["config_files_valid"][0], false);

    enva_cmd()
        .env("ENVA_CONFIG_DIR", &config_dir)
        .args(["doctor", "--strict", "--vault"])
        .arg(&vp)
        .assert()
        .failure()
        .stderr(predicate::str::contains("config file is invalid"));
}

#[test]
fn doctor_reports_missing_config_file() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let config = tmp.path().join("missing.yaml");

    let output = enva_cmd()
        .args(["doctor", "--json", "--vault"])
        .arg(&vp)
        .args(["--config"])
        .arg(&config)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(parsed["config_exists"], false);
    assert!(parsed["config_valid"].is_null());

    enva_cmd()
        .args(["doctor", "--strict", "--json", "--vault"])
        .arg(&vp)
        .args(["--config"])
        .arg(&config)
        .assert()
        .failure()
        .stderr(predicate::str::contains("config file not found"));
}

#[test]
fn doctor_reports_invalid_config_schema() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let config = tmp.path().join("enva.yaml");
    fs::write(&config, "web: []\n").unwrap();

    let output = enva_cmd()
        .args(["doctor", "--json", "--vault"])
        .arg(&vp)
        .args(["--config"])
        .arg(&config)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(parsed["config_valid"], false);

    enva_cmd()
        .args(["doctor", "--strict", "--json", "--vault"])
        .arg(&vp)
        .args(["--config"])
        .arg(&config)
        .assert()
        .failure()
        .stderr(predicate::str::contains("config file is invalid"));
}

#[test]
fn doctor_reports_invalid_config_yaml() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let config = tmp.path().join("enva.yaml");
    fs::write(&config, "web: [").unwrap();

    let output = enva_cmd()
        .args(["doctor", "--json", "--vault"])
        .arg(&vp)
        .args(["--config"])
        .arg(&config)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(parsed["config_exists"], true);
    assert_eq!(parsed["config_valid"], false);
}

#[cfg(unix)]
#[test]
fn doctor_reports_insecure_vault_mode() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let original = fs::metadata(&vp).unwrap().permissions();
    let mut insecure = original.clone();
    insecure.set_mode(0o644);
    fs::set_permissions(&vp, insecure).unwrap();

    let output = enva_cmd()
        .args(["doctor", "--json", "--vault"])
        .arg(&vp)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(parsed["vault_mode_secure"], false);

    enva_cmd()
        .args(["doctor", "--strict", "--vault"])
        .arg(&vp)
        .assert()
        .failure()
        .stderr(predicate::str::contains("permissions are too open"));

    fs::set_permissions(&vp, original).unwrap();
}

#[cfg(unix)]
#[test]
fn doctor_reports_unreadable_vault() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let original = fs::metadata(&vp).unwrap().permissions();
    let mut denied = original.clone();
    denied.set_mode(0o000);
    fs::set_permissions(&vp, denied).unwrap();

    let output = enva_cmd()
        .args(["doctor", "--json", "--vault"])
        .arg(&vp)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(parsed["vault_exists"], true);
    assert_eq!(parsed["vault_readable"], false);
    assert_eq!(parsed["vault_writable"], false);

    enva_cmd()
        .args(["doctor", "--strict", "--vault"])
        .arg(&vp)
        .assert()
        .failure()
        .stderr(predicate::str::contains("not readable"));

    fs::set_permissions(&vp, original).unwrap();
}

#[test]
fn doctor_reports_non_json_vault() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = tmp.path().join("broken.json");
    fs::write(&vp, "not json").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&vp, fs::Permissions::from_mode(0o600)).unwrap();
    }

    let output = enva_cmd()
        .args(["doctor", "--json", "--vault"])
        .arg(&vp)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(parsed["vault_exists"], true);
    assert_eq!(parsed["vault_parseable"], false);

    enva_cmd()
        .args(["doctor", "--strict", "--vault"])
        .arg(&vp)
        .assert()
        .failure()
        .stderr(predicate::str::contains("not valid JSON"));
}

#[test]
fn doctor_strict_fails_when_vault_metadata_is_missing() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = tmp.path().join("empty.json");
    fs::write(&vp, "{}").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&vp, fs::Permissions::from_mode(0o600)).unwrap();
    }

    enva_cmd()
        .args(["doctor", "--strict", "--vault"])
        .arg(&vp)
        .assert()
        .failure()
        .stderr(predicate::str::contains("metadata is missing"));
}

#[test]
fn doctor_strict_fails_when_vault_is_missing() {
    let tmp = tempfile::tempdir().unwrap();
    let missing = tmp.path().join("missing.json");
    enva_cmd()
        .args(["doctor", "--strict", "--vault"])
        .arg(&missing)
        .assert()
        .failure()
        .stderr(predicate::str::contains("vault file not found"));
    enva_cmd()
        .args(["doctor", "--strict", "--json", "--vault"])
        .arg(&missing)
        .assert()
        .failure()
        .stderr(predicate::str::contains("vault file not found"));
}

#[test]
fn vault_list_json_stdout_survives_invalid_config() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let config = tmp.path().join("bad.yaml");
    fs::write(&config, "web: [").unwrap();

    let output = enva_cmd()
        .args(["vault", "list", "--json"])
        .arg("--vault")
        .arg(&vp)
        .arg("--config")
        .arg(&config)
        .args(["--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .get_output()
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(parsed, serde_json::json!([]));
}

#[test]
fn vault_list_json_emits_metadata_without_values() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();
    vault_set(
        vps,
        "testpass",
        "db-url",
        "DATABASE_URL",
        "postgres://localhost",
    );

    let output = enva_cmd()
        .args(["vault", "list", "--json"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    let entry = parsed.as_array().unwrap().first().unwrap();
    assert_eq!(entry["alias"], "db-url");
    assert_eq!(entry["key"], "DATABASE_URL");
    assert!(entry.get("created_at").is_some());
    assert!(entry.get("value").is_none());
}

#[test]
fn vault_list_json_empty_vault_is_an_empty_array() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    let output = enva_cmd()
        .args(["vault", "list", "--json"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(parsed, serde_json::json!([]));
}

#[test]
fn vault_list_json_filters_by_app() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();
    vault_set(vps, "testpass", "assigned", "ASSIGNED", "one");
    vault_set(vps, "testpass", "unassigned", "UNASSIGNED", "two");
    vault_assign(vps, "testpass", "assigned", "app-one");

    let output = enva_cmd()
        .args(["vault", "list", "--json", "--app", "app-one"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    let entries = parsed.as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["alias"], "assigned");
}

#[test]
fn app_injection_dry_run() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(vps, "testpass", "api-key", "API_KEY", "k3y123");
    vault_assign(vps, "testpass", "api-key", "backend");

    enva_cmd()
        .args(["--vault", vps, "--password-stdin", "backend"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("API_KEY"))
        .stdout(predicate::str::contains("<redacted>"));
}

#[cfg(unix)]
#[test]
fn relative_vault_path_and_config_app_path_launch() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = tempfile::tempdir().unwrap();
    let vault_rel = "./relative.vault.json";

    enva_cmd()
        .current_dir(tmp.path())
        .args(["vault", "init", "--vault", vault_rel, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success();

    enva_cmd()
        .current_dir(tmp.path())
        .args([
            "vault",
            "set",
            "launch-secret",
            "-k",
            "RELATIVE_APP_SECRET",
            "-V",
            "launched-from-relative",
        ])
        .args(["--vault", vault_rel, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success();

    enva_cmd()
        .current_dir(tmp.path())
        .args(["vault", "assign", "launch-secret", "--app", "relapp"])
        .args(["--vault", vault_rel, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success();

    let bin_dir = tmp.path().join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    let script_path = bin_dir.join("print-secret.sh");
    fs::write(
        &script_path,
        "#!/bin/sh\nprintf '%s' \"$RELATIVE_APP_SECRET\"\n",
    )
    .unwrap();
    let mut permissions = fs::metadata(&script_path).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&script_path, permissions).unwrap();

    fs::write(
        tmp.path().join(".enva.yaml"),
        "apps:\n  relapp:\n    app_path: \"./bin/print-secret.sh\"\n",
    )
    .unwrap();

    enva_cmd()
        .current_dir(tmp.path())
        .args(["--vault", vault_rel, "--password-stdin", "relapp"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("launched-from-relative"));
}

#[cfg(unix)]
#[test]
fn relative_vault_path_and_config_app_path_launch_forwards_args() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = tempfile::tempdir().unwrap();
    let vault_rel = "./relative.vault.json";

    enva_cmd()
        .current_dir(tmp.path())
        .args(["vault", "init", "--vault", vault_rel, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success();

    enva_cmd()
        .current_dir(tmp.path())
        .args([
            "vault",
            "set",
            "launch-secret",
            "-k",
            "RELATIVE_APP_SECRET",
            "-V",
            "args-forwarded",
        ])
        .args(["--vault", vault_rel, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success();

    enva_cmd()
        .current_dir(tmp.path())
        .args(["vault", "assign", "launch-secret", "--app", "relapp"])
        .args(["--vault", vault_rel, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success();

    let bin_dir = tmp.path().join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    let script_path = bin_dir.join("print-secret-and-args.sh");
    fs::write(
        &script_path,
        "#!/bin/sh\nprintf 'env=%s\\n' \"$RELATIVE_APP_SECRET\"\nfor arg in \"$@\"; do\n  printf 'arg=%s\\n' \"$arg\"\ndone\n",
    )
    .unwrap();
    let mut permissions = fs::metadata(&script_path).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&script_path, permissions).unwrap();

    fs::write(
        tmp.path().join(".enva.yaml"),
        "apps:\n  relapp:\n    app_path: \"./bin/print-secret-and-args.sh\"\n",
    )
    .unwrap();

    enva_cmd()
        .current_dir(tmp.path())
        .args([
            "--vault",
            vault_rel,
            "--password-stdin",
            "relapp",
            "--port",
            "3000",
            "--",
            "--literal",
        ])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("env=args-forwarded"))
        .stdout(predicate::str::contains("arg=--port"))
        .stdout(predicate::str::contains("arg=3000"))
        .stdout(predicate::str::contains("arg=--"))
        .stdout(predicate::str::contains("arg=--literal"));
}

#[cfg(unix)]
#[test]
fn app_injection_exec() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(
        vps,
        "testpass",
        "test-var",
        "TEST_ENVA_VAR",
        "injected_value",
    );
    vault_assign(vps, "testpass", "test-var", "myapp");

    enva_cmd()
        .args([
            "--cmd",
            "printenv TEST_ENVA_VAR",
            "--vault",
            vps,
            "--password-stdin",
            "myapp",
        ])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("injected_value"));
}

#[cfg(unix)]
#[test]
fn app_injection_and_export_resolve_env_refs_in_assignment_order() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(vps, "testpass", "early-zeta", "ZZZ", "root-value");
    vault_set(vps, "testpass", "late-alpha", "AAA", "$ZZZ/suffix");
    vault_assign(vps, "testpass", "early-zeta", "chainapp");
    vault_assign(vps, "testpass", "late-alpha", "chainapp");

    enva_cmd()
        .args([
            "--cmd",
            "printf '%s|%s' \"$ZZZ\" \"$AAA\"",
            "--vault",
            vps,
            "--password-stdin",
            "chainapp",
        ])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("root-value|root-value/suffix"));

    let exported = enva_cmd()
        .args(["vault", "export", "--app", "chainapp"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();

    assert_eq!(
        String::from_utf8(exported).unwrap().trim(),
        "export ZZZ=root-value\nexport AAA=root-value/suffix"
    );
}

#[test]
fn app_launch_with_args_requires_configured_app_path() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(
        vps,
        "testpass",
        "test-var",
        "TEST_ENVA_VAR",
        "injected_value",
    );
    vault_assign(vps, "testpass", "test-var", "myapp");

    enva_cmd()
        .args([
            "--vault",
            vps,
            "--password-stdin",
            "myapp",
            "--port",
            "3000",
        ])
        .write_stdin("testpass\n")
        .assert()
        .failure()
        .stderr(predicate::str::contains("no configured app_path"))
        .stderr(predicate::str::contains("enva --cmd"));
}

#[cfg(unix)]
#[test]
fn renamed_secret_alias_preserves_dry_run_and_exec_injection() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(vps, "testpass", "db", "DATABASE_URL", "postgres://renamed");
    vault_assign_with_override(vps, "testpass", "db", "backend", "BACKEND_DB");
    rename_secret_in_vault(vps, "testpass", "db", "primary-db");

    enva_cmd()
        .args(["--vault", vps, "--password-stdin", "backend"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("BACKEND_DB"))
        .stdout(predicate::str::contains("<redacted>"));

    enva_cmd()
        .args([
            "--cmd",
            "printenv BACKEND_DB",
            "--vault",
            vps,
            "--password-stdin",
            "backend",
        ])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("postgres://renamed"));

    enva_cmd()
        .args(["vault", "get", "primary-db"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("postgres://renamed"));

    enva_cmd()
        .args(["vault", "get", "db"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .failure();
}

#[cfg(unix)]
#[test]
fn renamed_app_name_preserves_exec_injection_for_new_name() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(vps, "testpass", "api-key", "API_KEY", "renamed-app-secret");
    vault_assign_with_override(vps, "testpass", "api-key", "backend", "RENAMED_KEY");
    rename_app_in_vault(vps, "testpass", "backend", "api-service");

    enva_cmd()
        .args([
            "--cmd",
            "printenv RENAMED_KEY",
            "--vault",
            vps,
            "--password-stdin",
            "api-service",
        ])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("renamed-app-secret"));

    enva_cmd()
        .args(["--vault", vps, "--password-stdin", "backend"])
        .write_stdin("testpass\n")
        .assert()
        .failure();
}

#[test]
fn vault_self_test_passes() {
    enva_cmd()
        .args(["vault", "self-test"])
        .assert()
        .success()
        .stdout(predicate::str::contains("All checks passed"));
}

#[test]
fn vault_delete_removes_secret() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(vps, "testpass", "to-delete", "DEL_VAR", "val");

    enva_cmd()
        .args(["vault", "delete", "to-delete", "--yes"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success();

    enva_cmd()
        .args(["vault", "get", "to-delete"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .failure();
}

#[test]
fn vault_unassign_removes_from_app() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(vps, "testpass", "s1", "S1_KEY", "val1");
    vault_assign(vps, "testpass", "s1", "myapp");

    enva_cmd()
        .args(["vault", "unassign", "s1", "--app", "myapp"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success();

    enva_cmd()
        .args(["--vault", vps, "--password-stdin", "myapp"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("No secrets assigned"));
}

#[test]
fn vault_export_env_format() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(vps, "testpass", "ex-key", "EXPORT_VAR", "export_val");
    vault_assign(vps, "testpass", "ex-key", "exapp");

    enva_cmd()
        .args(["vault", "export", "--app", "exapp"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("export EXPORT_VAR="));
}

#[test]
fn vault_export_output_writes_private_file_and_respects_force() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();
    vault_set(
        vps,
        "testpass",
        "export-file",
        "EXPORT_FILE_VAR",
        "first-value",
    );

    let output_path = tmp.path().join("export.env");
    enva_cmd()
        .args(["vault", "export", "--output"])
        .arg(&output_path)
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::is_empty())
        .stderr(predicate::str::contains("Exported"));

    let content = fs::read_to_string(&output_path).unwrap();
    assert!(content.contains("export EXPORT_FILE_VAR=first-value"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&output_path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    enva_cmd()
        .args(["vault", "export", "--output"])
        .arg(&output_path)
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .failure()
        .stderr(predicate::str::contains("already exists"));
    assert_eq!(fs::read_to_string(&output_path).unwrap(), content);

    vault_set(
        vps,
        "testpass",
        "export-file",
        "EXPORT_FILE_VAR",
        "second-value",
    );
    enva_cmd()
        .args(["vault", "export", "--force", "--output"])
        .arg(&output_path)
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success();
    assert!(fs::read_to_string(&output_path)
        .unwrap()
        .contains("export EXPORT_FILE_VAR=second-value"));
}

#[test]
fn vault_export_json_format() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(vps, "testpass", "jk", "JSON_KEY", "json_val");
    vault_assign(vps, "testpass", "jk", "jsonapp");

    let output = enva_cmd()
        .args(["vault", "export", "--app", "jsonapp", "--format", "json"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();

    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(parsed["JSON_KEY"], "json_val");
}

#[test]
fn vault_edit_updates_key() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(vps, "testpass", "edit-me", "OLD_KEY", "the-value");

    enva_cmd()
        .args(["vault", "edit", "edit-me", "--key", "NEW_KEY"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("Updated"))
        .stdout(predicate::str::contains("key"));

    enva_cmd()
        .args(["vault", "list"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("NEW_KEY"));

    enva_cmd()
        .args(["vault", "get", "edit-me"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("the-value"));
}

#[test]
fn vault_edit_updates_value() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(vps, "testpass", "val-edit", "MY_KEY", "old-secret");

    enva_cmd()
        .args(["vault", "edit", "val-edit", "--value", "new-secret"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success();

    enva_cmd()
        .args(["vault", "get", "val-edit"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("new-secret"));
}

#[test]
fn vault_edit_nonexistent_alias_fails() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    enva_cmd()
        .args(["vault", "edit", "no-such", "--key", "K"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .failure();
}

#[test]
fn vault_edit_no_flags_fails() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(vps, "testpass", "s1", "K", "v");

    enva_cmd()
        .args(["vault", "edit", "s1"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .failure()
        .stderr(predicate::str::contains("Nothing to edit"));
}

#[test]
fn vault_import_env_file() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    let env_file = tmp.path().join(".env");
    fs::write(&env_file, "IMPORT_KEY=import_value\nANOTHER=val2\n").unwrap();

    enva_cmd()
        .args([
            "vault",
            "import-env",
            "--from",
            env_file.to_str().unwrap(),
            "--app",
            "imported",
        ])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("Imported 2 secrets"));

    enva_cmd()
        .args(["vault", "list", "--app", "imported"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("IMPORT_KEY"));
}

#[test]
fn vault_export_enva_json_format() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(
        vps,
        "testpass",
        "db-url",
        "DATABASE_URL",
        "postgres://bundle",
    );
    vault_set(vps, "testpass", "api-key", "API_KEY", "secret-token");
    vault_assign_with_override(vps, "testpass", "db-url", "backend", "BACKEND_DB");
    vault_assign(vps, "testpass", "api-key", "backend");

    let output = enva_cmd()
        .args([
            "vault",
            "export",
            "--app",
            "backend",
            "--format",
            "enva-json",
        ])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();

    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(parsed["schema"], "enva-bundle");
    assert_eq!(parsed["version"], 1);
    assert_eq!(parsed["apps"][0]["name"], "backend");
    let bindings = parsed["apps"][0]["bindings"].as_array().unwrap();
    assert!(bindings
        .iter()
        .any(|binding| { binding["alias"] == "db-url" && binding["injected_as"] == "BACKEND_DB" }));
}

#[test]
fn vault_export_yaml_format() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(
        vps,
        "testpass",
        "db-url",
        "DATABASE_URL",
        "postgres://bundle",
    );
    vault_assign_with_override(vps, "testpass", "db-url", "backend", "BACKEND_DB");

    let output = enva_cmd()
        .args(["vault", "export", "--app", "backend", "--format", "yaml"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();

    let parsed: serde_norway::Value = serde_norway::from_slice(&output).unwrap();
    assert_eq!(parsed["schema"].as_str().unwrap(), "enva-bundle");
    assert_eq!(parsed["version"].as_i64().unwrap(), 1);
}

#[test]
fn vault_import_enva_json_bundle_round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let source_vault = create_test_vault(tmp.path(), "testpass");
    let source_vault_str = source_vault.to_str().unwrap();

    vault_set(
        source_vault_str,
        "testpass",
        "db-url",
        "DATABASE_URL",
        "postgres://bundle",
    );
    vault_set(
        source_vault_str,
        "testpass",
        "api-key",
        "API_KEY",
        "secret-token",
    );
    vault_assign_with_override(
        source_vault_str,
        "testpass",
        "db-url",
        "backend",
        "BACKEND_DB",
    );
    vault_assign(source_vault_str, "testpass", "api-key", "backend");

    let bundle_path = tmp.path().join("bundle.json");
    let bundle_output = enva_cmd()
        .args([
            "vault",
            "export",
            "--app",
            "backend",
            "--format",
            "enva-json",
        ])
        .args(["--vault", source_vault_str, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    fs::write(&bundle_path, &bundle_output).unwrap();

    let target_vault = tmp.path().join("target.vault.json");
    enva_cmd()
        .args([
            "vault",
            "init",
            "--vault",
            target_vault.to_str().unwrap(),
            "--password-stdin",
        ])
        .write_stdin("testpass\n")
        .assert()
        .success();

    enva_cmd()
        .args([
            "vault",
            "import",
            "--from",
            bundle_path.to_str().unwrap(),
            "--vault",
            target_vault.to_str().unwrap(),
            "--password-stdin",
        ])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("Imported 2 secrets and 1 apps"));

    let imported = enva_cmd()
        .args(["vault", "export", "--app", "backend", "--format", "json"])
        .args([
            "--vault",
            target_vault.to_str().unwrap(),
            "--password-stdin",
        ])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&imported).unwrap();
    assert_eq!(parsed["BACKEND_DB"], "postgres://bundle");
    assert_eq!(parsed["API_KEY"], "secret-token");
}

#[test]
fn vault_import_yaml_bundle_round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let source_vault = create_test_vault(tmp.path(), "testpass");
    let source_vault_str = source_vault.to_str().unwrap();

    vault_set(
        source_vault_str,
        "testpass",
        "db-url",
        "DATABASE_URL",
        "postgres://yaml",
    );
    vault_assign_with_override(
        source_vault_str,
        "testpass",
        "db-url",
        "backend",
        "BACKEND_DB",
    );

    let bundle_path = tmp.path().join("bundle.yaml");
    let bundle_output = enva_cmd()
        .args(["vault", "export", "--app", "backend", "--format", "yaml"])
        .args(["--vault", source_vault_str, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    fs::write(&bundle_path, &bundle_output).unwrap();

    let target_vault = tmp.path().join("target-yaml.vault.json");
    enva_cmd()
        .args([
            "vault",
            "init",
            "--vault",
            target_vault.to_str().unwrap(),
            "--password-stdin",
        ])
        .write_stdin("testpass\n")
        .assert()
        .success();

    enva_cmd()
        .args([
            "vault",
            "import",
            "--from",
            bundle_path.to_str().unwrap(),
            "--vault",
            target_vault.to_str().unwrap(),
            "--password-stdin",
        ])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("Imported 1 secrets and 1 apps"));

    let imported = enva_cmd()
        .args(["vault", "export", "--app", "backend", "--format", "json"])
        .args([
            "--vault",
            target_vault.to_str().unwrap(),
            "--password-stdin",
        ])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&imported).unwrap();
    assert_eq!(parsed["BACKEND_DB"], "postgres://yaml");
}

#[test]
fn vault_export_rejects_unsupported_format() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    enva_cmd()
        .args(["vault", "export", "--format", "toml"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .failure()
        .stderr(predicate::str::contains("unsupported format"));
}

#[test]
fn vault_import_rejects_unsupported_format() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let env_file = tmp.path().join(".env");
    fs::write(&env_file, "IMPORT_KEY=import_value\n").unwrap();

    enva_cmd()
        .args([
            "vault",
            "import",
            "--from",
            env_file.to_str().unwrap(),
            "--format",
            "toml",
        ])
        .args(["--vault", vp.to_str().unwrap(), "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .failure()
        .stderr(predicate::str::contains("unsupported format"));
}

#[test]
fn vault_list_with_app_filter() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(vps, "testpass", "a1", "A1", "v1");
    vault_set(vps, "testpass", "a2", "A2", "v2");
    vault_assign(vps, "testpass", "a1", "filtered-app");

    enva_cmd()
        .args(["vault", "list", "--app", "filtered-app"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("a1"))
        .stdout(predicate::str::contains("A1"));
}

#[test]
fn wrong_password_exits_with_error() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "correctpass");
    let vps = vp.to_str().unwrap();

    vault_set(vps, "correctpass", "s1", "K1", "v1");

    enva_cmd()
        .args(["vault", "get", "s1"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("wrongpass\n")
        .assert()
        .failure()
        .stderr(predicate::str::contains("Error"));
}

#[test]
fn missing_vault_file_exits_with_error() {
    enva_cmd()
        .args(["vault", "list"])
        .args([
            "--vault",
            "/nonexistent/path/vault.json",
            "--password-stdin",
        ])
        .write_stdin("pw\n")
        .assert()
        .failure();
}

#[test]
fn version_flag_shows_version() {
    enva_cmd()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::contains("enva"));
}

#[test]
fn completions_command_outputs_script_for_all_shells() {
    for shell in ["bash", "zsh", "fish", "powershell", "elvish"] {
        enva_cmd()
            .args(["completions", shell])
            .assert()
            .success()
            .stdout(predicate::str::contains("enva"));
    }
}

#[test]
fn vault_help_shows_subcommands() {
    enva_cmd()
        .args(["vault", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("init"))
        .stdout(predicate::str::contains("set"))
        .stdout(predicate::str::contains("get"))
        .stdout(predicate::str::contains("assign"))
        .stdout(predicate::str::contains("export"))
        .stdout(predicate::str::contains("import-env"))
        .stdout(predicate::str::contains("deploy"))
        .stdout(predicate::str::contains("sync-from"));
}

#[test]
fn app_dry_run_no_secrets_message() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    enva_cmd()
        .args(["vault", "assign", "nonexistent", "--app", "emptyapp"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .failure();
}

#[test]
fn verbose_flag_accepted() {
    enva_cmd()
        .args(["--verbose", "vault", "self-test"])
        .assert()
        .success()
        .stdout(predicate::str::contains("All checks passed"));
}

#[test]
fn quiet_flag_suppresses_output() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(vps, "testpass", "q1", "Q1", "v1");

    let output = enva_cmd()
        .args(["--quiet", "vault", "set", "q2", "-k", "Q2", "-V", "v2"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();

    assert!(output.is_empty());
}

#[test]
fn empty_password_vault_init_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = tmp.path().join("empty-pw.vault.json");
    enva_cmd()
        .args(["vault", "init", "--vault", vp.to_str().unwrap()])
        .arg("--password-stdin")
        .write_stdin("\n")
        .assert()
        .failure()
        .stderr(predicate::str::contains("password"));
}

#[test]
fn wrong_password_exits_code_2() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "correctpw");
    let vps = vp.to_str().unwrap();

    vault_set(vps, "correctpw", "s1", "K1", "v1");

    enva_cmd()
        .args(["vault", "get", "s1"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("wrongpw\n")
        .assert()
        .code(2);
}

#[test]
fn missing_alias_exits_code_3() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    enva_cmd()
        .args(["vault", "get", "nonexistent-alias"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .code(3);
}

#[test]
fn help_shows_env_flag() {
    enva_cmd()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("--env"));
}

#[test]
fn invalid_app_name_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpass");
    let vps = vp.to_str().unwrap();

    vault_set(vps, "testpass", "s1", "K1", "v1");

    enva_cmd()
        .args(["vault", "assign", "s1", "--app", "UPPER_CASE"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpass\n")
        .assert()
        .failure();
}

#[test]
fn unicode_alias_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpw123");
    let vps = vp.to_str().unwrap();

    enva_cmd()
        .args(["vault", "set", "数据库", "-k", "K", "-V", "v"])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpw123\n")
        .assert()
        .failure();
}

#[test]
fn empty_app_name_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpw123");
    let vps = vp.to_str().unwrap();

    vault_set(vps, "testpw123", "s1", "K1", "v1");

    enva_cmd()
        .args(["vault", "assign", "s1", "--app", ""])
        .args(["--vault", vps, "--password-stdin"])
        .write_stdin("testpw123\n")
        .assert()
        .failure();
}

#[test]
fn large_value_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let vp = create_test_vault(tmp.path(), "testpw123");
    let vps = vp.to_str().unwrap();

    let large_val: String = "X".repeat(100_000);
    enva_cmd()
        .args([
            "vault",
            "set",
            "bigval",
            "--key",
            "BIG_KEY",
            "--password",
            "testpw123",
            "--value-stdin",
            "--vault",
            vps,
        ])
        .write_stdin(format!("{large_val}\n"))
        .assert()
        .success();

    let got = String::from_utf8(
        enva_cmd()
            .args(["vault", "get", "bigval", "--vault", vps, "--password-stdin"])
            .write_stdin("testpw123\n")
            .assert()
            .success()
            .get_output()
            .stdout
            .clone(),
    )
    .unwrap();
    assert_eq!(got.trim(), large_val);
}

fn current_platform_asset() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("enva-linux-x86_64"),
        ("linux", "aarch64") => Some("enva-linux-aarch64"),
        ("macos", "x86_64") => Some("enva-macos-x86_64"),
        ("macos", "aarch64") => Some("enva-macos-aarch64"),
        ("windows", "x86_64") => Some("enva-windows-x86_64.exe"),
        ("windows", "aarch64") => Some("enva-windows-aarch64.exe"),
        _ => None,
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let mut output = String::with_capacity(64);
    for byte in hasher.finalize() {
        use std::fmt::Write as _;
        let _ = write!(&mut output, "{byte:02x}");
    }
    output
}

fn write_test_binary(path: &std::path::Path) {
    fs::write(path, b"old-binary").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(path).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).unwrap();
    }
}

#[test]
fn update_help_shows_flags() {
    enva_cmd()
        .args(["update", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("--version"))
        .stdout(predicate::str::contains("--force"));
}

#[test]
fn update_downloads_requested_release_into_override_binary_path() {
    let Some(asset_name) = current_platform_asset() else {
        return;
    };

    let tmp = tempfile::tempdir().unwrap();
    let binary_path = tmp.path().join("enva");
    write_test_binary(&binary_path);

    let mut server = Server::new();
    let downloaded = b"new-binary-contents";
    let digest = sha256_hex(downloaded);
    let asset_path = format!("/downloads/{asset_name}");
    let release_body = serde_json::json!({
        "tag_name": "v9.9.9",
        "html_url": format!("{}/releases/v9.9.9", server.url()),
        "assets": [{
            "name": asset_name,
            "browser_download_url": format!("{}{}", server.url(), asset_path),
            "size": downloaded.len(),
            "digest": format!("sha256:{digest}")
        }]
    });

    let _release = server
        .mock("GET", "/repos/shendeguize/EnvA/releases/tags/v9.9.9")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(release_body.to_string())
        .create();
    let _asset = server
        .mock("GET", asset_path.as_str())
        .with_status(200)
        .with_header("content-type", "application/octet-stream")
        .with_body(*downloaded)
        .create();

    enva_cmd()
        .args(["update", "--version", "v9.9.9"])
        .env("ENVA_UPDATE_API_BASE", server.url())
        .env("ENVA_UPDATE_BIN_PATH", &binary_path)
        .assert()
        .success()
        .stdout(predicate::str::contains("Updated enva to v9.9.9"))
        .stdout(predicate::str::contains("restart any running Enva server"));

    assert_eq!(fs::read(&binary_path).unwrap(), downloaded);
}

#[cfg(target_os = "macos")]
#[test]
fn update_re_signs_downloaded_macho_on_macos() {
    let Some(asset_name) = current_platform_asset() else {
        return;
    };

    let tmp = tempfile::tempdir().unwrap();
    let binary_path = tmp.path().join("enva");
    write_test_binary(&binary_path);
    let downloaded = fs::read(env!("CARGO_BIN_EXE_enva")).unwrap();
    let digest = sha256_hex(&downloaded);

    let mut server = Server::new();
    let asset_path = format!("/downloads/{asset_name}");
    let release_body = serde_json::json!({
        "tag_name": "v9.9.9",
        "html_url": format!("{}/releases/v9.9.9", server.url()),
        "assets": [{
            "name": asset_name,
            "browser_download_url": format!("{}{}", server.url(), asset_path),
            "size": downloaded.len(),
            "digest": format!("sha256:{digest}")
        }]
    });
    let _release = server
        .mock("GET", "/repos/shendeguize/EnvA/releases/tags/v9.9.9")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(release_body.to_string())
        .create();
    let _asset = server
        .mock("GET", asset_path.as_str())
        .with_status(200)
        .with_header("content-type", "application/octet-stream")
        .with_body(downloaded)
        .create();

    enva_cmd()
        .args(["update", "--version", "v9.9.9"])
        .env("ENVA_UPDATE_API_BASE", server.url())
        .env("ENVA_UPDATE_BIN_PATH", &binary_path)
        .assert()
        .success()
        .stdout(predicate::str::contains("Updated enva to v9.9.9"));

    let installed = fs::read(&binary_path).unwrap();
    assert_eq!(&installed[..4], &[0xcf, 0xfa, 0xed, 0xfe]);
    assert!(std::process::Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict"])
        .arg(&binary_path)
        .status()
        .unwrap()
        .success());
}

#[test]
fn update_check_reports_release_without_replacing_binary() {
    let Some(asset_name) = current_platform_asset() else {
        return;
    };

    let tmp = tempfile::tempdir().unwrap();
    let binary_path = tmp.path().join("enva");
    write_test_binary(&binary_path);
    let before = fs::read(&binary_path).unwrap();

    let mut server = Server::new();
    let release_body = serde_json::json!({
        "tag_name": "v9.9.9",
        "html_url": format!("{}/releases/v9.9.9", server.url()),
        "assets": [{
            "name": asset_name,
            "browser_download_url": format!("{}/downloads/{asset_name}", server.url()),
            "size": 16
        }]
    });
    let _release = server
        .mock("GET", "/repos/shendeguize/EnvA/releases/tags/v9.9.9")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(release_body.to_string())
        .create();

    enva_cmd()
        .args(["update", "--check", "--version", "v9.9.9"])
        .env("ENVA_UPDATE_API_BASE", server.url())
        .env("ENVA_UPDATE_BIN_PATH", &binary_path)
        .assert()
        .success()
        .stdout(predicate::str::contains("Current version:"))
        .stdout(predicate::str::contains("Update available"))
        .stdout(predicate::str::contains("v9.9.9"));

    assert_eq!(fs::read(&binary_path).unwrap(), before);
}

#[test]
fn update_json_requires_check() {
    enva_cmd()
        .args(["update", "--json"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("--json requires --check"));
}

#[test]
fn update_check_json_reports_release_metadata() {
    let Some(asset_name) = current_platform_asset() else {
        return;
    };

    let tmp = tempfile::tempdir().unwrap();
    let binary_path = tmp.path().join("enva");
    write_test_binary(&binary_path);

    let mut server = Server::new();
    let release_body = serde_json::json!({
        "tag_name": "v9.9.9",
        "html_url": format!("{}/releases/v9.9.9", server.url()),
        "assets": [{
            "name": asset_name,
            "browser_download_url": format!("{}/downloads/{asset_name}", server.url()),
            "size": 16
        }]
    });
    let _release = server
        .mock("GET", "/repos/shendeguize/EnvA/releases/tags/v9.9.9")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(release_body.to_string())
        .create();

    let output = enva_cmd()
        .args(["update", "--check", "--json", "--version", "v9.9.9"])
        .env("ENVA_UPDATE_API_BASE", server.url())
        .env("ENVA_UPDATE_BIN_PATH", &binary_path)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(parsed["latest"], "v9.9.9");
    assert_eq!(parsed["needs_update"], true);
    assert_eq!(parsed["asset"], asset_name);
}

#[test]
fn update_check_json_reports_older_target() {
    let Some(asset_name) = current_platform_asset() else {
        return;
    };

    let tmp = tempfile::tempdir().unwrap();
    let binary_path = tmp.path().join("enva");
    write_test_binary(&binary_path);

    let mut server = Server::new();
    let release_body = serde_json::json!({
        "tag_name": "v0.0.1",
        "html_url": format!("{}/releases/v0.0.1", server.url()),
        "assets": [{
            "name": asset_name,
            "browser_download_url": format!("{}/downloads/{asset_name}", server.url()),
            "size": 16
        }]
    });
    let _release = server
        .mock("GET", "/repos/shendeguize/EnvA/releases/tags/v0.0.1")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(release_body.to_string())
        .create();

    let output = enva_cmd()
        .args(["update", "--check", "--json", "--version", "v0.0.1"])
        .env("ENVA_UPDATE_API_BASE", server.url())
        .env("ENVA_UPDATE_BIN_PATH", &binary_path)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let parsed: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(parsed["latest"], "v0.0.1");
    assert_eq!(parsed["needs_update"], false);
}

#[test]
fn update_downloads_release_without_digest_when_size_matches() {
    let Some(asset_name) = current_platform_asset() else {
        return;
    };

    let tmp = tempfile::tempdir().unwrap();
    let binary_path = tmp.path().join("enva");
    write_test_binary(&binary_path);

    let mut server = Server::new();
    let downloaded = b"digest-optional-binary";
    let asset_path = format!("/downloads/{asset_name}");
    let release_body = serde_json::json!({
        "tag_name": "v9.9.9",
        "html_url": format!("{}/releases/v9.9.9", server.url()),
        "assets": [{
            "name": asset_name,
            "browser_download_url": format!("{}{}", server.url(), asset_path),
            "size": downloaded.len()
        }]
    });

    let _release = server
        .mock("GET", "/repos/shendeguize/EnvA/releases/tags/v9.9.9")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(release_body.to_string())
        .create();
    let _asset = server
        .mock("GET", asset_path.as_str())
        .with_status(200)
        .with_header("content-type", "application/octet-stream")
        .with_body(downloaded.as_slice())
        .create();

    enva_cmd()
        .args(["update", "--version", "v9.9.9"])
        .env("ENVA_UPDATE_API_BASE", server.url())
        .env("ENVA_UPDATE_BIN_PATH", &binary_path)
        .assert()
        .success()
        .stdout(predicate::str::contains("Updated enva to v9.9.9"));

    assert_eq!(fs::read(&binary_path).unwrap(), downloaded);
}

#[test]
fn update_verifies_release_sha256sums_manifest() {
    let Some(asset_name) = current_platform_asset() else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let binary_path = tmp.path().join("enva");
    write_test_binary(&binary_path);

    let mut server = Server::new();
    let downloaded = b"sha256sums-verified-binary";
    let asset_path = format!("/downloads/{asset_name}");
    let sums_path = "/downloads/SHA256SUMS";
    let sums_body = format!("{}  {asset_name}\n", sha256_hex(downloaded));
    let release_body = serde_json::json!({
        "tag_name": "v9.9.9",
        "html_url": format!("{}/releases/v9.9.9", server.url()),
        "assets": [
            {
                "name": asset_name,
                "browser_download_url": format!("{}{}", server.url(), asset_path),
                "size": downloaded.len()
            },
            {
                "name": "SHA256SUMS",
                "browser_download_url": format!("{}{}", server.url(), sums_path),
                "size": sums_body.len()
            }
        ]
    });
    let _release = server
        .mock("GET", "/repos/shendeguize/EnvA/releases/tags/v9.9.9")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(release_body.to_string())
        .create();
    let _sums = server
        .mock("GET", sums_path)
        .with_status(200)
        .with_body(sums_body)
        .create();
    let _asset = server
        .mock("GET", asset_path.as_str())
        .with_status(200)
        .with_body(downloaded.as_slice())
        .create();

    enva_cmd()
        .args(["update", "--version", "v9.9.9"])
        .env("ENVA_UPDATE_API_BASE", server.url())
        .env("ENVA_UPDATE_BIN_PATH", &binary_path)
        .assert()
        .success()
        .stdout(predicate::str::contains("Updated enva to v9.9.9"));

    assert_eq!(fs::read(&binary_path).unwrap(), downloaded);
}

#[test]
fn update_rejects_release_when_sha256sums_do_not_match() {
    let Some(asset_name) = current_platform_asset() else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let binary_path = tmp.path().join("enva");
    write_test_binary(&binary_path);

    let mut server = Server::new();
    let downloaded = b"tampered-binary";
    let asset_path = format!("/downloads/{asset_name}");
    let sums_path = "/downloads/SHA256SUMS";
    let sums_body = format!("{}  {asset_name}\n", "0".repeat(64));
    let release_body = serde_json::json!({
        "tag_name": "v9.9.9",
        "html_url": format!("{}/releases/v9.9.9", server.url()),
        "assets": [
            {
                "name": asset_name,
                "browser_download_url": format!("{}{}", server.url(), asset_path),
                "size": downloaded.len()
            },
            {
                "name": "SHA256SUMS",
                "browser_download_url": format!("{}{}", server.url(), sums_path),
                "size": sums_body.len()
            }
        ]
    });
    let _release = server
        .mock("GET", "/repos/shendeguize/EnvA/releases/tags/v9.9.9")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(release_body.to_string())
        .create();
    let _sums = server
        .mock("GET", sums_path)
        .with_status(200)
        .with_body(sums_body)
        .create();
    let _asset = server
        .mock("GET", asset_path.as_str())
        .with_status(200)
        .with_body(downloaded.as_slice())
        .create();

    enva_cmd()
        .args(["update", "--version", "v9.9.9"])
        .env("ENVA_UPDATE_API_BASE", server.url())
        .env("ENVA_UPDATE_BIN_PATH", &binary_path)
        .assert()
        .failure()
        .code(8)
        .stderr(predicate::str::contains("verification failed"));

    assert_eq!(fs::read(&binary_path).unwrap(), b"old-binary");
}

#[test]
fn update_uses_repository_override_for_api_path() {
    let Some(asset_name) = current_platform_asset() else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let binary_path = tmp.path().join("enva");
    write_test_binary(&binary_path);

    let mut server = Server::new();
    let downloaded = b"fork-release-binary";
    let asset_path = format!("/downloads/{asset_name}");
    let release_body = serde_json::json!({
        "tag_name": "v9.9.9",
        "html_url": format!("{}/releases/v9.9.9", server.url()),
        "assets": [{
            "name": asset_name,
            "browser_download_url": format!("{}{}", server.url(), asset_path),
            "size": downloaded.len()
        }]
    });
    let _release = server
        .mock("GET", "/repos/example/fork/releases/tags/v9.9.9")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(release_body.to_string())
        .create();
    let _asset = server
        .mock("GET", asset_path.as_str())
        .with_status(200)
        .with_body(downloaded.as_slice())
        .create();

    enva_cmd()
        .args(["update", "--version", "v9.9.9"])
        .env("ENVA_UPDATE_API_BASE", server.url())
        .env("ENVA_UPDATE_REPO", "example/fork")
        .env("ENVA_UPDATE_BIN_PATH", &binary_path)
        .assert()
        .success();

    assert_eq!(fs::read(&binary_path).unwrap(), downloaded);
}

#[test]
fn update_reports_already_up_to_date_for_latest_release() {
    let Some(asset_name) = current_platform_asset() else {
        return;
    };

    let tmp = tempfile::tempdir().unwrap();
    let binary_path = tmp.path().join("enva");
    write_test_binary(&binary_path);

    let mut server = Server::new();
    let downloaded = b"same-version-binary";
    let digest = sha256_hex(downloaded);
    let asset_path = format!("/downloads/{asset_name}");
    let current_tag = format!("v{}", env!("CARGO_PKG_VERSION"));
    let release_body = serde_json::json!({
        "tag_name": current_tag,
        "html_url": format!("{}/releases/{current_tag}", server.url()),
        "assets": [{
            "name": asset_name,
            "browser_download_url": format!("{}{}", server.url(), asset_path),
            "size": downloaded.len(),
            "digest": format!("sha256:{digest}")
        }]
    });

    let _release = server
        .mock("GET", "/repos/shendeguize/EnvA/releases/latest")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(release_body.to_string())
        .create();

    enva_cmd()
        .args(["update"])
        .env("ENVA_UPDATE_API_BASE", server.url())
        .env("ENVA_UPDATE_BIN_PATH", &binary_path)
        .assert()
        .success()
        .stdout(predicate::str::contains(format!(
            "Already up to date ({current_tag})"
        )));

    assert_eq!(fs::read(&binary_path).unwrap(), b"old-binary");
}

#[test]
fn update_missing_release_returns_exit_code_5() {
    let tmp = tempfile::tempdir().unwrap();
    let binary_path = tmp.path().join("enva");
    write_test_binary(&binary_path);

    let mut server = Server::new();
    let _release = server
        .mock("GET", "/repos/shendeguize/EnvA/releases/tags/v9.9.9")
        .with_status(404)
        .create();

    enva_cmd()
        .args(["update", "--version", "v9.9.9"])
        .env("ENVA_UPDATE_API_BASE", server.url())
        .env("ENVA_UPDATE_BIN_PATH", &binary_path)
        .assert()
        .failure()
        .code(5)
        .stderr(predicate::str::contains("release not found"));
}

#[test]
fn update_missing_asset_returns_exit_code_6() {
    let tmp = tempfile::tempdir().unwrap();
    let binary_path = tmp.path().join("enva");
    write_test_binary(&binary_path);

    let mut server = Server::new();
    let release_body = serde_json::json!({
        "tag_name": "v1.4.1",
        "html_url": format!("{}/releases/v1.4.1", server.url()),
        "assets": [{
            "name": "enva-unsupported",
            "browser_download_url": format!("{}/downloads/enva-unsupported", server.url()),
            "size": 3,
            "digest": format!("sha256:{}", sha256_hex(b"abc"))
        }]
    });

    let _release = server
        .mock("GET", "/repos/shendeguize/EnvA/releases/tags/v1.4.1")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(release_body.to_string())
        .create();

    enva_cmd()
        .args(["update", "--version", "v1.4.1"])
        .env("ENVA_UPDATE_API_BASE", server.url())
        .env("ENVA_UPDATE_BIN_PATH", &binary_path)
        .assert()
        .failure()
        .code(6)
        .stderr(predicate::str::contains("does not contain asset"));
}

#[test]
fn sync_from_help_shows_merge_flags() {
    enva_cmd()
        .args(["vault", "sync-from", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("--merge"))
        .stdout(predicate::str::contains("--prefer-local"))
        .stdout(predicate::str::contains("--prefer-remote"));
}

#[test]
fn sync_from_merge_conflicts_with_overwrite() {
    enva_cmd()
        .args([
            "vault",
            "sync-from",
            "--from",
            "user@host:/path",
            "--merge",
            "--overwrite",
            "--vault",
            "/tmp/dummy.json",
            "--password-stdin",
        ])
        .write_stdin("pw\n")
        .assert()
        .failure()
        .stderr(predicate::str::contains("cannot be used with"));
}

#[test]
fn sync_from_prefer_local_requires_merge() {
    enva_cmd()
        .args([
            "vault",
            "sync-from",
            "--from",
            "user@host:/path",
            "--prefer-local",
            "--vault",
            "/tmp/dummy.json",
            "--password-stdin",
        ])
        .write_stdin("pw\n")
        .assert()
        .failure()
        .stderr(predicate::str::contains("--merge"));
}

#[test]
fn lan_status_peers_and_error_paths_are_usable() {
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path().join("config.yaml");
    std::fs::write(
        &config,
        format!(
            "vault_path: \"{}\"\nlan:\n  enabled: false\n  discovery: false\n  port: 19118\n",
            tmp.path().join("vault.json").display()
        ),
    )
    .unwrap();
    let identity = tmp.path().join("identity.json");
    let peers = tmp.path().join("peers.json");

    enva_cmd()
        .args(["lan", "status", "--json"])
        .env("ENVA_CONFIG", &config)
        .env("ENVA_LAN_IDENTITY_PATH", &identity)
        .env("ENVA_LAN_PEERS_PATH", &peers)
        .assert()
        .success()
        .stdout(predicate::str::contains("\"enabled\": false"));

    enva_cmd()
        .args(["lan", "peers", "--json"])
        .env("ENVA_CONFIG", &config)
        .env("ENVA_LAN_IDENTITY_PATH", &identity)
        .env("ENVA_LAN_PEERS_PATH", &peers)
        .assert()
        .success()
        .stdout(predicate::str::contains("[]"));

    enva_cmd()
        .args(["lan", "discover", "--timeout", "0", "--json"])
        .env("ENVA_CONFIG", &config)
        .env("ENVA_LAN_IDENTITY_PATH", &identity)
        .env("ENVA_LAN_PEERS_PATH", &peers)
        .assert()
        .success()
        .stdout(predicate::str::contains("[]"));

    enva_cmd()
        .args(["lan", "unpair", "missing"])
        .env("ENVA_CONFIG", &config)
        .env("ENVA_LAN_IDENTITY_PATH", &identity)
        .env("ENVA_LAN_PEERS_PATH", &peers)
        .assert()
        .failure()
        .stderr(predicate::str::contains("unknown paired peer"));

    enva_cmd()
        .args(["lan", "accept", "missing", "--code", "bad"])
        .env("ENVA_CONFIG", &config)
        .env("ENVA_LAN_IDENTITY_PATH", &identity)
        .env("ENVA_LAN_PEERS_PATH", &peers)
        .assert()
        .failure()
        .stderr(predicate::str::contains("peer not found"));
}

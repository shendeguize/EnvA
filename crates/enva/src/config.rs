//! Layered YAML configuration.
//!
//! Resolution order (later layers win):
//! 1. built-in defaults
//! 2. `~/.enva/config.yaml` (or `$ENVA_CONFIG_DIR/config.yaml`, or XDG)
//! 3. project `.enva.yaml` found by walking up from the current directory
//! 4. project environment overlay `.enva.<env>.yaml`
//! 5. `--config <PATH>`
//! 6. `ENVA_VAULT_PATH`
//!
//! Each layer is parsed as an overlay of optional fields. This keeps explicit
//! values equal to the built-in defaults from being mistaken for "unset".

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::paths;
use crate::vault::KdfParams;

/// Fully resolved configuration.
#[derive(Debug, Clone, Serialize)]
pub struct Config {
    pub vault_path: Option<String>,
    pub defaults: Defaults,
    pub web: WebConfig,
    pub logging: LoggingConfig,
    pub lan: LanConfig,
    pub apps: BTreeMap<String, AppConfig>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Defaults {
    pub kdf: KdfConfig,
}

#[derive(Debug, Clone, Serialize)]
pub struct KdfConfig {
    pub algorithm: String,
    pub memory_cost: u32,
    pub time_cost: u32,
    pub parallelism: u32,
}

impl Default for KdfConfig {
    fn default() -> Self {
        Self {
            algorithm: "argon2id".into(),
            memory_cost: 65536,
            time_cost: 3,
            parallelism: 4,
        }
    }
}

impl KdfConfig {
    /// Converts the configured KDF parameters into vault parameters.
    ///
    /// Only `argon2id` is supported; parameters are validated against the
    /// loader's minimum so a new vault can always be reopened.
    pub fn to_vault_params(&self) -> Result<KdfParams, String> {
        if !self.algorithm.eq_ignore_ascii_case("argon2id") {
            return Err(format!(
                "unsupported KDF algorithm '{}': only argon2id is supported",
                self.algorithm
            ));
        }
        if self.memory_cost < 8192 {
            return Err(format!(
                "kdf.memory_cost {} is below the minimum 8192",
                self.memory_cost
            ));
        }
        if self.time_cost == 0 {
            return Err("kdf.time_cost must be at least 1".into());
        }
        if self.parallelism == 0 {
            return Err("kdf.parallelism must be at least 1".into());
        }
        Ok(KdfParams {
            algorithm: "argon2id".into(),
            memory_cost: self.memory_cost,
            time_cost: self.time_cost,
            parallelism: self.parallelism,
        })
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct WebConfig {
    pub host: String,
    pub port: u16,
    pub session_timeout: u64,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 8080,
            session_timeout: 1800,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct LoggingConfig {
    pub level: String,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            level: "warn".into(),
        }
    }
}

/// LAN discovery and peer-sync settings. Disabled by default: enabling this
/// opens a separate peer listener and advertises the device over mDNS.
#[derive(Debug, Clone, Serialize)]
pub struct LanConfig {
    pub enabled: bool,
    pub device_name: Option<String>,
    pub port: u16,
    pub discovery: bool,
}

impl Default for LanConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            device_name: None,
            port: 9018,
            discovery: true,
        }
    }
}

impl LanConfig {
    pub fn device_name(&self) -> String {
        self.device_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                hostname::get()
                    .ok()
                    .and_then(|name| name.into_string().ok())
                    .map(|name| name.trim().trim_end_matches(".local").to_string())
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| "enva".to_string())
            })
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct AppConfig {
    pub description: String,
    pub app_path: String,
    pub override_system: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            vault_path: None,
            defaults: Defaults {
                kdf: KdfConfig::default(),
            },
            web: WebConfig::default(),
            logging: LoggingConfig::default(),
            lan: LanConfig::default(),
            apps: BTreeMap::new(),
        }
    }
}

/// One optional overlay layer parsed from a YAML file.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ConfigLayer {
    vault_path: Option<String>,
    defaults: Option<DefaultsLayer>,
    web: Option<WebLayer>,
    logging: Option<LoggingLayer>,
    lan: Option<LanLayer>,
    apps: Option<BTreeMap<String, AppLayer>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct DefaultsLayer {
    kdf: Option<KdfLayer>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct KdfLayer {
    algorithm: Option<String>,
    memory_cost: Option<u32>,
    time_cost: Option<u32>,
    parallelism: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct WebLayer {
    host: Option<String>,
    port: Option<u16>,
    session_timeout: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct LoggingLayer {
    level: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct LanLayer {
    enabled: Option<bool>,
    device_name: Option<String>,
    port: Option<u16>,
    discovery: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct AppLayer {
    description: Option<String>,
    app_path: Option<String>,
    override_system: Option<bool>,
}

impl Config {
    fn apply_layer(&mut self, layer: ConfigLayer) {
        if let Some(vault_path) = layer.vault_path.filter(|value| !value.trim().is_empty()) {
            self.vault_path = Some(vault_path);
        }

        if let Some(defaults) = layer.defaults {
            if let Some(kdf) = defaults.kdf {
                if let Some(value) = kdf.algorithm {
                    self.defaults.kdf.algorithm = value;
                }
                if let Some(value) = kdf.memory_cost {
                    self.defaults.kdf.memory_cost = value;
                }
                if let Some(value) = kdf.time_cost {
                    self.defaults.kdf.time_cost = value;
                }
                if let Some(value) = kdf.parallelism {
                    self.defaults.kdf.parallelism = value;
                }
            }
        }

        if let Some(web) = layer.web {
            if let Some(value) = web.host.filter(|value| !value.trim().is_empty()) {
                self.web.host = value;
            }
            if let Some(value) = web.port {
                self.web.port = value;
            }
            if let Some(value) = web.session_timeout {
                self.web.session_timeout = value;
            }
        }

        if let Some(logging) = layer.logging {
            if let Some(value) = logging.level.filter(|value| !value.trim().is_empty()) {
                self.logging.level = value;
            }
        }

        if let Some(lan) = layer.lan {
            if let Some(value) = lan.enabled {
                self.lan.enabled = value;
            }
            if let Some(value) = lan.device_name.filter(|value| !value.trim().is_empty()) {
                self.lan.device_name = Some(value);
            }
            if let Some(value) = lan.port {
                self.lan.port = value;
            }
            if let Some(value) = lan.discovery {
                self.lan.discovery = value;
            }
        }

        if let Some(apps) = layer.apps {
            for (name, overlay) in apps {
                let app = self.apps.entry(name).or_default();
                if let Some(value) = overlay.description {
                    app.description = value;
                }
                if let Some(value) = overlay.app_path {
                    app.app_path = value;
                }
                if let Some(value) = overlay.override_system {
                    app.override_system = value;
                }
            }
        }
    }

    pub fn resolve_vault_path(&self) -> Result<String, paths::PathResolutionError> {
        let raw = self
            .vault_path
            .as_deref()
            .unwrap_or_else(|| paths::default_vault_path());
        paths::resolve_vault_path(raw)
    }

    pub fn resolve_app_path(
        &self,
        app: &str,
    ) -> Result<Option<String>, paths::PathResolutionError> {
        let Some(app_cfg) = self.apps.get(app) else {
            return Ok(None);
        };
        paths::resolve_optional_app_path(&app_cfg.app_path)
    }
}

pub struct ConfigLoader;

impl ConfigLoader {
    pub fn validate_config_file(path: &str) -> bool {
        std::fs::read_to_string(path)
            .ok()
            .is_some_and(|content| serde_norway::from_str::<ConfigLayer>(&content).is_ok())
    }

    /// Existing config files in precedence order (global, project, env, explicit).
    pub fn config_files(config_path: Option<&str>, env_name: Option<&str>) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        let global = Self::global_config_path();
        if global.is_file() {
            paths.push(global);
        }
        if let Some(project_path) = Self::discover_project_config() {
            paths.push(project_path.clone());
            if let Some(env) = env_name.filter(|value| !value.trim().is_empty()) {
                let env_path = project_path.with_file_name(format!(".enva.{env}.yaml"));
                if env_path.is_file() && !paths.contains(&env_path) {
                    paths.push(env_path);
                }
            }
        }
        if let Some(path) = config_path {
            let path = PathBuf::from(path);
            if path.is_file() && !paths.contains(&path) {
                paths.push(path);
            }
        }
        paths
    }

    pub fn load(config_path: Option<&str>, env_name: Option<&str>) -> Config {
        let mut config = Config::default();
        for path in Self::config_files(config_path, env_name) {
            if let Some(layer) = Self::load_yaml(&path) {
                config.apply_layer(layer);
            }
        }

        if let Ok(vault_path) = std::env::var("ENVA_VAULT_PATH") {
            if !vault_path.trim().is_empty() {
                config.vault_path = Some(vault_path);
            }
        }

        config
    }

    fn global_config_path() -> PathBuf {
        if let Ok(dir) = std::env::var("ENVA_CONFIG_DIR") {
            return PathBuf::from(dir).join("config.yaml");
        }
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let enva_dir = home.join(".enva");
        if enva_dir.is_dir() {
            return enva_dir.join("config.yaml");
        }
        if let Some(config_dir) = dirs::config_dir() {
            let xdg = config_dir.join("enva").join("config.yaml");
            if xdg.exists() {
                return xdg;
            }
        }
        enva_dir.join("config.yaml")
    }

    fn discover_project_config() -> Option<PathBuf> {
        let mut current = std::env::current_dir().ok()?;
        let home = dirs::home_dir();
        loop {
            let candidate = current.join(".enva.yaml");
            if candidate.is_file() {
                return Some(candidate);
            }
            if Some(&current) == home.as_ref() || !current.pop() {
                break;
            }
        }
        None
    }

    fn load_yaml(path: &Path) -> Option<ConfigLayer> {
        let content = std::fs::read_to_string(path).ok()?;
        match serde_norway::from_str(&content) {
            Ok(layer) => Some(layer),
            Err(error) => {
                tracing::warn!("failed to parse config {}: {error}", path.display());
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_has_expected_values() {
        let cfg = Config::default();
        assert!(cfg.vault_path.is_none());
        assert_eq!(cfg.defaults.kdf.algorithm, "argon2id");
        assert_eq!(cfg.defaults.kdf.memory_cost, 65536);
        assert_eq!(cfg.web.host, "127.0.0.1");
        assert_eq!(cfg.web.port, 8080);
        assert_eq!(cfg.web.session_timeout, 1800);
        assert_eq!(cfg.logging.level, "warn");
        assert!(cfg.apps.is_empty());
    }

    #[test]
    fn kdf_defaults_convert_to_vault_params() {
        let params = KdfConfig::default().to_vault_params().unwrap();
        assert_eq!(params.memory_cost, 65536);
        assert_eq!(params.time_cost, 3);
        assert_eq!(params.parallelism, 4);
    }

    #[test]
    fn kdf_rejects_unsupported_algorithm() {
        let kdf = KdfConfig {
            algorithm: "scrypt".into(),
            ..KdfConfig::default()
        };
        assert!(kdf.to_vault_params().is_err());
    }

    #[test]
    fn kdf_rejects_low_memory_cost() {
        let kdf = KdfConfig {
            memory_cost: 1024,
            ..KdfConfig::default()
        };
        assert!(kdf.to_vault_params().is_err());
    }

    #[test]
    fn layer_merge_preserves_explicit_default_values() {
        let mut config = Config::default();
        config.apply_layer(ConfigLayer {
            web: Some(WebLayer {
                host: Some("127.0.0.1".into()),
                port: Some(8080),
                session_timeout: Some(60),
            }),
            ..ConfigLayer::default()
        });
        assert_eq!(config.web.host, "127.0.0.1");
        assert_eq!(config.web.port, 8080);
        assert_eq!(config.web.session_timeout, 60);
    }

    #[test]
    fn layer_merge_deep_merges_apps() {
        let mut config = Config::default();
        config.apply_layer(ConfigLayer {
            apps: Some(BTreeMap::from([(
                "backend".to_string(),
                AppLayer {
                    description: Some("Backend".into()),
                    app_path: Some("./bin/backend".into()),
                    ..AppLayer::default()
                },
            )])),
            ..ConfigLayer::default()
        });
        config.apply_layer(ConfigLayer {
            apps: Some(BTreeMap::from([(
                "backend".to_string(),
                AppLayer {
                    override_system: Some(true),
                    ..AppLayer::default()
                },
            )])),
            ..ConfigLayer::default()
        });

        let app = &config.apps["backend"];
        assert_eq!(app.description, "Backend");
        assert_eq!(app.app_path, "./bin/backend");
        assert!(app.override_system);
    }

    #[test]
    fn removed_config_fields_are_ignored() {
        let layer: ConfigLayer = serde_norway::from_str(
            "version: '1'\ndefault_app: legacy\nshell:\n  auto_inject: true\nlogging:\n  audit_file: /tmp/a.log\n  level: info\n",
        )
        .unwrap();
        let mut config = Config::default();
        config.apply_layer(layer);
        assert_eq!(config.logging.level, "info");
        assert!(config.vault_path.is_none());
    }

    #[test]
    fn env_var_overrides_vault_path() {
        let _lock = paths::process_lock()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        std::env::set_var("ENVA_VAULT_PATH", "/env/override.json");
        let cfg = ConfigLoader::load(None, None);
        std::env::remove_var("ENVA_VAULT_PATH");
        assert_eq!(cfg.vault_path.as_deref(), Some("/env/override.json"));
    }

    #[test]
    fn load_with_explicit_config_path() {
        let _lock = paths::process_lock()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::tempdir().unwrap();
        let cfg_path = tmp.path().join("custom.yaml");
        std::fs::write(
            &cfg_path,
            "vault_path: /custom/vault.json\nweb:\n  session_timeout: 42\n",
        )
        .unwrap();
        let cfg = ConfigLoader::load(Some(cfg_path.to_str().unwrap()), None);
        assert_eq!(cfg.vault_path.as_deref(), Some("/custom/vault.json"));
        assert_eq!(cfg.web.session_timeout, 42);
    }

    #[test]
    fn config_files_ends_with_explicit_path() {
        let _lock = paths::process_lock()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::tempdir().unwrap();
        let cfg_path = tmp.path().join("custom.yaml");
        std::fs::write(&cfg_path, "web: []\n").unwrap();
        let files = ConfigLoader::config_files(Some(cfg_path.to_str().unwrap()), None);
        assert_eq!(files.last(), Some(&cfg_path));
    }

    #[test]
    fn resolve_vault_path_uses_default_when_unset() {
        let cfg = Config::default();
        let resolved = cfg.resolve_vault_path().unwrap();
        assert!(!resolved.contains('~'));
        assert!(resolved.ends_with("vault.json"));
    }

    #[test]
    fn resolve_app_path_returns_none_when_unset() {
        let cfg = Config::default();
        assert_eq!(cfg.resolve_app_path("backend").unwrap(), None);
    }

    #[test]
    fn resolve_app_path_resolves_relative_value() {
        let mut cfg = Config::default();
        cfg.apps.insert(
            "backend".to_owned(),
            AppConfig {
                app_path: "./bin/backend".to_owned(),
                ..AppConfig::default()
            },
        );
        let resolved = cfg.resolve_app_path("backend").unwrap().unwrap();
        assert!(resolved.ends_with("bin/backend") || resolved.ends_with("./bin/backend"));
    }

    #[test]
    fn load_yaml_missing_file_returns_none() {
        let result = ConfigLoader::load_yaml(&PathBuf::from("/nonexistent/path.yaml"));
        assert!(result.is_none());
    }
}

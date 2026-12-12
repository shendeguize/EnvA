//! Portable, non-secret configuration exchanged between paired peers.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::{AppConfig, Config};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logging_level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kdf: Option<PortableKdf>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub apps: BTreeMap<String, PortableApp>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableKdf {
    pub algorithm: String,
    pub memory_cost: u32,
    pub time_cost: u32,
    pub parallelism: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PortableApp {
    pub description: String,
    pub app_path: String,
    pub override_system: bool,
}

impl PortableConfig {
    pub fn from_config(config: &Config) -> Self {
        Self {
            logging_level: Some(config.logging.level.clone()),
            kdf: Some(PortableKdf {
                algorithm: config.defaults.kdf.algorithm.clone(),
                memory_cost: config.defaults.kdf.memory_cost,
                time_cost: config.defaults.kdf.time_cost,
                parallelism: config.defaults.kdf.parallelism,
            }),
            apps: config
                .apps
                .iter()
                .map(|(name, app)| {
                    (
                        name.clone(),
                        PortableApp {
                            description: app.description.clone(),
                            app_path: app.app_path.clone(),
                            override_system: app.override_system,
                        },
                    )
                })
                .collect(),
        }
    }

    /// Applies only portable keys; vault path, web bind and LAN identity stay local.
    pub fn apply_to(&self, config: &mut Config) {
        if let Some(level) = self
            .logging_level
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            config.logging.level = level.to_string();
        }
        if let Some(kdf) = &self.kdf {
            config.defaults.kdf.algorithm = kdf.algorithm.clone();
            config.defaults.kdf.memory_cost = kdf.memory_cost;
            config.defaults.kdf.time_cost = kdf.time_cost;
            config.defaults.kdf.parallelism = kdf.parallelism;
        }
        config.apps = self
            .apps
            .iter()
            .map(|(name, app)| {
                (
                    name.clone(),
                    AppConfig {
                        description: app.description.clone(),
                        app_path: app.app_path.clone(),
                        override_system: app.override_system,
                    },
                )
            })
            .collect();
    }

    /// Human-readable diff against the local config. Values are shown because
    /// this is deliberately non-secret configuration; vault sync never does.
    pub fn diff(&self, local: &Config) -> Vec<String> {
        let mut changes = Vec::new();
        let local_portable = Self::from_config(local);
        if self.logging_level != local_portable.logging_level {
            let show = |value: &Option<String>| {
                value
                    .as_deref()
                    .filter(|value| !value.trim().is_empty())
                    .unwrap_or("(unset)")
                    .to_string()
            };
            changes.push(format!(
                "logging.level: {} -> {}",
                show(&local_portable.logging_level),
                show(&self.logging_level)
            ));
        }
        if self.kdf != local_portable.kdf {
            changes.push("defaults.kdf changed".to_string());
        }
        let mut names: Vec<&String> = self.apps.keys().chain(local_portable.apps.keys()).collect();
        names.sort();
        names.dedup();
        for name in names {
            if self.apps.get(name) != local_portable.apps.get(name) {
                changes.push(format!("apps.{name} changed"));
            }
        }
        changes
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn portable_config_excludes_machine_and_lan_settings() {
        let mut config = Config::default();
        config.vault_path = Some("/machine/vault.json".into());
        config.web.port = 9123;
        config.lan.enabled = true;
        config.logging.level = "debug".into();
        config.apps.insert(
            "demo".into(),
            AppConfig {
                description: "demo".into(),
                app_path: "/tmp/demo".into(),
                override_system: true,
            },
        );
        let portable = PortableConfig::from_config(&config);
        let yaml = serde_json::to_string(&portable).unwrap();
        assert!(!yaml.contains("vault.json"));
        assert!(!yaml.contains("9123"));
        assert!(!yaml.contains("lan"));
        assert!(yaml.contains("debug"));
        assert!(yaml.contains("demo"));
        assert_eq!(portable.diff(&config).len(), 0);
        let mut changed = config.clone();
        changed.logging.level = "trace".into();
        assert_eq!(portable.diff(&changed).len(), 1);
    }

    #[test]
    fn apply_preserves_local_machine_settings() {
        let mut local = Config::default();
        local.vault_path = Some("/local/vault.json".into());
        local.web.port = 9019;
        let mut incoming = Config::default();
        incoming.logging.level = "info".into();
        incoming.apps.insert(
            "remote".into(),
            AppConfig {
                description: "remote".into(),
                app_path: "/tmp/remote".into(),
                override_system: false,
            },
        );
        let portable = PortableConfig::from_config(&incoming);
        portable.apply_to(&mut local);
        assert_eq!(local.vault_path.as_deref(), Some("/local/vault.json"));
        assert_eq!(local.web.port, 9019);
        assert_eq!(local.logging.level, "info");
        assert!(local.apps.contains_key("remote"));
    }
}

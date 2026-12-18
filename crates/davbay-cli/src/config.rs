use std::collections::HashMap;
use std::path::Path;

use serde::Deserialize;
use thiserror::Error;

/// Configuration loading errors.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to read config file: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to parse TOML config: {0}")]
    Toml(#[from] toml::de::Error),
}

/// Top-level `davbay.toml` configuration schema.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct AppConfig {
    #[serde(default)]
    pub server: ServerSection,
    #[serde(default)]
    pub logging: LoggingSection,
    #[serde(default)]
    pub storage: StorageSection,
    #[serde(default)]
    pub auth: AuthSection,
    #[serde(default)]
    pub principals: Vec<BootstrapPrincipal>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ServerSection {
    #[serde(default = "default_bind")]
    pub bind: String,
    #[serde(default = "default_base_path")]
    pub base_path: String,
    #[serde(default = "default_max_body_bytes")]
    pub max_body_bytes: usize,
}

impl Default for ServerSection {
    fn default() -> Self {
        Self {
            bind: default_bind(),
            base_path: default_base_path(),
            max_body_bytes: default_max_body_bytes(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct LoggingSection {
    #[serde(default = "default_log_filter")]
    pub filter: String,
    #[serde(default = "default_log_format")]
    pub format: String,
}

impl Default for LoggingSection {
    fn default() -> Self {
        Self {
            filter: default_log_filter(),
            format: default_log_format(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct StorageSection {
    #[serde(default = "default_backend")]
    pub backend: String,
    pub database_url: Option<String>,
    #[serde(default = "default_max_connections")]
    pub max_connections: u32,
}

impl Default for StorageSection {
    fn default() -> Self {
        Self {
            backend: default_backend(),
            database_url: None,
            max_connections: default_max_connections(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct AuthSection {
    #[serde(default = "default_realm")]
    pub realm: String,
    #[serde(default)]
    pub bearer_tokens: HashMap<String, String>,
}

impl Default for AuthSection {
    fn default() -> Self {
        Self {
            realm: default_realm(),
            bearer_tokens: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct BootstrapPrincipal {
    pub username: String,
    pub display_name: String,
    pub email: String,
    pub password: String,
    #[serde(default = "default_true")]
    pub create_defaults: bool,
}

fn default_bind() -> String {
    "127.0.0.1:8080".into()
}
fn default_base_path() -> String {
    "/dav".into()
}
fn default_max_body_bytes() -> usize {
    10 * 1024 * 1024
}
fn default_log_filter() -> String {
    "info,davbay_server=debug".into()
}
fn default_log_format() -> String {
    "pretty".into()
}
fn default_backend() -> String {
    "memory".into()
}
fn default_max_connections() -> u32 {
    16
}
fn default_realm() -> String {
    "davbay".into()
}
fn default_true() -> bool {
    true
}

impl AppConfig {
    /// Load configuration from a TOML file if provided, otherwise return defaults.
    pub fn load(path: Option<&Path>) -> Result<Self, ConfigError> {
        let Some(p) = path else {
            return Ok(Self::default());
        };
        let raw = std::fs::read_to_string(p)?;
        Ok(toml::from_str(&raw)?)
    }
}

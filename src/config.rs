use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::Path;

use serde::Deserialize;
use thiserror::Error;

/// Configuration loading and validation errors.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to read config file: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to parse TOML config: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("invalid configuration: {0}")]
    Validation(String),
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

/// HTTP server bind, path, body limit, and timeout settings.
#[derive(Debug, Clone, Deserialize)]
pub struct ServerSection {
    #[serde(default = "default_bind")]
    pub bind: String,
    #[serde(default = "default_base_path")]
    pub base_path: String,
    #[serde(default = "default_max_body_bytes")]
    pub max_body_bytes: usize,
    #[serde(default = "default_request_timeout_secs")]
    pub request_timeout_secs: u64,
}

impl Default for ServerSection {
    fn default() -> Self {
        Self {
            bind: default_bind(),
            base_path: default_base_path(),
            max_body_bytes: default_max_body_bytes(),
            request_timeout_secs: default_request_timeout_secs(),
        }
    }
}

/// Tracing subscriber filter and output format settings.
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

/// Storage backend settings (`memory` or `postgres`).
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

/// Authentication realm and optional static Bearer tokens.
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

/// Bootstrap principal provisioned on startup (supports Argon2id `$argon2id$...` hashes or dev passwords).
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
fn default_request_timeout_secs() -> u64 {
    30
}
fn default_log_filter() -> String {
    "info,davbay::server=debug".into()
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
    /// Load configuration from a TOML file if provided, otherwise return defaults,
    /// then validate all settings before startup.
    pub fn load(path: Option<&Path>) -> Result<Self, ConfigError> {
        let cfg = match path {
            Some(p) => {
                let raw = std::fs::read_to_string(p)?;
                toml::from_str(&raw)?
            }
            None => Self::default(),
        };
        cfg.validate()?;
        Ok(cfg)
    }

    /// Validate all configuration invariants at startup.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.server.bind.parse::<SocketAddr>().is_err() {
            return Err(ConfigError::Validation(format!(
                "server.bind must be a valid host:port socket address, got '{}'",
                self.server.bind
            )));
        }
        if !self.server.base_path.starts_with('/') {
            return Err(ConfigError::Validation(format!(
                "server.base_path must start with '/', got '{}'",
                self.server.base_path
            )));
        }
        if self.server.max_body_bytes == 0 || self.server.max_body_bytes > 256 * 1024 * 1024 {
            return Err(ConfigError::Validation(format!(
                "server.max_body_bytes must be between 1 and 268435456, got {}",
                self.server.max_body_bytes
            )));
        }
        if self.server.request_timeout_secs == 0 {
            return Err(ConfigError::Validation(
                "server.request_timeout_secs must be >= 1".into(),
            ));
        }
        match self.storage.backend.as_str() {
            "memory" => {}
            "postgres" => {
                let url = self.storage.database_url.as_deref().unwrap_or("");
                if !url.starts_with("postgres://") && !url.starts_with("postgresql://") {
                    return Err(ConfigError::Validation(
                        "storage.database_url must be a postgres:// or postgresql:// URI when backend = 'postgres'".into(),
                    ));
                }
                if self.storage.max_connections == 0 {
                    return Err(ConfigError::Validation(
                        "storage.max_connections must be >= 1".into(),
                    ));
                }
            }
            other => {
                return Err(ConfigError::Validation(format!(
                    "unsupported storage.backend '{other}' (expected 'memory' or 'postgres')"
                )));
            }
        }
        Ok(())
    }
}

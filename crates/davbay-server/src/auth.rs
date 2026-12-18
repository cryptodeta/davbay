use std::collections::HashMap;

use async_trait::async_trait;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use http::HeaderMap;
use thiserror::Error;

/// Parsed credentials extracted from an HTTP `Authorization` header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthCredentials {
    Basic { username: String, password: String },
    Bearer { token: String },
}

/// Authentication backend error.
#[derive(Debug, Error)]
pub enum AuthError {
    #[error("authentication backend error: {0}")]
    Backend(String),
}

/// Pluggable authentication trait for `davbay-server`.
///
/// Implement this trait to integrate with Mailox's user directory, PAM, OIDC, or LDAP.
#[async_trait]
pub trait Authenticator: Send + Sync {
    /// Validate credentials and return `Ok(Some(username))` on success or `Ok(None)` if rejected.
    async fn authenticate(&self, creds: AuthCredentials) -> Result<Option<String>, AuthError>;
}

/// Simple in-memory authenticator supporting HTTP Basic passwords and static Bearer tokens.
#[derive(Debug, Default, Clone)]
pub struct StaticAuthenticator {
    passwords: HashMap<String, String>,
    bearer_tokens: HashMap<String, String>,
}

impl StaticAuthenticator {
    /// Create an empty `StaticAuthenticator`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a username/password pair for HTTP Basic auth.
    #[must_use]
    pub fn with_user(mut self, username: impl Into<String>, password: impl Into<String>) -> Self {
        self.passwords.insert(username.into(), password.into());
        self
    }

    /// Register a static Bearer token mapped to a username.
    #[must_use]
    pub fn with_bearer_token(
        mut self,
        token: impl Into<String>,
        username: impl Into<String>,
    ) -> Self {
        self.bearer_tokens.insert(token.into(), username.into());
        self
    }
}

#[async_trait]
impl Authenticator for StaticAuthenticator {
    async fn authenticate(&self, creds: AuthCredentials) -> Result<Option<String>, AuthError> {
        match creds {
            AuthCredentials::Basic { username, password } => {
                if self
                    .passwords
                    .get(&username)
                    .is_some_and(|p| p == &password)
                {
                    Ok(Some(username))
                } else {
                    Ok(None)
                }
            }
            AuthCredentials::Bearer { token } => Ok(self.bearer_tokens.get(&token).cloned()),
        }
    }
}

/// Parse an HTTP `Authorization` header into `AuthCredentials`.
pub fn parse_authorization_header(headers: &HeaderMap) -> Option<AuthCredentials> {
    let raw = headers
        .get(http::header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .trim();
    if let Some(b64) = raw
        .strip_prefix("Basic ")
        .or_else(|| raw.strip_prefix("basic "))
    {
        let decoded = STANDARD.decode(b64.trim()).ok()?;
        let text = String::from_utf8(decoded).ok()?;
        let (username, password) = text.split_once(':')?;
        return Some(AuthCredentials::Basic {
            username: username.to_owned(),
            password: password.to_owned(),
        });
    }
    if let Some(token) = raw
        .strip_prefix("Bearer ")
        .or_else(|| raw.strip_prefix("bearer "))
    {
        let trimmed = token.trim();
        if !trimmed.is_empty() {
            return Some(AuthCredentials::Bearer {
                token: trimmed.to_owned(),
            });
        }
    }
    None
}

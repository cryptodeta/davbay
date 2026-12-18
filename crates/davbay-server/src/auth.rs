use std::collections::HashMap;

use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use async_trait::async_trait;
use axum::http::{header, HeaderMap};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use thiserror::Error;

/// Credentials extracted from an HTTP `Authorization` header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthCredentials {
    Basic { username: String, password: String },
    Bearer { token: String },
}

/// Errors produced by an authentication backend.
#[derive(Debug, Error)]
pub enum AuthError {
    #[error("authentication backend error: {0}")]
    Backend(String),
}

/// Hash a plaintext password using Argon2id (RFC 9106 recommended parameters).
pub fn hash_password_argon2id(password: &str) -> Result<String, AuthError> {
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::default();
    argon2
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| AuthError::Backend(format!("argon2id hash failed: {e}")))
}

/// Verify a plaintext password against a PHC-formatted Argon2id hash string.
pub fn verify_password_argon2id(password: &str, phc_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(phc_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

/// Pluggable authentication backend trait. Returns `Some(username)` when credentials are valid.
#[async_trait]
pub trait DavAuthBackend: Send + Sync {
    async fn authenticate(&self, creds: AuthCredentials) -> Result<Option<String>, AuthError>;
}

/// Backwards-compatible alias for `DavAuthBackend`.
pub use DavAuthBackend as Authenticator;

/// Stored credential entry supporting Argon2id hashes or plain dev passwords.
#[derive(Debug, Clone)]
enum StoredSecret {
    Argon2Hash(String),
    Plain(String),
}

impl StoredSecret {
    fn verify(&self, candidate: &str) -> bool {
        match self {
            Self::Argon2Hash(hash) => verify_password_argon2id(candidate, hash),
            Self::Plain(expected) => constant_time_eq(expected.as_bytes(), candidate.as_bytes()),
        }
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Authenticator supporting Argon2id password hashes, plaintext dev passwords, and Bearer tokens.
#[derive(Debug, Default, Clone)]
pub struct StaticAuthenticator {
    users: HashMap<String, StoredSecret>,
    tokens: HashMap<String, String>,
}

/// Alias emphasizing Argon2id support.
pub type Argon2Authenticator = StaticAuthenticator;

impl StaticAuthenticator {
    /// Create an empty authenticator.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a username/password pair. If `password_or_hash` starts with `$argon2`,
    /// it is verified with Argon2id; otherwise it is matched directly (for dev/tests).
    #[must_use]
    pub fn with_user(
        mut self,
        username: impl Into<String>,
        password_or_hash: impl Into<String>,
    ) -> Self {
        let raw = password_or_hash.into();
        let secret = if raw.starts_with("$argon2") {
            StoredSecret::Argon2Hash(raw)
        } else {
            StoredSecret::Plain(raw)
        };
        self.users.insert(username.into(), secret);
        self
    }

    /// Register a user by hashing their plaintext password with Argon2id immediately.
    pub fn with_argon2_user(
        mut self,
        username: impl Into<String>,
        plaintext_password: &str,
    ) -> Result<Self, AuthError> {
        let hash = hash_password_argon2id(plaintext_password)?;
        self.users
            .insert(username.into(), StoredSecret::Argon2Hash(hash));
        Ok(self)
    }

    /// Register an explicit PHC Argon2id hash for `username`.
    #[must_use]
    pub fn with_argon2_hash(
        mut self,
        username: impl Into<String>,
        phc_hash: impl Into<String>,
    ) -> Self {
        self.users
            .insert(username.into(), StoredSecret::Argon2Hash(phc_hash.into()));
        self
    }

    /// Register a Bearer token mapping to `username`.
    #[must_use]
    pub fn with_bearer_token(
        mut self,
        token: impl Into<String>,
        username: impl Into<String>,
    ) -> Self {
        self.tokens.insert(token.into(), username.into());
        self
    }
}

#[async_trait]
impl DavAuthBackend for StaticAuthenticator {
    async fn authenticate(&self, creds: AuthCredentials) -> Result<Option<String>, AuthError> {
        match creds {
            AuthCredentials::Basic { username, password } => match self.users.get(&username) {
                Some(secret) if secret.verify(&password) => Ok(Some(username)),
                _ => Ok(None),
            },
            AuthCredentials::Bearer { token } => Ok(self.tokens.get(&token).cloned()),
        }
    }
}

/// Extract `AuthCredentials` from an HTTP `Authorization` header.
pub fn parse_authorization_header(headers: &HeaderMap) -> Option<AuthCredentials> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?.trim();
    if let Some(b64) = raw
        .strip_prefix("Basic ")
        .or_else(|| raw.strip_prefix("basic "))
    {
        let decoded = STANDARD.decode(b64.trim()).ok()?;
        let text = String::from_utf8(decoded).ok()?;
        let (user, pass) = text.split_once(':')?;
        return Some(AuthCredentials::Basic {
            username: user.to_owned(),
            password: pass.to_owned(),
        });
    }
    if let Some(tok) = raw
        .strip_prefix("Bearer ")
        .or_else(|| raw.strip_prefix("bearer "))
    {
        let tok = tok.trim();
        if !tok.is_empty() {
            return Some(AuthCredentials::Bearer {
                token: tok.to_owned(),
            });
        }
    }
    None
}

//! Async Axum HTTP/WebDAV server implementing CalDAV (RFC 4791),
//! CardDAV (RFC 6352), WebDAV (RFC 4918), and Sync Collection (RFC 6578).

pub mod auth;
pub mod error;
pub mod handlers;
pub mod props;

use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::routing::{any, get};
use axum::Router;

use davbay_store::DavStore;

pub use auth::{AuthCredentials, AuthError, Authenticator, StaticAuthenticator};
pub use error::ServerError;

/// Configuration options for the HTTP/WebDAV server.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// Public WebDAV base path (default `"/dav"`).
    pub base_path: String,
    /// HTTP Basic authentication realm (default `"davbay"`).
    pub realm: String,
    /// Maximum HTTP request body size in bytes (default 10 MiB).
    pub max_body_bytes: usize,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            base_path: "/dav".into(),
            realm: "davbay".into(),
            max_body_bytes: 10 * 1024 * 1024,
        }
    }
}

/// Shared application state injected into Axum handlers.
#[derive(Debug)]
pub struct AppState<S, A> {
    pub store: S,
    pub auth: A,
    pub config: ServerConfig,
}

impl<S, A> AppState<S, A> {
    /// Create a new `AppState` wrapped in an `Arc`.
    pub fn new(store: S, auth: A, config: ServerConfig) -> Arc<Self> {
        Arc::new(Self {
            store,
            auth,
            config,
        })
    }
}

/// Build the complete Axum `Router` with `.well-known` discovery, health check,
/// and CalDAV/CardDAV endpoints.
pub fn build_router<S, A>(state: Arc<AppState<S, A>>) -> Router
where
    S: DavStore + 'static,
    A: Authenticator + 'static,
{
    let limit = state.config.max_body_bytes;
    let base = state.config.base_path.trim_end_matches('/').to_owned();
    let base_slash = format!("{base}/");

    Router::new()
        .route("/healthz", get(handlers::healthz))
        .route(
            "/.well-known/caldav",
            any(handlers::well_known_redirect::<S, A>),
        )
        .route(
            "/.well-known/carddav",
            any(handlers::well_known_redirect::<S, A>),
        )
        .route(&base, any(handlers::dav_root::<S, A>))
        .route(&base_slash, any(handlers::dav_root::<S, A>))
        .route(
            &format!("{base}/principals/{{username}}"),
            any(handlers::principal_resource::<S, A>),
        )
        .route(
            &format!("{base}/principals/{{username}}/"),
            any(handlers::principal_resource::<S, A>),
        )
        .route(
            &format!("{base}/calendars/{{username}}"),
            any(handlers::calendar_home::<S, A>),
        )
        .route(
            &format!("{base}/calendars/{{username}}/"),
            any(handlers::calendar_home::<S, A>),
        )
        .route(
            &format!("{base}/calendars/{{username}}/{{slug}}"),
            any(handlers::calendar_collection::<S, A>),
        )
        .route(
            &format!("{base}/calendars/{{username}}/{{slug}}/"),
            any(handlers::calendar_collection::<S, A>),
        )
        .route(
            &format!("{base}/calendars/{{username}}/{{slug}}/{{object}}"),
            any(handlers::calendar_object::<S, A>),
        )
        .route(
            &format!("{base}/addressbooks/{{username}}"),
            any(handlers::addressbook_home::<S, A>),
        )
        .route(
            &format!("{base}/addressbooks/{{username}}/"),
            any(handlers::addressbook_home::<S, A>),
        )
        .route(
            &format!("{base}/addressbooks/{{username}}/{{slug}}"),
            any(handlers::addressbook_collection::<S, A>),
        )
        .route(
            &format!("{base}/addressbooks/{{username}}/{{slug}}/"),
            any(handlers::addressbook_collection::<S, A>),
        )
        .route(
            &format!("{base}/addressbooks/{{username}}/{{slug}}/{{object}}"),
            any(handlers::addressbook_object::<S, A>),
        )
        .layer(DefaultBodyLimit::max(limit))
        .with_state(state)
}

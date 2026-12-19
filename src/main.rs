mod config;

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use tokio::net::TcpListener;
use tracing::info;
use tracing_subscriber::EnvFilter;

use davbay::server::{
    build_router, hash_password_argon2id, AppState, CompositeAuthBackend, PgAuthBackend,
    ServerConfig, StaticAuthenticator,
};
use davbay::store::{
    DavStore, InMemoryDavStore, NewPrincipal, PgDavStore, StoreError, INITIAL_MIGRATION_SQL,
    SECOND_MIGRATION_SQL,
};

use crate::config::{AppConfig, BootstrapPrincipal};

/// `davbay` — standalone CalDAV, CardDAV, and WebDAV Sync server for the Mailox suite.
#[derive(Debug, Parser)]
#[command(name = "davbay", version, about)]
struct Cli {
    /// Path to a TOML configuration file.
    #[arg(short, long, env = "DAVBAY_CONFIG")]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Start the HTTP CalDAV/CardDAV server.
    Serve {
        /// Override the bind address from configuration (e.g. `0.0.0.0:8080`).
        #[arg(long, env = "DAVBAY_BIND")]
        bind: Option<String>,
    },
    /// Manage user principals.
    Principal {
        #[command(subcommand)]
        action: PrincipalAction,
    },
    /// Print the embedded PostgreSQL SQL migration to stdout.
    Migration,
    /// Hash a password with Argon2id for use in `davbay.toml`.
    HashPassword {
        /// Plaintext password to hash.
        password: String,
    },
}

#[derive(Debug, Subcommand)]
enum PrincipalAction {
    /// Provision a principal with default calendar and contacts collections.
    Create {
        #[arg(long)]
        username: String,
        #[arg(long)]
        email: String,
        #[arg(long)]
        display_name: Option<String>,
    },
}

fn init_tracing(filter: &str, format: &str) {
    let env_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(filter));
    if format.eq_ignore_ascii_case("json") {
        tracing_subscriber::fmt()
            .with_env_filter(env_filter)
            .json()
            .init();
    } else {
        tracing_subscriber::fmt().with_env_filter(env_filter).init();
    }
}

async fn bootstrap_principals<S: DavStore>(
    store: &S,
    principals: &[BootstrapPrincipal],
    mut auth: StaticAuthenticator,
) -> Result<StaticAuthenticator> {
    for p in principals {
        let existing = store.get_principal_by_username(&p.username).await;
        if matches!(existing, Err(StoreError::NotFound)) {
            if p.create_defaults {
                store
                    .provision_principal_with_defaults(&p.username, &p.display_name, &p.email)
                    .await
                    .with_context(|| format!("failed to provision principal {}", p.username))?;
            } else {
                store
                    .create_principal(NewPrincipal {
                        username: p.username.clone(),
                        display_name: p.display_name.clone(),
                        email: p.email.clone(),
                    })
                    .await
                    .with_context(|| format!("failed to create principal {}", p.username))?;
            }
            info!(username = %p.username, "provisioned bootstrap principal");
        }
        auth = auth.with_user(p.username.clone(), p.password.clone());
    }
    Ok(auth)
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let cfg = AppConfig::load(cli.config.as_deref())?;
    init_tracing(&cfg.logging.filter, &cfg.logging.format);

    match cli.command {
        Commands::Serve { bind } => {
            let bind_addr = bind.unwrap_or_else(|| cfg.server.bind.clone());
            let mut auth = StaticAuthenticator::new();
            for (token, user) in &cfg.auth.bearer_tokens {
                auth = auth.with_bearer_token(token.clone(), user.clone());
            }

            let server_cfg = ServerConfig {
                base_path: cfg.server.base_path.clone(),
                realm: cfg.auth.realm.clone(),
                max_body_bytes: cfg.server.max_body_bytes,
                request_timeout: Duration::from_secs(cfg.server.request_timeout_secs),
            };

            let listener = TcpListener::bind(&bind_addr)
                .await
                .with_context(|| format!("failed to bind {bind_addr}"))?;

            if cfg.storage.backend == "postgres" {
                let db_url = cfg
                    .storage
                    .database_url
                    .as_deref()
                    .context("storage.database_url is required for postgres backend")?;
                let store = PgDavStore::connect(db_url, cfg.storage.max_connections)
                    .await
                    .context("failed to connect to PostgreSQL")?;
                store
                    .migrate()
                    .await
                    .context("failed to run PostgreSQL migrations")?;
                let static_auth = bootstrap_principals(&store, &cfg.principals, auth).await?;
                let pg_auth = PgAuthBackend::new(store.pool().clone());
                let combined_auth = CompositeAuthBackend::new(pg_auth, static_auth);
                let router = build_router(AppState::new(store, combined_auth, server_cfg));
                info!(addr = %bind_addr, backend = "postgres", "davbay listening");
                axum::serve(listener, router)
                    .with_graceful_shutdown(shutdown_signal())
                    .await?;
            } else {
                let store = InMemoryDavStore::new();
                let auth = bootstrap_principals(&store, &cfg.principals, auth).await?;
                let router = build_router(AppState::new(store, auth, server_cfg));
                info!(addr = %bind_addr, backend = "memory", "davbay listening");
                axum::serve(listener, router)
                    .with_graceful_shutdown(shutdown_signal())
                    .await?;
            }
        }
        Commands::Principal {
            action:
                PrincipalAction::Create {
                    username,
                    email,
                    display_name,
                },
        } => {
            let store = InMemoryDavStore::new();
            let display = display_name.unwrap_or_else(|| username.clone());
            let created = store
                .provision_principal_with_defaults(&username, &display, &email)
                .await?;
            println!(
                "Principal created: id={} username={} email={} (default calendar: /dav/calendars/{}/default/, contacts: /dav/addressbooks/{}/contacts/)",
                created.id, created.username, created.email, created.username, created.username
            );
        }
        Commands::Migration => {
            print!(
                "{INITIAL_MIGRATION_SQL}
{SECOND_MIGRATION_SQL}"
            );
        }
        Commands::HashPassword { password } => {
            let hash = hash_password_argon2id(&password)?;
            println!("{hash}");
        }
    }

    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sigterm) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sigterm.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    info!("received shutdown signal, stopping davbay gracefully");
}

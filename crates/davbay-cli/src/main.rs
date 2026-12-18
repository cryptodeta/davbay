mod config;

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use tokio::net::TcpListener;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

use davbay_server::{build_router, AppState, ServerConfig, StaticAuthenticator};
use davbay_store::{DavStore, MemoryStore, NewPrincipal, INITIAL_MIGRATION_SQL};

use crate::config::AppConfig;

#[derive(Debug, Parser)]
#[command(
    name = "davbay",
    version,
    about = "Lightweight Rust CalDAV & CardDAV server (Mailox / Mailcow SOGo replacement)"
)]
struct Cli {
    /// Path to davbay TOML configuration file.
    #[arg(short, long, global = true, env = "DAVBAY_CONFIG")]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Start the HTTP/WebDAV CalDAV & CardDAV server.
    Serve {
        /// Override the bind address (e.g. 0.0.0.0:8080).
        #[arg(short, long, env = "DAVBAY_BIND")]
        bind: Option<String>,
    },
    /// Manage user principals.
    Principal {
        #[command(subcommand)]
        action: PrincipalAction,
    },
    /// Print the embedded PostgreSQL initial schema migration SQL.
    Migration,
}

#[derive(Debug, Subcommand)]
enum PrincipalAction {
    /// Create a new principal and validate its configuration.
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

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    let cfg = AppConfig::load(cli.config.as_deref())?;

    match cli.command {
        Commands::Serve { bind } => {
            init_tracing(&cfg.logging.filter, &cfg.logging.format);

            if cfg.storage.backend != "memory" {
                warn!(
                    backend = %cfg.storage.backend,
                    has_database_url = cfg.storage.database_url.is_some(),
                    max_connections = cfg.storage.max_connections,
                    "PostgreSQL driver is configured via Mailox/external DavStore; falling back to in-memory store in standalone CLI"
                );
            }

            let store = MemoryStore::new();
            let mut auth = StaticAuthenticator::new();
            for (token, user) in &cfg.auth.bearer_tokens {
                auth = auth.with_bearer_token(token.clone(), user.clone());
            }

            for p in &cfg.principals {
                if p.create_defaults {
                    store
                        .provision_principal_with_defaults(&p.username, &p.display_name, &p.email)
                        .await?;
                } else {
                    store
                        .create_principal(NewPrincipal {
                            username: p.username.clone(),
                            display_name: p.display_name.clone(),
                            email: p.email.clone(),
                        })
                        .await?;
                }
                auth = auth.with_user(p.username.clone(), p.password.clone());
                info!(username = %p.username, "provisioned bootstrap principal");
            }

            let bind_addr = bind.unwrap_or(cfg.server.bind);
            let server_cfg = ServerConfig {
                base_path: cfg.server.base_path,
                realm: cfg.auth.realm,
                max_body_bytes: cfg.server.max_body_bytes,
            };
            let state = AppState::new(store, auth, server_cfg);
            let router = build_router(state);

            let listener = TcpListener::bind(&bind_addr).await?;
            info!(addr = %bind_addr, "davbay listening");
            axum::serve(listener, router)
                .with_graceful_shutdown(shutdown_signal())
                .await?;
        }
        Commands::Principal {
            action:
                PrincipalAction::Create {
                    username,
                    email,
                    display_name,
                },
        } => {
            let store = MemoryStore::new();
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
            print!("{INITIAL_MIGRATION_SQL}");
        }
    }

    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    info!("received shutdown signal, stopping davbay");
}

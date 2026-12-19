# davbay

[![Crates.io](https://img.shields.io/crates/v/davbay.svg)](https://crates.io/crates/davbay)
[![Docs.rs](https://docs.rs/davbay/badge.svg)](https://docs.rs/davbay)
[![CI](https://github.com/foisalislambd/davbay/actions/workflows/ci.yml/badge.svg)](https://github.com/foisalislambd/davbay/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE)

**davbay** is a lightweight, standards-compliant Rust CalDAV, CardDAV, and WebDAV server built with `#![forbid(unsafe_code)]`. It syncs calendars, tasks, and contacts cleanly across Apple Calendar/Contacts, Thunderbird, DAVx5 (Android), and webmail clients, with full `sync-collection` incremental sync, iCalendar/vCard validation, ACLs, and PostgreSQL or in-memory storage.

## Highlights

- **Standards-first DAV** — WebDAV (RFC 4918), CalDAV (RFC 4791), CardDAV (RFC 6352), WebDAV Sync (RFC 6578), ACLs (RFC 3744), and `.well-known/caldav` & `.well-known/carddav` discovery.
- **Rich calendar & contact support** — iCalendar (`VEVENT`, `VTODO`, `VFREEBUSY`, RRULE expansion), vCard 3.0/4.0, ETags, conditional requests, and iMIP scheduling hooks.
- **Easy deployment** — runs out of the box with in-memory storage for development or PostgreSQL for production, using Argon2id password hashing and optional bearer tokens.

## Quick Start

### 1. Install via Cargo

Available on [crates.io/crates/davbay](https://crates.io/crates/davbay):

```bash
cargo install davbay
```

### 2. Run with Docker

```bash
docker pull ghcr.io/foisalislambd/davbay:latest
docker run -d --name davbay \
  -p 8082:8082 \
  -v $(pwd)/davbay.example.toml:/etc/davbay/davbay.toml:ro \
  ghcr.io/foisalislambd/davbay:latest
```

Verify health:

```bash
curl http://localhost:8082/health
```

### 3. Build from Source

```bash
git clone https://github.com/foisalislambd/davbay.git
cd davbay
cargo build --release
./target/release/davbay --help
```

## Easy Usage & Configuration Guide

Copy the example configuration file:

```bash
cp davbay.example.toml davbay.toml
```

Minimal `davbay.toml`:

```toml
[server]
bind = "0.0.0.0:8082"

[storage]
# Omit database_url for in-memory storage, or set a PostgreSQL URL for production:
# database_url = "postgres://davbay:secret@localhost:5432/davbay"
max_connections = 16

[auth]
realm = "davbay"

[[principals]]
username = "alice"
display_name = "Alice Example"
email = "alice@example.com"
password = "change-me-in-production" # or an Argon2id hash from `davbay hash-password`
create_defaults = true
```

### Common CLI Commands

```bash
# Start the CalDAV / CardDAV / WebDAV HTTP server
davbay --config davbay.toml serve --bind 0.0.0.0:8082

# Hash a password with Argon2id for davbay.toml
davbay hash-password "strong-passphrase"

# Provision a user principal with default calendar & contacts collections
davbay --config davbay.toml principal create --username alice --email alice@example.com --display-name "Alice"

# Print the embedded PostgreSQL SQL migration
davbay migration
```

### Ports & Endpoints

| Port / Path | Purpose |
| :--- | :--- |
| `8082` | CalDAV, CardDAV, and WebDAV HTTP server |
| `/.well-known/caldav` | Automatic CalDAV client discovery |
| `/.well-known/carddav` | Automatic CardDAV client discovery |
| `GET /health` | Liveness health check |

## The Mailox Suite

Mailox is built as five focused, standalone Rust engines that work seamlessly together or independently:

| Engine | Crate | Role |
| :--- | :--- | :--- |
| **[mailox](https://github.com/foisalislambd/mailox)** | [`mailox`](https://crates.io/crates/mailox) | Control plane, Admin API & Web UI, Webmail, ACME TLS, Autodiscover, Watchdog, and Backup CLI |
| **[mxwire](https://github.com/foisalislambd/mxwire)** | [`mxwire`](https://crates.io/crates/mxwire) | Async SMTP / MTA server, submission, outbound queue, DKIM signing, and MTA-STS / DANE |
| **[mxshield](https://github.com/foisalislambd/mxshield)** | [`mxshield`](https://crates.io/crates/mxshield) | Anti-spam, SPF/DKIM/DMARC/ARC authentication, Bayes classifier, and MIME/macro security |
| **[dovecrate](https://github.com/foisalislambd/dovecrate)** | [`dovecrate`](https://crates.io/crates/dovecrate) | Mail store, IMAP4rev2/IMAPS, POP3/POP3S, LMTP, ManageSieve, JMAP, and Tantivy full-text search |
| **[davbay](https://github.com/foisalislambd/davbay)** | [`davbay`](https://crates.io/crates/davbay) | CalDAV, CardDAV, and WebDAV server for calendars, contacts, tasks, and iMIP scheduling |

## License

Dual-licensed under either of:

- **MIT License** ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)
- **Apache License, Version 2.0** ([LICENSE-APACHE](LICENSE-APACHE) or <https://www.apache.org/licenses/LICENSE-2.0>)

at your option.

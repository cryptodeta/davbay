# davbay

[![CI](https://github.com/foisalislambd/davbay/actions/workflows/ci.yml/badge.svg)](https://github.com/foisalislambd/davbay/actions/workflows/ci.yml)
[![Release](https://github.com/foisalislambd/davbay/actions/workflows/release.yml/badge.svg)](https://github.com/foisalislambd/davbay/actions/workflows/release.yml)
[![Rust](https://img.shields.io/badge/rust-1.82%2B-orange.svg)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE)

**Memory-safe Rust CalDAV & CardDAV server** — built as the lightweight SOGo DAV replacement for the **[Mailox](https://github.com/foisalislambd/mailox)** mail server suite, and fully usable standalone with Apple Calendar/Contacts, Thunderbird, DAVx5, and Nextcloud/web clients.

---

## Ecosystem Role

| Engine | Role | Replaces |
| --- | --- | --- |
| **[mailox](https://github.com/foisalislambd/mailox)** | Admin Console, API, Webmail, ACME/TLS, Watchdog | Mailcow UI + ACME |
| **[mxwire](https://github.com/foisalislambd/mxwire)** | SMTP/SMTPS/Submission/LMTP MTA, Queue, DKIM, MTA-STS/DANE | Postfix |
| **[mxshield](https://github.com/foisalislambd/mxshield)** | Anti-spam, SPF/DKIM/DMARC/ARC, Bayes, Attachment Inspector | Rspamd + Olefy |
| **[dovecrate](https://github.com/foisalislambd/dovecrate)** | IMAP4rev2, POP3, LMTP, Sieve/ManageSieve, JMAP, Tantivy FTS | Dovecot |
| **[davbay](https://github.com/foisalislambd/davbay)** *(this repo)* | CalDAV & CardDAV Groupware Server | SOGo DAV |

## Capabilities & Supported RFCs

- **WebDAV Core:** RFC 4918 (`OPTIONS`, `PROPFIND`, `PROPPATCH`, `MKCOL`, `GET`, `PUT`, `DELETE`, `COPY`, `MOVE`, `LOCK`/`UNLOCK`), **Sync-Collection** (RFC 6578), **ACL & Delegation** (RFC 3744), **`.well-known` Discovery** (RFC 6764).
- **CalDAV (RFC 4791):** `MKCALENDAR`, `calendar-query`, `calendar-multiget`, `free-busy-query`, iCalendar (RFC 5545) with full `RRULE` recurrence expansion, **Auto-Scheduling** (RFC 6638) & **iMIP** (RFC 6047).
- **CardDAV (RFC 6352):** Addressbook CRUD, `addressbook-query`, `addressbook-multiget`, vCard 3.0 & 4.0 (RFC 2426 / RFC 6350) including Apple item-group extensions.
- **Auth & Storage:** HTTP Basic (Argon2id) & Bearer token authentication, in-memory or **PostgreSQL 17** (`PgDavStore` & `PgAuthBackend`), XXE/nesting XML hardening, `/health`, `/healthz`, and Prometheus `/metrics`.

## Workspace Crates (7 Crates)

| Crate | Description |
| --- | --- |
| `src/xml/` | Hardened WebDAV/CalDAV/CardDAV XML parser & serializer |
| `src/ical/` | iCalendar (RFC 5545) parser, `RRULE` engine, `VFREEBUSY`, calendar filters |
| `src/vcard/` | vCard 3.0/4.0 parser/serializer and addressbook query filters |
| `src/formats/` | Shared format negotiation & validation helpers |
| `src/store/` | `DavStore` trait, in-memory store, `PgDavStore` & SQL migrations |
| `src/server/` | Axum DAV server, RFC 6638 scheduling/iMIP, ACLs, auth, `/health` & `/metrics` |
| `src/main.rs` | `davbay` daemon and principal/password/migration CLI |

## Install

```bash
cargo install davbay
```

## Quick Start

### Docker (GHCR)

```bash
docker pull ghcr.io/foisalislambd/davbay:latest
docker run -d --name davbay \
  -p 8082:8082 \
  -v $(pwd)/davbay.toml:/etc/davbay/davbay.toml:ro \
  -e DAVBAY_CONFIG=/etc/davbay/davbay.toml \
  ghcr.io/foisalislambd/davbay:latest
```

### Build from Source

```bash
cargo build --release --locked --bin davbay
cp davbay.example.toml davbay.toml

# Hash a password with Argon2id for davbay.toml
./target/release/davbay hash-password "my-secret-password"

# Print embedded PostgreSQL SQL migration
./target/release/davbay migration

# Run the standalone CalDAV/CardDAV server
./target/release/davbay --config davbay.toml serve --bind 0.0.0.0:8082

# Verify health & RFC 6764 discovery
curl -fsS http://127.0.0.1:8082/health
curl -i http://127.0.0.1:8082/.well-known/caldav
```

## Ports & Endpoints

| Port / Path | Purpose |
| --- | --- |
| `8082/tcp` (Docker) / `--bind` / `DAVBAY_BIND` | HTTP/WebDAV listener (terminate TLS at reverse proxy) |
| `GET /.well-known/caldav` & `/.well-known/carddav` | RFC 6764 permanent redirects to `/dav` |
| `/dav/...` | CalDAV & CardDAV principals, calendars, addressbooks, scheduling inbox/outbox |
| `GET /health` & `GET /healthz` | Health check (JSON) |
| `GET /metrics` | Prometheus exposition metrics |

## Testing & Verification

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python3 tools/check.py --all
```

Live PostgreSQL integration test:

```bash
DATABASE_URL=postgres://davbay:davbay@127.0.0.1:5432/davbay_test \
  cargo test --test postgres_live -- --ignored --nocapture
```

## Releases

Releases are driven by root `VERSION.md` (strict `X.Y.Z` semver). Pushing to `main` with a version strictly greater than the latest `vX.Y.Z` tag triggers `.github/workflows/release.yml` to run the full quality gate, publish `ghcr.io/foisalislambd/davbay`, and create a GitHub Release with tarball and `SHA256SUMS.txt`.

## Documentation

- [Operations Guide](docs/OPERATIONS.md) — configuration, env vars, Prometheus metrics, Docker/systemd deployment & troubleshooting
- [Architecture](docs/architecture.md)
- [Configuration Reference](docs/configuration.md)
- [Agent & Contributor Guide](AGENTS.md)

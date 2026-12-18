# davbay

**davbay** is a production-grade, standards-compliant **CalDAV (RFC 4791)**, **CardDAV (RFC 6352)**, **WebDAV Sync (RFC 6578)**, **WebDAV ACL (RFC 3744)**, and **CalDAV Scheduling (RFC 6638)** server written from scratch in pure Rust (`#![forbid(unsafe_code)]`).

It is built both as a **standalone CalDAV/CardDAV daemon & library suite** (an alternative to Radicale, Baïkal, or SabreDAV) and as the groupware backend engine of **[Mailox](https://github.com/foisalislambd/mailox)** — replacing Mailcow's `sogo-mailcow` + `memcached-mailcow` CalDAV/CardDAV stack with a single async Rust workspace using a fraction of the RAM.

---

## Workspace Crates

| Crate | Purpose |
| --- | --- |
| `davbay-ical` | RFC 5545 iCalendar parser & serializer (75-octet folding), timezone-aware (`chrono-tz`) RRULE recurrence engine (`DAILY`/`WEEKLY`/`MONTHLY`/`YEARLY`, ordinals like `2MO`/`-1FR`, `EXDATE`, `RDATE`, `RECURRENCE-ID` overrides, DoS-bounded expansion), time-range queries, and `VFREEBUSY` calculator |
| `davbay-vcard` | RFC 6350 (vCard 4.0) & RFC 2426 (vCard 3.0) parser & serializer preserving Apple/Thunderbird `item1.` property groups, plus full RFC 6352 `addressbook-query` filter evaluator (`contains`, `equals`, `starts-with`, `ends-with`, `is-not-defined`, `negate-condition`, `anyof`/`allof`, `param-filter`) |
| `davbay-formats` | Unified facade crate re-exporting `davbay-ical` and `davbay-vcard` |
| `davbay-xml` | WebDAV (RFC 4918), CalDAV (RFC 4791), CardDAV (RFC 6352), Sync Collection (RFC 6578), and CalDAV Scheduling (RFC 6638) XML request parser and `207 Multi-Status` / `<C:schedule-response>` serializer |
| `davbay-store` | Async `DavStore` trait, production PostgreSQL (`sqlx`) `PgDavStore`, embedded SQL migrations (`dav_principals`, `dav_collections`, `dav_objects`, `dav_sync_log`, `dav_acls`, `dav_schedule_messages`), atomic SHA-256 ETag concurrency, and `InMemoryDavStore` |
| `davbay-server` | Async `axum` HTTP/WebDAV server with `.well-known` discovery, `OPTIONS`, `PROPFIND`, `PROPPATCH`, `MKCALENDAR`, `MKCOL`, `GET`/`HEAD`/`PUT`/`DELETE`, full `REPORT` dispatcher, RFC 6638 inbox/outbox scheduling, Argon2id Basic & Bearer auth, request timeouts, body limits, and structured `tracing` spans |
| `davbay-cli` | Standalone `davbay` binary (`serve`, `principal create`, `migration`, `hash-password`) with startup config validation and graceful `SIGINT`/`SIGTERM` shutdown |

---

## Mailcow SOGo CalDAV/CardDAV Parity Matrix

| Capability | Mailcow (`sogo-mailcow`) | `davbay` | Notes |
| --- | --- | --- | --- |
| CalDAV (RFC 4791) | Yes (Objective-C / GNUstep) | **Yes** | `MKCALENDAR`, `PROPFIND`, `PROPPATCH`, `PUT`/`GET`/`DELETE`, RRULE-expanded `calendar-query`, `calendar-multiget`, `free-busy-query` |
| RRULE Expansion (RFC 5545) | Yes | **Yes** | `DAILY`/`WEEKLY`/`MONTHLY`/`YEARLY`, `INTERVAL`, `COUNT`, `UNTIL`, `BYDAY` ordinals, `BYMONTHDAY`, `BYMONTH`, `WKST`, `EXDATE`, `RDATE`, `RECURRENCE-ID`, `chrono-tz` DST |
| CardDAV (RFC 6352) | Yes | **Yes** | vCard 3.0 & 4.0, Apple `item1.` groups, `MKCOL`, full `addressbook-query` & `addressbook-multiget` |
| CalDAV Scheduling (RFC 6638) | Yes | **Yes** | `/principals/{user}/inbox/` & `outbox/` `POST` free-busy & iTIP `REQUEST`/`REPLY`/`CANCEL` local delivery |
| Service Discovery (RFC 6764) | Nginx rewrite | **Built-in** | `/.well-known/caldav` and `/.well-known/carddav` -> `301 /dav/` |
| Delta Sync (RFC 6578) | Yes | **Yes** | Monotonic `sync-token` + `404 Not Found` deletion tombstones + `CS:getctag` |
| ETag Concurrency | Yes | **Yes** | Atomic `If-Match` / `If-None-Match: *` returning `412 Precondition Failed` |
| Sharing & ACLs (RFC 3744) | Yes | **Yes** | Per-collection principal grants (`read`/`write`/`admin`/granular) enforced on all handlers |
| Storage Backend | MariaDB + Memcached | **PostgreSQL 15+ (`sqlx`)** | `PgDavStore` + `migrations/0001_initial.sql` + `InMemoryDavStore` for dev/tests |
| Auth Integration | SOGo / Dovecot | **Argon2id + Pluggable `DavAuthBackend`** | HTTP Basic (Argon2id) & Bearer tokens |
| Typical RAM Footprint | ~500 MB–1.5 GB | **< 30 MB** | Single async Tokio/Axum binary, `#![forbid(unsafe_code)]` |

---

## Quickstart

```bash
# 1. Copy the example configuration
cp davbay.example.toml davbay.toml

# 2. (Optional) Generate an Argon2id password hash
cargo run --bin davbay -- hash-password "my-strong-password"

# 3. Run the standalone server
cargo run --bin davbay -- serve --config davbay.toml

# 4. Verify health and .well-known discovery
curl -i http://127.0.0.1:8080/healthz
curl -i http://127.0.0.1:8080/.well-known/caldav
```

---

## Development & Verification

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

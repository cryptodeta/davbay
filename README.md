# davbay

**davbay** is a lightweight, standards-compliant **CalDAV (RFC 4791)** and **CardDAV (RFC 6352)** server written from scratch in pure Rust.

It is built both as a **standalone CalDAV/CardDAV daemon & library suite** (an alternative to Radicale, Baïkal, or SabreDAV) and as the groupware backend engine of **[Mailox](https://github.com/foisalislambd/mailox)** — replacing Mailcow's `sogo-mailcow` + `memcached-mailcow` CalDAV/CardDAV stack with a single async Rust crate using a fraction of the RAM.

---

## Workspace Crates

| Crate | Purpose |
| --- | --- |
| `davbay-xml` | WebDAV (RFC 4918), CalDAV (RFC 4791), CardDAV (RFC 6352), and Sync Collection (RFC 6578) XML request parser and `207 Multi-Status` serializer |
| `davbay-formats` | iCalendar (`VCALENDAR`/`VEVENT`/`VTODO`, RFC 5545) and vCard (3.0 & 4.0, RFC 6350) parser, validator, and metadata/time-range extractor |
| `davbay-store` | Async `DavStore` storage trait, ETag/CTag/sync-token tracking, WebDAV ACLs (RFC 3744), PostgreSQL schema (`migrations/0001_initial.sql`), and thread-safe `MemoryStore` |
| `davbay-server` | Async `axum` HTTP/WebDAV server with `.well-known` discovery, `PROPFIND`, `PROPPATCH`, `REPORT`, `MKCALENDAR`, `MKCOL`, `GET`, `PUT`, `DELETE`, and pluggable `Authenticator` trait |
| `davbay-cli` | Standalone `davbay` binary (`serve`, `principal create`, `migration`) with TOML configuration and structured `tracing` |

---

## Mailcow SOGo CalDAV/CardDAV Parity Matrix

| Capability | Mailcow (`sogo-mailcow`) | `davbay` | Notes |
| --- | --- | --- | --- |
| CalDAV (RFC 4791) | Yes (Objective-C / GNUstep) | **Yes** | `MKCALENDAR`, `PROPFIND`, `PROPPATCH`, `PUT`/`GET`/`DELETE`, `calendar-query`, `calendar-multiget` |
| CardDAV (RFC 6352) | Yes | **Yes** | `MKCOL`, `PUT`/`GET`/`DELETE`, `addressbook-query`, `addressbook-multiget` |
| Service Discovery (RFC 6764) | Nginx rewrite | **Built-in** | `/.well-known/caldav` and `/.well-known/carddav` -> `301 /dav/` |
| Delta Sync (RFC 6578) | Yes | **Yes** | Monotonic `sync-token` + `404 Not Found` deletion tombstones + `CS:getctag` |
| ETag Concurrency | Yes | **Yes** | Atomic `If-Match` / `If-None-Match: *` returning `412 Precondition Failed` |
| Sharing & ACLs (RFC 3744) | Yes | **Core trait & SQL** | Per-collection principal privilege grants in `DavStore` & PostgreSQL schema |
| Storage Backend | MariaDB + Memcached | **PostgreSQL 15+** | Clean `DavStore` trait + `0001_initial.sql` + `MemoryStore` for dev/tests |
| Auth Integration | SOGo / Dovecot | **Pluggable trait** | `Authenticator` trait supporting HTTP Basic & Bearer tokens |
| Typical RAM Footprint | ~500 MB–1.5 GB | **< 30 MB** | Single async Tokio/Axum binary, zero `unsafe` code |

---

## Client Compatibility

`davbay` implements the discovery and sync flows expected by major CalDAV/CardDAV clients:

- **Apple Calendar & Apple Contacts (macOS / iOS)**: `.well-known/caldav` & `.well-known/carddav` discovery -> `PROPFIND /dav/` (`current-user-principal`) -> principal `calendar-home-set` / `addressbook-home-set` -> `CS:getctag`, `A:calendar-color`, and `calendar-multiget`.
- **Mozilla Thunderbird**: Auto-discovery via `.well-known`, `PROPFIND`, `calendar-query` with time-range filtering, `PROPPATCH` displayname/color updates, and `ETag` conflict detection.
- **DAVx5 (Android)**: Full RFC 6578 `sync-collection` incremental sync with `sync-token` and deletion tombstones, plus `MKCALENDAR` / extended `MKCOL`.

---

## Quickstart

```bash
# 1. Copy the example configuration
cp davbay.example.toml davbay.toml

# 2. Run the standalone server
cargo run --bin davbay -- serve --config davbay.toml

# 3. Verify health and .well-known discovery
curl -i http://127.0.0.1:8080/healthz
curl -i http://127.0.0.1:8080/.well-known/caldav

# 4. Run a PROPFIND as the bootstrap user "alice"
curl -i -X PROPFIND -u alice:change-me-in-production \
  -H "Depth: 0" http://127.0.0.1:8080/dav/
```

To inspect the PostgreSQL schema migration:

```bash
cargo run --bin davbay -- migration > 0001_initial.sql
```

---

## Development & Verification

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

---

## Documentation

- [Architecture Guide](docs/architecture.md)
- [Configuration Reference](docs/configuration.md)
- [Contributing Guide](CONTRIBUTING.md)

## License

Dual-licensed under **MIT OR Apache-2.0**. See [LICENSE](LICENSE).

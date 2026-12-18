# davbay Architecture

`davbay` is structured as a 7-crate Rust Cargo workspace with `#![forbid(unsafe_code)]` and zero panicking calls (`unwrap`/`expect`/`panic!`) in non-test code.

## Layering

1. **Format & Recurrence Layer (`davbay-ical`, `davbay-vcard`, `davbay-formats`)**
   - `davbay-ical`: RFC 5545 line folding/unfolding (75 octets), full nested component AST (`VCALENDAR`, `VEVENT`, `VTODO`, `VJOURNAL`, `VFREEBUSY`, `VALARM`, `VTIMEZONE`), `chrono-tz` timezone-aware RRULE expansion (with bounded iteration & occurrence caps against DoS), `EXDATE`/`RDATE`/`RECURRENCE-ID` overrides, time-range intersection, and `VFREEBUSY` interval merging.
   - `davbay-vcard`: vCard 3.0 & 4.0 parser/serializer preserving Apple/Thunderbird `item1.` property groups, plus full RFC 6352 `CardFilter` evaluation.
   - `davbay-formats`: Facade re-exporting `davbay-ical` and `davbay-vcard`.

2. **XML Protocol Layer (`davbay-xml`)**
   - Streaming `quick-xml` namespace-aware parser for `PROPFIND`, `PROPPATCH`, `MKCALENDAR`, extended `MKCOL`, and `REPORT` (`calendar-query`, `calendar-multiget`, `free-busy-query`, `addressbook-query`, `addressbook-multiget`, `sync-collection`).
   - Serializers for `207 Multi-Status` (with `DAV:`, CalDAV, CardDAV, CalendarServer `CS:getctag`, and Apple `A:calendar-color` namespaces) and RFC 6638 `<C:schedule-response>`.

3. **Storage Layer (`davbay-store`)**
   - `DavStore` async trait with two implementations:
     - `PgDavStore`: Production `sqlx::PgPool` backend with transactional ETag concurrency checks (`FOR UPDATE`), monotonic `sync_token` + `dav_sync_log` tombstones, `dav_acls`, and `dav_schedule_messages`.
     - `InMemoryDavStore` (`MemoryStore`): Thread-safe `tokio::sync::RwLock` backend for standalone dev mode and integration tests.

4. **HTTP/WebDAV Server Layer (`davbay-server`)**
   - `axum` router with `DefaultBodyLimit`, per-request `tokio::time::timeout`, and per-request `tracing::info_span!`.
   - Pluggable `DavAuthBackend` trait with Argon2id Basic Auth + Bearer token verification (`Argon2Authenticator` / `StaticAuthenticator`).
   - Full CalDAV, CardDAV, RFC 6578 Sync, RFC 3744 ACL enforcement, and RFC 6638 Scheduling (`/principals/{user}/inbox/` and `/outbox/`).

5. **Binary Layer (`davbay-cli`)**
   - Startup-validated TOML configuration, `PgDavStore` / `InMemoryDavStore` wiring, `hash-password` helper, and graceful `SIGINT`/`SIGTERM` shutdown.

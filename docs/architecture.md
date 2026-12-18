# davbay Architecture

`davbay` is structured as a modular Cargo workspace so each protocol layer can be tested in isolation and embedded directly into **Mailox** without spawning extra processes or containers.

## 1. Crate Dependency Graph

```text
            ┌──────────────┐
            │  davbay-cli  │  (standalone daemon & CLI)
            └──────┬───────┘
                   │
            ┌──────▼────────┐
            │ davbay-server │  (Axum HTTP/WebDAV router, auth, handlers)
            └──┬────┬────┬──┘
               │    │    │
   ┌───────────▼┐ ┌─▼────▼────────┐ ┌───────────────┐
   │ davbay-xml │ │ davbay-formats│ │  davbay-store │
   └────────────┘ └───────────────┘ └───────────────┘
   RFC 4918/4791/   RFC 5545 iCal     DavStore trait,
   6352/6578 XML    & RFC 6350 vCard  PostgreSQL SQL,
                                      MemoryStore
```

## 2. WebDAV / CalDAV / CardDAV Request Lifecycle

1. **Discovery (RFC 6764)**:
   - Clients probe `/.well-known/caldav` or `/.well-known/carddav`.
   - `davbay-server` responds with `301 Moved Permanently` -> `Location: /dav/`.
2. **Authentication**:
   - Every non-`OPTIONS` WebDAV request parses the `Authorization` header (HTTP Basic or Bearer) and delegates to the pluggable `Authenticator` trait.
   - Missing or invalid credentials return `401 Unauthorized` with `WWW-Authenticate: Basic realm="..."`.
3. **Principal & Home Set Discovery**:
   - `PROPFIND /dav/` returns `<D:current-user-principal><D:href>/dav/principals/{user}/</D:href></D:current-user-principal>`.
   - `PROPFIND /dav/principals/{user}/` returns `<C:calendar-home-set>` and `<CARD:addressbook-home-set>`.
   - `PROPFIND /dav/calendars/{user}/` (`Depth: 1`) lists the user's calendars with `CS:getctag`, `D:sync-token`, `A:calendar-color`, and `C:supported-calendar-component-set`.
4. **Object Mutation & Validation**:
   - `PUT /dav/calendars/{user}/{slug}/{file}.ics` validates the payload through `davbay_formats::ICalendar::parse`, extracts `UID`, `SUMMARY`, component kind, `DTSTART`, and `DTEND`, and atomically evaluates `If-None-Match: *` or `If-Match: "<etag>"`.
   - `PUT /dav/addressbooks/{user}/{slug}/{file}.vcf` validates via `davbay_formats::VCard::parse` (vCard 3.0 or 4.0) and enforces the same ETag concurrency rules.
5. **Querying & Incremental Sync**:
   - `REPORT calendar-query` filters events/todos by component type and RFC 4791 §9.9 time-range overlap.
   - `REPORT calendar-multiget` / `addressbook-multiget` fetches batches of requested `href`s in a single `207 Multi-Status` response.
   - `REPORT sync-collection` (RFC 6578) returns only objects changed since the client's `sync-token`, plus `404 Not Found` tombstones for deleted items, followed by the new `<D:sync-token>`.

## 3. ETag, CTag & Sync-Token Design

- **ETag**: Every stored object computes a strong quoted SHA-256 digest (`"32-hex-chars"`). `PUT` and `DELETE` honor `If-Match` and `If-None-Match: *` atomically inside `DavStore`, returning `412 Precondition Failed` on conflicts to prevent lost updates across devices.
- **Sync-Token**: Each collection maintains a monotonically increasing `BIGINT` `sync_token` (starting at `1`), serialized as `urn:davbay:sync:<N>`.
- **CTag**: Derived from `ctag-<collection-uuid>-<sync_token>`, allowing older clients that poll `CS:getctag` to detect changes without a full `Depth: 1` listing.
- **Tombstones**: Every `PUT` and `DELETE` appends a row to `sync_changes(collection_id, sync_token, href_name, deleted)`. When a client sends `REPORT sync-collection` with a prior token, `DavStore::changes_since` deduplicates by `href_name` and emits `404 Not Found` entries for deleted resources.

## 4. PostgreSQL Schema (`migrations/0001_initial.sql`)

- `principals`: User accounts (`id`, `username`, `display_name`, `email`).
- `collections`: Calendars and address books (`owner_id`, `kind`, `slug`, `display_name`, `description`, `color`, `supported_components`, `ctag`, `sync_token`).
- `dav_objects`: Raw `.ics`/`.vcf` payloads alongside indexed metadata (`uid`, `etag`, `component_kind`, `dtstart`, `dtend`) for fast time-range queries.
- `sync_changes`: Append-only RFC 6578 delta log indexed on `(collection_id, sync_token)`.
- `collection_acls`: Per-collection principal privilege grants (RFC 3744).

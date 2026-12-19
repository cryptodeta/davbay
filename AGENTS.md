# AGENTS.md — davbay

Guide for AI coding agents and contributors working on **davbay** (the Rust CalDAV & CardDAV server of the Mailox suite).

## 1. Role in the Mailox Suite

`davbay` is one of five standalone repositories in the Mailox mail server ecosystem:

- **[mailox](https://github.com/foisalislambd/mailox)** — Main suite, Admin API/UI, Webmail + Calendar/Contacts UI (connects to `davbay`), ACME/TLS, Watchdog.
- **[mxwire](https://github.com/foisalislambd/mxwire)** — Rust SMTP/LMTP MTA (used for outbound iMIP scheduling invitations).
- **[mxshield](https://github.com/foisalislambd/mxshield)** — Anti-spam, email auth, and attachment security engine.
- **[dovecrate](https://github.com/foisalislambd/dovecrate)** — IMAP4rev2, POP3, LMTP, Sieve/ManageSieve, JMAP, Tantivy FTS mail store.
- **[davbay](https://github.com/foisalislambd/davbay)** *(this repo)* — Memory-safe Rust CalDAV (RFC 4791) & CardDAV (RFC 6352) groupware server (replaces SOGo DAV).

## 2. Workspace Layout (7 Crates)

| Crate | Purpose |
| --- | --- |
| `crates/davbay-xml` | WebDAV/CalDAV/CardDAV XML parser & serializer with strict XXE/DTD rejection and nesting depth bounds. |
| `crates/davbay-ical` | iCalendar (RFC 5545) parser/serializer, `RRULE` recurrence expansion, `VFREEBUSY` computation, `calendar-query` filters. |
| `crates/davbay-vcard` | vCard 3.0 & 4.0 (RFC 2426/6350) parser/serializer (including Apple item groups), `addressbook-query` filters. |
| `crates/davbay-formats` | Shared format utilities, content-type negotiation, and validation helpers. |
| `crates/davbay-store` | `DavStore` trait, in-memory store, `PgDavStore` (PostgreSQL migrations `0001_initial.sql` + `0002_locks_auth_and_scheduling.sql`), sync-tokens, WebDAV locks, RFC 3744 ACLs. |
| `crates/davbay-server` | Axum WebDAV/CalDAV/CardDAV router, `.well-known` discovery (RFC 6764), COPY/MOVE/LOCK, RFC 6638 auto-scheduling + iMIP (RFC 6047), Argon2id Basic & Bearer auth (`StaticAuthenticator` & `PgAuthBackend`), `/health`, `/healthz`, `/metrics`. |
| `crates/davbay-cli` | `davbay` binary: `serve`, `principal create`, `migration`, `hash-password`. |

## 3. Non-Negotiable Engineering & Security Invariants

1. **Zero `unsafe` code:** `#![forbid(unsafe_code)]` is enforced workspace-wide.
2. **No panics on untrusted XML/iCal/vCard input:** Zero `unwrap()`, `expect()`, `panic!` in non-test code. Adversarial XML, malformed iCalendar, and malformed vCard inputs must return clean 4xx responses.
3. **Standalone buildability:** Never add sibling path dependencies (e.g., `../mailox`, `../dovecrate`).
4. **WebDAV/XML security:**
   - Reject XML DOCTYPE / entity expansion (XXE / billion-laughs) and bound XML nesting depth and `max_body_bytes`.
   - Enforce `If-Match` / `If-None-Match` ETag preconditions and WebDAV lock tokens atomically.
   - Enforce RFC 3744 principal & collection ACLs before reading, writing, copying, or moving objects.

## 4. Local Development & Quality Gate

Run all four checks before committing or opening a PR:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python3 tools/check.py --all
```

Live PostgreSQL integration test:

```bash
DATABASE_URL=postgres://davbay:davbay@127.0.0.1:5432/davbay_test \
  cargo test -p davbay-server --test postgres_live -- --ignored --nocapture
```

## 5. Release Process (`VERSION.md` Strict Semver Rule)

Releases are automated by `.github/workflows/release.yml` on push to `main`:

- **Source of truth:** Root `VERSION.md` contains a single strict `X.Y.Z` semver line (e.g. `0.1.0`) and **must match** `[workspace.package].version` in `Cargo.toml`.
- **Strict bump gate:** If `VERSION.md <= latest vX.Y.Z git tag`, CI skips cleanly without tagging or publishing.
- **Never create git tags manually.** Bump `VERSION.md` and `Cargo.toml` together when ready to release.
- **crates.io Trusted Publishing (OIDC):** `.github/workflows/release.yml` authenticates via `rust-lang/crates-io-auth-action@v1` (`id-token: write`) with no long-lived API token secret and publishes all workspace crates in topological order (`davbay-store` -> `davbay-xml` -> `davbay-ical` -> `davbay-vcard` -> `davbay-formats` -> `davbay-server` -> `davbay-cli`). Keep internal `[workspace.dependencies]` versions in sync with `VERSION.md`.

## 6. Porting & Progress Honesty Rules

1. **`FEATURES.tsv` is the single source of truth.** Never hand-edit `PROGRESS.md` — regenerate it with `python3 tools/progress.py`.
2. **Never mark a feature `done` without real Rust implementation AND passing test(s)** (keep `postgres_dav_store` honest until verified against live PostgreSQL).
3. **Never delete or shrink tests** to pass `tools/check.py --all`.
4. **Keep docs truthful:** Update `README.md`, `davbay.example.toml`, and `docs/OPERATIONS.md` whenever routes, env vars, or metrics change.

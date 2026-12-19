# davbay Operations Guide

Production deployment, configuration, observability, and troubleshooting guide for `davbay`.

## 1. Configuration & Environment Variables

`davbay` loads its TOML config via `--config /etc/davbay/davbay.toml` or `DAVBAY_CONFIG` (see [`davbay.example.toml`](../davbay.example.toml)).

### Key Configuration Sections

| Section | Purpose |
| --- | --- |
| `[server]` | `bind`, `base_path` (default `/dav`), `max_body_bytes` (default 10 MiB), `request_timeout_secs` (default 30) |
| `[logging]` | `filter` (e.g. `info,davbay_server=debug`), `format` (`pretty` or `json`) |
| `[storage]` | `backend` (`"memory"` or `"postgres"`), `database_url`, `max_connections` |
| `[auth]` | `realm`, optional `[auth.bearer_tokens]` |
| `[[principals]]` | Bootstrap principals (`username`, `display_name`, `email`, Argon2id `password`, `create_defaults`) |

### Environment Variables

| Variable | Description |
| --- | --- |
| `DAVBAY_CONFIG` | Path to `davbay.toml` configuration file. |
| `DAVBAY_BIND` | Override HTTP bind address (e.g. `0.0.0.0:8082`). |
| `RUST_LOG` | Tracing filter override. |
| `DATABASE_URL` | Used by `cargo test -p davbay-server --test postgres_live -- --ignored` for live PostgreSQL testing. |

## 2. Network Ports & Reverse Proxy

| Port | Exposure | Purpose |
| --- | --- | --- |
| `8082/tcp` | Behind HTTPS reverse proxy | WebDAV / CalDAV / CardDAV, `/.well-known/*`, `/health`, `/metrics` |

> **Reverse proxy note:** Forward `/.well-known/caldav`, `/.well-known/carddav`, and `/dav/` to `davbay:8082` while preserving `Host`, `Depth`, `If-Match`, `If-None-Match`, and `Authorization` headers. Do **not** expose `/metrics` publicly.

## 3. Health Checks & Prometheus Metrics

### Health Check

```bash
curl -fsS http://127.0.0.1:8082/health
```

### Prometheus Metrics (`GET /metrics`)

| Metric | Type | Description |
| --- | --- | --- |
| `davbay_http_requests_total` | counter | Total HTTP/WebDAV requests processed by method and status code |
| `davbay_active_locks` | gauge | Current number of active WebDAV locks |
| `davbay_calendar_items` | gauge | Calendar objects created since start |
| `davbay_addressbook_items` | gauge | Contact objects created since start |
| `davbay_scheduling_deliveries_total` | counter | Total RFC 6638 inbox and iMIP scheduling deliveries |
| `davbay_auth_failures_total` | counter | Total failed authentication attempts |

## 4. Deployment

### Docker

```bash
docker run -d --name davbay --restart unless-stopped \
  -p 127.0.0.1:8082:8082 \
  -v /etc/davbay/davbay.toml:/etc/davbay/davbay.toml:ro \
  -e DAVBAY_CONFIG=/etc/davbay/davbay.toml \
  ghcr.io/foisalislambd/davbay:latest
```

### systemd

```ini
[Unit]
Description=davbay CalDAV & CardDAV Server
After=network-online.target postgresql.service
Wants=network-online.target

[Service]
Type=simple
User=davbay
Group=davbay
Environment=DAVBAY_CONFIG=/etc/davbay/davbay.toml
ExecStart=/usr/local/bin/davbay serve --bind 127.0.0.1:8082
Restart=on-failure
RestartSec=5
NoNewPrivileges=true
ProtectSystem=strict

[Install]
WantedBy=multi-user.target
```

## 5. Troubleshooting

- **Apple Calendar / DAVx5 auto-discovery fails:** Verify your HTTPS reverse proxy routes `/.well-known/caldav` and `/.well-known/carddav` to `davbay` and passes `PROPFIND` / `REPORT` HTTP methods.
- **412 Precondition Failed on client sync:** Expected optimistic concurrency response when a client sends a stale `If-Match` ETag; the client will refetch via `sync-collection` or `multiget`.
- **PostgreSQL migrations:** Print SQL with `davbay migration` or let `PgDavStore::migrate()` apply `0001_initial.sql` and `0002_locks_auth_and_scheduling.sql` automatically on startup.

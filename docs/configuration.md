# davbay Configuration Reference

`davbay` is configured via a TOML file (see `davbay.example.toml`) passed with `--config <path>` or the `DAVBAY_CONFIG` environment variable.

## Sections

### `[server]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `bind` | string | `"127.0.0.1:8080"` | TCP address and port for the HTTP/WebDAV listener (overridable via `--bind` / `DAVBAY_BIND`) |
| `base_path` | string | `"/dav"` | Public WebDAV URL prefix used for `.well-known` redirects and `<D:href>` generation |
| `max_body_bytes` | integer | `10485760` | Maximum HTTP request body size in bytes (10 MiB default) |

### `[logging]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `filter` | string | `"info,davbay_server=debug"` | `tracing-subscriber` `EnvFilter` directive (overridable via `RUST_LOG`) |
| `format` | string | `"pretty"` | Log format: `"pretty"` for human-readable output or `"json"` for structured logs |

### `[storage]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `backend` | string | `"memory"` | Storage backend: `"memory"` (standalone/dev) or `"postgres"` (when wired with a PostgreSQL `DavStore`) |
| `database_url` | string | *none* | PostgreSQL connection URI |
| `max_connections` | integer | `16` | Connection pool limit for PostgreSQL |

### `[auth]`

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `realm` | string | `"davbay"` | Realm string sent in `WWW-Authenticate: Basic realm="..."` |
| `bearer_tokens` | map | `{}` | Static `token = "username"` map for Bearer authentication |

### `[[principals]]`

Repeatable array of bootstrap principals created at startup in standalone mode:

| Key | Type | Default | Description |
| --- | --- | --- | --- |
| `username` | string | *required* | Principal URL slug and Basic auth username |
| `display_name` | string | *required* | Human-readable display name |
| `email` | string | *required* | Email address exposed in `calendar-user-address-set` |
| `password` | string | *required* | Password for `StaticAuthenticator` |
| `create_defaults` | bool | `true` | Automatically create `default` calendar and `contacts` address book |

## CLI Commands

```bash
# Start server
davbay serve --config davbay.toml --bind 0.0.0.0:8080

# Validate/create a principal
davbay principal create --username alice --email alice@example.com --display-name "Alice"

# Output PostgreSQL initial migration SQL
davbay migration
```

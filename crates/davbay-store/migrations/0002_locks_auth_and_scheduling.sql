-- davbay Phase 3 migration: RFC 4918 WebDAV locks, PostgreSQL auth tokens/passwords, and RFC 6638 Schedule-Tag.

ALTER TABLE dav_principals
    ADD COLUMN IF NOT EXISTS password_hash TEXT;

ALTER TABLE dav_objects
    ADD COLUMN IF NOT EXISTS schedule_tag TEXT;

-- PostgreSQL-backed Bearer / app-password tokens (SHA-256 hashed).
CREATE TABLE IF NOT EXISTS dav_auth_tokens (
    id           UUID PRIMARY KEY,
    principal_id UUID NOT NULL REFERENCES dav_principals(id) ON DELETE CASCADE,
    token_hash   TEXT NOT NULL UNIQUE,
    label        TEXT NOT NULL DEFAULT '',
    scopes       TEXT[] NOT NULL DEFAULT ARRAY['dav'],
    expires_at   TIMESTAMPTZ,
    revoked_at   TIMESTAMPTZ,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_dav_auth_tokens_principal
    ON dav_auth_tokens (principal_id);

-- RFC 4918 WebDAV write locks (exclusive & shared).
CREATE TABLE IF NOT EXISTS dav_locks (
    token              TEXT PRIMARY KEY,
    resource_path      TEXT NOT NULL,
    owner_principal_id UUID NOT NULL REFERENCES dav_principals(id) ON DELETE CASCADE,
    owner_label        TEXT,
    scope              TEXT NOT NULL CHECK (scope IN ('exclusive', 'shared')),
    depth              TEXT NOT NULL DEFAULT '0',
    expires_at         TIMESTAMPTZ NOT NULL,
    created_at         TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_dav_locks_resource_path
    ON dav_locks (resource_path, expires_at);

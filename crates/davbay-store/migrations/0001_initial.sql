-- davbay initial PostgreSQL schema (CalDAV / CardDAV / WebDAV Sync)
-- Requires PostgreSQL 15+

CREATE TABLE IF NOT EXISTS principals (
    id           UUID PRIMARY KEY,
    username     TEXT NOT NULL UNIQUE,
    display_name TEXT NOT NULL,
    email        TEXT NOT NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS collections (
    id                   UUID PRIMARY KEY,
    owner_id             UUID NOT NULL REFERENCES principals(id) ON DELETE CASCADE,
    kind                 TEXT NOT NULL CHECK (kind IN ('calendar', 'addressbook')),
    slug                 TEXT NOT NULL,
    display_name         TEXT NOT NULL,
    description          TEXT,
    color                TEXT,
    supported_components TEXT[] NOT NULL DEFAULT ARRAY['VEVENT', 'VTODO'],
    ctag                 TEXT NOT NULL,
    sync_token           BIGINT NOT NULL DEFAULT 1,
    created_at           TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at           TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (owner_id, kind, slug)
);

CREATE INDEX IF NOT EXISTS idx_collections_owner_kind
    ON collections (owner_id, kind);

CREATE TABLE IF NOT EXISTS dav_objects (
    id             UUID PRIMARY KEY,
    collection_id  UUID NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    href_name      TEXT NOT NULL,
    uid            TEXT NOT NULL,
    content_type   TEXT NOT NULL,
    etag           TEXT NOT NULL,
    data           TEXT NOT NULL,
    summary        TEXT,
    component_kind TEXT,
    dtstart        TIMESTAMPTZ,
    dtend          TIMESTAMPTZ,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at     TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (collection_id, href_name)
);

CREATE INDEX IF NOT EXISTS idx_dav_objects_collection_uid
    ON dav_objects (collection_id, uid);

CREATE INDEX IF NOT EXISTS idx_dav_objects_time_range
    ON dav_objects (collection_id, component_kind, dtstart, dtend);

-- RFC 6578 sync-collection change log (stores both upserts and deletion tombstones).
CREATE TABLE IF NOT EXISTS sync_changes (
    id            BIGSERIAL PRIMARY KEY,
    collection_id UUID NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    sync_token    BIGINT NOT NULL,
    href_name     TEXT NOT NULL,
    deleted       BOOLEAN NOT NULL DEFAULT FALSE,
    changed_at    TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_sync_changes_collection_token
    ON sync_changes (collection_id, sync_token);

-- WebDAV ACL (RFC 3744) per-collection principal grants.
CREATE TABLE IF NOT EXISTS collection_acls (
    collection_id        UUID NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    grantee_principal_id UUID NOT NULL REFERENCES principals(id) ON DELETE CASCADE,
    privileges           TEXT[] NOT NULL,
    created_at           TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (collection_id, grantee_principal_id)
);

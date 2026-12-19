//! Storage abstraction (`DavStore`), PostgreSQL (`sqlx`) `PgDavStore`, migrations,
//! ETag/CTag/sync-token tracking, RFC 3744 ACLs, RFC 4918 locks, RFC 6638 scheduling storage, and `InMemoryDavStore`.

pub mod error;
pub mod memory;
pub mod models;
pub mod postgres;
pub mod trait_def;

pub use error::StoreError;
pub use memory::{InMemoryDavStore, MemoryStore};
pub use models::{
    compute_etag, compute_schedule_tag, format_sync_token, parse_sync_token, AclEntry,
    AclPrivilege, Collection, CollectionKind, CollectionPatch, DavLock, DavObject,
    DelegatedCollection, LockScope, NewCollection, NewLock, NewObject, NewPrincipal,
    NewScheduleMessage, Principal, PutCondition, PutOutcome, ScheduleBoxKind, ScheduleMessage,
    SyncChange,
};
pub use postgres::PgDavStore;
pub use trait_def::DavStore;

/// Embedded initial PostgreSQL schema migration (`migrations/0001_initial.sql`).
pub const INITIAL_MIGRATION_SQL: &str = include_str!("../../migrations/0001_initial.sql");

/// Embedded Phase 3 PostgreSQL migration (`migrations/0002_locks_auth_and_scheduling.sql`).
pub const SECOND_MIGRATION_SQL: &str =
    include_str!("../../migrations/0002_locks_auth_and_scheduling.sql");

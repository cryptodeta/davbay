//! Storage abstraction (`DavStore`), domain models, PostgreSQL schema migrations,
//! ETag/CTag/sync-token tracking, ACLs, and an in-memory reference implementation.

pub mod error;
pub mod memory;
pub mod models;
pub mod trait_def;

pub use error::StoreError;
pub use memory::MemoryStore;
pub use models::{
    compute_etag, format_sync_token, parse_sync_token, AclEntry, AclPrivilege, Collection,
    CollectionKind, CollectionPatch, DavObject, NewCollection, NewObject, NewPrincipal, Principal,
    PutCondition, PutOutcome, SyncChange,
};
pub use trait_def::DavStore;

/// Embedded initial PostgreSQL schema migration (`migrations/0001_initial.sql`).
pub const INITIAL_MIGRATION_SQL: &str = include_str!("../migrations/0001_initial.sql");

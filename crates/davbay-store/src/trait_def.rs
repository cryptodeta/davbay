use async_trait::async_trait;
use uuid::Uuid;

use crate::error::StoreError;
use crate::models::{
    AclEntry, AclPrivilege, Collection, CollectionKind, CollectionPatch, DavObject, NewCollection,
    NewObject, NewPrincipal, Principal, PutCondition, PutOutcome, SyncChange,
};

/// Async storage abstraction for `davbay`.
///
/// Implementations must enforce atomic ETag concurrency checks (`If-Match` / `If-None-Match`),
/// monotonic `sync_token` / `ctag` updates on every collection mutation, and RFC 6578 tombstones.
#[async_trait]
pub trait DavStore: Send + Sync {
    // -- Principals --

    async fn create_principal(&self, input: NewPrincipal) -> Result<Principal, StoreError>;
    async fn get_principal_by_username(&self, username: &str) -> Result<Principal, StoreError>;
    async fn get_principal_by_id(&self, id: Uuid) -> Result<Principal, StoreError>;
    async fn list_principals(&self) -> Result<Vec<Principal>, StoreError>;

    // -- Collections --

    async fn create_collection(&self, input: NewCollection) -> Result<Collection, StoreError>;
    async fn get_collection(
        &self,
        owner_id: Uuid,
        kind: CollectionKind,
        slug: &str,
    ) -> Result<Collection, StoreError>;
    async fn list_collections(
        &self,
        owner_id: Uuid,
        kind: CollectionKind,
    ) -> Result<Vec<Collection>, StoreError>;
    async fn update_collection(
        &self,
        collection_id: Uuid,
        patch: CollectionPatch,
    ) -> Result<Collection, StoreError>;
    async fn delete_collection(&self, collection_id: Uuid) -> Result<(), StoreError>;

    // -- Objects --

    async fn get_object(
        &self,
        collection_id: Uuid,
        href_name: &str,
    ) -> Result<DavObject, StoreError>;
    async fn list_objects(&self, collection_id: Uuid) -> Result<Vec<DavObject>, StoreError>;
    async fn put_object(
        &self,
        input: NewObject,
        condition: PutCondition,
    ) -> Result<PutOutcome, StoreError>;
    async fn delete_object(
        &self,
        collection_id: Uuid,
        href_name: &str,
        if_match: Option<&str>,
    ) -> Result<(), StoreError>;

    // -- Sync (RFC 6578) --

    /// Return `(current_sync_token, changes)` since `since_token`.
    /// When `since_token` is `None`, returns all currently live objects in the collection.
    async fn changes_since(
        &self,
        collection_id: Uuid,
        since_token: Option<u64>,
    ) -> Result<(u64, Vec<SyncChange>), StoreError>;

    // -- ACLs (RFC 3744) --

    async fn set_acl(&self, entry: AclEntry) -> Result<(), StoreError>;
    async fn get_acls(&self, collection_id: Uuid) -> Result<Vec<AclEntry>, StoreError>;
    async fn check_privilege(
        &self,
        collection_id: Uuid,
        principal_id: Uuid,
        privilege: AclPrivilege,
    ) -> Result<bool, StoreError>;
}

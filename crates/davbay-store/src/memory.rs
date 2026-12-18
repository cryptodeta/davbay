use std::collections::HashMap;

use async_trait::async_trait;
use chrono::Utc;
use tokio::sync::RwLock;
use uuid::Uuid;

use crate::error::StoreError;
use crate::models::{
    compute_etag, AclEntry, AclPrivilege, Collection, CollectionKind, CollectionPatch, DavObject,
    NewCollection, NewObject, NewPrincipal, Principal, PutCondition, PutOutcome, SyncChange,
};
use crate::trait_def::DavStore;

#[derive(Debug, Clone)]
struct SyncLogEntry {
    sync_token: u64,
    href_name: String,
    deleted: bool,
}

#[derive(Debug, Default)]
struct Inner {
    principals: HashMap<Uuid, Principal>,
    principals_by_username: HashMap<String, Uuid>,
    collections: HashMap<Uuid, Collection>,
    objects: HashMap<(Uuid, String), DavObject>,
    sync_log: HashMap<Uuid, Vec<SyncLogEntry>>,
    acls: HashMap<(Uuid, Uuid), Vec<AclPrivilege>>,
}

/// Thread-safe in-memory implementation of `DavStore` suitable for tests and standalone dev mode.
#[derive(Debug, Default)]
pub struct MemoryStore {
    inner: RwLock<Inner>,
}

impl MemoryStore {
    /// Create a new empty `MemoryStore`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Convenience helper: create a principal along with default `default` calendar and
    /// `contacts` address book collections.
    pub async fn provision_principal_with_defaults(
        &self,
        username: impl Into<String>,
        display_name: impl Into<String>,
        email: impl Into<String>,
    ) -> Result<Principal, StoreError> {
        let principal = self
            .create_principal(NewPrincipal {
                username: username.into(),
                display_name: display_name.into(),
                email: email.into(),
            })
            .await?;

        self.create_collection(NewCollection {
            owner_id: principal.id,
            kind: CollectionKind::Calendar,
            slug: "default".into(),
            display_name: "Personal".into(),
            description: Some("Default personal calendar".into()),
            color: Some("#0E61B9FF".into()),
            supported_components: vec!["VEVENT".into(), "VTODO".into()],
        })
        .await?;

        self.create_collection(NewCollection {
            owner_id: principal.id,
            kind: CollectionKind::Addressbook,
            slug: "contacts".into(),
            display_name: "Contacts".into(),
            description: Some("Default address book".into()),
            color: None,
            supported_components: Vec::new(),
        })
        .await?;

        Ok(principal)
    }
}

fn validate_segment(val: &str, field: &str) -> Result<(), StoreError> {
    if val.is_empty() || val.contains('/') || val.contains("..") || val.contains('\0') {
        return Err(StoreError::InvalidInput(format!("invalid {field}: {val}")));
    }
    Ok(())
}

fn bump_collection(col: &mut Collection) -> u64 {
    col.sync_token += 1;
    col.updated_at = Utc::now();
    col.ctag = format!("ctag-{}-{}", col.id.simple(), col.sync_token);
    col.sync_token
}

fn etag_matches(expected: &str, actual: &str) -> bool {
    fn norm(s: &str) -> &str {
        s.trim()
            .strip_prefix("W/")
            .unwrap_or(s.trim())
            .trim_matches('"')
    }
    expected.trim() == "*" || norm(expected) == norm(actual)
}

#[async_trait]
impl DavStore for MemoryStore {
    async fn create_principal(&self, input: NewPrincipal) -> Result<Principal, StoreError> {
        validate_segment(&input.username, "username")?;
        let mut inner = self.inner.write().await;
        if inner.principals_by_username.contains_key(&input.username) {
            return Err(StoreError::AlreadyExists);
        }
        let principal = Principal {
            id: Uuid::new_v4(),
            username: input.username.clone(),
            display_name: input.display_name,
            email: input.email,
            created_at: Utc::now(),
        };
        inner
            .principals_by_username
            .insert(input.username, principal.id);
        inner.principals.insert(principal.id, principal.clone());
        Ok(principal)
    }

    async fn get_principal_by_username(&self, username: &str) -> Result<Principal, StoreError> {
        let inner = self.inner.read().await;
        let id = inner
            .principals_by_username
            .get(username)
            .ok_or(StoreError::NotFound)?;
        inner
            .principals
            .get(id)
            .cloned()
            .ok_or(StoreError::NotFound)
    }

    async fn get_principal_by_id(&self, id: Uuid) -> Result<Principal, StoreError> {
        let inner = self.inner.read().await;
        inner
            .principals
            .get(&id)
            .cloned()
            .ok_or(StoreError::NotFound)
    }

    async fn list_principals(&self) -> Result<Vec<Principal>, StoreError> {
        let inner = self.inner.read().await;
        let mut list: Vec<Principal> = inner.principals.values().cloned().collect();
        list.sort_by(|a, b| a.username.cmp(&b.username));
        Ok(list)
    }

    async fn create_collection(&self, input: NewCollection) -> Result<Collection, StoreError> {
        validate_segment(&input.slug, "slug")?;
        let mut inner = self.inner.write().await;
        if !inner.principals.contains_key(&input.owner_id) {
            return Err(StoreError::NotFound);
        }
        let duplicate = inner
            .collections
            .values()
            .any(|c| c.owner_id == input.owner_id && c.kind == input.kind && c.slug == input.slug);
        if duplicate {
            return Err(StoreError::AlreadyExists);
        }
        let id = Uuid::new_v4();
        let now = Utc::now();
        let supported_components =
            if input.kind == CollectionKind::Calendar && input.supported_components.is_empty() {
                vec!["VEVENT".into(), "VTODO".into()]
            } else {
                input.supported_components
            };
        let col = Collection {
            id,
            owner_id: input.owner_id,
            kind: input.kind,
            slug: input.slug,
            display_name: input.display_name,
            description: input.description,
            color: input.color,
            supported_components,
            ctag: format!("ctag-{}-1", id.simple()),
            sync_token: 1,
            created_at: now,
            updated_at: now,
        };
        inner.collections.insert(id, col.clone());
        Ok(col)
    }

    async fn get_collection(
        &self,
        owner_id: Uuid,
        kind: CollectionKind,
        slug: &str,
    ) -> Result<Collection, StoreError> {
        let inner = self.inner.read().await;
        inner
            .collections
            .values()
            .find(|c| c.owner_id == owner_id && c.kind == kind && c.slug == slug)
            .cloned()
            .ok_or(StoreError::NotFound)
    }

    async fn list_collections(
        &self,
        owner_id: Uuid,
        kind: CollectionKind,
    ) -> Result<Vec<Collection>, StoreError> {
        let inner = self.inner.read().await;
        let mut cols: Vec<Collection> = inner
            .collections
            .values()
            .filter(|c| c.owner_id == owner_id && c.kind == kind)
            .cloned()
            .collect();
        cols.sort_by(|a, b| a.slug.cmp(&b.slug));
        Ok(cols)
    }

    async fn update_collection(
        &self,
        collection_id: Uuid,
        patch: CollectionPatch,
    ) -> Result<Collection, StoreError> {
        let mut inner = self.inner.write().await;
        let col = inner
            .collections
            .get_mut(&collection_id)
            .ok_or(StoreError::NotFound)?;
        if let Some(name) = patch.display_name {
            col.display_name = name;
        }
        if let Some(desc) = patch.description {
            col.description = desc;
        }
        if let Some(color) = patch.color {
            col.color = color;
        }
        bump_collection(col);
        Ok(col.clone())
    }

    async fn delete_collection(&self, collection_id: Uuid) -> Result<(), StoreError> {
        let mut inner = self.inner.write().await;
        if inner.collections.remove(&collection_id).is_none() {
            return Err(StoreError::NotFound);
        }
        inner.objects.retain(|(cid, _), _| *cid != collection_id);
        inner.sync_log.remove(&collection_id);
        inner.acls.retain(|(cid, _), _| *cid != collection_id);
        Ok(())
    }

    async fn get_object(
        &self,
        collection_id: Uuid,
        href_name: &str,
    ) -> Result<DavObject, StoreError> {
        let inner = self.inner.read().await;
        inner
            .objects
            .get(&(collection_id, href_name.to_owned()))
            .cloned()
            .ok_or(StoreError::NotFound)
    }

    async fn list_objects(&self, collection_id: Uuid) -> Result<Vec<DavObject>, StoreError> {
        let inner = self.inner.read().await;
        if !inner.collections.contains_key(&collection_id) {
            return Err(StoreError::NotFound);
        }
        let mut objs: Vec<DavObject> = inner
            .objects
            .iter()
            .filter(|((cid, _), _)| *cid == collection_id)
            .map(|(_, v)| v.clone())
            .collect();
        objs.sort_by(|a, b| a.href_name.cmp(&b.href_name));
        Ok(objs)
    }

    async fn put_object(
        &self,
        input: NewObject,
        condition: PutCondition,
    ) -> Result<PutOutcome, StoreError> {
        validate_segment(&input.href_name, "href_name")?;
        let mut inner = self.inner.write().await;
        if !inner.collections.contains_key(&input.collection_id) {
            return Err(StoreError::NotFound);
        }

        let key = (input.collection_id, input.href_name.clone());
        let existing = inner.objects.get(&key).cloned();

        match &condition {
            PutCondition::None => {}
            PutCondition::IfNoneMatchAny => {
                if existing.is_some() {
                    return Err(StoreError::PreconditionFailed);
                }
            }
            PutCondition::IfMatch(expected) => match &existing {
                Some(obj) if etag_matches(expected, &obj.etag) => {}
                _ => return Err(StoreError::PreconditionFailed),
            },
        }

        let now = Utc::now();
        let etag = compute_etag(&input.data);
        let obj = DavObject {
            id: existing.as_ref().map_or_else(Uuid::new_v4, |o| o.id),
            collection_id: input.collection_id,
            href_name: input.href_name.clone(),
            uid: input.uid,
            content_type: input.content_type,
            etag,
            data: input.data,
            summary: input.summary,
            component_kind: input.component_kind,
            dtstart: input.dtstart,
            dtend: input.dtend,
            created_at: existing.as_ref().map_or(now, |o| o.created_at),
            updated_at: now,
        };

        inner.objects.insert(key, obj.clone());
        let new_token = {
            let col = inner
                .collections
                .get_mut(&input.collection_id)
                .expect("checked exists");
            bump_collection(col)
        };
        inner
            .sync_log
            .entry(input.collection_id)
            .or_default()
            .push(SyncLogEntry {
                sync_token: new_token,
                href_name: input.href_name,
                deleted: false,
            });

        if existing.is_some() {
            Ok(PutOutcome::Updated(obj))
        } else {
            Ok(PutOutcome::Created(obj))
        }
    }

    async fn delete_object(
        &self,
        collection_id: Uuid,
        href_name: &str,
        if_match: Option<&str>,
    ) -> Result<(), StoreError> {
        let mut inner = self.inner.write().await;
        let key = (collection_id, href_name.to_owned());
        let existing = inner.objects.get(&key).ok_or(StoreError::NotFound)?;

        if let Some(expected) = if_match {
            if !etag_matches(expected, &existing.etag) {
                return Err(StoreError::PreconditionFailed);
            }
        }

        inner.objects.remove(&key);
        let new_token = {
            let col = inner
                .collections
                .get_mut(&collection_id)
                .ok_or(StoreError::NotFound)?;
            bump_collection(col)
        };
        inner
            .sync_log
            .entry(collection_id)
            .or_default()
            .push(SyncLogEntry {
                sync_token: new_token,
                href_name: href_name.to_owned(),
                deleted: true,
            });
        Ok(())
    }

    async fn changes_since(
        &self,
        collection_id: Uuid,
        since_token: Option<u64>,
    ) -> Result<(u64, Vec<SyncChange>), StoreError> {
        let inner = self.inner.read().await;
        let col = inner
            .collections
            .get(&collection_id)
            .ok_or(StoreError::NotFound)?;
        let current = col.sync_token;

        let Some(since) = since_token else {
            // Initial full sync: return all live objects.
            let mut changes: Vec<SyncChange> = inner
                .objects
                .iter()
                .filter(|((cid, _), _)| *cid == collection_id)
                .map(|((_, href), obj)| SyncChange {
                    sync_token: current,
                    href_name: href.clone(),
                    deleted: false,
                    object: Some(obj.clone()),
                })
                .collect();
            changes.sort_by(|a, b| a.href_name.cmp(&b.href_name));
            return Ok((current, changes));
        };

        if since > current {
            return Err(StoreError::InvalidSyncToken);
        }
        if since == current {
            return Ok((current, Vec::new()));
        }

        // Deduplicate by href_name, keeping the latest event after `since`.
        let mut latest_by_href: HashMap<String, SyncLogEntry> = HashMap::new();
        if let Some(entries) = inner.sync_log.get(&collection_id) {
            for entry in entries.iter().filter(|e| e.sync_token > since) {
                latest_by_href.insert(entry.href_name.clone(), entry.clone());
            }
        }

        let mut changes: Vec<SyncChange> = latest_by_href
            .into_values()
            .map(|entry| {
                let obj = if entry.deleted {
                    None
                } else {
                    inner
                        .objects
                        .get(&(collection_id, entry.href_name.clone()))
                        .cloned()
                };
                SyncChange {
                    sync_token: entry.sync_token,
                    href_name: entry.href_name,
                    deleted: entry.deleted || obj.is_none(),
                    object: obj,
                }
            })
            .collect();
        changes.sort_by(|a, b| a.href_name.cmp(&b.href_name));
        Ok((current, changes))
    }

    async fn set_acl(&self, entry: AclEntry) -> Result<(), StoreError> {
        let mut inner = self.inner.write().await;
        if !inner.collections.contains_key(&entry.collection_id)
            || !inner.principals.contains_key(&entry.grantee_principal_id)
        {
            return Err(StoreError::NotFound);
        }
        inner.acls.insert(
            (entry.collection_id, entry.grantee_principal_id),
            entry.privileges,
        );
        Ok(())
    }

    async fn get_acls(&self, collection_id: Uuid) -> Result<Vec<AclEntry>, StoreError> {
        let inner = self.inner.read().await;
        if !inner.collections.contains_key(&collection_id) {
            return Err(StoreError::NotFound);
        }
        let entries = inner
            .acls
            .iter()
            .filter(|((cid, _), _)| *cid == collection_id)
            .map(|((_, grantee), privs)| AclEntry {
                collection_id,
                grantee_principal_id: *grantee,
                privileges: privs.clone(),
            })
            .collect();
        Ok(entries)
    }

    async fn check_privilege(
        &self,
        collection_id: Uuid,
        principal_id: Uuid,
        privilege: AclPrivilege,
    ) -> Result<bool, StoreError> {
        let inner = self.inner.read().await;
        let col = inner
            .collections
            .get(&collection_id)
            .ok_or(StoreError::NotFound)?;
        if col.owner_id == principal_id {
            return Ok(true);
        }
        let Some(privs) = inner.acls.get(&(collection_id, principal_id)) else {
            return Ok(false);
        };
        Ok(privs.contains(&AclPrivilege::All)
            || privs.contains(&privilege)
            || (matches!(
                privilege,
                AclPrivilege::WriteProperties | AclPrivilege::WriteContent
            ) && privs.contains(&AclPrivilege::Write)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::INITIAL_MIGRATION_SQL;

    #[tokio::test]
    async fn etag_concurrency_and_sync_tombstones() {
        let store = MemoryStore::new();
        let alice = store
            .provision_principal_with_defaults("alice", "Alice", "alice@example.com")
            .await
            .unwrap();
        let cal = store
            .get_collection(alice.id, CollectionKind::Calendar, "default")
            .await
            .unwrap();

        let (t0, initial) = store.changes_since(cal.id, None).await.unwrap();
        assert_eq!(t0, 1);
        assert!(initial.is_empty());

        let created = store
            .put_object(
                NewObject {
                    collection_id: cal.id,
                    href_name: "ev1.ics".into(),
                    uid: "ev1".into(),
                    content_type: "text/calendar; charset=utf-8".into(),
                    data: "BEGIN:VCALENDAR
END:VCALENDAR"
                        .into(),
                    summary: Some("Standup".into()),
                    component_kind: Some("VEVENT".into()),
                    dtstart: None,
                    dtend: None,
                },
                PutCondition::IfNoneMatchAny,
            )
            .await
            .unwrap();
        let etag1 = created.object().etag.clone();

        // Duplicate If-None-Match: * must fail with PreconditionFailed.
        let dup = store
            .put_object(
                NewObject {
                    collection_id: cal.id,
                    href_name: "ev1.ics".into(),
                    uid: "ev1".into(),
                    content_type: "text/calendar; charset=utf-8".into(),
                    data: "updated".into(),
                    summary: None,
                    component_kind: None,
                    dtstart: None,
                    dtend: None,
                },
                PutCondition::IfNoneMatchAny,
            )
            .await;
        assert_eq!(dup.unwrap_err(), StoreError::PreconditionFailed);

        // Stale If-Match must fail.
        let stale = store
            .delete_object(cal.id, "ev1.ics", Some(r#""wrong-etag""#))
            .await;
        assert_eq!(stale.unwrap_err(), StoreError::PreconditionFailed);

        let (t1, delta1) = store.changes_since(cal.id, Some(t0)).await.unwrap();
        assert_eq!(t1, 2);
        assert_eq!(delta1.len(), 1);
        assert!(!delta1[0].deleted);

        // Matching If-Match delete succeeds and records tombstone.
        store
            .delete_object(cal.id, "ev1.ics", Some(&etag1))
            .await
            .unwrap();
        let (t2, delta2) = store.changes_since(cal.id, Some(t1)).await.unwrap();
        assert_eq!(t2, 3);
        assert_eq!(delta2.len(), 1);
        assert!(delta2[0].deleted);
        assert!(delta2[0].object.is_none());
    }

    #[tokio::test]
    async fn acl_owner_and_shared_privileges() {
        let store = MemoryStore::new();
        let alice = store
            .provision_principal_with_defaults("alice", "Alice", "alice@example.com")
            .await
            .unwrap();
        let bob = store
            .create_principal(NewPrincipal {
                username: "bob".into(),
                display_name: "Bob".into(),
                email: "bob@example.com".into(),
            })
            .await
            .unwrap();
        let cal = store
            .get_collection(alice.id, CollectionKind::Calendar, "default")
            .await
            .unwrap();

        assert!(store
            .check_privilege(cal.id, alice.id, AclPrivilege::All)
            .await
            .unwrap());
        assert!(!store
            .check_privilege(cal.id, bob.id, AclPrivilege::Read)
            .await
            .unwrap());

        store
            .set_acl(AclEntry {
                collection_id: cal.id,
                grantee_principal_id: bob.id,
                privileges: vec![AclPrivilege::Read],
            })
            .await
            .unwrap();

        assert!(store
            .check_privilege(cal.id, bob.id, AclPrivilege::Read)
            .await
            .unwrap());
        assert!(!store
            .check_privilege(cal.id, bob.id, AclPrivilege::Write)
            .await
            .unwrap());
    }

    #[test]
    fn initial_migration_sql_contains_core_tables() {
        assert!(INITIAL_MIGRATION_SQL.contains("CREATE TABLE IF NOT EXISTS principals"));
        assert!(INITIAL_MIGRATION_SQL.contains("CREATE TABLE IF NOT EXISTS collections"));
        assert!(INITIAL_MIGRATION_SQL.contains("CREATE TABLE IF NOT EXISTS dav_objects"));
        assert!(INITIAL_MIGRATION_SQL.contains("CREATE TABLE IF NOT EXISTS sync_changes"));
        assert!(INITIAL_MIGRATION_SQL.contains("CREATE TABLE IF NOT EXISTS collection_acls"));
    }
}

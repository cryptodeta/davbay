use std::collections::HashMap;

use async_trait::async_trait;
use chrono::Utc;
use tokio::sync::RwLock;
use uuid::Uuid;

use crate::error::StoreError;
use crate::models::{
    compute_etag, AclEntry, AclPrivilege, Collection, CollectionKind, CollectionPatch, DavObject,
    NewCollection, NewObject, NewPrincipal, NewScheduleMessage, Principal, PutCondition,
    PutOutcome, ScheduleBoxKind, ScheduleMessage, SyncChange,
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
    schedule_messages: HashMap<Uuid, ScheduleMessage>,
}

/// Thread-safe in-memory implementation of `DavStore` suitable for tests and standalone dev mode.
#[derive(Debug, Default)]
pub struct MemoryStore {
    inner: RwLock<Inner>,
}

/// Alias matching the naming convention alongside `PgDavStore`.
pub type InMemoryDavStore = MemoryStore;

impl MemoryStore {
    /// Create a new empty `MemoryStore`.
    pub fn new() -> Self {
        Self::default()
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
        s.trim().trim_start_matches("W/").trim_matches('"')
    }
    let exp = expected.trim();
    if exp == "*" {
        return true;
    }
    exp.split(',').any(|part| norm(part) == norm(actual))
}

#[async_trait]
impl DavStore for MemoryStore {
    async fn create_principal(&self, input: NewPrincipal) -> Result<Principal, StoreError> {
        validate_segment(&input.username, "username")?;
        let mut guard = self.inner.write().await;
        if guard.principals_by_username.contains_key(&input.username) {
            return Err(StoreError::AlreadyExists);
        }
        let p = Principal {
            id: Uuid::new_v4(),
            username: input.username.clone(),
            display_name: input.display_name,
            email: input.email,
            created_at: Utc::now(),
        };
        guard.principals_by_username.insert(input.username, p.id);
        guard.principals.insert(p.id, p.clone());
        Ok(p)
    }

    async fn get_principal_by_username(&self, username: &str) -> Result<Principal, StoreError> {
        let guard = self.inner.read().await;
        let id = guard
            .principals_by_username
            .get(username)
            .ok_or(StoreError::NotFound)?;
        guard
            .principals
            .get(id)
            .cloned()
            .ok_or(StoreError::NotFound)
    }

    async fn get_principal_by_email(&self, email: &str) -> Result<Principal, StoreError> {
        let guard = self.inner.read().await;
        guard
            .principals
            .values()
            .find(|p| p.email.eq_ignore_ascii_case(email))
            .cloned()
            .ok_or(StoreError::NotFound)
    }

    async fn get_principal_by_id(&self, id: Uuid) -> Result<Principal, StoreError> {
        let guard = self.inner.read().await;
        guard
            .principals
            .get(&id)
            .cloned()
            .ok_or(StoreError::NotFound)
    }

    async fn list_principals(&self) -> Result<Vec<Principal>, StoreError> {
        let guard = self.inner.read().await;
        let mut list: Vec<Principal> = guard.principals.values().cloned().collect();
        list.sort_by(|a, b| a.username.cmp(&b.username));
        Ok(list)
    }

    async fn create_collection(&self, input: NewCollection) -> Result<Collection, StoreError> {
        validate_segment(&input.slug, "slug")?;
        let mut guard = self.inner.write().await;
        if !guard.principals.contains_key(&input.owner_id) {
            return Err(StoreError::NotFound);
        }
        let dup = guard
            .collections
            .values()
            .any(|c| c.owner_id == input.owner_id && c.kind == input.kind && c.slug == input.slug);
        if dup {
            return Err(StoreError::AlreadyExists);
        }

        let now = Utc::now();
        let id = Uuid::new_v4();
        let col = Collection {
            id,
            owner_id: input.owner_id,
            kind: input.kind,
            slug: input.slug,
            display_name: input.display_name,
            description: input.description,
            color: input.color,
            supported_components: input.supported_components,
            ctag: format!("ctag-{}-1", id.simple()),
            sync_token: 1,
            created_at: now,
            updated_at: now,
        };
        guard.collections.insert(id, col.clone());
        guard.sync_log.insert(id, Vec::new());
        Ok(col)
    }

    async fn get_collection(
        &self,
        owner_id: Uuid,
        kind: CollectionKind,
        slug: &str,
    ) -> Result<Collection, StoreError> {
        let guard = self.inner.read().await;
        guard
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
        let guard = self.inner.read().await;
        let mut list: Vec<Collection> = guard
            .collections
            .values()
            .filter(|c| c.owner_id == owner_id && c.kind == kind)
            .cloned()
            .collect();
        list.sort_by(|a, b| a.slug.cmp(&b.slug));
        Ok(list)
    }

    async fn update_collection(
        &self,
        collection_id: Uuid,
        patch: CollectionPatch,
    ) -> Result<Collection, StoreError> {
        let mut guard = self.inner.write().await;
        let col = guard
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
        let mut guard = self.inner.write().await;
        if guard.collections.remove(&collection_id).is_none() {
            return Err(StoreError::NotFound);
        }
        guard.objects.retain(|(cid, _), _| *cid != collection_id);
        guard.sync_log.remove(&collection_id);
        guard.acls.retain(|(cid, _), _| *cid != collection_id);
        Ok(())
    }

    async fn get_object(
        &self,
        collection_id: Uuid,
        href_name: &str,
    ) -> Result<DavObject, StoreError> {
        let guard = self.inner.read().await;
        guard
            .objects
            .get(&(collection_id, href_name.to_owned()))
            .cloned()
            .ok_or(StoreError::NotFound)
    }

    async fn list_objects(&self, collection_id: Uuid) -> Result<Vec<DavObject>, StoreError> {
        let guard = self.inner.read().await;
        if !guard.collections.contains_key(&collection_id) {
            return Err(StoreError::NotFound);
        }
        let mut list: Vec<DavObject> = guard
            .objects
            .iter()
            .filter(|((cid, _), _)| *cid == collection_id)
            .map(|(_, o)| o.clone())
            .collect();
        list.sort_by(|a, b| a.href_name.cmp(&b.href_name));
        Ok(list)
    }

    async fn put_object(
        &self,
        input: NewObject,
        condition: PutCondition,
    ) -> Result<PutOutcome, StoreError> {
        validate_segment(&input.href_name, "href_name")?;
        let mut guard = self.inner.write().await;
        if !guard.collections.contains_key(&input.collection_id) {
            return Err(StoreError::NotFound);
        }

        let key = (input.collection_id, input.href_name.clone());
        let existing = guard.objects.get(&key).cloned();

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
        let is_update = existing.is_some();
        let obj = DavObject {
            id: existing.as_ref().map_or_else(Uuid::new_v4, |e| e.id),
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
            created_at: existing.as_ref().map_or(now, |e| e.created_at),
            updated_at: now,
        };

        guard.objects.insert(key, obj.clone());
        let col = guard
            .collections
            .get_mut(&input.collection_id)
            .ok_or(StoreError::NotFound)?;
        let rev = bump_collection(col);
        guard
            .sync_log
            .entry(input.collection_id)
            .or_default()
            .push(SyncLogEntry {
                sync_token: rev,
                href_name: input.href_name,
                deleted: false,
            });

        if is_update {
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
        let mut guard = self.inner.write().await;
        let key = (collection_id, href_name.to_owned());
        let existing = guard.objects.get(&key).ok_or(StoreError::NotFound)?;

        if let Some(expected) = if_match {
            if !etag_matches(expected, &existing.etag) {
                return Err(StoreError::PreconditionFailed);
            }
        }

        guard.objects.remove(&key);
        let col = guard
            .collections
            .get_mut(&collection_id)
            .ok_or(StoreError::NotFound)?;
        let rev = bump_collection(col);
        guard
            .sync_log
            .entry(collection_id)
            .or_default()
            .push(SyncLogEntry {
                sync_token: rev,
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
        let guard = self.inner.read().await;
        let col = guard
            .collections
            .get(&collection_id)
            .ok_or(StoreError::NotFound)?;
        let current = col.sync_token;

        match since_token {
            None => {
                let mut changes: Vec<SyncChange> = guard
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
                Ok((current, changes))
            }
            Some(since) => {
                if since > current {
                    return Err(StoreError::InvalidSyncToken);
                }
                if since == current {
                    return Ok((current, Vec::new()));
                }

                let mut latest: HashMap<String, SyncLogEntry> = HashMap::new();
                if let Some(entries) = guard.sync_log.get(&collection_id) {
                    for entry in entries {
                        if entry.sync_token > since {
                            latest.insert(entry.href_name.clone(), entry.clone());
                        }
                    }
                }

                let mut changes: Vec<SyncChange> = latest
                    .into_values()
                    .map(|entry| {
                        let obj = if entry.deleted {
                            None
                        } else {
                            guard
                                .objects
                                .get(&(collection_id, entry.href_name.clone()))
                                .cloned()
                        };
                        SyncChange {
                            sync_token: entry.sync_token,
                            href_name: entry.href_name,
                            deleted: entry.deleted,
                            object: obj,
                        }
                    })
                    .collect();
                changes.sort_by(|a, b| a.href_name.cmp(&b.href_name));
                Ok((current, changes))
            }
        }
    }

    async fn set_acl(&self, entry: AclEntry) -> Result<(), StoreError> {
        let mut guard = self.inner.write().await;
        if !guard.collections.contains_key(&entry.collection_id)
            || !guard.principals.contains_key(&entry.grantee_principal_id)
        {
            return Err(StoreError::NotFound);
        }
        if entry.privileges.is_empty() {
            guard
                .acls
                .remove(&(entry.collection_id, entry.grantee_principal_id));
        } else {
            guard.acls.insert(
                (entry.collection_id, entry.grantee_principal_id),
                entry.privileges,
            );
        }
        Ok(())
    }

    async fn get_acls(&self, collection_id: Uuid) -> Result<Vec<AclEntry>, StoreError> {
        let guard = self.inner.read().await;
        if !guard.collections.contains_key(&collection_id) {
            return Err(StoreError::NotFound);
        }
        Ok(guard
            .acls
            .iter()
            .filter(|((cid, _), _)| *cid == collection_id)
            .map(|((_, grantee), privs)| AclEntry {
                collection_id,
                grantee_principal_id: *grantee,
                privileges: privs.clone(),
            })
            .collect())
    }

    async fn check_privilege(
        &self,
        collection_id: Uuid,
        principal_id: Uuid,
        privilege: AclPrivilege,
    ) -> Result<bool, StoreError> {
        let guard = self.inner.read().await;
        let col = guard
            .collections
            .get(&collection_id)
            .ok_or(StoreError::NotFound)?;

        if col.owner_id == principal_id {
            return Ok(true);
        }

        let Some(granted) = guard.acls.get(&(collection_id, principal_id)) else {
            return Ok(false);
        };

        Ok(AclPrivilege::satisfies(granted, privilege))
    }

    async fn create_schedule_message(
        &self,
        msg: NewScheduleMessage,
    ) -> Result<ScheduleMessage, StoreError> {
        let mut guard = self.inner.write().await;
        if !guard.principals.contains_key(&msg.principal_id) {
            return Err(StoreError::NotFound);
        }
        let etag = compute_etag(&msg.data);
        let stored = ScheduleMessage {
            id: Uuid::new_v4(),
            principal_id: msg.principal_id,
            box_kind: msg.box_kind,
            sender: msg.sender,
            recipient: msg.recipient,
            method: msg.method,
            uid: msg.uid,
            etag,
            data: msg.data,
            created_at: Utc::now(),
        };
        guard.schedule_messages.insert(stored.id, stored.clone());
        Ok(stored)
    }

    async fn list_schedule_messages(
        &self,
        principal_id: Uuid,
        box_kind: ScheduleBoxKind,
    ) -> Result<Vec<ScheduleMessage>, StoreError> {
        let guard = self.inner.read().await;
        let mut list: Vec<ScheduleMessage> = guard
            .schedule_messages
            .values()
            .filter(|m| m.principal_id == principal_id && m.box_kind == box_kind)
            .cloned()
            .collect();
        list.sort_by_key(|m| m.created_at);
        Ok(list)
    }

    async fn get_schedule_message(
        &self,
        principal_id: Uuid,
        box_kind: ScheduleBoxKind,
        id: Uuid,
    ) -> Result<ScheduleMessage, StoreError> {
        let guard = self.inner.read().await;
        guard
            .schedule_messages
            .get(&id)
            .filter(|m| m.principal_id == principal_id && m.box_kind == box_kind)
            .cloned()
            .ok_or(StoreError::NotFound)
    }

    async fn delete_schedule_message(
        &self,
        principal_id: Uuid,
        box_kind: ScheduleBoxKind,
        id: Uuid,
    ) -> Result<(), StoreError> {
        let mut guard = self.inner.write().await;
        let matches = guard
            .schedule_messages
            .get(&id)
            .is_some_and(|m| m.principal_id == principal_id && m.box_kind == box_kind);
        if !matches {
            return Err(StoreError::NotFound);
        }
        guard.schedule_messages.remove(&id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::INITIAL_MIGRATION_SQL;

    #[tokio::test]
    async fn etag_concurrency_and_sync_tombstones() {
        let store = InMemoryDavStore::new();
        let alice = store
            .provision_principal_with_defaults("alice", "Alice", "alice@example.com")
            .await
            .unwrap();
        let cal = store
            .get_collection(alice.id, CollectionKind::Calendar, "default")
            .await
            .unwrap();

        let created = store
            .put_object(
                NewObject {
                    collection_id: cal.id,
                    href_name: "ev1.ics".into(),
                    uid: "ev1".into(),
                    content_type: "text/calendar; charset=utf-8".into(),
                    data: "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n".into(),
                    summary: Some("First".into()),
                    component_kind: Some("VEVENT".into()),
                    dtstart: None,
                    dtend: None,
                },
                PutCondition::IfNoneMatchAny,
            )
            .await
            .unwrap();
        let etag1 = created.object().etag.clone();

        let dup = store
            .put_object(
                NewObject {
                    collection_id: cal.id,
                    href_name: "ev1.ics".into(),
                    uid: "ev1".into(),
                    content_type: "text/calendar; charset=utf-8".into(),
                    data: "dup".into(),
                    summary: None,
                    component_kind: None,
                    dtstart: None,
                    dtend: None,
                },
                PutCondition::IfNoneMatchAny,
            )
            .await;
        assert_eq!(dup, Err(StoreError::PreconditionFailed));

        let (rev1, initial) = store.changes_since(cal.id, None).await.unwrap();
        assert_eq!(initial.len(), 1);

        let bad_del = store
            .delete_object(cal.id, "ev1.ics", Some(r#""wrong""#))
            .await;
        assert_eq!(bad_del, Err(StoreError::PreconditionFailed));

        store
            .delete_object(cal.id, "ev1.ics", Some(&etag1))
            .await
            .unwrap();

        let (rev2, delta) = store.changes_since(cal.id, Some(rev1)).await.unwrap();
        assert!(rev2 > rev1);
        assert_eq!(delta.len(), 1);
        assert!(delta[0].deleted);
        assert_eq!(delta[0].href_name, "ev1.ics");
    }

    #[tokio::test]
    async fn acl_owner_and_shared_privileges() {
        let store = InMemoryDavStore::new();
        let alice = store
            .provision_principal_with_defaults("alice", "Alice", "alice@example.com")
            .await
            .unwrap();
        let bob = store
            .provision_principal_with_defaults("bob", "Bob", "bob@example.com")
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
            .check_privilege(cal.id, bob.id, AclPrivilege::WriteContent)
            .await
            .unwrap());
    }

    #[test]
    fn initial_migration_sql_contains_core_tables() {
        for table in [
            "dav_principals",
            "dav_collections",
            "dav_objects",
            "dav_sync_log",
            "dav_acls",
            "dav_schedule_messages",
        ] {
            assert!(
                INITIAL_MIGRATION_SQL.contains(table),
                "missing table {table} in migration"
            );
        }
    }
}

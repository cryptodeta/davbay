//! Live PostgreSQL integration test exercising migrations 0001 + 0002,
//! PgDavStore CRUD/locks/ACLs/sync-tokens, and PgAuthBackend.
//!
//! Run in CI or locally with a running PostgreSQL instance:
//! DATABASE_URL=postgres://davbay:davbay@localhost:5432/davbay_test \
//!   cargo test -p davbay-server --test postgres_live -- --ignored --nocapture

use chrono::{Duration, Utc};
use davbay_server::{
    hash_bearer_token, hash_password_argon2id, AuthCredentials, DavAuthBackend, PgAuthBackend,
};
use davbay_store::{
    AclEntry, AclPrivilege, CollectionKind, CollectionPatch, DavStore, LockScope, NewCollection,
    NewLock, NewObject, PgDavStore, PutCondition, PutOutcome,
};
use uuid::Uuid;

#[tokio::test]
#[ignore = "requires live PostgreSQL via DATABASE_URL"]
async fn live_postgres_migrations_store_and_auth_backend() {
    let database_url = std::env::var("DATABASE_URL")
        .expect("DATABASE_URL must be set to run live PostgreSQL integration tests");

    let store = PgDavStore::connect(&database_url, 5)
        .await
        .expect("connect PgDavStore");
    store.migrate().await.expect("run migrations 0001 + 0002");

    let suffix = Uuid::new_v4().simple().to_string();
    let alice_user = format!("pg_alice_{suffix}");
    let bob_user = format!("pg_bob_{suffix}");
    let alice_email = format!("{alice_user}@mailox.local");
    let bob_email = format!("{bob_user}@mailox.local");

    // 1. Provision principals & verify search
    let alice = store
        .provision_principal_with_defaults(&alice_user, "PG Alice", &alice_email)
        .await
        .expect("provision alice");
    let bob = store
        .provision_principal_with_defaults(&bob_user, "PG Bob", &bob_email)
        .await
        .expect("provision bob");

    let found = store
        .search_principals(&alice_user)
        .await
        .expect("search_principals");
    assert!(found.iter().any(|p| p.id == alice.id));

    // 2. Collection create + PROPPATCH + list
    let col = store
        .create_collection(NewCollection {
            owner_id: alice.id,
            kind: CollectionKind::Calendar,
            slug: format!("work-{suffix}"),
            display_name: "PG Work".into(),
            description: Some("Initial".into()),
            color: Some("#112233FF".into()),
            supported_components: vec!["VEVENT".into(), "VTODO".into()],
        })
        .await
        .expect("create_collection");

    let patched = store
        .update_collection(
            col.id,
            CollectionPatch {
                display_name: Some("PG Work Updated".into()),
                description: None,
                color: Some(Some("#445566FF".into())),
            },
        )
        .await
        .expect("update_collection_props");
    assert_eq!(patched.display_name, "PG Work Updated");

    // 3. Object CRUD with ETag preconditions + sync-token tombstones
    let (init_token, _) = store
        .changes_since(col.id, None)
        .await
        .expect("initial sync_changes");

    let put1 = store
        .put_object(
            NewObject {
                collection_id: col.id,
                href_name: "ev1.ics".into(),
                uid: format!("uid-{suffix}"),
                content_type: "text/calendar; charset=utf-8".into(),
                data: "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:pg-1\r\nSUMMARY:PG Event\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n".into(),
                summary: Some("PG Event".into()),
                component_kind: Some("VEVENT".into()),
                dtstart: None,
                dtend: None,
            },
            PutCondition::IfNoneMatchAny,
        )
        .await
        .expect("put_object");
    let etag1 = match put1 {
        PutOutcome::Created(obj) => obj.etag,
        PutOutcome::Updated(_) => panic!("expected Created"),
    };

    // Stale If-Match must fail
    let stale_err = store
        .delete_object(col.id, "ev1.ics", Some("\"stale-etag\""))
        .await;
    assert!(stale_err.is_err());

    // Copy & delete with matching If-Match
    store
        .copy_object(col.id, "ev1.ics", col.id, "ev2.ics", true)
        .await
        .expect("copy_object");
    store
        .delete_object(col.id, "ev1.ics", Some(&etag1))
        .await
        .expect("delete_object");

    let (_next_token, changes) = store
        .changes_since(col.id, Some(init_token))
        .await
        .expect("delta sync_changes");
    assert!(changes
        .iter()
        .any(|c| c.href_name == "ev1.ics" && c.deleted));
    assert!(changes
        .iter()
        .any(|c| c.href_name == "ev2.ics" && !c.deleted));

    // 4. WebDAV Locks
    let lock = store
        .create_lock(NewLock {
            resource_path: format!("/dav/calendars/{alice_user}/{}/ev2.ics", col.slug),
            owner_principal_id: alice.id,
            owner_label: Some(format!("mailto:{alice_email}")),
            scope: LockScope::Exclusive,
            depth: "0".into(),
            expires_at: Utc::now() + Duration::seconds(600),
        })
        .await
        .expect("create_lock");
    let locks = store
        .get_locks(&lock.resource_path)
        .await
        .expect("list_locks_for_resource");
    assert_eq!(locks.len(), 1);
    let refreshed = store
        .refresh_lock(&lock.token, Utc::now() + Duration::seconds(1200))
        .await
        .expect("refresh_lock");
    assert_eq!(refreshed.token, lock.token);
    store.delete_lock(&lock.token).await.expect("delete_lock");

    // 5. RFC 3744 ACLs
    store
        .replace_acls(
            col.id,
            vec![AclEntry {
                collection_id: col.id,
                grantee_principal_id: bob.id,
                privileges: vec![AclPrivilege::Read],
            }],
        )
        .await
        .expect("replace_acls");
    assert!(store
        .check_privilege(col.id, bob.id, AclPrivilege::Read)
        .await
        .expect("check read"));
    assert!(!store
        .check_privilege(col.id, bob.id, AclPrivilege::Write)
        .await
        .expect("check write"));

    // 6. PgAuthBackend (Argon2id Basic + SHA-256 Bearer token)
    let pool = store.pool().clone();
    let pw_hash = hash_password_argon2id("pg-super-secret").expect("argon2 hash");
    sqlx::query("UPDATE dav_principals SET password_hash = $1 WHERE id = $2")
        .bind(&pw_hash)
        .bind(alice.id)
        .execute(&pool)
        .await
        .expect("set password_hash");

    let raw_token = format!("pg-bearer-{suffix}");
    let token_hash = hash_bearer_token(&raw_token);
    sqlx::query(
        "INSERT INTO dav_auth_tokens (id, principal_id, token_hash, label, expires_at) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(Uuid::new_v4())
    .bind(alice.id)
    .bind(&token_hash)
    .bind("ci-test")
    .bind(Utc::now() + Duration::hours(1))
    .execute(&pool)
    .await
    .expect("insert bearer token");

    let auth = PgAuthBackend::new(pool);
    assert_eq!(
        auth.authenticate(AuthCredentials::Basic {
            username: alice_user.clone(),
            password: "pg-super-secret".into(),
        })
        .await
        .expect("basic auth"),
        Some(alice_user.clone())
    );
    assert_eq!(
        auth.authenticate(AuthCredentials::Basic {
            username: alice_user.clone(),
            password: "wrong".into(),
        })
        .await
        .expect("basic auth wrong"),
        None
    );
    assert_eq!(
        auth.authenticate(AuthCredentials::Bearer { token: raw_token })
            .await
            .expect("bearer auth"),
        Some(alice_user)
    );
}

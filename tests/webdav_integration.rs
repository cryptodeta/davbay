use axum::body::Body;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use davbay::server::{build_router, AppState, ServerConfig, StaticAuthenticator};
use davbay::store::{DavStore, MemoryStore};

fn basic_auth(user: &str, pass: &str) -> String {
    format!("Basic {}", STANDARD.encode(format!("{user}:{pass}")))
}

async fn setup_app() -> axum::Router {
    let store = MemoryStore::new();
    store
        .provision_principal_with_defaults("alice", "Alice Example", "alice@example.com")
        .await
        .unwrap();
    let auth = StaticAuthenticator::new()
        .with_user("alice", "secret123")
        .with_bearer_token("tok-alice", "alice");
    let state = AppState::new(store, auth, ServerConfig::default());
    build_router(state)
}

async fn body_string(resp: axum::response::Response) -> String {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[tokio::test]
async fn well_known_discovery_and_options() {
    let app = setup_app().await;

    for path in ["/.well-known/caldav", "/.well-known/carddav"] {
        let resp = app
            .clone()
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::MOVED_PERMANENTLY);
        assert_eq!(resp.headers().get(header::LOCATION).unwrap(), "/dav/");
    }

    let opt = app
        .oneshot(
            Request::builder()
                .method(Method::OPTIONS)
                .uri("/dav/")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(opt.status(), StatusCode::NO_CONTENT);
    let dav = opt.headers().get("DAV").unwrap().to_str().unwrap();
    assert!(dav.contains("calendar-access"));
    assert!(dav.contains("addressbook"));
    assert!(dav.contains("sync-collection"));
}

#[tokio::test]
async fn propfind_discovery_chain_with_basic_and_bearer_auth() {
    let app = setup_app().await;

    // Unauthenticated request returns 401 with WWW-Authenticate.
    let unauth = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::from_bytes(b"PROPFIND").unwrap())
                .uri("/dav/")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);
    assert!(unauth.headers().contains_key(header::WWW_AUTHENTICATE));

    // Root PROPFIND with Basic auth returns current-user-principal.
    let root_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::from_bytes(b"PROPFIND").unwrap())
                .uri("/dav/")
                .header(header::AUTHORIZATION, basic_auth("alice", "secret123"))
                .header("Depth", "0")
                .body(Body::from(
                    r#"<D:propfind xmlns:D="DAV:"><D:prop><D:current-user-principal/></D:prop></D:propfind>"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(root_resp.status(), StatusCode::MULTI_STATUS);
    let root_xml = body_string(root_resp).await;
    assert!(root_xml.contains("<D:href>/dav/principals/alice/</D:href>"));

    // Principal PROPFIND with Bearer auth returns calendar-home-set & addressbook-home-set.
    let princ_resp = app
        .oneshot(
            Request::builder()
                .method(Method::from_bytes(b"PROPFIND").unwrap())
                .uri("/dav/principals/alice/")
                .header(header::AUTHORIZATION, "Bearer tok-alice")
                .header("Depth", "0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(princ_resp.status(), StatusCode::MULTI_STATUS);
    let princ_xml = body_string(princ_resp).await;
    assert!(princ_xml.contains("/dav/calendars/alice/"));
    assert!(princ_xml.contains("/dav/addressbooks/alice/"));
}

#[tokio::test]
async fn put_get_delete_with_etag_concurrency_and_reports() {
    let app = setup_app().await;
    let auth = basic_auth("alice", "secret123");

    let ics_v1 = "BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//davbay//Test//EN
BEGIN:VEVENT
UID:meeting-1@example.com
DTSTART:20261220T100000Z
DTEND:20261220T110000Z
SUMMARY:Launch Sync
END:VEVENT
END:VCALENDAR
";
    let ics_v2 = ics_v1.replace("Launch Sync", "Launch Sync Updated");

    // 1. PUT with If-None-Match: * creates object (201) with ETag.
    let put1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/dav/calendars/alice/default/meeting-1.ics")
                .header(header::AUTHORIZATION, &auth)
                .header(header::IF_NONE_MATCH, "*")
                .body(Body::from(ics_v1))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(put1.status(), StatusCode::CREATED);
    let etag1 = put1
        .headers()
        .get(header::ETAG)
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();

    // 2. Duplicate PUT with If-None-Match: * fails with 412.
    let dup = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/dav/calendars/alice/default/meeting-1.ics")
                .header(header::AUTHORIZATION, &auth)
                .header(header::IF_NONE_MATCH, "*")
                .body(Body::from(ics_v2.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dup.status(), StatusCode::PRECONDITION_FAILED);

    // 3. Stale If-Match fails with 412.
    let stale_put = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/dav/calendars/alice/default/meeting-1.ics")
                .header(header::AUTHORIZATION, &auth)
                .header(header::IF_MATCH, r#""stale-etag""#)
                .body(Body::from(ics_v2.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(stale_put.status(), StatusCode::PRECONDITION_FAILED);

    // 4. Matching If-Match updates object (204) and returns a new ETag.
    let put2 = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/dav/calendars/alice/default/meeting-1.ics")
                .header(header::AUTHORIZATION, &auth)
                .header(header::IF_MATCH, &etag1)
                .body(Body::from(ics_v2))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(put2.status(), StatusCode::NO_CONTENT);
    let etag2 = put2
        .headers()
        .get(header::ETAG)
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert_ne!(etag1, etag2);

    // 5. GET returns updated iCalendar with matching ETag.
    let get_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/dav/calendars/alice/default/meeting-1.ics")
                .header(header::AUTHORIZATION, &auth)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_resp.status(), StatusCode::OK);
    assert_eq!(
        get_resp.headers().get(header::ETAG).unwrap(),
        etag2.as_str()
    );
    let get_body = body_string(get_resp).await;
    assert!(get_body.contains("Launch Sync Updated"));

    // 6. REPORT calendar-query with matching time-range returns the event.
    let query_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::from_bytes(b"REPORT").unwrap())
                .uri("/dav/calendars/alice/default/")
                .header(header::AUTHORIZATION, &auth)
                .body(Body::from(
                    r#"<C:calendar-query xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
                      <D:prop><D:getetag/><C:calendar-data/></D:prop>
                      <C:filter>
                        <C:comp-filter name="VCALENDAR">
                          <C:comp-filter name="VEVENT">
                            <C:time-range start="20261220T000000Z" end="20261221T000000Z"/>
                          </C:comp-filter>
                        </C:comp-filter>
                      </C:filter>
                    </C:calendar-query>"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(query_resp.status(), StatusCode::MULTI_STATUS);
    let query_xml = body_string(query_resp).await;
    assert!(query_xml.contains("meeting-1.ics"));
    assert!(query_xml.contains("Launch Sync Updated"));

    // 7. Initial REPORT sync-collection returns sync-token and object.
    let sync1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::from_bytes(b"REPORT").unwrap())
                .uri("/dav/calendars/alice/default/")
                .header(header::AUTHORIZATION, &auth)
                .body(Body::from(
                    r#"<D:sync-collection xmlns:D="DAV:">
                      <D:sync-token/>
                      <D:sync-level>1</D:sync-level>
                      <D:prop><D:getetag/></D:prop>
                    </D:sync-collection>"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sync1.status(), StatusCode::MULTI_STATUS);
    let sync1_xml = body_string(sync1).await;
    assert!(sync1_xml.contains("urn:davbay:sync:3"));
    assert!(sync1_xml.contains("meeting-1.ics"));

    // 8. DELETE with matching ETag succeeds (204), and delta sync-collection emits 404 tombstone.
    let del = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri("/dav/calendars/alice/default/meeting-1.ics")
                .header(header::AUTHORIZATION, &auth)
                .header(header::IF_MATCH, &etag2)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del.status(), StatusCode::NO_CONTENT);

    let sync2 = app
        .oneshot(
            Request::builder()
                .method(Method::from_bytes(b"REPORT").unwrap())
                .uri("/dav/calendars/alice/default/")
                .header(header::AUTHORIZATION, &auth)
                .body(Body::from(
                    r#"<D:sync-collection xmlns:D="DAV:">
                      <D:sync-token>urn:davbay:sync:3</D:sync-token>
                      <D:sync-level>1</D:sync-level>
                      <D:prop><D:getetag/></D:prop>
                    </D:sync-collection>"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sync2.status(), StatusCode::MULTI_STATUS);
    let sync2_xml = body_string(sync2).await;
    assert!(sync2_xml.contains("urn:davbay:sync:4"));
    assert!(sync2_xml.contains("HTTP/1.1 404 Not Found"));
    assert!(sync2_xml.contains("meeting-1.ics"));
}

#[tokio::test]
async fn carddav_mkcol_put_and_addressbook_query() {
    let app = setup_app().await;
    let auth = basic_auth("alice", "secret123");

    let mkcol = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::from_bytes(b"MKCOL").unwrap())
                .uri("/dav/addressbooks/alice/work/")
                .header(header::AUTHORIZATION, &auth)
                .body(Body::from(
                    r#"<D:mkcol xmlns:D="DAV:" xmlns:CARD="urn:ietf:params:xml:ns:carddav">
                      <D:set><D:prop>
                        <D:resourcetype><D:collection/><CARD:addressbook/></D:resourcetype>
                        <D:displayname>Work Contacts</D:displayname>
                      </D:prop></D:set>
                    </D:mkcol>"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(mkcol.status(), StatusCode::CREATED);

    let vcard = "BEGIN:VCARD
VERSION:4.0
UID:c-1
FN:Bob Builder
EMAIL:bob@mailox.dev
END:VCARD
";
    let put = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/dav/addressbooks/alice/work/bob.vcf")
                .header(header::AUTHORIZATION, &auth)
                .body(Body::from(vcard))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(put.status(), StatusCode::CREATED);

    let report = app
        .oneshot(
            Request::builder()
                .method(Method::from_bytes(b"REPORT").unwrap())
                .uri("/dav/addressbooks/alice/work/")
                .header(header::AUTHORIZATION, &auth)
                .body(Body::from(
                    r#"<CARD:addressbook-query xmlns:D="DAV:" xmlns:CARD="urn:ietf:params:xml:ns:carddav">
                      <D:prop><D:getetag/><CARD:address-data/></D:prop>
                      <CARD:filter>
                        <CARD:prop-filter name="EMAIL">
                          <CARD:text-match>mailox.dev</CARD:text-match>
                        </CARD:prop-filter>
                      </CARD:filter>
                    </CARD:addressbook-query>"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(report.status(), StatusCode::MULTI_STATUS);
    let xml = body_string(report).await;
    assert!(xml.contains("bob.vcf"));
    assert!(xml.contains("Bob Builder"));
}

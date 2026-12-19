//! Real-world DAV client interoperability E2E suite (live TCP HTTP):
//! - Apple macOS/iOS Calendar & Contacts
//! - Thunderbird Lightning
//! - DAVx5 (Android)
//! - XML XXE / nesting security bounds & Prometheus /metrics + /health

use davbay::server::{build_router, AppState, ServerConfig, StaticAuthenticator};
use davbay::store::{DavStore, InMemoryDavStore};
use http::{header, Method, StatusCode};
use reqwest::redirect::Policy;
use tokio::net::TcpListener;

struct InteropServer {
    base_url: String,
    client: reqwest::Client,
}

async fn spawn_interop_server() -> InteropServer {
    let store = InMemoryDavStore::new();
    store
        .provision_principal_with_defaults("alice", "Alice Example", "alice@mailox.local")
        .await
        .expect("provision alice");
    store
        .provision_principal_with_defaults("bob", "Bob Example", "bob@mailox.local")
        .await
        .expect("provision bob");

    let auth = StaticAuthenticator::new()
        .with_user("alice", "alice-pass")
        .with_user("bob", "bob-pass");

    let state = AppState::new(store, auth, ServerConfig::default());
    let router = build_router(state);

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let addr = listener.local_addr().expect("local addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });

    let client = reqwest::Client::builder()
        .redirect(Policy::none())
        .build()
        .expect("reqwest client");

    InteropServer {
        base_url: format!("http://{addr}"),
        client,
    }
}

fn extract_tag_value(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].trim().to_owned())
}

#[tokio::test]
async fn interop_apple_macos_ios_calendar_and_contacts() {
    let srv = spawn_interop_server().await;
    let propfind = Method::from_bytes(b"PROPFIND").expect("PROPFIND");
    let report = Method::from_bytes(b"REPORT").expect("REPORT");

    // 1. /.well-known/caldav & /.well-known/carddav redirects (RFC 6764)
    for wk in ["/.well-known/caldav", "/.well-known/carddav"] {
        let r = srv
            .client
            .request(propfind.clone(), format!("{}{wk}", srv.base_url))
            .basic_auth("alice", Some("alice-pass"))
            .header("Depth", "0")
            .send()
            .await
            .expect("well-known");
        assert_eq!(r.status(), StatusCode::MOVED_PERMANENTLY);
        assert_eq!(
            r.headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok()),
            Some("/dav/")
        );
    }

    // 2. Apple discovery: PROPFIND Depth 0 on /dav/ -> current-user-principal
    let root_pf = r#"<?xml version="1.0" encoding="utf-8"?>
<D:propfind xmlns:D="DAV:">
  <D:prop><D:current-user-principal/></D:prop>
</D:propfind>"#;
    let r = srv
        .client
        .request(propfind.clone(), format!("{}/dav/", srv.base_url))
        .basic_auth("alice", Some("alice-pass"))
        .header("Depth", "0")
        .body(root_pf)
        .send()
        .await
        .expect("root propfind");
    assert_eq!(r.status(), StatusCode::MULTI_STATUS);
    let body = r.text().await.expect("body");
    assert!(body.contains("/dav/principals/alice/"), "{body}");

    // 3. Principal PROPFIND with calendar-home-set, addressbook-home-set, calendar-proxy-read/write
    let princ_pf = r#"<?xml version="1.0" encoding="utf-8"?>
<D:propfind xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav" xmlns:CR="urn:ietf:params:xml:ns:carddav" xmlns:CS="http://calendarserver.org/ns/">
  <D:prop>
    <C:calendar-home-set/>
    <CR:addressbook-home-set/>
    <CS:calendar-proxy-read-for/>
    <CS:calendar-proxy-write-for/>
  </D:prop>
</D:propfind>"#;
    let r = srv
        .client
        .request(
            propfind.clone(),
            format!("{}/dav/principals/alice/", srv.base_url),
        )
        .basic_auth("alice", Some("alice-pass"))
        .header("Depth", "0")
        .body(princ_pf)
        .send()
        .await
        .expect("principal propfind");
    assert_eq!(r.status(), StatusCode::MULTI_STATUS);
    let body = r.text().await.expect("body");
    assert!(body.contains("/dav/calendars/alice/"), "{body}");
    assert!(body.contains("/dav/addressbooks/alice/"), "{body}");

    // Check Apple calendar-proxy-read & calendar-proxy-write endpoints directly
    for proxy in ["calendar-proxy-read", "calendar-proxy-write"] {
        let r = srv
            .client
            .request(
                propfind.clone(),
                format!("{}/dav/principals/alice/{proxy}/", srv.base_url),
            )
            .basic_auth("alice", Some("alice-pass"))
            .header("Depth", "0")
            .body(
                r#"<D:propfind xmlns:D="DAV:"><D:prop><D:group-member-set/></D:prop></D:propfind>"#,
            )
            .send()
            .await
            .expect("proxy propfind");
        assert_eq!(r.status(), StatusCode::MULTI_STATUS);
    }

    // 4. PROPFIND Depth 1 on calendar-home-set with CS:getctag
    let home_pf = r#"<?xml version="1.0" encoding="utf-8"?>
<D:propfind xmlns:D="DAV:" xmlns:CS="http://calendarserver.org/ns/">
  <D:prop>
    <D:displayname/>
    <D:resourcetype/>
    <CS:getctag/>
    <D:sync-token/>
  </D:prop>
</D:propfind>"#;
    let r = srv
        .client
        .request(
            propfind.clone(),
            format!("{}/dav/calendars/alice/", srv.base_url),
        )
        .basic_auth("alice", Some("alice-pass"))
        .header("Depth", "1")
        .body(home_pf)
        .send()
        .await
        .expect("home propfind");
    assert_eq!(r.status(), StatusCode::MULTI_STATUS);
    let body = r.text().await.expect("body");
    assert!(body.contains("getctag"), "{body}");
    assert!(body.contains("/dav/calendars/alice/default/"), "{body}");

    // 5. sync-collection initial sync -> PUT + DELETE -> incremental delta sync
    let init_sync = r#"<?xml version="1.0" encoding="utf-8"?>
<D:sync-collection xmlns:D="DAV:">
  <D:sync-token/>
  <D:sync-level>1</D:sync-level>
  <D:prop><D:getetag/></D:prop>
</D:sync-collection>"#;
    let r = srv
        .client
        .request(
            report.clone(),
            format!("{}/dav/calendars/alice/default/", srv.base_url),
        )
        .basic_auth("alice", Some("alice-pass"))
        .body(init_sync)
        .send()
        .await
        .expect("initial sync");
    assert_eq!(r.status(), StatusCode::MULTI_STATUS);
    let sync_body = r.text().await.expect("sync body");
    let token1 = extract_tag_value(&sync_body, "D:sync-token")
        .or_else(|| extract_tag_value(&sync_body, "sync-token"))
        .expect("initial sync-token");

    let ev1 = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Apple//EN\r\nBEGIN:VEVENT\r\nUID:apple-1\r\nDTSTART:20260401T090000Z\r\nDTEND:20260401T100000Z\r\nSUMMARY:Apple Event 1\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let ev2 = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Apple//EN\r\nBEGIN:VEVENT\r\nUID:apple-2\r\nDTSTART:20260402T090000Z\r\nDTEND:20260402T100000Z\r\nSUMMARY:Apple Event 2\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    for (name, data) in [("ev1.ics", ev1), ("ev2.ics", ev2)] {
        let r = srv
            .client
            .put(format!(
                "{}/dav/calendars/alice/default/{name}",
                srv.base_url
            ))
            .basic_auth("alice", Some("alice-pass"))
            .header(header::CONTENT_TYPE, "text/calendar; charset=utf-8")
            .body(data)
            .send()
            .await
            .expect("put event");
        assert_eq!(r.status(), StatusCode::CREATED);
    }
    let del = srv
        .client
        .delete(format!(
            "{}/dav/calendars/alice/default/ev1.ics",
            srv.base_url
        ))
        .basic_auth("alice", Some("alice-pass"))
        .send()
        .await
        .expect("delete ev1");
    assert_eq!(del.status(), StatusCode::NO_CONTENT);

    let delta_sync = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<D:sync-collection xmlns:D="DAV:">
  <D:sync-token>{token1}</D:sync-token>
  <D:sync-level>1</D:sync-level>
  <D:prop><D:getetag/></D:prop>
</D:sync-collection>"#
    );
    let r = srv
        .client
        .request(
            report.clone(),
            format!("{}/dav/calendars/alice/default/", srv.base_url),
        )
        .basic_auth("alice", Some("alice-pass"))
        .body(delta_sync)
        .send()
        .await
        .expect("delta sync");
    assert_eq!(r.status(), StatusCode::MULTI_STATUS);
    let delta_body = r.text().await.expect("delta body");
    assert!(delta_body.contains("ev2.ics"), "{delta_body}");
    assert!(delta_body.contains("ev1.ics"), "{delta_body}");
    assert!(
        delta_body.contains("404"),
        "expected 404 tombstone: {delta_body}"
    );

    // 6. Apple Contacts: PUT 2 vCards + addressbook-multiget
    let vc1 = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:c-apple-1\r\nFN:Tim Cook\r\nEMAIL:tim@example.com\r\nEND:VCARD\r\n";
    let vc2 = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:c-apple-2\r\nFN:Craig Federighi\r\nEMAIL:craig@example.com\r\nEND:VCARD\r\n";
    for (name, data) in [("tim.vcf", vc1), ("craig.vcf", vc2)] {
        let r = srv
            .client
            .put(format!(
                "{}/dav/addressbooks/alice/contacts/{name}",
                srv.base_url
            ))
            .basic_auth("alice", Some("alice-pass"))
            .header(header::CONTENT_TYPE, "text/vcard; charset=utf-8")
            .body(data)
            .send()
            .await
            .expect("put vcard");
        assert_eq!(r.status(), StatusCode::CREATED);
    }

    let multiget = r#"<?xml version="1.0" encoding="utf-8"?>
<CR:addressbook-multiget xmlns:D="DAV:" xmlns:CR="urn:ietf:params:xml:ns:carddav">
  <D:prop><D:getetag/><CR:address-data/></D:prop>
  <D:href>/dav/addressbooks/alice/contacts/tim.vcf</D:href>
  <D:href>/dav/addressbooks/alice/contacts/craig.vcf</D:href>
</CR:addressbook-multiget>"#;
    let r = srv
        .client
        .request(
            report,
            format!("{}/dav/addressbooks/alice/contacts/", srv.base_url),
        )
        .basic_auth("alice", Some("alice-pass"))
        .body(multiget)
        .send()
        .await
        .expect("addressbook-multiget");
    assert_eq!(r.status(), StatusCode::MULTI_STATUS);
    let mg_body = r.text().await.expect("mg body");
    assert!(mg_body.contains("Tim Cook"), "{mg_body}");
    assert!(mg_body.contains("Craig Federighi"), "{mg_body}");
}

#[tokio::test]
async fn interop_thunderbird_lightning_concurrency_and_reports() {
    let srv = spawn_interop_server().await;
    let report = Method::from_bytes(b"REPORT").expect("REPORT");

    // 1. OPTIONS capability advertisement
    let opt = srv
        .client
        .request(
            Method::OPTIONS,
            format!("{}/dav/calendars/alice/default/", srv.base_url),
        )
        .basic_auth("alice", Some("alice-pass"))
        .send()
        .await
        .expect("OPTIONS");
    assert_eq!(opt.status(), StatusCode::NO_CONTENT);
    let dav_hdr = opt
        .headers()
        .get("DAV")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    for cap in [
        "calendar-access",
        "calendar-auto-schedule",
        "addressbook",
        "sync-collection",
        "access-control",
    ] {
        assert!(
            dav_hdr.contains(cap),
            "missing DAV capability {cap}: {dav_hdr}"
        );
    }

    // 2. PUT with If-None-Match: * (succeeds first time, 412 second time)
    let recurring_ics = concat!(
        "BEGIN:VCALENDAR\r\n",
        "VERSION:2.0\r\n",
        "PRODID:-//Mozilla//Thunderbird//EN\r\n",
        "BEGIN:VEVENT\r\n",
        "UID:tb-rec-1\r\n",
        "DTSTART:20260501T140000Z\r\n",
        "DTEND:20260501T150000Z\r\n",
        "RRULE:FREQ=WEEKLY;COUNT=3\r\n",
        "EXDATE:20260508T140000Z\r\n",
        "SUMMARY:Lightning Weekly\r\n",
        "END:VEVENT\r\n",
        "END:VCALENDAR\r\n"
    );
    let url = format!("{}/dav/calendars/alice/default/tb-rec-1.ics", srv.base_url);
    let r1 = srv
        .client
        .put(&url)
        .basic_auth("alice", Some("alice-pass"))
        .header(header::IF_NONE_MATCH, "*")
        .body(recurring_ics)
        .send()
        .await
        .expect("put 1");
    assert_eq!(r1.status(), StatusCode::CREATED);
    let etag1 = r1
        .headers()
        .get(header::ETAG)
        .and_then(|v| v.to_str().ok())
        .expect("ETag")
        .to_owned();

    let r_dup = srv
        .client
        .put(&url)
        .basic_auth("alice", Some("alice-pass"))
        .header(header::IF_NONE_MATCH, "*")
        .body(recurring_ics)
        .send()
        .await
        .expect("put dup");
    assert_eq!(r_dup.status(), StatusCode::PRECONDITION_FAILED);

    // 3. Stale If-Match -> 412 Precondition Failed; matching If-Match -> 204 No Content
    let r_stale = srv
        .client
        .put(&url)
        .basic_auth("alice", Some("alice-pass"))
        .header(header::IF_MATCH, "\"stale-etag\"")
        .body(recurring_ics)
        .send()
        .await
        .expect("put stale");
    assert_eq!(r_stale.status(), StatusCode::PRECONDITION_FAILED);

    let updated_ics = recurring_ics.replace("Lightning Weekly", "Lightning Weekly v2");
    let r_ok = srv
        .client
        .put(&url)
        .basic_auth("alice", Some("alice-pass"))
        .header(header::IF_MATCH, &etag1)
        .body(updated_ics)
        .send()
        .await
        .expect("put valid if-match");
    assert_eq!(r_ok.status(), StatusCode::NO_CONTENT);

    // 4. calendar-query with time-range + expand
    let cal_query = r#"<?xml version="1.0" encoding="utf-8"?>
<C:calendar-query xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
  <D:prop>
    <D:getetag/>
    <C:calendar-data>
      <C:expand start="20260501T000000Z" end="20260520T000000Z"/>
    </C:calendar-data>
  </D:prop>
  <C:filter>
    <C:comp-filter name="VCALENDAR">
      <C:comp-filter name="VEVENT">
        <C:time-range start="20260501T000000Z" end="20260520T000000Z"/>
      </C:comp-filter>
    </C:comp-filter>
  </C:filter>
</C:calendar-query>"#;
    let rq = srv
        .client
        .request(
            report.clone(),
            format!("{}/dav/calendars/alice/default/", srv.base_url),
        )
        .basic_auth("alice", Some("alice-pass"))
        .body(cal_query)
        .send()
        .await
        .expect("calendar-query");
    assert_eq!(rq.status(), StatusCode::MULTI_STATUS);
    let qbody = rq.text().await.expect("qbody");
    assert!(qbody.contains("Lightning Weekly v2"), "{qbody}");
    assert!(qbody.contains("20260501T140000Z"), "{qbody}");
    assert!(qbody.contains("20260515T140000Z"), "{qbody}");
    assert!(
        !qbody.contains("20260508T140000Z"),
        "EXDATE must be excluded: {qbody}"
    );

    // 5. calendar-multiget
    let cal_mg = r#"<?xml version="1.0" encoding="utf-8"?>
<C:calendar-multiget xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
  <D:prop><D:getetag/><C:calendar-data/></D:prop>
  <D:href>/dav/calendars/alice/default/tb-rec-1.ics</D:href>
</C:calendar-multiget>"#;
    let rmg = srv
        .client
        .request(
            report,
            format!("{}/dav/calendars/alice/default/", srv.base_url),
        )
        .basic_auth("alice", Some("alice-pass"))
        .body(cal_mg)
        .send()
        .await
        .expect("calendar-multiget");
    assert_eq!(rmg.status(), StatusCode::MULTI_STATUS);
    let mgbody = rmg.text().await.expect("mgbody");
    assert!(mgbody.contains("Lightning Weekly v2"), "{mgbody}");

    // 6. DELETE with stale If-Match -> 412
    let del_stale = srv
        .client
        .delete(&url)
        .basic_auth("alice", Some("alice-pass"))
        .header(header::IF_MATCH, "\"wrong-etag\"")
        .send()
        .await
        .expect("delete stale");
    assert_eq!(del_stale.status(), StatusCode::PRECONDITION_FAILED);
}

#[tokio::test]
async fn interop_davx5_android_mkcalendar_vtodo_and_vcard_3_4() {
    let srv = spawn_interop_server().await;
    let mkcalendar = Method::from_bytes(b"MKCALENDAR").expect("MKCALENDAR");
    let proppatch = Method::from_bytes(b"PROPPATCH").expect("PROPPATCH");
    let propfind = Method::from_bytes(b"PROPFIND").expect("PROPFIND");
    let report = Method::from_bytes(b"REPORT").expect("REPORT");

    // 1. DAVx5 MKCALENDAR
    let mk_body = r#"<?xml version="1.0" encoding="utf-8"?>
<C:mkcalendar xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav" xmlns:A="http://apple.com/ns/ical/">
  <D:set>
    <D:prop>
      <D:displayname>Android Tasks</D:displayname>
      <A:calendar-color>#1E88E5FF</A:calendar-color>
    </D:prop>
  </D:set>
</C:mkcalendar>"#;
    let r = srv
        .client
        .request(
            mkcalendar,
            format!("{}/dav/calendars/alice/tasks/", srv.base_url),
        )
        .basic_auth("alice", Some("alice-pass"))
        .body(mk_body)
        .send()
        .await
        .expect("MKCALENDAR");
    assert_eq!(r.status(), StatusCode::CREATED);

    // 2. PROPPATCH displayname + calendar-color
    let patch_body = r#"<?xml version="1.0" encoding="utf-8"?>
<D:propertyupdate xmlns:D="DAV:" xmlns:A="http://apple.com/ns/ical/">
  <D:set>
    <D:prop>
      <D:displayname>DAVx5 Work Tasks</D:displayname>
      <A:calendar-color>#43A047FF</A:calendar-color>
    </D:prop>
  </D:set>
</D:propertyupdate>"#;
    let r = srv
        .client
        .request(
            proppatch,
            format!("{}/dav/calendars/alice/tasks/", srv.base_url),
        )
        .basic_auth("alice", Some("alice-pass"))
        .body(patch_body)
        .send()
        .await
        .expect("PROPPATCH");
    assert_eq!(r.status(), StatusCode::MULTI_STATUS);

    let pf = srv
        .client
        .request(
            propfind,
            format!("{}/dav/calendars/alice/tasks/", srv.base_url),
        )
        .basic_auth("alice", Some("alice-pass"))
        .header("Depth", "0")
        .body(r#"<D:propfind xmlns:D="DAV:" xmlns:A="http://apple.com/ns/ical/"><D:prop><D:displayname/><A:calendar-color/></D:prop></D:propfind>"#)
        .send()
        .await
        .expect("PROPFIND tasks");
    let pf_body = pf.text().await.expect("pf_body");
    assert!(pf_body.contains("DAVx5 Work Tasks"), "{pf_body}");
    assert!(pf_body.contains("#43A047FF"), "{pf_body}");

    // 3. VTODO task creation & time-range query
    let vtodo = concat!(
        "BEGIN:VCALENDAR\r\n",
        "VERSION:2.0\r\n",
        "PRODID:-//bitfire//DAVx5//EN\r\n",
        "BEGIN:VTODO\r\n",
        "UID:davx5-todo-1\r\n",
        "DTSTAMP:20260601T080000Z\r\n",
        "DUE:20260615T170000Z\r\n",
        "STATUS:NEEDS-ACTION\r\n",
        "SUMMARY:Ship Mailox Production Release\r\n",
        "END:VTODO\r\n",
        "END:VCALENDAR\r\n"
    );
    let r = srv
        .client
        .put(format!(
            "{}/dav/calendars/alice/tasks/todo-1.ics",
            srv.base_url
        ))
        .basic_auth("alice", Some("alice-pass"))
        .body(vtodo)
        .send()
        .await
        .expect("put vtodo");
    assert_eq!(r.status(), StatusCode::CREATED);

    let todo_query = r#"<?xml version="1.0" encoding="utf-8"?>
<C:calendar-query xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
  <D:prop><D:getetag/><C:calendar-data/></D:prop>
  <C:filter>
    <C:comp-filter name="VCALENDAR">
      <C:comp-filter name="VTODO">
        <C:time-range start="20260601T000000Z" end="20260630T000000Z"/>
      </C:comp-filter>
    </C:comp-filter>
  </C:filter>
</C:calendar-query>"#;
    let r = srv
        .client
        .request(
            report,
            format!("{}/dav/calendars/alice/tasks/", srv.base_url),
        )
        .basic_auth("alice", Some("alice-pass"))
        .body(todo_query)
        .send()
        .await
        .expect("vtodo query");
    assert_eq!(r.status(), StatusCode::MULTI_STATUS);
    let tbody = r.text().await.expect("tbody");
    assert!(tbody.contains("Ship Mailox Production Release"), "{tbody}");

    // 4. vCard 3.0 & vCard 4.0 round-trip with ADR/TEL/EMAIL/ORG/CATEGORIES
    let vcard3 = concat!(
        "BEGIN:VCARD\r\n",
        "VERSION:3.0\r\n",
        "UID:davx5-vc3\r\n",
        "FN:Foisal Islam\r\n",
        "N:Islam;Foisal;;;\r\n",
        "ORG:Mailox Labs;Engineering\r\n",
        "TEL;TYPE=CELL,VOICE:+8801700000000\r\n",
        "EMAIL;TYPE=WORK:foisal@mailox.local\r\n",
        "ADR;TYPE=WORK:;;123 Gulshan Ave;Dhaka;;1212;Bangladesh\r\n",
        "CATEGORIES:Rust,MailServer,VIP\r\n",
        "END:VCARD\r\n"
    );
    let vcard4 = concat!(
        "BEGIN:VCARD\r\n",
        "VERSION:4.0\r\n",
        "UID:davx5-vc4\r\n",
        "FN:Jane Doe\r\n",
        "N:Doe;Jane;;;\r\n",
        "ORG:Acme Corp\r\n",
        "TEL;TYPE=work;VALUE=uri:tel:+1-555-0100\r\n",
        "EMAIL;TYPE=work:jane@acme.example\r\n",
        "ADR;TYPE=work:;;100 Main St;Austin;TX;78701;USA\r\n",
        "CATEGORIES:Partners,Cloud\r\n",
        "END:VCARD\r\n"
    );

    for (name, card, expected_org, expected_cat) in [
        ("vc3.vcf", vcard3, "Mailox Labs", "Rust,MailServer,VIP"),
        ("vc4.vcf", vcard4, "Acme Corp", "Partners,Cloud"),
    ] {
        let url = format!("{}/dav/addressbooks/alice/contacts/{name}", srv.base_url);
        let put = srv
            .client
            .put(&url)
            .basic_auth("alice", Some("alice-pass"))
            .header(header::CONTENT_TYPE, "text/vcard; charset=utf-8")
            .body(card)
            .send()
            .await
            .expect("put vcard");
        assert_eq!(put.status(), StatusCode::CREATED);

        let get = srv
            .client
            .get(&url)
            .basic_auth("alice", Some("alice-pass"))
            .send()
            .await
            .expect("get vcard");
        assert_eq!(get.status(), StatusCode::OK);
        let text = get.text().await.expect("vcard text");
        assert!(text.contains(expected_org), "{text}");
        assert!(text.contains(expected_cat), "{text}");
        assert!(text.contains("ADR;"), "{text}");
        assert!(text.contains("TEL;"), "{text}");
        assert!(text.contains("EMAIL;"), "{text}");
    }
}

#[tokio::test]
async fn interop_xml_xxe_security_and_prometheus_metrics() {
    let srv = spawn_interop_server().await;
    let propfind = Method::from_bytes(b"PROPFIND").expect("PROPFIND");
    let report = Method::from_bytes(b"REPORT").expect("REPORT");

    // 1. XXE / DOCTYPE rejected with 400 Bad Request
    let xxe = r#"<?xml version="1.0"?>
<!DOCTYPE foo [<!ENTITY xxe SYSTEM "file:///etc/passwd">]>
<D:propfind xmlns:D="DAV:"><D:prop><D:displayname>&xxe;</D:displayname></D:prop></D:propfind>"#;
    let r = srv
        .client
        .request(propfind, format!("{}/dav/", srv.base_url))
        .basic_auth("alice", Some("alice-pass"))
        .header("Depth", "0")
        .body(xxe)
        .send()
        .await
        .expect("xxe propfind");
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);

    // 2. Deeply nested XML (> 64 levels) rejected with 400 Bad Request
    let mut deep = String::from(r#"<C:calendar-query xmlns:C="urn:ietf:params:xml:ns:caldav">"#);
    for _ in 0..70 {
        deep.push_str("<C:a>");
    }
    deep.push_str("<C:b/>");
    for _ in 0..70 {
        deep.push_str("</C:a>");
    }
    deep.push_str("</C:calendar-query>");
    let r = srv
        .client
        .request(
            report,
            format!("{}/dav/calendars/alice/default/", srv.base_url),
        )
        .basic_auth("alice", Some("alice-pass"))
        .body(deep)
        .send()
        .await
        .expect("deep xml");
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);

    // 3. Failed auth increments davbay_auth_failures_total
    let unauth = srv
        .client
        .get(format!("{}/dav/", srv.base_url))
        .basic_auth("alice", Some("wrong-password"))
        .send()
        .await
        .expect("unauth");
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    // 4. /health returns 200 OK JSON
    let health = srv
        .client
        .get(format!("{}/health", srv.base_url))
        .send()
        .await
        .expect("health");
    assert_eq!(health.status(), StatusCode::OK);
    let hbody = health.text().await.expect("hbody");
    assert!(hbody.contains("davbay"), "{hbody}");

    // 5. /metrics returns Prometheus text format with all required metric families
    let m = srv
        .client
        .get(format!("{}/metrics", srv.base_url))
        .send()
        .await
        .expect("metrics");
    assert_eq!(m.status(), StatusCode::OK);
    let ct = m
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(
        ct.starts_with("text/plain"),
        "unexpected content-type: {ct}"
    );
    let mbody = m.text().await.expect("mbody");
    for metric in [
        "davbay_http_requests_total",
        "davbay_active_locks",
        "davbay_calendar_items",
        "davbay_addressbook_items",
        "davbay_scheduling_deliveries_total",
        "davbay_auth_failures_total",
    ] {
        assert!(
            mbody.contains(metric),
            "missing metric {metric} in:\n{mbody}"
        );
    }
    assert!(
        mbody.contains("davbay_auth_failures_total 1"),
        "expected 1 auth failure:\n{mbody}"
    );
}

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use uuid::Uuid;

use davbay_ical::{build_free_busy_calendar, parse_ical_datetime, ComponentKind, ICalendar};
use davbay_store::{
    format_sync_token, parse_sync_token, AclPrivilege, CollectionKind, CollectionPatch, DavStore,
    NewCollection, NewObject, NewScheduleMessage, Principal, PutCondition, PutOutcome,
    ScheduleBoxKind,
};
use davbay_vcard::{CardFilter, FilterTest, MatchType, ParamFilter, PropFilter, TextMatch, VCard};
use davbay_xml::{
    parse_mkcalendar, parse_mkcol, parse_propfind, parse_proppatch, parse_report, DavResponse,
    Multistatus, PropStat, PropUpdate, PropValue, PropfindRequest, ReportRequest,
    ScheduleRecipientResponse, ScheduleResponse, XmlFilterTest, XmlMatchType, XmlPropFilter,
    NS_APPLE_ICAL, NS_CALDAV, NS_CARDDAV, NS_DAV,
};

use crate::auth::{parse_authorization_header, DavAuthBackend};
use crate::error::ServerError;
use crate::props;
use crate::AppState;

const DAV_CAPABILITIES: &str =
    "1, 2, 3, calendar-access, addressbook, calendar-auto-schedule, access-control, sync-collection";
const DAV_ALLOW_METHODS: &str =
    "OPTIONS, GET, HEAD, PUT, POST, DELETE, PROPFIND, PROPPATCH, REPORT, MKCALENDAR, MKCOL";

/// Simple health check endpoint.
pub async fn healthz() -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "service": "davbay"
    }))
}

/// RFC 6764 `.well-known/caldav` and `.well-known/carddav` permanent discovery redirect.
pub async fn well_known_redirect<S, A>(State(state): State<Arc<AppState<S, A>>>) -> Response {
    let target = format!("{}/", state.config.base_path.trim_end_matches('/'));
    let mut resp = StatusCode::MOVED_PERMANENTLY.into_response();
    if let Ok(val) = HeaderValue::from_str(&target) {
        resp.headers_mut().insert(header::LOCATION, val);
    }
    resp
}

fn options_response() -> Response {
    let mut resp = StatusCode::NO_CONTENT.into_response();
    resp.headers_mut()
        .insert("DAV", HeaderValue::from_static(DAV_CAPABILITIES));
    resp.headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static(DAV_ALLOW_METHODS));
    resp
}

fn multistatus_response(ms: &Multistatus) -> Result<Response, ServerError> {
    let xml = ms.to_xml()?;
    let mut resp = (StatusCode::MULTI_STATUS, xml).into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/xml; charset=utf-8"),
    );
    resp.headers_mut()
        .insert("DAV", HeaderValue::from_static(DAV_CAPABILITIES));
    Ok(resp)
}

fn parse_depth(headers: &HeaderMap) -> u8 {
    match headers
        .get("Depth")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
    {
        Some("0") => 0,
        _ => 1,
    }
}

async fn authenticate_principal<S: DavStore, A: DavAuthBackend>(
    state: &AppState<S, A>,
    headers: &HeaderMap,
) -> Result<Principal, ServerError> {
    let Some(creds) = parse_authorization_header(headers) else {
        return Err(ServerError::Unauthorized {
            realm: state.config.realm.clone(),
        });
    };
    let Some(username) = state.auth.authenticate(creds).await? else {
        return Err(ServerError::Unauthorized {
            realm: state.config.realm.clone(),
        });
    };
    state
        .store
        .get_principal_by_username(&username)
        .await
        .map_err(|_| ServerError::Unauthorized {
            realm: state.config.realm.clone(),
        })
}

async fn ensure_privilege<S: DavStore>(
    store: &S,
    collection_id: Uuid,
    actor_id: Uuid,
    required: AclPrivilege,
) -> Result<(), ServerError> {
    if store
        .check_privilege(collection_id, actor_id, required)
        .await?
    {
        Ok(())
    } else {
        Err(ServerError::Forbidden)
    }
}

async fn effective_privilege_names<S: DavStore>(
    store: &S,
    collection_id: Uuid,
    actor_id: Uuid,
) -> Result<Vec<String>, ServerError> {
    let mut out = Vec::new();
    for p in [
        AclPrivilege::Read,
        AclPrivilege::Write,
        AclPrivilege::WriteContent,
        AclPrivilege::WriteProperties,
        AclPrivilege::Bind,
        AclPrivilege::Unbind,
    ] {
        if store.check_privilege(collection_id, actor_id, p).await? {
            out.push(p.as_dav_name().to_owned());
        }
    }
    Ok(out)
}

/// Handler for `/dav` and `/dav/`.
pub async fn dav_root<S: DavStore, A: DavAuthBackend>(
    State(state): State<Arc<AppState<S, A>>>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ServerError> {
    if method == Method::OPTIONS {
        return Ok(options_response());
    }
    let actor = authenticate_principal(&state, &headers).await?;
    let base = state.config.base_path.trim_end_matches('/');

    match method.as_str() {
        "PROPFIND" => {
            let req = parse_propfind(&body)?;
            let ms = Multistatus::new(vec![props::root_response(base, &actor.username, &req)]);
            multistatus_response(&ms)
        }
        _ => Err(ServerError::MethodNotAllowed),
    }
}

/// Handler for `/dav/principals/{username}` and `/dav/principals/{username}/`.
pub async fn principal_resource<S: DavStore, A: DavAuthBackend>(
    State(state): State<Arc<AppState<S, A>>>,
    Path(username): Path<String>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ServerError> {
    if method == Method::OPTIONS {
        return Ok(options_response());
    }
    let _actor = authenticate_principal(&state, &headers).await?;
    let principal = state.store.get_principal_by_username(&username).await?;
    let base = state.config.base_path.trim_end_matches('/');

    match method.as_str() {
        "PROPFIND" => {
            let req = parse_propfind(&body)?;
            let ms = Multistatus::new(vec![props::principal_response(base, &principal, &req)]);
            multistatus_response(&ms)
        }
        _ => Err(ServerError::MethodNotAllowed),
    }
}

/// Handler for `/dav/calendars/{username}` and `/dav/calendars/{username}/`.
pub async fn calendar_home<S: DavStore, A: DavAuthBackend>(
    State(state): State<Arc<AppState<S, A>>>,
    Path(username): Path<String>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ServerError> {
    home_set_handler(
        state,
        username,
        CollectionKind::Calendar,
        method,
        headers,
        body,
    )
    .await
}

/// Handler for `/dav/addressbooks/{username}` and `/dav/addressbooks/{username}/`.
pub async fn addressbook_home<S: DavStore, A: DavAuthBackend>(
    State(state): State<Arc<AppState<S, A>>>,
    Path(username): Path<String>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ServerError> {
    home_set_handler(
        state,
        username,
        CollectionKind::Addressbook,
        method,
        headers,
        body,
    )
    .await
}

async fn home_set_handler<S: DavStore, A: DavAuthBackend>(
    state: Arc<AppState<S, A>>,
    username: String,
    kind: CollectionKind,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ServerError> {
    if method == Method::OPTIONS {
        return Ok(options_response());
    }
    let actor = authenticate_principal(&state, &headers).await?;
    let owner = state.store.get_principal_by_username(&username).await?;
    let base = state.config.base_path.trim_end_matches('/');

    match method.as_str() {
        "PROPFIND" => {
            let req = parse_propfind(&body)?;
            let depth = parse_depth(&headers);
            let mut responses = vec![props::home_set_response(base, &owner.username, kind, &req)];

            if depth >= 1 {
                let cols = state.store.list_collections(owner.id, kind).await?;
                for col in &cols {
                    if state
                        .store
                        .check_privilege(col.id, actor.id, AclPrivilege::Read)
                        .await?
                    {
                        let privs =
                            effective_privilege_names(&state.store, col.id, actor.id).await?;
                        responses.push(props::collection_response(
                            base,
                            &owner.username,
                            col,
                            &privs,
                            &req,
                        ));
                    }
                }
            }
            multistatus_response(&Multistatus::new(responses))
        }
        _ => Err(ServerError::MethodNotAllowed),
    }
}

/// Handler for `/dav/calendars/{username}/{slug}` and trailing slash.
pub async fn calendar_collection<S: DavStore, A: DavAuthBackend>(
    State(state): State<Arc<AppState<S, A>>>,
    Path((username, slug)): Path<(String, String)>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ServerError> {
    collection_handler(
        state,
        username,
        slug,
        CollectionKind::Calendar,
        method,
        headers,
        body,
    )
    .await
}

/// Handler for `/dav/addressbooks/{username}/{slug}` and trailing slash.
pub async fn addressbook_collection<S: DavStore, A: DavAuthBackend>(
    State(state): State<Arc<AppState<S, A>>>,
    Path((username, slug)): Path<(String, String)>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ServerError> {
    collection_handler(
        state,
        username,
        slug,
        CollectionKind::Addressbook,
        method,
        headers,
        body,
    )
    .await
}

async fn collection_handler<S: DavStore, A: DavAuthBackend>(
    state: Arc<AppState<S, A>>,
    username: String,
    slug: String,
    kind: CollectionKind,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ServerError> {
    if method == Method::OPTIONS {
        return Ok(options_response());
    }
    let actor = authenticate_principal(&state, &headers).await?;
    let owner = state.store.get_principal_by_username(&username).await?;
    let base = state.config.base_path.trim_end_matches('/');

    match method.as_str() {
        "MKCALENDAR" => {
            if kind != CollectionKind::Calendar {
                return Err(ServerError::MethodNotAllowed);
            }
            if actor.id != owner.id {
                return Err(ServerError::Forbidden);
            }
            let req = parse_mkcalendar(&body)?;
            let supported = if req.supported_components.is_empty() {
                vec!["VEVENT".into(), "VTODO".into()]
            } else {
                req.supported_components
            };
            state
                .store
                .create_collection(NewCollection {
                    owner_id: owner.id,
                    kind: CollectionKind::Calendar,
                    slug: slug.clone(),
                    display_name: req.display_name.unwrap_or(slug),
                    description: req.description,
                    color: req.color,
                    supported_components: supported,
                })
                .await?;
            Ok(StatusCode::CREATED.into_response())
        }
        "MKCOL" => {
            if actor.id != owner.id {
                return Err(ServerError::Forbidden);
            }
            let req = parse_mkcol(&body)?;
            let effective_kind = if req.is_calendar {
                CollectionKind::Calendar
            } else if req.is_addressbook {
                CollectionKind::Addressbook
            } else {
                kind
            };
            if effective_kind != kind {
                return Err(ServerError::BadRequest(
                    "MKCOL resourcetype does not match target home set".into(),
                ));
            }
            let supported = if kind == CollectionKind::Calendar {
                vec!["VEVENT".into(), "VTODO".into()]
            } else {
                Vec::new()
            };
            state
                .store
                .create_collection(NewCollection {
                    owner_id: owner.id,
                    kind,
                    slug: slug.clone(),
                    display_name: req.display_name.unwrap_or(slug),
                    description: req.description,
                    color: None,
                    supported_components: supported,
                })
                .await?;
            Ok(StatusCode::CREATED.into_response())
        }
        "PROPFIND" => {
            let col = state.store.get_collection(owner.id, kind, &slug).await?;
            ensure_privilege(&state.store, col.id, actor.id, AclPrivilege::Read).await?;
            let req = parse_propfind(&body)?;
            let depth = parse_depth(&headers);
            let privs = effective_privilege_names(&state.store, col.id, actor.id).await?;
            let mut responses = vec![props::collection_response(
                base,
                &owner.username,
                &col,
                &privs,
                &req,
            )];

            if depth >= 1 {
                let objs = state.store.list_objects(col.id).await?;
                for obj in &objs {
                    responses.push(props::object_response(
                        base,
                        &owner.username,
                        kind,
                        &col.slug,
                        obj,
                        &req,
                    ));
                }
            }
            multistatus_response(&Multistatus::new(responses))
        }
        "PROPPATCH" => {
            let col = state.store.get_collection(owner.id, kind, &slug).await?;
            ensure_privilege(
                &state.store,
                col.id,
                actor.id,
                AclPrivilege::WriteProperties,
            )
            .await?;
            let req = parse_proppatch(&body)?;
            let mut patch = CollectionPatch::default();
            let mut updated_props = Vec::new();
            let mut failed_props = Vec::new();

            for update in req.updates {
                match update {
                    PropUpdate::Set(pname, val) => {
                        match (pname.namespace.as_str(), pname.local_name.as_str()) {
                            (NS_DAV, "displayname") => {
                                patch.display_name = Some(val);
                                updated_props.push(PropValue::Empty(pname));
                            }
                            (NS_CALDAV, "calendar-description")
                            | (NS_CARDDAV, "addressbook-description") => {
                                patch.description = Some(Some(val));
                                updated_props.push(PropValue::Empty(pname));
                            }
                            (NS_APPLE_ICAL, "calendar-color") => {
                                patch.color = Some(Some(val));
                                updated_props.push(PropValue::Empty(pname));
                            }
                            _ => failed_props.push(pname),
                        }
                    }
                    PropUpdate::Remove(pname) => {
                        match (pname.namespace.as_str(), pname.local_name.as_str()) {
                            (NS_CALDAV, "calendar-description")
                            | (NS_CARDDAV, "addressbook-description") => {
                                patch.description = Some(None);
                                updated_props.push(PropValue::Empty(pname));
                            }
                            (NS_APPLE_ICAL, "calendar-color") => {
                                patch.color = Some(None);
                                updated_props.push(PropValue::Empty(pname));
                            }
                            _ => failed_props.push(pname),
                        }
                    }
                }
            }

            state.store.update_collection(col.id, patch).await?;
            let href = format!(
                "{base}/{}/{}/{}/",
                kind.path_segment(),
                owner.username,
                col.slug
            );
            let mut propstats = Vec::new();
            if !updated_props.is_empty() {
                propstats.push(PropStat::ok(updated_props));
            }
            if !failed_props.is_empty() {
                propstats.push(PropStat {
                    props: failed_props.into_iter().map(PropValue::Empty).collect(),
                    status: "HTTP/1.1 403 Forbidden".into(),
                });
            }
            multistatus_response(&Multistatus::new(vec![DavResponse::with_propstats(
                href, propstats,
            )]))
        }
        "REPORT" => {
            let col = state.store.get_collection(owner.id, kind, &slug).await?;
            ensure_privilege(&state.store, col.id, actor.id, AclPrivilege::Read).await?;
            let report = parse_report(&body)?;
            handle_report(&state.store, base, &owner.username, &col, report).await
        }
        "DELETE" => {
            if actor.id != owner.id {
                return Err(ServerError::Forbidden);
            }
            let col = state.store.get_collection(owner.id, kind, &slug).await?;
            state.store.delete_collection(col.id).await?;
            Ok(StatusCode::NO_CONTENT.into_response())
        }
        _ => Err(ServerError::MethodNotAllowed),
    }
}

fn convert_xml_test(t: XmlFilterTest) -> FilterTest {
    match t {
        XmlFilterTest::AnyOf => FilterTest::AnyOf,
        XmlFilterTest::AllOf => FilterTest::AllOf,
    }
}

fn convert_xml_match_type(mt: XmlMatchType) -> MatchType {
    match mt {
        XmlMatchType::Contains => MatchType::Contains,
        XmlMatchType::Equals => MatchType::Equals,
        XmlMatchType::StartsWith => MatchType::StartsWith,
        XmlMatchType::EndsWith => MatchType::EndsWith,
    }
}

fn convert_xml_prop_filter(pf: &XmlPropFilter) -> PropFilter {
    PropFilter {
        name: pf.name.clone(),
        test: convert_xml_test(pf.test),
        is_not_defined: pf.is_not_defined,
        param_filters: pf
            .param_filters
            .iter()
            .map(|p| ParamFilter {
                name: p.name.clone(),
                is_not_defined: p.is_not_defined,
                text_match: p.text_match.as_ref().map(|tm| TextMatch {
                    value: tm.value.clone(),
                    match_type: convert_xml_match_type(tm.match_type),
                    negate_condition: tm.negate_condition,
                    case_sensitive: tm
                        .collation
                        .as_deref()
                        .is_some_and(|c| c.eq_ignore_ascii_case("i;octet")),
                }),
            })
            .collect(),
        text_matches: pf
            .text_matches
            .iter()
            .map(|tm| TextMatch {
                value: tm.value.clone(),
                match_type: convert_xml_match_type(tm.match_type),
                negate_condition: tm.negate_condition,
                case_sensitive: tm
                    .collation
                    .as_deref()
                    .is_some_and(|c| c.eq_ignore_ascii_case("i;octet")),
            })
            .collect(),
    }
}

fn cal_matches_prop_filters(
    cal: &ICalendar,
    component_filter: Option<&str>,
    prop_filters: &[XmlPropFilter],
) -> bool {
    if prop_filters.is_empty() {
        return true;
    }
    let target = component_filter.map(ComponentKind::from_name);
    let comps: Vec<_> = cal
        .components
        .iter()
        .filter(|c| match &target {
            Some(k) => &c.kind == k,
            None => matches!(
                c.kind,
                ComponentKind::VEvent | ComponentKind::VTodo | ComponentKind::VJournal
            ),
        })
        .collect();

    comps.iter().any(|comp| {
        prop_filters.iter().all(|pf| {
            let props: Vec<_> = comp.properties_named(&pf.name).collect();
            if pf.is_not_defined {
                return props.is_empty();
            }
            if props.is_empty() {
                return false;
            }
            if pf.text_matches.is_empty() {
                return true;
            }
            props.iter().any(|prop| {
                pf.text_matches.iter().all(|tm| {
                    let matcher = TextMatch {
                        value: tm.value.clone(),
                        match_type: convert_xml_match_type(tm.match_type),
                        negate_condition: tm.negate_condition,
                        case_sensitive: tm
                            .collation
                            .as_deref()
                            .is_some_and(|c| c.eq_ignore_ascii_case("i;octet")),
                    };
                    matcher.matches(&prop.value)
                })
            })
        })
    })
}

async fn handle_report<S: DavStore>(
    store: &S,
    base: &str,
    username: &str,
    col: &davbay_store::Collection,
    report: ReportRequest,
) -> Result<Response, ServerError> {
    match report {
        ReportRequest::CalendarQuery {
            props: req_props,
            filter,
        } => {
            let objs = store.list_objects(col.id).await?;
            let start = filter
                .time_range
                .as_ref()
                .and_then(|tr| tr.start.as_deref())
                .and_then(parse_ical_datetime);
            let end = filter
                .time_range
                .as_ref()
                .and_then(|tr| tr.end.as_deref())
                .and_then(parse_ical_datetime);

            let prop_req = if req_props.is_empty() {
                PropfindRequest::AllProp
            } else {
                PropfindRequest::Prop(req_props)
            };

            let mut responses = Vec::new();
            for obj in &objs {
                let matches = ICalendar::parse(&obj.data).is_ok_and(|cal| {
                    cal.matches_time_range(filter.component.as_deref(), start, end)
                        && cal_matches_prop_filters(
                            &cal,
                            filter.component.as_deref(),
                            &filter.prop_filters,
                        )
                });
                if matches {
                    responses.push(props::object_response(
                        base, username, col.kind, &col.slug, obj, &prop_req,
                    ));
                }
            }
            multistatus_response(&Multistatus::new(responses))
        }
        ReportRequest::FreeBusyQuery { time_range } => {
            let start = time_range
                .start
                .as_deref()
                .and_then(parse_ical_datetime)
                .ok_or_else(|| {
                    ServerError::BadRequest("free-busy-query requires valid start time".into())
                })?;
            let end = time_range
                .end
                .as_deref()
                .and_then(parse_ical_datetime)
                .ok_or_else(|| {
                    ServerError::BadRequest("free-busy-query requires valid end time".into())
                })?;

            let objs = store.list_objects(col.id).await?;
            let cals: Vec<ICalendar> = objs
                .iter()
                .filter_map(|o| ICalendar::parse(&o.data).ok())
                .collect();
            let fb = build_free_busy_calendar(&cals, start, end, None, None, None);
            let mut resp = (StatusCode::OK, fb.to_ical_string()).into_response();
            resp.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/calendar; charset=utf-8"),
            );
            Ok(resp)
        }
        ReportRequest::CalendarMultiget {
            props: req_props,
            hrefs,
        }
        | ReportRequest::AddressbookMultiget {
            props: req_props,
            hrefs,
        } => {
            let prop_req = if req_props.is_empty() {
                PropfindRequest::AllProp
            } else {
                PropfindRequest::Prop(req_props)
            };
            let mut responses = Vec::new();
            for href in hrefs {
                let name = href.rsplit('/').next().unwrap_or(&href);
                if let Ok(obj) = store.get_object(col.id, name).await {
                    responses.push(props::object_response(
                        base, username, col.kind, &col.slug, &obj, &prop_req,
                    ));
                } else {
                    responses.push(DavResponse::with_status(href, "HTTP/1.1 404 Not Found"));
                }
            }
            multistatus_response(&Multistatus::new(responses))
        }
        ReportRequest::AddressbookQuery {
            props: req_props,
            filter,
        } => {
            let objs = store.list_objects(col.id).await?;
            let prop_req = if req_props.is_empty() {
                PropfindRequest::AllProp
            } else {
                PropfindRequest::Prop(req_props)
            };
            let card_filter = CardFilter {
                test: convert_xml_test(filter.test),
                prop_filters: filter
                    .prop_filters
                    .iter()
                    .map(convert_xml_prop_filter)
                    .collect(),
            };

            let mut responses = Vec::new();
            for obj in &objs {
                let matches = VCard::parse(&obj.data)
                    .is_ok_and(|card| card.matches_card_filter(&card_filter));
                if matches {
                    responses.push(props::object_response(
                        base, username, col.kind, &col.slug, obj, &prop_req,
                    ));
                }
            }
            multistatus_response(&Multistatus::new(responses))
        }
        ReportRequest::SyncCollection {
            sync_token,
            limit,
            props: req_props,
            ..
        } => {
            let since = match sync_token {
                None => None,
                Some(ref raw) if raw.is_empty() => None,
                Some(ref raw) => {
                    let rev = parse_sync_token(raw).ok_or(ServerError::PreconditionFailed)?;
                    Some(rev)
                }
            };
            let (current_rev, mut changes) = store.changes_since(col.id, since).await?;
            if let Some(max) = limit {
                changes.truncate(max);
            }
            let prop_req = if req_props.is_empty() {
                PropfindRequest::AllProp
            } else {
                PropfindRequest::Prop(req_props)
            };
            let mut responses = Vec::with_capacity(changes.len());
            for change in changes {
                if change.deleted {
                    let href = format!(
                        "{base}/{}/{username}/{}/{}",
                        col.kind.path_segment(),
                        col.slug,
                        change.href_name
                    );
                    responses.push(DavResponse::with_status(href, "HTTP/1.1 404 Not Found"));
                } else if let Some(ref obj) = change.object {
                    responses.push(props::object_response(
                        base, username, col.kind, &col.slug, obj, &prop_req,
                    ));
                }
            }
            let ms = Multistatus::new(responses).with_sync_token(format_sync_token(current_rev));
            multistatus_response(&ms)
        }
    }
}

/// Handler for `/dav/calendars/{username}/{slug}/{object}`.
pub async fn calendar_object<S: DavStore, A: DavAuthBackend>(
    State(state): State<Arc<AppState<S, A>>>,
    Path((username, slug, object)): Path<(String, String, String)>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ServerError> {
    object_handler(
        state,
        username,
        slug,
        object,
        CollectionKind::Calendar,
        method,
        headers,
        body,
    )
    .await
}

/// Handler for `/dav/addressbooks/{username}/{slug}/{object}`.
pub async fn addressbook_object<S: DavStore, A: DavAuthBackend>(
    State(state): State<Arc<AppState<S, A>>>,
    Path((username, slug, object)): Path<(String, String, String)>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ServerError> {
    object_handler(
        state,
        username,
        slug,
        object,
        CollectionKind::Addressbook,
        method,
        headers,
        body,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn object_handler<S: DavStore, A: DavAuthBackend>(
    state: Arc<AppState<S, A>>,
    username: String,
    slug: String,
    object_name: String,
    kind: CollectionKind,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ServerError> {
    if method == Method::OPTIONS {
        return Ok(options_response());
    }
    let actor = authenticate_principal(&state, &headers).await?;
    let owner = state.store.get_principal_by_username(&username).await?;
    let col = state.store.get_collection(owner.id, kind, &slug).await?;

    match method.as_str() {
        "GET" | "HEAD" => {
            ensure_privilege(&state.store, col.id, actor.id, AclPrivilege::Read).await?;
            let obj = state.store.get_object(col.id, &object_name).await?;
            let body_out = if method == Method::HEAD {
                String::new()
            } else {
                obj.data.clone()
            };
            let mut resp = (StatusCode::OK, body_out).into_response();
            if let Ok(ct) = HeaderValue::from_str(&obj.content_type) {
                resp.headers_mut().insert(header::CONTENT_TYPE, ct);
            }
            if let Ok(et) = HeaderValue::from_str(&obj.etag) {
                resp.headers_mut().insert(header::ETAG, et);
            }
            Ok(resp)
        }
        "PUT" => {
            ensure_privilege(&state.store, col.id, actor.id, AclPrivilege::WriteContent).await?;
            let text = std::str::from_utf8(&body)
                .map_err(|e| ServerError::BadRequest(format!("invalid UTF-8 body: {e}")))?
                .to_owned();

            let (uid, content_type, summary, component_kind, dtstart, dtend) = match kind {
                CollectionKind::Calendar => {
                    let cal = ICalendar::parse(&text)
                        .map_err(|e| ServerError::BadRequest(format!("invalid iCalendar: {e}")))?;
                    let uid = cal.uid().unwrap_or(&object_name).to_owned();
                    (
                        uid,
                        "text/calendar; charset=utf-8".to_owned(),
                        cal.summary().map(str::to_owned),
                        cal.primary_component_kind().map(str::to_owned),
                        cal.dtstart_utc(),
                        cal.dtend_utc(),
                    )
                }
                CollectionKind::Addressbook => {
                    let card = VCard::parse(&text)
                        .map_err(|e| ServerError::BadRequest(format!("invalid vCard: {e}")))?;
                    let uid = card.uid().unwrap_or(&object_name).to_owned();
                    (
                        uid,
                        "text/vcard; charset=utf-8".to_owned(),
                        card.fn_name().map(str::to_owned),
                        Some("VCARD".to_owned()),
                        None,
                        None,
                    )
                }
            };

            let condition = if headers
                .get(header::IF_NONE_MATCH)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|s| s.trim() == "*")
            {
                PutCondition::IfNoneMatchAny
            } else if let Some(expected) =
                headers.get(header::IF_MATCH).and_then(|v| v.to_str().ok())
            {
                PutCondition::IfMatch(expected.to_owned())
            } else {
                PutCondition::None
            };

            let outcome = state
                .store
                .put_object(
                    NewObject {
                        collection_id: col.id,
                        href_name: object_name,
                        uid,
                        content_type,
                        data: text,
                        summary,
                        component_kind,
                        dtstart,
                        dtend,
                    },
                    condition,
                )
                .await?;

            let (status, etag) = match outcome {
                PutOutcome::Created(obj) => (StatusCode::CREATED, obj.etag),
                PutOutcome::Updated(obj) => (StatusCode::NO_CONTENT, obj.etag),
            };
            let mut resp = status.into_response();
            if let Ok(et) = HeaderValue::from_str(&etag) {
                resp.headers_mut().insert(header::ETAG, et);
            }
            Ok(resp)
        }
        "DELETE" => {
            ensure_privilege(&state.store, col.id, actor.id, AclPrivilege::Unbind).await?;
            let if_match = headers.get(header::IF_MATCH).and_then(|v| v.to_str().ok());
            state
                .store
                .delete_object(col.id, &object_name, if_match)
                .await?;
            Ok(StatusCode::NO_CONTENT.into_response())
        }
        _ => Err(ServerError::MethodNotAllowed),
    }
}

/// Handler for RFC 6638 scheduling inbox (`/dav/principals/{username}/inbox/`).
pub async fn schedule_inbox<S: DavStore, A: DavAuthBackend>(
    State(state): State<Arc<AppState<S, A>>>,
    Path(username): Path<String>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ServerError> {
    if method == Method::OPTIONS {
        return Ok(options_response());
    }
    let actor = authenticate_principal(&state, &headers).await?;
    let owner = state.store.get_principal_by_username(&username).await?;
    if actor.id != owner.id {
        return Err(ServerError::Forbidden);
    }
    let base = state.config.base_path.trim_end_matches('/');

    match method.as_str() {
        "PROPFIND" => {
            let req = parse_propfind(&body)?;
            let depth = parse_depth(&headers);
            let mut responses = vec![props::schedule_box_response(
                base,
                &owner.username,
                ScheduleBoxKind::Inbox,
                &req,
            )];
            if depth >= 1 {
                let msgs = state
                    .store
                    .list_schedule_messages(owner.id, ScheduleBoxKind::Inbox)
                    .await?;
                for msg in &msgs {
                    responses.push(props::schedule_message_response(
                        base,
                        &owner.username,
                        msg,
                        &req,
                    ));
                }
            }
            multistatus_response(&Multistatus::new(responses))
        }
        _ => Err(ServerError::MethodNotAllowed),
    }
}

/// Handler for a single RFC 6638 inbox message (`/dav/principals/{username}/inbox/{msg_id}`).
pub async fn schedule_inbox_item<S: DavStore, A: DavAuthBackend>(
    State(state): State<Arc<AppState<S, A>>>,
    Path((username, msg_id)): Path<(String, String)>,
    method: Method,
    headers: HeaderMap,
) -> Result<Response, ServerError> {
    if method == Method::OPTIONS {
        return Ok(options_response());
    }
    let actor = authenticate_principal(&state, &headers).await?;
    let owner = state.store.get_principal_by_username(&username).await?;
    if actor.id != owner.id {
        return Err(ServerError::Forbidden);
    }
    let id = Uuid::parse_str(msg_id.trim_end_matches(".ics"))
        .map_err(|_| ServerError::BadRequest("invalid schedule message id".into()))?;

    match method.as_str() {
        "GET" | "HEAD" => {
            let msg = state
                .store
                .get_schedule_message(owner.id, ScheduleBoxKind::Inbox, id)
                .await?;
            let out = if method == Method::HEAD {
                String::new()
            } else {
                msg.data
            };
            let mut resp = (StatusCode::OK, out).into_response();
            resp.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/calendar; charset=utf-8"),
            );
            if let Ok(et) = HeaderValue::from_str(&msg.etag) {
                resp.headers_mut().insert(header::ETAG, et);
            }
            Ok(resp)
        }
        "DELETE" => {
            state
                .store
                .delete_schedule_message(owner.id, ScheduleBoxKind::Inbox, id)
                .await?;
            Ok(StatusCode::NO_CONTENT.into_response())
        }
        _ => Err(ServerError::MethodNotAllowed),
    }
}

/// Handler for RFC 6638 scheduling outbox (`/dav/principals/{username}/outbox/`).
///
/// Supports `POST` for free-busy requests (`VFREEBUSY`) and iTIP `REQUEST`/`REPLY`/`CANCEL`
/// delivery to local principals' inboxes.
pub async fn schedule_outbox<S: DavStore, A: DavAuthBackend>(
    State(state): State<Arc<AppState<S, A>>>,
    Path(username): Path<String>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, ServerError> {
    if method == Method::OPTIONS {
        return Ok(options_response());
    }
    let actor = authenticate_principal(&state, &headers).await?;
    let owner = state.store.get_principal_by_username(&username).await?;
    if actor.id != owner.id {
        return Err(ServerError::Forbidden);
    }
    let base = state.config.base_path.trim_end_matches('/');

    match method.as_str() {
        "PROPFIND" => {
            let req = parse_propfind(&body)?;
            let ms = Multistatus::new(vec![props::schedule_box_response(
                base,
                &owner.username,
                ScheduleBoxKind::Outbox,
                &req,
            )]);
            multistatus_response(&ms)
        }
        "POST" => {
            let text = std::str::from_utf8(&body)
                .map_err(|e| ServerError::BadRequest(format!("invalid UTF-8 body: {e}")))?
                .to_owned();
            let cal = ICalendar::parse(&text)
                .map_err(|e| ServerError::BadRequest(format!("invalid iTIP iCalendar: {e}")))?;

            let itip_method = cal.method().unwrap_or("REQUEST").to_ascii_uppercase();
            let uid = cal
                .uid()
                .map_or_else(|| Uuid::new_v4().to_string(), str::to_owned);
            let sender = cal
                .organizer()
                .map_or_else(|| format!("mailto:{}", owner.email), str::to_owned);

            // Collect recipients from RFC 6638 Recipient header or ATTENDEE properties.
            let mut recipients: Vec<String> = headers
                .get_all("Recipient")
                .iter()
                .filter_map(|v| v.to_str().ok())
                .flat_map(|s| s.split(','))
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect();

            if recipients.is_empty() {
                recipients = cal.attendees().into_iter().map(str::to_owned).collect();
            }
            if recipients.is_empty() {
                return Err(ServerError::BadRequest(
                    "scheduling POST requires at least one Recipient or ATTENDEE".into(),
                ));
            }

            let is_freebusy = cal
                .primary_component()
                .is_some_and(|c| c.kind == ComponentKind::VFreeBusy);

            let mut results = Vec::with_capacity(recipients.len());

            for recip_raw in recipients {
                let email = strip_mailto(&recip_raw);
                let Ok(target_principal) = state.store.get_principal_by_email(email).await else {
                    results.push(ScheduleRecipientResponse {
                        recipient_href: recip_raw,
                        request_status: "3.7;Invalid Calendar User".into(),
                        calendar_data: None,
                    });
                    continue;
                };

                if is_freebusy {
                    let start = cal.dtstart_utc().ok_or_else(|| {
                        ServerError::BadRequest("VFREEBUSY requires DTSTART".into())
                    })?;
                    let end = cal.dtend_utc().ok_or_else(|| {
                        ServerError::BadRequest("VFREEBUSY requires DTEND".into())
                    })?;

                    let target_cals = state
                        .store
                        .list_collections(target_principal.id, CollectionKind::Calendar)
                        .await?;
                    let mut parsed_cals = Vec::new();
                    for c in target_cals {
                        if let Ok(objs) = state.store.list_objects(c.id).await {
                            for o in objs {
                                if let Ok(parsed) = ICalendar::parse(&o.data) {
                                    parsed_cals.push(parsed);
                                }
                            }
                        }
                    }

                    let fb_cal = build_free_busy_calendar(
                        &parsed_cals,
                        start,
                        end,
                        Some(&sender),
                        Some(&recip_raw),
                        Some(&uid),
                    );
                    results.push(ScheduleRecipientResponse {
                        recipient_href: recip_raw,
                        request_status: "2.0;Success".into(),
                        calendar_data: Some(fb_cal.to_ical_string()),
                    });
                } else {
                    // Deliver iTIP REQUEST / REPLY / CANCEL to recipient's inbox.
                    state
                        .store
                        .create_schedule_message(NewScheduleMessage {
                            principal_id: target_principal.id,
                            box_kind: ScheduleBoxKind::Inbox,
                            sender: sender.clone(),
                            recipient: recip_raw.clone(),
                            method: itip_method.clone(),
                            uid: uid.clone(),
                            data: text.clone(),
                        })
                        .await?;
                    results.push(ScheduleRecipientResponse {
                        recipient_href: recip_raw,
                        request_status: "2.0;Success".into(),
                        calendar_data: None,
                    });
                }
            }

            let xml = ScheduleResponse { responses: results }.to_xml()?;
            let mut resp = (StatusCode::OK, xml).into_response();
            resp.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/xml; charset=utf-8"),
            );
            Ok(resp)
        }
        _ => Err(ServerError::MethodNotAllowed),
    }
}

fn strip_mailto(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("mailto:") {
        &trimmed[7..]
    } else {
        trimmed
    }
}

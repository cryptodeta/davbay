use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use davbay_formats::{parse_ical_datetime, ICalendar, VCard};
use davbay_store::{
    format_sync_token, parse_sync_token, AclPrivilege, CollectionKind, CollectionPatch, DavStore,
    NewCollection, NewObject, Principal, PutCondition, PutOutcome,
};
use davbay_xml::{
    parse_mkcalendar, parse_mkcol, parse_propfind, parse_proppatch, parse_report, DavResponse,
    Multistatus, PropStat, PropUpdate, PropValue, PropfindRequest, ReportRequest, NS_APPLE_ICAL,
    NS_CALDAV, NS_CARDDAV, NS_DAV,
};

use crate::auth::{parse_authorization_header, Authenticator};
use crate::error::ServerError;
use crate::props;
use crate::AppState;

const DAV_CAPABILITIES: &str = "1, 2, 3, calendar-access, addressbook, sync-collection";
const DAV_ALLOW_METHODS: &str =
    "OPTIONS, GET, HEAD, PUT, DELETE, PROPFIND, PROPPATCH, REPORT, MKCALENDAR, MKCOL";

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

async fn authenticate_principal<S: DavStore, A: Authenticator>(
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

/// Handler for `/dav` and `/dav/`.
pub async fn dav_root<S: DavStore, A: Authenticator>(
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

/// Handler for `/dav/principals/{username}/`.
pub async fn principal_resource<S: DavStore, A: Authenticator>(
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
    if actor.username != username {
        return Err(ServerError::Forbidden);
    }
    let base = state.config.base_path.trim_end_matches('/');

    match method.as_str() {
        "PROPFIND" => {
            let req = parse_propfind(&body)?;
            let ms = Multistatus::new(vec![props::principal_response(base, &actor, &req)]);
            multistatus_response(&ms)
        }
        _ => Err(ServerError::MethodNotAllowed),
    }
}

/// Handler for `/dav/calendars/{username}/`.
pub async fn calendar_home<S: DavStore, A: Authenticator>(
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

/// Handler for `/dav/addressbooks/{username}/`.
pub async fn addressbook_home<S: DavStore, A: Authenticator>(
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

async fn home_set_handler<S: DavStore, A: Authenticator>(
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
    if actor.id != owner.id {
        return Err(ServerError::Forbidden);
    }
    let base = state.config.base_path.trim_end_matches('/');

    match method.as_str() {
        "PROPFIND" => {
            let req = parse_propfind(&body)?;
            let depth = parse_depth(&headers);
            let mut responses = vec![props::home_set_response(base, &owner.username, kind, &req)];
            if depth >= 1 {
                let cols = state.store.list_collections(owner.id, kind).await?;
                for col in &cols {
                    responses.push(props::collection_response(base, &owner.username, col, &req));
                }
            }
            multistatus_response(&Multistatus::new(responses))
        }
        _ => Err(ServerError::MethodNotAllowed),
    }
}

/// Handler for `/dav/calendars/{username}/{slug}/`.
pub async fn calendar_collection<S: DavStore, A: Authenticator>(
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

/// Handler for `/dav/addressbooks/{username}/{slug}/`.
pub async fn addressbook_collection<S: DavStore, A: Authenticator>(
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

async fn collection_handler<S: DavStore, A: Authenticator>(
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
            let parsed = parse_mkcalendar(&body)?;
            state
                .store
                .create_collection(NewCollection {
                    owner_id: owner.id,
                    kind: CollectionKind::Calendar,
                    slug: slug.clone(),
                    display_name: parsed.display_name.unwrap_or(slug),
                    description: parsed.description,
                    color: parsed.color,
                    supported_components: parsed.supported_components,
                })
                .await?;
            Ok(StatusCode::CREATED.into_response())
        }
        "MKCOL" => {
            if actor.id != owner.id {
                return Err(ServerError::Forbidden);
            }
            let parsed = parse_mkcol(&body)?;
            let target_kind = if parsed.is_addressbook {
                CollectionKind::Addressbook
            } else if parsed.is_calendar {
                CollectionKind::Calendar
            } else {
                kind
            };
            state
                .store
                .create_collection(NewCollection {
                    owner_id: owner.id,
                    kind: target_kind,
                    slug: slug.clone(),
                    display_name: parsed.display_name.unwrap_or(slug),
                    description: parsed.description,
                    color: None,
                    supported_components: Vec::new(),
                })
                .await?;
            Ok(StatusCode::CREATED.into_response())
        }
        "PROPFIND" => {
            let col = state.store.get_collection(owner.id, kind, &slug).await?;
            ensure_privilege(&state.store, col.id, actor.id, AclPrivilege::Read).await?;
            let req = parse_propfind(&body)?;
            let depth = parse_depth(&headers);
            let mut responses = vec![props::collection_response(
                base,
                &owner.username,
                &col,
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
            for upd in req.updates {
                match upd {
                    PropUpdate::Set(pname, val) => {
                        match (pname.namespace.as_str(), pname.local_name.as_str()) {
                            (NS_DAV, "displayname") => patch.display_name = Some(val),
                            (NS_CALDAV, "calendar-description")
                            | (NS_CARDDAV, "addressbook-description") => {
                                patch.description = Some(Some(val));
                            }
                            (NS_APPLE_ICAL, "calendar-color") => patch.color = Some(Some(val)),
                            _ => {}
                        }
                        updated_props.push(PropValue::Empty(pname));
                    }
                    PropUpdate::Remove(pname) => {
                        match (pname.namespace.as_str(), pname.local_name.as_str()) {
                            (NS_CALDAV, "calendar-description")
                            | (NS_CARDDAV, "addressbook-description") => {
                                patch.description = Some(None);
                            }
                            (NS_APPLE_ICAL, "calendar-color") => patch.color = Some(None),
                            _ => {}
                        }
                        updated_props.push(PropValue::Empty(pname));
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
            let ms = Multistatus::new(vec![DavResponse::with_propstats(
                href,
                vec![PropStat::ok(updated_props)],
            )]);
            multistatus_response(&ms)
        }
        "REPORT" => {
            let col = state.store.get_collection(owner.id, kind, &slug).await?;
            ensure_privilege(&state.store, col.id, actor.id, AclPrivilege::Read).await?;
            let report = parse_report(&body)?;
            handle_report(&state.store, base, &owner.username, &col, report).await
        }
        "DELETE" => {
            let col = state.store.get_collection(owner.id, kind, &slug).await?;
            ensure_privilege(&state.store, col.id, actor.id, AclPrivilege::Unbind).await?;
            state.store.delete_collection(col.id).await?;
            Ok(StatusCode::NO_CONTENT.into_response())
        }
        _ => Err(ServerError::MethodNotAllowed),
    }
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
            let start = filter
                .time_range
                .as_ref()
                .and_then(|tr| tr.start.as_deref())
                .map(parse_ical_datetime)
                .transpose()?;
            let end = filter
                .time_range
                .as_ref()
                .and_then(|tr| tr.end.as_deref())
                .map(parse_ical_datetime)
                .transpose()?;

            let objs = store.list_objects(col.id).await?;
            let prop_req = if req_props.is_empty() {
                PropfindRequest::AllProp
            } else {
                PropfindRequest::Prop(req_props)
            };
            let mut responses = Vec::new();
            for obj in &objs {
                let matches = ICalendar::parse(&obj.data)
                    .is_ok_and(|cal| cal.matches_filter(filter.component.as_deref(), start, end));
                if matches {
                    responses.push(props::object_response(
                        base, username, col.kind, &col.slug, obj, &prop_req,
                    ));
                }
            }
            multistatus_response(&Multistatus::new(responses))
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
            let mut responses = Vec::new();
            for obj in &objs {
                let matches = VCard::parse(&obj.data).is_ok_and(|card| {
                    card.matches_filter(filter.prop_name.as_deref(), filter.text_match.as_deref())
                });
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
pub async fn calendar_object<S: DavStore, A: Authenticator>(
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
pub async fn addressbook_object<S: DavStore, A: Authenticator>(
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
async fn object_handler<S: DavStore, A: Authenticator>(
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
                    let cal = ICalendar::parse(&text)?;
                    let primary = cal.primary_component();
                    let uid = cal
                        .primary_uid()
                        .map_or_else(|| object_name.clone(), ToOwned::to_owned);
                    (
                        uid,
                        "text/calendar; charset=utf-8".to_owned(),
                        primary.and_then(|c| c.summary.clone()),
                        primary.map(|c| c.kind.as_str().to_owned()),
                        primary.and_then(|c| c.dtstart),
                        primary.and_then(|c| c.dtend),
                    )
                }
                CollectionKind::Addressbook => {
                    let card = VCard::parse(&text)?;
                    let uid = card.uid.unwrap_or_else(|| object_name.clone());
                    (
                        uid,
                        "text/vcard; charset=utf-8".to_owned(),
                        Some(card.fn_name),
                        Some("VCARD".to_owned()),
                        None,
                        None,
                    )
                }
            };

            let condition = extract_put_condition(&headers);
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
                PutOutcome::Created(o) => (StatusCode::CREATED, o.etag),
                PutOutcome::Updated(o) => (StatusCode::NO_CONTENT, o.etag),
            };
            let mut resp = status.into_response();
            if let Ok(et) = HeaderValue::from_str(&etag) {
                resp.headers_mut().insert(header::ETAG, et);
            }
            Ok(resp)
        }
        "DELETE" => {
            ensure_privilege(&state.store, col.id, actor.id, AclPrivilege::Unbind).await?;
            let if_match = headers
                .get(header::IF_MATCH)
                .and_then(|v| v.to_str().ok())
                .map(str::trim);
            state
                .store
                .delete_object(col.id, &object_name, if_match)
                .await?;
            Ok(StatusCode::NO_CONTENT.into_response())
        }
        _ => Err(ServerError::MethodNotAllowed),
    }
}

fn extract_put_condition(headers: &HeaderMap) -> PutCondition {
    if let Some(inm) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    {
        if inm.trim() == "*" {
            return PutCondition::IfNoneMatchAny;
        }
    }
    if let Some(im) = headers.get(header::IF_MATCH).and_then(|v| v.to_str().ok()) {
        return PutCondition::IfMatch(im.trim().to_owned());
    }
    PutCondition::None
}

async fn ensure_privilege<S: DavStore>(
    store: &S,
    collection_id: uuid::Uuid,
    principal_id: uuid::Uuid,
    privilege: AclPrivilege,
) -> Result<(), ServerError> {
    if store
        .check_privilege(collection_id, principal_id, privilege)
        .await?
    {
        Ok(())
    } else {
        Err(ServerError::Forbidden)
    }
}

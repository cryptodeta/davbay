use davbay_store::{
    format_sync_token, Collection, CollectionKind, DavObject, Principal, ScheduleBoxKind,
    ScheduleMessage,
};
use davbay_xml::{
    DavResponse, PropStat, PropValue, PropertyName, PropfindRequest, ResourceTypeKind,
    NS_APPLE_ICAL, NS_CALDAV, NS_CARDDAV, NS_CS, NS_DAV,
};

fn build_propstats<F>(
    req: &PropfindRequest,
    defaults: &[PropertyName],
    mut resolve: F,
) -> Vec<PropStat>
where
    F: FnMut(&PropertyName) -> Option<PropValue>,
{
    let requested: Vec<PropertyName> = match req {
        PropfindRequest::AllProp => defaults.to_vec(),
        PropfindRequest::PropName => {
            let empty_props = defaults.iter().cloned().map(PropValue::Empty).collect();
            return vec![PropStat::ok(empty_props)];
        }
        PropfindRequest::Prop(list) => list.clone(),
    };

    let mut found = Vec::new();
    let mut missing = Vec::new();

    for pname in requested {
        if let Some(val) = resolve(&pname) {
            found.push(val);
        } else {
            missing.push(pname);
        }
    }

    let mut out = Vec::new();
    if !found.is_empty() {
        out.push(PropStat::ok(found));
    }
    if !missing.is_empty() {
        out.push(PropStat::not_found(missing));
    }
    out
}

/// Build a `PROPFIND` response for the WebDAV root (`/dav/`).
pub fn root_response(base: &str, username: &str, req: &PropfindRequest) -> DavResponse {
    let href = format!("{base}/");
    let principal_href = format!("{base}/principals/{username}/");
    let defaults = [
        PropertyName::dav("resourcetype"),
        PropertyName::dav("current-user-principal"),
        PropertyName::dav("displayname"),
    ];

    let stats = build_propstats(req, &defaults, |p| {
        match (p.namespace.as_str(), p.local_name.as_str()) {
            (NS_DAV, "resourcetype") => {
                Some(PropValue::ResourceType(vec![ResourceTypeKind::Collection]))
            }
            (NS_DAV, "displayname") => Some(PropValue::Text(p.clone(), "davbay".into())),
            (NS_DAV, "current-user-principal") => {
                Some(PropValue::Href(p.clone(), principal_href.clone()))
            }
            _ => None,
        }
    });

    DavResponse::with_propstats(href, stats)
}

/// Build a `PROPFIND` response for a user principal (`/dav/principals/{username}/`).
pub fn principal_response(base: &str, principal: &Principal, req: &PropfindRequest) -> DavResponse {
    let href = format!("{base}/principals/{}/", principal.username);
    let cal_home = format!("{base}/calendars/{}/", principal.username);
    let ab_home = format!("{base}/addressbooks/{}/", principal.username);
    let inbox_href = format!("{base}/principals/{}/inbox/", principal.username);
    let outbox_href = format!("{base}/principals/{}/outbox/", principal.username);
    let mailto = format!("mailto:{}", principal.email);

    let defaults = [
        PropertyName::dav("resourcetype"),
        PropertyName::dav("displayname"),
        PropertyName::dav("current-user-principal"),
        PropertyName::dav("principal-URL"),
        PropertyName::caldav("calendar-home-set"),
        PropertyName::caldav("calendar-user-address-set"),
        PropertyName::caldav("schedule-inbox-URL"),
        PropertyName::caldav("schedule-outbox-URL"),
        PropertyName::carddav("addressbook-home-set"),
    ];

    let stats = build_propstats(req, &defaults, |p| {
        match (p.namespace.as_str(), p.local_name.as_str()) {
            (NS_DAV, "resourcetype") => Some(PropValue::ResourceType(vec![
                ResourceTypeKind::Collection,
                ResourceTypeKind::Principal,
            ])),
            (NS_DAV, "displayname") => {
                Some(PropValue::Text(p.clone(), principal.display_name.clone()))
            }
            (NS_DAV, "current-user-principal" | "principal-URL") => {
                Some(PropValue::Href(p.clone(), href.clone()))
            }
            (NS_CALDAV, "calendar-home-set") => Some(PropValue::Href(p.clone(), cal_home.clone())),
            (NS_CALDAV, "calendar-user-address-set") => {
                Some(PropValue::Href(p.clone(), mailto.clone()))
            }
            (NS_CALDAV, "schedule-inbox-URL") => {
                Some(PropValue::Href(p.clone(), inbox_href.clone()))
            }
            (NS_CALDAV, "schedule-outbox-URL") => {
                Some(PropValue::Href(p.clone(), outbox_href.clone()))
            }
            (NS_CARDDAV, "addressbook-home-set") => {
                Some(PropValue::Href(p.clone(), ab_home.clone()))
            }
            _ => None,
        }
    });

    DavResponse::with_propstats(href, stats)
}

/// Build a `PROPFIND` response for a calendar or addressbook home set.
pub fn home_set_response(
    base: &str,
    username: &str,
    kind: CollectionKind,
    req: &PropfindRequest,
) -> DavResponse {
    let href = format!("{base}/{}/{username}/", kind.path_segment());
    let principal_href = format!("{base}/principals/{username}/");
    let display = match kind {
        CollectionKind::Calendar => format!("{username} calendars"),
        CollectionKind::Addressbook => format!("{username} addressbooks"),
    };

    let defaults = [
        PropertyName::dav("resourcetype"),
        PropertyName::dav("displayname"),
        PropertyName::dav("current-user-principal"),
    ];

    let stats = build_propstats(req, &defaults, |p| {
        match (p.namespace.as_str(), p.local_name.as_str()) {
            (NS_DAV, "resourcetype") => {
                Some(PropValue::ResourceType(vec![ResourceTypeKind::Collection]))
            }
            (NS_DAV, "displayname") => Some(PropValue::Text(p.clone(), display.clone())),
            (NS_DAV, "current-user-principal") => {
                Some(PropValue::Href(p.clone(), principal_href.clone()))
            }
            _ => None,
        }
    });

    DavResponse::with_propstats(href, stats)
}

/// Build a `PROPFIND` response for a calendar or addressbook collection.
pub fn collection_response(
    base: &str,
    username: &str,
    col: &Collection,
    privileges: &[String],
    req: &PropfindRequest,
) -> DavResponse {
    let href = format!(
        "{base}/{}/{username}/{}/",
        col.kind.path_segment(),
        col.slug
    );
    let sync_uri = format_sync_token(col.sync_token);

    let mut defaults = vec![
        PropertyName::dav("resourcetype"),
        PropertyName::dav("displayname"),
        PropertyName::cs("getctag"),
        PropertyName::dav("sync-token"),
        PropertyName::dav("supported-report-set"),
        PropertyName::dav("current-user-privilege-set"),
    ];
    match col.kind {
        CollectionKind::Calendar => {
            defaults.push(PropertyName::caldav("supported-calendar-component-set"));
            if col.description.is_some() {
                defaults.push(PropertyName::caldav("calendar-description"));
            }
            if col.color.is_some() {
                defaults.push(PropertyName::apple_ical("calendar-color"));
            }
        }
        CollectionKind::Addressbook => {
            if col.description.is_some() {
                defaults.push(PropertyName::carddav("addressbook-description"));
            }
        }
    }

    let reports = match col.kind {
        CollectionKind::Calendar => vec![
            PropertyName::caldav("calendar-query"),
            PropertyName::caldav("calendar-multiget"),
            PropertyName::caldav("free-busy-query"),
            PropertyName::dav("sync-collection"),
        ],
        CollectionKind::Addressbook => vec![
            PropertyName::carddav("addressbook-query"),
            PropertyName::carddav("addressbook-multiget"),
            PropertyName::dav("sync-collection"),
        ],
    };

    let stats = build_propstats(req, &defaults, |p| {
        match (p.namespace.as_str(), p.local_name.as_str()) {
            (NS_DAV, "resourcetype") => {
                let kind_marker = match col.kind {
                    CollectionKind::Calendar => ResourceTypeKind::Calendar,
                    CollectionKind::Addressbook => ResourceTypeKind::Addressbook,
                };
                Some(PropValue::ResourceType(vec![
                    ResourceTypeKind::Collection,
                    kind_marker,
                ]))
            }
            (NS_DAV, "displayname") => Some(PropValue::Text(p.clone(), col.display_name.clone())),
            (NS_CS, "getctag") => Some(PropValue::Text(p.clone(), col.ctag.clone())),
            (NS_DAV, "sync-token") => Some(PropValue::Text(p.clone(), sync_uri.clone())),
            (NS_DAV, "supported-report-set") => {
                Some(PropValue::SupportedReportSet(reports.clone()))
            }
            (NS_DAV, "current-user-privilege-set") => {
                Some(PropValue::CurrentUserPrivilegeSet(privileges.to_vec()))
            }
            (NS_CALDAV, "supported-calendar-component-set")
                if col.kind == CollectionKind::Calendar =>
            {
                Some(PropValue::SupportedCalendarComponentSet(
                    col.supported_components.clone(),
                ))
            }
            (NS_CALDAV, "calendar-description") if col.kind == CollectionKind::Calendar => col
                .description
                .as_ref()
                .map(|d| PropValue::Text(p.clone(), d.clone())),
            (NS_APPLE_ICAL, "calendar-color") if col.kind == CollectionKind::Calendar => col
                .color
                .as_ref()
                .map(|c| PropValue::Text(p.clone(), c.clone())),
            (NS_CARDDAV, "addressbook-description") if col.kind == CollectionKind::Addressbook => {
                col.description
                    .as_ref()
                    .map(|d| PropValue::Text(p.clone(), d.clone()))
            }
            _ => None,
        }
    });

    DavResponse::with_propstats(href, stats)
}

/// Build a `PROPFIND` or `REPORT` response for a single `.ics` or `.vcf` object.
pub fn object_response(
    base: &str,
    username: &str,
    kind: CollectionKind,
    slug: &str,
    obj: &DavObject,
    req: &PropfindRequest,
) -> DavResponse {
    let href = format!(
        "{base}/{}/{username}/{slug}/{}",
        kind.path_segment(),
        obj.href_name
    );

    let defaults = [
        PropertyName::dav("getetag"),
        PropertyName::dav("getcontenttype"),
        PropertyName::dav("getcontentlength"),
        PropertyName::dav("resourcetype"),
    ];

    let stats = build_propstats(req, &defaults, |p| {
        match (p.namespace.as_str(), p.local_name.as_str()) {
            (NS_DAV, "getetag") => Some(PropValue::Text(p.clone(), obj.etag.clone())),
            (NS_DAV, "getcontenttype") => {
                Some(PropValue::Text(p.clone(), obj.content_type.clone()))
            }
            (NS_DAV, "getcontentlength") => {
                Some(PropValue::Text(p.clone(), obj.data.len().to_string()))
            }
            (NS_DAV, "resourcetype") => Some(PropValue::ResourceType(Vec::new())),
            (NS_CALDAV, "calendar-data") if kind == CollectionKind::Calendar => {
                Some(PropValue::CData(p.clone(), obj.data.clone()))
            }
            (NS_CARDDAV, "address-data") if kind == CollectionKind::Addressbook => {
                Some(PropValue::CData(p.clone(), obj.data.clone()))
            }
            _ => None,
        }
    });

    DavResponse::with_propstats(href, stats)
}

/// Build a `PROPFIND` response for a principal's RFC 6638 scheduling inbox or outbox.
pub fn schedule_box_response(
    base: &str,
    username: &str,
    box_kind: ScheduleBoxKind,
    req: &PropfindRequest,
) -> DavResponse {
    let seg = box_kind.as_db_str();
    let href = format!("{base}/principals/{username}/{seg}/");
    let rt = match box_kind {
        ScheduleBoxKind::Inbox => ResourceTypeKind::ScheduleInbox,
        ScheduleBoxKind::Outbox => ResourceTypeKind::ScheduleOutbox,
    };

    let defaults = [
        PropertyName::dav("resourcetype"),
        PropertyName::dav("displayname"),
    ];

    let stats = build_propstats(req, &defaults, |p| {
        match (p.namespace.as_str(), p.local_name.as_str()) {
            (NS_DAV, "resourcetype") => Some(PropValue::ResourceType(vec![
                ResourceTypeKind::Collection,
                rt,
            ])),
            (NS_DAV, "displayname") => Some(PropValue::Text(
                p.clone(),
                format!("{username} schedule {seg}"),
            )),
            _ => None,
        }
    });

    DavResponse::with_propstats(href, stats)
}

/// Build a `PROPFIND` response for a queued RFC 6638 scheduling message inside an inbox.
pub fn schedule_message_response(
    base: &str,
    username: &str,
    msg: &ScheduleMessage,
    req: &PropfindRequest,
) -> DavResponse {
    let href = format!(
        "{base}/principals/{username}/{}/{}",
        msg.box_kind.as_db_str(),
        msg.id
    );
    let defaults = [
        PropertyName::dav("getetag"),
        PropertyName::dav("getcontenttype"),
        PropertyName::dav("getcontentlength"),
    ];

    let stats = build_propstats(req, &defaults, |p| {
        match (p.namespace.as_str(), p.local_name.as_str()) {
            (NS_DAV, "getetag") => Some(PropValue::Text(p.clone(), msg.etag.clone())),
            (NS_DAV, "getcontenttype") => Some(PropValue::Text(
                p.clone(),
                "text/calendar; charset=utf-8".into(),
            )),
            (NS_DAV, "getcontentlength") => {
                Some(PropValue::Text(p.clone(), msg.data.len().to_string()))
            }
            (NS_CALDAV, "calendar-data") => Some(PropValue::CData(p.clone(), msg.data.clone())),
            _ => None,
        }
    });

    DavResponse::with_propstats(href, stats)
}

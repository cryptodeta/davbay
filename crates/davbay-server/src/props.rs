use davbay_store::{format_sync_token, Collection, CollectionKind, DavObject, Principal};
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
    let mailto = format!("mailto:{}", principal.email);

    let defaults = [
        PropertyName::dav("resourcetype"),
        PropertyName::dav("displayname"),
        PropertyName::dav("current-user-principal"),
        PropertyName::dav("principal-URL"),
        PropertyName::caldav("calendar-home-set"),
        PropertyName::caldav("calendar-user-address-set"),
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
        CollectionKind::Calendar => "Calendars",
        CollectionKind::Addressbook => "Address Books",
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
            (NS_DAV, "displayname") => Some(PropValue::Text(p.clone(), display.into())),
            (NS_DAV, "current-user-principal") => {
                Some(PropValue::Href(p.clone(), principal_href.clone()))
            }
            _ => None,
        }
    });

    DavResponse::with_propstats(href, stats)
}

/// Build a `PROPFIND` response for a calendar or address book collection.
pub fn collection_response(
    base: &str,
    username: &str,
    col: &Collection,
    req: &PropfindRequest,
) -> DavResponse {
    let href = format!(
        "{base}/{}/{username}/{}/",
        col.kind.path_segment(),
        col.slug
    );
    let sync_token = format_sync_token(col.sync_token);

    let mut defaults = vec![
        PropertyName::dav("resourcetype"),
        PropertyName::dav("displayname"),
        PropertyName::dav("sync-token"),
        PropertyName::cs("getctag"),
        PropertyName::dav("supported-report-set"),
        PropertyName::dav("current-user-privilege-set"),
    ];
    if col.kind == CollectionKind::Calendar {
        defaults.push(PropertyName::caldav("supported-calendar-component-set"));
        defaults.push(PropertyName::caldav("calendar-description"));
        defaults.push(PropertyName::apple_ical("calendar-color"));
    } else {
        defaults.push(PropertyName::carddav("addressbook-description"));
    }

    let reports = match col.kind {
        CollectionKind::Calendar => vec![
            PropertyName::caldav("calendar-query"),
            PropertyName::caldav("calendar-multiget"),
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
                let extra = match col.kind {
                    CollectionKind::Calendar => ResourceTypeKind::Calendar,
                    CollectionKind::Addressbook => ResourceTypeKind::Addressbook,
                };
                Some(PropValue::ResourceType(vec![
                    ResourceTypeKind::Collection,
                    extra,
                ]))
            }
            (NS_DAV, "displayname") => Some(PropValue::Text(p.clone(), col.display_name.clone())),
            (NS_DAV, "sync-token") => Some(PropValue::Text(p.clone(), sync_token.clone())),
            (NS_CS, "getctag") => Some(PropValue::Text(p.clone(), col.ctag.clone())),
            (NS_DAV, "supported-report-set") => {
                Some(PropValue::SupportedReportSet(reports.clone()))
            }
            (NS_DAV, "current-user-privilege-set") => {
                Some(PropValue::CurrentUserPrivilegeSet(vec![
                    "read".into(),
                    "write".into(),
                    "write-properties".into(),
                    "write-content".into(),
                    "bind".into(),
                    "unbind".into(),
                ]))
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
            (NS_CARDDAV, "addressbook-description") if col.kind == CollectionKind::Addressbook => {
                col.description
                    .as_ref()
                    .map(|d| PropValue::Text(p.clone(), d.clone()))
            }
            (NS_APPLE_ICAL, "calendar-color") if col.kind == CollectionKind::Calendar => col
                .color
                .as_ref()
                .map(|c| PropValue::Text(p.clone(), c.clone())),
            _ => None,
        }
    });

    DavResponse::with_propstats(href, stats)
}

/// Build a `PROPFIND` or `REPORT` response for an individual `.ics` or `.vcf` object.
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
        PropertyName::dav("resourcetype"),
        PropertyName::dav("getetag"),
        PropertyName::dav("getcontenttype"),
        PropertyName::dav("getcontentlength"),
        PropertyName::dav("getlastmodified"),
    ];

    let stats = build_propstats(req, &defaults, |p| {
        match (p.namespace.as_str(), p.local_name.as_str()) {
            (NS_DAV, "resourcetype") => Some(PropValue::ResourceType(Vec::new())),
            (NS_DAV, "getetag") => Some(PropValue::Text(p.clone(), obj.etag.clone())),
            (NS_DAV, "getcontenttype") => {
                Some(PropValue::Text(p.clone(), obj.content_type.clone()))
            }
            (NS_DAV, "getcontentlength") => {
                Some(PropValue::Text(p.clone(), obj.data.len().to_string()))
            }
            (NS_DAV, "getlastmodified") => Some(PropValue::Text(
                p.clone(),
                obj.updated_at
                    .format("%a, %d %b %Y %H:%M:%S GMT")
                    .to_string(),
            )),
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

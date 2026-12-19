use std::io::Cursor;

use quick_xml::events::{BytesCData, BytesDecl, BytesEnd, BytesStart, BytesText, Event};
use quick_xml::Writer;

use crate::xml::error::XmlError;
use crate::xml::ns::{PropertyName, NS_APPLE_ICAL, NS_CALDAV, NS_CARDDAV, NS_CS, NS_DAV};

/// Resource type tags emitted inside `<D:resourcetype>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceTypeKind {
    Collection,
    Calendar,
    Addressbook,
    Principal,
    ScheduleInbox,
    ScheduleOutbox,
    CalendarProxyRead,
    CalendarProxyWrite,
}

/// An RFC 3744 Access Control Entry serialized inside `<D:acl>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AceXml {
    pub principal_href: String,
    pub privileges: Vec<String>,
    pub protected: bool,
}

/// An RFC 4918 `<D:activelock>` element serialized inside `<D:lockdiscovery>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveLockXml {
    pub scope_exclusive: bool,
    pub depth: String,
    pub owner: Option<String>,
    pub timeout_seconds: u64,
    pub token: String,
}

/// Typed WebDAV property values for `207 Multi-Status` serialization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropValue {
    /// Simple text property such as `<D:displayname>Work</D:displayname>`.
    Text(PropertyName, String),
    /// Empty element property (commonly used inside 404 propstat blocks).
    Empty(PropertyName),
    /// `<D:resourcetype>` containing one or more resource type markers.
    ResourceType(Vec<ResourceTypeKind>),
    /// Property wrapping a single `<D:href>...</D:href>` child element.
    Href(PropertyName, String),
    /// Property wrapping zero or more `<D:href>...</D:href>` child elements.
    Hrefs(PropertyName, Vec<String>),
    /// `<D:acl>` property listing access control entries (RFC 3744).
    Acl(Vec<AceXml>),
    /// `<D:lockdiscovery>` property listing active locks (RFC 4918).
    LockDiscovery(Vec<ActiveLockXml>),
    /// `<D:supportedlock>` advertising exclusive and shared write locks (RFC 4918).
    SupportedLock,
    /// `<C:supported-calendar-component-set>` listing `<C:comp name="..."/>`.
    SupportedCalendarComponentSet(Vec<String>),
    /// `<D:supported-report-set>` listing supported report element names.
    SupportedReportSet(Vec<PropertyName>),
    /// `<D:current-user-privilege-set>` listing privilege names (e.g. `read`, `write`).
    CurrentUserPrivilegeSet(Vec<String>),
    /// Property containing raw iCalendar/vCard payload encoded inside CDATA.
    CData(PropertyName, String),
}

/// A `<D:propstat>` block pairing properties with an HTTP status line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropStat {
    pub props: Vec<PropValue>,
    pub status: String,
}

impl PropStat {
    /// Construct a `200 OK` propstat block.
    pub fn ok(props: Vec<PropValue>) -> Self {
        Self {
            props,
            status: "HTTP/1.1 200 OK".into(),
        }
    }

    /// Construct a `404 Not Found` propstat block for unknown properties.
    pub fn not_found(props: Vec<PropertyName>) -> Self {
        Self {
            props: props.into_iter().map(PropValue::Empty).collect(),
            status: "HTTP/1.1 404 Not Found".into(),
        }
    }
}

/// A single `<D:response>` entry inside a `207 Multi-Status` document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DavResponse {
    pub href: String,
    pub status: Option<String>,
    pub propstats: Vec<PropStat>,
}

impl DavResponse {
    /// Create a response containing one or more propstat blocks.
    pub fn with_propstats(href: impl Into<String>, propstats: Vec<PropStat>) -> Self {
        Self {
            href: href.into(),
            status: None,
            propstats,
        }
    }

    /// Create a status-only response (e.g. `404 Not Found` tombstone in `sync-collection`).
    pub fn with_status(href: impl Into<String>, status: impl Into<String>) -> Self {
        Self {
            href: href.into(),
            status: Some(status.into()),
            propstats: Vec::new(),
        }
    }
}

/// A complete WebDAV `207 Multi-Status` response document.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Multistatus {
    pub responses: Vec<DavResponse>,
    pub sync_token: Option<String>,
}

impl Multistatus {
    /// Create a new `Multistatus` document.
    pub fn new(responses: Vec<DavResponse>) -> Self {
        Self {
            responses,
            sync_token: None,
        }
    }

    /// Attach a `<D:sync-token>` element (RFC 6578).
    #[must_use]
    pub fn with_sync_token(mut self, token: impl Into<String>) -> Self {
        self.sync_token = Some(token.into());
        self
    }

    /// Serialize this `Multistatus` into a UTF-8 XML string.
    pub fn to_xml(&self) -> Result<String, XmlError> {
        let mut writer = Writer::new(Cursor::new(Vec::new()));
        writer.write_event(Event::Decl(BytesDecl::new("1.0", Some("utf-8"), None)))?;

        let mut root = BytesStart::new("D:multistatus");
        root.push_attribute(("xmlns:D", NS_DAV));
        root.push_attribute(("xmlns:C", NS_CALDAV));
        root.push_attribute(("xmlns:CARD", NS_CARDDAV));
        root.push_attribute(("xmlns:CS", NS_CS));
        root.push_attribute(("xmlns:A", NS_APPLE_ICAL));
        writer.write_event(Event::Start(root))?;

        for resp in &self.responses {
            writer.write_event(Event::Start(BytesStart::new("D:response")))?;
            write_text_elem(&mut writer, "D:href", &resp.href)?;

            if let Some(ref status) = resp.status {
                write_text_elem(&mut writer, "D:status", status)?;
            }

            for ps in &resp.propstats {
                if ps.props.is_empty() {
                    continue;
                }
                writer.write_event(Event::Start(BytesStart::new("D:propstat")))?;
                writer.write_event(Event::Start(BytesStart::new("D:prop")))?;
                for prop in &ps.props {
                    write_prop_value(&mut writer, prop)?;
                }
                writer.write_event(Event::End(BytesEnd::new("D:prop")))?;
                write_text_elem(&mut writer, "D:status", &ps.status)?;
                writer.write_event(Event::End(BytesEnd::new("D:propstat")))?;
            }

            writer.write_event(Event::End(BytesEnd::new("D:response")))?;
        }

        if let Some(ref token) = self.sync_token {
            write_text_elem(&mut writer, "D:sync-token", token)?;
        }

        writer.write_event(Event::End(BytesEnd::new("D:multistatus")))?;
        let bytes = writer.into_inner().into_inner();
        Ok(String::from_utf8(bytes)?)
    }
}

/// A single recipient result in an RFC 6638 `<C:schedule-response>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleRecipientResponse {
    pub recipient_href: String,
    pub request_status: String,
    pub calendar_data: Option<String>,
}

/// An RFC 6638 `<C:schedule-response>` document returned from `POST` to a scheduling outbox.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScheduleResponse {
    pub responses: Vec<ScheduleRecipientResponse>,
}

impl ScheduleResponse {
    /// Serialize this `ScheduleResponse` to UTF-8 XML.
    pub fn to_xml(&self) -> Result<String, XmlError> {
        let mut writer = Writer::new(Cursor::new(Vec::new()));
        writer.write_event(Event::Decl(BytesDecl::new("1.0", Some("utf-8"), None)))?;

        let mut root = BytesStart::new("C:schedule-response");
        root.push_attribute(("xmlns:D", NS_DAV));
        root.push_attribute(("xmlns:C", NS_CALDAV));
        writer.write_event(Event::Start(root))?;

        for item in &self.responses {
            writer.write_event(Event::Start(BytesStart::new("C:response")))?;
            writer.write_event(Event::Start(BytesStart::new("C:recipient")))?;
            write_text_elem(&mut writer, "D:href", &item.recipient_href)?;
            writer.write_event(Event::End(BytesEnd::new("C:recipient")))?;
            write_text_elem(&mut writer, "C:request-status", &item.request_status)?;
            if let Some(ref data) = item.calendar_data {
                writer.write_event(Event::Start(BytesStart::new("C:calendar-data")))?;
                writer.write_event(Event::CData(BytesCData::new(data)))?;
                writer.write_event(Event::End(BytesEnd::new("C:calendar-data")))?;
            }
            writer.write_event(Event::End(BytesEnd::new("C:response")))?;
        }

        writer.write_event(Event::End(BytesEnd::new("C:schedule-response")))?;
        let bytes = writer.into_inner().into_inner();
        Ok(String::from_utf8(bytes)?)
    }
}

fn write_text_elem(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    tag: &str,
    value: &str,
) -> Result<(), XmlError> {
    writer.write_event(Event::Start(BytesStart::new(tag)))?;
    writer.write_event(Event::Text(BytesText::new(value)))?;
    writer.write_event(Event::End(BytesEnd::new(tag)))?;
    Ok(())
}

fn write_prop_value(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    prop: &PropValue,
) -> Result<(), XmlError> {
    match prop {
        PropValue::Text(name, val) => {
            let tag = name.prefixed_tag();
            write_text_elem(writer, &tag, val)?;
        }
        PropValue::Empty(name) => {
            let tag = name.prefixed_tag();
            writer.write_event(Event::Empty(BytesStart::new(&tag)))?;
        }
        PropValue::ResourceType(kinds) => {
            writer.write_event(Event::Start(BytesStart::new("D:resourcetype")))?;
            for k in kinds {
                let tag = match k {
                    ResourceTypeKind::Collection => "D:collection",
                    ResourceTypeKind::Calendar => "C:calendar",
                    ResourceTypeKind::Addressbook => "CARD:addressbook",
                    ResourceTypeKind::Principal => "D:principal",
                    ResourceTypeKind::ScheduleInbox => "C:schedule-inbox",
                    ResourceTypeKind::ScheduleOutbox => "C:schedule-outbox",
                    ResourceTypeKind::CalendarProxyRead => "CS:calendar-proxy-read",
                    ResourceTypeKind::CalendarProxyWrite => "CS:calendar-proxy-write",
                };
                writer.write_event(Event::Empty(BytesStart::new(tag)))?;
            }
            writer.write_event(Event::End(BytesEnd::new("D:resourcetype")))?;
        }
        PropValue::Href(name, href) => {
            let tag = name.prefixed_tag();
            writer.write_event(Event::Start(BytesStart::new(&tag)))?;
            write_text_elem(writer, "D:href", href)?;
            writer.write_event(Event::End(BytesEnd::new(&tag)))?;
        }
        PropValue::Hrefs(name, hrefs) => {
            let tag = name.prefixed_tag();
            writer.write_event(Event::Start(BytesStart::new(&tag)))?;
            for href in hrefs {
                write_text_elem(writer, "D:href", href)?;
            }
            writer.write_event(Event::End(BytesEnd::new(&tag)))?;
        }
        PropValue::Acl(aces) => {
            writer.write_event(Event::Start(BytesStart::new("D:acl")))?;
            for ace in aces {
                writer.write_event(Event::Start(BytesStart::new("D:ace")))?;
                writer.write_event(Event::Start(BytesStart::new("D:principal")))?;
                write_text_elem(writer, "D:href", &ace.principal_href)?;
                writer.write_event(Event::End(BytesEnd::new("D:principal")))?;
                writer.write_event(Event::Start(BytesStart::new("D:grant")))?;
                for priv_name in &ace.privileges {
                    writer.write_event(Event::Start(BytesStart::new("D:privilege")))?;
                    let tag = format!("D:{priv_name}");
                    writer.write_event(Event::Empty(BytesStart::new(&tag)))?;
                    writer.write_event(Event::End(BytesEnd::new("D:privilege")))?;
                }
                writer.write_event(Event::End(BytesEnd::new("D:grant")))?;
                if ace.protected {
                    writer.write_event(Event::Empty(BytesStart::new("D:protected")))?;
                }
                writer.write_event(Event::End(BytesEnd::new("D:ace")))?;
            }
            writer.write_event(Event::End(BytesEnd::new("D:acl")))?;
        }
        PropValue::LockDiscovery(locks) => {
            writer.write_event(Event::Start(BytesStart::new("D:lockdiscovery")))?;
            for lock in locks {
                write_active_lock(writer, lock)?;
            }
            writer.write_event(Event::End(BytesEnd::new("D:lockdiscovery")))?;
        }
        PropValue::SupportedLock => {
            writer.write_event(Event::Start(BytesStart::new("D:supportedlock")))?;
            for scope in ["D:exclusive", "D:shared"] {
                writer.write_event(Event::Start(BytesStart::new("D:lockentry")))?;
                writer.write_event(Event::Start(BytesStart::new("D:lockscope")))?;
                writer.write_event(Event::Empty(BytesStart::new(scope)))?;
                writer.write_event(Event::End(BytesEnd::new("D:lockscope")))?;
                writer.write_event(Event::Start(BytesStart::new("D:locktype")))?;
                writer.write_event(Event::Empty(BytesStart::new("D:write")))?;
                writer.write_event(Event::End(BytesEnd::new("D:locktype")))?;
                writer.write_event(Event::End(BytesEnd::new("D:lockentry")))?;
            }
            writer.write_event(Event::End(BytesEnd::new("D:supportedlock")))?;
        }
        PropValue::SupportedCalendarComponentSet(comps) => {
            writer.write_event(Event::Start(BytesStart::new(
                "C:supported-calendar-component-set",
            )))?;
            for comp in comps {
                let mut elem = BytesStart::new("C:comp");
                elem.push_attribute(("name", comp.as_str()));
                writer.write_event(Event::Empty(elem))?;
            }
            writer.write_event(Event::End(BytesEnd::new(
                "C:supported-calendar-component-set",
            )))?;
        }
        PropValue::SupportedReportSet(reports) => {
            writer.write_event(Event::Start(BytesStart::new("D:supported-report-set")))?;
            for r in reports {
                writer.write_event(Event::Start(BytesStart::new("D:supported-report")))?;
                writer.write_event(Event::Start(BytesStart::new("D:report")))?;
                let tag = r.prefixed_tag();
                writer.write_event(Event::Empty(BytesStart::new(&tag)))?;
                writer.write_event(Event::End(BytesEnd::new("D:report")))?;
                writer.write_event(Event::End(BytesEnd::new("D:supported-report")))?;
            }
            writer.write_event(Event::End(BytesEnd::new("D:supported-report-set")))?;
        }
        PropValue::CurrentUserPrivilegeSet(privs) => {
            writer.write_event(Event::Start(BytesStart::new(
                "D:current-user-privilege-set",
            )))?;
            for p in privs {
                writer.write_event(Event::Start(BytesStart::new("D:privilege")))?;
                let tag = format!("D:{p}");
                writer.write_event(Event::Empty(BytesStart::new(&tag)))?;
                writer.write_event(Event::End(BytesEnd::new("D:privilege")))?;
            }
            writer.write_event(Event::End(BytesEnd::new("D:current-user-privilege-set")))?;
        }
        PropValue::CData(name, data) => {
            let tag = name.prefixed_tag();
            writer.write_event(Event::Start(BytesStart::new(&tag)))?;
            writer.write_event(Event::CData(BytesCData::new(data)))?;
            writer.write_event(Event::End(BytesEnd::new(&tag)))?;
        }
    }
    Ok(())
}

fn write_active_lock(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    lock: &ActiveLockXml,
) -> Result<(), XmlError> {
    writer.write_event(Event::Start(BytesStart::new("D:activelock")))?;
    writer.write_event(Event::Start(BytesStart::new("D:locktype")))?;
    writer.write_event(Event::Empty(BytesStart::new("D:write")))?;
    writer.write_event(Event::End(BytesEnd::new("D:locktype")))?;
    writer.write_event(Event::Start(BytesStart::new("D:lockscope")))?;
    writer.write_event(Event::Empty(BytesStart::new(if lock.scope_exclusive {
        "D:exclusive"
    } else {
        "D:shared"
    })))?;
    writer.write_event(Event::End(BytesEnd::new("D:lockscope")))?;
    write_text_elem(writer, "D:depth", &lock.depth)?;
    if let Some(ref owner) = lock.owner {
        writer.write_event(Event::Start(BytesStart::new("D:owner")))?;
        write_text_elem(writer, "D:href", owner)?;
        writer.write_event(Event::End(BytesEnd::new("D:owner")))?;
    }
    write_text_elem(
        writer,
        "D:timeout",
        &format!("Second-{}", lock.timeout_seconds),
    )?;
    writer.write_event(Event::Start(BytesStart::new("D:locktoken")))?;
    write_text_elem(writer, "D:href", &lock.token)?;
    writer.write_event(Event::End(BytesEnd::new("D:locktoken")))?;
    writer.write_event(Event::End(BytesEnd::new("D:activelock")))?;
    Ok(())
}

/// Serialize a standalone `<D:prop><D:lockdiscovery>...</D:lockdiscovery></D:prop>` body
/// for RFC 4918 `LOCK` responses.
pub fn serialize_lock_prop(lock: &ActiveLockXml) -> Result<String, XmlError> {
    let mut writer = Writer::new(Cursor::new(Vec::new()));
    writer.write_event(Event::Decl(BytesDecl::new("1.0", Some("utf-8"), None)))?;
    let mut root = BytesStart::new("D:prop");
    root.push_attribute(("xmlns:D", NS_DAV));
    writer.write_event(Event::Start(root))?;
    writer.write_event(Event::Start(BytesStart::new("D:lockdiscovery")))?;
    write_active_lock(&mut writer, lock)?;
    writer.write_event(Event::End(BytesEnd::new("D:lockdiscovery")))?;
    writer.write_event(Event::End(BytesEnd::new("D:prop")))?;
    let bytes = writer.into_inner().into_inner();
    Ok(String::from_utf8(bytes)?)
}

/// Serialize an RFC 3744 §9.5 `<D:principal-search-property-set>` response.
pub fn serialize_principal_search_property_set() -> Result<String, XmlError> {
    let mut writer = Writer::new(Cursor::new(Vec::new()));
    writer.write_event(Event::Decl(BytesDecl::new("1.0", Some("utf-8"), None)))?;
    let mut root = BytesStart::new("D:principal-search-property-set");
    root.push_attribute(("xmlns:D", NS_DAV));
    root.push_attribute(("xmlns:C", NS_CALDAV));
    writer.write_event(Event::Start(root))?;
    for (tag, desc) in [
        ("D:displayname", "Display Name"),
        (
            "C:calendar-user-address-set",
            "Email / Calendar User Address",
        ),
    ] {
        writer.write_event(Event::Start(BytesStart::new("D:principal-search-property")))?;
        writer.write_event(Event::Start(BytesStart::new("D:prop")))?;
        writer.write_event(Event::Empty(BytesStart::new(tag)))?;
        writer.write_event(Event::End(BytesEnd::new("D:prop")))?;
        write_text_elem(&mut writer, "D:description", desc)?;
        writer.write_event(Event::End(BytesEnd::new("D:principal-search-property")))?;
    }
    writer.write_event(Event::End(BytesEnd::new("D:principal-search-property-set")))?;
    let bytes = writer.into_inner().into_inner();
    Ok(String::from_utf8(bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_multistatus_with_sync_token() {
        let resp = DavResponse::with_propstats(
            "/dav/calendars/alice/default/",
            vec![PropStat::ok(vec![
                PropValue::ResourceType(vec![
                    ResourceTypeKind::Collection,
                    ResourceTypeKind::Calendar,
                ]),
                PropValue::Text(PropertyName::dav("displayname"), "Default".into()),
                PropValue::Text(PropertyName::cs("getctag"), "ctag-1".into()),
            ])],
        );
        let xml = Multistatus::new(vec![resp])
            .with_sync_token("urn:davbay:sync:5")
            .to_xml()
            .expect("xml serialization");
        assert!(xml.contains("<D:multistatus"));
        assert!(xml.contains("<C:calendar/>"));
        assert!(xml.contains("<CS:getctag>ctag-1</CS:getctag>"));
        assert!(xml.contains("<D:sync-token>urn:davbay:sync:5</D:sync-token>"));
    }

    #[test]
    fn serializes_schedule_response() {
        let sr = ScheduleResponse {
            responses: vec![ScheduleRecipientResponse {
                recipient_href: "mailto:bob@example.com".into(),
                request_status: "2.0;Success".into(),
                calendar_data: Some("BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n".into()),
            }],
        };
        let xml = sr.to_xml().expect("schedule-response xml");
        assert!(xml.contains("<C:schedule-response"));
        assert!(xml.contains("<D:href>mailto:bob@example.com</D:href>"));
        assert!(xml.contains("<C:request-status>2.0;Success</C:request-status>"));
    }
}

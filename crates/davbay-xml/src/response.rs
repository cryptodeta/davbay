use std::io::Cursor;

use quick_xml::events::{BytesCData, BytesDecl, BytesEnd, BytesStart, BytesText, Event};
use quick_xml::Writer;

use crate::error::XmlError;
use crate::ns::{PropertyName, NS_APPLE_ICAL, NS_CALDAV, NS_CARDDAV, NS_CS, NS_DAV};

/// Resource type tags emitted inside `<D:resourcetype>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceTypeKind {
    Collection,
    Calendar,
    Addressbook,
    Principal,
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

fn write_text_elem(
    writer: &mut Writer<Cursor<Vec<u8>>>,
    tag: &str,
    text: &str,
) -> Result<(), XmlError> {
    writer.write_event(Event::Start(BytesStart::new(tag)))?;
    writer.write_event(Event::Text(BytesText::new(text)))?;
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
            if kinds.is_empty() {
                writer.write_event(Event::Empty(BytesStart::new("D:resourcetype")))?;
            } else {
                writer.write_event(Event::Start(BytesStart::new("D:resourcetype")))?;
                for kind in kinds {
                    let tag = match kind {
                        ResourceTypeKind::Collection => "D:collection",
                        ResourceTypeKind::Calendar => "C:calendar",
                        ResourceTypeKind::Addressbook => "CARD:addressbook",
                        ResourceTypeKind::Principal => "D:principal",
                    };
                    writer.write_event(Event::Empty(BytesStart::new(tag)))?;
                }
                writer.write_event(Event::End(BytesEnd::new("D:resourcetype")))?;
            }
        }
        PropValue::Href(name, href) => {
            let tag = name.prefixed_tag();
            writer.write_event(Event::Start(BytesStart::new(&tag)))?;
            write_text_elem(writer, "D:href", href)?;
            writer.write_event(Event::End(BytesEnd::new(&tag)))?;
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
            for report in reports {
                writer.write_event(Event::Start(BytesStart::new("D:supported-report")))?;
                writer.write_event(Event::Start(BytesStart::new("D:report")))?;
                let tag = report.prefixed_tag();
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
            // Split any literal "]]>" so CDATA stays well-formed.
            if data.contains("]]>") {
                writer.write_event(Event::Text(BytesText::new(data)))?;
            } else {
                writer.write_event(Event::CData(BytesCData::new(data)))?;
            }
            writer.write_event(Event::End(BytesEnd::new(&tag)))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_multistatus_with_sync_token() {
        let ms = Multistatus::new(vec![
            DavResponse::with_propstats(
                "/dav/calendars/alice/default/",
                vec![
                    PropStat::ok(vec![
                        PropValue::ResourceType(vec![
                            ResourceTypeKind::Collection,
                            ResourceTypeKind::Calendar,
                        ]),
                        PropValue::Text(PropertyName::dav("displayname"), "Alice & Bob".into()),
                        PropValue::SupportedCalendarComponentSet(vec![
                            "VEVENT".into(),
                            "VTODO".into(),
                        ]),
                    ]),
                    PropStat::not_found(vec![PropertyName::dav("unknown-prop")]),
                ],
            ),
            DavResponse::with_status(
                "/dav/calendars/alice/default/deleted.ics",
                "HTTP/1.1 404 Not Found",
            ),
        ])
        .with_sync_token("urn:davbay:sync:7");

        let xml = ms.to_xml().expect("multistatus should serialize");
        assert!(xml.starts_with(r#"<?xml version="1.0" encoding="utf-8"?>"#));
        assert!(xml.contains("<D:displayname>Alice &amp; Bob</D:displayname>"));
        assert!(xml.contains("<C:calendar/>"));
        assert!(xml.contains(r#"<C:comp name="VEVENT"/>"#));
        assert!(xml.contains("<D:status>HTTP/1.1 404 Not Found</D:status>"));
        assert!(xml.contains("<D:sync-token>urn:davbay:sync:7</D:sync-token>"));
    }
}

//! WebDAV (RFC 4918), CalDAV (RFC 4791), CardDAV (RFC 6352),
//! WebDAV ACL (RFC 3744), Sync Collection (RFC 6578), and CalDAV Scheduling (RFC 6638) XML parsing and building.

pub mod error;
pub mod ns;
pub mod request;
pub mod response;

pub use error::XmlError;
pub use ns::{PropertyName, NS_APPLE_ICAL, NS_CALDAV, NS_CARDDAV, NS_CS, NS_DAV};
pub use request::{
    parse_acl, parse_lockinfo, parse_mkcalendar, parse_mkcol, parse_propfind, parse_proppatch,
    parse_report, validate_xml_security, AclRequest, AddressbookFilter, CalendarFilter,
    LockInfoRequest, MkcalendarRequest, MkcolRequest, PrincipalPropertySearchClause, PropUpdate,
    PropfindRequest, ProppatchRequest, ReportRequest, TimeRange, XmlAce, XmlAcePrincipal,
    XmlFilterTest, XmlLockScope, XmlMatchType, XmlParamFilter, XmlPropFilter, XmlTextMatch,
    MAX_XML_BODY_BYTES, MAX_XML_DEPTH,
};
pub use response::{
    serialize_lock_prop, serialize_principal_search_property_set, AceXml, ActiveLockXml,
    DavResponse, Multistatus, PropStat, PropValue, ResourceTypeKind, ScheduleRecipientResponse,
    ScheduleResponse,
};

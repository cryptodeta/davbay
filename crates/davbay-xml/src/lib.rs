//! WebDAV (RFC 4918), CalDAV (RFC 4791), CardDAV (RFC 6352), and
//! Sync Collection (RFC 6578) XML request parsing and 207 Multi-Status building.

pub mod error;
pub mod ns;
pub mod request;
pub mod response;

pub use error::XmlError;
pub use ns::{PropertyName, NS_APPLE_ICAL, NS_CALDAV, NS_CARDDAV, NS_CS, NS_DAV};
pub use request::{
    parse_mkcalendar, parse_mkcol, parse_propfind, parse_proppatch, parse_report,
    AddressbookFilter, CalendarFilter, MkcalendarRequest, MkcolRequest, PropUpdate,
    PropfindRequest, ProppatchRequest, ReportRequest, TimeRange,
};
pub use response::{DavResponse, Multistatus, PropStat, PropValue, ResourceTypeKind};

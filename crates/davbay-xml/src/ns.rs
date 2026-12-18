/// Standard WebDAV XML namespace (RFC 4918).
pub const NS_DAV: &str = "DAV:";
/// CalDAV XML namespace (RFC 4791).
pub const NS_CALDAV: &str = "urn:ietf:params:xml:ns:caldav";
/// CardDAV XML namespace (RFC 6352).
pub const NS_CARDDAV: &str = "urn:ietf:params:xml:ns:carddav";
/// CalendarServer extension namespace (used for `getctag`).
pub const NS_CS: &str = "http://calendarserver.org/ns/";
/// Apple iCal extension namespace (used for `calendar-color`, `calendar-order`).
pub const NS_APPLE_ICAL: &str = "http://apple.com/ns/ical/";

/// A qualified WebDAV property name consisting of an XML namespace URI and local element name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PropertyName {
    pub namespace: String,
    pub local_name: String,
}

impl PropertyName {
    /// Create a new qualified property name.
    pub fn new(namespace: impl Into<String>, local_name: impl Into<String>) -> Self {
        Self {
            namespace: namespace.into(),
            local_name: local_name.into(),
        }
    }

    /// Create a property in the `DAV:` namespace.
    pub fn dav(local_name: impl Into<String>) -> Self {
        Self::new(NS_DAV, local_name)
    }

    /// Create a property in the CalDAV namespace.
    pub fn caldav(local_name: impl Into<String>) -> Self {
        Self::new(NS_CALDAV, local_name)
    }

    /// Create a property in the CardDAV namespace.
    pub fn carddav(local_name: impl Into<String>) -> Self {
        Self::new(NS_CARDDAV, local_name)
    }

    /// Create a property in the CalendarServer namespace.
    pub fn cs(local_name: impl Into<String>) -> Self {
        Self::new(NS_CS, local_name)
    }

    /// Create a property in the Apple iCal namespace.
    pub fn apple_ical(local_name: impl Into<String>) -> Self {
        Self::new(NS_APPLE_ICAL, local_name)
    }

    /// Return the conventional namespace prefix for serialization.
    pub fn prefix(&self) -> Option<&'static str> {
        match self.namespace.as_str() {
            NS_DAV => Some("D"),
            NS_CALDAV => Some("C"),
            NS_CARDDAV => Some("CARD"),
            NS_CS => Some("CS"),
            NS_APPLE_ICAL => Some("A"),
            _ => None,
        }
    }

    /// Format the element tag using its known prefix (or bare local name if unknown).
    pub fn prefixed_tag(&self) -> String {
        match self.prefix() {
            Some(p) => format!("{p}:{}", self.local_name),
            None => self.local_name.clone(),
        }
    }
}

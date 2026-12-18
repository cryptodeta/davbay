use thiserror::Error;

/// Errors returned while parsing, validating, or expanding RFC 5545 iCalendar data.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum IcalError {
    /// Content line did not conform to `NAME *(";" param) ":" value`.
    #[error("malformed content line: {0}")]
    MalformedLine(String),

    /// Required outer `BEGIN:VCALENDAR` / `END:VCALENDAR` envelope was missing.
    #[error("missing VCALENDAR envelope")]
    MissingEnvelope,

    /// Mismatched or unclosed `BEGIN:` / `END:` component block.
    #[error("mismatched or unclosed component: {0}")]
    UnclosedComponent(String),

    /// Required property (such as `UID` on a `VEVENT`) was missing.
    #[error("missing required property: {0}")]
    MissingProperty(&'static str),

    /// Invalid RFC 5545 date, datetime, or duration value.
    #[error("invalid datetime or duration: {0}")]
    InvalidDateTime(String),

    /// Invalid RFC 5545 `RRULE` syntax or parameter value.
    #[error("invalid RRULE: {0}")]
    InvalidRRule(String),
}

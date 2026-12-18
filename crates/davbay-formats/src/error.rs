use thiserror::Error;

/// Errors returned while parsing or validating iCalendar or vCard payloads.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FormatError {
    /// Payload was empty or did not start/end with the expected wrapper.
    #[error("invalid wrapper: {0}")]
    InvalidWrapper(String),

    /// A required property (such as `VERSION`, `PRODID`, `UID`, or `FN`) was missing.
    #[error("missing required property: {0}")]
    MissingProperty(&'static str),

    /// Unsupported format version.
    #[error("unsupported version: {0}")]
    UnsupportedVersion(String),

    /// Malformed content line (missing `:` separator or empty property name).
    #[error("malformed content line: {0}")]
    MalformedLine(String),

    /// Invalid date or date-time value.
    #[error("invalid date-time value: {0}")]
    InvalidDateTime(String),

    /// Unbalanced `BEGIN:` / `END:` block structure.
    #[error("unbalanced component structure: {0}")]
    UnbalancedComponent(String),
}

use thiserror::Error;

/// Errors returned while parsing or validating vCard 3.0 / 4.0 data.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum VCardError {
    /// Content line did not conform to `[group "."] name *(";" param) ":" value`.
    #[error("malformed vCard content line: {0}")]
    MalformedLine(String),

    /// Required outer `BEGIN:VCARD` / `END:VCARD` envelope was missing.
    #[error("missing VCARD envelope")]
    MissingEnvelope,

    /// Required vCard property (such as `VERSION` or `FN`) was missing.
    #[error("missing required vCard property: {0}")]
    MissingProperty(&'static str),

    /// Unsupported vCard version (expected 3.0 or 4.0).
    #[error("unsupported vCard version: {0}")]
    UnsupportedVersion(String),
}

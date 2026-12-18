use thiserror::Error;

/// Errors returned while parsing or generating WebDAV/CalDAV/CardDAV XML.
#[derive(Debug, Error)]
pub enum XmlError {
    /// Underlying XML syntax error.
    #[error("XML syntax error: {0}")]
    Syntax(#[from] quick_xml::Error),

    /// Underlying I/O error while writing XML.
    #[error("XML I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// UTF-8 decoding error while reading or writing XML bytes.
    #[error("invalid UTF-8 in XML: {0}")]
    Utf8(#[from] std::str::Utf8Error),

    /// UTF-8 conversion error from byte buffer.
    #[error("invalid UTF-8 output: {0}")]
    FromUtf8(#[from] std::string::FromUtf8Error),

    /// The root element did not match the expected WebDAV request type.
    #[error("unexpected root XML element: {0}")]
    UnexpectedRoot(String),

    /// A required XML element or attribute was missing or malformed.
    #[error("invalid WebDAV XML structure: {0}")]
    InvalidStructure(String),

    /// XML input violated security bounds (DTD/XXE, depth limit, or body size cap).
    #[error("XML security policy violation: {0}")]
    SecurityViolation(String),
}

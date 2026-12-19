use thiserror::Error;

/// Errors returned by `DavStore` operations.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum StoreError {
    /// Requested principal, collection, or object does not exist.
    #[error("resource not found")]
    NotFound,

    /// Resource already exists (e.g. duplicate username or collection slug).
    #[error("resource already exists")]
    AlreadyExists,

    /// HTTP `If-Match` or `If-None-Match` precondition failed (HTTP 412).
    #[error("ETag precondition failed")]
    PreconditionFailed,

    /// Supplied RFC 6578 sync-token is invalid or older than retained history.
    #[error("invalid or expired sync-token")]
    InvalidSyncToken,

    /// Principal lacks the required ACL privilege for this operation.
    #[error("forbidden")]
    Forbidden,

    /// Resource is locked by an active RFC 4918 WebDAV lock (HTTP 423).
    #[error("resource is locked")]
    Locked,

    /// Caller supplied invalid input (e.g. empty slug or illegal path characters).
    #[error("invalid input: {0}")]
    InvalidInput(String),

    /// Unexpected backend error.
    #[error("storage backend error: {0}")]
    Internal(String),
}

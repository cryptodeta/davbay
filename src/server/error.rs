use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use thiserror::Error;

use crate::ical::IcalError;
use crate::store::StoreError;
use crate::vcard::VCardError;
use crate::xml::XmlError;

use crate::server::auth::AuthError;

/// HTTP-level errors produced by WebDAV/CalDAV/CardDAV handlers.
#[derive(Debug, Error)]
pub enum ServerError {
    #[error("unauthorized")]
    Unauthorized { realm: String },

    #[error("forbidden")]
    Forbidden,

    #[error("not found")]
    NotFound,

    #[error("method not allowed")]
    MethodNotAllowed,

    #[error("conflict: {0}")]
    Conflict(String),

    #[error("precondition failed")]
    PreconditionFailed,

    #[error("locked")]
    Locked,

    #[error("bad request: {0}")]
    BadRequest(String),

    #[error("internal server error: {0}")]
    Internal(String),
}

impl From<XmlError> for ServerError {
    fn from(err: XmlError) -> Self {
        Self::BadRequest(err.to_string())
    }
}

impl From<IcalError> for ServerError {
    fn from(err: IcalError) -> Self {
        Self::BadRequest(err.to_string())
    }
}

impl From<VCardError> for ServerError {
    fn from(err: VCardError) -> Self {
        Self::BadRequest(err.to_string())
    }
}

impl From<AuthError> for ServerError {
    fn from(err: AuthError) -> Self {
        Self::Internal(err.to_string())
    }
}

impl From<StoreError> for ServerError {
    fn from(err: StoreError) -> Self {
        match err {
            StoreError::NotFound => Self::NotFound,
            StoreError::AlreadyExists => Self::Conflict("resource already exists".into()),
            StoreError::PreconditionFailed | StoreError::InvalidSyncToken => {
                Self::PreconditionFailed
            }
            StoreError::Forbidden => Self::Forbidden,
            StoreError::Locked => Self::Locked,
            StoreError::InvalidInput(msg) => Self::BadRequest(msg),
            StoreError::Internal(msg) => Self::Internal(msg),
        }
    }
}

impl IntoResponse for ServerError {
    fn into_response(self) -> Response {
        match self {
            Self::Unauthorized { realm } => {
                let mut resp = (StatusCode::UNAUTHORIZED, "Unauthorized").into_response();
                let header_val = format!(r#"Basic realm="{realm}""#);
                if let Ok(val) = HeaderValue::from_str(&header_val) {
                    resp.headers_mut().insert(header::WWW_AUTHENTICATE, val);
                }
                resp
            }
            Self::Forbidden => (StatusCode::FORBIDDEN, "Forbidden").into_response(),
            Self::NotFound => (StatusCode::NOT_FOUND, "Not Found").into_response(),
            Self::MethodNotAllowed => {
                (StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed").into_response()
            }
            Self::Conflict(msg) => (StatusCode::CONFLICT, msg).into_response(),
            Self::PreconditionFailed => {
                (StatusCode::PRECONDITION_FAILED, "Precondition Failed").into_response()
            }
            Self::Locked => (StatusCode::LOCKED, "Locked").into_response(),
            Self::BadRequest(msg) => (StatusCode::BAD_REQUEST, msg).into_response(),
            Self::Internal(msg) => (StatusCode::INTERNAL_SERVER_ERROR, msg).into_response(),
        }
    }
}

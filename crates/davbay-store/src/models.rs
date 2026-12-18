use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Prefix used for RFC 6578 sync-token URIs emitted by `davbay`.
pub const SYNC_TOKEN_PREFIX: &str = "urn:davbay:sync:";

/// Compute a strong quoted SHA-256 RFC 6638 `Schedule-Tag` for a scheduled calendar object.
pub fn compute_schedule_tag(data: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"schedule-tag:");
    hasher.update(data.as_bytes());
    let digest = hex::encode(hasher.finalize());
    format!(r#""st-{}""#, &digest[..24])
}

/// Compute a strong quoted SHA-256 HTTP ETag for a resource payload.
pub fn compute_etag(data: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data.as_bytes());
    let digest = hex::encode(hasher.finalize());
    format!(r#""{}""#, &digest[..32])
}

/// Format a numeric collection sync revision as an RFC 6578 sync-token URI.
pub fn format_sync_token(rev: u64) -> String {
    format!("{SYNC_TOKEN_PREFIX}{rev}")
}

/// Parse an RFC 6578 sync-token URI back into its numeric revision.
pub fn parse_sync_token(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    let suffix = trimmed.strip_prefix(SYNC_TOKEN_PREFIX)?;
    suffix.parse::<u64>().ok()
}

/// A CalDAV/CardDAV user principal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Principal {
    pub id: Uuid,
    pub username: String,
    pub display_name: String,
    pub email: String,
    pub created_at: DateTime<Utc>,
}

/// Parameters for creating a new principal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPrincipal {
    pub username: String,
    pub display_name: String,
    pub email: String,
}

/// Whether a collection stores CalDAV calendars or CardDAV address books.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CollectionKind {
    Calendar,
    Addressbook,
}

impl CollectionKind {
    /// Return the URL path segment for this collection kind.
    pub fn path_segment(self) -> &'static str {
        match self {
            Self::Calendar => "calendars",
            Self::Addressbook => "addressbooks",
        }
    }

    /// Return the database string representation (`"calendar"` or `"addressbook"`).
    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::Calendar => "calendar",
            Self::Addressbook => "addressbook",
        }
    }

    /// Parse from database string representation.
    pub fn from_db_str(s: &str) -> Option<Self> {
        match s {
            "calendar" => Some(Self::Calendar),
            "addressbook" => Some(Self::Addressbook),
            _ => None,
        }
    }
}

/// A calendar or address book collection belonging to a principal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Collection {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub kind: CollectionKind,
    pub slug: String,
    pub display_name: String,
    pub description: Option<String>,
    pub color: Option<String>,
    pub supported_components: Vec<String>,
    pub ctag: String,
    pub sync_token: u64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Parameters for creating a new collection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewCollection {
    pub owner_id: Uuid,
    pub kind: CollectionKind,
    pub slug: String,
    pub display_name: String,
    pub description: Option<String>,
    pub color: Option<String>,
    pub supported_components: Vec<String>,
}

/// Partial property updates applied via `PROPPATCH`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CollectionPatch {
    pub display_name: Option<String>,
    pub description: Option<Option<String>>,
    pub color: Option<Option<String>>,
}

/// A stored iCalendar (`.ics`) or vCard (`.vcf`) resource inside a collection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DavObject {
    pub id: Uuid,
    pub collection_id: Uuid,
    pub href_name: String,
    pub uid: String,
    pub content_type: String,
    pub etag: String,
    pub data: String,
    pub summary: Option<String>,
    pub component_kind: Option<String>,
    pub dtstart: Option<DateTime<Utc>>,
    pub dtend: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Parameters for inserting or updating a `DavObject`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewObject {
    pub collection_id: Uuid,
    pub href_name: String,
    pub uid: String,
    pub content_type: String,
    pub data: String,
    pub summary: Option<String>,
    pub component_kind: Option<String>,
    pub dtstart: Option<DateTime<Utc>>,
    pub dtend: Option<DateTime<Utc>>,
}

/// HTTP concurrency precondition evaluated atomically during `PUT`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PutCondition {
    /// Unconditional upsert.
    #[default]
    None,
    /// `If-None-Match: *` — succeed only if the object does not yet exist.
    IfNoneMatchAny,
    /// `If-Match: "<etag>"` — succeed only if the object exists with this ETag.
    IfMatch(String),
}

/// Whether a `PUT` created a new resource (201) or updated an existing one (204).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PutOutcome {
    Created(DavObject),
    Updated(DavObject),
}

impl PutOutcome {
    /// Borrow the stored object regardless of whether it was created or updated.
    pub fn object(&self) -> &DavObject {
        match self {
            Self::Created(o) | Self::Updated(o) => o,
        }
    }
}

/// A single delta entry returned by `DavStore::changes_since` for RFC 6578 `sync-collection`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncChange {
    pub sync_token: u64,
    pub href_name: String,
    pub deleted: bool,
    pub object: Option<DavObject>,
}

/// WebDAV ACL privileges (RFC 3744) including `read`, `write`, `admin`, and granular DAV privileges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AclPrivilege {
    Read,
    Write,
    Admin,
    WriteProperties,
    WriteContent,
    Bind,
    Unbind,
    ReadAcl,
    WriteAcl,
    All,
}

impl AclPrivilege {
    /// Return the WebDAV XML / database privilege name.
    pub fn as_dav_name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Admin => "admin",
            Self::WriteProperties => "write-properties",
            Self::WriteContent => "write-content",
            Self::Bind => "bind",
            Self::Unbind => "unbind",
            Self::ReadAcl => "read-acl",
            Self::WriteAcl => "write-acl",
            Self::All => "all",
        }
    }

    /// Parse a WebDAV XML / database privilege name.
    pub fn from_dav_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "read" => Some(Self::Read),
            "write" => Some(Self::Write),
            "admin" => Some(Self::Admin),
            "write-properties" => Some(Self::WriteProperties),
            "write-content" => Some(Self::WriteContent),
            "bind" => Some(Self::Bind),
            "unbind" => Some(Self::Unbind),
            "read-acl" => Some(Self::ReadAcl),
            "write-acl" => Some(Self::WriteAcl),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    /// Return whether `granted` satisfies `required`.
    pub fn satisfies(granted: &[Self], required: Self) -> bool {
        if granted.contains(&Self::All)
            || granted.contains(&Self::Admin)
            || granted.contains(&required)
        {
            return true;
        }
        if granted.contains(&Self::Write)
            && matches!(
                required,
                Self::Read | Self::WriteProperties | Self::WriteContent | Self::Bind | Self::Unbind
            )
        {
            return true;
        }
        false
    }
}

/// An ACL grant binding a grantee principal to a set of privileges on a collection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AclEntry {
    pub collection_id: Uuid,
    pub grantee_principal_id: Uuid,
    pub privileges: Vec<AclPrivilege>,
}

/// RFC 6638 CalDAV Scheduling mailbox kind (`inbox` or `outbox`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScheduleBoxKind {
    Inbox,
    Outbox,
}

impl ScheduleBoxKind {
    /// Return the database string representation (`"inbox"` or `"outbox"`).
    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Outbox => "outbox",
        }
    }

    /// Parse from database string representation.
    pub fn from_db_str(s: &str) -> Option<Self> {
        match s {
            "inbox" => Some(Self::Inbox),
            "outbox" => Some(Self::Outbox),
            _ => None,
        }
    }
}

/// A stored RFC 6638 CalDAV scheduling iTIP message in a principal's inbox or outbox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleMessage {
    pub id: Uuid,
    pub principal_id: Uuid,
    pub box_kind: ScheduleBoxKind,
    pub sender: String,
    pub recipient: String,
    pub method: String,
    pub uid: String,
    pub etag: String,
    pub data: String,
    pub created_at: DateTime<Utc>,
}

/// Parameters for storing a new RFC 6638 scheduling message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewScheduleMessage {
    pub principal_id: Uuid,
    pub box_kind: ScheduleBoxKind,
    pub sender: String,
    pub recipient: String,
    pub method: String,
    pub uid: String,
    pub data: String,
}

/// A collection delegated to a grantee principal via RFC 3744 ACLs (for Apple Calendar proxy).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DelegatedCollection {
    pub collection: Collection,
    pub owner: Principal,
    pub privileges: Vec<AclPrivilege>,
}

/// WebDAV lock scope (RFC 4918 §6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LockScope {
    Exclusive,
    Shared,
}

impl LockScope {
    /// Return database string representation.
    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::Exclusive => "exclusive",
            Self::Shared => "shared",
        }
    }

    /// Parse database string representation.
    pub fn from_db_str(s: &str) -> Option<Self> {
        match s {
            "exclusive" => Some(Self::Exclusive),
            "shared" => Some(Self::Shared),
            _ => None,
        }
    }
}

/// An active RFC 4918 WebDAV lock on a resource or collection path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DavLock {
    pub token: String,
    pub resource_path: String,
    pub owner_principal_id: Uuid,
    pub owner_label: Option<String>,
    pub scope: LockScope,
    pub depth: String,
    pub expires_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
}

/// Parameters for creating a new RFC 4918 WebDAV lock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLock {
    pub resource_path: String,
    pub owner_principal_id: Uuid,
    pub owner_label: Option<String>,
    pub scope: LockScope,
    pub depth: String,
    pub expires_at: DateTime<Utc>,
}

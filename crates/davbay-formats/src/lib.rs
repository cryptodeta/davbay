//! iCalendar (RFC 5545) and vCard (RFC 6350 / 3.0 & 4.0) parser, validator,
//! and metadata extractor for `davbay`.

pub mod error;
pub mod ical;
pub mod lines;
pub mod vcard;

pub use error::FormatError;
pub use ical::{parse_ical_datetime, ICalComponent, ICalComponentKind, ICalendar};
pub use lines::{parse_content_lines, unfold_lines, ContentLine};
pub use vcard::{VCard, VCardVersion};

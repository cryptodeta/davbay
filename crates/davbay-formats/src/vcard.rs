use crate::error::FormatError;
use crate::lines::{parse_content_lines, ContentLine};

/// Supported vCard versions (RFC 2426 v3.0 and RFC 6350 v4.0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VCardVersion {
    V3_0,
    V4_0,
}

impl VCardVersion {
    /// Return the canonical version string.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::V3_0 => "3.0",
            Self::V4_0 => "4.0",
        }
    }
}

/// A parsed and validated vCard 3.0 / 4.0 object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VCard {
    pub version: VCardVersion,
    pub uid: Option<String>,
    pub fn_name: String,
    pub n: Option<String>,
    pub emails: Vec<String>,
    pub phones: Vec<String>,
    pub org: Option<String>,
    pub nickname: Option<String>,
    pub note: Option<String>,
    pub properties: Vec<ContentLine>,
}

impl VCard {
    /// Parse and validate a vCard 3.0 or 4.0 payload.
    pub fn parse(input: &str) -> Result<Self, FormatError> {
        let lines = parse_content_lines(input)?;
        if lines.is_empty() {
            return Err(FormatError::InvalidWrapper("empty vCard payload".into()));
        }

        let first = &lines[0];
        if first.name != "BEGIN" || !first.value.eq_ignore_ascii_case("VCARD") {
            return Err(FormatError::InvalidWrapper("expected BEGIN:VCARD".into()));
        }
        let last = lines.last().expect("non-empty checked");
        if last.name != "END" || !last.value.eq_ignore_ascii_case("VCARD") {
            return Err(FormatError::InvalidWrapper("expected END:VCARD".into()));
        }

        let mut version: Option<VCardVersion> = None;
        let mut uid = None;
        let mut fn_name = None;
        let mut n = None;
        let mut emails = Vec::new();
        let mut phones = Vec::new();
        let mut org = None;
        let mut nickname = None;
        let mut note = None;
        let mut properties = Vec::new();

        for line in &lines[1..lines.len() - 1] {
            match line.name.as_str() {
                "VERSION" => {
                    version = match line.value.trim() {
                        "3.0" => Some(VCardVersion::V3_0),
                        "4.0" => Some(VCardVersion::V4_0),
                        other => return Err(FormatError::UnsupportedVersion(other.to_owned())),
                    };
                }
                "UID" => uid = Some(line.value.clone()),
                "FN" => fn_name = Some(line.value.clone()),
                "N" => n = Some(line.value.clone()),
                "EMAIL" => emails.push(line.value.clone()),
                "TEL" => phones.push(line.value.clone()),
                "ORG" => org = Some(line.value.clone()),
                "NICKNAME" => nickname = Some(line.value.clone()),
                "NOTE" => note = Some(line.value.clone()),
                _ => {}
            }
            properties.push(line.clone());
        }

        let version = version.ok_or(FormatError::MissingProperty("VERSION"))?;
        let fn_name = fn_name
            .filter(|s| !s.trim().is_empty())
            .ok_or(FormatError::MissingProperty("FN"))?;

        Ok(Self {
            version,
            uid,
            fn_name,
            n,
            emails,
            phones,
            org,
            nickname,
            note,
            properties,
        })
    }

    /// Evaluate a CardDAV `addressbook-query` property/text-match filter (case-insensitive).
    pub fn matches_filter(&self, prop_name: Option<&str>, text_match: Option<&str>) -> bool {
        let Some(prop) = prop_name else {
            return true;
        };
        let matching_props: Vec<&ContentLine> = self
            .properties
            .iter()
            .filter(|p| p.name.eq_ignore_ascii_case(prop))
            .collect();
        if matching_props.is_empty() {
            return false;
        }
        let Some(needle) = text_match else {
            return true;
        };
        let needle_lower = needle.to_ascii_lowercase();
        matching_props
            .iter()
            .any(|p| p.value.to_ascii_lowercase().contains(&needle_lower))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_VCARD_4: &str = "BEGIN:VCARD
VERSION:4.0
UID:urn:uuid:4fbe8971-0bc3-424c-9c26-36c3e1eff6b1
FN:Foisal Islam
N:Islam;Foisal;;;
EMAIL;TYPE=work:foisal@example.com
TEL;TYPE=cell:+8801700000000
ORG:Mailox
END:VCARD
";

    #[test]
    fn parses_vcard_4_and_filters() {
        let card = VCard::parse(SAMPLE_VCARD_4).expect("valid vcard should parse");
        assert_eq!(card.version, VCardVersion::V4_0);
        assert_eq!(card.fn_name, "Foisal Islam");
        assert_eq!(card.emails, vec!["foisal@example.com"]);
        assert_eq!(card.phones, vec!["+8801700000000"]);
        assert!(card.matches_filter(Some("EMAIL"), Some("FOISAL@")));
        assert!(!card.matches_filter(Some("EMAIL"), Some("other@")));
    }

    #[test]
    fn parses_vcard_3_and_rejects_missing_fn() {
        let v3 = "BEGIN:VCARD
VERSION:3.0
FN:Alice
item1.EMAIL:alice@example.com
END:VCARD";
        let card = VCard::parse(v3).expect("v3 should parse");
        assert_eq!(card.version, VCardVersion::V3_0);
        assert_eq!(card.emails, vec!["alice@example.com"]);

        let no_fn = "BEGIN:VCARD
VERSION:4.0
EMAIL:no-fn@example.com
END:VCARD";
        assert_eq!(
            VCard::parse(no_fn).unwrap_err(),
            FormatError::MissingProperty("FN")
        );
    }
}

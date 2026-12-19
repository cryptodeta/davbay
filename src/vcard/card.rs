use crate::vcard::error::VCardError;
use crate::vcard::filter::{CardFilter, FilterTest, MatchType, PropFilter, TextMatch};

/// Supported vCard versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VCardVersion {
    /// RFC 2426 (vCard 3.0)
    V3_0,
    /// RFC 6350 (vCard 4.0)
    V4_0,
}

impl VCardVersion {
    /// Return the wire representation (`"3.0"` or `"4.0"`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::V3_0 => "3.0",
            Self::V4_0 => "4.0",
        }
    }
}

/// A single vCard content line with optional Apple/Thunderbird property group prefix
/// (e.g. `item1.EMAIL;TYPE=INTERNET:alice@example.com`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VCardProperty {
    /// Optional group prefix (e.g. `item1`), preserved on round-trip serialization.
    pub group: Option<String>,
    /// Uppercase property name (e.g. `FN`, `N`, `EMAIL`, `TEL`, `ADR`, `ORG`).
    pub name: String,
    /// Property parameters as `(UPPERCASE_NAME, value)` pairs.
    pub params: Vec<(String, String)>,
    /// Raw property value.
    pub value: String,
}

impl VCardProperty {
    /// Create an ungrouped property without parameters.
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            group: None,
            name: name.into().to_ascii_uppercase(),
            params: Vec::new(),
            value: value.into(),
        }
    }

    /// Return the first parameter matching `key` (case-insensitive).
    pub fn param(&self, key: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }

    /// Serialize this property into a 75-octet folded vCard content line.
    pub fn to_folded_string(&self) -> String {
        let mut raw = String::with_capacity(self.name.len() + self.value.len() + 16);
        if let Some(ref grp) = self.group {
            raw.push_str(grp);
            raw.push('.');
        }
        raw.push_str(&self.name);
        for (k, v) in &self.params {
            raw.push(';');
            raw.push_str(k);
            raw.push('=');
            if v.contains(':') || v.contains(';') || v.contains(',') {
                raw.push('"');
                raw.push_str(&v.replace('"', ""));
                raw.push('"');
            } else {
                raw.push_str(v);
            }
        }
        raw.push(':');
        raw.push_str(&self.value);
        fold_line(&raw)
    }
}

/// Parsed vCard 3.0 (RFC 2426) or vCard 4.0 (RFC 6350) contact object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VCard {
    pub version: VCardVersion,
    pub properties: Vec<VCardProperty>,
}

impl VCard {
    /// Parse a vCard 3.0 or 4.0 payload.
    pub fn parse(input: &str) -> Result<Self, VCardError> {
        let lines = parse_lines(input)?;
        let first = lines.first().ok_or(VCardError::MissingEnvelope)?;
        let last = lines.last().ok_or(VCardError::MissingEnvelope)?;

        if first.name != "BEGIN"
            || !first.value.eq_ignore_ascii_case("VCARD")
            || last.name != "END"
            || !last.value.eq_ignore_ascii_case("VCARD")
        {
            return Err(VCardError::MissingEnvelope);
        }

        let properties = lines[1..lines.len() - 1].to_vec();
        let version_str = properties
            .iter()
            .find(|p| p.name == "VERSION")
            .map(|p| p.value.trim())
            .ok_or(VCardError::MissingProperty("VERSION"))?;

        let version = match version_str {
            "3.0" => VCardVersion::V3_0,
            "4.0" => VCardVersion::V4_0,
            other => return Err(VCardError::UnsupportedVersion(other.to_owned())),
        };

        Ok(Self {
            version,
            properties,
        })
    }

    /// Serialize this vCard back to CRLF wire format with 75-octet folding and preserved groups.
    pub fn to_vcard_string(&self) -> String {
        let mut out = String::from("BEGIN:VCARD\r\n");
        let has_version = self.properties.iter().any(|p| p.name == "VERSION");
        if !has_version {
            out.push_str("VERSION:");
            out.push_str(self.version.as_str());
            out.push_str("\r\n");
        }
        for prop in &self.properties {
            out.push_str(&prop.to_folded_string());
            out.push_str("\r\n");
        }
        out.push_str("END:VCARD\r\n");
        out
    }

    /// Return the first property matching `name` (case-insensitive, ignoring group prefix).
    pub fn property(&self, name: &str) -> Option<&VCardProperty> {
        self.properties
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
    }

    /// Return all properties matching `name` (case-insensitive, ignoring group prefix).
    pub fn properties_named<'a>(
        &'a self,
        name: &'a str,
    ) -> impl Iterator<Item = &'a VCardProperty> {
        self.properties
            .iter()
            .filter(move |p| p.name.eq_ignore_ascii_case(name))
    }

    /// Return the first value of property `name`.
    pub fn property_value(&self, name: &str) -> Option<&str> {
        self.property(name).map(|p| p.value.as_str())
    }

    /// Return all properties belonging to a specific Apple/Thunderbird group (e.g. `item1`).
    pub fn properties_in_group<'a>(
        &'a self,
        group: &'a str,
    ) -> impl Iterator<Item = &'a VCardProperty> {
        self.properties.iter().filter(move |p| {
            p.group
                .as_deref()
                .is_some_and(|g| g.eq_ignore_ascii_case(group))
        })
    }

    /// Formatted name (`FN`).
    pub fn fn_name(&self) -> Option<&str> {
        self.property_value("FN")
    }

    /// Structured name (`N`).
    pub fn structured_name(&self) -> Option<&str> {
        self.property_value("N")
    }

    /// Unique identifier (`UID`).
    pub fn uid(&self) -> Option<&str> {
        self.property_value("UID")
    }

    /// Revision timestamp (`REV`).
    pub fn rev(&self) -> Option<&str> {
        self.property_value("REV")
    }

    /// Organization (`ORG`).
    pub fn org(&self) -> Option<&str> {
        self.property_value("ORG")
    }

    /// Job title (`TITLE`).
    pub fn title(&self) -> Option<&str> {
        self.property_value("TITLE")
    }

    /// Note (`NOTE`).
    pub fn note(&self) -> Option<&str> {
        self.property_value("NOTE")
    }

    /// Birthday (`BDAY`).
    pub fn bday(&self) -> Option<&str> {
        self.property_value("BDAY")
    }

    /// All `EMAIL` values (including grouped ones like `item1.EMAIL`).
    pub fn emails(&self) -> Vec<&str> {
        self.properties_named("EMAIL")
            .map(|p| p.value.as_str())
            .collect()
    }

    /// All `TEL` values.
    pub fn telephones(&self) -> Vec<&str> {
        self.properties_named("TEL")
            .map(|p| p.value.as_str())
            .collect()
    }

    /// All `ADR` values.
    pub fn addresses(&self) -> Vec<&str> {
        self.properties_named("ADR")
            .map(|p| p.value.as_str())
            .collect()
    }

    /// All `URL` values.
    pub fn urls(&self) -> Vec<&str> {
        self.properties_named("URL")
            .map(|p| p.value.as_str())
            .collect()
    }

    /// All `CATEGORIES` values (split by comma).
    pub fn categories(&self) -> Vec<&str> {
        self.properties_named("CATEGORIES")
            .flat_map(|p| p.value.split(',').map(str::trim).filter(|s| !s.is_empty()))
            .collect()
    }

    /// Evaluate a full RFC 6352 `CardFilter` against this vCard.
    pub fn matches_card_filter(&self, filter: &CardFilter) -> bool {
        filter.matches(self)
    }

    /// Convenience helper for simple single-property substring filtering.
    pub fn matches_filter(&self, prop_name: Option<&str>, text_match: Option<&str>) -> bool {
        let Some(prop) = prop_name else {
            return true;
        };
        let pf = PropFilter {
            name: prop.to_owned(),
            test: FilterTest::AnyOf,
            is_not_defined: false,
            param_filters: Vec::new(),
            text_matches: text_match
                .map(|t| {
                    vec![TextMatch {
                        value: t.to_owned(),
                        match_type: MatchType::Contains,
                        negate_condition: false,
                        case_sensitive: false,
                    }]
                })
                .unwrap_or_default(),
        };
        let cf = CardFilter {
            test: FilterTest::AnyOf,
            prop_filters: vec![pf],
        };
        cf.matches(self)
    }
}

fn parse_lines(input: &str) -> Result<Vec<VCardProperty>, VCardError> {
    let mut unfolded: Vec<String> = Vec::new();
    for raw_line in input.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if let Some(rest) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')) {
            if let Some(prev) = unfolded.last_mut() {
                prev.push_str(rest);
                continue;
            }
        }
        if !line.is_empty() {
            unfolded.push(line.to_owned());
        }
    }

    let mut out = Vec::with_capacity(unfolded.len());
    for line in unfolded {
        out.push(parse_single_line(&line)?);
    }
    Ok(out)
}

fn parse_single_line(line: &str) -> Result<VCardProperty, VCardError> {
    let mut in_quotes = false;
    let mut colon_idx = None;
    for (idx, ch) in line.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ':' if !in_quotes => {
                colon_idx = Some(idx);
                break;
            }
            _ => {}
        }
    }

    let colon = colon_idx.ok_or_else(|| VCardError::MalformedLine(line.to_owned()))?;
    let head = &line[..colon];
    let value = line[colon + 1..].to_owned();

    let mut parts = split_unquoted(head, ';');
    let raw_name = parts
        .next()
        .ok_or_else(|| VCardError::MalformedLine(line.to_owned()))?
        .trim();
    if raw_name.is_empty() {
        return Err(VCardError::MalformedLine(line.to_owned()));
    }

    let (group, name) = if let Some((grp, prop)) = raw_name.split_once('.') {
        if prop.is_empty() {
            return Err(VCardError::MalformedLine(line.to_owned()));
        }
        (Some(grp.to_owned()), prop.to_ascii_uppercase())
    } else {
        (None, raw_name.to_ascii_uppercase())
    };

    let mut params = Vec::new();
    for p in parts {
        let p = p.trim();
        if p.is_empty() {
            continue;
        }
        if let Some((k, v)) = p.split_once('=') {
            let key = k.trim().to_ascii_uppercase();
            // Handle comma-separated multi-value parameters (e.g. TYPE=WORK,VOICE).
            for sub in split_unquoted(v, ',') {
                let clean = sub.trim().trim_matches('"').to_owned();
                if !clean.is_empty() {
                    params.push((key.clone(), clean));
                }
            }
        } else {
            // vCard 3.0 shorthand parameter without key (e.g. ";WORK" -> TYPE=WORK).
            params.push(("TYPE".into(), p.trim_matches('"').to_owned()));
        }
    }

    Ok(VCardProperty {
        group,
        name,
        params,
        value,
    })
}

fn split_unquoted(s: &str, sep: char) -> impl Iterator<Item = &str> {
    let mut start = 0usize;
    let mut in_quotes = false;
    let mut indices = Vec::new();
    for (idx, ch) in s.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c == sep && !in_quotes => {
                indices.push((start, idx));
                start = idx + ch.len_utf8();
            }
            _ => {}
        }
    }
    indices.push((start, s.len()));
    indices.into_iter().map(move |(a, b)| &s[a..b])
}

fn fold_line(line: &str) -> String {
    if line.len() <= 75 {
        return line.to_owned();
    }
    let mut out = String::with_capacity(line.len() + (line.len() / 74) * 3);
    let mut chunk_bytes = 0usize;
    for ch in line.chars() {
        let ch_len = ch.len_utf8();
        if chunk_bytes + ch_len > 75 && chunk_bytes > 0 {
            out.push_str("\r\n ");
            chunk_bytes = 1;
        }
        out.push(ch);
        chunk_bytes += ch_len;
    }
    out
}

#[cfg(test)]
mod adversarial_tests {
    use super::VCard;

    #[test]
    fn adversarial_malformed_vcard_corpus_never_panics() {
        let corpus = [
            "",
            "\r\n\t ",
            "BEGIN:VCARD\r\n",
            "BEGIN:VCARD\r\nEND:VCARD\r\n",
            "BEGIN:VCARD\r\nVERSION:9.9\r\nFN:Test\r\nEND:VCARD\r\n",
            "BEGIN:VCARD\r\nVERSION:4.0\r\n;::;;;\r\nitem1.TEL;TYPE=\"unterminated:123\r\nFN:🎉বাংলা\r\nEND:VCARD\r\n",
            "BEGIN:VCARD\0\r\nVERSION:3.0\r\nN:;;;;;;\r\nADR;TYPE=WORK:;;123\r\nEND:VCARD\r\n",
            "NOT A VCARD AT ALL",
        ];
        for sample in corpus {
            if let Ok(card) = VCard::parse(sample) {
                let _ = card.to_vcard_string();
                let _ = card.uid();
                let _ = card.fn_name();
            }
        }
    }
}

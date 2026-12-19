use crate::ical::error::IcalError;

/// A single unfolded RFC 5545 content line (`NAME *(";" param) ":" value`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentLine {
    /// Uppercase property name (e.g. `DTSTART`, `SUMMARY`, `RRULE`).
    pub name: String,
    /// Property parameters as `(UPPERCASE_NAME, value)` pairs.
    pub params: Vec<(String, String)>,
    /// Raw property value after the first unquoted `:`.
    pub value: String,
}

impl ContentLine {
    /// Create a content line without parameters.
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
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

    /// Serialize this content line into RFC 5545 wire format, folded at 75 octets with `\r\n `.
    pub fn to_folded_string(&self) -> String {
        let mut raw = String::with_capacity(self.name.len() + self.value.len() + 16);
        raw.push_str(&self.name);
        for (k, v) in &self.params {
            raw.push(';');
            raw.push_str(k);
            raw.push('=');
            if needs_param_quoting(v) {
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

fn needs_param_quoting(v: &str) -> bool {
    v.contains(':') || v.contains(';') || v.contains(',')
}

/// Fold a single logical content line at 75 octets per RFC 5545 §3.1,
/// respecting UTF-8 character boundaries.
pub fn fold_line(line: &str) -> String {
    if line.len() <= 75 {
        return line.to_owned();
    }

    let mut out = String::with_capacity(line.len() + (line.len() / 74) * 3);
    let mut chunk_bytes = 0usize;
    let mut limit = 75usize;

    for ch in line.chars() {
        let ch_len = ch.len_utf8();
        if chunk_bytes + ch_len > limit && chunk_bytes > 0 {
            out.push_str("\r\n ");
            chunk_bytes = 1; // leading continuation space counts toward the 75 octets
            limit = 75;
        }
        out.push(ch);
        chunk_bytes += ch_len;
    }

    out
}

/// Unfold RFC 5545 continuation lines (`CRLF/LF` followed by a single `SPACE` or `HTAB`)
/// and parse each non-empty line into a `ContentLine`.
pub fn parse_content_lines(input: &str) -> Result<Vec<ContentLine>, IcalError> {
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

fn parse_single_line(line: &str) -> Result<ContentLine, IcalError> {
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

    let colon = colon_idx.ok_or_else(|| IcalError::MalformedLine(line.to_owned()))?;
    let head = &line[..colon];
    let value = line[colon + 1..].to_owned();

    let mut parts = split_unquoted(head, ';');
    let raw_name = parts
        .next()
        .ok_or_else(|| IcalError::MalformedLine(line.to_owned()))?
        .trim();
    if raw_name.is_empty() {
        return Err(IcalError::MalformedLine(line.to_owned()));
    }
    let name = raw_name.to_ascii_uppercase();

    let mut params = Vec::new();
    for p in parts {
        if let Some((k, v)) = p.split_once('=') {
            let clean_val = v.trim().trim_matches('"').to_owned();
            params.push((k.trim().to_ascii_uppercase(), clean_val));
        }
    }

    Ok(ContentLine {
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

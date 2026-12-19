use crate::vcard::card::VCard;

/// Logical combinator for `addressbook-query` filters (RFC 6352 §10.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FilterTest {
    /// At least one child filter must match (`test="anyof"`, the RFC 6352 default).
    #[default]
    AnyOf,
    /// All child filters must match (`test="allof"`).
    AllOf,
}

/// Match operator for `<CARD:text-match>` (RFC 6352 §10.5.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MatchType {
    #[default]
    Contains,
    Equals,
    StartsWith,
    EndsWith,
}

/// A `<CARD:text-match>` predicate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextMatch {
    pub value: String,
    pub match_type: MatchType,
    pub negate_condition: bool,
    pub case_sensitive: bool,
}

impl TextMatch {
    /// Create a default case-insensitive `contains` text match.
    pub fn contains(value: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            match_type: MatchType::Contains,
            negate_condition: false,
            case_sensitive: false,
        }
    }

    /// Evaluate this text match against `candidate`.
    pub fn matches(&self, candidate: &str) -> bool {
        let raw_match = if self.case_sensitive {
            match self.match_type {
                MatchType::Contains => candidate.contains(&self.value),
                MatchType::Equals => candidate == self.value,
                MatchType::StartsWith => candidate.starts_with(&self.value),
                MatchType::EndsWith => candidate.ends_with(&self.value),
            }
        } else {
            let hay = candidate.to_ascii_lowercase();
            let needle = self.value.to_ascii_lowercase();
            match self.match_type {
                MatchType::Contains => hay.contains(&needle),
                MatchType::Equals => hay == needle,
                MatchType::StartsWith => hay.starts_with(&needle),
                MatchType::EndsWith => hay.ends_with(&needle),
            }
        };

        if self.negate_condition {
            !raw_match
        } else {
            raw_match
        }
    }
}

/// A `<CARD:param-filter>` predicate (RFC 6352 §10.5.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParamFilter {
    pub name: String,
    pub is_not_defined: bool,
    pub text_match: Option<TextMatch>,
}

/// A `<CARD:prop-filter>` predicate (RFC 6352 §10.5.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropFilter {
    pub name: String,
    pub test: FilterTest,
    pub is_not_defined: bool,
    pub param_filters: Vec<ParamFilter>,
    pub text_matches: Vec<TextMatch>,
}

/// Top-level `<CARD:filter>` predicate for CardDAV `addressbook-query`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CardFilter {
    pub test: FilterTest,
    pub prop_filters: Vec<PropFilter>,
}

impl CardFilter {
    /// Evaluate this filter against a parsed `VCard`.
    /// An empty `prop_filters` list matches every vCard.
    pub fn matches(&self, card: &VCard) -> bool {
        if self.prop_filters.is_empty() {
            return true;
        }
        match self.test {
            FilterTest::AnyOf => self.prop_filters.iter().any(|pf| pf.matches(card)),
            FilterTest::AllOf => self.prop_filters.iter().all(|pf| pf.matches(card)),
        }
    }
}

impl PropFilter {
    /// Evaluate this property filter against `card`.
    pub fn matches(&self, card: &VCard) -> bool {
        let props: Vec<_> = card.properties_named(&self.name).collect();
        if self.is_not_defined {
            return props.is_empty();
        }
        if props.is_empty() {
            return false;
        }
        if self.param_filters.is_empty() && self.text_matches.is_empty() {
            return true;
        }

        props.iter().any(|prop| {
            let mut results = Vec::new();
            for tm in &self.text_matches {
                results.push(tm.matches(&prop.value));
            }
            for pf in &self.param_filters {
                let param_vals: Vec<&str> = prop
                    .params
                    .iter()
                    .filter(|(k, _)| k.eq_ignore_ascii_case(&pf.name))
                    .map(|(_, v)| v.as_str())
                    .collect();
                let p_match = if pf.is_not_defined {
                    param_vals.is_empty()
                } else if param_vals.is_empty() {
                    false
                } else if let Some(ref tm) = pf.text_match {
                    param_vals.iter().any(|v| tm.matches(v))
                } else {
                    true
                };
                results.push(p_match);
            }

            match self.test {
                FilterTest::AnyOf => results.iter().any(|&r| r),
                FilterTest::AllOf => results.iter().all(|&r| r),
            }
        })
    }
}

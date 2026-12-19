//! RFC 6350 (vCard 4.0) and RFC 2426 (vCard 3.0) parser, serializer, and CardDAV query filter engine.

pub mod card;
pub mod error;
pub mod filter;

pub use card::{VCard, VCardProperty, VCardVersion};
pub use error::VCardError;
pub use filter::{CardFilter, FilterTest, MatchType, ParamFilter, PropFilter, TextMatch};

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_VCARD_4: &str = "BEGIN:VCARD\r\nVERSION:4.0\r\nUID:urn:uuid:11111111-2222-3333-4444-555555555555\r\nFN:Alice Example\r\nN:Example;Alice;;;\r\nORG:Mailox Corp\r\nTITLE:Principal Engineer\r\nitem1.EMAIL;TYPE=WORK:alice@mailox.local\r\nitem1.X-ABLabel:_$!<Work>!$_\r\nTEL;TYPE=CELL,VOICE:+8801700000000\r\nADR;TYPE=WORK:;;123 Main St;Dhaka;;1000;Bangladesh\r\nCATEGORIES:Engineering,Rust\r\nURL:https://mailox.local\r\nBDAY:19900515\r\nNOTE:Builds mail engines\r\nREV:20261218T120000Z\r\nEND:VCARD\r\n";

    #[test]
    fn parses_and_roundtrips_vcard_with_apple_item_groups() {
        let card = VCard::parse(SAMPLE_VCARD_4).expect("valid vcard 4.0");
        assert_eq!(card.version, VCardVersion::V4_0);
        assert_eq!(card.fn_name(), Some("Alice Example"));
        assert_eq!(card.org(), Some("Mailox Corp"));
        assert_eq!(card.title(), Some("Principal Engineer"));
        assert_eq!(card.emails(), vec!["alice@mailox.local"]);
        assert_eq!(card.telephones(), vec!["+8801700000000"]);
        assert_eq!(card.categories(), vec!["Engineering", "Rust"]);
        assert_eq!(card.properties_in_group("item1").count(), 2);

        let serialized = card.to_vcard_string();
        assert!(serialized.contains("item1.EMAIL"));
        assert!(serialized.contains("item1.X-ABLABEL"));
        let reparsed = VCard::parse(&serialized).expect("round-trip");
        assert_eq!(reparsed.emails(), card.emails());
        assert_eq!(reparsed.properties_in_group("item1").count(), 2);
    }

    #[test]
    fn parses_vcard_3_0_shorthand_params() {
        let raw = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Bob Legacy\r\nEMAIL;INTERNET;WORK:bob@example.com\r\nEND:VCARD\r\n";
        let card = VCard::parse(raw).expect("valid vcard 3.0");
        assert_eq!(card.version, VCardVersion::V3_0);
        let email_prop = card.property("EMAIL").unwrap();
        assert!(email_prop
            .params
            .iter()
            .any(|(k, v)| k == "TYPE" && v == "WORK"));
    }

    #[test]
    fn evaluates_rich_carddav_filters() {
        let card = VCard::parse(SAMPLE_VCARD_4).unwrap();

        // starts-with + param-filter TYPE=WORK on grouped item1.EMAIL
        let f1 = CardFilter {
            test: FilterTest::AllOf,
            prop_filters: vec![
                PropFilter {
                    name: "EMAIL".into(),
                    test: FilterTest::AllOf,
                    is_not_defined: false,
                    param_filters: vec![ParamFilter {
                        name: "TYPE".into(),
                        is_not_defined: false,
                        text_match: Some(TextMatch {
                            value: "WORK".into(),
                            match_type: MatchType::Equals,
                            negate_condition: false,
                            case_sensitive: false,
                        }),
                    }],
                    text_matches: vec![TextMatch {
                        value: "alice@".into(),
                        match_type: MatchType::StartsWith,
                        negate_condition: false,
                        case_sensitive: false,
                    }],
                },
                PropFilter {
                    name: "NICKNAME".into(),
                    test: FilterTest::AnyOf,
                    is_not_defined: true,
                    param_filters: Vec::new(),
                    text_matches: Vec::new(),
                },
            ],
        };
        assert!(card.matches_card_filter(&f1));

        // negate-condition on ends-with
        let f2 = CardFilter {
            test: FilterTest::AllOf,
            prop_filters: vec![PropFilter {
                name: "EMAIL".into(),
                test: FilterTest::AllOf,
                is_not_defined: false,
                param_filters: Vec::new(),
                text_matches: vec![TextMatch {
                    value: ".local".into(),
                    match_type: MatchType::EndsWith,
                    negate_condition: true,
                    case_sensitive: false,
                }],
            }],
        };
        assert!(!card.matches_card_filter(&f2));
    }
}

//! The pack's own tests, run alone: the declaration, the keys with their marks, and the pure parts (the rules of an
//! address and a redirect, the decoding of a page, the providers' shapes). The pack in a real vault is `tests/gate/`.

use crate::*;
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::{CompiledBody, Declaration, NameTable, NameTables};

/// The names the core owns that the pack uses: Check-in's classes.
struct TheCore;

impl NameTables for TheCore {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        matches!(table, NameTable::CheckinClass) && classes::ALL.contains(name)
    }
}

/// The promise of the declaration: it validates, its pin is stable and the body's, its bytes read back, and every
/// name it uses is its own or the core's.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the web pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()), "one pin, made twice and held by the body");
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&TheCore), Vec::new(), "every class, effect, power and port it names is declared");
    for word in words::ERROR_WORDS.iter().chain(words::RECEIPT_WORDS) {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

mod address_rules {
    use crate::address::*;
    use proptest::prelude::*;
    use std::collections::BTreeSet;
    use url::Url;

    fn url(raw: &str) -> Url {
        Url::parse(raw).expect("a test address parses")
    }

    fn floor(entries: &[&str]) -> Vec<String> {
        entries.iter().map(|e| e.to_string()).collect()
    }

    /// The old `parse_web_url`: a login is named as such, another scheme is refused, the fragment goes.
    #[test]
    fn a_callers_address_is_read_as_the_old_fetch_read_it() {
        assert_eq!(parse_web_address("http://a:b@example.com/").unwrap_err().0, crate::words::LOGIN_IN_ADDRESS);
        assert_eq!(parse_web_address("ftp://example.com/").unwrap_err().0, crate::words::NOT_A_WEB_ADDRESS);
        assert_eq!(parse_web_address("not an address").unwrap_err().0, crate::words::NOT_A_WEB_ADDRESS);
        assert_eq!(parse_web_address("https://Example.COM/a#part").unwrap().as_str(), "https://example.com/a");
    }

    /// The old redaction: the spellings the parser reads as a login are redacted too, and the refusal repeats none.
    #[test]
    fn no_word_repeats_a_login_in_any_spelling_the_parser_reads() {
        for raw in ["http://user:secret-pw@example.com/", "http:user:secret-pw@example.com/", "http:\\\\user:secret-pw@example.com/"] {
            assert!(!redact(raw).contains("secret-pw"), "{raw} -> {}", redact(raw));
        }
        assert!(!redact_text("http://user:secret-pw@/x").contains("secret-pw"));
        assert_eq!(redact("https://example.com/a"), "https://example.com/a");
    }

    /// The old link list: joined, web addresses only, sorted by bytes, once each.
    #[test]
    fn a_pages_links_are_joined_sorted_and_kept_once() {
        let base = url("https://example.com/dir/page");
        let links = link_list(["b", "/a", "https://example.com/a#x", "mailto:x@example.com", "http://u:p@example.com/"], &base);
        assert_eq!(links, vec!["https://example.com/a".to_string(), "https://example.com/dir/b".to_string()]);
    }

    /// Only 301, 302, 303, 307 and 308 are followed.
    #[test]
    fn only_the_five_redirect_statuses_are_followed() {
        let followed: Vec<u16> = (100..600).filter(|s| is_followed_redirect(*s)).collect();
        assert_eq!(followed, vec![301, 302, 303, 307, 308]);
    }

    /// An address spelt as IPv4-mapped IPv6 or as NAT64 is judged as the IPv4 address it carries (old egress.rs).
    #[test]
    fn a_mapped_or_nat64_spelling_of_a_floor_address_is_in_the_floor() {
        let f = floor(&["169.254.169.254", "10.0.0.0/8", "metadata.google.internal"]);
        for raw in ["http://169.254.169.254/latest", "http://[::ffff:169.254.169.254]/", "http://[64:ff9b::a9fe:a9fe]/", "http://10.1.2.3/", "http://Metadata.Google.Internal./x"] {
            assert!(in_floor(&url(raw), &f), "{raw} is in the floor");
        }
        for raw in ["http://169.254.169.253/", "http://11.0.0.1/", "http://example.com/"] {
            assert!(!in_floor(&url(raw), &f), "{raw} is not in the floor");
        }
    }

    /// The hop rules of old `next_hop` (FIX 4734): no `Location` is not followed; a hop to the floor is refused
    /// whatever login it carries; a login or another scheme is refused; a loop and one hop too many are refused.
    #[test]
    fn a_redirect_is_judged_before_it_leaves() {
        let f = floor(&["169.254.169.254"]);
        let rules = HopRules { floor: &f, pinned_origin: None, hops: 2 };
        let from = url("https://example.com/a");
        let mut chain = BTreeSet::from([from.to_string()]);
        assert_eq!(rules.next_hop(&from, None, &mut chain), Err(HopRefused::NoLocation));
        assert!(matches!(rules.next_hop(&from, Some(b"http://u:p@169.254.169.254/"), &mut chain), Err(HopRefused::Floor(_))));
        assert!(matches!(rules.next_hop(&from, Some(b"http://u:p@example.com/"), &mut chain), Err(HopRefused::Unsafe(_))));
        assert!(matches!(rules.next_hop(&from, Some(b"ftp://example.com/"), &mut chain), Err(HopRefused::Unsafe(_))));
        assert_eq!(rules.next_hop(&from, Some(b"/b"), &mut chain).unwrap().as_str(), "https://example.com/b");
        assert!(matches!(rules.next_hop(&from, Some(b"/a"), &mut chain), Err(HopRefused::TooMany(_))), "back to an address reached");
        assert_eq!(rules.next_hop(&from, Some(b"/c"), &mut chain).unwrap().as_str(), "https://example.com/c");
        assert!(matches!(rules.next_hop(&from, Some(b"/d"), &mut chain), Err(HopRefused::TooMany(_))), "a third hop of two");
        let pinned = HopRules { floor: &f, pinned_origin: Some("https://example.com:443"), hops: 10 };
        assert!(matches!(pinned.next_hop(&from, Some(b"https://other.example/"), &mut BTreeSet::new()), Err(HopRefused::OtherSite(_))));
        assert!(HopRefused::Floor(String::new()).ends_ladder() && !HopRefused::NoLocation.ends_ladder() && !HopRefused::TooMany(String::new()).ends_ladder());
    }

    proptest! {
        /// Every address of a network in the floor is in it, in each of its three spellings; none outside is.
        #[test]
        fn a_network_in_the_floor_holds_every_address_inside_it(a in 0u8..=255, b in 0u8..=255, c in 0u8..=255) {
            let f = floor(&["10.0.0.0/8"]);
            let inside = format!("http://10.{a}.{b}.{c}/");
            let mapped = format!("http://[::ffff:10.{a}.{b}.{c}]/");
            let nat64 = format!("http://[64:ff9b::10.{a}.{b}.{c}]/");
            prop_assert!(in_floor(&url(&inside), &f) && in_floor(&url(&mapped), &f) && in_floor(&url(&nat64), &f));
            let outside = format!("http://11.{a}.{b}.{c}/");
            prop_assert!(!in_floor(&url(&outside), &f));
        }

        /// A chain of redirects is followed up to the hops allowed and refused at the next, whatever the number.
        #[test]
        fn a_chain_of_redirects_ends_at_the_hops_allowed(hops in 0usize..12) {
            let f = Vec::new();
            let rules = HopRules { floor: &f, pinned_origin: None, hops };
            let mut from = url("https://example.com/0");
            let mut chain = BTreeSet::from([from.to_string()]);
            for n in 1..=hops {
                from = rules.next_hop(&from, Some(format!("/{n}").as_bytes()), &mut chain).expect("within the hops");
            }
            prop_assert!(matches!(rules.next_hop(&from, Some(b"/next"), &mut chain), Err(HopRefused::TooMany(_))));
        }
    }
}

mod page_decoding {
    use crate::render::*;
    use url::Url;

    /// The old ceiling: at it is read, one byte over is not.
    #[test]
    fn a_body_at_the_ceiling_is_read_and_one_byte_over_is_not() {
        assert_eq!(within_ceiling(&[b'a'; 16], 16), Ok(()));
        assert_eq!(within_ceiling(&[b'a'; 17], 16), Err(Unread::TooLarge(16)));
    }

    /// The old charset precedence: a decoy inside a quoted parameter is no charset; a BOM outranks the header;
    /// a malformed sequence and an unknown charset are refusals, never replacement characters.
    #[test]
    fn the_charset_is_read_as_the_old_decoder_read_it() {
        assert_eq!(declared_charset_label("text/html; note=\"x;charset=windows-1252\"; charset=utf-8").as_deref(), Some("utf-8"));
        assert_eq!(declared_charset_label("text/html; charset=\"iso-8859-1\"").as_deref(), Some("iso-8859-1"));
        assert_eq!(decode(b"caf\xe9", Some("text/html; charset=iso-8859-1")).unwrap(), "café");
        assert_eq!(decode(b"\xef\xbb\xbfcaf\xc3\xa9", Some("text/html; charset=iso-8859-1")).unwrap(), "café");
        assert!(matches!(decode(b"caf\xe9", None), Err(Unread::NotText(_))));
        assert!(matches!(decode(b"x", Some("text/html; charset=no-such-charset")), Err(Unread::NotText(_))));
    }

    /// The one extraction: the title, the page's own address from its canonical link, its links sorted and once.
    #[test]
    fn a_page_is_extracted_into_text_title_its_own_address_and_links() {
        let html = r#"<html><head><title>A test page</title><link rel="canonical" href="/canonical"></head><body><article><h1>A test page</h1><p>The words of a page that is long enough for readability to keep it as an article, with more words after these words.</p><p><a href="/b">b</a> <a href="/a">a</a> <a href="/a">a again</a></p></article></body></html>"#;
        let page = extract(html, &Url::parse("https://example.com/page#x").unwrap()).expect("extracted");
        assert_eq!(page.title, "A test page");
        assert!(page.text.contains("long enough for readability"));
        assert_eq!(page.links, vec!["https://example.com/a".to_string(), "https://example.com/b".to_string()]);
        assert_eq!(page.final_address.as_deref(), Some("https://example.com/page"));
    }
}

mod provider_shapes {
    use crate::declaration::requests;
    use crate::providers::*;
    use core_pack_api::decls::secret::RequestClass;

    /// Each provider's search request is a row of the declared table, of the class pay, and carries no key.
    #[test]
    fn every_search_request_is_a_declared_row_of_the_class_pay_and_carries_no_key() {
        let table = requests();
        for provider in Provider::ALL {
            let frame = provider.search_request("a query", 3);
            let row = table.iter().find(|r| r.host == frame.host && r.method == frame.method && r.path == frame.path);
            assert_eq!(row.map(|r| r.class), Some(RequestClass::Pay), "{}", provider.name());
            assert!(frame.login.is_none() && frame.headers.iter().all(|(name, _)| !name.eq_ignore_ascii_case("authorization")));
        }
    }

    /// The answers as the old wires read them: Tavily's credits at the price, Exa's dollars, Brave's tags taken out,
    /// Tinyfish cut to the count, a reply with no cost charged at the price.
    #[test]
    fn each_providers_answer_is_read_as_the_old_wire_read_it() {
        let tavily = Provider::Tavily.read_search(br#"{"results":[{"title":" T ","url":"https://example.com/t","content":"c"}],"usage":{"credits":2}}"#, 5, 8_000).unwrap();
        assert_eq!((tavily.hits[0].title.as_str(), tavily.cost_millionths), ("T", Some(16_000)));
        let exa = Provider::Exa.read_search(br#"{"results":[{"title":"E","url":"https://example.com/e","highlights":["one","two"]}],"costDollars":{"total":0.005}}"#, 5, 1).unwrap();
        assert_eq!((exa.hits[0].snippet.as_str(), exa.cost_millionths), ("one two", Some(5_000)));
        let brave = Provider::Brave.read_search(br#"{"web":{"results":[{"title":"B","url":"https://example.com/b","description":"a <strong>bold</strong> > word"}]}}"#, 5, 7).unwrap();
        assert_eq!((brave.hits[0].snippet.as_str(), brave.cost_millionths), ("a bold > word", Some(7)));
        let tinyfish = Provider::Tinyfish.read_search(br#"{"results":[{"title":"1"},{"title":"2"},{"title":"3"}]}"#, 2, 0).unwrap();
        assert_eq!(tinyfish.hits.len(), 2);
        assert!(Provider::Octen.read_search(b"not json", 1, 0).is_none());
    }
}

mod declared_keys {
    use crate::*;
    use core_pack_api::decls::setting::CompareRule;

    /// One key is RISKY, the floor on destinations: a secret leaving. Its larger list is the stricter.
    #[test]
    fn the_floor_on_destinations_is_the_one_risky_key() {
        let decl = declaration();
        let risky: Vec<_> = decl.keys.iter().filter(|k| k.set_by == core_pack_api::decls::setting::SetBy::Risky).map(|k| k.name.clone()).collect();
        assert_eq!(risky, vec![keys::DESTINATIONS_FLOOR]);
        let floor = decl.keys.iter().find(|k| k.name == keys::DESTINATIONS_FLOOR).unwrap();
        assert_eq!(floor.rule, CompareRule::SupersetIsStricter);
    }

    /// The hash of a page's text is stable and moves with the text.
    #[test]
    fn the_hash_of_a_text_is_stable_and_moves_with_the_text() {
        let hash = |t: &str| core_pack_api::base::fingerprint::Id::of(purposes::TEXT, &[t.as_bytes()]).to_hex();
        assert_eq!(hash("a"), hash("a"));
        assert_ne!(hash("a"), hash("b"));
        assert!(hash("a").bytes().all(|b| b.is_ascii_hexdigit()));
    }
}

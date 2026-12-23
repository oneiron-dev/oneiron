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
    }

    proptest! {
    }
}

mod page_decoding {
    use crate::render::*;
    use url::Url;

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

    /// Defect 1: live paid providers (Tavily, Exa) require a valid `results` array, record actual
    /// provider-billed cost when present (`cost_estimated: false`), and record the list price
    /// (`web.price`) marked estimated (`cost_estimated: true`) when billing is omitted — never
    /// `None`/zero and never pretending it is provider-billed actual cost.
    #[test]
    fn live_paid_providers_reject_malformed_shape_and_mark_missing_billing_estimated() {
        for provider in [Provider::Tavily, Provider::Exa] {
            for malformed in [
                &b"{}"[..],
                br#"{"results":"not-an-array"}"#,
                br#"{"results":[123]}"#,
                br#"{"usage":{"credits":1}}"#,
                br#"{"costDollars":{"total":0.007}}"#,
            ] {
                assert!(
                    provider.read_search(malformed, 5, 8_000).is_none(),
                    "{}: {malformed:?} must be refused",
                    provider.name()
                );
            }
        }
        let tavily_billed = Provider::Tavily
            .read_search(
                br#"{"results":[{"title":"H","url":"https://e.org","content":"c"}],"usage":{"credits":2}}"#,
                5,
                8_000,
            )
            .expect("billed tavily");
        assert_eq!(
            (tavily_billed.cost_millionths, tavily_billed.cost_estimated),
            (Some(16_000), false)
        );
        let tavily_json = serde_json::to_value(&tavily_billed).expect("json");
        assert!(
            tavily_json.get("cost_estimated").is_none(),
            "actual omits estimated flag: {tavily_json}"
        );

        let tavily_no_usage = Provider::Tavily
            .read_search(
                br#"{"results":[{"title":"H","url":"https://e.org","content":"c"}]}"#,
                5,
                8_000,
            )
            .expect("valid results array");
        assert_eq!(
            (tavily_no_usage.cost_millionths, tavily_no_usage.cost_estimated),
            (Some(8_000), true),
            "missing usage records list price marked estimated"
        );
        let est_json = serde_json::to_value(&tavily_no_usage).expect("json");
        assert_eq!(est_json["cost_estimated"], serde_json::json!(true));
        let encoded = postcard::to_allocvec(&tavily_no_usage).unwrap();
        let rt: crate::forms::Hits = postcard::from_bytes(&encoded).unwrap();
        assert_eq!(rt, tavily_no_usage);

        let tavily_bad_usage = Provider::Tavily
            .read_search(
                br#"{"results":[{"title":"H","url":"https://e.org","content":"c"}],"usage":{"credits":-1}}"#,
                5,
                8_000,
            )
            .expect("valid results array");
        assert_eq!(
            (
                tavily_bad_usage.cost_millionths,
                tavily_bad_usage.cost_estimated
            ),
            (Some(8_000), true)
        );

        let exa_no_cost = Provider::Exa
            .read_search(
                br#"{"results":[{"title":"H","url":"https://e.org","highlights":["c"]}]}"#,
                5,
                8_000,
            )
            .expect("valid results array");
        assert_eq!(
            (exa_no_cost.cost_millionths, exa_no_cost.cost_estimated),
            (Some(8_000), true),
            "missing costDollars.total records list price marked estimated"
        );
    }

    /// Defect 7: `EXIT_SEARCH` is a billable paid read outside (`safe_to_repeat: false`), so
    /// `repeats_safely()` returns `false`, while free `EXIT_PAGE` (`safe_to_repeat: true`) returns `true`.
    #[test]
    fn exit_search_does_not_repeat_safely_while_exit_page_does() {
        let decl = crate::declaration();
        let exit = decl
            .ports_offered
            .iter()
            .find(|p| p.name == crate::ports::EXIT)
            .expect("web.exit port");
        let search = exit
            .operation(&crate::ports::EXIT_SEARCH)
            .expect("web.exit.search");
        let page = exit
            .operation(&crate::ports::EXIT_PAGE)
            .expect("web.exit.page");
        assert!(!search.repeats_safely() && search.leaves_vault());
        assert!(page.repeats_safely() && page.leaves_vault());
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
        assert_eq!(risky, vec![keys::DESTINATIONS_FLOOR, keys::CRAWL_OTHER_SITES]);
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

/// The plain read through the body, on a bench whose exit answers as a web server would (the old cases of
/// `crates/oneiron-web-fetch/src/web_fetch/tests.rs`: a page, a redirect, a 404, a body over the ceiling, an address
/// of the floor, a login). The bench stands where the Gate and the host stand; the plain read of the real vault is in
/// `tests/gate/host_exit.rs`.
mod plain_read_on_a_bench {
    use crate::forms::{FetchArgs, Page, RenderAnswer, Rendered};
    use crate::*;
    use core_pack_api::decls::setting::Value;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::grant::Holder;
    use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
    use core_pack_api::rows::store::{Row, RowKey, View};
    use core_pack_api::{ActContext, ActInput, CompiledBody, CoreCalls, FarAnswer, PortAnswer, PortCall, RequestFrame};
    use std::cell::RefCell;

    /// The handle of the key each connected account of the bench keeps in custody.
    fn a_kept_key() -> Id {
        Id::of(Purpose::new("web.bench"), &[b"a kept key"])
    }

    /// The bench's rows: a Tavily and a Brave account connected at the bench's world, and nothing else.
    struct NoRows;
    impl View for NoRows {
        fn get(&self, key: &RowKey) -> Option<Row> {
            let is_asked = |name: &&str| key == &crate::body::search::account_key(name, &place());
            let provider = Name::new(["tavily", "brave"].into_iter().find(is_asked)?);
            let account = crate::forms::ProviderAccount { provider, login: a_kept_key() };
            let stamp = core_pack_api::rows::store::Stamp { who: person(), when: Moment(1), basis: person(), machine: person() };
            Some(Row::new(kinds::PROVIDER_ACCOUNT, place(), stamp, core_pack_api::rows::form::encode(&account).expect("plain data")))
        }
        fn scan(&self, _table: &Name, _prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            Vec::new()
        }
        fn seq(&self) -> u64 {
            0
        }
    }

    /// The exit answers each GET with the next far answer, or refuses each with `refuse`; a filler of `web.render`
    /// answers with `render` (not installed when `None`), and the times it was asked are counted.
    #[derive(Default)]
    struct Exit {
        answers: RefCell<Vec<FarAnswer>>,
        sent: RefCell<Vec<RequestFrame>>,
        refuse: Option<Name>,
        render: Option<fn() -> PortAnswer>,
        rendered: std::cell::Cell<usize>,
    }

    impl CoreCalls for Exit {
        fn call_verb(&self, verb: &Name, _input: &[u8]) -> core_pack_api::InnerCall {
            core_pack_api::InnerCall::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("no {verb} here")))
        }
        fn stage_blob(&self, _bytes: &[u8]) -> Result<core_pack_api::rows::store::BlobHash, Refusal> {
            Err(Refusal::new(words::NO_SUCH_ENTRY, "no bytes here"))
        }
        fn read_blob(&self, _view: &dyn View, _row: &RowKey, _hash: &core_pack_api::rows::store::BlobHash, _range: core_pack_api::rows::store::ByteRange) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(words::NO_SUCH_ENTRY, "no bytes here"))
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
        fn call_port(&self, call: &PortCall, request: &[u8], _bound: Option<&core_pack_api::BoundEnvelope>) -> PortAnswer {
            if let (true, Some(render)) = (call.port == ports::RENDER, self.render) {
                self.rendered.set(self.rendered.get() + 1);
                return render();
            }
            if call.port != ports::EXIT {
                return PortAnswer::Refused(Refusal::new(Name::new("pack.route_halted"), "not installed"));
            }
            self.sent.borrow_mut().push(RequestFrame::read(request).expect("the pack sends the contract's frame"));
            if let Some(word) = &self.refuse {
                return PortAnswer::Refused(Refusal::new(word.clone(), "the host refused the request"));
            }
            let mut answers = self.answers.borrow_mut();
            if answers.is_empty() { PortAnswer::Refused(Refusal::new(words::NO_SUCH_ENTRY, "no more answers")) } else { PortAnswer::Answered(answers.remove(0).encode()) }
        }
        fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
            &core_memory::narrowed::NarrowedMemory
        }
    }

    const ARTICLE: &str = "<html><head><title>Herons</title></head><body><article><p>The grey heronry stands by the weir, and the words of this page run long enough for readability to keep them as an article with more words after these words, and then more words again so that the page is well over the least text a renderer must give.</p><p>A second paragraph tells of the herons that fish the shallows below the mill race in the early morning, standing still for a long time before they strike at the water.</p></article></body></html>";

    /// The body called as the Gate calls it, at the declared defaults but for `changed`.
    fn call<A: serde::Serialize, O: serde::de::DeserializeOwned>(verb: &Name, args: &A, changed: &[(Name, core_pack_api::decls::setting::Value)], answers: Vec<FarAnswer>) -> (Result<O, Refusal>, Vec<RequestFrame>) {
        let exit = Exit { answers: RefCell::new(answers), ..Exit::default() };
        let (out, exit) = call_on(exit, verb, args, changed);
        (out.map(|answer| postcard::from_bytes::<O>(&answer.output).expect("the verb's output form")), exit.sent.into_inner())
    }

    /// The body called as the Gate calls it, on a given exit: its whole answer, and the exit after the call.
    fn call_on<A: serde::Serialize>(exit: Exit, verb: &Name, args: &A, changed: &[(Name, core_pack_api::decls::setting::Value)]) -> (Result<core_pack_api::Answer, Refusal>, Exit) {
        let (person, place) = (person(), place());
        let mut settings: core_pack_api::SettingsInForce = declaration().keys.into_iter().map(|k| (k.name, k.default)).collect();
        settings.extend(changed.iter().cloned());
        let cx = ActContext { actor: Holder::person(person), for_whom: Holder::person(person), place, settings, at: Moment(7), act: person, scope: ScopeValue::nothing(person, Moment(7)) };
        let input = ActInput { args: postcard::to_allocvec(args).unwrap(), ..ActInput::default() }.encode();
        let out = body().call(verb, &cx, &NoRows, &input, &exit);
        (out, exit)
    }

    fn served() -> PortAnswer {
        let text = format!("The grey heronry stands by the weir. {}", "and more words of the page ".repeat(12));
        let page = Rendered { text, title: "Herons".into(), address: "https://pages.example.com/heron".into(), final_address: Some("https://pages.example.com/heron".into()), links: Vec::new() };
        PortAnswer::Answered(postcard::to_allocvec(&RenderAnswer::Rendered(page)).unwrap())
    }

    fn held() -> PortAnswer {
        PortAnswer::Held(core_pack_api::HeldAct(Id::of(Purpose::new("web.bench"), &[b"a held render"])))
    }

    /// HIGH 1 of the second reading (old `ladder_end`, FIX 6101): a refusal of the host ends the ladder for the
    /// address with the host's own word, and the filler of `web.render`, which would have served the page, is never
    /// handed it; only a transport failure, or a machine with no exit, lets the filler try.
    #[test]
    fn a_hosts_refusal_of_the_destination_ends_the_ladder_before_a_filler_that_would_serve_it() {
        let order = (keys::RENDER_ORDER, Value::List(vec![Value::Text("plain".into()), Value::Text("renderer".into())]));
        let fetch = FetchArgs { address: "https://pages.example.com/heron".into() };
        for (word, ends) in [("secret.wrong_destination", true), ("gate.request_not_declared", true), ("gate.no_outside_requests", true), ("gate.send_failed", false), ("gate.not_available_here", false)] {
            let exit = Exit { refuse: Some(Name::new(word)), render: Some(served), ..Exit::default() };
            let (answer, exit) = call_on(exit, &verbs::FETCH, &fetch, std::slice::from_ref(&order));
            if ends {
                assert_eq!((answer.unwrap_err().word.as_str(), exit.rendered.get()), (word, 0), "{word} ends the ladder");
            } else {
                let page: Page = postcard::from_bytes(&answer.expect("served").output).unwrap();
                assert_eq!((page.renderer.as_str(), exit.rendered.get()), ("renderer", 1), "{word} lets the filler try");
            }
        }
    }

    fn rendered(address: &str, landing: &str, links: &[&str]) -> PortAnswer {
        let text = format!("The grey heronry stands by the weir. {}", "and more words of the page ".repeat(12));
        let page = Rendered { text, title: "Herons".into(), address: address.into(), final_address: Some(landing.into()), links: links.iter().map(|l| l.to_string()).collect() };
        PortAnswer::Answered(postcard::to_allocvec(&RenderAnswer::Rendered(page)).unwrap())
    }

    /// LOW of the second reading: where a filler of `web.render` says it landed is judged by the same hop rules as a
    /// plain read: a landing in the floor (a metadata address) ends the ladder with `web.destination_refused`, and
    /// the next filler is not handed the address.
    #[test]
    fn a_fillers_landing_in_the_floor_ends_the_ladder() {
        let order = (keys::RENDER_ORDER, Value::List(vec![Value::Text("renderer".into()), Value::Text("another".into())]));
        let exit = Exit { render: Some(|| rendered("https://pages.example.com/heron", "http://169.254.169.254/latest/meta-data/", &[])), ..Exit::default() };
        let (answer, exit) = call_on(exit, &verbs::FETCH, &FetchArgs { address: "https://pages.example.com/heron".into() }, &[order]);
        assert_eq!((answer.unwrap_err().word, exit.rendered.get()), (words::DESTINATION_REFUSED, 1), "the landing is refused and no next filler is asked");
    }

    fn person() -> Id {
        Id::of(Purpose::new("web.bench"), &[b"a person"])
    }

    fn place() -> Place {
        Place::whole_world(Id::of(Purpose::new("web.bench"), &[b"a world"]))
    }

    fn fetch(address: &str, answers: Vec<FarAnswer>) -> (Result<Page, Refusal>, Vec<RequestFrame>) {
        call(&verbs::FETCH, &FetchArgs { address: address.into() }, &[], answers)
    }

    /// A search that cannot be sent sends NOTHING and says why. At a shipped provider whose answer does not state its
    /// cost (Brave; Tavily and Exa are sent: need WEB-N2), with an account connected at the place, it is refused
    /// `web.paid_search_not_sent`, naming the need; with none, `web.not_connected`; with no provider named,
    /// `web.no_provider` naming the Setting. The exit is asked no time in any of the three.
    #[test]
    fn a_search_at_a_shipped_provider_sends_nothing_and_names_what_is_missing() {
        use crate::forms::{Hits, SearchArgs};
        use core_pack_api::decls::setting::Value;
        let asked = SearchArgs { query: "grey herons".into(), results: None };
        let brave = (keys::SEARCH_PROVIDER, Value::Text("brave".into()));
        let unasked = FarAnswer { status: 200, body: b"{}".to_vec(), ..Default::default() };
        let (paid, sent) = call::<_, Hits>(&verbs::SEARCH, &asked, &[brave], vec![unasked]);
        let paid = paid.unwrap_err();
        assert!(paid.word == words::PAID_SEARCH_NOT_SENT && paid.why.contains("WEB-N2") && sent.is_empty(), "{paid:?} {sent:?}");
        let (unconnected, sent) = call::<_, Hits>(&verbs::SEARCH, &asked, &[(keys::SEARCH_PROVIDER, Value::Text("exa".into()))], vec![]);
        assert_eq!((unconnected.unwrap_err().word, sent.len()), (words::NOT_CONNECTED, 0), "no Exa account here: nothing leaves");
        let (none, sent) = call::<_, Hits>(&verbs::SEARCH, &asked, &[(keys::SEARCH_PROVIDER, Value::Text(String::new()))], vec![]);
        let none = none.unwrap_err();
        assert!(none.word == words::NO_PROVIDER && none.why.contains(keys::SEARCH_PROVIDER.as_str()) && sent.is_empty(), "{none:?}");
    }

    /// A search at Tavily on the bench, its exit answering `status` with `body`: the body's whole answer, and what
    /// was sent.
    fn search_at_tavily(
        status: u16,
        body: &[u8],
    ) -> (Result<core_pack_api::Answer, Refusal>, Vec<RequestFrame>) {
        let far = FarAnswer { status, body: body.to_vec(), ..Default::default() };
        let exit = Exit { answers: RefCell::new(vec![far]), ..Exit::default() };
        let asked = crate::forms::SearchArgs { query: "grey herons".into(), results: Some(3) };
        let (answer, exit) = call_on(exit, &verbs::SEARCH, &asked, &[]);
        (answer, exit.sent.into_inner())
    }

    /// What the provider answers in place of hits ends the search with the pack's word, after one request.
    #[test]
    fn a_provider_that_refuses_or_answers_no_hits_ends_the_search_after_one_request() {
        let cases: [(u16, &[u8], Name); 4] = [
            (429, b"{}", words::RATE_LIMITED),
            (401, b"{}", words::STATUS_REFUSED),
            (500, b"", words::STATUS_REFUSED),
            (200, b"<html>", words::ANSWER_UNREADABLE),
        ];
        for (status, body, word) in cases {
            let (answer, sent) = search_at_tavily(status, body);
            assert_eq!((answer.unwrap_err().word, sent.len()), (word, 1), "{status}");
        }
    }

    /// Defect 1 at the body layer: `{}` is refused as unreadable, and valid results without
    /// provider usage record `web.price` marked estimated — never `None` and never actual.
    #[test]
    fn empty_json_is_unreadable_and_missing_usage_posts_estimated_list_price() {
        let (empty, sent) = search_at_tavily(200, b"{}");
        assert_eq!(
            (empty.unwrap_err().word, sent.len()),
            (words::ANSWER_UNREADABLE, 1)
        );

        let reply =
            br#"{"results":[{"title":"Herons","url":"https://example.com/h","content":"by"}]}"#;
        let (answer, sent) = search_at_tavily(200, reply);
        let answer = answer.expect("valid hits without usage");
        let hits: crate::forms::Hits = postcard::from_bytes(&answer.output).expect("hits");
        let expected_cost = core_pack_api::Cost::estimated(UNIT_MICRO_USD, 8_000);
        assert_eq!(
            (hits.hits.len(), hits.cost_millionths, hits.cost_estimated, answer.cost, sent.len()),
            (1, Some(8_000), true, Some(expected_cost), 1)
        );
    }

    fn ok(html: &str) -> FarAnswer {
        FarAnswer { status: 200, body: html.as_bytes().to_vec(), ..Default::default() }
    }

    /// A 200 page: six fields from the plain read, one GET with the host's port, path and query, no login, no header.
    #[test]
    fn a_page_is_read_in_one_get_and_answers_six_fields() {
        let (page, sent) = fetch("http://pages.example.com:8080/heron?lang=en#top", vec![ok(ARTICLE)]);
        let page = page.expect("read");
        assert_eq!((page.title.as_str(), page.renderer.as_str(), page.at, page.address.as_str()), ("Herons", "plain", Moment(7), "http://pages.example.com:8080/heron?lang=en"));
        assert!(page.text.contains("grey heronry"));
        let [get] = sent.as_slice() else { panic!("one request: {sent:?}") };
        assert_eq!((get.method.as_str(), get.host.as_str(), get.path.as_str(), get.query.clone()), ("GET", "pages.example.com:8080", "/heron", vec![("lang".to_string(), "en".to_string())]));
        assert!(get.login.is_none() && get.headers.is_empty() && get.body.is_empty());
    }

    /// A redirect is not followed with no `Location` at hand, a 404 and a 429 are no page, a body over the ceiling is
    /// not read: each is a failure of the plain read, after one request, and no other renderer is installed.
    #[test]
    fn a_redirect_without_location_a_404_a_429_and_a_body_over_the_ceiling_are_no_page() {
        let ceiling = (keys::FETCH_MAX_BYTES, Value::Int(8 * 1024 * 1024));
        let over = "a".repeat(8 * 1024 * 1024 + 1);
        for (answer, says) in [(FarAnswer { status: 301, body: Vec::new(), ..Default::default() }, "NoLocation"), (FarAnswer { status: 404, body: Vec::new(), ..Default::default() }, "404"), (FarAnswer { status: 429, body: Vec::new(), ..Default::default() }, "429"), (ok(&over), "web.fetch.max_bytes")] {
            let heron = FetchArgs {
                address: "https://pages.example.com/heron".into(),
            };
            let (page, sent) = call::<_, Page>(
                &verbs::FETCH,
                &heron,
                std::slice::from_ref(&ceiling),
                vec![answer],
            );
            let refusal = page.expect_err("no page");
            assert_eq!(refusal.word, words::NO_RENDERER_SUCCEEDED);
            assert!(refusal.why.contains(says), "{says}: {}", refusal.why);
            assert_eq!(sent.len(), 1);
        }
    }

    /// With nothing set a page is read however many redirects lead to it, and a redirect back to an address already
    /// reached is refused all the same. A number the Owner sets ends the chain past it.
    #[test]
    fn redirects_are_followed_to_the_page_until_the_owner_sets_how_many_and_a_loop_never_is() {
        let to = |path: &str| FarAnswer {
            status: 302,
            headers: vec![("location".into(), path.into())],
            ..Default::default()
        };
        let first = FetchArgs {
            address: "https://pages.example.com/0".into(),
        };
        let chain = || {
            (1..=40)
                .map(|n| to(&format!("/{n}")))
                .chain([ok(ARTICLE)])
                .collect::<Vec<_>>()
        };
        let read = |changed: &[(Name, Value)], answers| {
            call::<_, Page>(&verbs::FETCH, &first, changed, answers)
        };
        let (page, sent) = read(&[], chain());
        assert_eq!(
            (page.expect("read").title.as_str(), sent.len()),
            ("Herons", 41),
            "the page at the end of forty redirects"
        );
        let looped = vec![to("/1"), to("/0"), ok(ARTICLE)];
        for (changed, answers, requests) in [
            (vec![], looped, 2),
            (
                vec![(keys::FETCH_REDIRECT_HOPS, Value::Int(10))],
                chain(),
                11,
            ),
        ] {
            let (page, sent) = read(&changed, answers);
            let refusal = page.expect_err("no page");
            assert!(
                refusal.word == words::NO_RENDERER_SUCCEEDED && refusal.why.contains("TooMany"),
                "{refusal:?}"
            );
            assert_eq!(sent.len(), requests, "{changed:?}");
        }
    }

    /// With nothing set a page of a few words is a page. One a renderer hands back with no text does not stop the
    /// ladder, and is the answer when no renderer gives more. A least text the Owner sets makes the next renderer try,
    /// and with none left the page is refused.
    #[test]
    fn a_page_is_a_page_however_short_until_the_owner_sets_a_least_text() {
        let short =
            "<html><head><title>Notice</title></head><body><p>Closed today</p></body></html>";
        let empty =
            "<html><head><title>Notice</title></head><body><div id=\"app\"></div></body></html>";
        fn blank() -> PortAnswer {
            let page = Rendered {
                text: String::new(),
                title: "Notice".into(),
                address: "https://pages.example.com/notice".into(),
                final_address: None,
                links: Vec::new(),
            };
            PortAnswer::Answered(postcard::to_allocvec(&RenderAnswer::Rendered(page)).unwrap())
        }
        let least = (keys::FETCH_MIN_TEXT_BYTES, Value::Int(256));
        let served: Option<fn() -> PortAnswer> = Some(served);
        let blank: Option<fn() -> PortAnswer> = Some(blank);
        let plain_first = ["plain", "renderer"];
        let cases = [
            (short, None, plain_first, served, Some("plain")),
            (short, None, ["renderer", "plain"], blank, Some("plain")),
            (empty, None, plain_first, blank, Some("renderer")),
            (short, Some(&least), plain_first, served, Some("renderer")),
            (short, Some(&least), plain_first, None, None),
        ];
        for (html, set, order, render, read_by) in cases {
            let order = order.map(|entry| Value::Text(entry.into())).to_vec();
            let order = (keys::RENDER_ORDER, Value::List(order));
            let changed: Vec<_> = [order].into_iter().chain(set.cloned()).collect();
            let exit = Exit {
                answers: RefCell::new(vec![ok(html)]),
                render,
                ..Exit::default()
            };
            let (answer, _) = call_on(
                exit,
                &verbs::FETCH,
                &FetchArgs {
                    address: "https://pages.example.com/notice".into(),
                },
                &changed,
            );
            let page: Result<Page, Name> = answer
                .map(|done| postcard::from_bytes(&done.output).expect("a page"))
                .map_err(|refusal| refusal.word);
            let by = page
                .as_ref()
                .map(|page| page.renderer.as_str().to_string())
                .map_err(Name::clone);
            assert_eq!(
                by,
                read_by
                    .map(String::from)
                    .ok_or(words::NO_RENDERER_SUCCEEDED),
                "{set:?}: {html}"
            );
            if (html, read_by) == (short, Some("plain")) {
                assert_eq!(page.expect("read").text.trim(), "Closed today");
            }
        }
    }

    /// An address of the floor and an address with a login are refused before anything leaves.
    #[test]
    fn an_address_of_the_floor_or_with_a_login_sends_nothing() {
        let (floor, sent) = fetch("http://[::ffff:169.254.169.254]/latest/meta-data", vec![ok(ARTICLE)]);
        assert_eq!((floor.unwrap_err().word, sent.len()), (words::DESTINATION_REFUSED, 0));
        let (login, sent) = fetch("https://user:pw@pages.example.com/", vec![ok(ARTICLE)]);
        assert_eq!((login.unwrap_err().word, sent.len()), (words::LOGIN_IN_ADDRESS, 0));
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.7.0 deb799b63bf90b3bd1377705016e9b72ec1d73098773d29491b2a6a62ce12ac0");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

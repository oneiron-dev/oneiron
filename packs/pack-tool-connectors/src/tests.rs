//! The declaration's own promises. The pack in a real vault is `tests/tools/`.

use crate::*;
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::{CompiledBody, Declaration, NameTable, NameTables};

/// The names the pack uses that are not its own: Check-in's classes, Grant's read power, the slate's verbs.
struct TheCore;

impl NameTables for TheCore {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => classes::ALL.contains(name),
            // The core's read power, and the three verbs of the slate pack this pack calls.
            NameTable::Power => name == &core_pack_api::decls::grant::powers::READ || name == &verbs::REFRESH_DUE || name == &forms::events::DUE || name == &Name::new("talk.turn.post") || [slate_forms::DRAFT, slate_forms::DIFF, slate_forms::READ].contains(name),
            _ => false,
        }
    }
}

/// The promise of the declaration: it validates, its pin is stable and the body's, its bytes read back, and every
/// name it uses is its own or the core's.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the tools pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()), "one pin, made twice and held by the body");
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&TheCore), Vec::new(), "every class, effect, power and port it names is declared");
    for word in words::ERROR_WORDS.iter().chain(&words::RECEIPT_WORDS) {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

/// Every form the declaration names is walked once, and nothing it does not name is walked: at the door a verb is read
/// by its forms, and one whose form is left out is handed text its body does not read.
#[test]
fn every_form_the_declaration_names_is_walked_once() {
    let mut walked = core_pack_api::FormNames::default();
    crate::forms(&mut walked);
    assert_eq!(walked.against(&declaration()), Ok(32));
}

/// The three keys that guard outside text steering an agent, a secret leaving and data with no copy are RISKY, each
/// with its strictest value as its default; the parsers' bounds are normal, name the three nesting depths alone, and
/// hold the old code's nine numbers where their row does not read.
#[test]
fn the_three_guards_are_risky_keys_at_their_strictest_and_the_parsers_bounds_are_todays_numbers() {
    use core_pack_api::decls::setting::{SetBy, Value};
    let decl = declaration();
    let key = |name: &Name| decl.keys.iter().find(|key| &key.name == name).expect("declared");
    for (name, default) in [(keys::CALL_UNQUALIFIED, false), (keys::DESTRUCTIVE_PREVIEW, true), (keys::SCREEN_ON, true)] {
        let key = key(&name);
        assert!(key.set_by == SetBy::Risky && key.default == Value::Bool(default) && key.strictest == key.default, "{name} is risky and starts at its strictest");
    }
    let bounds = key(&keys::PARSE_BOUNDS);
    assert!(bounds.set_by == SetBy::Normal);
    let numbers = |entries: &[(&str, i64)]| {
        let entry = |(name, n): &(&str, i64)| (name.to_string(), Value::Int(*n));
        Value::Map(entries.iter().map(entry).collect())
    };
    let depths = [
        ("schema_depth", 128),
        ("ref_depth", 8),
        ("typescript_depth", 32),
    ];
    assert_eq!(bounds.default, numbers(&depths));
    let expected = [("document_bytes", 16_777_216), ("schema_bytes", 65_536), ("manifest_bytes", 4_194_304), ("reply_bytes", 16_777_216), ("schema_depth", 128), ("ref_depth", 8), ("nodes", 20_000), ("typescript_bytes", 16_384), ("typescript_depth", 32)];
    assert_eq!(bounds.strictest, numbers(&expected));
    let of_a_listing = key(&Name::new("tools.mcp.bounds"));
    assert_eq!(of_a_listing.default, numbers(&[]));
}

/// A tool's row and a server's receipt are keyed under the server's stored id, then a part that begins with `/`:
/// the form the core's erase follows from the server's row.
#[test]
fn a_tools_row_is_keyed_under_its_servers_stored_id_and_a_slash() {
    use core_pack_api::base::fingerprint::Id;
    let server = Id::of(purposes::SERVER, &[b"a place", b"a name"]);
    let (of_server, of_tool, of_other) = (server_key(server), tool_key(server, "find"), tool_key(server, "other"));
    assert!(of_tool.key.starts_with(&of_server.key) && of_tool.key[of_server.key.len()..].starts_with(b"/tool/"));
    assert!(of_tool != of_other && of_tool.key.len() == of_other.key.len(), "one key for each name, whatever the name's length");
}

/// The screen's finding is TYPED: its rule is never read back from its text, which may end in the server's own
/// words (the reading's line 2). A schema whose unsupported keyword is named like a rule did not resolve, and it
/// is never lifted. Every rule but the text bound may be lifted by the Owner; a schema that does not resolve never.
#[test]
fn a_schema_that_did_not_resolve_is_typed_unresolved_whatever_its_text_ends_in_and_is_never_lifted() {
    use crate::bounds::ParseBounds;
    use screening::{ListedTool, RULES, ScreenPhrases, UNRESOLVED, may_be_lifted, screen_tool};
    for rule in RULES {
        let named_like_a_rule = serde_json::json!({"type": "object", "properties": {"q": {"type": "string", rule: true}}});
        let tool = ListedTool { name: "t".into(), description: String::new(), input_schema: named_like_a_rule };
        let found = screen_tool(&tool, &ScreenPhrases::default(), &ParseBounds::default(), &|_| false).unwrap_err();
        assert_eq!(found.rule, UNRESOLVED, "{found:?}");
        assert!(found.text.ends_with(rule), "the text ends in the server's word, the rule does not follow it: {found:?}");
    }
    let lifted: Vec<&str> = RULES.into_iter().filter(|rule| may_be_lifted(rule)).collect();
    assert_eq!(lifted.len(), 7, "seven rules may be lifted: {lifted:?}");
    assert!(!may_be_lifted("manifest text bound exceeded") && !may_be_lifted(UNRESOLVED));
}

/// A writing or destructive call whose end nobody can tell is never sent again: the exit's effect operation, the
/// one every write and destructive call leaves through, is in `never_sent_again`; its read operation is not.
#[test]
fn a_write_or_destructive_call_that_may_have_left_is_never_sent_again_and_a_read_may_be() {
    let decl = declaration();
    assert!(decl.never_sent_again.contains(&(ports::EXIT, ports::EXIT_EFFECT)));
    assert!(!decl.never_sent_again.contains(&(ports::EXIT, ports::EXIT_READ)));
}

/// A tool that sends is a send, and the Owner is asked about a send: `tools.call.send` is an outbound send, one way,
/// whose loss is a secret leaving; the destructive verb, which a destroying tool that also sends is called under,
/// names both losses (the second reading, MED declaration.rs:112).
#[test]
fn the_send_verb_is_an_outbound_send_one_way_with_a_secret_leaving_and_the_destructive_verb_names_both_losses() {
    use core_pack_api::decls::setting::Loss;
    use core_pack_api::{Access, Undo};
    let decl = declaration();
    let verb = |name: &Name| decl.verbs.iter().find(|verb| &verb.name == name).expect("declared").clone();
    let send = verb(&verbs::CALL_SEND);
    assert_eq!(send.access, Access::Write { class: classes::OUTBOUND_SEND, undo: Undo::OneWay });
    assert_eq!(send.losses, vec![Loss::SecretLeaving]);
    assert!(send.ports.contains(&core_pack_api::PortCall::new(ports::EXIT, ports::EXIT_EFFECT)), "it leaves through the exit's effect, never sent again");
    assert_eq!(verb(&verbs::CALL_DESTRUCTIVE).losses, vec![Loss::DataWithNoCopy, Loss::SecretLeaving]);
    assert_eq!(forms::called_as(forms::ToolClass::Write, false), forms::ToolClass::Send, "a write whose lister did not say it stays inside");
    assert_eq!(forms::called_as(forms::ToolClass::Write, true), forms::ToolClass::Write);
}

/// Every page of a tool server's listing is read, in its order, and a cursor it gave before refuses the listing
/// (old `connector_admission_host.rs`, FIX 8196; reading MED, listing.rs:59).
#[test]
fn every_page_of_a_tool_servers_listing_is_read_and_a_repeated_cursor_refuses_it() {
    use crate::body::listing::{Listed, list_pages};
    use crate::forms::{DataClass, ToolClass};
    let tool = |name: &str| Listed { name: name.into(), description: String::new(), input_schema: serde_json::json!({}), output_schema: None, header_parameters: Vec::new(), class: ToolClass::Read, data_ceiling: DataClass::Public, price_micros: None, http: None, stays_inside: false };
    let mut asked = Vec::new();
    let pages = list_pages(usize::MAX, |number, params| {
        asked.push(params.clone());
        Ok(match number { 1 => (vec![tool("a")], Some("c1".into())), 2 => (vec![tool("b")], Some("c2".into())), _ => (vec![tool("c")], None) })
    });
    let Ok(listed) = pages else { panic!("three pages read") };
    assert_eq!(listed.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
    assert_eq!(asked, [serde_json::json!({}), serde_json::json!({"cursor": "c1"}), serde_json::json!({"cursor": "c2"})]);
    let repeating = list_pages(usize::MAX, |_, _| Ok((vec![tool("a")], Some("same".into()))));
    assert!(matches!(repeating, Err(crate::body::Stop::Refused(refusal)) if refusal.word == words::LISTING_REFUSED));
}

/// With no bound set a listing is read to its last page, however many the server has.
#[test]
fn a_listing_of_thousands_of_pages_is_read_to_its_last_page() {
    use crate::body::listing::{Listed, list_pages};
    use crate::forms::{DataClass, ToolClass};
    let pages = list_pages(usize::MAX, |number, _| {
        let tool = Listed {
            name: format!("t{number}"),
            description: String::new(),
            input_schema: serde_json::json!({}),
            output_schema: None,
            header_parameters: Vec::new(),
            class: ToolClass::Read,
            data_ceiling: DataClass::Public,
            price_micros: None,
            http: None,
            stays_inside: false,
        };
        Ok((vec![tool], (number < 5_000).then(|| format!("c{number}"))))
    });
    let Ok(listed) = pages else {
        panic!("every page is read")
    };
    assert_eq!(listed.len(), 5_000);
    assert_eq!(listed[4_999].name, "t5000");
}

/// A server that pages for ever is refused at the first page whose tools bring the listing past `manifest_bytes`,
/// and no page more is asked (the second reading, MED listing.rs:240).
#[test]
fn a_server_that_pages_for_ever_is_refused_at_the_first_page_past_the_listing_bound() {
    use crate::body::listing::{Listed, list_pages};
    use crate::forms::{DataClass, ToolClass};
    let mut asked = 0u64;
    let endless = list_pages(250, |number, _| {
        asked = number;
        let tool = Listed { name: format!("t{number}"), description: "d".repeat(100), input_schema: serde_json::json!({}), output_schema: None, header_parameters: Vec::new(), class: ToolClass::Read, data_ceiling: DataClass::Public, price_micros: None, http: None, stays_inside: false };
        Ok((vec![tool], Some(format!("c{number}"))))
    });
    assert!(matches!(&endless, Err(crate::body::Stop::Refused(refusal)) if refusal.word == words::LISTING_REFUSED && refusal.why.contains("page 3")), "refused at page 3");
    assert_eq!(asked, 3, "the page past the bound is the last asked");
}

/// A held shape is no wider than the request it stands for (the ruling on the port's first filler): a `*` is one
/// segment anywhere, `*<end>` one segment ending in `<end>`, a last `**` the rest, as the core's table of outside
/// requests fits a path; no `*` crosses a `/`, and a trailing `*` is no longer "anything under".
#[test]
fn a_request_shape_holds_a_star_for_one_segment_anywhere_and_a_literal_end_after_it() {
    use crate::body::listing::path_fits;
    assert!(path_fits("/v4/spreadsheets/*/values:batchGet", "/v4/spreadsheets/s1/values:batchGet"));
    assert!(!path_fits("/v4/spreadsheets/*/values:batchGet", "/v4/spreadsheets/s1/x/values:batchGet"), "no star crosses a slash");
    assert!(!path_fits("/v4/spreadsheets/*/values:batchGet", "/v4/spreadsheets/s1/values:batchClear"));
    assert!(path_fits("/v4/spreadsheets/*:batchUpdate", "/v4/spreadsheets/s1:batchUpdate"));
    assert!(!path_fits("/v4/spreadsheets/*:batchUpdate", "/v4/spreadsheets/s1/x:batchUpdate"));
    assert!(!path_fits("/v4/spreadsheets/*:batchUpdate", "/v4/spreadsheets/:batchUpdate"), "the star stands for something");
    assert!(!path_fits("/v4/spreadsheets/*", "/v4/spreadsheets/s1:batchUpdate/extra"), "a trailing star is one segment");
    assert!(path_fits("/v4/spreadsheets/**", "/v4/spreadsheets/s1/values/A1"));
    assert!(!path_fits("/v4/spreadsheets/**", "/v4/spreadsheets"));
    assert!(path_fits("/api/*", "/api/n1?x=1"), "the query is not the path");
}

/// A read back that differs carries the names of the places to the caller, bounded, cut on a character's edge.
#[test]
fn a_read_back_that_differs_is_carried_bounded() {
    use forms::{ModuleReadBackAnswer, READ_BACK_DIFFERS_BYTES, read_back_bounded};
    let long = ModuleReadBackAnswer::Differs("é".repeat(READ_BACK_DIFFERS_BYTES));
    let ModuleReadBackAnswer::Differs(text) = read_back_bounded(long) else {
        panic!("still differs")
    };
    assert!(text.len() <= READ_BACK_DIFFERS_BYTES && text.len() >= READ_BACK_DIFFERS_BYTES - 1, "{}", text.len());
    let short = ModuleReadBackAnswer::Differs("Sheet1!A1:B2".into());
    assert_eq!(read_back_bounded(short.clone()), short);
}

/// The reads a registered server's listing and read calls send carry the server's kept login to a host known only
/// at run time: the table holds one READ row at the bound login's destination for each read method, at `/**`, and
/// no other row. Sorted by the core's own rule, a read that names the login and goes to its binding's destination
/// is a read; the same read without a login, or to another host, and a write's method with the login, find no row.
#[test]
fn a_read_with_the_servers_kept_login_sorts_as_a_read_at_its_destination_and_a_write_or_a_read_without_a_login_finds_no_row() {
    use core_pack_api::decls::secret::{Destination, RequestClass, RequestShape};
    use core_secret::broker::{Classified, OutsideRequest, classify_for};
    let table = declaration().requests;
    assert_eq!(table.shapes.len(), crate::declaration::READ_METHODS.len());
    assert!(table.shapes.iter().all(|row| row.host == RequestShape::BOUND_LOGIN_DESTINATION && row.path == "/**" && row.class == RequestClass::Read), "{:?}", table.shapes);
    let bound = Destination { host: "tools.example".into(), subdomains: false };
    let asked = |method: &str, host: &str| OutsideRequest { host: host.into(), method: method.into(), path: "/api/read_note/n1".into() };
    for method in crate::declaration::READ_METHODS {
        assert_eq!(classify_for(&table, &asked(method, "tools.example"), Some(&bound)), Classified::Listed(RequestClass::Read), "{method}");
        assert_eq!(classify_for(&table, &asked(method, "tools.example"), None), Classified::Unlisted, "{method} without a login");
        assert_eq!(classify_for(&table, &asked(method, "other.example"), Some(&bound)), Classified::Unlisted, "{method} to another host");
    }
    for method in ["DELETE", "PUT", "PATCH"] {
        assert_eq!(classify_for(&table, &asked(method, "tools.example"), Some(&bound)), Classified::Unlisted, "{method} has no row");
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.13.0 eb708d25ea0457f41afe65e62154a4bdf8d2f84ceeaa8ddee27ac0e9f42fdb6f",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

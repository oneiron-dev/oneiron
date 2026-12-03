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
            NameTable::Power => name == &core_pack_api::decls::grant::powers::READ || name == &verbs::REFRESH_DUE || [slate_forms::DRAFT, slate_forms::DIFF, slate_forms::READ].contains(name),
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

/// The three keys that guard outside text steering an agent, a secret leaving and data with no copy are RISKY, each
/// with its strictest value as its default; the parsers' bounds are normal and hold today's seven numbers.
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
    let map = bounds.default.as_map().expect("a map");
    let expected = [("document_bytes", 16_777_216), ("schema_bytes", 65_536), ("manifest_bytes", 4_194_304), ("reply_bytes", 16_777_216), ("schema_depth", 128), ("ref_depth", 8), ("nodes", 20_000), ("typescript_bytes", 16_384), ("typescript_depth", 32)];
    assert_eq!(map.iter().map(|(name, value)| (name.as_str(), value.as_int().expect("an Int"))).collect::<Vec<_>>(), { let mut e = expected.to_vec(); e.sort(); e });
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

/// The listing's bound (`manifest_bytes`) counts every field of a tool that is kept: its header names and its
/// request shapes grow the count as its schema does (reading MED, listing.rs:203).
#[test]
fn the_listing_bound_counts_the_header_names_and_the_request_shapes_of_a_tool() {
    use crate::body::listing::{Listed, listed_bytes};
    use crate::forms::{DataClass, ToolClass};
    let bare = Listed { name: "t".into(), description: String::new(), input_schema: serde_json::json!({}), output_schema: None, header_parameters: Vec::new(), class: ToolClass::Read, data_ceiling: DataClass::Public, price_micros: None, http: None, stays_inside: false };
    let base = listed_bytes(&bare);
    let headers = Listed { header_parameters: vec!["x-a".into(), "x-bb".into()], ..bare.clone() };
    let shapes = Listed { http: Some("0123456789".into()), ..bare.clone() };
    assert_eq!((listed_bytes(&headers), listed_bytes(&shapes)), (base + 7, base + 10));
}

/// Every page of a tool server's listing is read, in its order, and a cursor it gave before refuses the listing
/// (old `connector_admission_host.rs`, FIX 8196; reading MED, listing.rs:59).
#[test]
fn every_page_of_a_tool_servers_listing_is_read_and_a_repeated_cursor_refuses_it() {
    use crate::body::listing::{Listed, list_pages};
    use crate::forms::{DataClass, ToolClass};
    let tool = |name: &str| Listed { name: name.into(), description: String::new(), input_schema: serde_json::json!({}), output_schema: None, header_parameters: Vec::new(), class: ToolClass::Read, data_ceiling: DataClass::Public, price_micros: None, http: None, stays_inside: false };
    let mut asked = Vec::new();
    let pages = list_pages(|number, params| {
        asked.push(params.clone());
        Ok(match number { 1 => (vec![tool("a")], Some("c1".into())), 2 => (vec![tool("b")], Some("c2".into())), _ => (vec![tool("c")], None) })
    });
    let Ok(listed) = pages else { panic!("three pages read") };
    assert_eq!(listed.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
    assert_eq!(asked, [serde_json::json!({}), serde_json::json!({"cursor": "c1"}), serde_json::json!({"cursor": "c2"})]);
    let repeating = list_pages(|_, _| Ok((vec![tool("a")], Some("same".into()))));
    assert!(matches!(repeating, Err(crate::body::Stop::Refused(refusal)) if refusal.word == words::LISTING_REFUSED));
}

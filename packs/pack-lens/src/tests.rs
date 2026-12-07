//! The pack's own tests, run alone: the declaration, and the pure parts.

use crate::*;
use core_pack::{CORE, put_together, validate};
use core_pack_api::{CompiledBody, Declaration, Version};

#[test]
fn the_declaration_validates_and_the_body_is_pinned_to_it() {
    let decl = declaration();
    validate(&decl).expect("the lens pack's declaration validates");
    assert_eq!(body().pin(), decl.pin());
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    for word in words::ERRORS {
        assert!(decl.words.error_words.contains(word));
    }
}

#[test]
fn the_key_that_names_the_filler_of_lens_live_is_risky_and_a_member_and_a_delegate_hold_no_withdrawal() {
    use core_pack_api::decls::grant::roles;
    use core_pack_api::decls::setting::SetBy;
    let decl = declaration();
    for risky in [keys::LIVE_FILLER, keys::REFUSE_ADDRESSES_IN_LEAVES] {
        assert_eq!(decl.keys.iter().find(|key| key.name == risky).map(|key| key.set_by), Some(SetBy::Risky), "{risky}");
    }
    let holds = |role: &core_pack_api::base::register::Name, verb: &core_pack_api::base::register::Name| decl.words.role_presets.iter().find(|preset| &preset.role == role).is_some_and(|preset| preset.powers.contains(verb));
    assert!(holds(&roles::ADMIN, &verbs::WITHDRAW));
    for role in [roles::MEMBER, roles::DELEGATE] {
        assert!(!holds(&role, &verbs::WITHDRAW), "a withdrawal has no way back by a verb: not in the preset");
        for verb in [verbs::RENDER, verbs::PROPOSE, verbs::CARD_EMIT, verbs::CARD_READ] {
            assert!(holds(&role, &verb), "the brief's read, propose and card stay: {verb}");
        }
    }
    assert_eq!(decl.words.receipt_words, words::RECEIPTS);
}

#[test]
fn the_pack_goes_into_a_build_beside_the_core_with_no_change_to_it() {
    let mut core = Declaration::new(CORE, Version::new(0, 0, 1));
    core.kinds = core_memory::kinds();
    let tables = put_together(&core, &[declaration()]).expect("the pack fits a build of the core");
    assert_eq!(tables.verbs_of(&PACK).count(), declaration().verbs.len());
    assert_eq!(tables.kinds.owner_of(&kinds::LENS), Some(&PACK));
    let holds = |verb: &core_pack_api::base::register::Name| tables.verbs.get(verb).expect("declared").holds_on_silence;
    assert!(!holds(&verbs::RENDER), "a read is never asked");
    assert!(!holds(&verbs::PROPOSE), "a proposal is undone by a withdrawal");
}

// ---------------------------------------------------------------------------------------------
// The bounds of the wire: one check, which finds a bounded part by its newtype name.

mod bounds {
    use crate::wire::bounds::{NEWTYPE_STATE_PATH, NEWTYPE_TEXT, NEWTYPE_TOKEN, STATE_PATH_PREFIX_BYTES, WireBounds, check_wire_bounds};
    use proptest::prelude::*;
    use serde::{Serialize, Serializer};

    /// A part as the wire serializes it: a newtype struct of a known name around its text.
    struct Part(&'static str, String);

    impl Serialize for Part {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_newtype_struct(self.0, &self.1)
        }
    }

    #[derive(Serialize)]
    struct Nested {
        plain: String,
        parts: Vec<Option<Part>>,
        pair: (u8, Part),
    }

    fn nested(name: &'static str, len: usize) -> Nested {
        Nested { plain: "x".repeat(1_000_000), parts: vec![None, Some(Part(name, "a".repeat(len)))], pair: (1, Part(name, String::new())) }
    }

    proptest! {
        /// A text, a token and a `$state` path are within their bound exactly up to it, wherever they sit in a
        /// value; a plain string of any length is no bounded part.
        #[test]
        fn a_part_is_within_its_bound_exactly_up_to_it(text_max in 0usize..300, token_max in 0usize..300, len in 0usize..320) {
            let bounds = WireBounds { text_max, token_max, prop_expression_depth: 8 };
            prop_assert_eq!(check_wire_bounds(&nested(NEWTYPE_TEXT, len), &bounds).is_ok(), len <= text_max);
            prop_assert_eq!(check_wire_bounds(&nested(NEWTYPE_TOKEN, len), &bounds).is_ok(), len <= token_max);
            prop_assert_eq!(check_wire_bounds(&nested(NEWTYPE_STATE_PATH, len), &bounds).is_ok(), len <= token_max + STATE_PATH_PREFIX_BYTES);
        }
    }

    #[test]
    fn a_refusal_of_a_bound_names_the_setting_that_holds_it() {
        let tight = WireBounds { text_max: 3, token_max: 3, prop_expression_depth: 8 };
        let text = check_wire_bounds(&Part(NEWTYPE_TEXT, "four".into()), &tight).expect_err("a text over its bound");
        assert!(text.to_string().contains("lens.text_max"), "{text}");
        let token = check_wire_bounds(&Part(NEWTYPE_TOKEN, "four".into()), &tight).expect_err("a token over its bound");
        assert!(token.to_string().contains("lens.token_max"), "{token}");
        // Today's numbers are the defaults of the three keys.
        let declared = |key: &core_pack_api::base::register::Name| crate::declaration().keys.into_iter().find(|k| &k.name == key).and_then(|k| k.default.as_int());
        assert_eq!(declared(&crate::keys::TEXT_MAX), Some(WireBounds::TODAY.text_max as i64));
        assert_eq!(declared(&crate::keys::TOKEN_MAX), Some(WireBounds::TODAY.token_max as i64));
        assert_eq!(declared(&crate::keys::PROP_EXPRESSION_DEPTH), Some(WireBounds::TODAY.prop_expression_depth as i64));
    }
}

// ---------------------------------------------------------------------------------------------
// The check of a lens file: pure, a file and the bounds in.

mod file {
    use crate::file::check;
    use crate::forms::{LensFile, ReadDecl, ReadRole, Slot};
    use crate::wire::atom::{LensAtom, LensNode, LensText, LensTextSpan, SectionAtom, TextBlockAtom};
    use crate::wire::bounds::WireBounds;
    use crate::wire::generated_ui::GeneratedLens;
    use crate::wire::wire_ids::{LensAtomId, LensHandleName, LensHandleRef, LensHandleRole};
    use crate::{PACK, words};
    use core_pack_api::base::register::Name;
    use proptest::prelude::*;

    fn text(words: &str) -> LensText {
        LensText::new(words).expect("a text")
    }

    /// A value, changed in place: for a file built and then altered in one expression.
    trait Tap: Sized {
        fn tap(mut self, change: impl FnOnce(&mut Self)) -> Self {
            change(&mut self);
            self
        }
    }
    impl Tap for LensFile {}

    fn leaf(id: &str, words: &str, handle: Option<&str>) -> LensNode {
        let mut node = LensNode::with_fallback_text(LensAtomId::new(id).expect("an id"), LensAtom::TextBlock(TextBlockAtom { spans: vec![LensTextSpan::Literal(text(words))] }), text("words"));
        node.bindings = handle.map(|name| LensHandleRef { name: LensHandleName::new(name).expect("a handle"), role: LensHandleRole::EntitySet }).into_iter().collect();
        node
    }

    fn file(children: Vec<LensNode>, reads: &[&str]) -> LensFile {
        let mut root = LensNode::with_fallback_text(LensAtomId::new("root").expect("an id"), LensAtom::DossierSection(SectionAtom { title: text("title"), lines: Vec::new() }), text("title"));
        root.children = children;
        let tree = serde_json::to_string(&GeneratedLens::new(root).expect("a tree")).expect("plain data");
        let read = |handle: &&str| ReadDecl { handle: handle.to_string(), role: ReadRole::EntitySet, verb: Name::new("memory.read_by_kind"), args: Vec::new(), place_in_frame: false };
        LensFile { slot: Slot { pack: PACK, view: "view".into() }, tree, reads: reads.iter().map(read).collect(), actions: Vec::new(), intent: String::new() }
    }

    #[test]
    fn an_atom_binds_only_a_read_the_file_names_in_the_same_role() {
        let bounds = WireBounds::TODAY;
        assert!(check(&file(vec![leaf("a", "words", Some("notes"))], &["notes"]), &bounds, true).is_ok());
        let unnamed = check(&file(vec![leaf("a", "words", Some("notes"))], &[]), &bounds, true).err().expect("a handle with no read");
        assert_eq!(unnamed.word, words::TREE_REFUSED);
        let mut other_role = file(vec![leaf("a", "words", Some("notes"))], &["notes"]);
        other_role.reads[0].role = ReadRole::Timeline;
        assert_eq!(check(&other_role, &bounds, true).err().map(|refusal| refusal.word), Some(words::TREE_REFUSED));
        let twice = file(vec![leaf("a", "words", Some("notes"))], &["notes", "notes"]);
        assert_eq!(check(&twice, &bounds, true).err().map(|refusal| refusal.word), Some(words::TREE_REFUSED));
    }

    /// A file whose one section has a title of `len` bytes: a text that is no literal of a text block.
    fn with_title(len: usize) -> LensFile {
        let mut one = file(Vec::new(), &[]);
        one.tree = one.tree.replace("\"title\":\"title\"", &format!("\"title\":\"{}\"", "t".repeat(len)));
        assert!(one.tree.len() > len, "the title was replaced");
        one
    }

    #[test]
    fn a_text_over_the_setting_is_refused_with_the_word_of_a_bound_and_passes_under_a_wider_one() {
        let tight = WireBounds { text_max: 200, ..WireBounds::TODAY };
        let refusal = check(&with_title(300), &tight, true).err().expect("a text over the bound in force");
        assert_eq!(refusal.word, words::OVER_BOUND);
        assert!(refusal.why.contains("lens.text_max"), "{}", refusal.why);
        assert!(check(&with_title(300), &WireBounds::TODAY, true).is_ok());
    }

    /// The old wire's bounds are today's defaults and are held at this door: a token of 129 bytes and a text of
    /// 16,385 bytes in a row's cell are refused under them, each naming its Setting; one byte less passes.
    #[test]
    fn todays_bounds_refuse_a_token_of_129_bytes_and_a_cell_text_of_16385_bytes() {
        let today = WireBounds::TODAY;
        let with_id = |len: usize| file(vec![leaf(&"i".repeat(len), "words", None)], &[]);
        assert!(check(&with_id(128), &today, true).is_ok());
        let token = check(&with_id(129), &today, true).err().expect("a token over today's bound");
        assert_eq!(token.word, words::OVER_BOUND);
        assert!(token.why.contains("lens.token_max"), "{}", token.why);
        assert!(check(&with_title(16_384), &today, true).is_ok());
        let text = check(&with_title(16_385), &today, true).err().expect("a text over today's bound");
        assert_eq!(text.word, words::OVER_BOUND);
        assert!(text.why.contains("lens.text_max"), "{}", text.why);
    }

    /// The old fix 11257 at the Setting's bound: a text block's literal of any length is carried whole as framed
    /// spans, never refused for its length, also when `lens.text_max` is set below the old 16 KiB.
    #[test]
    fn fix_11257_a_long_literal_is_framed_at_the_bound_in_force_and_never_refused_for_its_length() {
        let long = "word ".repeat(10_000);
        for text_max in [64, 4_096, 16_384, 100_000] {
            let bounds = WireBounds { text_max, ..WireBounds::TODAY };
            let checked = check(&file(vec![leaf("a", "x", None)], &[]).tap(|one| one.tree = one.tree.replace("\"value\":\"x\"", &format!("\"value\":\"{long}\""))), &bounds, true);
            let checked = checked.unwrap_or_else(|refusal| panic!("framed at {text_max}, not refused: {}", refusal.why));
            let LensAtom::TextBlock(block) = &checked.lens.root().children[0].atom else { panic!("a text block") };
            let carried: String = block.spans.iter().map(|span| match span { LensTextSpan::Literal(text) => text.as_str(), LensTextSpan::Interpolation { .. } => "" }).collect();
            assert_eq!(carried, long, "the literal is carried whole across its frames");
            assert!(block.spans.len() >= long.len() / text_max.min(16_384), "framed at the bound in force");
        }
    }

    /// A property expression nested deeper than `lens.prop_expression_depth` is refused at this door with the
    /// word of a bound; the decode alone holds only the ceiling.
    #[test]
    fn an_expression_nested_deeper_than_the_setting_is_refused_at_the_door() {
        let nested = |depth: usize| (0..depth).fold(serde_json::json!(1), |inner, _| serde_json::json!({ "$cond": true, "$then": inner, "$else": 0 }));
        let with_component = |depth: usize| {
            let mut one = file(vec![leaf("a", "x", None)], &[]);
            let component = serde_json::json!({ "kind": "component", "props": { "catalog": "my_app", "name": "chart", "props": { "value": nested(depth) } } });
            one.tree = one.tree.replace(&serde_json::json!({ "kind": "text_block", "props": { "spans": [{ "type": "literal", "value": "x" }] } }).to_string(), &component.to_string());
            assert!(one.tree.contains("\"component\""), "the leaf was replaced by a component: {}", one.tree);
            one
        };
        assert!(check(&with_component(2), &WireBounds::TODAY, true).is_ok(), "{:?}", check(&with_component(2), &WireBounds::TODAY, true).err().map(|refusal| refusal.why));
        let deep = check(&with_component(20), &WireBounds::TODAY, true).err().expect("deeper than today's bound");
        assert_eq!(deep.word, words::OVER_BOUND);
        assert!(deep.why.contains("lens.prop_expression_depth"), "{}", deep.why);
        assert!(check(&with_component(20), &WireBounds::CEILING, true).is_ok(), "the decode alone holds the ceiling");
    }

    /// A file whose one leaf is a media atom with these props.
    fn with_media(props: serde_json::Value) -> LensFile {
        let mut one = file(vec![leaf("a", "x", None)], &[]);
        let leaf_atom = serde_json::json!({ "kind": "text_block", "props": { "spans": [{ "type": "literal", "value": "x" }] } }).to_string();
        assert!(one.tree.contains(&leaf_atom), "{}", one.tree);
        one.tree = one.tree.replace(&leaf_atom, &serde_json::json!({ "kind": "media", "props": props }).to_string());
        one
    }

    /// The form itself keeps an address out of a media atom, WITH THE GUARD SWITCHED OFF: its handle is a token of
    /// the vault and it has no other field. (The old cases of a raw URL as a media handle and of a `url` prop.)
    #[test]
    fn a_media_atom_holds_a_handle_of_the_vault_and_no_address_even_with_the_guard_off() {
        let off = |props| check(&with_media(props), &WireBounds::TODAY, false).err().map(|refusal| refusal.word);
        assert_eq!(off(serde_json::json!({ "handle": "photo-1", "alt": "a picture" })), None, "a handle of the vault passes");
        assert_eq!(off(serde_json::json!({ "handle": "https://example.org/a.png", "alt": "a picture" })), Some(words::TREE_REFUSED));
        assert_eq!(off(serde_json::json!({ "handle": "photo-1", "alt": "a picture", "url": "https://example.org/a.png" })), Some(words::TREE_REFUSED));
        // With the guard on the same trees are refused with the guard's own word, and so is a host without a scheme,
        // which the token's grammar alone would take.
        let on = |props| check(&with_media(props), &WireBounds::TODAY, true).err().map(|refusal| refusal.word);
        assert_eq!(on(serde_json::json!({ "handle": "https://example.org/a.png", "alt": "a picture" })), Some(words::ADDRESS_IN_LEAF));
        assert_eq!(off(serde_json::json!({ "handle": "www.example.org", "alt": "a picture" })), None);
        assert_eq!(on(serde_json::json!({ "handle": "www.example.org", "alt": "a picture" })), Some(words::ADDRESS_IN_LEAF));
    }

    /// Plain words that only hold the letters of a scheme are no address: the guard refuses a scheme at the start
    /// of a word, and a scheme with an authority anywhere.
    #[test]
    fn plain_words_that_end_in_the_letters_of_a_scheme_are_no_address() {
        for plain in ["metadata: 3 rows", "the email to: ann", "half // of it is a comment mark apart", "a www of words", "we met at 12:30 and/or later", "version 1.5/2.0 of it, e.g./i.e. the second (ok:) [done:]"] {
            let checked = check(&file(vec![leaf("a", plain, None)], &[]), &WireBounds::TODAY, true);
            if plain.contains("//") {
                assert_eq!(checked.err().map(|refusal| refusal.word), Some(words::ADDRESS_IN_LEAF), "a word that starts with two slashes is an address without its scheme");
            } else {
                assert!(checked.is_ok(), "{plain}");
            }
        }
        for address in ["see data:text/html;base64,AAAA", "(mailto:ann@example.org)", "go to www.example.org", "x=//example.org/a.png"] {
            assert_eq!(check(&file(vec![leaf("a", address, None)], &[]), &WireBounds::TODAY, true).err().map(|refusal| refusal.word), Some(words::ADDRESS_IN_LEAF), "{address}");
        }
    }

    /// The file's own tokens are held to the Setting as the tree's are: the view of its slot, the handle of a read
    /// and the command of an action pass at today's 128 bytes and are refused at 129, with the Setting's name.
    #[test]
    fn todays_bound_refuses_a_view_a_read_handle_and_an_action_command_of_129_bytes() {
        use crate::forms::ActionDecl;
        let long = |bytes: usize| "a".repeat(bytes);
        let plain = || file(vec![leaf("a", "words", None)], &[]);
        let action = |command: String| ActionDecl { command, verb: Name::new("notes.archive"), input: Vec::new() };
        let cases: [fn(&mut LensFile, String); 3] = [|file, token| file.slot.view = token, |file, token| file.reads[0].handle = token, |file, token| file.actions[0].command = token];
        for set in cases {
            let with = |bytes: usize| file(vec![leaf("a", "words", None)], &["notes"]).tap(|file| file.actions = vec![action("go".into())]).tap(|file| set(file, long(bytes)));
            assert!(check(&with(128), &WireBounds::TODAY, true).is_ok());
            let refusal = check(&with(129), &WireBounds::TODAY, true).err().expect("a token of 129 bytes");
            assert_eq!(refusal.word, words::OVER_BOUND);
            assert!(refusal.why.contains("lens.token_max"), "{}", refusal.why);
        }
        assert!(check(&plain(), &WireBounds::TODAY, true).is_ok());
    }

    /// Every form of an address the guard behind the risky key was found to let through, each as a case.
    #[test]
    fn the_guard_refuses_a_scheme_with_no_authority_a_backslash_as_a_slash_a_bare_host_and_path_and_a_scheme_behind_a_closing_mark() {
        for address in ["open http:\\\\host.example\\x now", "file:/etc/hosts", "call tel:5550100", "sms:5550100", "see host.example/path", "sub.host.example/a/b", "x>javascript:alert(1)", "(x)javascript:alert(1)", "[x]javascript:alert(1)", "x>file:/etc/hosts", "http:/host.example"] {
            let refusal = check(&file(vec![leaf("a", address, None)], &[]), &WireBounds::TODAY, true).err();
            assert_eq!(refusal.as_ref().map(|refusal| refusal.word.clone()), Some(words::ADDRESS_IN_LEAF), "{address}");
            assert!(refusal.is_some_and(|refusal| refusal.why.contains("lens.refuse_addresses_in_leaves")), "{address}");
            assert!(check(&file(vec![leaf("a", address, None)], &[]), &WireBounds::TODAY, false).is_ok(), "the Owner switched the guard off: {address}");
        }
    }

    /// More forms the guard was found to let through: a host of four numbers with a path or a port, `localhost`
    /// with a path, a named host with a port, and a mark behind a character below U+0020 that is no white space.
    #[test]
    fn the_guard_refuses_a_numbered_host_with_a_path_or_a_port_localhost_with_a_path_and_a_mark_behind_a_control_character() {
        for address in ["169.254.169.254/latest/meta-data", "ask 10.0.0.1:8080/x", "10.0.0.1:8080", "see localhost/x", "9gag.example:80", "\u{1}javascript:alert(1)", "x \u{1f}file:/etc/hosts", "\u{2}//host.example/x", "<scr\u{3}ipt>"] {
            let refusal = check(&file(vec![leaf("a", address, None)], &[]), &WireBounds::TODAY, true).err();
            assert_eq!(refusal.map(|refusal| refusal.word), Some(words::ADDRESS_IN_LEAF), "{address:?}");
            assert!(check(&file(vec![leaf("a", address, None)], &[]), &WireBounds::TODAY, false).is_ok(), "the Owner switched the guard off: {address:?}");
        }
        // Numbers, a time and a file's name before a colon are plain words.
        for plain in ["version 1.2.3.4 of it", "the gateway is 10.0.0.1", "at 12:30", "see note.txt: it says so", "localhost is this machine"] {
            assert!(check(&file(vec![leaf("a", plain, None)], &[]), &WireBounds::TODAY, true).is_ok(), "{plain}");
        }
    }

    /// The guard stays strict for a word `letters:rest`, whatever the scheme; a double colon names no address and
    /// passes; and the refusal names the word it refused, cut to 40 bytes on a character's boundary, beside the key.
    #[test]
    fn a_double_colon_is_no_address_and_a_refusal_names_the_word_it_refused_beside_the_key() {
        for plain in ["std::fmt", "a::b::c", "Q3: revenue", "use core::mem::take here"] {
            assert!(check(&file(vec![leaf("a", plain, None)], &[]), &WireBounds::TODAY, true).is_ok(), "{plain}");
        }
        let long = format!("ab:{}", "\u{e9}".repeat(30));
        for (text, word) in [("the Q3:revenue row", "q3:revenue".to_string()), ("see HTTP://Host.example/x now", "http://host.example/x".to_string()), (long.as_str(), format!("ab:{}", "\u{e9}".repeat(18)))] {
            let refusal = check(&file(vec![leaf("a", text, None)], &[]), &WireBounds::TODAY, true).err().expect("a word shaped as an address");
            assert_eq!(refusal.word, words::ADDRESS_IN_LEAF);
            assert!(refusal.why.contains(&format!("in the word `{word}`:")), "{}", refusal.why);
            assert!(refusal.why.contains("lens.refuse_addresses_in_leaves"), "{}", refusal.why);
        }
    }

    /// A tab, a line feed or a carriage return ends a word for a reader, and a parser of addresses drops all three
    /// wherever they stand: a mark of the two lists that stands across one is refused, and the refusal names the
    /// word as that parser reads it. Two plain lines whose words only join into the shape of a scheme stay plain.
    #[test]
    fn the_guard_refuses_a_listed_mark_split_by_a_tab_a_line_feed_or_a_carriage_return_and_two_plain_lines_stay_plain() {
        for (address, mark, word) in [("javascript\t:alert(1)", "javascript:", "javascript:alert"), ("data\n:text/html,x", "data:", "data:text/html"), ("mailto\r:a@b.example", "mailto:", "mailto:a@b.example"), ("Jav\tascript\r\n:alert(1)", "javascript:", "javascript:alert"), ("see /\n/host.example/x", "//", "//host.example/x")] {
            let refusal = check(&file(vec![leaf("a", address, None)], &[]), &WireBounds::TODAY, true).err().unwrap_or_else(|| panic!("a mark across a dropped character: {address:?}"));
            assert_eq!(refusal.word, words::ADDRESS_IN_LEAF, "{address:?}");
            assert!(refusal.why.contains(&format!("holds `{mark}` in the word `{word}`:")), "{}", refusal.why);
            assert!(refusal.why.contains("lens.refuse_addresses_in_leaves"), "{}", refusal.why);
            assert!(check(&file(vec![leaf("a", address, None)], &[]), &WireBounds::TODAY, false).is_ok(), "the Owner switched the guard off: {address:?}");
        }
        // The plain case: a heading at a line's end, a time or a face at a line's start, a path on two lines.
        for plain in ["Summary:\nrevenue is up", "Revenue\tQ3:\r\n12 rows", "we meet\n12:30 at the gate", "thanks\n:D", "the metadata\n:3 rows", "a/\nb and/\tor"] {
            assert!(check(&file(vec![leaf("a", plain, None)], &[]), &WireBounds::TODAY, true).is_ok(), "{plain:?}");
        }
        // A word that STARTS with a listed scheme is refused whatever follows, at a line's end too: the first pass,
        // as before (`javascript: alert(1)` with a space is run by a host that follows it).
        for listed in ["Data:\nrevenue", "Data: 3 rows"] {
            let refusal = check(&file(vec![leaf("a", listed, None)], &[]), &WireBounds::TODAY, true).err().unwrap_or_else(|| panic!("a listed scheme at the start of a word: {listed:?}"));
            assert!(refusal.why.contains("holds `data:` in the word `data:`:"), "{}", refusal.why);
        }
    }

    /// What a control resolves to is part of the fingerprint: another verb or another input for the same command
    /// gives another value, and the order a file names its actions in gives the same.
    #[test]
    fn two_files_that_bind_a_command_to_another_verb_or_input_never_have_one_fingerprint() {
        use crate::forms::ActionDecl;
        let action = |command: &str, verb: &'static str, input: &[u8]| ActionDecl { command: command.into(), verb: Name::new(verb), input: input.to_vec() };
        let with = |actions: Vec<ActionDecl>| check(&file(vec![leaf("a", "words", None)], &[]).tap(|file| file.actions = actions), &WireBounds::TODAY, true).map(|checked| checked.fingerprint).expect("a file of the closed set");
        let (go, stop) = (action("go", "notes.archive", b"1"), action("stop", "notes.list", b""));
        let one = with(vec![go.clone(), stop.clone()]);
        assert_eq!(one, with(vec![stop.clone(), go.clone()]), "the order of the actions is no difference");
        assert_ne!(one, with(vec![action("go", "notes.erase", b"1"), stop.clone()]), "another verb behind the same command");
        assert_ne!(one, with(vec![action("go", "notes.archive", b"2"), stop.clone()]), "another input behind the same command");
        assert_ne!(one, with(vec![stop]), "one action fewer");
    }

    proptest! {
        /// Any scheme with what it names behind it, with slashes or backslashes or neither, at the start of the
        /// words or behind any mark that ends a word, is refused while the guard is on.
        #[test]
        fn a_word_shaped_as_a_scheme_and_what_it_names_is_refused_in_every_form(before in "[a-z ]{0,8}", end in prop::sample::select(vec![" ", ">", ")", "]", "(", "=", "\"", ";"]), scheme in "[a-z][a-z0-9+.-]{0,6}", slashes in prop::sample::select(vec!["", "/", "//", "\\", "\\\\"]), rest in "[a-z0-9]{1,8}") {
            let address = [before.as_str(), end, scheme.as_str(), ":", slashes, rest.as_str()].concat();
            let with_address = file(vec![leaf("a", &address, None)], &[]);
            prop_assert_eq!(check(&with_address, &WireBounds::TODAY, true).err().map(|refusal| refusal.word), Some(words::ADDRESS_IN_LEAF), "{}", address);
            prop_assert!(check(&with_address, &WireBounds::TODAY, false).is_ok());
        }

        /// The old fuzz of media handles: a handle shaped as an address (a scheme, a host, a path) is never taken,
        /// guard on or off.
        #[test]
        fn a_media_handle_shaped_as_an_address_is_never_taken(scheme in "(https?|ftp|file|data|javascript)", host in "[a-z]{1,12}(\\.[a-z]{2,6}){0,2}", path in "[a-z0-9/_.-]{0,16}") {
            let handle = [scheme.as_str(), "://", host.as_str(), "/", path.as_str()].concat();
            let props = serde_json::json!({ "handle": handle, "alt": "a picture" });
            prop_assert_eq!(check(&with_media(props.clone()), &WireBounds::TODAY, false).err().map(|refusal| refusal.word), Some(words::TREE_REFUSED));
            prop_assert_eq!(check(&with_media(props), &WireBounds::TODAY, true).err().map(|refusal| refusal.word), Some(words::ADDRESS_IN_LEAF));
        }

        /// The fingerprint a version is listed by is over the reads alone: any number of leaves in any order, with
        /// any words, gives the same value for the same reads, and one more read gives another.
        #[test]
        fn the_fingerprint_of_the_reads_does_not_change_with_the_layout(leaves in 1usize..6, words in "[a-z ]{0,24}") {
            let bound = |n: usize| (0..n).map(|i| leaf(&format!("leaf{i}"), &words, (i == 0).then_some("notes"))).collect::<Vec<_>>();
            let one = check(&file(bound(1), &["notes"]), &WireBounds::TODAY, true).map_err(|refusal| TestCaseError::fail(refusal.why))?;
            let many = check(&file(bound(leaves), &["notes"]), &WireBounds::TODAY, true).map_err(|refusal| TestCaseError::fail(refusal.why))?;
            prop_assert_eq!(one.fingerprint, many.fingerprint);
            let more = check(&file(bound(leaves), &["notes", "other"]), &WireBounds::TODAY, true).map_err(|refusal| TestCaseError::fail(refusal.why))?;
            prop_assert_ne!(one.fingerprint, more.fingerprint);
        }

        /// A leaf that holds a mark of an address, a script or a network call, in any case and anywhere in its
        /// words, is refused while the guard is on and passes when the Owner switched it off.
        #[test]
        fn a_leaf_with_an_address_is_refused_only_while_the_guard_is_on(before in "[a-z ]{0,12}", after in "[a-z ]{0,12}", mark in prop::sample::select(vec!["http://", "HTTPS://", "javascript:", "<SCRIPT", "fetch(", "data:", "//host.example/x", "WWW.host.example", "mailto:"])) {
            // The mark starts a word: a scheme with no authority is an address only there.
            let with_mark = file(vec![leaf("a", &[before.as_str(), " ", mark, after.as_str()].concat(), None)], &[]);
            let refusal = check(&with_mark, &WireBounds::TODAY, true).err();
            prop_assert_eq!(refusal.as_ref().map(|refusal| refusal.word.clone()), Some(words::ADDRESS_IN_LEAF));
            prop_assert!(refusal.is_some_and(|refusal| refusal.why.contains("lens.refuse_addresses_in_leaves")));
            prop_assert!(check(&with_mark, &WireBounds::TODAY, false).is_ok());
            let plain = file(vec![leaf("a", &[before, after].concat(), None)], &[]);
            prop_assert!(check(&plain, &WireBounds::TODAY, true).is_ok());
        }
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 c0c5fcd3d5f6f6521bbbffcf4bf8c4e0bcfb52ed3e0242f3861a839798fb3c15");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

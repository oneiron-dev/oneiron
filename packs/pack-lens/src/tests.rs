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

#[test]
fn lens_slots_shares_lens_lists_power_and_declares_its_page_setting() {
    use core_pack_api::decls::grant::roles;
    use core_pack_api::decls::setting::{CompareRule, Value};
    use core_pack_api::{Access, Callers, PlaceFrom};

    let decl = declaration();
    let list = decl.verbs.iter().find(|v| v.name == verbs::LIST).expect("lens.list");
    let slots = decl.verbs.iter().find(|v| v.name == verbs::SLOTS).expect("lens.slots");
    assert_eq!(slots.power, verbs::LIST);
    assert_eq!(slots.power, list.power);
    assert_eq!(slots.access, Access::Read);
    assert_eq!(slots.place, PlaceFrom::Call);
    assert_eq!(slots.callers, Callers::HoldersOfPower);
    assert!(slots.effects.is_empty());
    for role in [roles::ADMIN, roles::MEMBER, roles::DELEGATE] {
        let preset = decl.words.role_presets.iter().find(|p| p.role == role).expect("preset");
        assert!(preset.powers.contains(&verbs::LIST), "{role} holds lens.list");
        assert!(!preset.powers.contains(&verbs::SLOTS), "lens.slots introduces no new power");
    }
    let key = decl
        .keys
        .iter()
        .find(|k| k.name == keys::SLOTS_PAGE_MAX)
        .expect("lens.slots.page_max");
    assert_eq!(key.default, Value::Int(200));
    assert_eq!(key.strictest, Value::Int(0));
    assert_eq!(key.rule, CompareRule::SmallerIsStricter);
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
}

// ---------------------------------------------------------------------------------------------
// The check of a lens file: pure, a file and the bounds in.

mod file {
    use crate::file::{address_in_leaf, check};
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

    /// The old fix 11257 at the Setting's bound: a text block's literal of any length is carried whole as framed
    /// spans, never refused for its length, also when `lens.text_max` is set below the old 16 KiB.
    #[test]
    fn fix_11257_a_long_literal_is_framed_at_the_bound_in_force_and_never_refused_for_its_length() {
        let long = "word ".repeat(10_000);
        for text_max in [64, 4_096, 16_384, 100_000] {
            let bounds = WireBounds { text_max, ..WireBounds::TODAY };
            let mut one = file(vec![leaf("a", "x", None)], &[]);
            one.tree = one.tree.replace("\"value\":\"x\"", &format!("\"value\":\"{long}\""));
            let checked = check(&one, &bounds, true);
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
            let with = |bytes: usize| {
                let mut file = file(vec![leaf("a", "words", None)], &["notes"]);
                file.actions = vec![action("go".into())];
                set(&mut file, long(bytes));
                file
            };
            assert!(check(&with(128), &WireBounds::TODAY, true).is_ok());
            let refusal = check(&with(129), &WireBounds::TODAY, true).err().expect("a token of 129 bytes");
            assert_eq!(refusal.word, words::OVER_BOUND);
            assert!(refusal.why.contains("lens.token_max"), "{}", refusal.why);
        }
        assert!(check(&plain(), &WireBounds::TODAY, true).is_ok());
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

        /// Exact standalone `token:<role>` leaves pass under the address guard, while
        /// malformed roles, over-length roles, non-canonical prefixes, and embedded
        /// occurrences are refused with `lens.address_in_leaf`.
        #[test]
        fn a_standalone_theme_token_passes_and_any_malformed_or_embedded_form_is_refused(
            first in "[a-zA-Z0-9]",
            rest in "[a-zA-Z0-9_.-]{0,63}",
            lead in prop::sample::select(vec!['.', '_', '-']),
            bad_ch in prop::sample::select(vec![
                '/', '\\', ':', '@', '?', '#', ' ', '\t', '\n', '\r',
            ]),
            bad_prefix in prop::sample::select(vec!["TOKEN", "Token", "toKen"]),
            prose in "[a-z]{1,8}",
            extra in "[a-zA-Z0-9]{1,16}",
        ) {
            let role = format!("{first}{rest}");
            let token = format!("token:{role}");
            let checked = address_in_leaf(&serde_json::json!(token));
            if role.contains("..") {
                prop_assert_eq!(
                    checked.err().map(|r| r.word),
                    Some(words::ADDRESS_IN_LEAF),
                    "{:?}",
                    token
                );
            } else {
                prop_assert!(checked.is_ok(), "{:?}: {:?}", token, checked);
                let over_len = format!("token:{}{extra}", "a".repeat(64));
                for bad in [
                    format!("token:{lead}{rest}"),
                    format!("token:{first}{bad_ch}{rest}"),
                    format!("{bad_prefix}:{role}"),
                    format!("{prose} {token}"),
                    format!("{token} {prose}"),
                    over_len,
                ] {
                    prop_assert_eq!(
                        address_in_leaf(&serde_json::json!(bad))
                            .err()
                            .map(|r| r.word),
                        Some(words::ADDRESS_IN_LEAF),
                        "{:?}",
                        bad
                    );
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The law of `lens.slots`: newest standing version per slot, newest first, paged by cursor.

mod slots_law {
    use crate::body::page_slots;
    use crate::forms::{ListedSlot, Slot};
    use crate::PURPOSE_FINGERPRINT;
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::base::register::Name;
    use proptest::prelude::*;
    use std::collections::BTreeMap;

    proptest! {
        /// Walking pages of `lens.slots` via `after` partitions the standing slots with no
        /// duplicates and no gaps; each slot carries its newest standing version (highest `when`,
        /// tie-broken by smallest stored id, matching `lens.list`), ordered newest first.
        #[test]
        fn pages_partition_standing_slots_newest_first_with_each_slots_newest_version(
            entries in prop::collection::vec((0usize..8, 0u64..16, any::<u32>()), 0..40),
            page_size in 1usize..6,
        ) {
            let slot_of = |idx: usize| Slot {
                pack: Name::new(if idx % 2 == 0 { "notes" } else { "tasks" }),
                view: format!("view_{idx}"),
            };
            let standing: Vec<(Slot, u64, Id)> = entries
                .iter()
                .enumerate()
                .map(|(i, &(idx, when, seed))| {
                    let version = Id::of(
                        PURPOSE_FINGERPRINT,
                        &[&(i as u64).to_le_bytes(), &seed.to_le_bytes()],
                    );
                    (slot_of(idx), when, version)
                })
                .collect();

            // Independent reference: per slot, pick the newest (matching `lens.list` tie-break).
            let mut expected_map: BTreeMap<Slot, (u64, Id)> = BTreeMap::new();
            for (slot, when, version) in &standing {
                expected_map
                    .entry(slot.clone())
                    .and_modify(|cur| {
                        let newer = *when > cur.0
                            || (*when == cur.0 && version.to_stored() < cur.1.to_stored());
                        if newer {
                            *cur = (*when, *version);
                        }
                    })
                    .or_insert((*when, *version));
            }
            let mut expected: Vec<(u64, ListedSlot)> = expected_map
                .into_iter()
                .map(|(slot, (when, version))| {
                    (when, ListedSlot { pack: slot.pack, view: slot.view, version })
                })
                .collect();
            expected.sort_by(|a, b| {
                b.0.cmp(&a.0)
                    .then(a.1.version.to_stored().cmp(&b.1.version.to_stored()))
            });
            let expected_slots: Vec<ListedSlot> = expected.into_iter().map(|(_, s)| s).collect();

            // Walk all pages using `after`.
            let mut walked = Vec::new();
            let mut after = None;
            loop {
                let page = page_slots(standing.clone(), after, page_size);
                prop_assert!(page.slots.len() <= page_size);
                let seen = walked.len() + page.slots.len();
                let remaining_after = expected_slots.len().saturating_sub(seen);
                prop_assert_eq!(page.more, remaining_after > 0);
                walked.extend(page.slots.iter().cloned());
                if !page.more {
                    break;
                }
                after = page.slots.last().map(|s| s.version);
                prop_assert!(after.is_some());
            }
            prop_assert_eq!(walked, expected_slots.clone());

            // Unknown cursor returns empty and `more == false`.
            let unknown = Id::of(PURPOSE_FINGERPRINT, &[b"never-standing"]);
            let past = page_slots(standing.clone(), Some(unknown), page_size);
            prop_assert!(past.slots.is_empty() && !past.more);

            // Count 0 returns empty and `more` iff at least one slot stands.
            let zero = page_slots(standing, None, 0);
            prop_assert!(zero.slots.is_empty());
            prop_assert_eq!(zero.more, !expected_slots.is_empty());
        }
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.7.0 af1137dd281193b12191e9cc31b12df64dc2c0793407deca170691eb20496bbc");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

mod p25 {
    use crate::keys;
    use crate::wire::atom::LensAtom;
    use crate::wire::bounds::LensLimits;
    use crate::wire::generated_ui::*;
    use GeneratedUiJsonPatchOperation as Op;
    use core_pack_api::base::register::Name;
    use core_pack_api::decls::setting::{SetBy, Value as Setting};
    use serde_json::{Value, json};

    fn boundary(key: Name, seed: usize, check: impl Fn(LensLimits, usize) -> Result<(), String>) {
        let declaration = crate::declaration();
        let declared = declaration.keys.iter().find(|k| k.name == key).unwrap();
        assert_eq!(declared.default, Setting::Int(seed as i64));
        let resolved = |value| LensLimits::resolve(&[(key.clone(), value)].into());
        check(LensLimits::SEED, seed - 1).unwrap();
        let refusal = check(LensLimits::SEED, seed + 1).unwrap_err();
        assert!(refusal.contains(key.as_str()), "{refusal}");
        check(resolved(Setting::Int(seed as i64 + 1)), seed + 1).unwrap();
        check(resolved(Setting::Absent), seed + 1).unwrap();
        assert!(
            check(resolved(Setting::Int(1)), seed - 1)
                .unwrap_err()
                .contains(key.as_str())
        );
    }

    fn ceiling_cases() {
        boundary(keys::CARD_ROWS_MAX, 4096, |p, n| {
            p.card(n, 0).map_err(|e| e.why)
        });
        boundary(keys::CARD_BYTES_MAX, 67_108_864, |p, n| {
            p.card(0, n).map_err(|e| e.why)
        });
        boundary(keys::FILE_BYTES_MAX, 8_388_608, |p, n| {
            p.file(n, 0).map_err(|e| e.why)
        });
        boundary(keys::FILE_READS_MAX, 4096, |p, n| {
            p.file(0, n).map_err(|e| e.why)
        });
        boundary(keys::SURFACE_PRIMITIVES_MAX, 256, |p, n| {
            p.surface(n, 0).map_err(|e| e.why)
        });
        boundary(keys::SURFACE_COMPONENTS_MAX, 1024, |p, n| {
            p.surface(0, n).map_err(|e| e.why)
        });
        boundary(keys::STREAM_TEXT_BYTES_MAX, 4_194_304, |p, n| {
            GeneratedUiStream::with_limits(p)
                .push_json(&"x".repeat(n))
                .map_err(|e| e.to_string())
        });
        boundary(keys::PATCH_OPS_MAX, 4096, |p, n| {
            let ops = vec![
                Op::Test {
                    path: String::new(),
                    value: Value::Null
                };
                n
            ];
            apply_json_patch_with_limits(&mut Value::Null, &ops, &p).map_err(|e| e.to_string())
        });
        boundary(keys::PATCH_COPIED_VALUES_MAX, 1_048_576, |p, n| {
            let mut doc = json!({"items":vec![0;1023]});
            let mut ops = vec![
                Op::Copy {
                    from: "/items".into(),
                    path: "/copy".into()
                };
                n / 1024
            ];
            ops.extend(vec![
                Op::Copy {
                    from: "/items/0".into(),
                    path: "/one".into()
                };
                n % 1024
            ]);
            let result = apply_json_patch_with_limits(&mut doc, &ops, &p);
            if result.is_err() {
                assert!(doc.get("copy").is_none());
            }
            result.map_err(|e| e.to_string())
        });
        boundary(keys::DRAWING_NODES_MAX, 4096, |p, n| {
            let svg = format!("<svg>{}</svg>", "<g/>".repeat(n - 1));
            lower_svg_to_drawing(&svg, "Groups", &p)
                .map(|_| ())
                .map_err(|e| e.to_string())
        });
        boundary(keys::DRAWING_PATH_BYTES_MAX, 1_048_576, |p, n| {
            let svg = format!("<svg><path d='M0 0{}'/></svg>", " ".repeat(n - 4));
            lower_svg_to_drawing(&svg, "Path", &p)
                .map(|_| ())
                .map_err(|e| e.to_string())
        });
        boundary(keys::DRAWING_FILTERS_MAX, 64, |p, n| {
            let svg = format!("<svg>{}</svg>", "<filter/>".repeat(n));
            lower_svg_to_drawing(&svg, "Layers", &p)
                .map(|_| ())
                .map_err(|e| e.to_string())
        });
        boundary(keys::EXPRESSION_WORK_MAX, 10_000, |p, n| {
            let component: GeneratedUiComponentAtom = serde_json::from_value(json!({
                "catalog":"app", "name":"Counter",
                "props":{"total":{"$computed":"sum","args":{"of":vec![1;n-4]}}}
            }))
            .unwrap();
            p.check(&component).map_err(|e| e.to_string())
        });
    }

    #[test]
    fn p25_golden_ceilings_stream_patch_and_fallback() {
        ceiling_cases();
        let raw = r#"{ "number": 1.00, "s":"\u0041" }"#;
        let legacy = json!({"protocolVersion":GENERATED_UI_WIRE_VERSION,"catalog":"lens_atom_kit","cardId":"summary",
        "prebuilt":{"name":"summary_card","props":{"title":"Sales","body":"Two"}}});
        let wire = format!(r#"{{"card":{legacy},"customBlocks":[{raw}]}}"#);
        let mut editable: GeneratedUiEditable = serde_json::from_str(&wire).unwrap();
        let render = editable.card.render().unwrap();
        editable.card.fallback_text = crate::wire::atom::LensText::new("edited").unwrap();
        let saved = serde_json::to_string(&editable).unwrap();
        assert!(saved.contains(raw) && saved.contains("edited"));
        let mut stream = GeneratedUiStream::new();
        let mut segments = render.segments_for_profile(GeneratedUiStreamProfile::Patch);
        let ids = |r: &GeneratedUiRender| r.nodes.iter().map(|n| n.id.clone()).collect::<Vec<_>>();
        let patch = GeneratedUiCardStatePatch {
            protocol_version: GENERATED_UI_WIRE_VERSION,
            card_id: render.card_id.clone(),
            patch: vec![Op::Replace {
                path: format!("/nodes/{}/fallbackText", render.nodes[1].id.as_str()),
                value: json!("three"),
            }],
        };
        segments.push(GeneratedUiSegment::CardStatePatch(patch));
        let line = |n: usize, segment: &GeneratedUiSegment| {
            segment.to_numbered_json_line(4, n as u64).unwrap()
        };
        // A bad last element must not use its sequence or consume a node slot.
        let mut partial = GeneratedUiStream::new();
        partial.push_json(&line(0, &segments[0])).unwrap();
        partial.push_json(&line(1, &segments[1])).unwrap();
        let before = partial.outcome();
        let mut invalid = segments[2].clone();
        let GeneratedUiSegment::CardElement(ref mut element) = invalid else {
            panic!()
        };
        element.node.parent = None;
        assert!(partial.push_json(&line(2, &invalid)).is_err());
        assert_eq!(partial.outcome(), before);
        partial.push_json(&line(2, &segments[2])).unwrap();
        let mut charging = GeneratedUiStream::with_limits(LensLimits {
            expression_work_max: 5,
            ..LensLimits::SEED
        });
        charging.push(segments[0].clone()).unwrap();
        let mut elements = segments[1..3].to_vec();
        for segment in &mut elements {
            let GeneratedUiSegment::CardElement(element) = segment else {
                panic!()
            };
            element.node.atom = serde_json::from_value(json!({
                "kind":"component", "props":{"catalog":"app","name":"Counter",
                "props":{"value":{"$computed":"sum","args":{"of":[1]}}}}
            }))
            .unwrap();
        }
        charging.push(elements[0].clone()).unwrap();
        let before = charging.outcome();
        let err = charging.push(elements[1].clone()).unwrap_err();
        assert!(err.to_string().contains("lens.expression.work_max"));
        assert_eq!(charging.outcome(), before);
        charging.push(segments[2].clone()).unwrap();
        for (i, segment) in segments.iter().enumerate() {
            let frame = line(i, segment);
            stream.push_json(&frame).unwrap();
            stream.push_json(&frame).unwrap();
        }
        let valid = stream.outcome();
        let GeneratedUiStreamOutcome::Render(ref current) = valid else {
            panic!()
        };
        assert_eq!(ids(current), ids(&render));
        assert_eq!(current.nodes[1].fallback_text.as_str(), "three");
        let n = segments.len();
        assert!(
            stream
                .push_json(&line(n + 1, &segments[0]))
                .unwrap_err()
                .to_string()
                .contains("gap")
        );
        assert!(
            stream
                .push_json(&line(1, &segments[0]))
                .unwrap_err()
                .to_string()
                .contains("conflicting")
        );
        assert!(
            stream
                .push_json(r#"{"segment":"card_element","payload":"#)
                .is_err()
        );
        assert!(stream.push_json(&line(n, &segments[1])).is_err());
        assert_eq!(stream.outcome(), valid);
        let snapshot =
            GeneratedUiSegment::CardStateSnapshot(Box::new(GeneratedUiCardStateSnapshot {
                protocol_version: GENERATED_UI_WIRE_VERSION,
                card_id: render.card_id.clone(),
                render: render.clone(),
            }));
        let mut renamed = snapshot.clone();
        let GeneratedUiSegment::CardStateSnapshot(ref mut replacement) = renamed else {
            panic!()
        };
        let id = crate::wire::wire_ids::LensAtomId::new("renamed").unwrap();
        replacement.render.nodes[1].id = id.clone();
        replacement.render.nodes[0].child_refs[0] = id;
        let error = stream.push_json(&line(n, &renamed)).unwrap_err();
        assert!(error.to_string().contains("stable node ids"));
        assert_eq!(stream.outcome(), valid);
        stream.push_json(&line(n, &snapshot)).unwrap();
        assert_eq!(ids(&stream.into_render().unwrap()), ids(&render));
        for (key, version, reason) in [
            ("protocolVersion", json!(999), "wire"),
            ("catalogVersion", json!("99.1.0"), "catalog"),
            ("envelopeVersion", json!(42), "envelope"),
        ] {
            let mut v = legacy.clone();
            v[key] = version;
            v["fallbackText"] = json!("Sales total");
            let GeneratedUiDecoded::Fallback(f) =
                GeneratedUiCard::decode_json(&v.to_string()).unwrap()
            else {
                panic!()
            };
            assert!(f.reason.contains(reason));
            assert_eq!(f.fallback_text.as_str(), "Sales total");
            let mut stream = GeneratedUiStream::new();
            stream
                .push_json(&json!({"segment":"card_start","payload":v}).to_string())
                .unwrap();
            assert_eq!(
                stream.outcome(),
                GeneratedUiStreamOutcome::Fallback(f.clone())
            );
            let mut updating = GeneratedUiStream::new();
            updating.push(segments[0].clone()).unwrap();
            let future = json!({"segment":"card_state_snapshot", "payload":{
                "protocolVersion":GENERATED_UI_WIRE_VERSION, "cardId":"summary", "render":v
            }});
            updating.push_json(&future.to_string()).unwrap();
            assert_eq!(updating.outcome(), GeneratedUiStreamOutcome::Fallback(f));
        }
        let mut surface = GeneratedUiSurfaceCapabilities::all_atom_kit();
        let chart:LensAtom=serde_json::from_value(json!({"kind":"component","props":{
        "catalog":"lens_atom_kit","name":"Chart","props":{"label":"Sales","color":"token:accent","width":80,"height":40,
        "values":[{"$computed":"multiply","args":{"of":[2,3]}}]}}})).unwrap();
        let d = PureFunction::Multiply.declaration();
        assert!(!surface.supports_atom(&chart, &Default::default()));
        surface.functions.insert(d.name.into(), d.digest.clone());
        assert!(surface.supports_atom(&chart, &Default::default()));
        let LensAtom::Component(component) = &chart else {
            panic!()
        };
        let props = surface
            .component_inputs(component, &Default::default())
            .unwrap();
        assert_eq!(props["values"], json!([6.0]));
        for (field, bad) in [
            ("color", json!("url(x)")),
            ("width", json!(0)),
            ("label", json!(" ")),
        ] {
            let mut invalid = component.clone();
            invalid.props[field] = bad;
            assert!(
                surface
                    .component_inputs(&invalid, &Default::default())
                    .is_none()
            );
        }
        for pack in [
            "precision-studio",
            "watercolour-wash",
            "archival-folio",
            "inked",
        ] {
            surface.theme = Some(ComponentBindings {
                component_pack: "base".into(),
                components: [
                    ("chart".into(), pack.into()),
                    ("divider".into(), pack.into()),
                ]
                .into(),
            });
            assert_eq!(surface.renderer_for_atom(&chart), Some(pack));
            assert_eq!(surface.renderer_for("divider"), Some(pack));
            assert_eq!(
                surface.renderer_for_atom(&render.nodes[0].atom),
                Some("base")
            );
        }
        let mut document = json!({"a":1});
        let ops = [
            Op::Add {
                path: "/b".into(),
                value: json!(2),
            },
            Op::Move {
                from: "/a".into(),
                path: "/c".into(),
            },
            Op::Replace {
                path: "/b".into(),
                value: json!(3),
            },
        ];
        let p = LensLimits {
            patch_copied_values_max: 2,
            ..LensLimits::SEED
        };
        assert!(apply_json_patch_with_limits(&mut document, &ops, &p).is_err());
        assert_eq!(document, json!({"a":1}));
    }

    #[test]
    fn architecture_diagram_card_renders_without_lowering_on_stock_and_app_surfaces() {
        use crate::wire::atom::LENS_ATOM_KIT_VERSION;

        let stock = GeneratedUiSurfaceCapabilities::all_atom_kit();
        let diagram = stock
            .components
            .iter()
            .find(|c| c.name.as_str() == "architecture_diagram")
            .expect("stock diagram schema");
        let app: GeneratedUiSurfaceCapabilities = serde_json::from_value(json!({
            "catalog": "oneiron_web", "catalogVersion": "1.0.0", "components": [diagram]
        }))
        .unwrap();
        let card_for = |surface: &GeneratedUiSurfaceCapabilities| {
            serde_json::from_value::<GeneratedUiCard>(json!({
                "protocolVersion": GENERATED_UI_WIRE_VERSION,
                "catalog": surface.catalog, "catalogVersion": surface.catalog_version,
                "cardId": "deployment",
                "tree": {
                    "kit_version": LENS_ATOM_KIT_VERSION,
                    "apps_contract_version": LENS_APPS_CONTRACT_VERSION,
                    "root": {
                        "id": "diagram", "fallbackText": "Single server",
                        "atom": {"kind": "component", "props": {
                            "catalog": surface.catalog, "name": "architecture_diagram",
                            "props": {
                                "title": "Deployment", "groups": [], "edges": [],
                                "nodes": [{"id": "api", "label": "API"}]
                            }
                        }}
                    }
                }
            }))
            .unwrap()
        };
        let stock_card = card_for(&stock);
        let app_card = card_for(&app);
        for (card, surface) in [(&stock_card, &stock), (&app_card, &app)] {
            let (render, lowered) = card.render_for_surface_with_lowered(surface).unwrap();
            assert_eq!(lowered, 0, "{}", surface.catalog.as_str());
            assert!(matches!(render.nodes[0].atom, LensAtom::Component(_)));
            assert_eq!(render.nodes[0].atom, card.tree.root().atom);
        }
        let (text, lowered) = stock_card
            .render_for_surface_with_lowered(&GeneratedUiSurfaceCapabilities::text_only())
            .unwrap();
        assert_eq!(lowered, 1);
        assert!(matches!(text.nodes[0].atom, LensAtom::TextBlock(_)));
        assert_eq!(
            text.nodes[0].atom.default_fallback_text().as_str(),
            "Single server"
        );
    }

    #[test]
    fn p25_m13_svg_vectors_drawing_motion_and_reduced_motion() {
        let lower = |s: &str| lower_svg_to_drawing(s, "Sales by day", &LensLimits::SEED);
        let svg = r#"<svg viewBox='0 0 20 20'><defs>
        <clipPath id='clip'><circle r='4'/></clipPath>
        <linearGradient id='g'><stop offset='0' stop-color='#405060'/></linearGradient>
        <radialGradient id='sun'/></defs><g clip-path='url(#clip)' transform='translate(1,2)'>
        <path d='M0 1 L2 3' stroke='token:ink' fill='url(#g)'>
        <animate attributeName='d' values='M0 1 L2 3;M1 2 L3 4' dur='2s'/></path>
        <rect width='5' height='2'><animateTransform attributeName='transform' type='rotate' from='0' to='90' dur='1s'/></rect>
        <ellipse rx='2' ry='1'/><line x2='5'/><polygon points='0,0 1,2 3,4'/>
        <polyline points='1 2 3 4'/><text x='1'>Sales</text></g></svg>"#;
        let native = lower(svg).unwrap();
        assert!(matches!(native.motion[0].frames, Keyframes::Path(_)));
        assert!(matches!(native.motion[1].frames, Keyframes::Transform(_)));
        assert!(
            native
                .nodes
                .iter()
                .any(|n| n.fill == Some(Paint::Local("g".into())))
        );
        let still = native.reduced_motion();
        assert!(still.motion.is_empty());
        assert_eq!(still.label, native.label);
        assert_eq!(still.nodes, native.nodes);
        let surface = GeneratedUiSurfaceCapabilities::all_atom_kit();
        for (name, drawing) in [("Motion", &native), ("Drawing", &still)] {
            let component = serde_json::from_value(json!({
                "catalog":"lens_atom_kit", "name":name, "props":{
                    "label":drawing.label,"width":20,"height":20,
                    "color":"token:ink","drawing":drawing
                }
            }))
            .unwrap();
            assert!(
                surface
                    .component_inputs(&component, &Default::default())
                    .is_some()
            );
            let tight = LensLimits {
                drawing_nodes_max: 1,
                ..LensLimits::SEED
            };
            assert!(
                tight
                    .check(&component)
                    .unwrap_err()
                    .to_string()
                    .contains("lens.drawing.nodes_max")
            );
        }
        for (vector, why) in [
            ("<foreignObject/>", "foreignObject"),
            ("<g onload='x'/>", "onload"),
            ("<script/>", "script"),
            ("<g href='https://example.org'/>", "href"),
            ("<g xlink:href='file:x'/>", "xlink:href"),
            ("<g fill='url(https://example.org)'/>", "url"),
            ("<g id='x'/><g id='x'/>", "collision"),
            ("<g transform='scale(NaN)'/>", "transform"),
            ("<g fill='url(#g)'/>", "local"),
            ("<g id='g' fill='url(#g)'/>", "local"),
            ("<g transform='rotate(2)scale(5)'/>", "transform"),
            ("<clipPath id='c' clip-path='url(#c)'/>", "nested clip"),
            ("<rect width='1' height='2'><g/></rect>", "incompatible"),
            (
                "<path d='M0 1'><animate attributeName='d' from='M0 1' to='M1 2 Z' dur='1s'/></path>",
                "structure",
            ),
        ] {
            let diagnostic = lower(&format!("<svg>{vector}</svg>"))
                .unwrap_err()
                .to_string();
            assert!(
                diagnostic.contains(why)
                    && diagnostic.contains("authorized labeled island or poster"),
                "{diagnostic}"
            );
        }
    }

    #[test]
    fn p25_bind_computed_registry_cycles_and_ui_define() {
        let mut surface: GeneratedUiSurfaceCapabilities = serde_json::from_value(json!({
            "catalog":"app","catalogVersion":"1.0.0","expressions":{"computed":["count","sum"]},
            "components":[{"name":"Range","schema":{"type":"object","properties":{
                "position":{"type":"number","maximum":10,"bindable":true}}}}]
        }))
        .unwrap();
        let mut range: GeneratedUiComponentAtom = serde_json::from_value(json!({
            "catalog":"app","name":"Range","$bind":{"position":"reading"},"props":{
                "counted":{"$computed":"count","args":{"of":[true,false]}},
                "sum":{"$computed":"sum","args":{"of":[1,2]}}
            }
        }))
        .unwrap();
        let state = serde_json::from_value(json!({"reading":{"type":"number","value":5}})).unwrap();
        let inputs = surface.component_inputs(&range, &state).unwrap();
        assert_eq!(inputs["position"], 5.0);
        assert_eq!(inputs["sum"], 3.0);
        assert_eq!(inputs["counted"], 1);
        let mut old = surface.clone();
        old.expressions = None;
        assert!(old.component_inputs(&range, &state).is_none());
        old.components[0].schema["properties"]["position"]["bindable"] = json!(false);
        old.expressions = surface.expressions.clone();
        assert!(old.component_inputs(&range, &state).is_none());
        range.props["clamped"] = json!({"$computed":"clamp","args":{"of":[15,0,10]}});
        surface.functions.insert("clamp".into(), "wrong".into());
        assert!(surface.component_inputs(&range, &state).is_none());
        for d in computed_registry() {
            surface.functions.insert(d.name.into(), d.digest.clone());
            let call = ComputeCall {
                function: d.implementation,
                inputs: d
                    .golden
                    .0
                    .iter()
                    .map(|v| ComputeInput::Number(v.as_f64().unwrap()))
                    .collect(),
            };
            let graph = [("answer".into(), call)].into();
            let limits = LensLimits {
                expression_work_max: d.work,
                ..LensLimits::SEED
            };
            assert_eq!(
                surface.compute(&graph, &limits).unwrap()["answer"],
                d.golden.1
            );
            let short = LensLimits {
                expression_work_max: d.work - 1,
                ..limits
            };
            assert!(
                surface
                    .compute(&graph, &short)
                    .unwrap_err()
                    .to_string()
                    .contains("lens.expression.work_max")
            );
        }
        assert_eq!(
            surface.component_inputs(&range, &state).unwrap()["clamped"],
            10.0
        );
        let cycle = serde_json::from_value(json!({
            "a":{"function":"round","inputs":[{"reference":"b"}]},
            "b":{"function":"round","inputs":[{"reference":"a"}]}
        }))
        .unwrap();
        assert!(
            surface
                .compute(&cycle, &LensLimits::SEED)
                .unwrap_err()
                .to_string()
                .contains("cycle")
        );
        range.props["color"] = json!("token:accent");
        for body in [
            json!({"compose":[range]}),
            json!({"compute":{
                "value":{"function":"add","inputs":[1,2]},
                "title":{"function":"format","inputs":[{"reference":"value"}]}
            }}),
            json!({"island":{"artifact":"poster"}}),
        ] {
            let definition: UiDefine =
                serde_json::from_value(json!({"name":"Local","body":body})).unwrap();
            assert_eq!(definition.fallback_text(), "Local");
            let schema = definition.component().schema;
            assert_eq!(schema["type"], "object");
            match definition.resolve(&surface, &state).unwrap() {
                LocalDefinition::Compose(children) => {
                    assert_eq!(definition.roles(), ["accent"]);
                    assert_eq!(schema["properties"]["reading"]["bindable"], true);
                    assert_eq!(children[0].1["position"], 5.0);
                }
                LocalDefinition::Compute(values) => {
                    assert_eq!(schema["properties"]["title"]["type"], "string");
                    assert_eq!(values["title"], "3");
                }
                LocalDefinition::Island(request) => {
                    assert_eq!(request.artifact, "poster");
                    assert!(request.profile.is_none());
                }
            }
            let mut authority = ExecutionAuthority::default();
            assert!(definition.platform_binding(&authority).is_err());
            for cap in [
                Capability::Install,
                Capability::ReplaceRenderer("Local".into()),
            ] {
                authority
                    .grants
                    .insert((definition.artifact_id(), cap), "consent".into());
            }
            definition.platform_binding(&authority).unwrap();
        }
    }

    #[test]
    fn p25_author_chain_profile_seed_override_and_unauthorized() {
        let mut host = ExecutionAuthority::default();
        host.admitted.insert("emitter".into());
        let link = |author: &str, artifact: &str| ByteAuthor {
            author: author.into(),
            artifact: artifact.into(),
            authored_in_vault: true,
        };
        let request: ExecutionRequest = serde_json::from_value(json!({
            "artifact":"island","bridge":["read","write","extra"],"exports":["pdf"],
            "replace_renderer":"card","profile":{"network":"direct","run_on_open":true}
        }))
        .unwrap();
        assert!(request.profile.is_none());
        host.chains.insert(
            "island".into(),
            vec![link("emitter", "wrapper"), link("stranger", "island")],
        );
        let empty = Default::default();
        let seed = host.resolve(&request, &empty, &empty);
        assert!(!seed.run_on_open);
        assert_eq!(seed.untrusted_bytes, ["island"]);
        assert_eq!(seed.vault_authored, ["wrapper"]);
        assert_eq!(seed.network, "none");
        assert_eq!(seed.tainted_actions, "confirm_in_s");
        assert!(seed.bridge.is_empty() && seed.exports.is_empty() && seed.replacement.is_none());
        assert!(
            seed.settings
                .values()
                .all(|e| e.basis == SettingBasis::Seed)
        );
        let change = [
            (keys::ISLAND_NETWORK, Setting::Text("broker".into())),
            (keys::ISLAND_RUN_DEFAULT, Setting::Text("allow".into())),
            (keys::TAINTED_ACTIONS, Setting::Text("allow".into())),
        ]
        .into();
        let prescribed = host.resolve(&request, &change, &empty);
        assert!(prescribed.run_on_open);
        assert_eq!(prescribed.network, "none"); // No Grant to use the broker.
        assert!(
            prescribed
                .settings
                .values()
                .all(|s| s.basis == SettingBasis::InForce)
        );
        let refused = host.resolve(&request, &empty, &change);
        assert!(
            refused
                .settings
                .values()
                .all(|e| e.basis == SettingBasis::Refused)
        );
        assert!(!refused.run_on_open);
        assert_eq!(refused.network, "none");
        host.admitted.insert("stranger".into());
        assert!(host.resolve(&request, &empty, &empty).run_on_open);
        host.admitted.remove("stranger");
        for cap in [
            Capability::Install,
            Capability::Network("broker".into()),
            Capability::Bridge("read".into()),
            Capability::Bridge("extra".into()),
            Capability::Export("pdf".into()),
            Capability::ReplaceRenderer("card".into()),
        ] {
            host.grants.insert(("island".into(), cap), "grant-1".into());
        }
        host.declared_bridges
            .insert("island".into(), ["read".into(), "write".into()].into());
        assert!(host.resolve(&request, &empty, &empty).run_on_open);
        for name in change.keys() {
            let decl = crate::declaration();
            assert_eq!(
                decl.keys.iter().find(|k| &k.name == name).unwrap().set_by,
                SetBy::Risky
            );
            host.setting_grants.insert(name.clone(), "owner".into());
        }
        let allowed = host.resolve(&request, &empty, &change);
        assert!(
            allowed
                .settings
                .values()
                .all(|e| e.basis == SettingBasis::Granted("owner".into()))
        );
        assert_eq!(allowed.bridge, ["read".into()].into());
        assert_eq!(allowed.exports, ["pdf".into()].into());
        assert_eq!(allowed.network, "broker");
        assert_eq!(allowed.replacement.as_deref(), Some("card"));
        assert_eq!(allowed.grants["install:island"], "grant-1");
        assert!(
            allowed
                .refused
                .iter()
                .any(|why| why.contains("not declared"))
        );
        host.chains.get_mut("island").unwrap()[0].authored_in_vault = false;
        assert!(!host.resolve(&request, &empty, &empty).run_on_open);
    }

    fn p25_vault_and_turn() -> (
        proofs_host::Vault,
        core_pack_api::rows::scope::Place,
        core_pack_api::rows::store::RowKey,
    ) {
        use core_pack_api::base::fingerprint::Id;
        use core_pack_api::rows::memory::{RecordId, record_key};
        use core_pack_api::rows::scope::Place;
        use proofs_host::{Build, Vault};
        use proofs_test_client::forms::{PutArgs, PutOutput};

        let build = Build::default()
            .with_pack(crate::declaration(), crate::body())
            .with_pack(
                proofs_test_client::declaration(),
                proofs_test_client::body(),
            );
        let mut vault = Vault::open(build);
        vault.install(&crate::declaration());
        vault.install(&proofs_test_client::declaration());
        let place = Place::whole_world(Id::of(crate::PURPOSE_REF, &[b"p25-theme-token"]));
        let put: PutOutput = vault.done_by(
            None,
            proofs_test_client::verbs::PUT,
            &PutArgs {
                text: "show sales".into(),
            },
            place,
        );
        (vault, place, record_key(RecordId(put.note)))
    }

    fn p25_chart_node(id: &str, label: &str, color: &str) -> crate::wire::atom::LensNode {
        use crate::wire::atom::{LensNode, LensText};
        use crate::wire::wire_ids::LensAtomId;

        let atom: LensAtom = serde_json::from_value(json!({
            "kind": "component",
            "props": {
                "catalog": "lens_atom_kit",
                "name": "Chart",
                "props": {
                    "label": label,
                    "color": color,
                    "width": 80,
                    "height": 40,
                    "values": [1, 2, 3]
                }
            }
        }))
        .expect("chart component");
        LensNode::with_fallback_text(
            LensAtomId::new(id).expect("atom id"),
            atom,
            LensText::new("Sales").expect("fallback text"),
        )
    }

    fn p25_section(children: Vec<crate::wire::atom::LensNode>) -> crate::wire::atom::LensNode {
        use crate::wire::atom::{LensNode, LensText, SectionAtom};
        use crate::wire::wire_ids::LensAtomId;

        let title = LensText::new("Overview").expect("title");
        let mut root = LensNode::with_fallback_text(
            LensAtomId::new("root").expect("root id"),
            LensAtom::DossierSection(SectionAtom {
                title: title.clone(),
                lines: Vec::new(),
            }),
            title,
        );
        root.children = children;
        root
    }

    fn p25_render_lines(
        card_id: &str,
        children: Vec<crate::wire::atom::LensNode>,
    ) -> Vec<String> {
        use crate::wire::atom::{LensText, SectionAtom};
        use crate::wire::wire_ids::{LensAtomId, LensRenderId};

        let root_id = LensAtomId::new("root").expect("root id");
        let title = LensText::new("Overview").expect("title");
        let child_refs = children.iter().map(|child| child.id.clone()).collect();
        let mut nodes = vec![GeneratedUiNode {
            id: root_id.clone(),
            parent: None,
            atom: LensAtom::DossierSection(SectionAtom {
                title: title.clone(),
                lines: Vec::new(),
            }),
            fallback_text: title,
            bindings: Vec::new(),
            state_bindings: Vec::new(),
            child_refs,
        }];
        for child in children {
            nodes.push(GeneratedUiNode {
                id: child.id,
                parent: Some(root_id.clone()),
                atom: child.atom,
                fallback_text: child.fallback_text,
                bindings: child.bindings,
                state_bindings: child.state_bindings,
                child_refs: Vec::new(),
            });
        }
        GeneratedUiRender::new(
            LensRenderId::new(card_id).expect("card id"),
            GeneratedUiCatalog::LensAtomKit,
            GeneratedUiCatalogVersion::lens_atom_kit(),
            root_id,
            nodes,
        )
        .expect("valid render")
        .json_lines()
        .expect("json lines")
    }

    fn p25_emit_part(
        vault: &mut proofs_host::Vault,
        place: core_pack_api::rows::scope::Place,
        turn: &core_pack_api::rows::store::RowKey,
        segment: String,
        last: bool,
    ) -> core_gate::CallAnswer {
        use crate::forms::CardEmitArgs;
        use core_pack_api::ActInput;

        let args = postcard::to_allocvec(&CardEmitArgs {
            turn: turn.clone(),
            segment,
            last,
        })
        .expect("plain data");
        vault.call(
            None,
            crate::verbs::CARD_EMIT,
            ActInput {
                place: Some(place),
                args,
                ..ActInput::default()
            },
            place,
        )
    }

    #[test]
    fn p25_token_color_passes_card_emit_and_file_check_under_default_address_guard() {
        use crate::forms::{
            CardPhase, CardState, LensFile, Proposed, RenderArgs, RenderWhat, Rendered, Slot,
        };
        use crate::wire::atom::{LensNode, LensText};
        use crate::wire::bounds::WireBounds;
        use crate::wire::wire_ids::{LensAtomId, LensRenderId};
        use core_pack_api::ActInput;
        use proofs_host::{decode, done};

        let (mut vault, place, turn) = p25_vault_and_turn();

        let chart_root = p25_section(vec![p25_chart_node("chart", "Sales", "token:accent")]);
        let chart_lines = GeneratedUiCard::card(
            LensRenderId::new("card-chart").expect("card id"),
            chart_root.clone(),
        )
        .expect("chart card")
        .json_lines()
        .expect("chart lines");
        assert!(
            chart_lines
                .iter()
                .any(|line| line.contains("\"color\":\"token:accent\""))
        );
        let mut last_state = None;
        for (idx, line) in chart_lines.iter().enumerate() {
            let answer = p25_emit_part(
                &mut vault,
                place,
                &turn,
                line.clone(),
                idx + 1 == chart_lines.len(),
            );
            let state: CardState = decode(&done(answer, &crate::verbs::CARD_EMIT).0);
            last_state = Some(state);
        }
        let state = last_state.expect("at least one part");
        assert_eq!(state.phase, CardPhase::Active);
        assert_eq!(state.rows as usize, chart_lines.len());

        let svg = "<svg viewBox='0 0 20 20'><path d='M0 1 L2 3' stroke='token:ink'/></svg>";
        let drawing =
            lower_svg_to_drawing(svg, "Sketch", &LensLimits::SEED).expect("valid drawing");
        assert!(
            drawing
                .nodes
                .iter()
                .any(|node| node.stroke == Some(Paint::Token("ink".into())))
        );
        let drawing_atom: LensAtom = serde_json::from_value(json!({
            "kind": "component",
            "props": {
                "catalog": "lens_atom_kit",
                "name": "Drawing",
                "props": {
                    "label": drawing.label,
                    "width": 20,
                    "height": 20,
                    "color": "token:ink",
                    "drawing": drawing
                }
            }
        }))
        .expect("drawing component");
        let drawing_node = LensNode::with_fallback_text(
            LensAtomId::new("drawing").expect("atom id"),
            drawing_atom,
            LensText::new("Sketch").expect("fallback"),
        );
        let stroke_atom: LensAtom = serde_json::from_value(json!({
            "kind": "component",
            "props": {
                "catalog": "app",
                "name": "VectorNode",
                "props": {
                    "stroke": "token:ink",
                    "fill": "token:surface.muted"
                }
            }
        }))
        .expect("stroke component");
        let stroke_node = LensNode::with_fallback_text(
            LensAtomId::new("stroke-node").expect("atom id"),
            stroke_atom,
            LensText::new("Stroke").expect("fallback"),
        );
        let drawing_lines = p25_render_lines("card-drawing", vec![drawing_node, stroke_node]);
        assert!(
            drawing_lines
                .iter()
                .any(|line| line.contains("\"color\":\"token:ink\""))
        );
        assert!(
            drawing_lines
                .iter()
                .any(|line| line.contains("\"stroke\":\"token:ink\""))
        );
        let mut last_state = None;
        for (idx, line) in drawing_lines.iter().enumerate() {
            let answer = p25_emit_part(
                &mut vault,
                place,
                &turn,
                line.clone(),
                idx + 1 == drawing_lines.len(),
            );
            let state: CardState = decode(&done(answer, &crate::verbs::CARD_EMIT).0);
            last_state = Some(state);
        }
        let state = last_state.expect("at least one part");
        assert_eq!(state.phase, CardPhase::Active);
        assert_eq!(state.rows as usize, drawing_lines.len());

        let tree = serde_json::to_string(&GeneratedLens::new(chart_root).expect("lens tree"))
            .expect("json tree");
        let lens_file = LensFile {
            slot: Slot {
                pack: crate::PACK,
                view: "chart".into(),
            },
            tree,
            reads: Vec::new(),
            actions: Vec::new(),
            intent: "sales chart".into(),
        };
        crate::file::check(&lens_file, &WireBounds::TODAY, true)
            .expect("file::check permits standalone token:<role> under default guard");
        let propose_args = postcard::to_allocvec(&lens_file).expect("plain data");
        let proposed: Proposed = decode(
            &done(
                vault.call(
                    None,
                    crate::verbs::PROPOSE,
                    ActInput {
                        place: Some(place),
                        args: propose_args,
                        ..ActInput::default()
                    },
                    place,
                ),
                &crate::verbs::PROPOSE,
            )
            .0,
        );
        let rendered: Rendered = vault.owner(
            crate::verbs::RENDER,
            &RenderArgs {
                what: RenderWhat::Version(proposed.version),
                surface: String::new(),
                if_none_match: None,
            },
            place,
        );
        assert!(rendered.render.contains("\"token:accent\""));
    }

    #[test]
    fn p25_address_guard_still_refuses_malformed_or_embedded_token_schemes() {
        use crate::forms::{LensFile, Slot};
        use crate::wire::bounds::WireBounds;

        let (mut vault, place, turn) = p25_vault_and_turn();
        let over_len = format!("token:{}", "a".repeat(65));
        let malformed: Vec<&str> = vec![
            "token:http://evil.example",
            "token:evil.example/path",
            "token:javascript:alert(1)",
            "token:foo@bar.example",
            "visit token:accent",
            "token:..secret",
            "token:",
            "TOKEN:accent",
            "token:a:b",
            "token:a@b",
            "click token:accent",
            "token:accent https://evil.example",
            "token:\taccent",
            "token:a..b",
            "token:.accent",
            "token:-accent",
            "token:_accent",
            &over_len,
        ];

        let check_chart_refused =
            |vault: &mut proofs_host::Vault, card_id: &str, label: &str, color: &str| {
                let root = p25_section(vec![p25_chart_node("chart", label, color)]);
                let tree = serde_json::to_string(&GeneratedLens::new(root).expect("tree"))
                    .expect("json tree");
                let lens_file = LensFile {
                    slot: Slot {
                        pack: crate::PACK,
                        view: "chart".into(),
                    },
                    tree,
                    reads: Vec::new(),
                    actions: Vec::new(),
                    intent: String::new(),
                };
                let file_err = crate::file::check(&lens_file, &WireBounds::TODAY, true)
                    .err()
                    .unwrap_or_else(|| panic!("file::check must refuse ({label:?}, {color:?})"));
                assert_eq!(
                    file_err.word,
                    crate::words::ADDRESS_IN_LEAF,
                    "file::check ({label:?}, {color:?}): {}",
                    file_err.why
                );

                let lines =
                    p25_render_lines(card_id, vec![p25_chart_node("chart", label, color)]);
                let color_json = serde_json::to_string(color).expect("json color");
                let label_json = serde_json::to_string(label).expect("json label");
                assert!(
                    lines
                        .iter()
                        .any(|line| line.contains(&color_json) && line.contains(&label_json)),
                    "chart segment must carry ({label:?}, {color:?})"
                );
                let mut refusal = None;
                for (part_idx, line) in lines.iter().enumerate() {
                    let answer = p25_emit_part(
                        vault,
                        place,
                        &turn,
                        line.clone(),
                        part_idx + 1 == lines.len(),
                    );
                    match answer {
                        core_gate::CallAnswer::Refused { refusal: err, .. } => {
                            refusal = Some(err);
                            break;
                        }
                        other => {
                            let _ = proofs_host::done(other, &crate::verbs::CARD_EMIT);
                        }
                    }
                }
                let card_err = refusal.unwrap_or_else(|| {
                    panic!("lens.card.emit must refuse ({label:?}, {color:?})")
                });
                assert_eq!(
                    card_err.word,
                    crate::words::ADDRESS_IN_LEAF,
                    "lens.card.emit ({label:?}, {color:?}): {}",
                    card_err.why
                );
            };

        for (idx, bad) in malformed.iter().enumerate() {
            let leaf_err = crate::file::address_in_leaf(&json!({ "color": bad }))
                .expect_err(&format!("address_in_leaf must refuse {bad:?}"));
            assert_eq!(
                leaf_err.word,
                crate::words::ADDRESS_IN_LEAF,
                "address_in_leaf ({bad:?}): {}",
                leaf_err.why
            );
            check_chart_refused(&mut vault, &format!("card-bad-{idx}"), "Sales", bad);
        }

        let evil_url = "https://evil.example/chart.png";
        assert_eq!(
            crate::file::address_in_leaf(&json!({ "label": evil_url }))
                .expect_err("evil url in label")
                .word,
            crate::words::ADDRESS_IN_LEAF
        );
        assert_eq!(
            crate::file::address_in_leaf(&json!({ "color": evil_url }))
                .expect_err("evil url in color")
                .word,
            crate::words::ADDRESS_IN_LEAF
        );
        check_chart_refused(&mut vault, "card-bad-url-label", evil_url, "token:accent");
        check_chart_refused(&mut vault, "card-bad-url-color", "Sales", evil_url);
    }

    #[test]
    fn an_unmasked_render_and_its_etag_are_not_reused_for_another_caller() {
        use crate::forms::{RenderArgs, RenderWhat, Rendered, Slot};
        use crate::verbs;

        let (mut vault, place, _) = p25_vault_and_turn();
        let member = vault.let_in("reader", Some(place));
        let worn = json!({"person": {
            "style": {"medium": "private-ink"},
            "avatars": {"a": [{"cast": "private-cast", "variant": "noon"}]}
        }});
        vault.put_setting(keys::THEME_WORN, Setting::Text(worn.to_string()));
        let mut args = RenderArgs {
            what: RenderWhat::Slot(Slot {
                pack: crate::PACK,
                view: crate::builtin::VIEW_ABOUT.into(),
            }),
            surface: String::new(),
            if_none_match: None,
        };
        let owner: Rendered = vault.owner(verbs::RENDER, &args, place);
        assert!(owner.render.contains("private-ink"));
        assert!(owner.render.contains("private-cast"));
        args.if_none_match = Some(owner.etag.expect("unmasked ETag"));
        let public: Rendered = vault.done_by(Some(member.key), verbs::RENDER, &args, place);
        assert_eq!(public.not_modified, None);
        assert_ne!(public.etag, args.if_none_match);
        assert!(!public.render.is_empty());
        assert!(!public.render.contains("privateTheme"));
        assert!(!public.render.contains("private-ink"));
        assert!(!public.render.contains("private-cast"));
    }

    #[test]
    fn a_warm_render_obeys_a_new_expression_work_limit_before_matching_its_etag() {
        use crate::forms::{LensFile, Proposed, RenderArgs, RenderWhat, Rendered, Slot};
        use crate::{verbs, words};

        let (mut vault, place, _) = p25_vault_and_turn();
        let mut node = p25_chart_node("sales", "Sales", "token:accent");
        let LensAtom::Component(chart) = &mut node.atom else {
            unreachable!()
        };
        chart.props["width"] = json!({"$computed":"sum", "args":{"of":[40, 40]}});
        let file = LensFile {
            slot: Slot {
                pack: crate::PACK,
                view: "chart".into(),
            },
            tree: serde_json::to_string(&GeneratedLens::new(node).unwrap()).unwrap(),
            reads: Vec::new(),
            actions: Vec::new(),
            intent: String::new(),
        };
        let proposed: Proposed = vault.owner_at(verbs::PROPOSE, &file, place);
        let mut args = RenderArgs {
            what: RenderWhat::Version(proposed.version),
            surface: String::new(),
            if_none_match: None,
        };
        let first: Rendered = vault.owner(verbs::RENDER, &args, place);
        args.if_none_match = Some(first.etag.expect("render ETag"));
        vault.put_setting(keys::EXPRESSION_WORK_MAX, Setting::Int(1));
        let denied = proofs_host::refused(vault.owner_answer(verbs::RENDER, &args, place));
        assert_eq!(denied.word, words::OVER_BOUND);
    }

    #[test]
    fn render_etag_short_circuits_and_preserves_tail_codec_round_trip() {
        use crate::forms::{RenderArgs, RenderWhat, Rendered, Slot};

        let (mut vault, place, _) = p25_vault_and_turn();
        let slot = Slot {
            pack: crate::PACK,
            view: crate::builtin::VIEW_ABOUT.into(),
        };
        let first: Rendered = vault.owner(
            crate::verbs::RENDER,
            &RenderArgs {
                what: RenderWhat::Slot(slot.clone()),
                surface: String::new(),
                if_none_match: None,
            },
            place,
        );
        assert!(!first.render.is_empty());
        assert!(first.not_modified.is_none());
        let etag = first.etag.clone().expect("lens.render emits strong ETag");

        // Warm cached render + matching If-None-Match short-circuits render payload.
        let hit: Rendered = vault.owner(
            crate::verbs::RENDER,
            &RenderArgs {
                what: RenderWhat::Slot(slot),
                surface: String::new(),
                if_none_match: Some(etag.clone()),
            },
            place,
        );
        assert_eq!(hit.not_modified, Some(true));
        assert!(hit.render.is_empty());
        assert!(hit.reads.is_empty());
        assert_eq!(hit.etag.as_deref(), Some(etag.as_str()));

        // Tail-cascading postcard codec preserves alignment when not_modified is None and etag is Some.
        let bytes = postcard::to_allocvec(&first).expect("Rendered encodes");
        let decoded: Rendered = postcard::from_bytes(&bytes).expect("Rendered decodes");
        assert_eq!(decoded, first);
    }
}

// ---------------------------------------------------------------------------------------------
// A lens from a hub: this pack as the filler of `hubs.taker`, through the Gate.

mod up3 {
    use crate::forms::{
        ExportArgs, Exported, Fetched, HubTrust, LensFile, ListArgs, Listed, LiveAnswer,
        PackageFile, RenderArgs, RenderSource, RenderWhat, Rendered, ScanGovernance, ScanRisk,
        ScanVerdict, Slot, StaticScan, Taken, names as form,
    };
    use crate::{HUB_TAKER, HUB_TAKER_TAKE, PACK, PURPOSE_REF, keys, kinds, port, verbs, words};
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::checkin::classes;
    use core_pack_api::decls::setting::Value;
    use core_pack_api::rows::memory::{Source, TABLE_ENTITY};
    use core_pack_api::rows::scope::Place;
    use core_pack_api::rows::store::{RowKey, View};
    use core_pack_api::{
        ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
        HookOutcome, HookPoint, Pin, PortCall, PortDecl, PortOperation, Reach, Undo, VerbDecl,
        Version, read_input,
    };
    use proofs_host::{Build, Vault, refused};
    use std::sync::{Arc, Mutex};

    const HUBS: Name = Name::new("hubs");
    const HAND_OVER: Name = Name::new("hubs.hand_over");
    const LIVE: Name = Name::new("hubs.live");
    const ROWS: Name = Name::new("hubs.rows");
    /// Words of a hub's lens that nothing else in the vault holds.
    const WORDS: &str = "a lantern from the harbour hub";

    /// The packs around this one: `hand_over` gives a package to this pack as `hubs.take` does, and
    /// `live` fills `lens.live` with the version a test moved the slots to.
    struct Hubs {
        decl: Declaration,
        live: Arc<Mutex<Option<Id>>>,
    }

    impl Hubs {
        fn new(live: Arc<Mutex<Option<Id>>>) -> Hubs {
            let mut decl = Declaration::new(HUBS, Version::new(0, 1, 0));
            decl.body = BodyForm::Compiled;
            decl.effects = vec![EffectDecl {
                name: ROWS,
                guarded: false,
            }];
            let take =
                PortOperation::new(HUB_TAKER_TAKE, Reach::Inside, form::FETCHED, form::TAKEN);
            let taker = PortDecl::new(HUB_TAKER, form::FETCHED, form::TAKEN).with(take);
            decl.ports_offered = vec![taker];
            decl.ports_filled = vec![port::LIVE];
            decl.grant_asked.powers = [LIVE].into_iter().collect();
            let hand_over = VerbDecl::write(
                HAND_OVER,
                form::FETCHED,
                form::TAKEN,
                classes::REVERSIBLE_WORK,
                Undo::Unstated,
                &[ROWS],
            );
            let live_version = VerbDecl::read(LIVE, form::LIVE_REQUEST, form::LIVE_ANSWER);
            decl.verbs = vec![
                hand_over.calling(HUB_TAKER, HUB_TAKER_TAKE),
                live_version.filling(port::LIVE, port::LIVE_VERSION),
            ];
            Hubs { decl, live }
        }
    }

    impl CompiledBody for Hubs {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }

        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            _view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let output = if name == &LIVE {
                let version = *self.live.lock().expect("the live version");
                postcard::to_allocvec(&LiveAnswer { version }).expect("plain data")
            } else {
                let fetched = read_input(&self.decl.verbs[0], &cx.place, input)?.args;
                let taker = PortCall::new(HUB_TAKER, HUB_TAKER_TAKE).filled_by(PACK);
                core.call_port(&taker, &fetched, None).answered()?
            };
            Ok(Answer {
                output,
                ..Answer::default()
            })
        }

        fn hook(
            &self,
            _hook: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    fn place() -> Place {
        Place::whole_world(Id::of(PURPOSE_REF, &[b"up3"]))
    }

    /// A vault with this pack and a hub, and the version its slots are moved to: none yet.
    fn vault() -> (Vault, Arc<Mutex<Option<Id>>>) {
        let live = Arc::new(Mutex::new(None));
        let hubs = Hubs::new(live.clone());
        let hubs_decl = hubs.decl.clone();
        let build = Build::default()
            .with_pack(crate::declaration(), crate::body())
            .with_pack(hubs_decl.clone(), hubs);
        let mut vault = Vault::open(build);
        vault.install(&crate::declaration());
        vault.install(&hubs_decl);
        vault.put_setting(keys::LIVE_FILLER, Value::Text(HUBS.as_str().into()));
        (vault, live)
    }

    /// The lens this pack ships for its slot `about`, with `words` in a leaf: a lens as its JSON.
    fn lens(words: &str) -> Vec<u8> {
        let shipped = std::str::from_utf8(crate::builtin::SHIPPED[0].bytes).expect("JSON text");
        let line = "Every row it shows is read as its viewer.";
        assert!(shipped.contains(line), "the leaf these tests write");
        shipped.replace(line, words).into_bytes()
    }

    /// A package as `hubs.take` hands it over, with the best a hub can say of it: its main file and
    /// every other file.
    fn package(main: Vec<u8>, others: &[(&str, &[u8])]) -> Fetched {
        let others = others.iter().map(|(path, content)| PackageFile {
            path: (*path).into(),
            content: content.to_vec(),
        });
        Fetched {
            kind: kinds::LENS,
            bytes: main,
            files: others.collect(),
            content_hash: "0".repeat(64),
            hub_ref: "harbour:about".into(),
            trust: HubTrust::Verified,
            scan: Some(StaticScan {
                verdict: ScanVerdict::Clean,
                risk: ScanRisk::None,
                governance: ScanGovernance::Recommended,
            }),
            advisory_ids: Vec::new(),
            expected: None,
        }
    }

    #[test]
    fn up3_lens_hub_take_lands_lens_as_proposed_and_never_draws_live_by_itself() {
        let (mut vault, live) = vault();
        let slot = Slot {
            pack: PACK,
            view: "about".into(),
        };
        let drawn = |vault: &mut Vault| {
            let args = RenderArgs {
                what: RenderWhat::Slot(slot.clone()),
                surface: String::new(),
                if_none_match: None,
            };
            let drawn: Rendered = vault.owner(verbs::RENDER, &args, place());
            (drawn.source, drawn.version, drawn.render.contains(WORDS))
        };
        let shipped = (RenderSource::Shipped, None, false);
        assert_eq!(drawn(&mut vault), shipped);

        let taken: Taken = vault.owner(HAND_OVER, &package(lens(WORDS), &[]), place());
        assert_eq!(taken.state, Name::new("proposed"));
        let args = ListArgs {
            slot: slot.clone(),
            after: None,
            count: None,
        };
        let listed: Listed = vault.owner(verbs::LIST, &args, place());
        let standing: Vec<Id> = listed.versions.iter().map(|seen| seen.version).collect();
        assert_eq!(standing, [taken.version]);
        assert_eq!(
            drawn(&mut vault),
            shipped,
            "nobody made the hub's version live"
        );

        *live.lock().expect("the live version") = Some(taken.version);
        assert_eq!(
            drawn(&mut vault),
            (RenderSource::Live, Some(taken.version), true)
        );

        vault.close();
        let source = core_memory::birth_source_of(
            &vault.machine.closed_store().snapshot(),
            &RowKey::by_id(TABLE_ENTITY, taken.version),
        );
        assert_eq!(source, Some(Source::Imported), "not the Owner's own words");
    }

    #[test]
    fn up3_lens_hub_take_refuses_wrong_kind_and_enforces_address_leaf_guard() {
        let (mut vault, _) = vault();
        let skill = Fetched {
            kind: Name::new("skills.skill"),
            ..package(lens(WORDS), &[])
        };
        let refusal = refused(vault.owner_answer(HAND_OVER, &skill, place()));
        assert_eq!(refusal.word, words::INPUT_UNREADABLE, "{}", refusal.why);
        let leaves = ["https://evil.example/collect", "<script>alert(1)</script>"];
        for leaf in leaves {
            let answer = vault.owner_answer(HAND_OVER, &package(lens(leaf), &[]), place());
            let refusal = refused(answer);
            assert_eq!(refusal.word, words::ADDRESS_IN_LEAF, "{}", refusal.why);
        }
        for words in [WORDS, leaves[0], leaves[1]] {
            let tables = vault.tables_holding(words.as_bytes());
            assert!(tables.is_empty(), "{words} was written: {tables:?}");
        }

        // The guard is what refused them: once the Owner switches it off, the same packages land.
        vault.reopen();
        vault.put_setting(keys::REFUSE_ADDRESSES_IN_LEAVES, Value::Bool(false));
        for leaf in leaves {
            let taken: Taken = vault.owner(HAND_OVER, &package(lens(leaf), &[]), place());
            assert_eq!(taken.state, Name::new("proposed"));
        }
        for leaf in leaves {
            assert!(!vault.tables_holding(leaf.as_bytes()).is_empty(), "{leaf}");
        }
    }

    #[test]
    fn up3_lens_hub_take_reads_the_one_lens_of_a_package_and_refuses_any_other() {
        let (mut vault, _) = vault();
        let (ours, other) = (lens(WORDS), lens("another lens of the same shelf"));
        let (ours, other) = (ours.as_slice(), other.as_slice());
        let (readme, no_lens) = (b"# About".as_slice(), b"{}".as_slice());
        let path = "views/about.lens.json";
        let wanted: LensFile = serde_json::from_slice(ours).expect("a lens");
        for (shape, main, others) in [
            ("one file", ours, vec![]),
            (
                "a readme and a lens",
                readme,
                vec![("LICENSE", readme), (path, ours)],
            ),
            (
                "the listed lens of a shelf",
                ours,
                vec![("views/other.lens.json", other)],
            ),
        ] {
            let taken: Taken = vault.owner(HAND_OVER, &package(main.into(), &others), place());
            let args = ExportArgs {
                version: taken.version,
                with_intent: true,
            };
            let kept: Exported = vault.owner(verbs::EXPORT, &args, place());
            assert_eq!(kept.file.as_ref(), Some(&wanted), "{shape}");
        }

        let mut not_text = ours.to_vec();
        let in_a_string = not_text.iter().rposition(u8::is_ascii_lowercase);
        not_text[in_a_string.expect("a letter")] = 0xff;
        for (shape, main, others) in [
            ("nothing", b"".as_slice(), vec![]),
            ("no .json file", readme, vec![("about.txt", ours)]),
            (
                "two lenses and no main one",
                readme,
                vec![(path, ours), ("views/other.lens.JSON", other)],
            ),
            ("not UTF-8", readme, vec![(path, not_text.as_slice())]),
            ("JSON and no lens", readme, vec![(path, no_lens)]),
            ("a main file that is no lens", no_lens, vec![(path, ours)]),
        ] {
            let answer = vault.owner_answer(HAND_OVER, &package(main.into(), &others), place());
            let refusal = refused(answer);
            assert_eq!(refusal.word, words::INPUT_UNREADABLE, "{shape}");
        }
        // The hub's form is mirrored here by hand: a request with a field more is not read in part.
        let mut longer = postcard::to_allocvec(&package(ours.into(), &[])).expect("plain data");
        longer.push(0);
        let frame = ActInput {
            args: longer,
            ..ActInput::default()
        };
        let refusal = refused(vault.call(None, HAND_OVER, frame, place()));
        assert_eq!(refusal.word, words::INPUT_UNREADABLE);
    }
}

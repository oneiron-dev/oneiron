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
    declaration_pin::holds(&[crate::declaration()], "0.3.0 ae3e748a299c5d8f0c166fd541e81959e641f20db6a0551a4f3c16dd491386db");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

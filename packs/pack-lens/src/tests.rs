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

    #[test]
    fn a_text_over_the_setting_is_refused_with_the_word_of_a_bound_and_passes_under_a_wider_one() {
        let long = file(vec![leaf("a", &"x".repeat(300), None)], &[]);
        let tight = WireBounds { text_max: 200, ..WireBounds::TODAY };
        let refusal = check(&long, &tight, true).err().expect("a text over the bound in force");
        assert_eq!(refusal.word, words::OVER_BOUND);
        assert!(refusal.why.contains("lens.text_max"), "{}", refusal.why);
        assert!(check(&long, &WireBounds::TODAY, true).is_ok());
    }

    proptest! {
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
        fn a_leaf_with_an_address_is_refused_only_while_the_guard_is_on(before in "[a-z ]{0,12}", after in "[a-z ]{0,12}", mark in prop::sample::select(vec!["http://", "HTTPS://", "javascript:", "<SCRIPT", "fetch(", "data:"])) {
            let with_mark = file(vec![leaf("a", &[before.as_str(), mark, after.as_str()].concat(), None)], &[]);
            let refusal = check(&with_mark, &WireBounds::TODAY, true).err();
            prop_assert_eq!(refusal.as_ref().map(|refusal| refusal.word.clone()), Some(words::ADDRESS_IN_LEAF));
            prop_assert!(refusal.is_some_and(|refusal| refusal.why.contains("lens.refuse_addresses_in_leaves")));
            prop_assert!(check(&with_mark, &WireBounds::TODAY, false).is_ok());
            let plain = file(vec![leaf("a", &[before, after].concat(), None)], &[]);
            prop_assert!(check(&plain, &WireBounds::TODAY, true).is_ok());
        }
    }
}

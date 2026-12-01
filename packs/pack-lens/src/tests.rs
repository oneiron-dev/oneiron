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

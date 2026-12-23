//! The tag slot beside the pack that serves it. The forms of `model.tag` and `model.offers` are that pack's own, from
//! the crate `forms-model-call`, which keeps their bytes. What this pack still spells of it are names: the two verbs
//! it calls and the purpose it binds by.

#[test]
fn the_verbs_and_the_purpose_of_the_tag_slot_are_named_as_the_pack_that_serves_it_names_them() {
    assert_eq!(
        (
            pack_model_routing::verbs::TAG,
            pack_model_routing::verbs::OFFERS
        ),
        (
            pack_tagging::theirs::MODEL_TAG,
            pack_tagging::theirs::MODEL_OFFERS
        ),
        "the two verbs' names"
    );
    assert_eq!(pack_tagging::theirs::TAG_PURPOSE, "tag", "the purpose");
}

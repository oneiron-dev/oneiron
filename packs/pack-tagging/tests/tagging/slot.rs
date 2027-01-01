use pack_model_routing::verbs;
use pack_tagging::theirs;

#[test]
fn the_verbs_and_the_purpose_of_the_tag_slot_are_named_as_the_pack_that_serves_it_names_them() {
    assert_eq!(theirs::MODEL_TAG, verbs::TAG);
    assert_eq!(theirs::MODEL_OFFERS, verbs::OFFERS);
    assert_eq!(theirs::TAG_PURPOSE, "tag");
}

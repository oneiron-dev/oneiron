//! The declaration, checked alone: it validates beside the core's own, and its pin does not move.
use crate::*;
use core_pack::{CORE, put_together, validate};
use core_pack_api::{Declaration, Version};

#[test]
fn the_declaration_validates_and_every_name_it_uses_resolves() {
    let d = declaration();
    validate(&d).expect("the declaration validates");
    put_together(&Declaration::new(CORE, Version::new(0, 0, 1)), &[d.clone()]).expect("it joins the core's own declaration");
    assert_eq!(d.pin(), declaration().pin(), "the pin is stable");
}

#[test]
fn the_rules_that_come_with_the_pack_are_shipped_by_their_hash_bytes_unchanged() {
    let d = declaration();
    let file = d.files.iter().find(|file| file.path == "rules_seed_v1.json").expect("the rules are a declared file");
    assert_eq!(file.hash, core_pack_api::ContentHash::of(RULES_SEED));
}

//! The pack's own tests of its declaration and its pure rules that join several modules.

use crate::*;
use core_pack::validate;
use core_pack_api::Declaration;

#[test]
fn the_declaration_validates_and_the_body_is_pinned_to_it() {
    let decl = declaration();
    validate(&decl).expect("the browser pack's declaration validates");
    assert_eq!(core_pack_api::CompiledBody::pin(&body()), decl.pin());
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
}

mod the_verb_of_a_click {
    use crate::effect_class::{EFFECT_CLASSES, EFFECT_PAY, EFFECT_SEND, EFFECT_UNKNOWN, effect_class_on};
    use crate::press::{Control, STRICTEST_FIRST, class_of_click, class_of_press_verb, press_verb_of, verb_of_click};
    use crate::verbs;
    use proptest::prelude::*;

    fn rank(class: &str) -> usize {
        STRICTEST_FIRST.iter().position(|c| *c == class).expect("one of the five classes")
    }

    /// Names made of the words the rule knows and of words it does not, in any order and case.
    fn a_name() -> impl Strategy<Value = String> {
        let word = prop_oneof![Just("pay"), Just("Send"), Just("DELETE"), Just("publish"), Just("sign"), Just("in"), Just("submit"), Just("help"), Just("next"), Just("row"), Just("")];
        proptest::collection::vec(word, 0..5).prop_map(|words| words.join(" "))
    }

    fn a_listing() -> impl Strategy<Value = Option<Option<&'static str>>> {
        prop_oneof![Just(None), Just(Some(None)), proptest::sample::select(EFFECT_CLASSES.to_vec()).prop_map(|class| Some(Some(class))), Just(Some(Some("browser.not_a_class")))]
    }

    proptest! {
        /// Money and logins stand behind a click: whatever is listed for a control and wherever the box is signed
        /// in, a control whose name gives a class is never clicked under `browser.act` and never under a verb of a
        /// weaker class than its name gives.
        #[test]
        fn a_classed_control_never_goes_under_a_weaker_verb(name in a_name(), listed in a_listing(), signed_in: bool, unlisted_asks: bool, paying: bool) {
            let address = if paying { "https://shop.example/checkout" } else { "https://shop.example/account" };
            let control = Control { name: &name, address: Some(address), listed, signed_in, unlisted_asks };
            let got = class_of_click(&control).expect("within the ceiling");
            if let Some(named) = effect_class_on(&name, Some(address)).expect("within the ceiling") {
                let got = got.expect("a classed control has a class");
                prop_assert!(rank(got) <= rank(named), "{name:?} is {named} by its name and went as {got}");
                prop_assert_eq!(verb_of_click(&control).expect("within the ceiling"), Some(press_verb_of(got)));
            }
            // A listing with a word this crate does not know is the strictest.
            if listed == Some(Some("browser.not_a_class")) {
                prop_assert_eq!(got, Some(EFFECT_PAY));
            }
        }

        /// A control that cannot be classed and is not listed asks only where the Owner's rule says so: on a
        /// signed-in origin with the rule at `ask` it is of the strictest class, else of none.
        #[test]
        fn a_control_with_no_name_is_the_strictest_on_a_signed_in_origin_unless_the_owner_said_act(blank in "[ \t]{0,4}", signed_in: bool, unlisted_asks: bool) {
            let control = Control { name: &blank, address: Some("https://shop.example/account"), listed: None, signed_in, unlisted_asks };
            let got = class_of_click(&control).expect("within the ceiling");
            if signed_in && unlisted_asks {
                prop_assert_eq!(got, Some(EFFECT_UNKNOWN));
                prop_assert_eq!(verb_of_click(&control).expect("within the ceiling"), Some(verbs::PRESS_PAY));
            } else {
                prop_assert_eq!(got, None);
            }
        }
    }

    #[test]
    fn each_class_has_one_press_verb_and_a_send_on_a_page_of_payment_is_pay() {
        for class in STRICTEST_FIRST {
            assert_eq!(class_of_press_verb(&press_verb_of(class)), Some(class));
        }
        assert_eq!(class_of_press_verb(&verbs::ACT), None);
        let confirm = |address| class_of_click(&Control { name: "Confirm", address: Some(address), listed: None, signed_in: false, unlisted_asks: true }).expect("within the ceiling");
        assert_eq!((confirm("https://shop.example/account"), confirm("https://shop.example/checkout")), (Some(EFFECT_SEND), Some(EFFECT_PAY)));
    }
}

#[test]
fn every_word_the_body_refuses_with_and_every_key_it_reads_is_declared() {
    let decl = declaration();
    for word in words::ERROR_WORDS.iter().chain(words::RECEIPT_WORDS) {
        assert!(decl.words.error_words.contains(word) || decl.words.receipt_words.contains(word), "{word}");
    }
    for key in [keys::SIGNED_IN_UNLISTED_EFFECT, keys::MASK_SECRET_FIELDS, keys::PERSON_HOLDS_KEEPS_SCREEN, keys::STEP_PICTURE, keys::ENGINE_FIRST] {
        assert!(decl.keys.iter().any(|declared| declared.name == key), "{key}");
    }
    // Count risky settings only among the pack's own keys.
    let owner_open: std::collections::BTreeSet<_> = decl
        .verbs
        .iter()
        .filter_map(|v| core_pack_api::decls::grant::owner_open_key(v.name.as_str()))
        .collect();
    let risky: Vec<_> = decl
        .keys
        .iter()
        .filter(|key| !owner_open.contains(&key.name))
        .filter(|key| key.set_by == core_pack_api::decls::setting::SetBy::Risky)
        .map(|key| key.name.clone())
        .collect();
    assert_eq!(risky, [keys::SIGNED_IN_UNLISTED_EFFECT, keys::MASK_SECRET_FIELDS, keys::PERSON_HOLDS_KEEPS_SCREEN]);
    assert!(decl.words.role_presets.iter().all(|preset| !preset.powers.contains(&verbs::PRESS_PAY)));
}

/// What the declaration says of an undo is true: a send and a publication at a site are one-way, like the delete
/// and the payment; listing a site action states no undo (it cannot bring back "not listed").
#[test]
fn a_press_that_sends_or_publishes_is_declared_one_way_and_a_site_action_states_no_undo() {
    let decl = declaration();
    let undo = |verb: &core_pack_api::base::register::Name| match &decl.verbs.iter().find(|declared| &declared.name == verb).expect("declared").access {
        core_pack_api::Access::Write { undo, .. } => undo.clone(),
        core_pack_api::Access::Read => panic!("{verb} is a write"),
    };
    for verb in [verbs::PRESS_SEND, verbs::PRESS_PUBLISH, verbs::PRESS_DESTRUCTIVE, verbs::PRESS_PAY] {
        assert_eq!(undo(&verb), core_pack_api::Undo::OneWay, "{verb}");
    }
    assert_eq!(undo(&verbs::SITE_ACTION_PUT), core_pack_api::Undo::Unstated);
    // An offer of a takeover leaves its reason and a shown item behind: it names no undo. A take is undone by the
    // release that hands the guest back.
    assert_eq!(undo(&verbs::TAKEOVER_OFFER), core_pack_api::Undo::Unstated);
    assert_eq!(undo(&verbs::TAKEOVER_TAKE), core_pack_api::Undo::ByVerb { verb: verbs::TAKEOVER_RELEASE });
}

/// Every word a body refuses with is declared. The words are read from the bodies' own text (each
/// `Refusal::new(words::..)`), not from the list they are checked against, so a refusal with a word that was not
/// added to the list fails here.
#[test]
fn every_word_a_refusal_in_the_bodies_names_is_among_the_declared_error_words() {
    let word_of = |text: &str| text.chars().take_while(|c| c.is_ascii_uppercase() || *c == '_').collect::<String>();
    let list = include_str!("lib.rs").split("pub const ERROR_WORDS: &[Name] = &[").nth(1).and_then(|rest| rest.split("];").next()).expect("the list of error words");
    let declared: Vec<&str> = list.split(|c: char| !(c.is_ascii_uppercase() || c == '_')).filter(|word| !word.is_empty()).collect();
    let mut refused_with = std::collections::BTreeSet::new();
    for body in [include_str!("body/mod.rs"), include_str!("body/page.rs"), include_str!("body/seat.rs")] {
        refused_with.extend(
            body.split("Refusal::new(")
                .skip(1)
                .filter_map(|rest| rest.trim_ascii_start().strip_prefix("words::"))
                .map(word_of),
        );
    }
    assert!(refused_with.len() >= 20, "the bodies' refusals were found: {refused_with:?}");
    for word in &refused_with {
        assert!(declared.contains(&word.as_str()), "a body refuses with {word}, which the list of error words does not hold");
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 efc48cd7c9234b245c09cee1a49a40273412e0dece122983a7c2a6ef4c30d895",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

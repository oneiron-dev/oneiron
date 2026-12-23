//! The pack's own tests of its declaration, run alone (`cargo test -p pack-maker-feedback --lib`). The pure rules
//! are tested in their own modules; the pack in a real vault, through the Gate, under `tests/`.

use crate::*;
use core_pack::validate;
use core_pack_api::decls::setting::SetBy;
use core_pack_api::{Access, CompiledBody, Declaration, Undo};

#[test]
fn the_declaration_validates_and_the_body_is_pinned_to_it() {
    let decl = declaration();
    validate(&decl).expect("the pack's declaration validates");
    assert_eq!(body().pin(), decl.pin());
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    for word in words::ERROR_WORDS.iter().chain(words::RECEIPT_WORDS) {
        assert!(word.as_str().starts_with("feedback."), "{word} sits under the pack's name");
    }
}

/// The brief's ruling (a) for the keys this build declares: the plain connection stands before a secret leaving
/// and is risky; the inbox's keys are normal.
#[test]
fn the_key_before_a_secret_leaving_is_risky_and_no_other() {
    let decl = declaration();
    // Check the pack's own keys; the verb keys are tested separately.
    let owner_open: std::collections::BTreeSet<_> = decl
        .verbs
        .iter()
        .filter_map(|v| core_pack_api::decls::grant::owner_open_key(v.name.as_str()))
        .collect();
    let own_keys = decl
        .keys
        .into_iter()
        .filter(|k| !owner_open.contains(&k.name));
    let risky: Vec<_> = own_keys
        .filter(|key| key.set_by == SetBy::Risky)
        .map(|key| key.name)
        .collect();
    assert_eq!(risky, vec![keys::SEND_PLAIN_HTTP]);
}

/// Every verb that sends is an outbound send that says it cannot be undone, so it asks unless the Owner said
/// otherwise; the two entries only the core calls are never a caller's.
#[test]
fn every_sending_verb_is_a_one_way_outbound_send() {
    let decl = declaration();
    for name in [verbs::SEND, verbs::RETRY, verbs::INTERVIEW_SETTLE] {
        let verb = decl.verbs.iter().find(|v| v.name == name).expect("declared");
        assert!(matches!(&verb.access, Access::Write { class, undo: Undo::OneWay } if class.as_str() == "checkin.class.outbound_send"), "{name}");
        assert_eq!(verb.on_outcome, Some(verbs::SEND_SETTLE), "{name}");
    }
    // The gate's sentence 9, money leaving: no verb of the pack pays.
    assert!(decl.verbs.iter().all(|verb| verb.money.is_none()), "no verb pays");
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.3.0 3ff6e0413113ecf86ff8991a726dfc0aa8c270ac2c56b1b7f6f726de159ca8aa",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

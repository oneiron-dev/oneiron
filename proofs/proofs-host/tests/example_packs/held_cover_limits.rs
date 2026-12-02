//! What ONE yes to a held act does NOT cover below it (ruling R1 of the Gate's chain, as the chief ruled it on the
//! second reading of HELD ACTS IN DEPTH), through the base host in a rooted vault with the packs of
//! [`super::model_hub`]: a row edited between the ask and the yes, an act reached through a verb of another pack
//! that went with no ask, money held under the yes beyond the ask's amount (the held act's own hold counted), and a
//! row changed since the ask that the run puts again. Each asks again, and nothing is served before its own yes. A
//! fill bound to a row whose content is the content at the ask goes under the yes.

use super::home;
use super::model_hub::{Ask, Reply, asker, hub, serving};
use core_gate::types::CallAnswer;
use core_pack_api::base::register::Name;
use proofs_host::{Build, LetIn, Vault};

/// A rooted vault with the caller, the hub and the filler `server`, and a member.
fn vault() -> (Vault, LetIn) {
    let (filler, body) = serving::filler("server", false);
    let build = Build::default().with_pack(asker::declaration(), asker::body()).with_pack(hub::declaration(), hub::body()).with_pack(filler.clone(), body);
    let mut vault = Vault::open(build);
    for declaration in [hub::declaration(), filler, asker::declaration()] {
        vault.install(&declaration);
    }
    let bea = vault.let_in("Bea", Some(home()));
    (vault, bea)
}

fn ask(verb: Name, text: &str) -> Ask {
    Ask { verb, filler: Name::new("server"), text: text.into() }
}

/// The requests the filler served (read after a close; the vault is opened again).
fn served(vault: &mut Vault) -> u64 {
    let count = vault.rows_of::<u64>(&serving::served("server")).into_iter().sum();
    vault.reopen();
    count
}

/// Bea writes her draft and calls the hub's one-way send of it: the send is held for its own ask.
fn draft_and_send(vault: &mut Vault, bea: &LetIn, text: &str) {
    let _: Reply = vault.done_by(Some(bea.key), hub::DRAFT, &ask(hub::SERVE, text), home());
    let answer = vault.call_as(&bea.key, hub::SEND_DRAFT, &ask(hub::SERVE, text), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the send waits for its ask: {answer:?}");
    assert_eq!(vault.open_asks().len(), 1, "one ask: the send");
}

/// R1, "the same bound row and revision", with a row bound under the cover: the held send's call names the draft's
/// row as the row its run binds (`ActInput::binds`, need BOUND-KEYS), and its body fills the port BOUND to that row
/// (`BoundEnvelope::of_row`) as it stood at the ask. The fill goes under the yes: one ask, one request served.
#[test]
fn a_fill_bound_to_a_row_as_it_stood_at_the_ask_goes_under_the_yes_and_is_served_once() {
    let (mut vault, bea) = vault();
    let _: Reply = vault.done_by(Some(bea.key), hub::DRAFT, &ask(hub::SERVE, "a gannet"), home());
    let answer = vault.call(Some(bea.key), hub::SEND_DRAFT, super::held_bound_keys::naming_the_draft("a gannet"), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the send waits for its ask: {answer:?}");
    vault.confirm_the_one_open_ask();
    assert!(vault.open_asks().is_empty(), "no second ask for the bound fill");
    assert_eq!(served(&mut vault), 1, "one request served for one yes");
}

/// Bea writes her draft and calls the hub's one-way `MARK_AND_SEND`: held for its own ask.
fn draft_and_mark_and_send(vault: &mut Vault, bea: &LetIn, text: &str) {
    let _: Reply = vault.done_by(Some(bea.key), hub::DRAFT, &ask(hub::SERVE, text), home());
    let answer = vault.call_as(&bea.key, hub::MARK_AND_SEND, &ask(hub::SERVE, text), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the send waits for its ask: {answer:?}");
}

/// The reading of c-gate-10, its row line 19: the draft is EDITED between the ask and the yes; after the yes an act
/// of the run puts it again and keeps the edit (`MARK`), and the send binds its fill to that last put. The content
/// sent is not the content shown at the ask: a second ask, nothing served.
#[test]
fn a_draft_edited_before_the_yes_and_put_again_by_the_run_is_not_sent_under_that_yes() {
    let (mut vault, bea) = vault();
    draft_and_mark_and_send(&mut vault, &bea, "a gannet");
    let _: Reply = vault.done_by(Some(bea.key), hub::DRAFT, &ask(hub::SERVE, "a skua"), home());
    vault.confirm_the_one_open_ask();
    assert_eq!(vault.open_asks().len(), 1, "the changed send asks again");
    assert_eq!(served(&mut vault), 0, "nothing served under the yes to the earlier draft");
}

/// The reading's LOW 26, the walk "a row the run itself puts after the yes": nobody edits the draft, the run puts it
/// again after the yes (`MARK`) and the send binds its fill to that put. The held call named the draft
/// (`ActInput::binds`) and no other act changed it between the ask and the yes: the fill goes under the yes, one
/// ask, one request served.
#[test]
fn a_draft_the_run_itself_puts_again_after_the_yes_goes_under_the_yes_when_no_other_act_changed_it() {
    let (mut vault, bea) = vault();
    let _: Reply = vault.done_by(Some(bea.key), hub::DRAFT, &ask(hub::SERVE, "a gannet"), home());
    let answer = vault.call(Some(bea.key), hub::MARK_AND_SEND, super::held_bound_keys::naming_the_draft("a gannet"), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the send waits for its ask: {answer:?}");
    vault.confirm_the_one_open_ask();
    assert!(vault.open_asks().is_empty(), "no second ask for the fill bound to the run's own put");
    assert_eq!(served(&mut vault), 1, "one request served for one yes");
}

/// The reading's LOW 26, the walk "edit and edit back": the draft is edited and edited back between the ask and the
/// yes (the same content, a new revision); the send's fill bound to it asks again (the ask carried no row).
#[test]
fn a_draft_edited_and_edited_back_between_the_ask_and_the_yes_asks_again() {
    let (mut vault, bea) = vault();
    draft_and_send(&mut vault, &bea, "a gannet");
    let _: Reply = vault.done_by(Some(bea.key), hub::DRAFT, &ask(hub::SERVE, "a skua"), home());
    let _: Reply = vault.done_by(Some(bea.key), hub::DRAFT, &ask(hub::SERVE, "a gannet"), home());
    vault.confirm_the_one_open_ask();
    assert_eq!(vault.open_asks().len(), 1, "the fill asks again");
    assert_eq!(served(&mut vault), 0, "nothing served under the first yes");
}

/// The reading's LOW 26, the walk "delete and put again at the same key": between the ask and the yes another act
/// deletes the draft and writes it again with the same words (a new row at the same key); the send's fill bound to
/// it asks again, and nothing is served under the first yes.
#[test]
fn a_draft_deleted_and_put_again_at_the_same_key_between_the_ask_and_the_yes_asks_again() {
    let (mut vault, bea) = vault();
    draft_and_send(&mut vault, &bea, "a gannet");
    let _: Reply = vault.done_by(Some(bea.key), hub::DROP_DRAFT, &ask(hub::SERVE, "a gannet"), home());
    let _: Reply = vault.done_by(Some(bea.key), hub::DRAFT, &ask(hub::SERVE, "a gannet"), home());
    vault.confirm_the_one_open_ask();
    assert_eq!(vault.open_asks().len(), 1, "the fill asks again");
    assert_eq!(served(&mut vault), 0, "nothing served under the first yes");
}

/// The door of the reading's HIGH: the draft is EDITED between the ask and the yes. The send's body then binds its
/// fill to the new revision; the earlier yes does not carry the changed send out: a second ask, nothing served.
#[test]
fn a_draft_edited_between_the_ask_and_the_yes_is_not_sent_under_that_yes() {
    let (mut vault, bea) = vault();
    draft_and_send(&mut vault, &bea, "a gannet");
    let _: Reply = vault.done_by(Some(bea.key), hub::DRAFT, &ask(hub::SERVE, "a skua"), home());
    vault.confirm_the_one_open_ask();
    assert_eq!(vault.open_asks().len(), 1, "the changed send asks again");
    assert_eq!(served(&mut vault), 0, "nothing served under the yes to the earlier draft");
}

/// R1, "its OWN chain" (the chief's ruling): the cover is handed on only from an act it covered or made. The hub's
/// held verb calls the caller's `asker.ask`, a verb of another pack that goes with no ask, whose body calls the
/// hub's one-way attempt: that attempt is reached through an act the yes did not cover, so it asks again, and
/// nothing is served before its own yes.
#[test]
fn an_attempt_reached_through_another_packs_verb_that_went_with_no_ask_asks_again() {
    let (mut vault, bea) = vault();
    let answer = vault.call_as(&bea.key, hub::TAG_VIA_ASKER, &ask(hub::ATTEMPT, "a fulmar"), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the hub's verb waits for its ask: {answer:?}");
    vault.confirm_the_one_open_ask();
    assert_eq!(vault.open_asks().len(), 1, "the attempt below the other pack's verb asks again");
    assert_eq!(served(&mut vault), 0, "nothing served under the first yes");
    for _ in 0..3 {
        if vault.open_asks().is_empty() {
            break;
        }
        vault.confirm_every_open_ask();
    }
    assert_eq!(served(&mut vault), 1, "one request served after the yeses");
}

/// Bea calls the hub's `verb` with an amount on her own line at home (the Owner opened it with a cap of 100): the
/// one-way verb is held for its own ask, and the Owner says yes.
fn held_and_yes(vault: &mut Vault, bea: &LetIn, verb: Name, amount: Option<u64>) {
    let frame = core_pack_api::ActInput { args: postcard::to_allocvec(&ask(hub::NOTE, "a petrel")).expect("plain data"), amount, ..core_pack_api::ActInput::default() };
    let answer = vault.call(Some(bea.key), verb, frame, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the hub's verb waits for its ask: {answer:?}");
    vault.confirm_the_one_open_ask();
}

/// R1's money side, as a SUM that holds the held act's own hold (the chief's word on the reading of c-gate-10, its
/// money line): the held verb holds 10, the amount its ask named, and its body calls two one-way verbs of its own pack
/// that each hold 10. Under the one yes the held act's 10 is already the whole of what the yes named, so the first
/// paid verb below it asks again, and so does the second: one yes lets at most the named 10 leave.
#[test]
fn a_paid_verb_below_a_held_act_whose_own_hold_is_the_amount_of_the_ask_asks_again() {
    let (mut vault, bea) = vault();
    let unit = proofs_host::Unit::new(proofs_host::UnitClass::Credit, hub::CREDIT);
    vault.open_line_with_cap(bea.person, unit, home(), 100);
    held_and_yes(&mut vault, &bea, hub::TAG_PAID, Some(10));
    assert_eq!(vault.open_asks().len(), 1, "the first paid verb asks again");
    vault.confirm_the_one_open_ask();
    assert_eq!(vault.open_asks().len(), 1, "the second paid verb asks again");
    vault.confirm_the_one_open_ask();
    assert!(vault.open_asks().is_empty(), "no fourth ask");
}

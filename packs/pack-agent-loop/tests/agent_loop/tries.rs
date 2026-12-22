//! What the model is sent, and the one rule of the tries: A REQUEST THAT MAY HAVE LEFT IS NEVER SENT AGAIN BY THE
//! LOOP (old `models/media/calls.rs`, FIX 2245). Each try is handed as agent-dispatch hands it (`drive`).

use crate::stand_ins::*;
use core_pack_api::base::register::Name;
use pack_agent_loop::forms::{SeatEnd};
use pack_agent_loop::words;
use pack_model_routing::forms::{HealCount, Named, PaidBy};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn a_program() -> pack_model_routing::forms::SlotAnswer {
    replies("const answer = 4271;")
}

/// The chief's order B1: until a request is journalled before its send (the core's c-sendmark-1), the seat asks
/// no route paid by use: its Grant holds neither paid attempt (red if it asked one), and with only a paid offer no
/// request leaves (today model-routing's walk passes such an offer over as well; the Grant holds when it opens).
#[test]
fn a_paid_offer_is_never_called_and_the_seat_holds_no_paid_power() {
    let powers = pack_agent_loop::declaration().grant_asked.powers;
    for paid in [Name::new("model.attempt.paid"), Name::new("model.attempt.paid.unkept")] {
        assert!(!powers.contains(&paid), "the seat asks no power of {paid}");
    }
    let mut vault = vault_paid_by(a_program, PaidBy::Use);
    let cause = message(&mut vault, "only a paid offer", home());
    let (ended, _) = drive(&mut vault, the_try(&cause));
    assert!(!matches!(ended.end, SeatEnd::Failed { ref word } if word == &words::PROGRAM_NOT_CARRIED), "no reply came: {:?}", ended.end);
    assert_eq!(requests(&mut vault), 0, "a paid offer is never called");
}

/// The chief's order B2 (sentence 4's half): each healed reply is reported to model-routing against the model that
/// wrote it (`model.heal.report`), once its closed part stands, and its count at the run's place reads one reply
/// healed, also after a later try of the ended run.
#[test]
fn a_healed_reply_is_counted_once_against_its_model() {
    let mut vault = vault(|| replies("```ts\nconst healed = 1;\n```"));
    let cause = message(&mut vault, "heal me", home());
    let (ended, next) = drive(&mut vault, the_try(&cause));
    assert_eq!(ended.end, SeatEnd::Failed { word: words::PROGRAM_NOT_CARRIED });
    let (again, _) = drive(&mut vault, next);
    assert_eq!(again.end, ended.end);
    let count: HealCount = vault.owner(pack_model_routing::verbs::HEAL_COUNT, &Named { name: "family/wire".to_string() }, home());
    assert_eq!(count.replies, 1, "{count:?}");
    assert!(count.repairs >= 1, "{count:?}");
}

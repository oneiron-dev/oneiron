//! The declaration and the pure parts of the spine.

use crate::declaration;
use crate::steps::{Half, page_size, step_key};
use core_pack_api::base::fingerprint::{Id, Purpose};

#[test]
fn a_page_is_never_above_its_most_nor_below_one() {
    assert_eq!(page_size(None, 32, 128), 32);
    assert_eq!(page_size(Some(500), 32, 128), 128);
    assert_eq!(page_size(Some(0), 32, 128), 1);
    // A stored 0 for the most reads as 1.
    assert_eq!(page_size(Some(10), 32, 0), 1);
}

use crate::body::run::{replied_from, retry_wait_ms};
use crate::{outside, verbs};
use core_pack_api::decls::grant::powers::READ;
use proptest::prelude::*;

fn model() -> String {
    "family/wire".to_owned()
}

proptest! {
    /// The wait before the next try is one of the key's waits, the last one again past its end (no count ends a
    /// try, LOOP-I5); an empty list waits nothing.
    #[test]
    fn a_retry_waits_one_of_the_keys_waits_and_the_last_again_past_its_end(waits in proptest::collection::vec(0u64..100_000, 0..6), k in 0usize..20) {
        let wait = retry_wait_ms(&waits, k);
        match waits.last() {
            None => prop_assert_eq!(wait, 0),
            Some(last) if k >= waits.len() => prop_assert_eq!(wait, *last),
            Some(_) => prop_assert_eq!(wait, waits[k]),
        }
    }

    /// The keys of one run sort by step, the opened part before the closed one, whatever the numbers.
    #[test]
    fn the_keys_sort_by_step_then_part(a in any::<u64>(), b in any::<u64>()) {
        let run = Id::of(Purpose::new("loop.test.run"), &[b"one"]);
        let (low, high) = (a.min(b), a.max(b));
        prop_assert!(step_key(&run, low, Half::Opened).key < step_key(&run, low, Half::Closed).key);
        if low < high {
            prop_assert!(step_key(&run, low, Half::Closed).key < step_key(&run, high, Half::Opened).key);
        }
    }
}

/// A reply cut before its end is not a whole program: it is kept as a refused step, with no program.
#[test]
fn a_reply_that_did_not_finish_cleanly_keeps_no_program() {
    let replied = replied_from(&["const answer = 1;"], false, model());
    assert!(replied.program.is_none());
    assert!(replied.heal.refusal.is_some());
}

/// Sentence 9's own-row half, on the declaration only: the Grant the pack asks for itself LISTS its own entries and
/// moments, the seat's model call (`model.bind` among them, which writes model-routing's fill rows inside the call),
/// the window's three reads, the report of a heal, and the core's read, and no power that gives a Grant; the pack's own
/// effects are `loop.*`.
#[test]
fn the_packs_own_grant_lists_only_its_entries_its_moments_the_model_call_the_windows_reads_the_heal_report_and_read()
 {
    let d = declaration();
    let allowed: Vec<_> = [
        verbs::SEAT_DESCRIBE,
        verbs::SEAT_RUN,
        verbs::SEAT_NOTE,
        verbs::MOMENT_WAKE,
        verbs::MOMENT_GENERATE,
        verbs::MOMENT_REPLY,
        verbs::MOMENT_REST,
        READ,
        outside::MODEL_HEAL_REPORT,
        outside::RECALL_ASK,
        outside::AGENTDEF_GET,
        outside::BOARD_FRAME_PEEK,
        verbs::TRY,
        verbs::CARRY,
        core_pack_api::decls::grant::powers::WORK,
    ]
    .into_iter()
    .chain(outside::MODEL_CALL_POWERS)
    .collect();
    // One try at the door (`body::one_try`): its entry, the work of one carried call, and the power to enqueue it.
    for power in &d.grant_asked.powers {
        assert!(
            allowed.contains(power),
            "{power} is not a power the pack needs"
        );
        assert!(
            !power.as_str().starts_with("grant."),
            "{power} gives a Grant"
        );
    }
    // Every write of the pack's own writes only `loop.*` rows: its effects are its own.
    assert!(
        d.effects
            .iter()
            .all(|effect| effect.name.as_str().starts_with("loop.") && !effect.guarded)
    );
}

mod replay_rules {

    use crate::replay::{CallMet, replayed};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use proptest::prelude::*;

    fn run(n: u8) -> Id {
        Id::of(Purpose::new("loop.test.run"), &[&[n]])
    }

    proptest! {}

    #[test]
    fn a_program_whose_calls_all_answer_is_not_cut() {
        let act = Id::of(Purpose::new("loop.test.act"), &[b"a"]);
        let replayed = replayed(&[CallMet::Answered { act }, CallMet::Refused { act }]);
        assert_eq!(replayed.acts, vec![act, act]);
        assert_eq!(replayed.end, None);
    }
}

mod the_source_of_a_step {

    use core_pack_api::base::fingerprint::{Id, Purpose};

    fn id(n: &[u8]) -> Id {
        Id::of(Purpose::new("loop.test.source"), &[n])
    }
}

/// MED (lib.rs:134, run.rs:271; the lead's rulings A1 and A2): the strict rule is for an unknown outcome only. An
/// outage or a sign-in the provider answered parks; a timeout that started no request (model-routing's own
/// sentences, its `walk.rs` and `attempt.rs`) ends the run landed; a timeout after a send, `model.not_confirmed` and
/// a word this build does not know stay not confirmed; a request the provider cannot take fails.
#[test]
fn only_an_unknown_outcome_is_not_confirmed() {
    use crate::body::run::{AfterRefusal, after_refusal};
    use core_pack_api::base::register::{Name, Refusal};
    let refused =
        |word: &'static str, why: &str| after_refusal(&Refusal::new(Name::new(word), why), true);
    for word in [
        "model.failure.server_error",
        "model.failure.empty",
        "model.failure.auth",
        "model.failure.seat_signed_out",
        "model.failure.rate_limited",
        "model.all_cooling",
    ] {
        assert_eq!(
            refused(word, "the provider answered"),
            AfterRefusal::Parks,
            "{word}"
        );
    }
    for why in [
        "the call's deadline had passed when it was bound: no request was started",
        "the call's deadline has passed: no request was started",
        "every offer of the role rests past the call's deadline",
    ] {
        assert_eq!(
            refused("model.failure.timeout", why),
            AfterRefusal::Lands,
            "{why}"
        );
    }
    // With no wrap there is no deadline to be past: such a timeout parks.
    assert_eq!(
        after_refusal(
            &Refusal::new(
                Name::new("model.failure.timeout"),
                "every offer of the role rests past the call's deadline"
            ),
            false
        ),
        AfterRefusal::Parks
    );
    assert_eq!(
        refused(
            "model.failure.timeout",
            "no offer of the role served; the last one failed (offer-wire: Failed(Timeout))"
        ),
        AfterRefusal::NotConfirmed
    );
    assert_eq!(
        refused(
            "model.not_confirmed",
            "this call was bound before and its binding is not at hand"
        ),
        AfterRefusal::NotConfirmed
    );
    assert_eq!(
        refused("model.a_word_of_a_later_build", ""),
        AfterRefusal::NotConfirmed
    );
    assert_eq!(
        refused("model.failure.invalid_request", ""),
        AfterRefusal::Fails
    );
    assert_eq!(refused("grant.missing_power", ""), AfterRefusal::Fails);
}

proptest::proptest! {
    /// LOW (body/steps.rs:34): a page bounds every text of a closed part: the reply, the program and the speech
    /// by the most bytes of a kept reply, the console by the most shown inline.
    #[test]
    fn a_page_cuts_the_reply_the_program_the_speech_and_the_console_to_their_bounds(text in "[a-z\u{e9}\u{1f600} ]{0,64}", most in 0usize..40) {
        use crate::body::steps::shown_closed;
        use crate::forms::{HealSeen, Replied, StepClosed, StepEnd};
        let heal = HealSeen { trimmed_transport_whitespace: false, stripped_code_fence: false, stripped_exec_wrapper: false, discarded_console_blocks: 0, refusal: None };
        let replied = Replied { model: "a-model".into(), reply: text.clone(), heal, program: Some(text.clone()), speech: Some(text.clone()) };
        let closed = shown_closed(StepClosed { replied: Some(replied), console: text.clone(), acts: Vec::new(), turn: None, end: StepEnd::NotCarried }, most, most / 2);
        let replied = closed.replied.expect("the reply stays");
        for shown in [replied.reply, replied.program.unwrap_or_default(), replied.speech.unwrap_or_default()] {
            proptest::prop_assert!(shown.len() <= most, "{} bytes past {most}", shown.len());
        }
        proptest::prop_assert!(closed.console.len() <= most / 2);
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &crate::declarations(),
        "0.1.0 c47c1e79c24d5c385149210235dbb321682560ab250d0703e421c3f75c854f1f",
    );
}

#[rustfmt::skip]
#[path = "../../declaration_pin.rs"]
mod declaration_pin;

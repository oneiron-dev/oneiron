//! Wire identities, replay boundaries, grants and refusal outcomes.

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
    let replied = replied_from(&["const answer = 1;"], false, "family/wire".into());
    assert!(replied.program.is_none());
    assert!(replied.heal.refusal.is_some());
}

#[test]
fn the_packs_own_grant_lists_only_its_entries_its_moments_the_model_call_the_windows_reads_the_heal_report_and_read()
 {
    let d = declaration();
    let allowed: std::collections::BTreeSet<_> = [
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
        outside::CODEMODE_VIEW,
        outside::CODEMODE_EXECUTE,
        outside::CODEMODE_RESUME,
        outside::NOTES_CREATE,
        outside::NOTES_LIST,
        outside::NOTES_BRIEF_VIEW,
        outside::NOTES_EDIT_REQUEST_ANSWER,
        outside::NOTES_SUGGEST,
        outside::NOTES_EDIT,
        outside::TALK_TURN_POST,
        outside::AGENTDEF_GET,
        outside::AGENTDEF_SEAT_OF,
        outside::FOLD_WINDOW,
        outside::BOARD_FRAME_PEEK,
        outside::TALK_READ_ROOM,
        outside::TALK_READ_TURN,
        outside::TALK_READ_SPAN,
        verbs::TRY,
        verbs::CARRY,
        core_pack_api::decls::grant::powers::WORK,
    ]
    .into_iter()
    .chain(outside::MODEL_CALL_POWERS)
    .collect();
    assert_eq!(d.grant_asked.powers, allowed);
    assert!(
        allowed
            .iter()
            .all(|power| !power.as_str().starts_with("grant."))
    );
    assert!(
        d.effects
            .iter()
            .all(|effect| effect.name.as_str().starts_with("loop.") && !effect.guarded)
    );
}

proptest! {
    #[test]
    fn replay_keeps_exactly_the_settled_prefix(
        extra in prop::collection::vec(any::<bool>(), 0..20),
        step in any::<u64>(),
        call in any::<u32>(),
    ) {
        use crate::replay::{call_id, speech_id, stamp_id, replayed, CallMet};
        use crate::forms::StepEnd;
        let run = Id::of(Purpose::new("loop.test.run"), &[b"replay"]);
        let identity = call_id(&run, step, call);
        let expected = Id::of(Purpose::new("loop.call.id"),
            &[&run.to_stored(), &step.to_be_bytes(), &call.to_be_bytes()]);
        prop_assert_eq!(identity, expected);
        prop_assert_ne!(identity, speech_id(&run, step));
        prop_assert_ne!(speech_id(&run, step), stamp_id(&run, step));
        prop_assert_ne!(identity, call_id(&run, step ^ 1, call));
        prop_assert_ne!(identity, call_id(&run, step, call ^ 1));
        prop_assert_ne!(identity, call_id(&identity, step, call));

        let mut acts = Vec::new();
        let mut met = Vec::new();
        for success in [true, false, true].into_iter().chain(extra) {
            let act = call_id(&run, step, acts.len() as u32);
            acts.push(act);
            met.push(if success { CallMet::Answered {act} } else { CallMet::Refused {act} });
        }
        for split in 0..=acts.len() {
            let mut replay = met.clone();
            let end = (split < acts.len()).then(|| {
                replay[split] = CallMet::RequestChanged;
                StepEnd::Cut { settled: acts[..split].to_vec() }
            });
            let seen = replayed(&replay);
            prop_assert_eq!(seen.acts, &acts[..split]);
            prop_assert_eq!(seen.end, end);
        }
    }
}

#[test]
fn only_an_unknown_outcome_is_not_confirmed() {
    use crate::body::run::{AfterRefusal::*, after_refusal};
    use core_pack_api::base::register::{Name, Refusal};
    let check = |word: &'static str, why: &str, expected| {
        let refusal = Refusal::new(Name::new(word), why);
        for wraps in [false, true] {
            let want = if !wraps && expected == Lands {
                Parks
            } else {
                expected
            };
            assert_eq!(
                after_refusal(&refusal, wraps),
                want,
                "{word}: {why}, wraps={wraps}"
            );
        }
    };
    for word in [
        "model.failure.server_error",
        "model.failure.empty",
        "model.failure.auth",
        "model.failure.seat_signed_out",
        "model.failure.rate_limited",
        "model.all_cooling",
    ] {
        check(word, "the provider answered", Parks);
    }
    for why in [
        "the call's deadline had passed when it was bound: no request was started",
        "the call's deadline has passed: no request was started",
        "every offer of the role rests past the call's deadline",
    ] {
        check("model.failure.timeout", why, Lands);
    }
    check(
        "model.failure.timeout",
        "no offer of the role served; the last one failed (offer-wire: Failed(Timeout))",
        NotConfirmed,
    );
    check(
        "model.not_confirmed",
        "this call was bound before and its binding is not at hand",
        NotConfirmed,
    );
    check("model.a_word_of_a_later_build", "", NotConfirmed);
    for word in ["model.failure.invalid_request", "grant.missing_power"] {
        check(word, "", Fails);
    }
}

proptest! {
    #[test]
    fn a_page_keeps_the_longest_complete_character_prefix(
        text in "[a-zé😀 ]{0,64}", most in 0usize..40,
    ) {
        use crate::body::run::closed_after;
        use crate::body::steps::shown_closed;
        use crate::forms::Replied;
        let mut step = closed_after(Replied {
            model: "a-model".into(),
            reply: text.clone(),
            heal: Default::default(),
            program: Some(text.clone()),
            speech: Some(text.clone()),
        });
        step.console = text.clone();
        let shown = shown_closed(step, most, most / 2);
        let reply = shown.replied.unwrap();
        let prefix = &text[..text.floor_char_boundary(most)];
        prop_assert_eq!(reply.reply, prefix);
        prop_assert_eq!(reply.program.as_deref(), Some(prefix));
        prop_assert_eq!(reply.speech.as_deref(), Some(prefix));
        prop_assert_eq!(shown.console, &text[..text.floor_char_boundary(most / 2)]);
    }
}

/// CM-11: the prompt and the pack's file teach the same calls of the sandbox, and the prompt stays short.
#[test]
fn cm11_loop_wire_teaching_and_pack_md_name_help_and_short_ids() {
    use crate::body::run::WIRE_TEACHING;
    let pack = std::str::from_utf8(declaration::PACK_TEXT).unwrap();
    for text in [WIRE_TEACHING, pack] {
        for taught in [
            "finish(text)",
            "rest()",
            "await verb.name(args)",
            "await help()",
            "await help(\"branch\")",
            "await help(\"verb.name\")",
            "await help({ search: \"words\" })",
            "short model IDs",
        ] {
            assert!(text.contains(taught), "{taught} is not in: {text}");
        }
    }
    assert!(WIRE_TEACHING.len() <= 600, "{}", WIRE_TEACHING.len());
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &crate::declarations(),
        "0.7.0 2bd36c4583c43104aa3f1aa09535344ab367d8030ca45772c1ef04f5e1018843",
    );
}

#[rustfmt::skip]
#[path = "../../declaration_pin.rs"]
mod declaration_pin;

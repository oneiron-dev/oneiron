//! The declaration and the pure parts of the spine.

use crate::declaration;
use crate::steps::{Half, page_size, step_key};
use core_pack_api::base::fingerprint::{Id, Purpose};

#[test]
fn the_declarations_pin_is_stable() {
    assert_eq!(declaration().pin(), declaration().pin());
}

#[test]
fn the_keys_of_one_run_sort_by_step_with_the_opened_part_first() {
    let run = Id::of(Purpose::new("loop.test.run"), &[b"one"]);
    let keys = [
        step_key(&run, 0, Half::Opened),
        step_key(&run, 0, Half::Closed),
        step_key(&run, 1, Half::Opened),
        step_key(&run, 256, Half::Opened),
    ];
    assert!(keys.windows(2).all(|pair| pair[0].key < pair[1].key));
}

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

    /// LOOP-I4 as a property: a console block the model made up, inside a fence or after the speech, is in neither
    /// the program, the speech nor the reply the step keeps.
    #[test]
    fn a_made_up_console_reaches_no_part_of_the_kept_reply(made_up in "[A-Z]{6}-[0-9]{4}", n in 0u32..1000, after_speech in any::<bool>()) {
        let program = format!("const answer = {n};");
        let reply = if after_speech {
            format!("```ts\n{program}\n```\nDone.\n<console>{made_up}</console>")
        } else {
            format!("```ts\n{program}\n<console>\n{made_up}\n</console>\n```")
        };
        let replied = replied_from(&[reply.as_str()], true, model());
        prop_assert_eq!(replied.program.as_deref(), Some(program.as_str()));
        prop_assert_eq!(replied.heal.discarded_console_blocks, 1);
        prop_assert!(!replied.reply.contains(&made_up), "{:?}", replied.reply);
        prop_assert!(!replied.speech.unwrap_or_default().contains(&made_up));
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
    use crate::forms::StepEnd;
    use crate::replay::{CallMet, call_id, replayed, speech_id};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use proptest::prelude::*;

    fn run(n: u8) -> Id {
        Id::of(Purpose::new("loop.test.run"), &[&[n]])
    }

    proptest! {
        /// The same run, step and number give the same call id on every try; another of the three gives another.
        #[test]
        fn a_calls_id_is_the_same_on_every_try_and_differs_for_another_call(r in 0u8..4, step in any::<u64>(), call in any::<u32>(), other in any::<u32>()) {
            prop_assert_eq!(call_id(&run(r), step, call), call_id(&run(r), step, call));
            prop_assume!(other != call);
            prop_assert_ne!(call_id(&run(r), step, call), call_id(&run(r), step, other));
            prop_assert_ne!(call_id(&run(r), step, call), call_id(&run(r.wrapping_add(1)), step, call));
            prop_assert_ne!(speech_id(&run(r), step), call_id(&run(r), step, call));
        }

        /// The first changed call cuts the step with exactly the acts before it; none after it counts.
        #[test]
        fn the_first_changed_call_cuts_the_step_with_the_acts_that_settled_before_it(before in 0usize..6, after in 0usize..6) {
            let act = |n: usize| Id::of(Purpose::new("loop.test.act"), &[&n.to_be_bytes()]);
            let mut met: Vec<CallMet> = (0..before).map(|n| if n % 2 == 0 { CallMet::Answered { act: act(n) } } else { CallMet::Refused { act: act(n) } }).collect();
            met.push(CallMet::RequestChanged);
            met.extend((100..100 + after).map(|n| CallMet::Answered { act: act(n) }));
            let settled: Vec<Id> = (0..before).map(act).collect();
            let replayed = replayed(&met);
            prop_assert_eq!(&replayed.acts, &settled);
            prop_assert_eq!(replayed.end, Some(StepEnd::Cut { settled }));
        }
    }

    #[test]
    fn a_program_whose_calls_all_answer_is_not_cut() {
        let act = Id::of(Purpose::new("loop.test.act"), &[b"a"]);
        let replayed = replayed(&[CallMet::Answered { act }, CallMet::Refused { act }]);
        assert_eq!(replayed.acts, vec![act, act]);
        assert_eq!(replayed.end, None);
    }
}

mod the_source_of_a_step {
    use crate::body::run::source_of;
    use crate::forms::{Cause, ChildStart, MessageClass, RunRef, SeatRun, WakeCarried};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::memory::TABLE_ENTITY;
    use core_pack_api::rows::store::RowKey;

    fn id(n: &[u8]) -> Id {
        Id::of(Purpose::new("loop.test.source"), &[n])
    }

    fn run_woken_by(kind: &'static str, row: RowKey) -> SeatRun {
        let wake = WakeCarried {
            wake: id(b"w"),
            cause: Cause {
                kind: Name::new(kind),
                row,
            },
            class: MessageClass::FollowUp,
            caused_by: id(b"a"),
        };
        SeatRun {
            run: RunRef::OfAgent {
                agent: id(b"a"),
                n: 1,
            },
            id: id(b"r"),
            agent: id(b"a"),
            landed: 0,
            wakes: vec![wake],
            line: None,
            recipe: None,
            wrap_at: None,
            child: None,
            left: None,
        }
    }

    /// As agent-dispatch writes its wake: a task's fact gives the task's entity, any other cause the row itself, a
    /// child its prompt.
    #[test]
    fn a_step_is_written_from_the_row_its_wakes_cause_gives() {
        let task = id(b"task");
        let mut fact_key = task.to_stored().to_vec();
        fact_key.push(b'/');
        fact_key.extend_from_slice(&id(b"fact").to_stored());
        let by_fact = run_woken_by("tasks.fact", RowKey::new(Name::new("tasks.fact"), fact_key));
        assert_eq!(source_of(&by_fact), Some(RowKey::by_id(TABLE_ENTITY, task)));
        let message = RowKey::new(Name::new("memory.record"), vec![1, 2, 3]);
        assert_eq!(
            source_of(&run_woken_by("talk.message", message.clone())),
            Some(message.clone())
        );
        let prompt = RowKey::new(Name::new("memory.record"), vec![9]);
        let child = ChildStart {
            definition: id(b"d"),
            version: 1,
            need: Name::new("review.code"),
            prompt: prompt.clone(),
            narrowing: None,
            parent: None,
        };
        assert_eq!(
            source_of(&SeatRun {
                child: Some(child),
                ..run_woken_by("talk.message", message)
            }),
            Some(prompt)
        );
        // A fact's key too short to hold a task's id names no source: the run fails `loop.no_source`.
        assert_eq!(
            source_of(&run_woken_by(
                "tasks.fact",
                RowKey::new(Name::new("tasks.fact"), vec![0; 10])
            )),
            None
        );
    }
}

/// The reply the step keeps is the text the heal cleaned: a console tag inside a string of the program stays alike
/// in the kept program and the kept reply.
#[test]
fn a_console_tag_inside_a_string_of_the_program_stays_alike_in_the_program_and_the_reply() {
    let program = r#"const tag = "<console>x</console>";"#;
    let replied = replied_from(&[program], true, model());
    assert_eq!(replied.program.as_deref(), Some(program));
    assert!(replied.reply.contains(program), "{:?}", replied.reply);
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

/// LOW (run.rs:128; old `engine_executor/repl/request.rs`, FIX 15011): the opener of a run an event started comes
/// from the wake's class (a task's fact, a digest, a message) with no row key and no clock; a child's run has none.
#[test]
fn the_opener_names_the_wakes_event_and_holds_no_clock_and_no_key() {
    use crate::body::window::wake_line;
    use crate::forms::{Cause, ChildStart, MessageClass, RunRef, SeatRun, WakeCarried};
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::store::RowKey;
    let id = |n: &[u8]| Id::of(Purpose::new("loop.test"), &[n]);
    let woken = |kind: &'static str, class: MessageClass| SeatRun {
        run: RunRef::OfAgent {
            agent: id(b"agent"),
            n: 1,
        },
        id: id(b"run"),
        agent: id(b"agent"),
        landed: 0,
        wakes: vec![WakeCarried {
            wake: id(b"wake"),
            cause: Cause {
                kind: Name::new(kind),
                row: RowKey::new(Name::new(kind), id(b"row").to_stored().to_vec()),
            },
            class,
            caused_by: id(b"agent"),
        }],
        line: None,
        recipe: None,
        wrap_at: None,
        child: None,
        left: None,
    };
    assert_eq!(
        wake_line(&woken("tasks.fact", MessageClass::FollowUp)).as_deref(),
        Some("<turn wake=\"task\" response=\"optional\"/>")
    );
    assert_eq!(
        wake_line(&woken("talk.message", MessageClass::Digest)).as_deref(),
        Some("<turn wake=\"inbox\" response=\"optional\"/>")
    );
    assert_eq!(
        wake_line(&woken("talk.message", MessageClass::Interrupt)).as_deref(),
        Some("<turn wake=\"room\" response=\"optional\"/>")
    );
    let child = ChildStart {
        definition: id(b"definition"),
        version: 1,
        need: Name::new("loop.test_need"),
        prompt: RowKey::new(Name::new("talk.message"), vec![1]),
        narrowing: None,
        parent: None,
    };
    assert_eq!(
        wake_line(&SeatRun {
            child: Some(child),
            ..woken("talk.message", MessageClass::FollowUp)
        }),
        None
    );
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration(), crate::declaration_at_the_door()],
        "0.1.0 c47c1e79c24d5c385149210235dbb321682560ab250d0703e421c3f75c854f1f",
    );
}

#[rustfmt::skip]
#[path = "../../declaration_pin.rs"]
mod declaration_pin;

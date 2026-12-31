//! A run's steps: who reads them, that a request that may have left is never sent again, and what a reply may hold.

use crate::laboratory::*;
use core_pack_api::base::register::Name;
use pack_agent_loop::forms::{
    Projection, SeatEnd, StepEnd, StepPart, StepShown, StepsAsked, StepsShown,
};
use pack_agent_loop::{verbs, words};
use pack_model_routing::forms::{HealCount, Named, PaidBy};
use pack_model_routing::verbs::HEAL_COUNT;
use proofs_host::{holds, refused};

/// The step is shown at the run's place and nowhere else; a console the model made up reaches no row; and the same
/// run after a close makes no second step and no second call of the model.
#[test]
fn a_try_made_again_after_a_close_a_reopen_and_a_tick_makes_no_second_step_and_no_second_model_call()
 {
    let mut l = Loop::open(|_| {
        replies("```ts\nconst answer = 4271;\n<console>\nMADE-UP-CONSOLE\n</console>\n```")
    });
    let cause = l.message("wakes", "wake once");
    let mut run = woken_by(&cause);
    let first = l.drive(&mut run);
    let word = words::PROGRAM_NOT_CARRIED;
    assert_eq!(first, SeatEnd::Failed { word });
    let asked = StepsAsked {
        run: run.id,
        from: 0,
        size: None,
        projection: Projection::Whole,
    };
    let dee = l.v.let_in("Dee", Some(home()));
    let shown: StepsShown = l.v.done_by(Some(dee.key), verbs::STEPS, &asked, home());
    let [
        StepShown::Whole {
            opened: Some(_),
            closed: Some(_),
            ..
        },
    ] = &shown.steps[..]
    else {
        panic!("{shown:?}")
    };
    let cal = l.v.let_in("Cal", Some(elsewhere()));
    let away = refused(l.v.call_as(&cal.key, verbs::STEPS, &asked, home()));
    assert_eq!(away.word.as_str(), "grant.missing_power");
    let shown: StepsShown =
        l.v.done_by(Some(cal.key), verbs::STEPS, &asked, elsewhere());
    assert_eq!((shown.count, shown.steps.len()), (0, 0));

    l.v.reopen();
    l.v.ticks(2);
    assert_eq!(l.drive(&mut run), first);
    assert_eq!(
        (l.sent().len(), l.step_rows().len()),
        (1, 2),
        "the two halves of one step"
    );
    assert!(l.v.tables_holding(b"MADE-UP-CONSOLE").is_empty());
    l.v.reopen();
    let name = "family/a".into();
    let healed: HealCount = l.v.owner(HEAL_COUNT, &Named { name }, home());
    assert!(
        healed.replies == 1 && healed.repairs >= 1,
        "told once against its model"
    );
}

/// A reply that repeats a secret meets the core's scan where the step is written: no row holds it.
#[test]
fn a_reply_that_repeats_a_planted_secret_meets_the_cores_write_time_scan_at_loop_step() {
    // Of the scan's shape, put together here so that no file holds one.
    let planted = ["AK", "IA", "7Q3M", "X9P2", "R4T8", "V6W5"].concat();
    let reply = format!("```ts\nconst found = \"{planted}\";\n```");
    let mut l = Loop::open(move |_| replies(&reply));
    let cause = l.message("wakes", "find the value");
    let word = Name::new("secret.content_holds_a_secret");
    assert_eq!(l.drive(&mut woken_by(&cause)), SeatEnd::Failed { word });
    assert_eq!(l.sent().len(), 1);
    assert!(
        l.step_rows()
            .iter()
            .all(|row| matches!(row.part, StepPart::Opened(_)))
    );
    let rows = l.v.rows_and_reopen();
    let held = |bytes: &[u8]| holds(bytes, planted.as_bytes());
    assert!(
        !rows
            .iter()
            .any(|(key, row)| held(&key.key) || held(&row.body))
    );
}

/// The seat holds no power of a route paid by use, and with only such an offer no request leaves.
#[test]
fn a_paid_offer_is_never_called_and_the_seat_holds_no_paid_power() {
    let powers = pack_agent_loop::declaration().grant_asked.powers;
    for paid in ["model.attempt.paid", "model.attempt.paid.unkept"] {
        assert!(!powers.contains(&Name::new(paid)));
    }
    let answers = Box::new(|_: &_| replies("const answer = 4271;"));
    let mut l = Loop::of(answers, PaidBy::Use, Definitions::Absent);
    let cause = l.message("wakes", "only a paid offer");
    l.drive(&mut woken_by(&cause));
    assert!(l.sent().is_empty());
}

// Guards: a request that may have left must not be paid for or run twice.
#[test]
fn a_request_that_may_have_left_is_never_sent_again() {
    let mut l = Loop::open(|_| replies("const answer = 4271;"));
    let cause = l.message("wakes", "a request that may have left");
    let mut run = woken_by(&cause);
    let dispatch_try = Name::new("dispatch.try");
    let opened: pack_agent_loop::forms::SeatEnded = l.v.owner(dispatch_try.clone(), &run, home());
    assert!(
        matches!(opened.end, SeatEnd::Parked { after_ms: 0, .. }),
        "the first try opens the step and sends nothing: {:?}",
        opened.end
    );
    // A later try than the one the open step names: that try may have sent, and its closing part never landed.
    run.landed = 2;
    let again: pack_agent_loop::forms::SeatEnded = l.v.owner(dispatch_try, &run, home());
    assert_eq!(
        again.end,
        SeatEnd::Failed {
            word: words::NOT_CONFIRMED
        }
    );
    assert!(
        l.sent().is_empty(),
        "the request was not sent again: {} sent",
        l.sent().len()
    );
}

/// Plain-text replies (`reply.program.is_none()`) rest cleanly under a non-agent carrier actor,
/// while Code Mode program replies still end `StepEnd::NotCarried` -> `loop.program_not_carried`.
#[test]
fn native_loop_child_plain_text_reply_rests_under_carrier_actor_while_program_stays_not_carried() {
    let mut plain = Loop::open(|_| replies("rest()\nPlain text answer from child."));
    let cause = plain.message("plain-wake", "answer in plain text");
    let mut run = woken_by(&cause);
    assert_eq!(plain.drive(&mut run), SeatEnd::Ended);
    let asked = StepsAsked {
        run: run.id,
        from: 0,
        size: None,
        projection: Projection::Whole,
    };
    let shown: StepsShown = plain.v.owner(verbs::STEPS, &asked, home());
    let [
        StepShown::Whole {
            opened: Some(_),
            closed: Some(closed),
            ..
        },
    ] = &shown.steps[..]
    else {
        panic!("expected one opened+closed plain-text step: {shown:?}");
    };
    assert_eq!(closed.end, StepEnd::Rested);
    let replied = closed.replied.as_ref().expect("replied present");
    assert_eq!(replied.program, None);
    assert_eq!(replied.reply, "Plain text answer from child.");

    let mut prog = Loop::open(|_| replies("const answer = 4271;"));
    let cause = prog.message("prog-wake", "run code");
    let mut run = woken_by(&cause);
    assert_eq!(
        prog.drive(&mut run),
        SeatEnd::Failed {
            word: words::PROGRAM_NOT_CARRIED
        }
    );
    let asked = StepsAsked {
        run: run.id,
        from: 0,
        size: None,
        projection: Projection::Whole,
    };
    let shown: StepsShown = prog.v.owner(verbs::STEPS, &asked, home());
    let [
        StepShown::Whole {
            opened: Some(_),
            closed: Some(closed),
            ..
        },
    ] = &shown.steps[..]
    else {
        panic!("expected one opened+closed program step: {shown:?}");
    };
    assert_eq!(closed.end, StepEnd::NotCarried);
}

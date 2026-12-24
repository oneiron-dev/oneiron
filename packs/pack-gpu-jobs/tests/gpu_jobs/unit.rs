//! What becomes of an attempt whose host could not make its unit, or cannot say whether it started it.

use crate::laboratory::*;
use core_pack_api::rows::scope::Moment;
use pack_gpu_jobs::declaration::defaults::WRITE_OFF_WAIT_MS;
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{keys, verbs, words};
use proofs_host::refused;

/// What the base host says when systemd 262 refuses the held service of an attempt, as it refused the first card
/// proof's (`hosts/job-unit/README.md`).
const SAID: &str = "`systemd-run --unit=oneiron-job-01ab --slice=oneiron-job-01ab.slice` exited with 1: \
    Failed to start transient path unit: Failed to set unit properties: Invalid argument";

#[test]
fn an_attempt_whose_arm_failed_ends_with_the_backends_words_and_is_never_left_unconfirmed() {
    let (mut vault, scope) = vault(false, None);
    serving(&mut vault);
    scope.fails_to_arm(SAID);
    let order = order(&mut vault, &pin("fails to arm"), world(), |_| {});
    let mut phases = Vec::new();
    let mut first = None;
    for _ in 0..6 {
        passes(&mut vault, 1);
        first = seen(&mut vault, order)
            .attempts
            .first()
            .map(|(_, a)| a.clone());
        phases.extend(first.as_ref().map(|attempt| attempt.phase));
        if first.as_ref().is_some_and(|attempt| attempt.end.is_some()) {
            break;
        }
    }
    let first = first.expect("attempt 1 was launched");
    assert!(!phases.contains(&AttemptPhase::Unconfirmed), "{phases:?}");
    assert_eq!(first.unconfirmed_since, None);
    assert_eq!(first.end, Some(end(words::NEVER_STARTED, None, 0)));
    let ask = |n| OutputAsk {
        order,
        n,
        name: None,
        from: 0,
        len: 0,
    };
    let told: OutputsSeen = vault.owner(verbs::OUTPUT_READ, &ask(1), world());
    assert_eq!(told.said.as_deref(), Some(SAID));

    // The order goes on by its retry rule: attempt 2 starts, with no words of its own.
    passes(&mut vault, 3);
    let read = seen(&mut vault, order);
    assert_eq!(read.state.state, OrderState::Placed { n: 2 });
    assert_eq!(read.attempts[1].1.phase, AttemptPhase::Running);
    let told: OutputsSeen = vault.owner(verbs::OUTPUT_READ, &ask(2), world());
    assert_eq!(told.said, None);
}

#[test]
fn an_exec_the_manager_cannot_answer_is_decided_by_observe_under_a_bound_that_clears() {
    let (mut vault, scope) = vault(false, None);
    serving(&mut vault);
    scope.cannot_tell_the_next_launch();
    let order = order(&mut vault, &pin("cannot tell"), world(), |_| {});
    passes(&mut vault, 4);
    let read = seen(&mut vault, order);
    let attempt = &read.attempts[0].1;
    assert_eq!(attempt.phase, AttemptPhase::Unconfirmed);
    let since = attempt
        .unconfirmed_since
        .expect("unconfirmed from a moment");
    let clears_at = Some(Moment(since.0 + WRITE_OFF_WAIT_MS as u64));
    let OrderState::Open { blocked, earliest } = &read.state.state else {
        panic!("the order does not wait: {:?}", read.state.state)
    };
    let reasons: Vec<_> = blocked
        .iter()
        .map(|reason| (reason.word.clone(), reason.key.clone(), reason.clears_at))
        .collect();
    let unconfirmed = words::ATTEMPT_UNCONFIRMED;
    assert_eq!(
        reasons,
        [(unconfirmed, Some(keys::WRITE_OFF_WAIT_MS), clears_at)]
    );
    assert_eq!(*earliest, clears_at);
    // That moment is the write-off's own: before it the Owner's write-off is refused.
    let first = AttemptRef { order, n: 1 };
    let early = refused(vault.owner_answer(verbs::ATTEMPT_WRITE_OFF, &first, world()));
    assert_eq!(early.word, words::WRITE_OFF_TOO_EARLY);

    // The host's own look decides: once it sees the unit run, the attempt runs and the order is placed again.
    let running = ScopeState::Running { cutoff_at: None };
    let run = (vault.this_machine().id, key_of(&read, 1));
    scope.known().runs.insert(run, running);
    passes(&mut vault, 2);
    let read = seen(&mut vault, order);
    assert_eq!(read.attempts[0].1.phase, AttemptPhase::Running);
    assert_eq!(read.state.state, OrderState::Placed { n: 1 });
}

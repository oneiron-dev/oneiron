//! Two helpers of the walk (the walk itself is in core-gate-tests, `walk::bench` and `walk::crypto_policy`) that
//! tests staying in core-gate also use, under the same paths: a test crate cannot be named from core-gate's own tests.

pub(crate) mod bench {
    use crate::core_body::part_b::checkin::AnswerArgs;
    use crate::types::{CallAnswer, Times};
    use crate::{Gate, HeldId};
    use core_rows::scope::Moment;

    /// Answers a held act through `answer_as_owner` (the Owner's `checkin.answer`, confirmed by hand), then ticks
    /// one step at a time until the act is resumed or a step is refused. The tick's report.
    pub(crate) fn confirm_held(gate: &mut Gate, held: &HeldId, t: Times, answer_as_owner: impl FnOnce(&mut Gate, &AnswerArgs, Times) -> CallAnswer) -> crate::tick::TickReport {
        let (row, _) = crate::call::read_held(&gate.store.snapshot(), held).expect("the held act is a row");
        let a = AnswerArgs { ask: row.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: row.effect };
        let answer = answer_as_owner(gate, &a, t);
        assert!(matches!(answer, CallAnswer::Done { .. }), "the act was not applied: {answer:?}");
        let after = Times { recording: Moment(t.recording.0 + 1), authority: Moment(t.authority.0 + 1) };
        for _ in 0..8 {
            let report = gate.tick(after, crate::tick::TickBudget { max_steps: 1 });
            if !report.refused.is_empty() || crate::call::read_held(&gate.store.snapshot(), held).is_none() {
                return report;
            }
        }
        panic!("eight ticks of one step did not resume the confirmed act");
    }
}

pub(crate) mod crypto_policy {
    use core_secret::policy::{Policy, Span};

    /// The next revision of an encryption policy that changes nothing: each class's written list read one revision on.
    pub(crate) fn next_revision(before: &Policy) -> Policy {
        let mut after = Policy { revision: before.revision + 1, closes: None, ..before.clone() };
        for class in &mut after.classes {
            match class.read.iter_mut().find(|span| span.list == class.written && span.to == before.revision) {
                Some(span) => span.to = after.revision,
                None => class.read.push(Span { list: class.written.clone(), from: after.revision, to: after.revision }),
            }
        }
        after
    }
}

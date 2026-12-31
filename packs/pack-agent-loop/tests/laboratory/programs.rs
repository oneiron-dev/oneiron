//! The same seat vault with a sequence of model replies and, optionally, Code Mode with
//! the laboratory's real JavaScript fence. The stand-in dispatcher runs as its proved caller.

use super::*;
use core_gate::types::Receipt;
use pack_agent_loop::forms::{StepClosed, StepPart};
use pack_code_mode::forms::{RunAnswer, RunState};
use std::sync::atomic::{AtomicUsize, Ordering};

pub fn seat(replies_to_send: &'static [&'static str], code: Option<&Steps>) -> (Loop, SeatRun) {
    let build = match code {
        None => Build::default(),
        Some(steps) => Build::default()
            .with_pack(
                pack_code_mode::declaration(),
                Steered::new(pack_code_mode::body(), steps.clone()),
            )
            .with_javascript(100_000_000),
    };
    let n = AtomicUsize::new(0);
    let model = move |_: &SlotRequest| replies(replies_to_send[n.fetch_add(1, Ordering::Relaxed)]);
    let mut seat = Loop::build(build, Box::new(model), PaidBy::Free, Definitions::Landed);
    let mut run = woken_by(&seat.message("program", "Use the vault, then rest."));
    let agent = seat.v.owner_person().0;
    run.agent = agent;
    run.run = RunRef::OfAgent { agent, n: 1 };
    (seat, run)
}

impl Loop {
    pub fn closed(&mut self, step: u64) -> StepClosed {
        self.step_rows()
            .into_iter()
            .find_map(|row| match row.part {
                StepPart::Closed(c) if row.step == step => Some(c),
                _ => None,
            })
            .expect("the closed part")
    }

    pub fn nested_calls(&mut self, verb: Name) -> usize {
        self.v
            .rows_and_reopen()
            .into_iter()
            .filter(|(key, _)| key.table == core_gate::kinds::TABLE_RECEIPT)
            .filter_map(|(_, row)| row.read_in_form::<Receipt>().ok())
            .filter(|r| r.verb == verb && r.outer.is_some())
            .count()
    }
}

/// Code Mode cannot yet store a reviewer's yes (G171). Present the real, resumable
/// journal as waiting for review at the seat boundary; leave the stored journal alone.
/// The following resume goes to the real body. The terminal case models a disclosed id,
/// which today's Code Mode normally hides from a nested caller.
pub fn answer_with(steps: &Steps, state: RunState) {
    steps.next(pack_code_mode::verbs::EXECUTE, move |call| {
        let mut answer = call.answer()?;
        let mut ran: RunAnswer = decode(&answer.output);
        if state == RunState::AwaitingReview {
            assert!(matches!(ran.state, RunState::Failed { .. }));
            assert_eq!(ran.calls, 2, "the write, then the read");
        }
        ran.state = state;
        ran.output.clear();
        answer.output = bytes(&ran);
        Ok(answer)
    });
}

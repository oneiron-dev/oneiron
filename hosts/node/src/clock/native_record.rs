//! Native progress shares the clock's seal, lock and publication boundary. Only the
//! intent grants a dispatch, and only to the caller that just published it.
use super::{Phase, Store, invalid, require};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Result;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct NativeStep {
    pub(crate) vault: String,
    pub(crate) resident: String,
    pub(crate) session: String,
    pub(crate) turn: Option<String>,
    pub(crate) order: Option<String>,
    pub(crate) attempt: Option<u64>,
    pub(crate) ordinal: u64,
    pub(crate) operation: String,
    pub(crate) tool: Option<String>,
    pub(crate) input: [u8; 32],
    pub(crate) policy: [u8; 32],
    pub(crate) call: String,
    pub(crate) after: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum NativeState {
    Applied {
        effect: String,
        next: String,
    },
    Held {
        hold: String,
        next: String,
    },
    Cleared {
        hold: String,
        clearance: String,
        next: String,
    },
    Complete {
        receipt: String,
    },
}

struct Entry<'a> {
    room: &'a Value,
    step: NativeStep,
    state: Option<NativeState>,
    observed_at: usize,
}

impl Entry<'_> {
    fn accepts(&self, state: &NativeState) -> bool {
        use NativeState::*;
        match (&self.state, state) {
            (None, Applied { effect, next }) => {
                self.step.operation != "close" && !effect.is_empty() && !next.is_empty()
            }
            (None, Complete { receipt }) => self.step.operation == "close" && !receipt.is_empty(),
            (None, Held { hold, next }) => !hold.is_empty() && !next.is_empty(),
            (
                Some(Held { hold, next }),
                Cleared {
                    hold: reason,
                    clearance,
                    next: checkpoint,
                },
            ) => hold == reason && next == checkpoint && !clearance.is_empty(),
            _ => false,
        }
    }
}

impl NativeStep {
    fn validate(&self) -> Result<()> {
        for id in [
            &self.vault,
            &self.resident,
            &self.session,
            &self.operation,
            &self.call,
        ] {
            require(!id.is_empty())?;
        }
        for id in [&self.turn, &self.order, &self.tool, &self.after]
            .into_iter()
            .flatten()
        {
            require(!id.is_empty())?;
        }
        require(self.operation != "close" || self.turn.is_some())
    }

    // An opened turn or an assigned try can outlive its admission. Within an
    // admission the session also links the steps before those ids were known.
    fn shares_work(&self, old: &Self) -> bool {
        self.session == old.session
            || (self.turn.is_some() && self.turn == old.turn)
            || (self.order.is_some() && self.order == old.order && self.attempt == old.attempt)
    }

    fn follows(&self, old: &Self) -> bool {
        old.resident == self.resident
            && (old.turn.is_none() || old.turn == self.turn)
            && (old.order.is_none() || old.order == self.order)
            && (old.attempt.is_none() || old.attempt == self.attempt)
    }

    fn work_chain<'a, 'b>(&self, entries: &'b [Entry<'a>]) -> Vec<&'b Entry<'a>> {
        let mut linked = vec![false; entries.len()];
        let mut stack = Vec::new();
        for (i, entry) in entries.iter().enumerate() {
            if self.shares_work(&entry.step) {
                linked[i] = true;
                stack.push(i);
            }
        }
        while let Some(i) = stack.pop() {
            let current = &entries[i].step;
            for (j, entry) in entries.iter().enumerate() {
                if !linked[j] && current.shares_work(&entry.step) {
                    linked[j] = true;
                    stack.push(j);
                }
            }
        }
        entries
            .iter()
            .zip(linked)
            .filter_map(|(entry, in_work)| in_work.then_some(entry))
            .collect()
    }
}

impl Store {
    // Observations name the unique effect call, not the take call. Fold in
    // intent order even when an old receipt arrives during another admission.
    fn native_entries(&self) -> Result<Vec<Entry<'_>>> {
        let mut calls = HashMap::new();
        let mut entries = Vec::new();
        for (at, event) in self.events().iter().enumerate() {
            if event["kind"] != "native" {
                continue;
            }
            if let Some(data) = event.get("step") {
                let call = data["call"].as_str().ok_or_else(invalid)?;
                require(calls.insert(call, entries.len()).is_none())?;
                entries.push(Entry {
                    room: &event["room"],
                    step: NativeStep::deserialize(data)?,
                    state: None,
                    observed_at: at,
                });
            } else {
                let call = event["observed"].as_str().ok_or_else(invalid)?;
                let entry = &mut entries[*calls.get(call).ok_or_else(invalid)?];
                let state = NativeState::deserialize(&event["state"])?;
                require(entry.room == &event["room"] && entry.accepts(&state))?;
                entry.state = Some(state);
                entry.observed_at = at;
            }
        }
        Ok(entries)
    }

    fn reserve(&self, step: &NativeStep, entries: &[Entry<'_>]) -> Result<()> {
        step.validate()?;
        let start = self.last();
        require(
            self.phase == Phase::Started
                && start["session"] == step.session
                && start["lead"] == step.resident
                && step.vault == self.journal.vault,
        )?;
        require(
            !self
                .clock_events()
                .any(|e| e["kind"] == "intent" && e["call"] == step.call),
        )?;

        for entry in entries {
            require(entry.step.call != step.call)?;
        }

        let mut prior: Option<&Entry<'_>> = None;
        for entry in step.work_chain(entries) {
            let old = &entry.step;
            require(entry.room == &start["room"] && step.follows(old))?;
            // Binding a turn later must not join two independent histories
            // and thereby bypass an unmatched intent or hold in one of them.
            if let Some(previous) = prior {
                require(old.shares_work(&previous.step))?;
            }
            // Renaming a call or counting it as another ordinal cannot
            // restart the same tool invocation or redo a committed edit.
            // A Cleared hold never took effect, so it may be attempted again.
            if !matches!(entry.state, Some(NativeState::Cleared { .. })) {
                require(
                    old.operation != step.operation
                        || old.tool != step.tool
                        || old.input != step.input,
                )?;
            }
            prior = Some(entry);
        }
        let Some(prior) = prior else {
            return require(step.ordinal == 1 && step.after.is_none());
        };
        require(prior.step.ordinal.checked_add(1) == Some(step.ordinal))?;
        let next = match &prior.state {
            Some(NativeState::Applied { next, .. }) => next,
            Some(NativeState::Cleared { next, .. }) => {
                // Clearance unblocks the work, not the parked admission.
                require(
                    self.events()[prior.observed_at + 1..]
                        .iter()
                        .any(|e| e["kind"] == "intent" && e["session"] == step.session),
                )?;
                next
            }
            _ => return Err(invalid()),
        };
        require(step.after.as_ref() == Some(next))
    }

    pub(crate) fn native_step(
        &mut self,
        step: &NativeStep,
        lookup: Option<&dyn Fn(&NativeStep) -> Option<(NativeStep, NativeState)>>,
    ) -> Result<()> {
        self.check()?;
        let room = self.room.as_deref().ok_or_else(invalid)?;
        let entries = self.native_entries()?;
        let event = if let Some(lookup) = lookup {
            let original = entries
                .iter()
                .find(|e| e.room == room && &e.step == step)
                .ok_or_else(invalid)?;
            let (proved, state) = lookup(&original.step).ok_or_else(invalid)?;
            require(proved == original.step)?;
            if original.state.as_ref() == Some(&state) {
                return self.check();
            }
            require(original.accepts(&state))?;
            // The effect owner ran outside the journal. Recheck before publishing.
            self.check()?;
            json!({"kind":"native", "observed":step.call, "state":state})
        } else {
            self.reserve(step, &entries)?;
            json!({"kind":"native", "step":step})
        };
        let phase = std::mem::replace(&mut self.phase, Phase::Failed);
        self.append(event, phase)
    }

    pub(crate) fn native_fold(
        &mut self,
        resident: &str,
        session: &str,
    ) -> Result<Vec<(NativeStep, Option<NativeState>)>> {
        self.check()?;
        let room = self.room.as_deref().ok_or_else(invalid)?;
        Ok(self
            .native_entries()?
            .into_iter()
            .filter(|e| e.room == room && e.step.resident == resident && e.step.session == session)
            .map(|e| (e.step, e.state))
            .collect())
    }

    pub(super) fn check_native_end(
        &self,
        session: &str,
        outcome: &str,
        turn: Option<&str>,
    ) -> Result<()> {
        let entries = self.native_entries()?;
        let Some(last) = entries.iter().rev().find(|e| e.step.session == session) else {
            return Ok(());
        };
        require(turn.is_none() || turn == last.step.turn.as_deref())?;
        match outcome {
            "success" | "complete" => {
                require(matches!(last.state, Some(NativeState::Complete { .. })))
            }
            "held" => require(matches!(
                last.state,
                Some(NativeState::Held { .. } | NativeState::Cleared { .. })
            )),
            _ => require(last.state.is_some() || outcome == "unknown"),
        }
    }
}

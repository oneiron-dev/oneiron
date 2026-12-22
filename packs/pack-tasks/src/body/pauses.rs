//! Pause evidence belongs to the try, not to a particular reading of the task's state.

use super::refuse;
use super::rows::{Loaded, fact_id, set_aside};
use crate::facts::{self, Fact, FactSeen, Holder, Standing};
use crate::forms::{HandedInPauseSeen, PauseSeen, ReportRow};
use crate::state::{self, ReportKind, ReportSeen, TaskState};
use crate::words;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Pauses {
    pub active: BTreeSet<Id>,
    pub history: Vec<PauseSeen>,
    pub handed_in: Vec<HandedInPauseSeen>,
    holders: Vec<(Id, Id)>,
}

impl Pauses {
    /// Look for the matching release report before folding. A broken pause cannot be read as
    /// an ordinary closed gate, on which the named assignee could still accept.
    pub fn read(
        task: Id,
        facts: &[FactSeen],
        fact_bases: &BTreeMap<Id, Id>,
        reports: &[(ReportSeen, ReportRow)],
        report_bases: &BTreeMap<Id, Id>,
    ) -> Option<Self> {
        let mut pauses = BTreeMap::new();
        let mut handed_in = Vec::new();
        let mut holders = Vec::new();
        let has_release = |seen: &FactSeen, by: Id, attempt: Id, reason: &str| {
            reports.iter().any(|(stamp, row)| {
                stamp.by == by
                    && stamp.at == seen.at
                    && report_bases.get(&stamp.id) == fact_bases.get(&seen.id)
                    && row.by == by
                    && row.attempt == Some(attempt)
                    && row.kind == ReportKind::GivenBack
                    && row.text == reason
                    && row.on.is_empty()
            })
        };
        for seen in facts {
            match &seen.fact {
                Fact::Paused {
                    by,
                    attempt,
                    reason,
                    head,
                    session,
                    session_id,
                    via,
                } => {
                    if *by != seen.written_by || seen.id != fact_id(task, &seen.fact) {
                        return None;
                    }
                    if !has_release(seen, *by, *attempt, reason) {
                        return None;
                    }
                    holders.push((*attempt, *by));
                    pauses.insert(
                        seen.id,
                        PauseSeen {
                            id: seen.id,
                            task,
                            attempt: *attempt,
                            by: *by,
                            at: seen.at,
                            reason: reason.clone(),
                            head: head.clone(),
                            session: session.clone(),
                            session_id: session_id.clone(),
                            via: via.clone(),
                            resumes: None,
                        },
                    );
                }
                Fact::PausedHandedIn {
                    by,
                    holder,
                    attempt,
                    hand_in,
                    hand_in_seq,
                    reason,
                    head,
                    session,
                    session_id,
                    via,
                } => {
                    if *by != seen.written_by
                        || *by == *holder
                        || *hand_in_seq == 0
                        || via != "honest-exit"
                        || seen.id != fact_id(task, &seen.fact)
                    {
                        return None;
                    }
                    if !has_release(seen, *by, *attempt, reason) {
                        return None;
                    }
                    holders.push((*attempt, *holder));
                    pauses.insert(
                        seen.id,
                        PauseSeen {
                            id: seen.id,
                            task,
                            attempt: *attempt,
                            by: *by,
                            at: seen.at,
                            reason: reason.clone(),
                            head: head.clone(),
                            session: session.clone(),
                            session_id: session_id.clone(),
                            via: via.clone(),
                            resumes: None,
                        },
                    );
                    handed_in.push(HandedInPauseSeen {
                        id: seen.id,
                        task,
                        by: *by,
                        holder: *holder,
                        attempt: *attempt,
                        hand_in: *hand_in,
                        hand_in_seq: *hand_in_seq,
                        at: seen.at,
                        reason: reason.clone(),
                        head: head.clone(),
                        session: session.clone(),
                        session_id: session_id.clone(),
                        via: via.clone(),
                    });
                }
                _ => continue,
            }
        }
        let mut active: BTreeSet<_> = pauses.keys().copied().collect();
        let mut resumes = BTreeMap::new();
        // Facts meet by task-bound id. A repeated resume of A never consumes B.
        for seen in facts {
            let Fact::Resumed { by, pause } = seen.fact else {
                continue;
            };
            let Some(original) = pauses.get(&pause) else {
                continue;
            };
            if by == seen.written_by && seen.id == fact_id(task, &seen.fact) {
                active.remove(&pause);
                resumes.insert(
                    seen.id,
                    PauseSeen {
                        id: seen.id,
                        by,
                        at: seen.at,
                        resumes: Some(pause),
                        ..original.clone()
                    },
                );
            }
        }
        let mut history: Vec<_> = pauses.into_values().chain(resumes.into_values()).collect();
        history.sort_by_key(|entry| (entry.at, entry.id));
        handed_in.sort_by_key(|entry| (entry.at, entry.id));
        Some(Self {
            active,
            history,
            handed_in,
            holders,
        })
    }

    /// Only a counted Accepted by the expected holder proves a pause.
    pub fn counted(&self, standing: &Standing) -> bool {
        self.holders.iter().all(|&(attempt, expected_holder)| {
            standing
                .tries
                .iter()
                .any(|holder| holder.attempt == attempt && holder.by == expected_holder)
        })
    }
}

impl Loaded {
    pub fn unpaused(&self) -> Result<(), Refusal> {
        if !self.pauses.active.is_empty() {
            return Err(refuse(words::NOT_IN_THAT_STATE, "the task is paused"));
        }
        Ok(())
    }

    pub fn live_tries(&self) -> impl Iterator<Item = &Holder> {
        self.standing.tries.iter().filter(|holder| {
            !self.closed.contains(&holder.attempt)
                && !self.standing.overruled.contains(&holder.attempt)
                && !self.standing.ended_by_reopen.contains(&holder.attempt)
        })
    }

    /// A release may let another Accepted count. Simulate it with the same fold as a read.
    pub fn after_release(&self, attempt: Id) -> Result<TaskState, Refusal> {
        let reports: Vec<_> = self.reports.iter().map(|(seen, _)| seen.clone()).collect();
        let results: Vec<_> = self.results.iter().map(|(seen, _)| seen.clone()).collect();
        let mut closed = self.closed.clone();
        let mut back = state::given_back_tries(&reports);
        closed.insert(attempt);
        back.insert(attempt);
        let standing = facts::fold(&self.facts, &closed, &back, &self.rules);
        let state = state::state_of(
            self.meta.role,
            &standing,
            &results,
            &reports,
            &set_aside(&self.facts),
            false,
        );
        if standing.holder.is_some() || !matches!(state, TaskState::Open | TaskState::Assigned) {
            return Err(refuse(
                words::NOT_IN_THAT_STATE,
                "giving back this try would not leave the task free",
            ));
        }
        Ok(state)
    }
}

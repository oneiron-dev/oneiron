//! An organ is a pack body in a process of its own (need G32; DESIGN.md 4.6). Only the Gate
//! speaks to it, through the host's organ port. An organ can return bytes, refuse, or ask for
//! an ordinary nested act. What ends its child from the Gate's side is here too: a Grant that
//! stands no more, and a pack that is no longer in force.

use super::GateCalls;
use crate::Gate;
use crate::call::words::NESTED_TOO_DEEP;
use crate::host::{ORGAN_STEP_CEILING, OrganHost, OrganReply, OrganRequest};
use crate::types::ReadState;
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_grant::{GrantId, GrantState};
use core_pack_api::runner::ImportAnswer;
use core_pack_api::{ActInput, Answer, ContentHash, CoreCalls, PlaceFrom, VerbDecl};
use std::cell::RefCell;
use std::sync::Arc;

thread_local! {
    /// The children that wait on the Gate now, each by its build and its Grant.
    static ANSWERING: RefCell<Vec<(ContentHash, Id)>> = const { RefCell::new(Vec::new()) };
}

/// One call of an organ's child, from its start until the Gate leaves it. A child answers one
/// call at a time: a nested act that would start the same child again is refused before the
/// host hears of it, so the answers of two calls never meet in one pipe.
struct Answering(ContentHash, Id);

impl Answering {
    fn begin(build: ContentHash, grant: Id) -> Result<Answering, Refusal> {
        ANSWERING.with_borrow_mut(|answering| {
            if answering.contains(&(build, grant)) {
                return Err(Refusal::new(
                    NESTED_TOO_DEEP,
                    "an organ asked for a verb of its own while its child waits on the Gate",
                ));
            }
            answering.push((build, grant));
            Ok(Answering(build, grant))
        })
    }
}

impl Drop for Answering {
    fn drop(&mut self) {
        ANSWERING.with_borrow_mut(|answering| answering.retain(|key| *key != (self.0, self.1)));
    }
}

impl GateCalls<'_> {
    pub(crate) fn run_organ(
        &self,
        read: &ReadState,
        verb: &VerbDecl,
        build: ContentHash,
        input: &[u8],
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| {
            Refusal::new(
                core_pack::words::INPUT_FRAME,
                "an organ's verb needs the act's input frame",
            )
        })?;
        let host = self.organ_host()?;
        let grant = self.organ_grant(read)?;
        let _answering = Answering::begin(build, grant)?;
        let mut request = OrganRequest::Start {
            verb: verb.name.clone(),
            args: frame.args,
        };
        let mut last = None;
        loop {
            match host.call(build, grant, &request)? {
                OrganReply::Done { output } => {
                    return Ok(Answer {
                        output,
                        ..Answer::default()
                    });
                }
                OrganReply::Refused { word, why } => return Err(Refusal::new(word, why)),
                OrganReply::CallVerb {
                    step,
                    verb: inner,
                    args,
                } => {
                    // No loop without end, and no answer under a step it was not asked for.
                    if last.is_some_and(|last| step <= last) || step > ORGAN_STEP_CEILING {
                        return Err(Refusal::new(
                            core_pack::words::ORGAN_FRAME,
                            format!(
                                "the organ's body of {} asked under the step {step}: its steps \
                                 rise, up to {ORGAN_STEP_CEILING}",
                                verb.name
                            ),
                        ));
                    }
                    last = Some(step);
                    // Frame only arguments: the organ cannot supply an actor, grant, check-in
                    // or different place.
                    let place = read
                        .tables
                        .verbs
                        .get(&inner)
                        .filter(|v| v.decl.place == PlaceFrom::Input)
                        .map(|_| self.place);
                    let frame = ActInput {
                        place,
                        args,
                        ..ActInput::default()
                    };
                    // Judged under every holder on the way and the organ's own pack.
                    let called = self.call_verb(&inner, &frame.encode());
                    let answer = match ImportAnswer::from_inner_call(called) {
                        Ok(answer) => answer,
                        Err(held) => return Ok(Answer::waiting_on(held)),
                    };
                    request = OrganRequest::Resume { step, answer };
                }
            }
        }
    }

    fn organ_host(&self) -> Result<Arc<dyn OrganHost>, Refusal> {
        let gate = self.gate.try_borrow().map_err(|_| {
            Refusal::new(
                NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        gate.ports.organ_host.clone().ok_or_else(|| {
            Refusal::new(
                crate::words::NOT_AVAILABLE_HERE,
                "this machine has no organ host",
            )
        })
    }

    /// The Grant an organ's child runs under: the first standing Grant the Gate proved for this
    /// act, or, for an act that stands on none, the standing Grant of the organ's own pack. It is
    /// never a value of the organ's or of the input.
    fn organ_grant(&self, read: &ReadState) -> Result<Id, Refusal> {
        let grants = &read.folded.grant;
        let stands = |id: &Id| {
            let grant = grants.grant(&GrantId(*id));
            grant.is_some_and(|(_, state)| state == GrantState::Standing)
        };
        let of_act = self.header.act.under.iter().copied().find(stands);
        let of_pack = || {
            let own = grants.standing_of(&crate::judge::pack_holder(&self.pack));
            own.first().map(|grant| grant.id.0)
        };
        of_act.or_else(of_pack).ok_or_else(|| {
            Refusal::new(
                core_grant::words::MISSING_POWER,
                "no Grant stands for the organ to run under",
            )
        })
    }
}

impl Gate {
    /// After a commit moved the folded state from `before`: each Grant that stood and stands no
    /// more is told to the organ host, which ends every child under it. A child never outlives
    /// the Grant it ran under.
    pub(crate) fn end_organs_of_ended_grants(&self, before: &crate::folded::Folded) {
        let Some(host) = &self.ports.organ_host else {
            return;
        };
        let now = &self.folded.grant;
        for (grant, state) in before.grant.all() {
            let stands = now.grant(&grant.id);
            if state == GrantState::Standing
                && !stands.is_some_and(|(_, state)| state == GrantState::Standing)
            {
                host.revoke_grant(grant.id.0);
            }
        }
    }

    /// After the table of verbs was built again from `before`: each build an organ pack pinned
    /// and no organ pack in force pins now (switched off, removed, another build taken up) is
    /// told to the organ host, which ends every child of it.
    pub(crate) fn stop_organs_out_of_force(&self, before: &crate::verbs::VerbTable) {
        let Some(host) = &self.ports.organ_host else {
            return;
        };
        for build in before.organ_builds() {
            if !self.verbs.organ_builds().any(|now| now == build) {
                host.stop_build(build);
            }
        }
    }
}

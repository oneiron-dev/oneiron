//! The writes of claims: a standing claim and a value of how a person wants to be spoken to, the accept of one that
//! waits and the retract of a value. Each goes through ONE move of Memory's, and what a write answers about the
//! claim's state is read from what that move did.

use super::claims::{Claims, subject_field};
use crate::expression;
use crate::forms::{ClaimState, ExpressionChange, ExpressionRef, ExpressionRetracted, ExpressionWritten, StandingClaimArgs, StandingWritten, predicates};
use crate::{verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{ApprovalState, ClaimBody, EntityId, MemoryCalls, NewClaim, NewEntity, Source, Stake, WriteContext, Writer, WriterClass, claim_key, claim_of_key};
use core_pack_api::rows::scope::{Moment, Window, level};
use core_pack_api::rows::store::{Batch, KindDecl, RowKey, View, Want};
use core_pack_api::{ActContext, Answer, CoreCalls};

/// The most sources one claim names: a ceiling in code that keeps the act's reads bounded, set high; no policy.
pub const SOURCES_MAX: usize = 4096;

/// What a write of a claim needs from the body.
pub struct ClaimWrite<'a> {
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub memory: &'a dyn MemoryCalls,
    pub subject_kind: &'a KindDecl,
    /// The core of the call: who the Owners are, read when a book's rows are judged.
    pub core: &'a dyn CoreCalls,
}

/// How a claim is labelled and how much hangs on it.
pub(super) struct Stance {
    pub source: Source,
    pub stake: Stake,
}

/// The stance of each verb that states a claim, for the act's PROVED writer: its id and its class come from the
/// Gate's door (`MemoryCalls::writer`), never from the verb's name or the input. What neither a person nor an agent
/// of the vault writes (a machine, a pack's own job) is labelled as a tool's output, and Memory holds it.
fn stance(verb: &Name, writer: &Writer, subject: &Id) -> Result<Stance, Refusal> {
    let human = writer.class == WriterClass::Human;
    let of = |a_persons: Source, an_agents: Source| match writer.class {
        WriterClass::Human => a_persons,
        WriterClass::Agent => an_agents,
        _ => Source::ToolOutput,
    };
    if verb == &verbs::STANDING_PROPOSE || verb == &verbs::STANDING_SET {
        // The birth rule on the writer's class: what a person wrote is live at once; on what an agent wrote about an
        // agent something critical hangs, so Memory holds it at birth for a person's accept.
        // CHOICE[persona-5]: no floor of rounds and no bound on how fast an identity may change; an accept alone.
        Ok(Stance { source: of(Source::UserStated, Source::Generated), stake: Stake::Critical })
    } else if verb == &verbs::EXPRESSION_PROPOSE && human && &writer.id != subject {
        // A person's claim is approved at birth: a person's "proposal" about another would act with no accept.
        Err(Refusal::new(words::NOT_THE_SUBJECT, "a person states their own preference and proposes none about another"))
    } else if verb == &verbs::EXPRESSION_PROPOSE {
        // CHOICE[persona-4]: what a miner infers is a proposal the person accepts.
        Ok(Stance { source: of(Source::Inferred, Source::Inferred), stake: Stake::Critical })
    } else if &writer.id == subject {
        // A person's own word lands as stated.
        Ok(Stance { source: of(Source::UserStated, Source::Observed), stake: Stake::Ordinary })
    } else if human {
        Err(Refusal::new(words::NOT_THE_SUBJECT, "a preference is stated by the person it is about; only an agent that notices one observes it"))
    } else {
        // CHOICE[persona-4]: what an agent notices while it talks with that person lands as observed and goes ahead.
        Ok(Stance { source: of(Source::Observed, Source::Observed), stake: Stake::Ordinary })
    }
}

impl ClaimWrite<'_> {
    /// The act's proved writer. A Memory made for no act (a stand-in of a test) names none: the write then claims
    /// no person and no agent of the vault.
    pub fn write_context(&self) -> WriteContext {
        let writer = self.memory.writer().unwrap_or(Writer { id: self.cx.actor.id, class: WriterClass::Outside });
        WriteContext { writer, at: self.cx.at }
    }

    pub(super) fn claims(&self) -> Claims<'_> {
        Claims { cx: self.cx, view: self.view, memory: self.memory }
    }

    /// `persona.standing.propose` and `persona.standing.set`.
    pub fn standing(
        &self,
        verb: &Name,
        kind: &KindDecl,
        args: StandingClaimArgs,
    ) -> Result<Answer, Refusal> {
        if args.text.trim().is_empty() {
            return Err(Refusal::new(words::VALUE_REFUSED, "a standing claim has words"));
        }
        // A standing fact about a person is that person's word or an Owner's: no Admin sets words into another's
        // facts (an agent's kit serves them as what it is).
        if verb == &verbs::STANDING_SET
            && args.agent != self.write_context().writer.id
            && !super::direct_owner_access(self.core)
        {
            return Err(Refusal::new(words::NOT_THE_SUBJECT, "a standing fact is set by the person it is about or by an Owner; another proposes nothing into it"));
        }
        if verb == &verbs::STANDING_PROPOSE && args.agent != self.cx.actor.id {
            return Err(Refusal::new(words::VALUE_REFUSED, "an agent proposes a standing claim about itself only"));
        }
        let (claim, state, batch) = self.state(verb, kind, args.agent, predicates::STANDING, args.text, self.cx.at, args.sources)?;
        written(&StandingWritten { claim, state }, state, batch)
    }

    /// `persona.expression.set` and `persona.expression.propose`.
    pub fn expression(&self, verb: &Name, kind: &KindDecl, args: ExpressionChange) -> Result<Answer, Refusal> {
        let (predicate, value) = expression::to_claim(&args.value)?;
        let from = expression::holds_from(args.from, self.cx.at)?;
        let (claim, state, batch) = self.state(verb, kind, args.subject, predicate, value, from, args.sources)?;
        written(&ExpressionWritten { claim, state }, state, batch)
    }

    /// States the claim about the subject's entity, put again in the same batch. The entity is made from the subject's
    /// id AND the act's place: one entity for one person or agent at one place, so a write stays at the place it was
    /// judged at (an agent's standing at two worlds is two entities, each at its world). Answers the claim's key, the
    /// state Memory gave it and the batch.
    #[allow(clippy::too_many_arguments)]
    fn state(&self, verb: &Name, kind: &KindDecl, subject: Id, predicate: Name, value: String, from: Moment, sources: Vec<RowKey>) -> Result<(RowKey, ClaimState, Batch), Refusal> {
        if sources.len() > SOURCES_MAX {
            return Err(Refusal::new(words::VALUE_REFUSED, format!("a claim names at most {SOURCES_MAX} sources (the ceiling SOURCES_MAX)")));
        }
        let cx = self.write_context();
        let stance = stance(verb, &cx.writer, &subject)?;
        self.state_as(kind, subject, predicate, value, from, sources, cx, stance)
    }

    /// [`ClaimWrite::state`] with the writer and the stance handed in.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn state_as(&self, kind: &KindDecl, subject: Id, predicate: Name, value: String, from: Moment, sources: Vec<RowKey>, cx: WriteContext, stance: Stance) -> Result<(RowKey, ClaimState, Batch), Refusal> {
        let entity = NewEntity {
            origin: [subject.to_stored().as_slice(), &postcard::to_allocvec(&self.cx.place).expect("plain data encodes")].concat(),
            place: self.cx.place,
            label: String::new(),
            fields: [(super::claims::SUBJECT_FIELD.to_string(), subject_field(&subject))].into(),
            level: level::PRIVATE,
            document: None,
            source: stance.source,
            written_from: Vec::new(),
        };
        let claim = NewClaim {
            // Memory sets the subject to the entity put in the same move.
            subject: EntityId::of(&[]),
            predicate,
            value,
            holds: Window { from: Some(from), until: None },
            place: self.cx.place,
            source: stance.source,
            stake: stance.stake,
            level: level::PRIVATE,
            written_from: sources,
            origin: self.cx.act.to_stored().to_vec(),
        };
        let (entity, ids, batch) = self.memory.put_entity_with_claims(self.view, self.subject_kind, &cx, entity, vec![(kind, claim)])?;
        // What Memory did with the claim (approved at birth; held for a person's accept by its birth rule or beside a
        // person's word), read from the draft its move answered.
        let put = ids.first().map(|id| claim_key(entity, *id)).and_then(|key| {
            let stored = batch.wants.iter().find_map(|want| match want {
                Want::Put(draft) if draft.key == key => postcard::from_bytes::<ClaimBody>(&draft.body).ok(),
                _ => None,
            })?;
            Some((key, if stored.approval == ApprovalState::Approved { ClaimState::Live } else { ClaimState::Proposed }))
        });
        let (key, state) = put.ok_or_else(|| Refusal::new(words::NO_SUCH_ROW, "Memory's move put no claim"))?;
        Ok((key, state, batch))
    }

    /// `persona.standing.accept` and `persona.expression.accept`: a person accepts a claim of `kind` that waits; it is
    /// believed from this act's moment. Memory refuses a writer who is no person (`memory.model_over_person`), so an
    /// agent accepts nothing, its own proposal least of all. With `the_subject_alone`, only the person the claim is
    /// about accepts it (how they want to be spoken to is theirs to say).
    pub fn accept(&self, kind: &KindDecl, key: &RowKey, the_subject_alone: bool) -> Result<(RowKey, Batch), Refusal> {
        let none = || Refusal::new(words::NO_SUCH_ROW, "no claim of this kind with that key is shown to the caller here");
        let read = self.claims().one(&kind.name, key).ok_or_else(none)?;
        if the_subject_alone && read.subject != self.cx.actor.id {
            return Err(Refusal::new(words::NOT_THE_SUBJECT, "a proposed value is accepted by the person it is about"));
        }
        let (subject, id) = claim_of_key(key).ok_or_else(none)?;
        Ok((key.clone(), self.memory.accept_claim(self.view, kind, &self.write_context(), subject, id)?))
    }

    /// `persona.expression.retract`: the person a value is about, or the one who wrote it, takes it back. Memory
    /// closes the claim and keeps it as history; the value before it stands again at the next read.
    pub fn retract(&self, kind: &KindDecl, args: ExpressionRef) -> Result<Answer, Refusal> {
        let read = self.claims().one(&kind.name, &args.claim).ok_or_else(|| Refusal::new(words::NO_SUCH_ROW, "no value with that key is shown to the caller here"))?;
        let caller = self.cx.actor.id;
        if read.subject != caller && read.claim.writer.id != caller {
            return Err(Refusal::new(words::NOT_THE_SUBJECT, "a value is taken back by the person it is about or by the one who wrote it"));
        }
        let batch = self.memory.withdraw_claim(self.view, &self.write_context(), &args.claim)?;
        written(&ExpressionRetracted { claim: args.claim }, ClaimState::Live, batch)
    }
}

/// A write's answer: ids and states, never words. A claim that waits ends the receipt in `persona.proposed`.
pub fn written<T: serde::Serialize>(output: &T, state: ClaimState, batch: Batch) -> Result<Answer, Refusal> {
    let answer = Answer { output: postcard::to_allocvec(output).expect("plain data encodes"), batch, ..Answer::default() };
    Ok(if state == ClaimState::Proposed { answer.ending_in(words::PROPOSED) } else { answer })
}

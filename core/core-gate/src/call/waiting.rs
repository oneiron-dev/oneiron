//! An outer act that waits on a held inner act (`core_pack_api::Answer::waits_on`; the seam's
//! `CHOICE[inner-call]`): its row in `gate.waiting`, keyed by the INNER act's held id, the one
//! commit that keeps it, and the mark the commit that decides the inner act leaves for `tick`.
//!
//! The life: a body's call of another verb is held for an ask; the body answers that it waits on
//! that act. Nothing of that answer is applied. The outer act is kept as it was proved and called
//! (the row below), its call stands "held", and its caller is answered `CallAnswer::Held`. The commit
//! that ends the inner act (applied by its resume, or dropped) owes [`WORK_INNER_DECIDED`]; the tick
//! drains it and runs the outer act's body again ([`super::run_again`]). The body's same call then
//! finds the SAME inner act: done (the kept answer of its call, GA-3), or refused with the word it
//! was dropped with; no second inner act is started.

use super::held::{FrozenActor, FrozenOrigin};
use super::{Flight, Stage, refuse};
use crate::Gate;
use crate::judge::{self, Judged};
use crate::kinds::{KIND_WAITING, TABLE_WAITING, WORK_INNER_DECIDED};
use crate::life::{ActMove, ActState, GATE_LIFE};
use crate::types::{CallAnswer, CallId, CommitPlan, HeldId, ReceiptEnd, Times};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use serde::{Deserialize, Serialize};

/// A row of `gate.waiting`. It stays on this machine, with the held inner act it waits on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingAct {
    pub call: CallId,
    pub verb: Name,
    /// The input bytes the body ran with and will run with again.
    pub input: Vec<u8>,
    /// The place the call was made at, and the place it was judged at (this row's place).
    pub place: Place,
    pub at: Place,
    pub actor: FrozenActor,
    pub for_whom: Option<Holder>,
    pub origin: FrozenOrigin,
    /// The digest of the request as it was called (GA-3).
    pub request: Id,
    /// The held inner act this act waits on.
    pub inner: HeldId,
    /// Set by the commit that dropped the inner act: the word it was dropped with.
    pub inner_dropped: Option<Name>,
    /// The answer of the held inner act, when its verb says its answer is NOT KEPT and it ran after its ask was
    /// answered (the packs' needs SUM-HELD-UNKEPT and MR-6): the request left, perhaps paid, and no repeat finds
    /// its answer. Written ONCE, here, by the commit that ends the inner act; handed to this act's next run; gone
    /// with the commit that ends this wait (the row leaves, or is written again without it). The limits: kept for
    /// one hand-over and no longer; never on the inner act's own row; never for a repeat of either call. The files'
    /// carriers of the row leave too, at the tick that runs this act again (a compaction after the hand-over), or, where
    /// that run hands an answer on to the act that waits for this one, at the tick that hands it over there.
    /// Written whether or not there is one, so that the field after it is read in its place; a row written before
    /// it reads as before.
    #[serde(default, deserialize_with = "handed_if_written")]
    pub handed: Option<Handed>,
    /// Needs HEALTH-RANDOM and ESIGN-LINK: the seed of the random bytes this act's body drew
    /// (`CoreCalls::act_random`), so that its next run is handed the same bytes. The last field: a row written
    /// before it has none, and its act draws a new seed.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "random_if_written"
    )]
    pub random: Option<[u8; 32]>,
}

/// An answer that is handed over once ([`WaitingAct::handed`]), with the rows the inner act's request may have been
/// made from (`Origin::Nested::read`): an erase or a redaction of one of them takes the answer and the act that
/// waits for it, as it takes a held act (`super::drop_acts_of_rows_gone`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Handed {
    pub answer: Vec<u8>,
    /// The rows the answer was made from: those the inner act read ITSELF (its own view's, and those of the acts
    /// inside it) beside the rows its caller's body had read, each at the version served.
    pub read: Vec<(RowKey, Id)>,
    /// What the inner act's view proved of the sources of the rows it read, as the values of Scope's `Shown` (the
    /// row, its place, when it was written, its band); `None`: unproved. The act that is handed the answer binds
    /// its audience over them, as when the inner act runs inside its own run.
    pub sources: Option<Vec<(Id, Place, core_rows::scope::Moment, u8)>>,
    /// The inner act, or an act inside it, read large bytes: the act that is handed the answer keeps none.
    pub read_bytes: bool,
}

/// A named job has no answer yet. Carry the source proof until it is
/// handed over; the revisions themselves already travel with the intent.
#[derive(Serialize, Deserialize)]
pub(crate) struct SendProof {
    sources: Option<Vec<(Id, Place, core_rows::scope::Moment, u8)>>,
    read_bytes: bool,
}

impl SendProof {
    pub(super) fn of(sources: core_scope::reader::Sources, read_bytes: bool) -> Self {
        let sources = match sources {
            core_scope::reader::Sources::Proved(all) => Some(
                all.into_iter()
                    .map(|source| {
                        let s = source.shown;
                        (s.row, s.place, s.written, s.level)
                    })
                    .collect(),
            ),
            core_scope::reader::Sources::Unproved => None,
        };
        Self {
            sources,
            read_bytes,
        }
    }
}

impl Handed {
    /// The hand-over of the answer of an inner act that ends now. A row an act inside it read is taken at the
    /// version that stands now; the version its own view served, and the one its caller's body was served, stand
    /// over that.
    pub(super) fn of(
        answer: Vec<u8>,
        origin: &crate::types::Origin,
        now: &dyn View,
        served: &[crate::types::ServedRow],
        inside: &[RowKey],
        sources: &core_scope::reader::Sources,
        read_bytes: bool,
    ) -> Handed {
        // A row that is gone keeps its key (with the answer's own digest as its version): `read_stands` asks its mark alone.
        let gone = Id::of(
            crate::tick::PURPOSE_TICK,
            &[b"a read row that is gone", &answer],
        );
        let mut read: std::collections::BTreeMap<RowKey, Id> = inside
            .iter()
            .map(|key| (key.clone(), now.get(key).map_or(gone, |row| row.version())))
            .collect();
        read.extend(served.iter().map(|row| (row.key.clone(), row.version)));
        if let crate::types::Origin::Nested { read: above, .. } = origin {
            read.extend(above.iter().cloned());
        }
        let sources = match sources {
            core_scope::reader::Sources::Proved(all) => Some(
                all.iter()
                    .map(|source| {
                        (
                            source.shown.row,
                            source.shown.place,
                            source.shown.written,
                            source.shown.level,
                        )
                    })
                    .collect(),
            ),
            core_scope::reader::Sources::Unproved => None,
        };
        Handed {
            answer,
            read: read.into_iter().collect(),
            sources,
            read_bytes,
        }
    }

    /// False when a row the answer was made from was erased, or redacted since it was served: the answer is then
    /// handed to no body (`super::held::read_stands`).
    pub(super) fn stands(&self, view: &dyn View) -> bool {
        self.read
            .iter()
            .all(|(row, revision)| super::held::read_stands(view, row, revision))
    }

    /// What the act that is handed the answer records of it, exactly as for an inner act of its own run.
    pub(super) fn inner_read(&self) -> super::InnerRead {
        use core_scope::reader::Sources;
        let shown = |all: &Vec<(Id, Place, core_rows::scope::Moment, u8)>| {
            Sources::unaddressed(all.iter().map(|&(row, place, written, level)| {
                core_scope::audience::Shown {
                    row,
                    place,
                    written,
                    level,
                }
            }))
        };
        super::InnerRead {
            served: self.read.iter().map(|(key, _)| key.clone()).collect(),
            sources: self.sources.as_ref().map_or(Sources::Unproved, shown),
            read_bytes: self.read_bytes,
            floor: None,
            held_from_helper: false,
        }
    }
}

/// The reader of the last field of a waiting row: an answer where one was written, else none (a row's form is
/// positional, so a row written before the field ENDS where the field would begin).
fn handed_if_written<'de, D: serde::Deserializer<'de>>(
    reader: D,
) -> Result<Option<Handed>, D::Error> {
    Ok(Option::<Handed>::deserialize(reader).unwrap_or_default())
}

/// The reader of the seed of a waiting row's random bytes: the seed where one was written, else none.
fn random_if_written<'de, D: serde::Deserializer<'de>>(
    reader: D,
) -> Result<Option<[u8; 32]>, D::Error> {
    Ok(Option::<[u8; 32]>::deserialize(reader).unwrap_or_default())
}

/// Companion row key in `gate.waiting` for a `runs_armers_program` firing's carried unkept
/// `codemode.execute` answer, written only when present so `WaitingAct`'s stored bytes stay as they are.
pub(crate) fn waiting_program_key(inner: &HeldId) -> RowKey {
    RowKey::new(
        TABLE_WAITING,
        [inner.0.to_stored().as_slice(), b"/program"].concat(),
    )
}

/// Reads the carried program answer companion row for `inner`, if any.
pub(crate) fn read_waiting_program(view: &dyn View, inner: &HeldId) -> Option<(CallId, Handed)> {
    view.get(&waiting_program_key(inner))?
        .read::<(CallId, Handed)>()
}

/// What a flight that is run again carries of its row: the row's key and version (its commit ends
/// the wait, expecting the row as read), the inner act, and how that act ended when it was dropped.
pub(crate) struct Waited {
    pub(super) key: RowKey,
    pub(super) version: Id,
    pub(super) inner: HeldId,
    pub(super) inner_dropped: Option<Name>,
    /// The inner act's answer that is not kept, handed to this run alone ([`WaitingAct::handed`]).
    pub(super) handed: Option<Handed>,
    /// The seed of the act's random bytes its row kept ([`WaitingAct::random`]).
    pub(super) random: Option<[u8; 32]>,
}

impl Waited {
    /// The row leaves in the commit that ends the act it kept (with any carried program answer).
    pub(super) fn ends(&self, view: &dyn View) -> Batch {
        let batch = Batch::new()
            .expect(self.key.clone(), Expected::Version(self.version))
            .delete(self.key.clone());
        if read_waiting_program(view, &self.inner).is_some() {
            batch.delete(waiting_program_key(&self.inner))
        } else {
            batch
        }
    }
}

pub fn waiting_key(inner: &HeldId) -> RowKey {
    RowKey::by_id(TABLE_WAITING, inner.0)
}

/// The act that waits on the held act `inner`, as stored, with its row's version.
pub fn read_waiting(view: &dyn View, inner: &HeldId) -> Option<(WaitingAct, Id)> {
    let row = view.get(&waiting_key(inner))?;
    Some((row.read()?, row.version()))
}

/// For a resumed held inner act (`f.resumed == Some((held, _))`), returns the live durable
/// `gate.waiting` (`WaitingAct`) row and its version ONLY when it stands pending in
/// `read.snapshot` and matches this exact inner `HeldId`, outer `CallId`, same-pack calling pack,
/// actor, `for_whom`, and judged place.
pub(super) fn verified_waiting_outer(
    read: &crate::types::ReadState,
    f: &Flight,
    judged: &Judged,
) -> Option<(WaitingAct, Id)> {
    let (held, _) = f.resumed.as_ref()?;
    let crate::types::Origin::Nested {
        outer,
        carried: None,
        ..
    } = &f.origin
    else {
        return None;
    };
    let by_pack = f.from_outer.by_pack.as_ref()?;
    if *by_pack != judged.owner {
        return None;
    }
    let (waiting, version) = read_waiting(&read.snapshot, &held.id)?;
    if waiting.inner != held.id
        || waiting.inner_dropped.is_some()
        || waiting.handed.is_some()
        || waiting.call != *outer
        || held.origin.outer() != Some(waiting.call)
        || held.origin.called_by().as_ref() != Some(by_pack)
    {
        return None;
    }
    let outer_verb = read.verbs.get(&waiting.verb)?;
    if outer_verb.owner != *by_pack {
        return None;
    }
    let waiting_actor = waiting.actor.thaw();
    let waiting_holder = waiting_actor.holder();
    let waiting_for_whom = waiting.for_whom.unwrap_or(waiting_holder);
    if waiting_holder != judged.actor.holder()
        || held.actor.thaw().holder() != judged.actor.holder()
        || waiting_for_whom != judged.for_whom
        || waiting.at != judged.input.place
    {
        return None;
    }
    Some((waiting, version))
}

/// The body of `f` answered that it waits on `inner`: ONE commit keeps the act, with its receipt and
/// the key of its call at the stage "held" (GA-1). Nothing the body answered is applied.
#[allow(clippy::too_many_arguments)]
pub(super) fn keep(
    gate: &mut Gate,
    f: &Flight,
    judged: &Judged,
    inner: HeldId,
    random: [u8; 32],
    awaited: Option<Awaited>,
    program_answer: Option<(CallId, Handed)>,
    times: Times,
) -> CallAnswer {
    // MW-1: an act that waits on its own awaited send is kept waiting on it, and the same commit journals the send.
    if awaited.is_some() {
        if !judged.verb.is_write() {
            let r = Refusal::new(
                super::words::NESTED_ACT_HELD,
                format!(
                    "the read {} waits on a send: a read sends nothing",
                    judged.verb.name
                ),
            );
            return refuse(gate, f, Some(judged), r, Stage::Body, times);
        }
        return keep_under(
            gate,
            f,
            judged,
            inner,
            random,
            awaited,
            program_answer,
            times,
        );
    }
    let view = gate.store.snapshot();
    // The inner act is held for its ask, or (a wait two deep, the packs' need MR-5) is itself kept waiting on a
    // held act of its own: its end owes this act's next run the same way (`Flight::ends_the_wait`).
    let own = super::read_held(&view, &inner)
        .is_some_and(|(held, _)| held.origin.outer() == Some(f.call))
        || waits_under(&view, &inner, &f.call);
    // An act that was itself held for an ask and resumed spends its answer in the commit that keeps it
    // waiting (below): run again, it goes on as an act that asked before and asks nobody again. Ruling R2: an act
    // that a further act waits on is kept waiting too, at any depth; its end owes that act's next run by the held id
    // of its own call (`Flight::ends_the_wait`). A read never waits (GA-8).
    if !own || !judged.verb.is_write() {
        let verb = &judged.verb.name;
        let r = Refusal::new(
            super::words::NESTED_ACT_HELD,
            format!(
                "the body of {verb} waits on the act {}, which the Gate cannot keep it waiting on (no held inner act of this act, or a read)",
                inner.0
            ),
        );
        return refuse(gate, f, Some(judged), r, Stage::Body, times);
    }
    keep_under(gate, f, judged, inner, random, None, program_answer, times)
}

/// MW-1, an awaited send: what the body of an act that waits on its own send asked to leave, with what the journal
/// records beside it. The commit that keeps the act waiting journals it, so it leaves at the tick after that commit.
pub(crate) struct Awaited {
    pub(super) outside: Vec<crate::effect::OutsideRequest>,
    pub(super) facts: crate::effect::JournalFacts,
    pub(super) proof: Option<SendProof>,
}

impl Awaited {
    /// `Some` when `inner`, the held act the body answered it waits on, is the awaited send of one of the requests
    /// its act asked to leave (`IntentKey::awaited`); `facts` is called only then.
    pub(super) fn of(
        call: CallId,
        inner: &HeldId,
        outside: Vec<crate::effect::OutsideRequest>,
        facts: impl FnOnce() -> crate::effect::JournalFacts,
    ) -> Option<Awaited> {
        let count = u16::try_from(outside.len()).unwrap_or(u16::MAX);
        let waits_on_its_send =
            (0..count).any(|number| crate::effect::IntentKey { call, number }.awaited() == *inner);
        waits_on_its_send.then(|| Awaited {
            outside,
            facts: facts(),
            proof: None,
        })
    }
}

/// MW-1 run 2, for the commit that records the outcome of the intent `key`: when an act waits on it as its awaited
/// send, the same commit owes that act's next run. A send the far side took hands its answer over once (as an
/// answer that is not kept is, [`WaitingAct::handed`]), with the rows the request was made from; any other end
/// writes its word on the row, and the same call of the next run is refused with it. True when an act waits on it.
pub(crate) fn send_decided(
    view: &dyn View,
    key: &crate::effect::IntentKey,
    outcome: &crate::effect::IntentOutcome,
    read: &[(RowKey, Id)],
    proof: Option<SendProof>,
    batch: Batch,
) -> (Batch, bool) {
    let inner = key.awaited();
    if view.get(&waiting_key(&inner)).is_none() {
        return (batch, false);
    }
    let (dropped, handed) = match outcome {
        crate::effect::IntentOutcome::Sent { answer } => {
            let (sources, read_bytes) =
                proof.map(|p| (p.sources, p.read_bytes)).unwrap_or_default();
            (
                None,
                Some(Handed {
                    answer: answer.clone(),
                    read: read.to_vec(),
                    sources,
                    read_bytes,
                }),
            )
        }
        crate::effect::IntentOutcome::Failed { word, .. } => (Some(word.clone()), None),
        crate::effect::IntentOutcome::NotConfirmed => {
            (Some(crate::effect::words::SEND_NOT_CONFIRMED), None)
        }
    };
    (
        inner_decided(view, &inner, dropped.as_ref(), handed, batch),
        true,
    )
}

/// The id a PARKED act's row is kept under in `gate.waiting`: of its call, and apart from the held id of that call
/// ([`judge::held_of`]), under which an act that waits ON this act is found.
pub fn parked_of(call: CallId) -> HeldId {
    HeldId::of(&[
        b"parked until the encryption policy lets its seal through",
        &call.0.to_stored(),
    ])
}

/// True when the refusal a body ended with is Secret's "the seal waits for the policy" and the act can be parked on
/// it: one of the core's own bodies (a pack's body seals to no public key, so its use of the word parks nothing), a
/// write, and neither an entry that hears nor a try of a pack's work (each ends in one commit and is told again).
pub(super) fn parks_for_policy(f: &Flight, judged: &Judged, refusal: &Refusal) -> bool {
    refusal.word == core_secret::words::SEAL_WAITS_FOR_POLICY
        && matches!(f.row.body, crate::verbs::VerbBody::Core(_))
        && judged.verb.is_write()
        && f.heard.is_none()
        && !matches!(f.origin, crate::types::Origin::Work { .. })
}

/// PARKED (the encryption switch's design, part 8: "Secret seals to a public key only on `Settled`"; part 10: "else
/// queue the work"): the body of `f` sealed nothing, because the encryption policy does not let a seal through now
/// (an act on it waits or is held, two acts conflict, this build cannot read it or cannot seal what it writes, or
/// this copy has not joined). The act is KEPT as it was proved and called, as an act that waits on a held inner act
/// is ([`keep`]), under [`parked_of`] its call; its caller is answered `CallAnswer::Held`. Nothing was sealed under
/// another revision, nothing of the body's answer is applied, and the act is neither dropped nor refused: the commit
/// that changes the policy's row ([`wake_parked`], through the key's change hook), or that joins this copy, owes
/// its next run, which reads the policy again. A run that must still wait parks again on the same row.
pub(super) fn park_for_policy(
    gate: &mut Gate,
    f: &Flight,
    judged: &Judged,
    times: Times,
) -> CallAnswer {
    let random = f.random_seed(gate);
    keep_under(
        gate,
        f,
        judged,
        parked_of(f.call),
        random,
        None,
        None,
        times,
    )
}

/// For the commit that changes the encryption policy's row, or that joins this copy: the same commit owes the tick
/// the next run of every act parked for the policy (`gate.inner_decided`, keyed by the parked id, drained by
/// `call::run_again` as for an act whose inner act was decided). It names the parked acts and can NOT run one.
pub(crate) fn wake_parked(view: &dyn View, batch: Batch) -> Batch {
    let parked = view
        .scan(&TABLE_WAITING, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read::<WaitingAct>())
        .filter(|act| act.inner == parked_of(act.call));
    parked.fold(batch, |batch, act| {
        batch.owe(WORK_INNER_DECIDED, act.inner.0.to_stored())
    })
}

/// The one commit that keeps the act of `f` under `inner` ([`keep`], [`park_for_policy`]).
#[allow(clippy::too_many_arguments)]
fn keep_under(
    gate: &mut Gate,
    f: &Flight,
    judged: &Judged,
    inner: HeldId,
    random: [u8; 32],
    awaited: Option<Awaited>,
    program_answer: Option<(CallId, Handed)>,
    times: Times,
) -> CallAnswer {
    let read = gate.read_state(times);
    let view = &read.snapshot;
    if let Err(r) = GATE_LIFE
        .go(ActState::Go, ActMove::WaitOnInner, ActState::Held)
        .and_then(|_| super::refused_for_a_packs_input(&read, f).map_or(Ok(()), Err))
    {
        return refuse(gate, f, Some(judged), r, Stage::Body, times);
    }
    let active_cut = match super::run_cut::cut_for(&read, f) {
        Ok(active) => active,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Body, times),
    };
    let waiting_heard = f.heard.as_ref().map(|h| h.rows.as_slice()).or(f
        .from_outer
        .heard_rows
        .as_deref()
        .map(Vec::as_slice));
    let origin = FrozenOrigin::freeze(&f.origin)
        .calling(f.from_outer.by_pack.as_ref())
        .scoped(super::session::kept(gate, f))
        .with_heard_rows(waiting_heard);
    let origin = match active_cut.as_ref() {
        Some(active) => {
            let prior_bound = f
                .resumed
                .as_ref()
                .and_then(|(h, _)| h.origin.run_bound())
                .or(f.from_outer.frozen_run_bound.as_ref());
            let forced = prior_bound.map_or_else(
                || super::run_proposal::is_forced_proposal(active, f, judged),
                |b| b.forced_proposal,
            );
            let subject = match prior_bound.and_then(|b| b.subject.clone()) {
                Some(subj) => Some(subj),
                None => {
                    let callees_view =
                        super::run_cut::apply_sight(judged.view(&read), Some(active));
                    match super::run_proposal::freeze_subject(active, f, judged, &callees_view) {
                        Ok(subj) => subj,
                        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Body, times),
                    }
                }
            };
            super::run_proposal::wrap_origin(origin, f, active, forced, subject)
        }
        None => origin,
    };
    let pending_launch = match &f.from_outer.launch_cut {
        Some(cut) if view.get(&super::run_cut::pending_key(f.call)).is_none() => {
            match super::run_cut::pending_launch_draft(&read, f, judged, cut) {
                Ok(draft) => Some(draft),
                Err(r) => return refuse(gate, f, Some(judged), r, Stage::Body, times),
            }
        }
        _ => None,
    };
    let row = WaitingAct {
        call: f.call,
        verb: judged.verb.name.clone(),
        input: f.input.clone(),
        place: f.place,
        at: judged.input.place,
        actor: FrozenActor::freeze(&f.actor),
        for_whom: f.for_whom,
        // With the pack whose body called this act, as a held act keeps it, so its run again is told the same calling
        // pack (`run_again`).
        // And with the run it belongs to, so its run again shares the run's session lanes
        // and frozen run-cut binding.
        origin,
        request: f.request,
        inner,
        inner_dropped: None,
        handed: None,
        random: Some(random),
    };
    let key = waiting_key(&inner);
    // Run again and waiting again: on the same inner act the row is written over as read; on another, the old row leaves.
    let before = match &f.waited {
        Some(w) if w.key == key => Batch::new().expect(key.clone(), Expected::Version(w.version)),
        Some(w) => w.ends(view).expect(key.clone(), Expected::Absent),
        None => Batch::new().expect(key.clone(), Expected::Absent),
    };
    let before = match pending_launch {
        Some(draft) => before
            .expect(draft.key.clone(), Expected::Absent)
            .put(draft),
        None => before,
    };
    let before = match program_answer {
        Some(carried) => before.put(Draft::of(
            waiting_program_key(&inner),
            KIND_WAITING,
            judged.input.place,
            &carried,
        )),
        None => before,
    };
    if gate.quoted_call.as_ref().is_some_and(|a| a.call == f.call) {
        return refuse(
            gate,
            f,
            Some(judged),
            crate::meter::conflict(),
            Stage::Write,
            times,
        );
    }
    // GA-4, GA-9: the answer of an act resumed from its own ask is spent here, expecting the ask as
    // read, and its held row leaves: of two resumes one lands, and the act is admitted once.
    let by_standing = gate
        .quoted_call
        .as_ref()
        .is_some_and(|a| a.call == f.call && a.by_standing);
    let before = match &f.resumed {
        None => before,
        Some((held, version)) => {
            let ask_close = if by_standing {
                core_checkin::close_covered_by_standing(
                    view,
                    held.ask,
                    held.id.0,
                    held.effect,
                    &super::here(gate, times),
                )
            } else {
                core_checkin::spend(
                    view,
                    held.ask,
                    held.id.0,
                    held.effect,
                    &super::here(gate, times),
                )
            };
            match ask_close {
                Ok(spent) => {
                    let own_row = super::held_key(&held.id);
                    let release_opening = super::opening::release_if_held(view, held);
                    let clear_pack_batch_once =
                        super::pack_batch_once::clear_record(view, &held.id);
                    let release_quote = crate::meter::release_quote_hold(view, &held.id);
                    let clear_policy = if super::held::is_policy_hold(view, held) {
                        super::held::clear_policy_hold(view, &held.id)
                    } else {
                        Batch::new()
                    };
                    before
                        .and(spent)
                        .and(release_opening)
                        .and(clear_pack_batch_once)
                        .and(release_quote)
                        .and(clear_policy)
                        .expect(own_row.clone(), Expected::Version(*version))
                        .delete(own_row)
                }
                Err(r) => return refuse(gate, f, Some(judged), r, Stage::Write, times),
            }
        }
    };
    let after_hold = f
        .resumed
        .as_ref()
        .is_some_and(|(held, _)| super::held::is_policy_hold(view, held));
    let header = f.header(row.at, judged.under());
    let is_named = awaited.as_ref().is_some_and(|a| a.proof.is_some());
    let mut metered_awaited = false;
    let (hold_for_journal, meter_batch) = match &awaited {
        Some(awaited) if !is_named && f.hold.is_none() && gate.metered.is_none() => {
            match crate::meter::meter_awaited_send(
                gate,
                &read,
                f,
                judged,
                &header,
                &awaited.outside,
                after_hold,
                times,
            ) {
                Ok(Some((batch, hold))) => {
                    metered_awaited = true;
                    (Some(hold), batch)
                }
                Ok(None) => (f.hold, Batch::new()),
                Err((r, dec)) => {
                    return super::held::policy_hold_with_decision(
                        gate, f, judged, r.word, dec, times,
                    );
                }
            }
        }
        _ => (f.hold, Batch::new()),
    };
    // MW-1: the awaited send is journalled in this, the commit that keeps the act waiting on it ("bind and journal"),
    // with the act's one hold; `tick` sends it after this commit (`effect::work`).
    // TRIAL[mw1-resumed-bind]: an act resumed from its own ask spends its answer above, before the send leaves, where an act that is not kept waiting binds it in the journal (C29); the journal is handed the act's own origin, so it binds nothing.
    let (mut journalled, is_proposal) = match &awaited {
        Some(awaited) => match crate::effect::journal_with(
            view,
            &header,
            &awaited.outside,
            hold_for_journal,
            &awaited.facts,
            times,
        ) {
            Ok(mut batch) if crate::effect::is_proposal_batch(&batch) => {
                metered_awaited = false;
                if let Some(pre_hold) = f.hold
                    && core_line::read_hold(view, &pre_hold)
                        .is_some_and(|h| h.state == core_line::HoldState::Held)
                    && !crate::effect::batch_touches_hold(&batch, &pre_hold)
                {
                    let here = core_line::ThisMachine {
                        machine: core_machine::MachineId(gate.machine),
                        machines: &read.folded.machine,
                    };
                    if let Ok(give_back) = core_line::give_back(
                        view,
                        &here,
                        &pre_hold,
                        core_line::NotHappened::RefusedBeforeSent,
                    ) {
                        batch = batch.and(give_back);
                    }
                }
                (batch, true)
            }
            Ok(batch) => (meter_batch.and(batch), false),
            Err(r) => return refuse(gate, f, Some(judged), r, Stage::Body, times),
        },
        None => (Batch::new(), false),
    };
    let proof = awaited.and_then(|a| a.proof);
    if let Some(proof) = proof
        && !is_proposal
    {
        let intent = crate::effect::IntentKey {
            call: f.call,
            number: 0,
        };
        if f.hold.is_some() || gate.metered.is_some() || inner != intent.awaited() {
            return refuse(
                gate,
                f,
                Some(judged),
                crate::meter::conflict(),
                Stage::Body,
                times,
            );
        }
        if let Err(err) = gate.prepare_named(judged, intent, &mut journalled, proof, after_hold) {
            return match err {
                crate::effect::PrepareError::Policy(r, dec) => {
                    super::held::policy_hold_with_decision(gate, f, judged, r.word, dec, times)
                }
                crate::effect::PrepareError::Refuse(r) => {
                    refuse(gate, f, Some(judged), r, Stage::Body, times)
                }
            };
        }
    }
    let plan = CommitPlan {
        header,
        end: if is_named || metered_awaited {
            ReceiptEnd::IntentWritten
        } else {
            ReceiptEnd::Held
        },
        word: None,
        batch: before
            .put(Draft::of(key, KIND_WAITING, row.at, &row))
            .and(super::seed_spent(view, &f.call))
            .and(journalled),
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: f.clear.clone(),
        keep_answer: None,
    };
    // Need N4: as the receipt of a hold says it (`held::hold_act`).
    let made = super::made_with::kept(view, f);
    let outer_read = match &f.origin {
        crate::types::Origin::Nested { read: above, .. } => above
            .iter()
            .map(|(k, v)| (k.clone(), *v, view.get(k).map_or(row.at, |r| r.place)))
            .collect(),
        _ => Vec::new(),
    };
    let wait_ctx = crate::commit::run_measure::CallContext {
        request_digest: f.request,
        output_digest: None,
        is_read: !judged.verb.is_write(),
        is_plain_read: false,
        is_money_hold: false,
        is_wait_call: true,
        has_prior_stage: true,
        producer: None,
        agent_id: active_cut.as_ref().map(|a| a.record.agent).or_else(|| {
            super::run_cut::agent_run_of(&read, f, active_cut.as_ref()).map(|r| r.agent)
        }),
        work_of_try: f
            .work_of_try()
            .or_else(|| active_cut.as_ref().map(|a| core_run::WorkId(a.record.work))),
        served: Vec::new(),
        inner_read: Vec::new(),
        outer_read,
        run_facts: Vec::new(),
        held_id: Some(judge::held_of(f.call)),
        ask_id: None,
        outcome_of_call: None,
    };
    match crate::commit::commit_measured_at(
        gate,
        plan,
        times,
        Some(f.request),
        made.into(),
        wait_ctx,
    ) {
        Ok(done) => CallAnswer::Held {
            held: judge::held_of(f.call),
            receipt: done.receipt,
        },
        Err(r) => CallAnswer::Refused {
            refusal: r,
            receipt: None,
        },
    }
}

/// True when an act the body of `outer` started is kept waiting and is the act `inner` names (an act that waits is
/// named by the held id of its own call, as `keep` answers it).
fn waits_under(view: &dyn View, inner: &HeldId, outer: &CallId) -> bool {
    view.scan(&TABLE_WAITING, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read::<WaitingAct>())
        .any(|act| judge::held_of(act.call) == *inner && act.origin.outer() == Some(*outer))
}

/// True when any inner act started by `outer` is currently parked waiting in `gate.waiting`.
pub(super) fn has_waiting_under(view: &dyn View, outer: CallId) -> bool {
    view.scan(&TABLE_WAITING, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read::<WaitingAct>())
        .any(|act| act.origin.outer() == Some(outer))
}

/// For the commit that ends the held act `inner` (its row leaves in `batch`): when an outer act waits
/// on it, the same commit owes the tick that act's next run, a drop writes its word on the row, and an answer
/// that is not kept is written there to be handed over once (`handed`).
pub(super) fn inner_decided(
    view: &dyn View,
    inner: &HeldId,
    dropped: Option<&Name>,
    handed: Option<Handed>,
    batch: Batch,
) -> Batch {
    let key = waiting_key(inner);
    let Some(row) = view.get(&key) else {
        return batch;
    };
    let batch = batch.owe(WORK_INNER_DECIDED, inner.0.to_stored());
    match row.read::<WaitingAct>() {
        Some(mut waiting) if dropped.is_some() || handed.is_some() => {
            waiting.inner_dropped = dropped.cloned();
            waiting.handed = handed;
            batch
                .expect(key.clone(), Expected::Version(row.version()))
                .put(Draft::of(key, KIND_WAITING, waiting.at, &waiting))
        }
        _ => batch,
    }
}

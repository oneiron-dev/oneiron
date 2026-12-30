//! The held act (step 2, seam 5: "The held act (the frozen input, what it will reach, its
//! preview) is a row of the Gate"; step 3, 1.17 row "prove and judge", the end "held"): its row
//! in `gate.held`, the one commit that writes it with its ask, and what a drop does to the ask.
//!
//! What a held act freezes so that "the exact effect that was asked about" stays checkable
//! (GA-4, CK-4): the call's id, the verb, the input bytes the body will run with (after any
//! hook's rewrite), the place of the call, the proved actor, who it is for, where it came from
//! (the outer act of a nested call, the job), and the fingerprint of the effect made from them
//! (`judge::effect_of`). The digest of the request as called stays too (GA-3).

pub(crate) mod power;
mod shipped_text;

use super::{Flight, Stage, refuse};
use crate::Gate;
use crate::core_body::part_b::checkin::OwnHeldActSeen;
use crate::judge::{self, Judged, ProvedActor};
use crate::kinds::{KIND_HELD, TABLE_HELD};
use crate::life::{ActMove, ActState, GATE_LIFE};
use crate::types::{CallAnswer, CallId, CommitPlan, HeldId, Origin, ReadState, ReceiptEnd, Times};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::{AskId, AskPlan, AskState, Asker, Here, Ladder, WithdrawReason};
use core_decls::grant::Holder;
use core_people::Proved;
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Who acted, as the held row keeps it (`judge::ProvedActor` is not stored as it is).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FrozenActor {
    Person(Proved),
    Machine(Id),
    Pack(Name),
    /// A body's call: every holder on the way, the first caller first.
    Carried {
        outer: CallId,
        chain: Vec<Holder>,
    },
    /// The holder of an invitation, not in yet.
    Invitee {
        proved: Proved,
        invitation: core_people::InvitationId,
        kind: core_people::PersonKind,
    },
    /// A body's call whose first caller was proved at owner grade for the outer call. A variant of its own, the last:
    /// the row's form is positional, so a held row written before this variant reads as it did.
    CarriedAtOwnerGrade {
        outer: CallId,
        chain: Vec<Holder>,
    },
    /// A body's call whose first caller is a person proved by a sign-in alone (card T23), with the grade of that
    /// proof. A variant of its own, the last, for the same reason.
    CarriedFromSignIn {
        outer: CallId,
        chain: Vec<Holder>,
        owner_grade: bool,
    },
}

impl FrozenActor {
    opened! {
    pub fn freeze(actor: &ProvedActor) -> FrozenActor {
        match actor {
            ProvedActor::Person(p) => FrozenActor::Person(*p),
            ProvedActor::Machine(m) => FrozenActor::Machine(m.0),
            ProvedActor::Pack(name) => FrozenActor::Pack(name.clone()),
            ProvedActor::Carried { outer, chain, owner_grade, sign_in_alone: true, .. } => FrozenActor::CarriedFromSignIn { outer: *outer, chain: chain.clone(), owner_grade: *owner_grade },
            ProvedActor::Carried { outer, chain, owner_grade: false, .. } => FrozenActor::Carried { outer: *outer, chain: chain.clone() },
            ProvedActor::Carried { outer, chain, owner_grade: true, .. } => FrozenActor::CarriedAtOwnerGrade { outer: *outer, chain: chain.clone() },
            ProvedActor::Invitee { proved, invitation, kind } => FrozenActor::Invitee { proved: *proved, invitation: *invitation, kind: *kind },
        }
    }
    }

    opened! {
    pub fn thaw(&self) -> ProvedActor {
        match self {
            FrozenActor::Person(p) => ProvedActor::Person(*p),
            FrozenActor::Machine(m) => ProvedActor::Machine(core_machine::MachineId(*m)),
            FrozenActor::Pack(name) => ProvedActor::Pack(name.clone()),
            FrozenActor::Carried { outer, chain } | FrozenActor::CarriedAtOwnerGrade { outer, chain } | FrozenActor::CarriedFromSignIn { outer, chain, .. } => ProvedActor::Carried {
                outer: *outer,
                first: chain.first().copied().unwrap_or(Holder::pack(Id::of(judge::PURPOSE_PACK_HOLDER, &[]))),
                chain: chain.clone(),
                owner_grade: matches!(self, FrozenActor::CarriedAtOwnerGrade { .. } | FrozenActor::CarriedFromSignIn { owner_grade: true, .. }),
                sign_in_alone: matches!(self, FrozenActor::CarriedFromSignIn { .. }),
            },
            FrozenActor::Invitee { proved, invitation, kind } => ProvedActor::Invitee { proved: *proved, invitation: *invitation, kind: *kind },
        }
    }
    }
}

/// Where the held act came from (`types::Origin` is not stored as it is).
#[allow(private_interfaces)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FrozenOrigin {
    Host,
    Job {
        pack: Name,
        job: Name,
        work: Id,
    },
    Nested {
        outer: CallId,
        chain: Vec<Holder>,
    },
    /// A nested act that fills this operation of this port (`Origin::Nested::fills`, need G1). The row is written
    /// positionally and cannot grow, so this is a case of its own, the last: a row written before it reads as before.
    /// `by_pack`, `by_verb`: the pack whose body called the port and its verb that lists the operation. `depth`:
    /// how many fills deep (`types::Fill::depth`). `asked`, `power`, `reach`: who is asked again, and for what, when
    /// the fill resumes (`types::OnTheWay`). `audience`: the outer audience that narrows its view (`Origin::Nested::audience`).
    Fills {
        outer: CallId,
        chain: Vec<Holder>,
        port: Name,
        operation: Name,
        by_pack: Name,
        by_verb: Name,
        depth: u8,
        asked: Vec<Holder>,
        power: Name,
        reach: core_grant::Reach,
        audience: Vec<core_pack_api::Audience>,
    },
    /// A nested verb call that carries something of the act that made it: how many fills deep that act stands
    /// (`Origin::Nested::in_fill`) and the outer audience that narrows its view (`Origin::Nested::audience`). A
    /// case of its own, the last, written only when one of the two is there: a row written before it reads as before.
    NestedCarrying {
        outer: CallId,
        chain: Vec<Holder>,
        in_fill: u8,
        audience: Vec<core_pack_api::Audience>,
    },
    /// An act that is bound to a row (`Origin::Nested::bound`): the act as one of the cases above keeps it (`fill`: a
    /// fill, a verb called under one, or this case again for one more row), the row, and the version of the row the
    /// act was admitted at. A case of its own, the last, for the same reason.
    BoundFill {
        fill: Box<FrozenOrigin>,
        row: RowKey,
        revision: Id,
    },
    /// An act with the rows its request may have been made from (`Origin::Nested::read`): the act as one of the
    /// cases above keeps it, and each row with the version served. A case of its own, the last, written only when
    /// there is such a row: a row written before it reads as before.
    ReadRows {
        act: Box<FrozenOrigin>,
        rows: Vec<(RowKey, Id)>,
    },
    /// A held act whose call named the rows its run will bind (`ActInput::binds`, need BOUND-KEYS): the act as one of
    /// the cases above keeps it, and each named row as the CALLER'S view gave it at the ask (`None`: not there for the
    /// caller, absent or not given alike), sorted by key. The yes runs the act only while each still stands so in the
    /// caller's view (need MQ-N9), and an act below it bound to one goes under the yes ([`Cover`]). A case of its own,
    /// the last, written only when the call named a row.
    NamedRows {
        act: Box<FrozenOrigin>,
        rows: Vec<(RowKey, Option<Id>)>,
    },
    /// A held act a pack's body called: the act as one of the cases above keeps it, and that pack, which the resume
    /// hands on as `CoreFacts::called_by`. A case of its own, the last, written only
    /// when a body made the call.
    CalledBy {
        act: Box<FrozenOrigin>,
        pack: Name,
    },
    /// A held act whose call (a person's, or a body's of another pack) named rows of the CALLED pack's own kinds that
    /// it declares nameable by its callers (`Declaration::named_by_callers`, need MR-11): the act as one of the cases
    /// above keeps it, the called pack, and each such row as the CALLED verb's view gave it at the ask (`None`: that
    /// view gave none, absent from the vault or not given alike), sorted by key.
    /// The yes runs the act only while each still stands so in that view (an absent one still not given: one put and
    /// taken away between the ask and the yes has no version to tell, and passes), and an act
    /// below it bound to one goes under the yes ([`Cover`]). A case of its own, the last, written only when the call
    /// named such a row.
    CalleeRows {
        act: Box<FrozenOrigin>,
        pack: Name,
        rows: Vec<(RowKey, Option<Id>)>,
    },
    /// Row gate-run-session-lanes: an act that keeps the run it belongs to (`session::kept`): the
    /// act as one of the cases above keeps it, and that run, which its resume hands on, so its sends
    /// share the run's session lanes while the run still stands. Every judgement reads the act it
    /// keeps. A case of its own, the last, written only for an act that names a run: a row written
    /// before reads as before, and shares no lane.
    Scoped {
        act: Box<FrozenOrigin>,
        run: super::RunScope,
    },
    /// Opening hold metadata frozen alongside the held act: target declaration identity, whether
    /// an independent Check-in wait stood at hold time, optional sole-Owner program outer call id,
    /// and whether an approved opening transitioned into a follow-on ordinary Check-in wait.
    /// Trailing positional variant: rows written before read unchanged.
    Opening {
        act: Box<FrozenOrigin>,
        owner: Name,
        decl_digest: Id,
        independent_wait: bool,
        program_outer: Option<CallId>,
        reheld_ordinary: bool,
    },
    /// Trusted sole-Owner caller-program confirmation metadata frozen alongside an opening hold:
    /// the outer program call id, the exact active holder key that authenticated the outer program
    /// call, and whether the hold represents a proposed direct act for a `direct_only_in_program`
    /// write. Trailing positional variant: rows written before read unchanged.
    ProgramOpening {
        act: Box<FrozenOrigin>,
        outer: CallId,
        owner_key: core_secret::PublicKey,
        direct_only: bool,
    },
    /// Immutable narrowed-run / run-proposal binding carried across `gate.held` and `gate.waiting`:
    /// preserves the `RunCutRecord` reference, recorded carriage, run/parent identities,
    /// forced-proposal flag, and any frozen `propose_only` subject row version.
    /// Trailing positional variant: rows written before read unchanged.
    RunBound {
        act: Box<FrozenOrigin>,
        bound: super::run_proposal::RunBoundMeta,
    },
    /// Typed missing-power hold metadata frozen directly on an ordinary `HeldAct`.
    /// Trailing positional variant: rows written before read unchanged.
    PowerHold {
        act: Box<FrozenOrigin>,
        meta: Box<power::PowerHoldFrozen>,
    },
    /// Need ROOM-N3 (Design 12:33 + 14:01): kept rows handed to a hearing entry's stretch whose
    /// act (or direct nested act, e.g. `dispatch.wake`) was held by Check-in, frozen as
    /// `(RowKey, stamp.basis)` pairs so resuming reconstructs each `HeardRow` strictly from the
    /// stored row's `stamp.who` while that exact revision stands. Trailing positional variant.
    HeardRows {
        act: Box<FrozenOrigin>,
        rows: Vec<(RowKey, Id)>,
    },
    /// Act power (`x.power.y`) under which an ordinary held act was judged, so ordinary Check-in
    /// settlement evaluates holders and answerers against that act power rather than falling back
    /// to `verb.power`. Trailing positional variant: rows written before read unchanged.
    ActPower {
        act: Box<FrozenOrigin>,
        power: Name,
    },
    /// Deterministic per-body call ordinal (`Origin::Nested::ordinal`) when non-zero, so distinct
    /// nested sends under one outer act or lane step keep distinct obligation slots across freeze/thaw.
    /// Trailing positional variant: rows written before read unchanged (`ordinal == 0`).
    CallOrdinal {
        act: Box<FrozenOrigin>,
        ordinal: u32,
    },
}

/// Frozen opening-hold metadata extracted from [`FrozenOrigin::Opening`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OpeningFrozenMeta {
    pub(crate) owner: Name,
    pub(crate) decl_digest: Id,
    pub(crate) independent_wait: bool,
    pub(crate) program_outer: Option<CallId>,
    pub(crate) reheld_ordinary: bool,
}

/// Frozen sole-Owner caller-program metadata extracted from [`FrozenOrigin::ProgramOpening`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ProgramOpeningMeta {
    pub(crate) outer: CallId,
    pub(crate) owner_key: core_secret::PublicKey,
    pub(crate) direct_only: bool,
}

/// The called pack's side of a held call's named rows (need MR-11): the pack, the tables of its kinds it declares
/// nameable by its callers, whether a row of its other kinds is refused (a body of ANOTHER pack made the call), the
/// called verb's own view.
pub(crate) struct CalleeSight<'a> {
    pub pack: Name,
    pub nameable: Vec<Name>,
    pub others_refused: bool,
    pub view: &'a dyn View,
}

/// The called pack of a held call, the tables of its kinds its callers may name (`Declaration::named_by_callers`,
/// read from the build's declarations; a kind the mark names that the declaration does not declare marks nothing),
/// and whether a row of its other kinds is refused: yes when a body of another pack made the call; no for a person's
/// direct call, whose caller's view is the called verb's already. `None` for a call of the core's verb and for a
/// pack's call of its own verb: their named rows are read through the caller's view alone.
pub(crate) fn callee_of(
    gate: &Gate,
    owner: &Name,
    by_pack: Option<&Name>,
) -> Option<(Name, Vec<Name>, bool)> {
    if *owner == core_pack::CORE || by_pack == Some(owner) {
        return None;
    }
    let declared = gate.compiled.iter().find(|d| d.name == *owner);
    let nameable = declared
        .map(|d| {
            d.kinds
                .iter()
                .filter(|k| d.named_by_callers.contains(&k.name))
                .map(|k| k.table.clone())
                .collect()
        })
        .unwrap_or_default();
    Some((owner.clone(), nameable, by_pack.is_some()))
}

impl FrozenOrigin {
    opened! {
    pub fn freeze(origin: &Origin) -> FrozenOrigin {
        let act = match origin {
            Origin::Job { pack, job, work } => FrozenOrigin::Job { pack: pack.clone(), job: job.clone(), work: *work },
            Origin::Nested { outer, chain, fills: None, in_fill: 0, audience, .. } if audience.is_empty() => FrozenOrigin::Nested { outer: *outer, chain: chain.clone() },
            Origin::Nested { outer, chain, fills: None, in_fill, audience, .. } => FrozenOrigin::NestedCarrying { outer: *outer, chain: chain.clone(), in_fill: *in_fill, audience: audience.clone() },
            Origin::Nested { outer, chain, fills: Some(fill), audience, .. } => FrozenOrigin::Fills { outer: *outer, chain: chain.clone(), port: fill.line.port.clone(), operation: fill.line.operation.clone(), by_pack: fill.by_pack.clone(), by_verb: fill.by_verb.clone(), depth: fill.depth, asked: fill.on_the_way.asked.clone(), power: fill.on_the_way.power.clone(), reach: fill.on_the_way.reach, audience: audience.clone() },
            // An outcome told is never held: its judgement (`outcome_is_told`) is never handed to Check-in and answers go or a refusal.
            // Nor is a try of a pack's work (need G4): its entry is judged as the entry that hears is, and is refused where an act would be held.
            // Nor is the core's ask of a port it offers (objective 52): its entry is a read, which is never held.
            Origin::Host | Origin::HeldResume(_) | Origin::Outcome { .. } | Origin::Work { .. } | Origin::Asked { .. } | Origin::FirstCommit | Origin::Rooting => FrozenOrigin::Host,
        };
        // One case around the act for each row it is bound to, the first row innermost.
        let bound = match origin {
            Origin::Nested { bound, .. } => &bound[..],
            _ => &[],
        };
        let act = bound.iter().fold(act, |fill, (row, revision)| FrozenOrigin::BoundFill { fill: Box::new(fill), row: row.clone(), revision: *revision });
        let act = match origin {
            Origin::Nested { read, .. } if !read.is_empty() => FrozenOrigin::ReadRows { act: Box::new(act), rows: read.clone() },
            _ => act,
        };
        match origin {
            Origin::Nested { ordinal, .. } if *ordinal != 0 => FrozenOrigin::CallOrdinal { act: Box::new(act), ordinal: *ordinal },
            _ => act,
        }
    }
    }

    opened! {
    pub fn thaw(&self) -> Origin {
        match self {
            FrozenOrigin::Host => Origin::Host,
            FrozenOrigin::Job { pack, job, work } => Origin::Job { pack: pack.clone(), job: job.clone(), work: *work },
            FrozenOrigin::Nested { outer, chain } => Origin::Nested { outer: *outer, chain: chain.clone(), fills: None, in_fill: 0, audience: Vec::new(), bound: Vec::new(), read: Vec::new(), carried: None, ordinal: 0 },
            FrozenOrigin::NestedCarrying { outer, chain, in_fill, audience } => Origin::Nested { outer: *outer, chain: chain.clone(), fills: None, in_fill: *in_fill, audience: audience.clone(), bound: Vec::new(), read: Vec::new(), carried: None, ordinal: 0 },
            FrozenOrigin::Fills { outer, chain, port, operation, by_pack, by_verb, depth, asked, power, reach, audience } => {
                let on_the_way = crate::types::OnTheWay { asked: asked.clone(), power: power.clone(), reach: *reach };
                let fill = crate::types::Fill { line: core_pack_api::PortCall::new(port.clone(), operation.clone()), by_pack: by_pack.clone(), by_verb: by_verb.clone(), depth: *depth, on_the_way };
                Origin::Nested { outer: *outer, chain: chain.clone(), fills: Some(fill), in_fill: 0, audience: audience.clone(), bound: Vec::new(), read: Vec::new(), carried: None, ordinal: 0 }
            }
            FrozenOrigin::BoundFill { fill, row, revision } => match fill.thaw() {
                Origin::Nested { outer, chain, fills, in_fill, audience, mut bound, read, carried, ordinal } => {
                    bound.push((row.clone(), *revision));
                    Origin::Nested { outer, chain, fills, in_fill, audience, bound, read, carried, ordinal }
                }
                other => other,
            },
            FrozenOrigin::ReadRows { act, rows } => match act.thaw() {
                Origin::Nested { outer, chain, fills, in_fill, audience, bound, carried, ordinal, .. } => Origin::Nested { outer, chain, fills, in_fill, audience, bound, read: rows.clone(), carried, ordinal },
                other => other,
            },
            FrozenOrigin::CallOrdinal { act, ordinal } => match act.thaw() {
                Origin::Nested { outer, chain, fills, in_fill, audience, bound, read, carried, .. } => Origin::Nested { outer, chain, fills, in_fill, audience, bound, read, carried, ordinal: *ordinal },
                other => other,
            },
            FrozenOrigin::NamedRows { act, .. } | FrozenOrigin::CalledBy { act, .. } | FrozenOrigin::CalleeRows { act, .. } => act.thaw(),
            FrozenOrigin::Scoped { act, .. }
            | FrozenOrigin::Opening { act, .. }
            | FrozenOrigin::ProgramOpening { act, .. }
            | FrozenOrigin::PowerHold { act, .. }
            | FrozenOrigin::HeardRows { act, .. }
            | FrozenOrigin::ActPower { act, .. } => act.thaw(),
            FrozenOrigin::RunBound { act, bound } => match act.thaw() {
                Origin::Nested {
                    outer,
                    chain,
                    fills,
                    in_fill,
                    audience,
                    bound: rows,
                    read,
                    carried,
                    ordinal,
                } => Origin::Nested {
                    outer,
                    chain,
                    fills,
                    in_fill,
                    audience,
                    bound: rows,
                    read,
                    carried: bound.carried.clone().or(carried),
                    ordinal,
                },
                other => other,
            },
        }
    }
    }

    /// The held act's origin with the pack whose body made the call, when one did.
    pub(crate) fn calling(self, by_pack: Option<&Name>) -> FrozenOrigin {
        match by_pack {
            Some(pack) => FrozenOrigin::CalledBy {
                act: Box::new(self),
                pack: pack.clone(),
            },
            None => self,
        }
    }

    /// The pack whose body called the held act (`CoreFacts::called_by` at its resume).
    pub(crate) fn called_by(&self) -> Option<Name> {
        match self {
            FrozenOrigin::CalledBy { pack, .. } => Some(pack.clone()),
            FrozenOrigin::NamedRows { act, .. } | FrozenOrigin::CalleeRows { act, .. } => {
                act.called_by()
            }
            FrozenOrigin::Scoped { act, .. }
            | FrozenOrigin::Opening { act, .. }
            | FrozenOrigin::ProgramOpening { act, .. }
            | FrozenOrigin::PowerHold { act, .. }
            | FrozenOrigin::RunBound { act, .. }
            | FrozenOrigin::HeardRows { act, .. }
            | FrozenOrigin::ActPower { act, .. }
            | FrozenOrigin::CallOrdinal { act, .. } => act.called_by(),
            _ => None,
        }
    }

    /// The held act's origin with the rows its call `input` names (`ActInput::binds`), each as the caller's `view`
    /// (`Judged::callers_view`) gives it at the ask; the origin as it is when the call names none (or its frame is not
    /// the core's). A row the caller's view does not give is frozen as one not there, with no word of its own: the
    /// ask tells the caller nothing of a row it cannot read. `core_verb_by_no_pack`: the held verb is the core's own
    /// and no pack's body called it, so no view is the caller's but the whole vault's: a call that names rows is
    /// refused (`pack.input_frame`), whatever the rows are. `callee`: a row of the CALLED pack's own kind, when a body
    /// of another pack made the call (need MR-11), is frozen through the called verb's view instead (a row that view
    /// does not give as an absent one, whether the vault holds it or not), and refused (`gate.named_row_not_nameable`)
    /// when its kind is not declared nameable by the pack's callers.
    pub(crate) fn naming(
        self,
        input: &[u8],
        view: &dyn View,
        core_verb_by_no_pack: bool,
        callee: Option<CalleeSight<'_>>,
    ) -> Result<FrozenOrigin, Refusal> {
        let mut named = postcard::from_bytes::<core_pack_api::ActInput>(input)
            .map(|frame| frame.binds)
            .unwrap_or_default();
        if !named.is_empty() && core_verb_by_no_pack {
            return Err(Refusal::new(
                core_pack_api::words::INPUT_FRAME,
                "a call of the core's own verb that no pack's body made names no row its run binds",
            ));
        }
        named.sort();
        named.dedup();
        let (theirs, ours): (Vec<RowKey>, Vec<RowKey>) = named.into_iter().partition(|row| {
            callee.as_ref().is_some_and(|c| {
                row.table.is_under(&c.pack) && (c.others_refused || c.nameable.contains(&row.table))
            })
        });
        let rows: Vec<(RowKey, Option<Id>)> = ours
            .into_iter()
            .map(|row| {
                let given = view.get(&row).map(|stands| stands.version());
                (row, given)
            })
            .collect();
        let act = match rows.is_empty() {
            true => self,
            false => FrozenOrigin::NamedRows {
                act: Box::new(self),
                rows,
            },
        };
        let Some(callee) = callee.filter(|_| !theirs.is_empty()) else {
            return Ok(act);
        };
        let mut rows = Vec::with_capacity(theirs.len());
        for row in theirs {
            if !callee.nameable.contains(&row.table) {
                return Err(Refusal::new(
                    super::words::NAMED_ROW_NOT_NAMEABLE,
                    format!(
                        "the call names a row of {}, a kind {} does not declare nameable by its callers",
                        row.table, callee.pack
                    ),
                ));
            }
            // A row that view does not give is frozen as absent, whether the vault holds it or not: no tell.
            rows.push((
                row.clone(),
                callee.view.get(&row).map(|stands| stands.version()),
            ));
        }
        Ok(FrozenOrigin::CalleeRows {
            act: Box::new(act),
            pack: callee.pack,
            rows,
        })
    }

    /// True while every row the held act's call named stands as it was given at the ask: a row read through the
    /// caller's view, through the caller's view now (`Judged::callers_view` of the resumed act; a row the caller
    /// cannot read counts as not there at both ends), and a row of the called pack's nameable kind, through the
    /// called verb's view now (`Judged::view`), one absent at the ask still not given by it. True when the call named
    /// none.
    pub(crate) fn named_rows_stand(&self, caller: &dyn View, callee: &dyn View) -> bool {
        let callers = self
            .named_rows()
            .iter()
            .all(|(row, given)| caller.get(row).map(|stands| stands.version()) == *given);
        let theirs = |(row, given): &(RowKey, Option<Id>)| match given {
            Some(version) => callee
                .get(row)
                .is_some_and(|stands| stands.version() == *version),
            None => callee.get(row).is_none(),
        };
        let subject = self
            .run_bound()
            .and_then(|bound| bound.subject.as_ref())
            .is_none_or(theirs);
        callers
            && self
                .callee_rows()
                .is_none_or(|(_, rows)| rows.iter().all(theirs))
            && subject
    }

    /// The rows the held act's call named that were read through the caller's view, each with the version that view
    /// gave at the ask (`None`: not there for the caller): what the ask shows the person asked (`checkin.open_asks`).
    pub(crate) fn named_rows(&self) -> Vec<(RowKey, Option<Id>)> {
        match self {
            FrozenOrigin::NamedRows { rows, .. } => rows.clone(),
            FrozenOrigin::CalleeRows { act, .. } => act.named_rows(),
            FrozenOrigin::Scoped { act, .. }
            | FrozenOrigin::Opening { act, .. }
            | FrozenOrigin::ProgramOpening { act, .. }
            | FrozenOrigin::PowerHold { act, .. }
            | FrozenOrigin::RunBound { act, .. }
            | FrozenOrigin::HeardRows { act, .. }
            | FrozenOrigin::ActPower { act, .. }
            | FrozenOrigin::CallOrdinal { act, .. } => act.named_rows(),
            _ => Vec::new(),
        }
    }

    /// The called pack and the rows of its nameable kinds the held act's call named, each with the version the called
    /// verb's view gave at the ask (need MR-11). The ask shows the person only their keys and the pack's name: the
    /// version is not the caller's to read.
    #[allow(clippy::type_complexity)]
    pub(crate) fn callee_rows(&self) -> Option<(&Name, &[(RowKey, Option<Id>)])> {
        match self {
            FrozenOrigin::CalleeRows { pack, rows, .. } => Some((pack, rows)),
            FrozenOrigin::Scoped { act, .. }
            | FrozenOrigin::Opening { act, .. }
            | FrozenOrigin::ProgramOpening { act, .. }
            | FrozenOrigin::PowerHold { act, .. }
            | FrozenOrigin::RunBound { act, .. }
            | FrozenOrigin::HeardRows { act, .. }
            | FrozenOrigin::ActPower { act, .. }
            | FrozenOrigin::CallOrdinal { act, .. } => act.callee_rows(),
            _ => None,
        }
    }

    /// The rows the held act's call named that the ask carried, by key: the rows an act below it bound to one goes
    /// under the yes for ([`Cover`]). A row read through the caller's view and not there for it covers nothing (absent
    /// and not given look alike there): a fill bound to it asks again. A row of the called pack's nameable kind covers
    /// also when it was absent at the ask (a row that view did not give was refused, so absent is all `None` says);
    /// the run the yes starts may put it, as the cover's limit says.
    fn named(&self) -> Vec<RowKey> {
        let theirs: Vec<RowKey> = self
            .callee_rows()
            .map(|(_, rows)| rows.iter().map(|(row, _)| row.clone()).collect())
            .unwrap_or_default();
        self.named_rows()
            .into_iter()
            .filter(|(_, shown)| shown.is_some())
            .map(|(row, _)| row)
            .chain(theirs)
            .collect()
    }

    /// The outer act of an act a body started, whatever else its origin carries.
    pub(crate) fn outer(&self) -> Option<CallId> {
        match self {
            FrozenOrigin::Nested { outer, .. }
            | FrozenOrigin::Fills { outer, .. }
            | FrozenOrigin::NestedCarrying { outer, .. } => Some(*outer),
            FrozenOrigin::BoundFill { fill, .. } => fill.outer(),
            FrozenOrigin::ReadRows { act, .. }
            | FrozenOrigin::NamedRows { act, .. }
            | FrozenOrigin::CalledBy { act, .. }
            | FrozenOrigin::CalleeRows { act, .. } => act.outer(),
            FrozenOrigin::Scoped { act, .. }
            | FrozenOrigin::Opening { act, .. }
            | FrozenOrigin::PowerHold { act, .. }
            | FrozenOrigin::RunBound { act, .. }
            | FrozenOrigin::HeardRows { act, .. }
            | FrozenOrigin::ActPower { act, .. }
            | FrozenOrigin::CallOrdinal { act, .. } => act.outer(),
            FrozenOrigin::ProgramOpening { act, outer, .. } => act.outer().or(Some(*outer)),
            FrozenOrigin::Host | FrozenOrigin::Job { .. } => None,
        }
    }

    /// The port and operation filled by a held port-fill act, unwrapping every origin wrapper.
    pub(crate) fn fills_port_operation(&self) -> Option<(&Name, &Name)> {
        match self {
            FrozenOrigin::Fills {
                port, operation, ..
            } => Some((port, operation)),
            FrozenOrigin::BoundFill { fill, .. } => fill.fills_port_operation(),
            FrozenOrigin::ReadRows { act, .. }
            | FrozenOrigin::NamedRows { act, .. }
            | FrozenOrigin::CalledBy { act, .. }
            | FrozenOrigin::CalleeRows { act, .. }
            | FrozenOrigin::Scoped { act, .. }
            | FrozenOrigin::Opening { act, .. }
            | FrozenOrigin::ProgramOpening { act, .. }
            | FrozenOrigin::PowerHold { act, .. }
            | FrozenOrigin::RunBound { act, .. }
            | FrozenOrigin::HeardRows { act, .. }
            | FrozenOrigin::ActPower { act, .. }
            | FrozenOrigin::CallOrdinal { act, .. } => act.fills_port_operation(),
            FrozenOrigin::Host
            | FrozenOrigin::Job { .. }
            | FrozenOrigin::Nested { .. }
            | FrozenOrigin::NestedCarrying { .. } => None,
        }
    }

    /// The reserved job work id of a held or waiting firing, unwrapping every origin wrapper.
    pub(crate) fn job_work(&self) -> Option<Id> {
        match self {
            FrozenOrigin::Job { work, .. } => Some(*work),
            FrozenOrigin::BoundFill { fill, .. } => fill.job_work(),
            FrozenOrigin::ReadRows { act, .. }
            | FrozenOrigin::NamedRows { act, .. }
            | FrozenOrigin::CalledBy { act, .. }
            | FrozenOrigin::CalleeRows { act, .. }
            | FrozenOrigin::Scoped { act, .. }
            | FrozenOrigin::Opening { act, .. }
            | FrozenOrigin::ProgramOpening { act, .. }
            | FrozenOrigin::PowerHold { act, .. }
            | FrozenOrigin::RunBound { act, .. }
            | FrozenOrigin::HeardRows { act, .. }
            | FrozenOrigin::ActPower { act, .. }
            | FrozenOrigin::CallOrdinal { act, .. } => act.job_work(),
            FrozenOrigin::Host
            | FrozenOrigin::Nested { .. }
            | FrozenOrigin::Fills { .. }
            | FrozenOrigin::NestedCarrying { .. } => None,
        }
    }

    /// False when the act is bound to a row that is gone, or that no longer stands at the version the act was
    /// admitted at (the packs' need CHAN-R5): its own fill's row, or the row of a fill it was started under, at any
    /// depth. False too when a row its request may have been made from was erased, or redacted since it was served
    /// (the packs' need TAG-N8). The rows its call named are not read here: the resume reads them through the
    /// caller's view ([`Self::named_rows_stand`], need MQ-N9). Such an act is not resumed, it ends refused.
    pub(crate) fn rows_stand(&self, view: &dyn View) -> bool {
        match self {
            FrozenOrigin::BoundFill {
                fill,
                row,
                revision,
            } => stands_at(view, row, revision) && fill.rows_stand(view),
            FrozenOrigin::ReadRows { act, rows } => {
                rows.iter()
                    .all(|(row, revision)| read_stands(view, row, revision))
                    && act.rows_stand(view)
            }
            FrozenOrigin::NamedRows { act, .. } | FrozenOrigin::CalleeRows { act, .. } => {
                act.rows_stand(view)
            }
            FrozenOrigin::CalledBy { act, .. } => act.rows_stand(view),
            FrozenOrigin::Scoped { act, .. }
            | FrozenOrigin::Opening { act, .. }
            | FrozenOrigin::ProgramOpening { act, .. }
            | FrozenOrigin::PowerHold { act, .. }
            | FrozenOrigin::HeardRows { act, .. }
            | FrozenOrigin::ActPower { act, .. }
            | FrozenOrigin::CallOrdinal { act, .. } => act.rows_stand(view),
            FrozenOrigin::RunBound { act, bound } => {
                let subject_stands = match &bound.subject {
                    Some((row, Some(revision))) => {
                        stands_at(view, row, revision) && read_stands(view, row, revision)
                    }
                    _ => true,
                };
                subject_stands && act.rows_stand(view)
            }
            _ => true,
        }
    }

    /// True when the act is bound to `key` or may have been made from it.
    pub(crate) fn names_row(&self, key: &RowKey) -> bool {
        match self {
            FrozenOrigin::BoundFill { fill, row, .. } => row == key || fill.names_row(key),
            FrozenOrigin::ReadRows { act, rows } => {
                rows.iter().any(|(row, _)| row == key) || act.names_row(key)
            }
            FrozenOrigin::NamedRows { act, rows } | FrozenOrigin::CalleeRows { act, rows, .. } => {
                rows.iter().any(|(row, _)| row == key) || act.names_row(key)
            }
            FrozenOrigin::CalledBy { act, .. } => act.names_row(key),
            FrozenOrigin::HeardRows { act, rows } => {
                rows.iter().any(|(row, _)| row == key) || act.names_row(key)
            }
            FrozenOrigin::Scoped { act, .. }
            | FrozenOrigin::Opening { act, .. }
            | FrozenOrigin::ProgramOpening { act, .. }
            | FrozenOrigin::PowerHold { act, .. }
            | FrozenOrigin::ActPower { act, .. }
            | FrozenOrigin::CallOrdinal { act, .. } => act.names_row(key),
            FrozenOrigin::RunBound { act, bound } => {
                bound.subject.as_ref().is_some_and(|(row, _)| row == key) || act.names_row(key)
            }
            _ => false,
        }
    }
}

impl FrozenOrigin {
    /// Row gate-run-session-lanes: the origin with the run its act names, when it names one
    /// (`session::kept`); as it is when it names none.
    pub(crate) fn scoped(self, run: Option<super::RunScope>) -> FrozenOrigin {
        match run {
            Some(run) => FrozenOrigin::Scoped {
                act: Box::new(self),
                run,
            },
            None => self,
        }
    }

    /// The run the frozen act named ([`Self::scoped`]); `None` for a row written before.
    pub(crate) fn scope(&self) -> Option<super::RunScope> {
        match self {
            FrozenOrigin::Scoped { run, .. } => Some(*run),
            FrozenOrigin::BoundFill { fill, .. } => fill.scope(),
            FrozenOrigin::ReadRows { act, .. }
            | FrozenOrigin::NamedRows { act, .. }
            | FrozenOrigin::CalledBy { act, .. }
            | FrozenOrigin::CalleeRows { act, .. }
            | FrozenOrigin::Opening { act, .. }
            | FrozenOrigin::ProgramOpening { act, .. }
            | FrozenOrigin::PowerHold { act, .. }
            | FrozenOrigin::RunBound { act, .. }
            | FrozenOrigin::HeardRows { act, .. }
            | FrozenOrigin::ActPower { act, .. }
            | FrozenOrigin::CallOrdinal { act, .. } => act.scope(),
            _ => None,
        }
    }

    /// The rows the act is BOUND to (a fill bound to a row keeps the request made from that row's version), at
    /// any depth of the act that carries it; not the rows it only read or named.
    pub(crate) fn bound_rows(&self, out: &mut BTreeSet<RowKey>) {
        match self {
            FrozenOrigin::BoundFill { fill, row, .. } => {
                out.insert(row.clone());
                fill.bound_rows(out);
            }
            FrozenOrigin::ReadRows { act, .. }
            | FrozenOrigin::NamedRows { act, .. }
            | FrozenOrigin::CalleeRows { act, .. }
            | FrozenOrigin::CalledBy { act, .. } => act.bound_rows(out),
            FrozenOrigin::Scoped { act, .. }
            | FrozenOrigin::Opening { act, .. }
            | FrozenOrigin::ProgramOpening { act, .. }
            | FrozenOrigin::PowerHold { act, .. }
            | FrozenOrigin::HeardRows { act, .. }
            | FrozenOrigin::ActPower { act, .. }
            | FrozenOrigin::CallOrdinal { act, .. } => act.bound_rows(out),
            FrozenOrigin::RunBound { act, bound } => {
                if let Some((row, Some(_))) = &bound.subject {
                    out.insert(row.clone());
                }
                act.bound_rows(out);
            }
            _ => {}
        }
    }

    #[allow(dead_code)]
    pub(crate) fn with_opening(
        self,
        owner: Name,
        decl_digest: Id,
        independent_wait: bool,
        program_outer: Option<CallId>,
    ) -> FrozenOrigin {
        FrozenOrigin::Opening {
            act: Box::new(self),
            owner,
            decl_digest,
            independent_wait,
            program_outer,
            reheld_ordinary: false,
        }
    }

    pub(crate) fn opening_meta(&self) -> Option<OpeningFrozenMeta> {
        match self {
            FrozenOrigin::Opening {
                owner,
                decl_digest,
                independent_wait,
                program_outer,
                reheld_ordinary,
                ..
            } => Some(OpeningFrozenMeta {
                owner: owner.clone(),
                decl_digest: *decl_digest,
                independent_wait: *independent_wait,
                program_outer: *program_outer,
                reheld_ordinary: *reheld_ordinary,
            }),
            FrozenOrigin::BoundFill { fill, .. } => fill.opening_meta(),
            FrozenOrigin::PowerHold { meta, .. } => Some(OpeningFrozenMeta {
                owner: meta.owner.clone(),
                decl_digest: meta.decl_digest,
                independent_wait: meta.independent_wait,
                program_outer: match meta.source {
                    core_gate_read::opening::OpeningSource::Program { outer } => Some(outer),
                    core_gate_read::opening::OpeningSource::Direct => None,
                },
                reheld_ordinary: meta.reheld_ordinary,
            }),
            FrozenOrigin::ReadRows { act, .. }
            | FrozenOrigin::NamedRows { act, .. }
            | FrozenOrigin::CalledBy { act, .. }
            | FrozenOrigin::CalleeRows { act, .. }
            | FrozenOrigin::Scoped { act, .. }
            | FrozenOrigin::ProgramOpening { act, .. }
            | FrozenOrigin::RunBound { act, .. }
            | FrozenOrigin::HeardRows { act, .. }
            | FrozenOrigin::ActPower { act, .. }
            | FrozenOrigin::CallOrdinal { act, .. } => act.opening_meta(),
            _ => None,
        }
    }

    pub(crate) fn opening_source(&self) -> core_gate_read::opening::OpeningSource {
        match self.opening_meta().and_then(|meta| meta.program_outer) {
            Some(outer) => core_gate_read::opening::OpeningSource::Program { outer },
            None => core_gate_read::opening::OpeningSource::Direct,
        }
    }

    pub(crate) fn with_program_opening(
        self,
        outer: CallId,
        owner_key: core_secret::PublicKey,
        direct_only: bool,
    ) -> FrozenOrigin {
        FrozenOrigin::ProgramOpening {
            act: Box::new(self),
            outer,
            owner_key,
            direct_only,
        }
    }

    pub(crate) fn program_opening_meta(&self) -> Option<ProgramOpeningMeta> {
        match self {
            FrozenOrigin::ProgramOpening {
                outer,
                owner_key,
                direct_only,
                ..
            } => Some(ProgramOpeningMeta {
                outer: *outer,
                owner_key: *owner_key,
                direct_only: *direct_only,
            }),
            FrozenOrigin::BoundFill { fill, .. } => fill.program_opening_meta(),
            FrozenOrigin::ReadRows { act, .. }
            | FrozenOrigin::NamedRows { act, .. }
            | FrozenOrigin::CalledBy { act, .. }
            | FrozenOrigin::CalleeRows { act, .. }
            | FrozenOrigin::Scoped { act, .. }
            | FrozenOrigin::Opening { act, .. }
            | FrozenOrigin::PowerHold { act, .. }
            | FrozenOrigin::RunBound { act, .. }
            | FrozenOrigin::HeardRows { act, .. }
            | FrozenOrigin::ActPower { act, .. }
            | FrozenOrigin::CallOrdinal { act, .. } => act.program_opening_meta(),
            _ => None,
        }
    }

    pub(crate) fn with_run_bound(self, bound: super::run_proposal::RunBoundMeta) -> FrozenOrigin {
        FrozenOrigin::RunBound {
            act: Box::new(self),
            bound,
        }
    }

    pub(crate) fn run_bound(&self) -> Option<&super::run_proposal::RunBoundMeta> {
        match self {
            FrozenOrigin::RunBound { bound, .. } => Some(bound),
            FrozenOrigin::BoundFill { fill, .. } => fill.run_bound(),
            FrozenOrigin::ReadRows { act, .. }
            | FrozenOrigin::NamedRows { act, .. }
            | FrozenOrigin::CalledBy { act, .. }
            | FrozenOrigin::CalleeRows { act, .. }
            | FrozenOrigin::Scoped { act, .. }
            | FrozenOrigin::Opening { act, .. }
            | FrozenOrigin::ProgramOpening { act, .. }
            | FrozenOrigin::PowerHold { act, .. }
            | FrozenOrigin::HeardRows { act, .. }
            | FrozenOrigin::ActPower { act, .. }
            | FrozenOrigin::CallOrdinal { act, .. } => act.run_bound(),
            _ => None,
        }
    }

    pub(crate) fn with_power_hold(self, meta: power::PowerHoldFrozen) -> FrozenOrigin {
        FrozenOrigin::PowerHold {
            act: Box::new(self),
            meta: Box::new(meta),
        }
    }

    pub(crate) fn power_hold_meta(&self) -> Option<&power::PowerHoldFrozen> {
        match self {
            FrozenOrigin::PowerHold { meta, .. } => Some(meta),
            FrozenOrigin::BoundFill { fill, .. } => fill.power_hold_meta(),
            FrozenOrigin::ReadRows { act, .. }
            | FrozenOrigin::NamedRows { act, .. }
            | FrozenOrigin::CalledBy { act, .. }
            | FrozenOrigin::CalleeRows { act, .. }
            | FrozenOrigin::Scoped { act, .. }
            | FrozenOrigin::Opening { act, .. }
            | FrozenOrigin::ProgramOpening { act, .. }
            | FrozenOrigin::RunBound { act, .. }
            | FrozenOrigin::HeardRows { act, .. }
            | FrozenOrigin::ActPower { act, .. }
            | FrozenOrigin::CallOrdinal { act, .. } => act.power_hold_meta(),
            _ => None,
        }
    }

    pub(crate) fn with_heard_rows(
        self,
        rows: Option<&[core_gate_read::types::HeardRow]>,
    ) -> FrozenOrigin {
        match rows {
            Some(rows) if !rows.is_empty() => FrozenOrigin::HeardRows {
                act: Box::new(self),
                rows: rows.iter().map(|h| (h.key.clone(), h.basis)).collect(),
            },
            _ => self,
        }
    }

    pub(crate) fn heard_rows(&self) -> Option<&[(RowKey, Id)]> {
        match self {
            FrozenOrigin::HeardRows { rows, .. } => Some(rows),
            FrozenOrigin::BoundFill { fill, .. } => fill.heard_rows(),
            FrozenOrigin::ReadRows { act, .. }
            | FrozenOrigin::NamedRows { act, .. }
            | FrozenOrigin::CalledBy { act, .. }
            | FrozenOrigin::CalleeRows { act, .. }
            | FrozenOrigin::Scoped { act, .. }
            | FrozenOrigin::Opening { act, .. }
            | FrozenOrigin::ProgramOpening { act, .. }
            | FrozenOrigin::PowerHold { act, .. }
            | FrozenOrigin::RunBound { act, .. }
            | FrozenOrigin::ActPower { act, .. }
            | FrozenOrigin::CallOrdinal { act, .. } => act.heard_rows(),
            _ => None,
        }
    }

    pub(crate) fn with_act_power(self, power: Option<Name>) -> FrozenOrigin {
        match power {
            Some(power) => FrozenOrigin::ActPower {
                act: Box::new(self),
                power,
            },
            None => self,
        }
    }

    pub(crate) fn act_power(&self) -> Option<&Name> {
        match self {
            FrozenOrigin::ActPower { power, .. } => Some(power),
            FrozenOrigin::BoundFill { fill, .. } => fill.act_power(),
            FrozenOrigin::ReadRows { act, .. }
            | FrozenOrigin::NamedRows { act, .. }
            | FrozenOrigin::CalledBy { act, .. }
            | FrozenOrigin::CalleeRows { act, .. }
            | FrozenOrigin::Scoped { act, .. }
            | FrozenOrigin::Opening { act, .. }
            | FrozenOrigin::ProgramOpening { act, .. }
            | FrozenOrigin::PowerHold { act, .. }
            | FrozenOrigin::RunBound { act, .. }
            | FrozenOrigin::HeardRows { act, .. }
            | FrozenOrigin::CallOrdinal { act, .. } => act.act_power(),
            _ => None,
        }
    }
}

/// The rows the engine holds under a hold of its own (ARCH-0038 `#held-version-purge`, F10): every row a HELD act is
/// bound to, at the version it was held at. A peer's purge of one waits until the act is answered or dropped
/// (Replica's `replica.purge_under_hold`); this machine's own erase ends such an act instead (the sweep's drop).
pub(crate) fn rows_under_hold(view: &dyn View) -> BTreeSet<RowKey> {
    let mut out = BTreeSet::new();
    for (_, row) in view.scan(&crate::kinds::TABLE_HELD, &[]) {
        if let Some(act) = row.read::<HeldAct>() {
            act.origin.bound_rows(&mut out);
        }
    }
    out
}

/// The one judgement of a bound row: it is there, at the version the act was admitted at.
pub(crate) fn stands_at(view: &dyn View, row: &RowKey, revision: &Id) -> bool {
    view.get(row)
        .is_some_and(|stands| stands.version() == *revision)
}

/// The one judgement of a row an act's request may have been made from: it was not erased, and not redacted since
/// it was served at `revision`. Memory's mark says which: a row with no mark, or one that was only deleted, stands
/// however it changed, so an act ends for the two moves that take words back and for no other change.
/// The limit: the mark does not say which version it was written beside, so a row that was redacted BEFORE it was
/// served, and changed since for another reason, ends the act too (the safe side: the act is asked for again).
/// The window is closed for Memory's erase and redaction ONLY: a pack's own act of the class erase that deletes rows
/// of its own tables writes no Memory mark (its activity entry names one row), so such a row counts as only deleted
/// and stands; a held act or an open intent made from it goes on.
pub(crate) fn read_stands(view: &dyn View, row: &RowKey, revision: &Id) -> bool {
    match core_memory::mark_of(view, row) {
        Some(core_memory::Mark::Erased { .. }) => false,
        Some(core_memory::Mark::Redacted { .. }) => stands_at(view, row, revision),
        Some(core_memory::Mark::Deleted { .. }) | None => true,
    }
}

/// The fan-out's ruling REDACTION-SWEEP: the commit by which a redaction lands, made here or arrived, owes the
/// sweep an erase makes ([`crate::kinds::WORK_REDACTION_SWEEP`]), one marker for each redacted row that an act of
/// this machine names: a held or waiting act (its origin), or an act that is done and whose measurement row says
/// it read the row (its kept answer and its hooks' notes may hold the words). The marker's key is the row's. A
/// redaction of a row no such act names owes nothing.
pub(crate) fn owed_by_a_redaction(
    view: &dyn View,
    batch: &Batch,
    arrived: &[core_rows::store::Op],
) -> Batch {
    use core_rows::store::{Op, Want};
    let redacted = |key: &RowKey, kind: &Name| {
        Some(key)
            .filter(|_| *kind == core_memory::shapes::KIND_REDACTION_MARK)
            .and_then(core_memory::row_of_mark_key)
    };
    let made = batch.wants.iter().filter_map(|want| match want {
        Want::Put(draft) => redacted(&draft.key, &draft.kind),
        _ => None,
    });
    let came = arrived.iter().filter_map(|op| match op {
        Op::Put { key, row } => redacted(key, &row.kind),
        _ => None,
    });
    let rows: Vec<RowKey> = made.chain(came).collect();
    if rows.is_empty() {
        return Batch::new();
    }
    let held = view
        .scan(&TABLE_HELD, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read::<HeldAct>())
        .map(|act| act.origin);
    let waiting: Vec<super::WaitingAct> = view
        .scan(&crate::kinds::TABLE_WAITING, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read::<super::WaitingAct>())
        .collect();
    // A waiting act is asked for the rows its handed answer was made from too; an intent, for the row it is bound to.
    let handed: Vec<RowKey> = waiting
        .iter()
        .flat_map(|act| {
            let carried = super::waiting::read_waiting_program(view, &act.inner);
            act.handed
                .iter()
                .flat_map(|handed| handed.read.iter().map(|(row, _)| row.clone()))
                .chain(
                    carried
                        .into_iter()
                        .flat_map(|(_, h)| h.read.into_iter().map(|(row, _)| row)),
                )
        })
        .collect();
    let origins: Vec<FrozenOrigin> = held
        .chain(waiting.into_iter().map(|act| act.origin))
        .collect();
    let read: Vec<RowKey> = view
        .scan(&crate::kinds::TABLE_MEASUREMENT, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read::<super::Measurement>())
        .flat_map(|measured| measured.served)
        .collect();
    let named = rows.into_iter().filter(|row| {
        read.contains(row)
            || handed.contains(row)
            || origins.iter().any(|origin| origin.names_row(row))
            || !crate::effect::drop_kept_of_row(view, row).is_empty()
            || crate::commit::run_measure::has_dependent_measures(view, row)
    });
    named.fold(Batch::new(), |batch, row| {
        batch.owe(
            crate::kinds::WORK_REDACTION_SWEEP,
            postcard::to_allocvec(&row).expect("a row's key encodes"),
        )
    })
}

/// Ruling R1 of the Gate's chain (the packs' needs TAG-N10, CHAN-R1, GPU-N1): what the Owner's yes to a held act
/// covers below it, in the run that the yes starts. An act its own chain starts goes with no second ask when its judged
/// place sits at or inside the held act's judged place (`judged.power.place.is_inside(&self.place)`), it is of
/// the same class (or of the laxest class, reversible work, and of the held act's own pack: need CHID-N6), reaches no guarded effect the ask did not name, makes no more money leave than the ask named (in
/// its unit) together with the held act's own hold and every act gone under this yes before it (everything that
/// leaves under one yes is at most what the yes named), is a verb of the held act's own pack or the fill of an
/// operation a verb on the chain lists, is bound only to rows the ask carried (a row the held act is bound to, at the
/// revision it froze, or a row its call named, `ActInput::binds`, need BOUND-KEYS: a named row the yes found changed
/// since the ask runs nothing, `FrozenOrigin::rows_stand`), and is the first act of its verb under this yes (the held
/// act is the first of its own; a second act of the same verb is another request, except a failover: one whose earlier
/// acts of that verb under this yes sent no request out themselves, and that is no fill). Anything else asks again: a row
/// bound that the ask did not carry asks again, however long it stood. The limit: a named row this run puts after the
/// yes passes whatever it puts. The cover is handed on only from the held act and from an act it covered
/// (`FromOuter::covered`). It can NOT reach: an act below an act of the chain that went with no ask (another pack's
/// verb), a later run of the held act (after it waited), a try of a pack's work, or an act whose wait is no ask (a
/// refusal stays a refusal).
#[derive(Clone)]
pub(crate) struct Cover {
    pack: Name,
    class: Name,
    place: Place,
    reaches: Vec<Name>,
    money: Option<(Name, u64)>,
    /// The rows the held act is bound to, each at the revision it froze.
    bound: Vec<(RowKey, Id)>,
    /// The rows the held act's call named (`FrozenOrigin::NamedRows`), standing at the yes as at the ask.
    named: Vec<RowKey>,
    /// The acts gone under this yes so far, the held act first, shared down the chain; written where an act goes on
    /// ([`Cover::spend`]).
    spent: std::rc::Rc<std::cell::RefCell<Vec<Spent>>>,
}

/// One act gone under a yes: its verb, its call, the act whose body called it (`Origin::Nested::outer`), the money it
/// held, and whether a request left through it: itself or an act below it (the held act counts as one that did).
#[derive(Clone, Debug)]
struct Spent {
    verb: Name,
    call: CallId,
    outer: Option<CallId>,
    held: Option<(Name, u64)>,
    sent: bool,
}

fn held_money(judged: &Judged) -> Option<(Name, u64)> {
    match &judged.money {
        judge::Money::Hold { unit, amount, .. } => Some((unit.clone(), *amount)),
        _ => None,
    }
}

impl Cover {
    /// The cover of the yes to `held`, resumed and judged now on `now`; none for a read.
    pub(crate) fn of(held: &HeldAct, judged: &Judged, origin: &Origin) -> Option<Cover> {
        let core_pack_api::Access::Write { class, .. } = &judged.verb.access else {
            return None;
        };
        if judged.power.is_proposal_grant()
            || held.origin.run_bound().is_some_and(|b| b.forced_proposal)
            || held
                .origin
                .opening_meta()
                .is_some_and(|m| !m.reheld_ordinary)
            || held
                .origin
                .power_hold_meta()
                .is_some_and(|m| !m.reheld_ordinary)
            || held.reaches.iter().any(|r| r.as_str() == "checkin.opening")
        {
            return None;
        }
        let bound = match origin {
            Origin::Nested { bound, .. } => bound.clone(),
            _ => Vec::new(),
        };
        let own = Spent {
            verb: held.verb.clone(),
            call: held.call,
            outer: None,
            held: held_money(judged),
            sent: true,
        };
        Some(Cover {
            pack: judged.owner.clone(),
            class: class.clone(),
            place: judged.power.place,
            reaches: held.reaches.clone(),
            money: held_money(judged),
            bound,
            named: held.origin.named(),
            spent: std::rc::Rc::new(std::cell::RefCell::new(vec![own])),
        })
    }

    /// True when the act judged with `facts` would ask and this yes covers it (the rules above). It reads what went
    /// under the yes so far and writes nothing: the act judged again (after a hook's rewrite) is the same request.
    pub(crate) fn covers(
        &self,
        facts: &judge::WaitFacts,
        judged: &Judged,
        origin: &Origin,
    ) -> bool {
        let Origin::Nested { fills, bound, .. } = origin else {
            return false;
        };
        let spent = self.spent.borrow();
        let before: Vec<&Spent> = spent
            .iter()
            .filter(|gone| gone.call != judged.call)
            .collect();
        let named = facts
            .act
            .guarded(facts.actor.kind)
            .into_iter()
            .all(|g| self.reaches.contains(&g.name()));
        let money = match held_money(judged) {
            Some((unit, amount)) => self.money.as_ref().is_some_and(|(u, cap)| {
                *u == unit
                    && before
                        .iter()
                        .filter_map(|gone| gone.held.as_ref().filter(|(v, _)| *v == unit))
                        .fold(amount, |sum, (_, a)| sum.saturating_add(*a))
                        <= *cap
            }),
            None => true,
        };
        let rows = bound
            .iter()
            .all(|row| self.bound.contains(row) || self.named.contains(&row.0));
        let again = self.another_request(&judged.verb.name, judged.call, fills.is_some());
        // Need CHID-N6: an act of the held act's own pack of the laxest class (reversible work) goes under a yes to
        // any class; never one of another pack, never a stricter class.
        let class = facts.act.class == self.class
            || (judged.owner == self.pack
                && facts.act.class == core_checkin::classes::REVERSIBLE_WORK);
        !judged.power.is_proposal_grant()
            && !judged.power.is_setting_proposal()
            && !facts.run_proposal
            && judged.power.place.is_inside(&self.place)
            && class
            && named
            && money
            && (judged.owner == self.pack || fills.is_some())
            && rows
            && !again
    }

    /// A failover: a second act of a verb through whose earlier acts under this yes no request left goes on; a second
    /// fill of the same entry, or a second act of a verb through which a request left, is another request.
    fn another_request(&self, verb: &Name, call: CallId, fill: bool) -> bool {
        self.spent
            .borrow()
            .iter()
            .any(|gone| gone.call != call && gone.verb == *verb && (gone.sent || fill))
    }

    /// The act judged as `judged`, started under `origin`, goes on under this yes: written where it goes on, once for
    /// its call.
    pub(crate) fn spend(&self, judged: &Judged, origin: &Origin) {
        let mut spent = self.spent.borrow_mut();
        if !spent.iter().any(|gone| gone.call == judged.call) {
            let outer = match origin {
                Origin::Nested { outer, .. } => Some(*outer),
                _ => None,
            };
            spent.push(Spent {
                verb: judged.verb.name.clone(),
                call: judged.call,
                outer,
                held: held_money(judged),
                sent: false,
            });
        }
    }

    /// The act `call` gone under this yes sent a request out itself (its answer carries one): the request left
    /// through it and through every act above it under this yes (the attempt whose fill sent, and so on up).
    pub(crate) fn sent(&self, call: CallId) {
        let mut spent = self.spent.borrow_mut();
        let mut next = Some(call);
        while let Some(call) = next.take() {
            // An act already marked had every act above it marked with it.
            next = spent
                .iter_mut()
                .find(|gone| gone.call == call && !gone.sent)
                .and_then(|gone| {
                    gone.sent = true;
                    gone.outer
                });
        }
    }
}

#[cfg(test)]
#[path = "cover_tests.rs"]
mod cover_tests;

/// A row of `gate.held`, keyed by the held id. It stays on this machine (CK-11).
// TRIAL[gate-g6-10]: the design's held act keeps "its preview"; a preview needs the body run at hold time on a view, and nothing says what a preview of a pack's opaque batch is; not built.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldAct {
    pub id: HeldId,
    pub call: CallId,
    pub verb: Name,
    /// The input bytes the body will run with.
    pub input: Vec<u8>,
    /// The place the call was made at.
    pub place: Place,
    pub actor: FrozenActor,
    pub for_whom: Option<Holder>,
    pub origin: FrozenOrigin,
    /// The digest of the request as it was called (GA-3).
    pub request: Id,
    /// The fingerprint of the exact effect asked about (CK-4, GA-4).
    pub effect: Id,
    pub ask: AskId,
    /// The Grants the act ran under when it was held.
    pub under: Vec<Id>,
    /// What it will reach: the effects its verb declares and the guarded effects this call reaches
    /// beyond them (`call::act_facts`).
    pub reaches: Vec<Name>,
    /// The commit the judgement read.
    pub seq: u64,
}

pub fn held_key(id: &HeldId) -> RowKey {
    RowKey::by_id(TABLE_HELD, id.0)
}

/// A held act as stored, with its row's version.
pub fn read_held(view: &dyn View, id: &HeldId) -> Option<(HeldAct, Id)> {
    let row = view.get(&held_key(id))?;
    Some((row.read()?, row.version()))
}

/// What `checkin.own_held_acts` answers `who`: each held act whose stored actor is `who` while its
/// ask still waits (`AskState::is_waiting`), with the moment that ask opened; the oldest first,
/// then by the ask's id. Only `who`'s own: an Owner is shown no one else's (the asks put to an
/// Owner are `checkin.open_asks`), and an act whose ask ended, by any end, is not shown.
pub(crate) fn own_waiting(view: &dyn View, who: &Holder) -> Vec<OwnHeldActSeen> {
    let mut seen: Vec<OwnHeldActSeen> = view
        .scan(&TABLE_HELD, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read::<HeldAct>())
        .filter(|held| held.actor.thaw().holder() == *who)
        .filter_map(|held| {
            let (row, _) = core_checkin::read_ask(view, held.ask).ok()?;
            row.state.is_waiting().then_some(OwnHeldActSeen {
                verb: held.verb,
                place: held.place,
                since: row.opened_at,
                ask: held.ask,
            })
        })
        .collect();
    seen.sort_by(|a, b| a.since.cmp(&b.since).then_with(|| a.ask.cmp(&b.ask)));
    seen
}

/// "Does it wait": ONE commit writes the held act and its ask (Check-in's `open` with the ladder,
/// the due row of the first rung's wait, a notice owed), with the receipt and the key of the call
/// at the stage "held" (GA-1).
pub(super) fn hold_act(
    gate: &mut Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    plan: &AskPlan,
    ladder: Ladder,
    times: Times,
) -> CallAnswer {
    open_hold(
        gate,
        read,
        f,
        judged,
        plan,
        ladder,
        times,
        None,
        None,
        Batch::new(),
    )
}

fn hook_asks_batch(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    held_id: HeldId,
    hook_asks: &[HookAskContext],
) -> Batch {
    if hook_asks.is_empty() {
        return Batch::new();
    }
    let allowed = super::pattern_scan_allows(read);
    let sanitized = sanitize_hook_asks(hook_asks, allowed.as_ref(), f.hooks_floor.is_some());
    let batch = put_hook_asks(&read.snapshot, held_id, judged.input.place, &sanitized);
    if f.hooks_floor.is_none() && !f.notes.is_empty() {
        batch.and(super::measurement::row(
            f,
            judged.input.place,
            &f.notes,
            allowed.as_ref(),
            &[],
            &[],
            false,
        ))
    } else {
        batch
    }
}

/// Like [`hold_act`], attaching sanitized `Phase::Before` hook ask context (`HookAskContext`) and
/// the before-hook notes to the hold commit so the Check-in ask carries the hook's question text.
#[allow(clippy::too_many_arguments)]
pub(super) fn hold_act_with_hook_asks(
    gate: &mut Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    plan: &AskPlan,
    ladder: Ladder,
    hook_asks: &[HookAskContext],
    times: Times,
) -> CallAnswer {
    let extra = hook_asks_batch(read, f, judged, judge::held_of(f.call), hook_asks);
    open_hold(
        gate, read, f, judged, plan, ladder, times, None, None, extra,
    )
}

pub(crate) use shipped_text::{ask_an_owner, no_longer_asked};

pub(crate) use power::{
    PowerHold, ResolvedPowerHold, hold_for_power, request_change, resolve_power_hold, target_power,
};

/// Within cap, needing Owner consent: hold the exact quoted effect in Gate with ONE open Owner
/// check-in carrying full quote facts and bindings, taking ZERO Line hold until resumed on exact
/// authority.
#[allow(clippy::too_many_arguments)]
pub(super) fn hold_quote_act(
    gate: &mut Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    quoted: &crate::meter::QuotedEffect,
    line: &core_line::LineRow,
    room: &crate::budget::Room,
    price_pin: Batch,
    hook_asks: &[HookAskContext],
    times: Times,
) -> CallAnswer {
    use core_checkin::{AskTo, Mode, ProofKind, ProofWanted, Rung, RungKind, Silence};
    if let Err(r) = GATE_LIFE.go(ActState::Called, ActMove::ProveAndJudge, ActState::Held) {
        return CallAnswer::Refused {
            refusal: r,
            receipt: None,
        };
    }
    let mut facts = match super::act_facts(gate, read, f, judged) {
        Ok(facts) => facts,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Judging, times),
    };
    let owners = read.folded.owners().to_vec();
    if owners.is_empty() {
        return refuse(
            gate,
            f,
            Some(judged),
            crate::budget::unavailable(),
            Stage::Judging,
            times,
        );
    }
    let qh = crate::meter::QuoteHold {
        held: facts.held,
        act: f.call,
        verb: judged.verb.name.clone(),
        requester: f.actor.holder(),
        grants: judged.under(),
        payer: line.payer,
        place: judged.input.place,
        call_place: f.place,
        inputs: crate::meter::inputs_digest(&f.input),
        held_at: times.authority,
        room_at_hold: room
            .bound
            .map(|b| u64::try_from(b.left().max(0)).unwrap_or(0)),
        quoted: quoted.clone(),
    };
    facts.act.effect = match crate::meter::quote_ask_effect(&qh) {
        Ok(id) => id,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Judging, times),
    };
    let (to, rungs) = if facts.actor.is_owner {
        let mut list = vec![Rung {
            kind: RungKind::Owners,
            people: vec![facts.actor.person],
            waits_ms: None,
        }];
        let others: Vec<_> = owners
            .into_iter()
            .filter(|p| *p != facts.actor.person)
            .collect();
        if !others.is_empty() {
            list.push(Rung {
                kind: RungKind::Owners,
                people: others,
                waits_ms: None,
            });
        }
        (AskTo::OwnProof(facts.actor.person), list)
    } else {
        (
            AskTo::Ladder,
            vec![Rung {
                kind: RungKind::Owners,
                people: owners,
                waits_ms: None,
            }],
        )
    };
    let mut window_ms = match &judged.wait {
        judge::Waits::Ask { plan, .. } => plan.proof.window_ms,
        judge::Waits::Go(_) => None,
    };
    if window_ms.is_none() && read.folded.owners().len() >= 2 {
        let at = core_setting::ReadAt {
            chain: judged.power.chain.clone(),
            person: None,
            machine: None,
            item: None,
            row: None,
        };
        if let Ok(found) = core_setting::value_in_force(
            &read.snapshot,
            &read.tables.keys,
            &core_checkin::keys::VETO_WINDOW_MS,
            &at,
        ) && let Some(ms) = found.value.as_int()
            && ms > 0
        {
            window_ms = Some(ms as u64);
        }
    }
    let quorum = match &judged.wait {
        judge::Waits::Ask { plan, .. } => plan.proof.quorum,
        judge::Waits::Go(_) => None,
    };
    let allowed_proofs: BTreeSet<ProofKind> = [ProofKind::ConfirmByHand, ProofKind::HolderKey]
        .into_iter()
        .collect();
    let answer_proofs = match &judged.wait {
        judge::Waits::Ask { plan, .. } => match &plan.proof.answer {
            Some(set) => {
                let inter: BTreeSet<ProofKind> =
                    set.intersection(&allowed_proofs).copied().collect();
                if inter.is_empty() {
                    Some(set.clone())
                } else {
                    Some(inter)
                }
            }
            None => Some(allowed_proofs),
        },
        judge::Waits::Go(_) => Some(allowed_proofs),
    };
    let plan = AskPlan {
        to,
        proof: ProofWanted {
            answer: answer_proofs,
            quorum,
            window_ms,
        },
        silence: Silence::Hold,
        mode: Mode::AlwaysAsk,
        bypassed_by: Vec::new(),
    };
    let ladder = Ladder {
        rungs,
        skipped: Vec::new(),
    };
    let by_pack = f.from_outer.by_pack.as_ref();
    let core_verb_by_no_pack = judged.owner == core_pack::CORE && by_pack.is_none();
    let callees_view = judged.view(read);
    let callee = callee_of(gate, &judged.owner, by_pack).map(|(pack, nameable, others_refused)| {
        CalleeSight {
            pack,
            nameable,
            others_refused,
            view: &callees_view,
        }
    });
    let origin = match FrozenOrigin::freeze(&f.origin).calling(by_pack).naming(
        &f.input,
        &judged.callers_view(read, by_pack),
        core_verb_by_no_pack,
        callee,
    ) {
        Ok(origin) => origin
            .scoped(super::session::kept(gate, f))
            .with_heard_rows(f.from_outer.heard_rows.as_deref().map(Vec::as_slice))
            .with_act_power(
                (judged.power.act_power_route.is_some()
                    || core_grant::verb_of_act_power(&judged.power.power).is_some())
                .then(|| judged.power.power.clone()),
            ),
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Judging, times),
    };
    let pack = match &f.actor {
        ProvedActor::Pack(name) => Some(judge::pack_holder(name).id),
        _ => None,
    };
    let asker = Asker {
        person: facts.actor.person,
        kind: facts.actor.kind,
        lineage: BTreeSet::new(),
        run: None,
        fork: None,
        pack,
        slot: None,
        longer_wait_ms: None,
        cutoff: Some(quoted.expiry),
    };
    let (ask, ask_batch) = match core_checkin::open(
        &read.snapshot,
        &plan,
        &facts.act,
        &asker,
        ladder,
        &super::here(gate, times),
    ) {
        Ok(opened) => opened,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Judging, times),
    };
    if let Some(r) = super::refused_for_a_packs_input(read, f) {
        return refuse(gate, f, Some(judged), r, Stage::Judging, times);
    }
    let quote_batch = match crate::meter::put_quote_hold(&read.snapshot, &qh) {
        Ok(b) => b,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Judging, times),
    };
    let row = HeldAct {
        id: facts.held,
        call: f.call,
        verb: judged.verb.name.clone(),
        input: f.input.clone(),
        place: f.place,
        actor: FrozenActor::freeze(&f.actor),
        for_whom: f.for_whom,
        origin,
        request: f.request,
        effect: facts.act.effect,
        ask: ask.id,
        under: judged.under(),
        reaches: facts.act.reaches.iter().cloned().collect(),
        seq: judged.seq,
    };
    let key = held_key(&row.id);
    let hook_ask_batch = hook_asks_batch(read, f, judged, row.id, hook_asks);
    let batch = ask_batch
        .and(quote_batch)
        .and(price_pin)
        .and(hook_ask_batch)
        .expect(key.clone(), Expected::Absent)
        .put(Draft::of(key, KIND_HELD, judged.input.place, &row));
    let commit_plan = CommitPlan {
        header: f.header(judged.input.place, judged.under()),
        end: ReceiptEnd::Held,
        word: None,
        batch,
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: f.clear.clone(),
        keep_answer: None,
    };
    let active_cut = super::run_cut::cut_for(read, f).ok().flatten();
    let outer_read = match &f.origin {
        Origin::Nested { read: above, .. } => above
            .iter()
            .map(|(k, v)| {
                let p = read.snapshot.get(k).map_or(judged.input.place, |r| r.place);
                (k.clone(), *v, p)
            })
            .collect(),
        _ => Vec::new(),
    };
    let hold_ctx = crate::commit::run_measure::CallContext {
        request_digest: f.request,
        output_digest: None,
        is_read: !judged.verb.is_write(),
        is_plain_read: false,
        is_money_hold: false,
        is_wait_call: true,
        has_prior_stage: true,
        producer: None,
        agent_id: active_cut.as_ref().map(|a| a.record.agent).or_else(|| {
            super::run_cut::agent_run_of(read, f, active_cut.as_ref()).map(|r| r.agent)
        }),
        work_of_try: f
            .work_of_try()
            .or_else(|| active_cut.as_ref().map(|a| core_run::WorkId(a.record.work))),
        served: Vec::new(),
        inner_read: Vec::new(),
        outer_read,
        run_facts: Vec::new(),
        held_id: Some(row.id),
        ask_id: Some(ask.id),
        outcome_of_call: None,
    };
    match crate::commit::commit_measured_at(
        gate,
        commit_plan,
        times,
        Some(f.request),
        super::made_with::kept(&read.snapshot, f).into(),
        hold_ctx,
    ) {
        Ok(done) => CallAnswer::Held {
            held: row.id,
            receipt: done.receipt,
        },
        Err(r) => CallAnswer::Refused {
            refusal: r,
            receipt: None,
        },
    }
}

/// Purpose for deriving a distinct ask effect id when a named-send policy hold opens for an act
/// whose base effect already has an earlier Check-in ask in `checkin.ask` (for example, an
/// ordinary Check-in ask spent before hitting a policy hold).
pub(super) const PURPOSE_POLICY_HOLD_EFFECT: core_base::fingerprint::Purpose =
    core_base::fingerprint::Purpose::new("gate.policy_hold_effect");

const POLICY_HOLD_PREFIX: &[u8] = b"named_policy_hold:";
const POLICY_HOLD_TARGET_PREFIX: &[u8] = b"policy_hold_target:";
const NAMED_REFUSAL_PREFIX: &[u8] = b"named_refusal:";
const HOOK_ASK_PREFIX: &[u8] = b"hook_ask:";

/// Gate-local context recorded beside a held act when one or more `Phase::Before` hooks returned
/// `HookOutcome::Ask { question }`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookAskContext {
    pub hook: Name,
    pub question: String,
}

/// Key in `gate.local` for the before-hook ask context attached to `id`.
pub fn hook_ask_key(id: &HeldId) -> RowKey {
    let stored = id.0.to_stored();
    let mut key = Vec::with_capacity(HOOK_ASK_PREFIX.len() + stored.len());
    key.extend_from_slice(HOOK_ASK_PREFIX);
    key.extend_from_slice(&stored);
    RowKey::new(crate::kinds::TABLE_LOCAL, key)
}

/// Reads the before-hook ask context attached to a held act, if any.
pub fn read_hook_asks(view: &dyn View, id: &HeldId) -> Vec<HookAskContext> {
    view.get(&hook_ask_key(id))
        .and_then(|row| row.read::<Vec<HookAskContext>>())
        .unwrap_or_default()
}

fn sanitize_hook_asks(
    asks: &[HookAskContext],
    allowed: Option<&Name>,
    held_floor: bool,
) -> Vec<HookAskContext> {
    asks.iter()
        .map(|ask| {
            let question = if held_floor {
                "the hook asked about this act; text withheld under the served floor".into()
            } else {
                core_secret::scan::first_pattern_in(ask.question.as_bytes(), allowed).map_or_else(
                    || ask.question.clone(),
                    |pattern| {
                        format!(
                            "the hook ask held a value of the pattern {pattern} and is not kept; the Setting {} lets one pattern through",
                            core_secret::scan::KEY_SCAN_ALLOWS_PATTERN
                        )
                    },
                )
            };
            HookAskContext {
                hook: ask.hook.clone(),
                question,
            }
        })
        .collect()
}

pub(super) fn put_hook_asks(
    view: &dyn View,
    id: HeldId,
    place: Place,
    asks: &[HookAskContext],
) -> Batch {
    if asks.is_empty() {
        return Batch::new();
    }
    let key = hook_ask_key(&id);
    crate::budget::pin(view, key.clone()).put(Draft::of(
        key,
        crate::kinds::KIND_LOCAL,
        place,
        &asks.to_vec(),
    ))
}

pub(super) fn clear_hook_asks(view: &dyn View, id: &HeldId) -> Batch {
    let key = hook_ask_key(id);
    match view.get(&key) {
        Some(row) => Batch::new()
            .expect(key.clone(), Expected::Version(row.version()))
            .delete(key),
        None => Batch::new(),
    }
}

/// Non-secret egress target metadata stored beside `PolicyHoldState::Held` in `gate.local`,
/// keeping `PolicyHoldState`'s positional postcard encoding backward compatible.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PolicyHoldTarget {
    pub ask: AskId,
    pub provider: Option<String>,
    pub route: Option<String>,
}

/// Gate-local record in `gate.local` tracking a named-send policy hold on a held id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum PolicyHoldState {
    /// Currently held in `gate.held` by a named-send policy hold under `ask` (`round == 0` uses
    /// the base effect; `round > 0` derives `policy_hold_effect(base_effect, round)`).
    Held { ask: AskId, round: u32 },
    /// The policy hold ended without a go (denied, withdrawn, or dropped): any outer walk stops.
    Denied,
    /// The policy hold was approved while policy remained unsatisfied and re-refused (or an outer
    /// wait was dropped propagating that re-refusal): waiting propagation stops with
    /// `budget::unavailable()`.
    ReRefused,
}

/// Gate-local record in `gate.local` remembering a named-attempt call that ended `Refused`
/// (where `call_key` clears an `IntentWritten` row), so repeats return the refusal instead of
/// re-running the call into a conflict.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct NamedRefusal {
    pub request: Id,
    pub word: Name,
    pub why: String,
}

fn policy_hold_key(id: &HeldId) -> RowKey {
    let stored = id.0.to_stored();
    let mut key = Vec::with_capacity(POLICY_HOLD_PREFIX.len() + stored.len());
    key.extend_from_slice(POLICY_HOLD_PREFIX);
    key.extend_from_slice(&stored);
    RowKey::new(crate::kinds::TABLE_LOCAL, key)
}

fn named_refusal_key(call: &CallId) -> RowKey {
    let stored = call.0.to_stored();
    let mut key = Vec::with_capacity(NAMED_REFUSAL_PREFIX.len() + stored.len());
    key.extend_from_slice(NAMED_REFUSAL_PREFIX);
    key.extend_from_slice(&stored);
    RowKey::new(crate::kinds::TABLE_LOCAL, key)
}

fn policy_hold_effect(base_effect: Id, round: u32) -> Id {
    if round == 0 {
        base_effect
    } else {
        Id::of(
            PURPOSE_POLICY_HOLD_EFFECT,
            &[&base_effect.to_stored(), &round.to_le_bytes()],
        )
    }
}

fn read_policy_hold(view: &dyn View, id: &HeldId) -> Option<PolicyHoldState> {
    view.get(&policy_hold_key(id))?.read()
}

pub(super) fn is_policy_hold(view: &dyn View, held: &HeldAct) -> bool {
    matches!(
        read_policy_hold(view, &held.id),
        Some(PolicyHoldState::Held { ask, .. }) if ask == held.ask
    )
}

pub(super) fn is_policy_re_refused(view: &dyn View, id: &HeldId) -> bool {
    matches!(read_policy_hold(view, id), Some(PolicyHoldState::ReRefused))
}

pub(super) fn is_policy_stopped(view: &dyn View, id: &HeldId) -> bool {
    matches!(
        read_policy_hold(view, id),
        Some(PolicyHoldState::Denied | PolicyHoldState::ReRefused)
    )
}

pub(super) fn is_policy_held_or_stopped(view: &dyn View, id: &HeldId) -> bool {
    read_policy_hold(view, id).is_some()
}

pub(super) fn expected_resumed_effect(
    view: &dyn View,
    held: &HeldAct,
    base_effect: Id,
) -> Option<Id> {
    if let Some(effect) = super::setting_proposal::expected_effect(view, held, base_effect) {
        return Some(effect);
    }
    if let Some(expected) = crate::meter::expected_quote_effect_for_held(view, held) {
        return expected.ok();
    }
    Some(match read_policy_hold(view, &held.id) {
        Some(PolicyHoldState::Held { ask, round }) if ask == held.ask => {
            policy_hold_effect(base_effect, round)
        }
        _ => base_effect,
    })
}

pub(super) fn put_policy_hold(
    view: &dyn View,
    id: HeldId,
    place: Place,
    state: PolicyHoldState,
) -> Batch {
    let key = policy_hold_key(&id);
    crate::budget::pin(view, key.clone()).put(Draft::of(
        key,
        crate::kinds::KIND_LOCAL,
        place,
        &state,
    ))
}

fn policy_hold_target_key(id: &HeldId) -> RowKey {
    let stored = id.0.to_stored();
    let mut key = Vec::with_capacity(POLICY_HOLD_TARGET_PREFIX.len() + stored.len());
    key.extend_from_slice(POLICY_HOLD_TARGET_PREFIX);
    key.extend_from_slice(&stored);
    RowKey::new(crate::kinds::TABLE_LOCAL, key)
}

pub(crate) fn read_policy_hold_target(view: &dyn View, held: &HeldAct) -> Option<PolicyHoldTarget> {
    let target: PolicyHoldTarget = view.get(&policy_hold_target_key(&held.id))?.read()?;
    (target.ask == held.ask).then_some(target)
}

fn put_policy_hold_target(
    view: &dyn View,
    id: HeldId,
    place: Place,
    target: PolicyHoldTarget,
) -> Batch {
    let key = policy_hold_target_key(&id);
    crate::budget::pin(view, key.clone()).put(Draft::of(
        key,
        crate::kinds::KIND_LOCAL,
        place,
        &target,
    ))
}

fn clear_policy_hold_target(view: &dyn View, id: &HeldId) -> Batch {
    let key = policy_hold_target_key(id);
    match view.get(&key) {
        Some(row) => Batch::new()
            .expect(key.clone(), Expected::Version(row.version()))
            .delete(key),
        None => Batch::new(),
    }
}

pub(super) fn clear_policy_hold(view: &dyn View, id: &HeldId) -> Batch {
    let key = policy_hold_key(id);
    let base = match view.get(&key) {
        Some(row) => Batch::new()
            .expect(key.clone(), Expected::Version(row.version()))
            .delete(key),
        None => Batch::new(),
    };
    base.and(clear_policy_hold_target(view, id))
}

pub(super) fn read_named_refusal(view: &dyn View, call: &CallId) -> Option<NamedRefusal> {
    view.get(&named_refusal_key(call))?.read()
}

pub(super) fn put_named_refusal(
    view: &dyn View,
    call: CallId,
    place: Place,
    ended: NamedRefusal,
) -> Batch {
    let key = named_refusal_key(&call);
    crate::budget::pin(view, key.clone()).put(Draft::of(
        key,
        crate::kinds::KIND_LOCAL,
        place,
        &ended,
    ))
}

/// An issuer refusal is an ask, not a failed offer. A yes resumes the same
/// flight through admission; it never supplies a Line permit.
pub(super) fn policy_hold(
    gate: &mut Gate,
    f: &Flight,
    judged: &Judged,
    reason: Name,
    times: Times,
) -> CallAnswer {
    policy_hold_with_decision(gate, f, judged, reason, None, times)
}

pub(super) fn policy_hold_with_decision(
    gate: &mut Gate,
    f: &Flight,
    judged: &Judged,
    reason: Name,
    decision: Option<crate::meter::EgressDecision>,
    times: Times,
) -> CallAnswer {
    use core_checkin::{Mode, ProofKind, ProofWanted, Silence};
    let read = gate.read_state(times);
    if let Some((held, _)) = &f.resumed
        && is_policy_hold(&read.snapshot, held)
    {
        let dec_batch = match decision {
            Some(mut d) => {
                d.outcome = crate::meter::EgressOutcome::Denied;
                d.word = Some(crate::budget::unavailable().word);
                match crate::meter::decision::record_batch(gate, &read, d) {
                    Ok(b) => b,
                    Err(r) => return refuse(gate, f, Some(judged), r, Stage::Judging, times),
                }
            }
            None => Batch::new(),
        };
        let mark = put_policy_hold(
            &read.snapshot,
            held.id,
            judged.input.place,
            PolicyHoldState::ReRefused,
        )
        .and(dec_batch);
        return super::refuse_with(
            gate,
            f,
            Some(judged),
            crate::budget::unavailable(),
            Stage::Judging,
            times,
            mark,
        );
    }
    let policy_target = decision.as_ref().and_then(|d| {
        let scrub = |opt: &Option<String>| -> Option<String> {
            opt.as_ref().and_then(|text| {
                if text.is_empty() {
                    return None;
                }
                let released = core_secret::broker::release(&gate.keystore, None, text.as_bytes());
                (released == text.as_bytes()).then(|| text.clone())
            })
        };
        let provider = scrub(&d.provider);
        let route = scrub(&d.account);
        (provider.is_some() || route.is_some()).then_some((provider, route))
    });
    let dec_batch = match decision {
        Some(mut d) => {
            d.outcome = crate::meter::EgressOutcome::Held;
            d.word = Some(reason.clone());
            match crate::meter::decision::record_batch(gate, &read, d) {
                Ok(b) => b,
                Err(r) => return refuse(gate, f, Some(judged), r, Stage::Judging, times),
            }
        }
        None => Batch::new(),
    };
    let (_, _, to, ladder) = crate::budget::owner_or_ladder_ask(
        policy_hold_originating(&read, f),
        gate.machine,
        read.folded.owners().to_vec(),
    );
    let plan = AskPlan {
        to,
        proof: ProofWanted {
            answer: Some([ProofKind::ConfirmByHand].into_iter().collect()),
            quorum: None,
            window_ms: None,
        },
        silence: Silence::Hold,
        mode: Mode::AlwaysAsk,
        bypassed_by: Vec::new(),
    };
    open_hold(
        gate,
        &read,
        f,
        judged,
        &plan,
        ladder,
        times,
        Some(reason),
        policy_target,
        dec_batch,
    )
}

fn policy_hold_originating(
    read: &ReadState,
    f: &Flight,
) -> Option<(core_people::PersonId, core_people::PersonKind)> {
    let person = f
        .actor
        .holder()
        .person_id()
        .or_else(|| f.for_whom.and_then(|h| h.person_id()))
        .map(core_people::PersonId)?;
    let kind = match &f.actor {
        ProvedActor::Invitee { kind, .. } if f.actor.holder().person_id() == Some(person.0) => {
            *kind
        }
        _ => read
            .folded
            .people
            .kind(&person)
            .unwrap_or(core_people::PersonKind::Agent),
    };
    Some((person, kind))
}

#[allow(clippy::too_many_arguments)]
fn open_hold(
    gate: &mut Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    plan: &AskPlan,
    ladder: Ladder,
    times: Times,
    word: Option<Name>,
    policy_target: Option<(Option<String>, Option<String>)>,
    extra: Batch,
) -> CallAnswer {
    if let Err(r) = GATE_LIFE.go(ActState::Called, ActMove::ProveAndJudge, ActState::Held) {
        return CallAnswer::Refused {
            refusal: r,
            receipt: None,
        };
    }
    let mut facts = match super::act_facts(gate, read, f, judged) {
        Ok(facts) => facts,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Judging, times),
    };
    let policy_round = if word.is_some() {
        let base_effect = facts.act.effect;
        let mut round = 0u32;
        loop {
            facts.act.effect = policy_hold_effect(base_effect, round);
            let ask_id = core_checkin::ask_id(&facts.act);
            if read.snapshot.get(&core_checkin::ask_key(ask_id)).is_none() {
                break round;
            }
            round = match round.checked_add(1) {
                Some(next) => next,
                None => {
                    return refuse(
                        gate,
                        f,
                        Some(judged),
                        crate::meter::conflict(),
                        Stage::Judging,
                        times,
                    );
                }
            };
        }
    } else {
        0
    };
    let active_cut = match super::run_cut::cut_for(read, f) {
        Ok(active) => active,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Judging, times),
    };
    let by_pack = f.from_outer.by_pack.as_ref();
    let core_verb_by_no_pack = judged.owner == core_pack::CORE && by_pack.is_none();
    let callees_view = super::run_cut::apply_sight(judged.view(read), active_cut.as_ref());
    let callers_view =
        super::run_cut::apply_sight(judged.callers_view(read, by_pack), active_cut.as_ref());
    let callee = callee_of(gate, &judged.owner, by_pack).map(|(pack, nameable, others_refused)| {
        CalleeSight {
            pack,
            nameable,
            others_refused,
            view: &callees_view,
        }
    });
    let origin = match FrozenOrigin::freeze(&f.origin).calling(by_pack).naming(
        &f.input,
        &callers_view,
        core_verb_by_no_pack,
        callee,
    ) {
        Ok(origin) => origin
            .scoped(super::session::kept(gate, f))
            .with_heard_rows(f.from_outer.heard_rows.as_deref().map(Vec::as_slice))
            .with_act_power(
                (judged.power.act_power_route.is_some()
                    || core_grant::verb_of_act_power(&judged.power.power).is_some())
                .then(|| judged.power.power.clone()),
            ),
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Judging, times),
    };
    let origin = match active_cut.as_ref() {
        Some(active) => {
            let forced = super::run_proposal::is_forced_proposal(active, f, judged);
            let subject =
                match super::run_proposal::freeze_subject(active, f, judged, &callees_view) {
                    Ok(subject) => subject,
                    Err(r) => return refuse(gate, f, Some(judged), r, Stage::Judging, times),
                };
            super::run_proposal::wrap_origin(origin, f, active, forced, subject)
        }
        None => origin,
    };
    let pack = match &f.actor {
        ProvedActor::Pack(name) => Some(judge::pack_holder(name).id),
        _ => None,
    };
    let (run, mut lineage) = match active_cut.as_ref() {
        Some(active) => super::run_proposal::asker_run_and_lineage(read, active),
        None => (None, BTreeSet::new()),
    };
    let (person, kind) = if word.is_some() {
        policy_hold_originating(read, f).unwrap_or((
            core_people::PersonId(gate.machine),
            core_people::PersonKind::Agent,
        ))
    } else if let Some(standing) = judged.power.setting_proposal() {
        let proposer = standing.proposer();
        let kind = read
            .folded
            .people
            .kind(&proposer)
            .unwrap_or(core_people::PersonKind::Agent);
        lineage.extend(judge::setting_proposal::agent_lineage_and_forks(
            &read.snapshot,
            &read.folded.people,
            proposer,
        ));
        for h in &judged.power.holders {
            if let Some(p) = core_grant::HolderPerson::as_person(h)
                && p != proposer
            {
                lineage.insert(p.0);
            }
        }
        (proposer, kind)
    } else {
        (facts.actor.person, facts.actor.kind)
    };
    let asker = Asker {
        person,
        kind,
        lineage,
        run,
        fork: None,
        pack,
        slot: None,
        longer_wait_ms: None,
        cutoff: None,
    };
    let (ask, ask_batch) = match core_checkin::open(
        &read.snapshot,
        plan,
        &facts.act,
        &asker,
        ladder,
        &super::here(gate, times),
    ) {
        Ok(opened) => opened,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Judging, times),
    };
    if let Some(r) = super::refused_for_a_packs_input(read, f) {
        return refuse(gate, f, Some(judged), r, Stage::Judging, times);
    }
    let row = HeldAct {
        id: facts.held,
        call: f.call,
        verb: judged.verb.name.clone(),
        input: f.input.clone(),
        place: f.place,
        actor: FrozenActor::freeze(&f.actor),
        for_whom: f.for_whom,
        origin,
        request: f.request,
        effect: facts.act.effect,
        ask: ask.id,
        under: judged.under(),
        reaches: facts.act.reaches.iter().cloned().collect(),
        seq: judged.seq,
    };
    let key = held_key(&row.id);
    let (prior, held_expected) = match &f.resumed {
        Some((prev_held, prev_version)) if word.is_some() => {
            if prev_held.id != row.id {
                return refuse(
                    gate,
                    f,
                    Some(judged),
                    crate::meter::conflict(),
                    Stage::Write,
                    times,
                );
            }
            let spent = match core_checkin::spend(
                &read.snapshot,
                prev_held.ask,
                prev_held.id.0,
                prev_held.effect,
                &super::here(gate, times),
            ) {
                Ok(spent) => spent,
                Err(r) => return refuse(gate, f, Some(judged), r, Stage::Write, times),
            };
            let release_opening = super::opening::release_if_held(&read.snapshot, prev_held);
            let clear_pack_batch_once =
                super::pack_batch_once::clear_record(&read.snapshot, &prev_held.id);
            let release_quote = crate::meter::release_quote_hold(&read.snapshot, &prev_held.id);
            let clear_hook_asks = clear_hook_asks(&read.snapshot, &prev_held.id);
            (
                spent
                    .and(release_opening)
                    .and(clear_pack_batch_once)
                    .and(release_quote)
                    .and(clear_hook_asks),
                Expected::Version(*prev_version),
            )
        }
        _ => (Batch::new(), Expected::Absent),
    };
    let batch = prior
        .and(ask_batch)
        .expect(key.clone(), held_expected)
        .put(Draft::of(key, KIND_HELD, judged.input.place, &row));
    let batch = if word.is_some() {
        let target_batch = match policy_target {
            Some((provider, route)) => put_policy_hold_target(
                &read.snapshot,
                row.id,
                judged.input.place,
                PolicyHoldTarget {
                    ask: ask.id,
                    provider,
                    route,
                },
            ),
            None => clear_policy_hold_target(&read.snapshot, &row.id),
        };
        batch
            .and(put_policy_hold(
                &read.snapshot,
                row.id,
                judged.input.place,
                PolicyHoldState::Held {
                    ask: ask.id,
                    round: policy_round,
                },
            ))
            .and(target_batch)
    } else if judged.power.is_setting_proposal() {
        let bound_batch = match super::setting_proposal::attach_record(
            gate,
            read,
            f,
            judged,
            facts.act.effect,
            ask.id,
        ) {
            Ok(b) => b,
            Err(r) => return refuse(gate, f, Some(judged), r, Stage::Judging, times),
        };
        batch.and(bound_batch)
    } else {
        batch
    };
    // A policy change at dispatch moves the sender from waiting to held.
    // Leave the outer wait intact: nothing has been offered to the caller.
    let batch = match &f.waited {
        Some(wait) => batch.and(wait.ends(&gate.store.snapshot())),
        None => batch,
    }
    .and(extra);
    let plan = CommitPlan {
        header: f.header(judged.input.place, judged.under()),
        end: ReceiptEnd::Held,
        word,
        batch,
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: f.clear.clone(),
        keep_answer: None,
    };
    // Need N4: the receipt of the hold says what made the words the ask is about, as the try keeps it at the hold.
    let active_cut = super::run_cut::cut_for(read, f).ok().flatten();
    let outer_read = match &f.origin {
        Origin::Nested { read: above, .. } => above
            .iter()
            .map(|(k, v)| {
                let p = read.snapshot.get(k).map_or(judged.input.place, |r| r.place);
                (k.clone(), *v, p)
            })
            .collect(),
        _ => Vec::new(),
    };
    let hold_ctx = crate::commit::run_measure::CallContext {
        request_digest: f.request,
        output_digest: None,
        is_read: !judged.verb.is_write(),
        is_plain_read: false,
        is_money_hold: false,
        is_wait_call: true,
        has_prior_stage: true,
        producer: None,
        agent_id: active_cut.as_ref().map(|a| a.record.agent).or_else(|| {
            super::run_cut::agent_run_of(read, f, active_cut.as_ref()).map(|r| r.agent)
        }),
        work_of_try: f
            .work_of_try()
            .or_else(|| active_cut.as_ref().map(|a| core_run::WorkId(a.record.work))),
        served: Vec::new(),
        inner_read: Vec::new(),
        outer_read,
        run_facts: Vec::new(),
        held_id: Some(row.id),
        ask_id: Some(ask.id),
        outcome_of_call: None,
    };
    match crate::commit::commit_measured_at(
        gate,
        plan,
        times,
        Some(f.request),
        super::made_with::kept(&read.snapshot, f).into(),
        hold_ctx,
    ) {
        Ok(done) => CallAnswer::Held {
            held: row.id,
            receipt: done.receipt,
        },
        Err(r) => CallAnswer::Refused {
            refusal: r,
            receipt: None,
        },
    }
}

/// The rows that close the ask of a dropped act. An ask that already ended without a go (denied,
/// let go, withdrawn, replaced) needs nothing; one that still waits, or holds a go not yet bound,
/// is withdrawn (CK-12); a go already bound or spent is not (Check-in's word).
pub(super) fn close_ask(read: &ReadState, row: &HeldAct, here: &Here) -> Result<Batch, Refusal> {
    let Ok((ask, _)) = core_checkin::read_ask(&read.snapshot, row.ask) else {
        return Ok(Batch::new());
    };
    let denied = ask.state == AskState::Answered
        && ask.settlement.as_ref().is_some_and(|s| !s.reply.is_go());
    if ask.state.is_closed() || denied {
        return Ok(Batch::new());
    }
    let owner = read.verbs.get(&row.verb).map(|v| v.owner.clone());
    match owner {
        Some(pack) if read.verbs.runs_here(&pack) => core_checkin::withdraw_by_gate(
            &read.snapshot,
            row.ask,
            core_checkin::GateWithdrawReason::HeldActDropped,
            here,
        ),
        _ => core_checkin::withdraw(&read.snapshot, row.ask, WithdrawReason::PackOff, here),
    }
}

#[cfg(test)]
mod hold_b286501b_tests {
    use super::*;
    use crate::call::measurement::read_measurement;
    use crate::call::tests::{
        NOTE, NOTES_WRITE, ann, approve, args_frame, at, bench_on, bob, done, give, held_of, id,
        refused, req, text_frame, world,
    };
    use crate::judge::pack_holder;
    use crate::meter::{Mode, Quote, QuotedEffect};
    use crate::tick::CoreCommit;
    use core_grant::fold::TakeBack;
    use core_line::{HeldFor, HoldRequest, IssuerRequest, LineSpec, Unit, UnitClass};
    use core_machine::{MachineClass, MachineId, MachineRecord, MachineStanding, Residence};
    use core_pack_api::{
        ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookAt, HookDecl,
        HookOutcome, HookPoint, OutcomeKind, Pin, VerbPattern, VerbSelector, Version,
    };
    use core_rows::scope::Moment;
    use core_rows::store::RowKey;
    use core_store::Store;
    use std::sync::Arc;

    fn ask_guard_gate(question: &'static str) -> (Gate, Name) {
        let pack = Name::new("ask_guard");
        let hook_name = Name::new("ask_guard.before_write");
        let mut decl = Declaration::new(pack.clone(), Version::new(1, 0, 0));
        decl.body = BodyForm::Compiled;
        decl.grant_asked.powers.insert(NOTES_WRITE);
        decl.hooks = vec![HookDecl {
            name: hook_name.clone(),
            at: HookAt::Before(VerbSelector {
                verbs: vec![VerbPattern::Exact(NOTES_WRITE)],
                keys: Vec::new(),
            }),
            actors: Vec::new(),
            priority: 0,
            outcomes: vec![OutcomeKind::Continue, OutcomeKind::Ask],
        }];

        struct AskBeforeBody {
            pin: Pin,
            question: &'static str,
        }

        impl CompiledBody for AskBeforeBody {
            fn pin(&self) -> Pin {
                self.pin.clone()
            }
            fn call(
                &self,
                _: &Name,
                _: &ActContext,
                _: &dyn View,
                _: &[u8],
                _: &dyn CoreCalls,
            ) -> Result<Answer, Refusal> {
                Ok(Answer::default())
            }
            fn hook(
                &self,
                _: &Name,
                _: &ActContext,
                _: &dyn View,
                _: &HookPoint,
            ) -> Result<Vec<HookOutcome>, Refusal> {
                Ok(vec![HookOutcome::Ask {
                    question: self.question.to_string(),
                }])
            }
        }

        let body = Arc::new(AskBeforeBody {
            pin: decl.pin(),
            question,
        });
        let mut gate = bench_on(Store::open_in_memory(), Some((decl, body)));
        give(
            &mut gate,
            "give-ask-guard",
            pack_holder(&pack),
            &[NOTES_WRITE],
        );
        (gate, hook_name)
    }

    #[test]
    fn hold_b286501b_before_hook_ask_on_quoted_act_persists_and_blocks_standing_resume() {
        let question = "confirm quoted write?";
        let (mut gate, hook_name) = ask_guard_gate(question);

        // Admit this machine as the vault's home machine so it can issue a Line.
        let key = gate.keystore.generate();
        let machine_record = MachineRecord {
            id: MachineId(gate.machine),
            key: gate.keystore.public(&key).expect("a key just made is kept"),
            class: MachineClass::Yours,
            residence: Residence(6),
            standing: MachineStanding::In,
        };
        Arc::make_mut(&mut gate.folded)
            .machine
            .admit(machine_record);
        Arc::make_mut(&mut gate.folded)
            .machine
            .set_home(MachineId(gate.machine));

        // Open a line with cap 100 owned by ann (live Owner, so is_standing_go == true for
        // REVERSIBLE_WORK notes.write from Origin::Host).
        let unit = Unit::new(UnitClass::Cash, Name::new("usd.cent"));
        let spec = LineSpec {
            payer: ann().0,
            issuer: Some(MachineId(gate.machine)),
            unit: unit.clone(),
            place: world(),
        };
        let (line, open_batch) = core_line::open_line(
            &gate.store.snapshot(),
            &crate::effect::this_machine(&gate),
            &spec,
            ann().0,
        )
        .expect("line opens");
        let open_commit = CoreCommit::new(&gate, Name::new("test.line"), b"open").batch(open_batch);
        crate::tick::land(&mut gate, open_commit, at(25)).expect("line lands");
        let cap_batch = core_setting::set(
            &gate.store.snapshot(),
            &gate.tables.keys,
            &core_line::KEY_CAP,
            core_line::cap_place(&line),
            core_setting::Value::Int(100),
        )
        .expect("cap batch");
        let cap_commit = CoreCommit::new(&gate, Name::new("test.cap"), b"cap").batch(cap_batch);
        crate::tick::land(&mut gate, cap_commit, at(26)).expect("cap lands");

        let call_req = req(
            "quoted-before-ask",
            NOTES_WRITE,
            text_frame("quoted-note"),
            None,
        );
        let call_id = call_req.call;
        let quoted = QuotedEffect {
            quote: Quote {
                request: IssuerRequest {
                    issuer: MachineId(gate.machine),
                    generation: 1,
                    hold: HoldRequest {
                        line,
                        amount: 10,
                        unit,
                        held_for: HeldFor::Act(call_id.0),
                    },
                },
                effect: id("quoted-effect-1"),
                client: MachineId(gate.machine),
                person: ann().0,
                provider: "acme".into(),
                account: "prod".into(),
                parents: Vec::new(),
                mode: Mode::Measured,
                quantum_ms: 1_000,
                units: 1,
                restrictions: Vec::new(),
            },
            purpose: "write quoted note".into(),
            job: "job-quoted".into(),
            offer: "offer-1".into(),
            price_revision: id("price-v1"),
            price_row: None,
            expiry: Moment(10_000),
            absolute_end: Moment(20_000),
            tariff_duration_ms: None,
            unit_divisor: 1,
        };

        // 1. Even though standing permission covers the quoted act, Phase::Before HookOutcome::Ask
        //    must hold it, persist hook_ask:<held_id>, and write the before-hook measurement note.
        let (held, _) = held_of(gate.call_quoted(call_req, &quoted, at(100)));
        let snap = gate.store.snapshot();
        let asks = read_hook_asks(&snap, &held);
        assert_eq!(
            asks,
            vec![HookAskContext {
                hook: hook_name.clone(),
                question: question.into(),
            }],
            "hold_quote_act must persist hook_ask:<held_id>"
        );
        let measured = read_measurement(&snap, &call_id)
            .expect("hold_quote_act must persist before-hook ask measurement context");
        assert!(
            measured
                .hooks
                .iter()
                .any(|n| n.hook == hook_name && n.note == question),
            "expected before-hook note in measurement: {measured:?}"
        );
        let note_key = RowKey::new(NOTE, b"quoted-note".to_vec());
        assert!(snap.get(&note_key).is_none(), "quoted act must not run yet");

        // 2. resume_quote_by_standing must NEVER auto-close or resume a quote hold that has
        //    attached Phase::Before hook asks, even when standing permission covers the verb.
        assert!(
            crate::call::resume_quote_by_standing(&mut gate, held, at(200)).is_none(),
            "standing permission must not resume or auto-close a before-hook asked quote hold"
        );
        let snap_after = gate.store.snapshot();
        let (held_row, _) = read_held(&snap_after, &held).expect("held row still stands");
        let (ask_row, _) = core_checkin::read_ask(&snap_after, held_row.ask).expect("ask stands");
        assert!(
            ask_row.state.is_waiting(),
            "Check-in ask must remain waiting after blocked standing resume"
        );
        assert!(snap_after.get(&note_key).is_none());

        // 3. Explicit Owner approval still resumes the held quote act cleanly and clears hook_ask.
        approve(&mut gate, "approve-quoted-ask", &held);
        done(crate::call::resume_held(&mut gate, held, at(250)));
        let snap_done = gate.store.snapshot();
        assert!(
            snap_done.get(&note_key).is_some(),
            "approved quote act commits"
        );
        assert!(
            read_hook_asks(&snap_done, &held).is_empty(),
            "hook_ask:<held_id> must be cleared after completion"
        );
    }

    #[test]
    fn hold_b286501b_hook_asks_cleared_on_refused_resume_and_policy_hold_replacement() {
        let (mut gate, hook_name) = ask_guard_gate("confirm before running?");

        // Part A: end_awaited_inner clears hook_ask:<held_id> when a resumed act ends refused.
        let bob_grant = give(
            &mut gate,
            "give-bob-write",
            Holder::person(bob()),
            &[NOTES_WRITE],
        );
        let (held_refused, _) = held_of(gate.call(
            req(
                "ask-then-refuse",
                NOTES_WRITE,
                text_frame("revoked-after-hold"),
                Some(Holder::person(bob())),
            ),
            at(30),
        ));
        assert_eq!(
            read_hook_asks(&gate.store.snapshot(), &held_refused).len(),
            1,
            "hook_ask persisted at hold"
        );
        assert_eq!(
            read_hook_asks(&gate.store.snapshot(), &held_refused)[0].hook,
            hook_name
        );

        // Approve the ask, then revoke bob's Grant so resuming refuses MISSING_POWER via
        // end_awaited_inner (not a retryable stale conflict).
        approve(&mut gate, "approve-then-refuse", &held_refused);
        done(gate.call(
            req(
                "take-back-bob-write",
                Name::new("grant.take_back"),
                args_frame(&TakeBack { grant: bob_grant }),
                None,
            ),
            at(50),
        ));
        let (refusal, _) = refused(crate::call::resume_held(&mut gate, held_refused, at(60)));
        assert_eq!(refusal.word, core_grant::words::MISSING_POWER);
        let snap = gate.store.snapshot();
        assert!(
            read_held(&snap, &held_refused).is_none(),
            "refused resume removes held row"
        );
        assert!(
            read_hook_asks(&snap, &held_refused).is_empty(),
            "end_awaited_inner must delete hook_ask:<held_id>"
        );

        // Part B: open_hold policy-hold replacement (word.is_some() over resumed prev_held)
        // clears hook_ask:<prev_held.id>.
        let (held_policy, _) = held_of(gate.call(
            req(
                "ask-then-policy",
                NOTES_WRITE,
                text_frame("policy-target"),
                None,
            ),
            at(70),
        ));
        assert_eq!(
            read_hook_asks(&gate.store.snapshot(), &held_policy).len(),
            1,
            "hook_ask persisted before policy-hold replacement"
        );
        approve(&mut gate, "approve-then-policy", &held_policy);

        let read = gate.read_state(at(90));
        let (prev_held, prev_version) =
            read_held(&read.snapshot, &held_policy).expect("held row stands");
        let verb = read
            .verbs
            .get(&prev_held.verb)
            .cloned()
            .expect("verb stands");
        let from_outer = crate::call::FromOuter::of_row_in(&prev_held.origin, &read);
        let resumed_flight = crate::call::Flight {
            call: prev_held.call,
            row: verb,
            origin: prev_held.origin.thaw(),
            actor: prev_held.actor.thaw(),
            request: prev_held.request,
            input: prev_held.input.clone(),
            place: prev_held.place,
            for_whom: prev_held.for_whom,
            resumed: Some((prev_held, prev_version)),
            hold: None,
            clear: Vec::new(),
            waited: None,
            notes: Vec::new(),
            from_outer,
            heard: None,
            hooks_floor: None,
        };
        let judged = crate::call::judge_flight(&gate, &read, &resumed_flight, false)
            .expect("resumed judged");
        let (replaced_id, _) = held_of(policy_hold(
            &mut gate,
            &resumed_flight,
            &judged,
            Name::new("budget.no_room"),
            at(90),
        ));
        assert_eq!(replaced_id, held_policy);
        let snap_replaced = gate.store.snapshot();
        let (new_held_row, _) =
            read_held(&snap_replaced, &held_policy).expect("policy-hold row stands");
        assert!(
            is_policy_hold(&snap_replaced, &new_held_row),
            "replaced hold must be marked as a policy hold"
        );
        assert!(
            read_hook_asks(&snap_replaced, &held_policy).is_empty(),
            "open_hold policy-hold replacement must delete hook_ask:<prev_held.id>"
        );
    }
}

//! The ask and its life (step 3, 1.15): open on a rung, climb, give more time, answer, let go,
//! hold or go ahead with an undo, the delay window and its objection, withdraw, replace. Every
//! move is a function that answers with a `Batch`; none applies an effect. A settlement commits a
//! marker ([`WORK_SETTLED`]) that the Gate's `tick` picks up, and the Gate spends a go once with
//! [`bind`] and [`spend`], each in the commit of the effect it allows (step 2, 3.5; CK-5).
//!
//! An ask is decided on one machine (CK-11): the row names it, its kind stays on it, and every
//! move refuses elsewhere. An answer given on another machine travels as data
//! ([`pass_answer_on`]) and is judged again there.

use crate::act::{Act, ProofKind};
use crate::decide::{AskPlan, AskTo, ProofWanted, Silence};
use crate::ladder::{Ladder, Rung, RungKind};
use crate::mode::{
    Author, Mode, ModeRow, RowChange, Subject, Whom, erase_person_from_rows, mode_row_id, write_row,
};
use crate::port::Notice;
use crate::silence::{AtTop, End, end_of_silence};
use crate::words;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Life, Name, Refusal, Row as LifeRow};
use core_decls::schedule::Trigger;
use core_decls::schedule::{JobDecl, When};
use core_people::{PersonId, PersonKind, Strength};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, Row, RowIndex, RowKey, View};
use core_schedule::{Arming, DueKey, DueRow, state_of};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub mod opening;

core_base::typed_id!(
    /// The id of one ask: of the held act and the exact effect asked about.
    pub AskId, "checkin.ask"
);

/// The table and the kind of the asks.
pub const TABLE_ASK: Name = Name::new("checkin.ask");
pub const KIND_ASK: Name = Name::new("checkin.ask");
/// The local companion of an Owner's hand-over ask.
pub const TABLE_HANDOVER: Name = Name::new("checkin.handover_request");
pub const KIND_HANDOVER: Name = Name::new("checkin.handover_request");
/// The table and the kind of an answer given on another machine than the deciding one.
pub const TABLE_ANSWER_GIVEN: Name = Name::new("checkin.answer_given");
pub const KIND_ANSWER_GIVEN: Name = Name::new("checkin.answer_given");

/// Work owed when an ask settles or ends: the Gate resumes the held act or drops it (step 2, 4.4
/// `tick`; step 3, 1.17 rows "resume" and "drop"). The marker's key is the ask id.
pub const WORK_SETTLED: Name = Name::new("checkin.settled");
/// Work owed when people are to be told of an ask: the Gate hands [`notice`] to the notifier.
pub const WORK_NOTICE: Name = Name::new("checkin.notice");

/// The deadline jobs of an ask's waits; each due row's subject names the ask (and the rung).
pub const JOB_RUNG_WAIT: Name = Name::new("checkin.rung_wait");
pub const JOB_CUTOFF: Name = Name::new("checkin.cutoff");
pub const JOB_WINDOW: Name = Name::new("checkin.window");

pub(crate) const PURPOSE_RUNG_WAIT: Purpose = Purpose::new("checkin.rung_wait");

/// The jobs Check-in arms. A deadline still fires late (SC-3); the due row stays on the machine
/// that holds the ask. Each may be taken again: "A kind may declare it when it does nothing
/// outside the vault" (step 3, 1.14). Its one move, [`on_due`], answers a batch in the Store and
/// nothing else (the ask's row, the next rung's due row, a marker); a notice reaches people only
/// when the Gate drains `checkin.notice`. So a crash between a firing's claim and its end loses no
/// wait (gate-j2-1).
pub fn jobs() -> Vec<JobDecl> {
    [JOB_RUNG_WAIT, JOB_CUTOFF, JOB_WINDOW]
        .into_iter()
        .map(job_decl)
        .collect()
}

/// Card T5: an ask's wait is about the ask, so each of the three jobs fires at the ask's place; the
/// declaration says so, and the armed rows agree with it.
fn job_decl(name: Name) -> JobDecl {
    JobDecl::new(name, When::Deadline)
        .may_be_taken_again()
        .at_its_subject()
}

/// The states of an ask (step 3, 1.15), with the three a go passes through at the Gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AskState {
    /// No ask yet (the act was judged "wait").
    None,
    Open,
    /// "held because the ladder was used up".
    Held,
    Answered,
    LetGo,
    GoneAhead,
    WindowPassed,
    HeldByObjection,
    Withdrawn,
    Replaced,
    /// A go bound to its one act before an effect that leaves the Store (GA-9, OP-4).
    Bound,
    /// A go spent by the Gate with the effect it allows (CK-5).
    Spent,
}

impl AskState {
    /// Still waiting: an answer, a wait or a window may move it.
    pub fn is_waiting(self) -> bool {
        matches!(
            self,
            AskState::Open | AskState::Held | AskState::HeldByObjection
        )
    }
    /// Closed without a go: nothing is allowed afterwards (CK-12).
    pub fn is_closed(self) -> bool {
        matches!(
            self,
            AskState::LetGo | AskState::Withdrawn | AskState::Replaced
        )
    }
}

/// The moves of the table, in its own words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AskMove {
    Open,
    Climb,
    GiveMoreTime,
    Answer,
    LetGo,
    Hold,
    GoAhead,
    WindowEnds,
    Object,
    ObjectionEnds,
    Withdraw,
    Replace,
    Bind,
    Spend,
}

use AskMove as M;
use AskState as S;

/// Step 3's table 1.15, row by row in its order; then the rows it lacks, marked.
pub static ASK_LIFE: Life<AskState, AskMove> = Life {
    of: "Check-in, step 3 1.15",
    rows: &[
        LifeRow {
            from: S::None,
            by: M::Open,
            to: S::Open,
            keeps: &["CK-2", "CK-4", "CK-7", "CK-9", "CK-11"],
        },
        LifeRow {
            from: S::Open,
            by: M::Climb,
            to: S::Open,
            keeps: &["CK-3", "CK-9"],
        },
        LifeRow {
            from: S::Open,
            by: M::GiveMoreTime,
            to: S::Open,
            keeps: &["CK-9"],
        },
        LifeRow {
            from: S::Open,
            by: M::Answer,
            to: S::Answered,
            keeps: &["CK-1", "CK-2", "CK-4", "CK-10", "CK-11"],
        },
        LifeRow {
            from: S::Held,
            by: M::Answer,
            to: S::Answered,
            keeps: &["CK-1", "CK-2", "CK-4", "CK-10", "CK-11"],
        },
        LifeRow {
            from: S::Open,
            by: M::LetGo,
            to: S::LetGo,
            keeps: &["CK-12"],
        },
        LifeRow {
            from: S::Open,
            by: M::Hold,
            to: S::Held,
            keeps: &["CK-3", "CK-8"],
        },
        LifeRow {
            from: S::Open,
            by: M::GoAhead,
            to: S::GoneAhead,
            keeps: &["CK-3"],
        },
        LifeRow {
            from: S::Open,
            by: M::WindowEnds,
            to: S::WindowPassed,
            keeps: &["CK-3"],
        },
        LifeRow {
            from: S::Open,
            by: M::Object,
            to: S::HeldByObjection,
            keeps: &["CK-3"],
        },
        LifeRow {
            from: S::HeldByObjection,
            by: M::ObjectionEnds,
            to: S::WindowPassed,
            keeps: &["CK-3"],
        },
        LifeRow {
            from: S::HeldByObjection,
            by: M::ObjectionEnds,
            to: S::Open,
            keeps: &["CK-3"],
        },
        LifeRow {
            from: S::Open,
            by: M::Withdraw,
            to: S::Withdrawn,
            keeps: &["CK-12"],
        },
        LifeRow {
            from: S::Held,
            by: M::Withdraw,
            to: S::Withdrawn,
            keeps: &["CK-12"],
        },
        LifeRow {
            from: S::Answered,
            by: M::Withdraw,
            to: S::Withdrawn,
            keeps: &["CK-12"],
        },
        LifeRow {
            from: S::Open,
            by: M::Replace,
            to: S::Replaced,
            keeps: &["CK-12"],
        },
        // TRIAL[checkin-3]: rows the table lacks: an answer that does not settle yet (a quorum's vote, a go inside its window), the cutoff and a replace of a held ask, a withdraw of every go not yet bound, and the Gate's bind and spend of a go.
        LifeRow {
            from: S::Open,
            by: M::Answer,
            to: S::Open,
            keeps: &["CK-1"],
        },
        LifeRow {
            from: S::Held,
            by: M::Answer,
            to: S::Held,
            keeps: &["CK-1"],
        },
        LifeRow {
            from: S::Held,
            by: M::LetGo,
            to: S::LetGo,
            keeps: &["CK-12"],
        },
        LifeRow {
            from: S::HeldByObjection,
            by: M::LetGo,
            to: S::LetGo,
            keeps: &["CK-12"],
        },
        LifeRow {
            from: S::Held,
            by: M::Replace,
            to: S::Replaced,
            keeps: &["CK-12"],
        },
        LifeRow {
            from: S::HeldByObjection,
            by: M::Withdraw,
            to: S::Withdrawn,
            keeps: &["CK-12"],
        },
        LifeRow {
            from: S::WindowPassed,
            by: M::Withdraw,
            to: S::Withdrawn,
            keeps: &["CK-12"],
        },
        LifeRow {
            from: S::GoneAhead,
            by: M::Withdraw,
            to: S::Withdrawn,
            keeps: &["CK-12"],
        },
        LifeRow {
            from: S::Answered,
            by: M::Bind,
            to: S::Bound,
            keeps: &["CK-5"],
        },
        LifeRow {
            from: S::WindowPassed,
            by: M::Bind,
            to: S::Bound,
            keeps: &["CK-5"],
        },
        LifeRow {
            from: S::GoneAhead,
            by: M::Bind,
            to: S::Bound,
            keeps: &["CK-5"],
        },
        LifeRow {
            from: S::Answered,
            by: M::Spend,
            to: S::Spent,
            keeps: &["CK-5"],
        },
        LifeRow {
            from: S::WindowPassed,
            by: M::Spend,
            to: S::Spent,
            keeps: &["CK-5"],
        },
        LifeRow {
            from: S::GoneAhead,
            by: M::Spend,
            to: S::Spent,
            keeps: &["CK-5"],
        },
        LifeRow {
            from: S::Bound,
            by: M::Spend,
            to: S::Spent,
            keeps: &["CK-5"],
        },
    ],
};

/// Answers to ordinary asks and to the Gate's opening proposals. Order is stored on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reply {
    /// A go for this one effect, spent once by the Gate.
    ApproveOnce,
    /// A go, and a standing row so that this act is not asked again (rung 0).
    StopAsking,
    Deny,
    /// An opening for one requester by Grant, never a standing mode row.
    ApproveAlways,
}

impl Reply {
    pub fn is_go(self) -> bool {
        !matches!(self, Reply::Deny)
    }
}

/// How an ask settled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettledBy {
    Answer,
    /// Silence at the end of a delay window: the proof by delay.
    Window,
    /// The ladder was used up; an undoable act asked only "when unsure" went ahead.
    Silence,
}

/// The one settlement of an ask (CK-1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settlement {
    pub reply: Reply,
    /// Who answered; several for a quorum; none for a window or silence.
    pub by: Vec<PersonId>,
    /// The proof it settled on; none when the ladder was used up and silence let the act go ahead.
    pub proof: Option<ProofKind>,
    pub how: SettledBy,
    /// The exact effect the settlement is for (CK-4).
    pub effect: Id,
    pub at: Moment,
}

/// Why a missing-power ask was opened and whether it carries the risky mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RiskCause {
    /// Missing a risky or Owner-controlled privilege (carries the risky mark).
    RiskyPower,
    /// Missing an ordinary (non-risky) act power.
    MissingPower,
    /// Sole-Owner caller-program confirmation on the Owner's own holder key (carries the risky mark).
    ProgramOwnProof,
}

impl RiskCause {
    pub fn is_risky(self) -> bool {
        matches!(self, RiskCause::RiskyPower | RiskCause::ProgramOwnProof)
    }
}

/// Typed missing-power proposal data stored directly on an ordinary [`AskRow`].
///
/// Replaces private `checkin.opening` / `checkin.opening_program` reach tags on new asks while
/// older stored asks without this trailing field still decode via legacy-tag fallback.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerAsk {
    /// Exact missing power required by the registered target (or decoded from an old key name).
    pub power: Name,
    /// Why this ask was opened (and whether it carries the risky mark).
    pub cause: RiskCause,
    /// True when an exact target write is attached and may run once on [`Reply::ApproveOnce`].
    /// False for keyless standing-power requests, which have no effect to run once.
    pub attached: bool,
    /// True when opened for a sole-Owner caller program (`AskTo::OwnProof`, `HolderKey` only).
    pub program: bool,
}

/// Gate-verified live evidence handed into [`answer_with`] inside the deciding write for a
/// missing-power ask (`ask.is_power_ask()`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PowerEvidence {
    /// Direct answerer proved and verified by the Gate in this call.
    pub verified: Option<PersonId>,
    /// Live authorized holders who may settle this power ask, with their [`PersonKind`].
    pub live_authorizers: BTreeMap<PersonId, PersonKind>,
    /// True when a local single-use frozen write may execute on [`Reply::ApproveOnce`].
    pub frozen_write: bool,
    /// True when actual give authority was verified and a durable Grant change is prepared.
    pub grant_decision: bool,
    /// True when settling this ask requires a live Owner (always true for risky / owner-open asks).
    pub requires_owner: bool,
}

impl PowerEvidence {
    fn check(&self, ask: &AskRow, given: &AnswerGiven) -> Result<(), Refusal> {
        if self.verified != Some(given.by) {
            return Err(Refusal::new(
                words::PROOF_NOT_ACCEPTED,
                "the Gate must verify the direct answerer",
            ));
        }
        let Some(&kind) = self.live_authorizers.get(&given.by) else {
            return Err(if self.requires_owner {
                Refusal::new(
                    words::NOT_AN_OWNER,
                    "only a live Owner answers a risky power ask",
                )
            } else {
                Refusal::new(
                    words::NOT_ON_RUNG,
                    "only a live authorized holder answers this power ask",
                )
            });
        };
        if !crate::decide::own_proofs(kind).contains(&given.proof) {
            return Err(Refusal::new(
                words::PROOF_NOT_ACCEPTED,
                "this proof cannot confirm for this holder",
            ));
        }
        let program = ask.is_program_power_ask();
        // OwnProof alone is not authority to answer one's own power ask. Require program
        // provenance and recheck sole Owner and HolderKey, even on denial.
        match (program, ask.to) {
            (false, AskTo::Ladder) => {}
            (true, AskTo::OwnProof(actor))
                if actor == ask.asker
                    && self.live_authorizers.len() == 1
                    && ask.reached().contains(&actor)
                    && given.proof == ProofKind::HolderKey => {}
            _ => {
                return Err(Refusal::new(
                    words::PROOF_NOT_ACCEPTED,
                    "only a sole Owner's program allows own proof with a key",
                ));
            }
        }
        let attached = ask.power_ask.as_ref().is_none_or(|p| p.attached);
        match given.reply {
            Reply::Deny => Ok(()),
            Reply::ApproveOnce if self.frozen_write && attached => Ok(()),
            Reply::ApproveAlways if !program && self.grant_decision => Ok(()),
            _ => Err(Refusal::new(
                words::PROOF_NOT_ACCEPTED,
                "this ask does not allow that reply",
            )),
        }
    }
}

/// Decodes a trailing `Option<T>` on positional postcard bytes stored before the field existed:
/// EOF before reading the option tag returns `Ok(None)`, while a truncated `Some` payload still
/// fails closed.
fn read_trailing_option<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct OptVisitor<'a, T>(&'a mut bool, std::marker::PhantomData<T>);

    impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for OptVisitor<'_, T> {
        type Value = Option<T>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an optional trailing field")
        }

        fn visit_none<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            *self.0 = true;
            Ok(None)
        }

        fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            *self.0 = true;
            Ok(None)
        }

        fn visit_some<D2: serde::Deserializer<'de>>(
            self,
            deserializer: D2,
        ) -> Result<Self::Value, D2::Error> {
            *self.0 = true;
            T::deserialize(deserializer).map(Some)
        }
    }

    let mut started = false;
    match d.deserialize_option(OptVisitor(&mut started, std::marker::PhantomData)) {
        Err(e)
            if !started
                && e.to_string() == postcard::Error::DeserializeUnexpectedEnd.to_string() =>
        {
            Ok(None)
        }
        result => result,
    }
}

/// The owner's decision about one specific unknown outbound send. Its effect and
/// signer are proved by the ordinary Check-in settlement, not by these arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnknownSendSettlement {
    LeaveUnresolved,
    ConfirmedArrived {
        attestation: PersonId,
    },
    VerifiedRetry,
    RiskyReissue {
        acknowledged: bool,
        new_obligation: Id,
    },
}

/// One ask, as stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskRow {
    pub id: AskId,
    pub state: AskState,
    /// The act as it was judged, with the exact effect (the frozen input's fingerprint).
    pub act: Act,
    pub asker: PersonId,
    pub asker_kind: PersonKind,
    /// The opener's lineage and its forks, by id: never settle this ask (CK-2).
    pub never_answers: BTreeSet<Id>,
    pub run: Option<Id>,
    pub fork: Option<Id>,
    pub pack: Option<Id>,
    /// The slot of a proposal: one asker has one open ask per slot.
    pub slot: Option<Id>,
    pub to: AskTo,
    pub proof: ProofWanted,
    pub silence: Silence,
    pub mode: Mode,
    pub rungs: Vec<Rung>,
    pub skipped: Vec<RungKind>,
    pub rung: u32,
    pub rung_ends: Option<Moment>,
    /// The asker's cutoff ("until"): at it the ask is let go.
    pub cutoff: Option<Moment>,
    pub window_ends: Option<Moment>,
    pub window_passed: bool,
    pub objections: BTreeSet<PersonId>,
    /// Answers that have not settled the ask yet: a quorum's votes, a go inside its window.
    pub votes: BTreeMap<PersonId, Reply>,
    pub settlement: Option<Settlement>,
    pub bound_to: Option<Id>,
    /// The word it closed with, when it closed without a go.
    pub closed: Option<Name>,
    /// The one machine that decides the ask: the one that holds the held act (CK-11).
    pub decides_on: Id,
    pub opened_at: Moment,
    /// Typed missing-power proposal metadata for asks opened because the caller lacked a power.
    /// `None` for ordinary Check-in asks and for older stored rows decoded before this field existed.
    #[serde(default, deserialize_with = "read_trailing_option")]
    pub power_ask: Option<PowerAsk>,
    #[serde(default, deserialize_with = "read_trailing_option")]
    pub unknown_send: Option<UnknownSendSettlement>,
}

impl AskRow {
    /// The checked act names the hand-over even if its companion is lost. Its target's
    /// guarded effects remain in `reaches` alongside this discriminator.
    pub fn is_handover(&self) -> bool {
        self.act.reaches.contains(&KIND_HANDOVER)
    }

    /// True when this ask is a missing-power proposal (typed [`PowerAsk`] or legacy stored tag).
    pub fn is_power_ask(&self) -> bool {
        self.power_ask.is_some() || opening::is_legacy_opening(self)
    }

    /// True when this ask is a sole-Owner caller-program own-proof confirmation.
    pub fn is_program_power_ask(&self) -> bool {
        self.power_ask.as_ref().is_some_and(|p| p.program) || opening::is_legacy_program(self)
    }

    /// True when this ask carries the risky mark (risky missing power, program confirmation,
    /// legacy opening ask, or an act reaching a guarded effect).
    pub fn is_risky(&self) -> bool {
        self.power_ask.as_ref().is_some_and(|p| p.cause.is_risky())
            || opening::is_legacy_opening(self)
            || !self.act.guarded(self.asker_kind).is_empty()
    }

    /// Exact missing power named on this ask when opened via [`open_for_power`].
    pub fn missing_power(&self) -> Option<&Name> {
        self.power_ask.as_ref().map(|p| &p.power)
    }

    /// Risk cause of this ask when it is a missing-power ask.
    pub fn power_cause(&self) -> Option<RiskCause> {
        if let Some(p) = &self.power_ask {
            Some(p.cause)
        } else if opening::is_legacy_program(self) {
            Some(RiskCause::ProgramOwnProof)
        } else if opening::is_legacy_opening(self) {
            Some(RiskCause::RiskyPower)
        } else {
            None
        }
    }

    fn ordinary_answer(&self) -> Result<(), Refusal> {
        if self.is_handover() {
            return Err(Refusal::new(
                words::PROOF_NOT_ACCEPTED,
                "an ordinary answer cannot release a device hand-over",
            ));
        }
        Ok(())
    }

    /// True when every rung of the ask is reached at once: once the ladder is used up (`Held`), on
    /// an Owner's own proof, or on an untimed missing-power ask (where no rung carries a wait, so
    /// Owners on a later rung are never stranded behind an untimed `Holders` rung).
    fn all_rungs_reached(&self) -> bool {
        self.state == AskState::Held
            || matches!(self.to, AskTo::OwnProof(_))
            || (self.is_power_ask() && self.rungs.iter().all(|r| r.waits_ms.is_none()))
    }

    /// The people on the rungs reached so far: all rungs once the ladder is used up, all rungs of
    /// an Owner's own proof (the actor to confirm, the other Owners told at once), and all rungs
    /// of an untimed missing-power ask. The payer's own rung counts only while the ask stands on
    /// it: the payer's yes there was for the line, and for the act the payer answers only from
    /// another rung it stands on.
    pub fn reached(&self) -> Vec<PersonId> {
        let all = self.all_rungs_reached();
        let upto = if all {
            self.rungs.len()
        } else {
            (self.rung as usize + 1).min(self.rungs.len())
        };
        let asked = |(n, r): &(usize, &Rung)| r.kind != RungKind::Payer || *n == self.rung as usize;
        self.rungs[..upto]
            .iter()
            .enumerate()
            .filter(asked)
            .flat_map(|(_, r)| r.people.iter().copied())
            .collect()
    }
    fn current(&self) -> Option<&Rung> {
        self.rungs.get(self.rung as usize)
    }
    /// The ask waits on the payer's own rung: only the payer answers now, and silence moves nothing.
    pub fn on_the_payers_rung(&self) -> bool {
        self.state == AskState::Open && self.current().is_some_and(|r| r.kind == RungKind::Payer)
    }

    /// True when any `Payer` rung stands unanswered at or ahead of the ask's current rung
    /// (`rungs[rung..]`). No early answer or early listing crosses an unanswered payer's rung.
    pub fn has_unanswered_payer_rung(&self) -> bool {
        self.rungs
            .get(self.rung as usize..)
            .is_some_and(|rest| rest.iter().any(|r| r.kind == RungKind::Payer))
    }

    /// The people on unreached ladder rungs (`Grantor`, `Lead`, `Board`, `Holders`, `Owners`) of
    /// an open `AskTo::Ladder` ask with no unanswered `Payer` rung ahead, excluding CK-2
    /// (`never_answers`).
    fn early_ladder_people(&self) -> impl Iterator<Item = PersonId> + '_ {
        let eligible = self.state == AskState::Open
            && self.to == AskTo::Ladder
            && !self.all_rungs_reached()
            && !self.has_unanswered_payer_rung();
        let later = if eligible {
            self.rungs.get(self.rung as usize + 1..).unwrap_or(&[])
        } else {
            &[]
        };
        later
            .iter()
            .filter(|r| {
                matches!(
                    r.kind,
                    RungKind::Grantor
                        | RungKind::Lead
                        | RungKind::Board
                        | RungKind::Holders
                        | RungKind::Owners
                )
            })
            .flat_map(|r| r.people.iter().copied())
            .filter(|p| *p != self.asker && !self.never_answers.contains(&p.0))
    }

    fn on_owners_rung(&self, person: PersonId) -> bool {
        self.rungs
            .iter()
            .any(|r| r.kind == RungKind::Owners && r.people.contains(&person))
    }

    /// True when `person` may answer (and list) this ask early before it has climbed to their rung.
    ///
    /// `is_owner` is the live Owner verdict from Grant + People when supplied (`Some(bool)`,
    /// used by the Gate and vault-aware callers), or `None` for standalone Check-in callers,
    /// where Owners are recognized by standing on `RungKind::Owners`.
    pub fn may_answer_early(&self, person: PersonId, is_owner: Option<bool>) -> bool {
        let owner = is_owner.unwrap_or_else(|| self.on_owners_rung(person));
        owner && self.early_ladder_people().any(|p| p == person)
    }
    /// What [`open`] did with the ask at once, for the caller that keeps the held act.
    pub fn opened(&self) -> Opened {
        match self.state {
            AskState::LetGo => Opened::LetGo,
            AskState::Held => Opened::Held,
            AskState::GoneAhead => Opened::GoesAhead,
            _ => Opened::Waits,
        }
    }
    fn go_state(&self) -> bool {
        match self.state {
            AskState::Answered => self.settlement.as_ref().is_some_and(|s| s.reply.is_go()),
            AskState::WindowPassed | AskState::GoneAhead => true,
            _ => false,
        }
    }
}

/// What [`open`] answers with, read from the row it returns ([`AskRow::opened`]): the Gate reports
/// the held act by it, in the commit of the open itself and not at a later tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    /// The ask waits for an answer, a wait or a window: the act is held.
    Waits,
    /// Nobody could be asked and silence holds: the act is held, and a card explains the hold.
    Held,
    /// The asker's cutoff had come at admission (CK17): the ask is closed, nobody was asked, nothing
    /// is armed. The act is let go now; the batch already owes [`WORK_SETTLED`] for the drop.
    LetGo,
    /// Nobody could be asked and the act can be undone: it goes ahead with a receipt and its undo
    /// ([`WORK_SETTLED`] is owed; the go is spent like any other).
    GoesAhead,
}

/// Where and when a move is made, as the Gate hands it in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Here {
    /// This machine.
    pub machine: Id,
    /// The storage id of this copy (Schedule's arming).
    pub copy: Id,
    pub now: Moment,
}

/// Who asks, as the Gate stamped it: "The opener is stamped by the core, never claimed by the caller".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asker {
    pub person: PersonId,
    pub kind: PersonKind,
    /// The opener's lineage and its forks (CK-2).
    pub lineage: BTreeSet<Id>,
    pub run: Option<Id>,
    pub fork: Option<Id>,
    pub pack: Option<Id>,
    pub slot: Option<Id>,
    /// "The asker may set a longer wait on one ask".
    pub longer_wait_ms: Option<u64>,
    /// "The asker set until".
    pub cutoff: Option<Moment>,
}

impl Asker {
    /// The ids that never answer this ask: the asker, its real run, its lineage and its forks.
    pub fn never_answers(&self) -> BTreeSet<Id> {
        let mut out = self.lineage.clone();
        out.insert(self.person.0);
        out.extend(self.run);
        out.extend(self.fork);
        out
    }
}

pub fn ask_id(act: &Act) -> AskId {
    AskId::of(&[&act.held_act.to_stored(), &act.effect.to_stored()])
}
pub fn ask_key(id: AskId) -> RowKey {
    RowKey::by_id(TABLE_ASK, id.0)
}

fn rung_due(id: AskId, rung: u32) -> DueKey {
    DueKey::new(
        JOB_RUNG_WAIT,
        Some(Id::of(
            PURPOSE_RUNG_WAIT,
            &[&id.0.to_stored(), &rung.to_le_bytes()],
        )),
    )
}
fn cutoff_due(id: AskId) -> DueKey {
    DueKey::new(JOB_CUTOFF, Some(id.0))
}
fn window_due(id: AskId) -> DueKey {
    DueKey::new(JOB_WINDOW, Some(id.0))
}

/// The ask a fired due row of Check-in is about, for the Gate's `tick` to call [`on_due`]. Each
/// rung has its own due row (the Gate finishes the fired one after the call, so the next rung's
/// wait cannot reuse its key), and a due row's subject is one id.
// TRIAL[checkin-18]: Schedule's subject is one Id and a rung's wait is about (ask, rung): the ask is found by a scan of the asks.
pub fn ask_of_due(view: &dyn View, key: &DueKey) -> Option<AskId> {
    if key.job == JOB_CUTOFF || key.job == JOB_WINDOW {
        return key.subject.map(AskId);
    }
    if key.job != JOB_RUNG_WAIT {
        return None;
    }
    view.scan(&TABLE_ASK, &[])
        .into_iter()
        .filter_map(|(_, stored)| stored.read::<AskRow>())
        .find(|a| (0..a.rungs.len() as u32).any(|n| rung_due(a.id, n) == *key))
        .map(|a| a.id)
}

fn arm_at(
    view: &dyn View,
    key: &DueKey,
    at: Moment,
    place: Place,
    here: &Here,
) -> Result<Batch, Refusal> {
    let job = job_decl(key.job.clone());
    let arming = Arming {
        now: here.now,
        place,
        this_copy: here.copy,
        armed_by: None,
    };
    core_schedule::arm(
        view,
        &job,
        key.subject,
        Some(Trigger::At(at)),
        &core_schedule::InForce::new(),
        &arming,
    )
}

/// Disarms a due row that still waits. A row whose firing is in flight is left to the Gate's
/// `tick`, which finds the ask settled and finishes the row.
fn disarm_waiting(view: &dyn View, key: &DueKey, now: Moment) -> Result<Batch, Refusal> {
    let Some(stored) = view.get(&key.row_key()) else {
        return Ok(Batch::new());
    };
    let Some(due) = DueRow::from_row(&stored) else {
        return Ok(Batch::new());
    };
    if state_of(Some(&due), now) == core_schedule::State::Started {
        return Ok(Batch::new());
    }
    core_schedule::disarm(view, key, now)
}

fn disarm_all(view: &dyn View, ask: &AskRow, now: Moment) -> Result<Batch, Refusal> {
    let mut batch = disarm_waiting(view, &cutoff_due(ask.id), now)?.and(disarm_waiting(
        view,
        &window_due(ask.id),
        now,
    )?);
    for rung in 0..ask.rungs.len() as u32 {
        batch = batch.and(disarm_waiting(view, &rung_due(ask.id, rung), now)?);
    }
    Ok(batch)
}

fn put_ask(ask: &AskRow, prior: Option<&Row>) -> Batch {
    let key = ask_key(ask.id);
    let expected = prior.map_or(Expected::Absent, |r| Expected::Version(r.version()));
    Batch::new()
        .expect(key.clone(), expected)
        .put(Draft::of(key, KIND_ASK, ask.act.place, ask))
}

fn marker_key(id: AskId) -> Vec<u8> {
    id.0.to_stored().to_vec()
}

/// What the Gate writes in a receipt about an ask (CK19, CK24): the rungs as fixed at opening and
/// those skipped, how far it climbed, the outcome and the proof as they were observed, and the rung
/// of whoever settled it; roles and kinds, never a person's id. An ask closed with no answer has no
/// reply and no proof: nothing is invented for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskReceipt {
    pub ask: AskId,
    pub kind: crate::silence::AskKind,
    pub class: Name,
    pub rungs: Vec<RungKind>,
    pub skipped: Vec<RungKind>,
    /// The rung the ask had reached.
    pub reached: u32,
    pub state: AskState,
    pub reply: Option<Reply>,
    pub proof: Option<ProofKind>,
    pub how: Option<SettledBy>,
    /// The rungs of those who settled it, one per answerer, in the settlement's order.
    pub answered_on: Vec<RungKind>,
    pub closed: Option<Name>,
    pub floor_version: u32,
    pub opened_at: Moment,
    pub settled_at: Option<Moment>,
}

/// The receipt's facts of one ask, read from its row.
pub fn receipt_of(ask: &AskRow) -> AskReceipt {
    let rung_of = |p: &PersonId| {
        ask.rungs
            .iter()
            .enumerate()
            .find(|(n, r)| {
                (r.kind != RungKind::Payer || *n == ask.rung as usize) && r.people.contains(p)
            })
            .map(|(_, r)| r.kind)
    };
    let s = ask.settlement.as_ref();
    AskReceipt {
        ask: ask.id,
        kind: crate::silence::kind_of(ask),
        class: ask.act.class.clone(),
        rungs: ask.rungs.iter().map(|r| r.kind).collect(),
        skipped: ask.skipped.clone(),
        reached: ask.rung,
        state: ask.state,
        reply: s.map(|s| s.reply),
        proof: s.and_then(|s| s.proof),
        how: s.map(|s| s.how),
        answered_on: s
            .map(|s| s.by.iter().filter_map(rung_of).collect())
            .unwrap_or_default(),
        closed: ask.closed.clone(),
        floor_version: crate::act::FLOOR_VERSION,
        opened_at: ask.opened_at,
        settled_at: s.map(|s| s.at),
    }
}

pub(crate) const PURPOSE_ERASED: Purpose = Purpose::new("checkin.erased");

/// The stand-in that takes an erased person's place in one ask: made from the ask and a count, never
/// from the person. So it says nothing about who stood there, two erased people of one ask stay two
/// (two votes stay two votes), and nothing links the stand-ins of two asks.
pub fn erased_stand_in(ask: AskId, n: u32) -> PersonId {
    PersonId(Id::of(
        PURPOSE_ERASED,
        &[&ask.0.to_stored(), &n.to_le_bytes()],
    ))
}

/// Every id that stands for a person in an ask.
fn people_in(ask: &AskRow) -> BTreeSet<Id> {
    let mut ids: BTreeSet<Id> = ask.never_answers.clone();
    ids.insert(ask.asker.0);
    ids.extend(ask.rungs.iter().flat_map(|r| r.people.iter().map(|p| p.0)));
    ids.extend(ask.objections.iter().map(|p| p.0));
    ids.extend(ask.votes.keys().map(|p| p.0));
    ids.extend(ask.settlement.iter().flat_map(|s| s.by.iter().map(|p| p.0)));
    ids.extend(ask.act.own_data.map(|own| own.about.0));
    match ask.to {
        AskTo::OwnData(p) | AskTo::OwnProof(p) | AskTo::Payer(p) => ids.insert(p.0),
        AskTo::Ladder | AskTo::Affected | AskTo::OtherOwners => false,
    };
    ids
}

/// CK23: everything an erase of a person changes in Check-in's rows on this machine, as the ONE batch
/// the erase's own batch is joined with. In every ask, each place the person's id stood (the asker,
/// who never answers, the rungs, the votes, the objections, the settlement's answerers, the person
/// whose data it is, the one person an ask goes to) takes that ask's next free [`erased_stand_in`]:
/// the decisions, the votes and their count, the times, the rungs' kinds and waits and the states
/// stay as they were. An answer the person gave on another machine and that was not judged yet is
/// deleted, and so is a mode row written for that person alone: both speak for nobody now. A mode
/// row the person wrote about others stays as a decision, under a stand-in author.
pub fn erase_person(view: &dyn View, person: PersonId) -> Batch {
    let mut batch = Batch::new();
    for (_, stored) in view.scan(&TABLE_ASK, &[]) {
        let Some(mut ask) = stored.read::<AskRow>() else {
            continue;
        };
        let named = people_in(&ask);
        if !named.contains(&person.0) {
            continue;
        }
        let gone = (0u32..)
            .map(|n| erased_stand_in(ask.id, n))
            .find(|s| !named.contains(&s.0))
            .expect("a free stand-in exists");
        let swap = |p: &mut PersonId| {
            if *p == person {
                *p = gone;
            }
        };
        if ask.is_handover() && ask.asker == person {
            batch = batch.delete(handover_key(ask.id));
        }
        swap(&mut ask.asker);
        if ask.never_answers.remove(&person.0) {
            ask.never_answers.insert(gone.0);
        }
        ask.rungs
            .iter_mut()
            .flat_map(|r| r.people.iter_mut())
            .for_each(swap);
        if ask.objections.remove(&person) {
            ask.objections.insert(gone);
        }
        if let Some(reply) = ask.votes.remove(&person) {
            ask.votes.insert(gone, reply);
        }
        if let Some(s) = ask.settlement.as_mut() {
            s.by.iter_mut().for_each(swap);
        }
        if let Some(own) = ask.act.own_data.as_mut() {
            swap(&mut own.about);
        }
        match &mut ask.to {
            AskTo::OwnData(p) | AskTo::OwnProof(p) | AskTo::Payer(p) => swap(p),
            AskTo::Ladder | AskTo::Affected | AskTo::OtherOwners => {}
        }
        batch = batch.and(put_ask(&ask, Some(&stored)));
    }
    for (key, given) in answers_passed_on(view) {
        if given.by == person {
            batch = batch.delete(key);
        }
    }
    batch
        .and(erase_person_from_rows(view, person))
        .and(crate::sudo::erase_person_sudo(view, person))
        .and(crate::activity::erase_person_from_entries(view, person))
}

/// Reads an ask and the stored row it came from (its version is what a move expects).
pub fn read_ask(view: &dyn View, id: AskId) -> Result<(AskRow, Row), Refusal> {
    let stored = view
        .get(&ask_key(id))
        .ok_or_else(|| Refusal::new(words::NO_SUCH_ASK, "no ask under this id"))?;
    let ask = stored
        .read::<AskRow>()
        .ok_or_else(|| Refusal::new(words::UNREADABLE, "the ask's row cannot be read"))?;
    Ok((ask, stored))
}

/// The exact target of one hand-over. `call` is the filing CallId's value; only the
/// Gate interprets the frame. Nothing here is a settlement or a held act to resume.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Handover {
    pub ask: AskId,
    pub call: Id,
    pub owner: PersonId,
    pub requester: core_people::ProofKind,
    pub verb: Name,
    pub place: Place,
    pub frame: Vec<u8>,
    pub effect: Id,
}

pub fn handover_key(id: AskId) -> RowKey {
    RowKey::by_id(TABLE_HANDOVER, id.0)
}

impl Handover {
    /// Join to the opening batch, never replacing an earlier request.
    pub fn file(&self) -> Batch {
        let key = handover_key(self.ask);
        Batch::new()
            .expect(key.clone(), Expected::Absent)
            .put(Draft::of(key, KIND_HANDOVER, self.place, self))
    }
}

/// As for `read_ask`, the stored row supplies the version; absence is not a decode error.
pub fn read_handover(view: &dyn View, id: AskId) -> Result<(Handover, Row), Refusal> {
    let stored = view
        .get(&handover_key(id))
        .ok_or_else(|| Refusal::new(words::NO_SUCH_ASK, "no hand-over under this ask id"))?;
    let request = stored
        .read::<Handover>()
        .filter(|r| r.ask == id && stored.kind == KIND_HANDOVER)
        .ok_or_else(|| Refusal::new(words::UNREADABLE, "the ask's hand-over cannot be read"))?;
    Ok((request, stored))
}

// CHOICE[C53]: the act's machine decides its ask; an answer given elsewhere is passed to it.
/// CK-11: a move is made only on the machine that decides the ask.
fn decides_here(ask: &AskRow, here: &Here) -> Result<(), Refusal> {
    if ask.decides_on != here.machine {
        return Err(Refusal::new(
            words::WRONG_MACHINE,
            "this ask is decided on the machine that holds the held act; pass the answer on to it",
        ));
    }
    Ok(())
}

/// Open: the Gate opens one ask for an act judged "wait", in the commit that keeps the held act
/// (step 3, 1.17 row "prove and judge"). The ask is the exact effect, the rungs fixed now, the
/// proof wanted, the ends of its waits as due rows of the Schedule. An earlier open ask of the same
/// asker for the same slot is closed as replaced in the same batch.
pub fn open(
    view: &dyn View,
    plan: &AskPlan,
    act: &Act,
    asker: &Asker,
    ladder: Ladder,
    here: &Here,
) -> Result<(AskRow, Batch), Refusal> {
    if opening::tagged(act) {
        return Err(Refusal::new(
            words::PROOF_NOT_ACCEPTED,
            "only the Gate's power-proposal plan may file a missing-power ask",
        ));
    }
    file_ask(view, plan, act, asker, ladder, None, here)
}

/// Opens one ordinary [`AskRow`] for a missing-power proposal, storing typed missing power and
/// risk cause directly on the row with no private reach tag and no second pending table.
pub fn open_for_power(
    view: &dyn View,
    plan: &AskPlan,
    act: &Act,
    asker: &Asker,
    ladder: Ladder,
    power: PowerAsk,
    here: &Here,
) -> Result<(AskRow, Batch), Refusal> {
    if act.reads_only || opening::tagged(act) || act.reaches.contains(&KIND_HANDOVER) {
        return Err(Refusal::new(
            words::OTHER_ACT,
            "a missing-power ask needs an untagged write",
        ));
    }
    if power.program {
        let valid_program = power.attached
            && plan.to == AskTo::OwnProof(asker.person)
            && plan.proof.answer == Some([ProofKind::HolderKey].into())
            && ladder.rungs.len() == 1
            && ladder.rungs[0].kind == RungKind::Owners
            && ladder.rungs[0].people.as_slice() == [asker.person];
        if !valid_program {
            return Err(Refusal::new(
                words::OWNER_ONLY,
                "a sole Owner's program ask requires OwnProof with HolderKey for that sole Owner",
            ));
        }
    } else if plan.to != AskTo::Ladder {
        return Err(Refusal::new(
            words::PROOF_NOT_ACCEPTED,
            "a missing-power ask must route through the ladder",
        ));
    }
    let asker = Asker {
        slot: None,
        cutoff: None,
        longer_wait_ms: None,
        ..asker.clone()
    };
    file_ask(view, plan, act, &asker, ladder, Some(power), here)
}

fn file_ask(
    view: &dyn View,
    plan: &AskPlan,
    act: &Act,
    asker: &Asker,
    ladder: Ladder,
    power_ask: Option<PowerAsk>,
    here: &Here,
) -> Result<(AskRow, Batch), Refusal> {
    if matches!(plan.to, AskTo::OwnData(_)) && asker.cutoff.is_some() {
        // CK-9: such an ask has one rung and no cutoff.
        return Err(Refusal::new(
            words::NO_CUTOFF_ON_OWN_DATA,
            "an ask about a person's own data has no cutoff",
        ));
    }
    let id = ask_id(act);
    if view.get(&ask_key(id)).is_some() {
        return Err(Refusal::new(
            words::ASK_EXISTS,
            "this act already has its ask; a changed act is a new ask",
        ));
    }
    let state = ASK_LIFE.go(AskState::None, AskMove::Open, AskState::Open)?;
    let mut rungs = ladder.rungs;
    if let Some(longer) = asker.longer_wait_ms {
        for rung in rungs.iter_mut() {
            rung.waits_ms = rung.waits_ms.map(|w| w.max(longer));
        }
    }
    let now = here.now;
    let mut ask = AskRow {
        id,
        state,
        act: act.clone(),
        asker: asker.person,
        asker_kind: asker.kind,
        never_answers: asker.never_answers(),
        run: asker.run,
        fork: asker.fork,
        pack: asker.pack,
        slot: asker.slot,
        to: plan.to,
        proof: plan.proof.clone(),
        silence: plan.silence,
        mode: plan.mode,
        rung_ends: rungs
            .first()
            .and_then(|r| r.waits_ms)
            .map(|w| Moment(now.0.saturating_add(w))),
        rungs,
        skipped: ladder.skipped,
        rung: 0,
        cutoff: asker.cutoff,
        window_ends: plan
            .proof
            .window_ms
            .map(|w| Moment(now.0.saturating_add(w))),
        window_passed: false,
        objections: BTreeSet::new(),
        votes: BTreeMap::new(),
        settlement: None,
        bound_to: None,
        closed: None,
        decides_on: here.machine,
        opened_at: now,
        power_ask,
        unknown_send: None,
    };
    let mut batch = Batch::new();

    // CK17: the caller's cutoff is checked at admission. An ask whose cutoff has already come is let
    // go at once: nobody is asked, nothing is armed, and an open ask of the same slot stays as it is.
    if ask.cutoff.is_some_and(|cutoff| cutoff <= now) {
        ask.state = ASK_LIFE.go(ask.state, AskMove::LetGo, AskState::LetGo)?;
        ask.closed = Some(words::LET_GO);
        ask.rung_ends = None;
        return Ok((
            ask.clone(),
            batch
                .owe(WORK_SETTLED, marker_key(id))
                .and(put_ask(&ask, None)),
        ));
    }

    if let Some(slot) = asker.slot {
        for (_, stored) in view.scan(&TABLE_ASK, &[]) {
            let Some(mut old) = stored.read::<AskRow>() else {
                continue;
            };
            if old.asker != asker.person
                || old.slot != Some(slot)
                || !matches!(old.state, AskState::Open | AskState::Held)
            {
                continue;
            }
            decides_here(&old, here)?;
            old.state = ASK_LIFE.go(old.state, AskMove::Replace, AskState::Replaced)?;
            old.closed = Some(words::REPLACED);
            batch = batch
                .and(disarm_all(view, &old, now)?)
                .and(put_ask(&old, Some(&stored)))
                .owe(WORK_SETTLED, marker_key(old.id));
        }
    }

    if let Some(at) = ask.window_ends {
        batch = batch.and(arm_at(view, &window_due(id), at, act.place, here)?);
    }
    if let Some(at) = ask.cutoff {
        batch = batch.and(arm_at(view, &cutoff_due(id), at, act.place, here)?);
    }
    if ask.rungs.is_empty() && ask.proof.answer.is_some() {
        // Nobody can be asked: the ladder is used up at once, and silence does what it does.
        batch = batch.and(used_up(&mut ask, now)?);
    } else if let Some(at) = ask.rung_ends {
        batch = batch.and(arm_at(view, &rung_due(id, 0), at, act.place, here)?);
    }
    batch = batch.owe(WORK_NOTICE, marker_key(id));
    Ok((ask.clone(), batch.and(put_ask(&ask, None))))
}

/// The ladder is used up: hold, or go ahead with an undo, by the act's class (step 3, 1.15 row
/// "open, ladder used up"), as [`end_of_silence`] says. Silence is never a yes (CK-3): only an
/// undoable act asked "when unsure" goes ahead, and then with a receipt and its undo, which the
/// Gate writes.
fn used_up(ask: &mut AskRow, now: Moment) -> Result<Batch, Refusal> {
    match end_of_silence(ask).at_top {
        AtTop::GoesAheadWithUndo => {
            ask.state = ASK_LIFE.go(ask.state, AskMove::GoAhead, AskState::GoneAhead)?;
            ask.settlement = Some(Settlement {
                reply: Reply::ApproveOnce,
                by: Vec::new(),
                proof: None,
                how: SettledBy::Silence,
                effect: ask.act.effect,
                at: now,
            });
            ask.rung_ends = None;
            Ok(Batch::new().owe(WORK_SETTLED, marker_key(ask.id)))
        }
        _ => {
            // CK-8: the hold writes nothing that ends the run that waits on it.
            ask.state = ASK_LIFE.go(ask.state, AskMove::Hold, AskState::Held)?;
            ask.rung_ends = None;
            Ok(Batch::new().owe(WORK_NOTICE, marker_key(ask.id)))
        }
    }
}

/// What the Gate's `tick` calls when one of the ask's due rows fires. When several ends have come,
/// the cutoff is looked at first, then the end of a window, then the end of a rung.
// CHOICE[C54]: when deadlines coincide: the ask's cutoff first, then the end of the delay window, then the current rung's wait.
pub fn on_due(view: &dyn View, id: AskId, here: &Here) -> Result<Batch, Refusal> {
    let (mut ask, prior) = read_ask(view, id)?;
    decides_here(&ask, here)?;
    if !ask.state.is_waiting() {
        return Ok(Batch::new());
    }
    let now = here.now;
    let silence = end_of_silence(&ask);
    if matches!(silence.end, End::LetGoAt(cutoff) if cutoff <= now) {
        ask.state = ASK_LIFE.go(ask.state, AskMove::LetGo, AskState::LetGo)?;
        ask.closed = Some(words::LET_GO);
        return Ok(disarm_all(view, &ask, now)?
            .and(put_ask(&ask, Some(&prior)))
            .owe(WORK_SETTLED, marker_key(id)));
    }
    if ask.window_ends.is_some_and(|w| w <= now) && !ask.window_passed {
        ask.window_passed = true;
        let mut batch = Batch::new();
        if ask.state == AskState::Open {
            batch = settle_if_free(&mut ask, AskMove::WindowEnds, now)?;
        }
        return Ok(batch.and(put_ask(&ask, Some(&prior))));
    }
    if ask.state == AskState::Open && ask.rung_ends.is_some_and(|e| e <= now) {
        let next = ask.rung + 1;
        let mut batch = Batch::new();
        if silence.climbs > 0 {
            // CK-3: a rung's wait running out climbs; it never grants.
            ask.state = ASK_LIFE.go(ask.state, AskMove::Climb, AskState::Open)?;
            ask.rung = next;
            ask.rung_ends = ask.rungs[next as usize]
                .waits_ms
                .map(|w| Moment(now.0.saturating_add(w)));
            if let Some(at) = ask.rung_ends {
                batch = batch.and(arm_at(view, &rung_due(id, next), at, ask.act.place, here)?);
            }
            batch = batch.owe(WORK_NOTICE, marker_key(id));
        } else {
            batch = used_up(&mut ask, now)?;
        }
        return Ok(batch.and(put_ask(&ask, Some(&prior))));
    }
    Ok(Batch::new())
}

/// The window has passed and no objection is live: the ask settles with a go by delay, if no
/// answer is wanted or the go that is wanted has landed; otherwise it keeps waiting for the answer.
/// `by` is the move that frees it: the window's end, or the end of an objection.
fn settle_if_free(ask: &mut AskRow, by: AskMove, now: Moment) -> Result<Batch, Refusal> {
    let approved: Vec<PersonId> = ask
        .votes
        .iter()
        .filter(|(_, r)| r.is_go())
        .map(|(p, _)| *p)
        .collect();
    let enough = match (&ask.proof.answer, ask.proof.quorum) {
        (None, _) => true,
        (Some(_), Some(q)) => approved.len() as u32 >= q,
        (Some(_), None) => !approved.is_empty(),
    };
    if !enough || !ask.objections.is_empty() || !ask.window_passed {
        return Ok(Batch::new());
    }
    ask.state = ASK_LIFE.go(ask.state, by, AskState::WindowPassed)?;
    ask.settlement = Some(Settlement {
        reply: Reply::ApproveOnce,
        by: approved,
        proof: Some(ProofKind::DelayWindow),
        how: SettledBy::Window,
        effect: ask.act.effect,
        at: now,
    });
    ask.rung_ends = None;
    Ok(Batch::new().owe(WORK_SETTLED, marker_key(ask.id)))
}

/// Give more time: the person asked extends the wait of its rung; the ask stays on that rung. A
/// wait is only ever made longer here.
pub fn give_more_time(
    view: &dyn View,
    id: AskId,
    by: PersonId,
    until: Moment,
    here: &Here,
) -> Result<Batch, Refusal> {
    let (mut ask, prior) = read_ask(view, id)?;
    decides_here(&ask, here)?;
    let on_rung = ask.current().is_some_and(|r| r.people.contains(&by));
    if !on_rung {
        return Err(Refusal::new(
            words::NOT_ON_RUNG,
            "only a person asked on this rung gives it more time",
        ));
    }
    let Some(ends) = ask.rung_ends else {
        return Err(Refusal::new(
            words::NO_WAIT_TO_EXTEND,
            "no wait runs out on this rung",
        ));
    };
    if until <= ends {
        return Err(Refusal::new(
            words::SHORTER_WAIT,
            "more time ends later than the wait it extends",
        ));
    }
    ask.state = ASK_LIFE.go(ask.state, AskMove::GiveMoreTime, AskState::Open)?;
    ask.rung_ends = Some(until);
    Ok(
        arm_at(view, &rung_due(id, ask.rung), until, ask.act.place, here)?
            .and(put_ask(&ask, Some(&prior))),
    )
}

/// An answer, with its proof, as the Gate proved it. A key's signature over the effect digest is
/// checked by the Gate (Secret is not a lean of Check-in); here `effect` is the digest it was over.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerGiven {
    pub ask: AskId,
    pub by: PersonId,
    pub reply: Reply,
    pub proof: ProofKind,
    pub strength: Strength,
    /// The exact effect the answer is for.
    pub effect: Id,
}

/// What the Gate looks up again inside the write of an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnswererNow {
    /// The answerer could do the act itself without asking ([`crate::ladder::may_answer`] on live values).
    pub may_answer: bool,
    /// The live holders, against whom a quorum is counted.
    pub live_holders: BTreeSet<PersonId>,
}

/// The result of an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnswerOutcome {
    pub batch: Batch,
    /// The settlement, when the ask is settled (now, or already by this same answer).
    pub settlement: Option<Settlement>,
}

/// Answer: one of the people fixed at opening, on a rung already reached, who may still answer,
/// with the proof the ask wants, for the exact effect asked about. The first valid answer lands
/// (CK-10); a quorum's vote and a go inside its window are kept until they settle.
pub fn answer(
    view: &dyn View,
    given: &AnswerGiven,
    now_values: &AnswererNow,
    here: &Here,
) -> Result<AnswerOutcome, Refusal> {
    answer_inner(view, given, now_values, None, None, None, here)
}

/// [`answer`] with the live Owner verdict from Grant + People.
pub fn answer_for(
    view: &dyn View,
    given: &AnswerGiven,
    now_values: &AnswererNow,
    is_owner: bool,
    here: &Here,
) -> Result<AnswerOutcome, Refusal> {
    answer_inner(view, given, now_values, None, Some(is_owner), None, here)
}

/// Unified settlement for both ordinary asks and missing-power proposals.
///
/// Missing-power asks (`ask.is_power_ask()`) require Gate-verified [`PowerEvidence`], never
/// accept [`Reply::StopAsking`], and never write a standing mode row. Ordinary already-authorized
/// asks never accept [`Reply::ApproveAlways`]; [`Reply::StopAsking`] there keeps its mode-row
/// meaning.
pub fn answer_with(
    view: &dyn View,
    given: &AnswerGiven,
    now_values: &AnswererNow,
    power: Option<&PowerEvidence>,
    here: &Here,
) -> Result<AnswerOutcome, Refusal> {
    answer_inner(view, given, now_values, power, None, None, here)
}

/// [`answer_with`] with the live Owner verdict from Grant + People.
pub fn answer_with_owner(
    view: &dyn View,
    given: &AnswerGiven,
    now_values: &AnswererNow,
    power: Option<&PowerEvidence>,
    is_owner: bool,
    here: &Here,
) -> Result<AnswerOutcome, Refusal> {
    answer_inner(view, given, now_values, power, Some(is_owner), None, here)
}

/// Like answer_for, but the decision must be filed and replayed with this answer.
pub fn answer_unknown_send(
    view: &dyn View,
    given: &AnswerGiven,
    now_values: &AnswererNow,
    is_owner: bool,
    decision: UnknownSendSettlement,
    here: &Here,
) -> Result<AnswerOutcome, Refusal> {
    answer_inner(
        view,
        given,
        now_values,
        None,
        Some(is_owner),
        Some(decision),
        here,
    )
}

fn answer_inner(
    view: &dyn View,
    given: &AnswerGiven,
    now_values: &AnswererNow,
    power: Option<&PowerEvidence>,
    is_owner: Option<bool>,
    decision: Option<UnknownSendSettlement>,
    here: &Here,
) -> Result<AnswerOutcome, Refusal> {
    let (mut ask, prior) = read_ask(view, given.ask)?;
    decides_here(&ask, here)?;
    ask.ordinary_answer()?;
    let is_power = ask.is_power_ask();
    if is_power {
        let Some(evidence) = power else {
            return Err(Refusal::new(
                words::PROOF_NOT_ACCEPTED,
                "a missing-power ask needs the Gate's verified decision",
            ));
        };
        evidence.check(&ask, given)?;
        check_proof(&ask, given)?;
    } else if given.reply == Reply::ApproveAlways {
        return Err(Refusal::new(
            words::PROOF_NOT_ACCEPTED,
            "ApproveAlways applies only to a missing-power ask",
        ));
    }
    if let Some(decision) = decision {
        let reply = match decision {
            UnknownSendSettlement::LeaveUnresolved => Reply::Deny,
            _ => Reply::ApproveOnce,
        };
        if ask.act.class != crate::classes::OUTBOUND_SEND
            || ask.run.is_none()
            || is_power
            || given.reply != reply
            || given.proof != ProofKind::ConfirmByHand
        {
            return Err(Refusal::new(
                words::OTHER_EFFECT,
                "not this outbound send decision",
            ));
        }
    }
    if ask.settlement.is_some() && ask.unknown_send != decision {
        return Err(Refusal::new(
            words::OTHER_EFFECT,
            "the recorded send decision differs",
        ));
    }
    if let Some(first) = replay(&ask, given)? {
        return Ok(AnswerOutcome {
            batch: Batch::new(),
            settlement: Some(first),
        });
    }
    check_answerer(&ask, given, is_owner, here.now)?;
    let now = here.now;
    if !is_power {
        // The payer's own rung: the answer is about the payer's line, so the payer answers it whether or
        // not it could do the act itself. Everyone else is on no reached rung yet (refused above): no
        // Grantor answers before the payer.
        let payers_rung = ask.on_the_payers_rung();
        if !now_values.may_answer && !payers_rung {
            return Err(Refusal::new(
                words::ANSWERER_WOULD_ASK,
                "a holder may answer only what it could do itself without asking",
            ));
        }
        check_proof(&ask, given)?;
        if given.reply == Reply::StopAsking && !ask.act.guarded(ask.asker_kind).is_empty() {
            return Err(Refusal::new(
                words::FLOOR_NOT_LOOSENED,
                "no stop-asking reaches a guarded act",
            ));
        }
        if payers_rung && given.reply == Reply::StopAsking {
            return Err(Refusal::new(
                words::PAYER_PERMITS_ON_THE_LINE,
                "a payer's standing yes is the payer's permission on the line; the payer's answer here is for this one request",
            ));
        }
        if payers_rung && given.reply.is_go() && !payers_go_settles(&ask, given.by, now_values) {
            // The payer said yes to the exact pending request, and the act still asks the rest of its
            // ladder: the ask climbs past the payer's rung now, as it never does by silence.
            ask.state = ASK_LIFE.go(ask.state, AskMove::Answer, AskState::Open)?;
            ask.rung += 1;
            let batch = match ask.current().map(|r| r.waits_ms) {
                Some(wait) => {
                    ask.rung_ends = wait.map(|w| Moment(now.0.saturating_add(w)));
                    let armed = match ask.rung_ends {
                        Some(at) => {
                            arm_at(view, &rung_due(ask.id, ask.rung), at, ask.act.place, here)?
                        }
                        None => Batch::new(),
                    };
                    armed.owe(WORK_NOTICE, marker_key(ask.id))
                }
                // Nobody else can be asked: the ladder is used up, and silence does what it does.
                None => used_up(&mut ask, now)?,
            };
            return Ok(AnswerOutcome {
                batch: batch.and(put_ask(&ask, Some(&prior))),
                settlement: ask.settlement.clone(),
            });
        }
    }
    let mut settlement = ask.cast(given, now);
    if !is_power && given.reply.is_go() {
        // A quorum is counted against the live holders inside the write (step 3, 1.15).
        if ask.proof.quorum.is_some() {
            settlement.proof = Some(ProofKind::Quorum);
            settlement.by = ask
                .votes
                .iter()
                .filter(|(p, r)| r.is_go() && now_values.live_holders.contains(p))
                .map(|(p, _)| *p)
                .collect();
        }
        let quorum_met = ask
            .proof
            .quorum
            .is_none_or(|q| settlement.by.len() as u32 >= q);
        let window_running = ask.proof.window_ms.is_some() && !ask.window_passed;
        if !quorum_met || window_running {
            return keep_vote(view, ask, prior, now, quorum_met);
        }
    }
    ask.unknown_send = decision;
    let mut batch = settle_answer(view, &mut ask, settlement)?;
    if !is_power && given.reply == Reply::StopAsking {
        batch = batch.and(write_standing_row(view, &ask, given.by)?);
    }
    Ok(AnswerOutcome {
        batch: batch.and(put_ask(&ask, Some(&prior))),
        settlement: ask.settlement,
    })
}

// CK-10: a missing-power ask always has one answer and keeps its exact proof. Ordinary settlements
// can instead record a quorum, not the proof of the individual who is answering again.
fn replay(ask: &AskRow, given: &AnswerGiven) -> Result<Option<Settlement>, Refusal> {
    let Some(first) = &ask.settlement else {
        return Ok(None);
    };
    if first.how == SettledBy::Answer
        && first.by.contains(&given.by)
        && first.reply == given.reply
        && first.effect == given.effect
        && (!ask.is_power_ask() || first.proof == Some(given.proof))
    {
        return Ok(Some(first.clone()));
    }
    Err(Refusal::new(
        words::ALREADY_SETTLED,
        "the first valid answer landed; another changes nothing",
    ))
}

fn check_answerer(
    ask: &AskRow,
    given: &AnswerGiven,
    is_owner: Option<bool>,
    now: Moment,
) -> Result<(), Refusal> {
    if ask.state.is_closed() {
        return Err(Refusal::new(
            words::CLOSED,
            "the ask was let go, withdrawn or replaced; a late answer is evidence only",
        ));
    }
    if ask.cutoff.is_some_and(|cutoff| cutoff <= now) {
        return Err(Refusal::new(
            words::CLOSED,
            "the ask's cutoff has come; a late answer is evidence only",
        ));
    }
    if ask.state == AskState::HeldByObjection {
        return Err(Refusal::new(
            words::HELD_BY_OBJECTION,
            "an Owner's objection holds this ask",
        ));
    }
    // CK-4: the answer is for the exact effect asked about; a changed act is a new ask.
    if given.effect != ask.act.effect {
        return Err(Refusal::new(
            words::OTHER_EFFECT,
            "this answer is for another effect than the one asked about",
        ));
    }
    if let AskTo::OwnProof(actor) = ask.to {
        // The one confirm on his own proof is the acting Owner's alone (DEC-0006 `#ladder-grants`);
        // the other Owners on its second rung may object inside the window, never answer for him.
        if given.by != actor {
            return Err(Refusal::new(
                words::NOT_ON_RUNG,
                "an act on the Owner's own proof is confirmed by that Owner alone; the other Owners may object",
            ));
        }
    } else {
        // CK-2: nobody settles their own ask.
        if ask.never_answers.contains(&given.by.0) {
            return Err(Refusal::new(
                words::OWN_ASK,
                "nobody settles their own ask: not the opener, its lineage or its forks",
            ));
        }
        if !ask.reached().contains(&given.by) && !ask.may_answer_early(given.by, is_owner) {
            return Err(Refusal::new(
                words::NOT_ON_RUNG,
                "this person is not on a rung of the ask that has been reached",
            ));
        }
    }
    Ok(())
}

fn check_proof_kind(wanted: &ProofWanted, proof: ProofKind) -> Result<(), Refusal> {
    if proof == ProofKind::ModelJudgement {
        return Err(Refusal::new(
            words::MODEL_IS_NO_PROOF,
            "a model's judgement routes an ask; it is never proof of someone's right",
        ));
    }
    let Some(accepted) = &wanted.answer else {
        return Err(Refusal::new(
            words::NO_ANSWER_WANTED,
            "this ask wants a delay window, not an answer: an Owner objects or lets it pass",
        ));
    };
    if !accepted.contains(&proof)
        || !matches!(proof, ProofKind::ConfirmByHand | ProofKind::HolderKey)
    {
        return Err(Refusal::new(
            words::PROOF_NOT_ACCEPTED,
            "this ask does not accept that proof",
        ));
    }
    Ok(())
}

fn check_proof(ask: &AskRow, given: &AnswerGiven) -> Result<(), Refusal> {
    check_proof_kind(&ask.proof, given.proof)?;
    if given.proof == ProofKind::HolderKey && given.strength < Strength::Key {
        return Err(Refusal::new(
            words::PROOF_NOT_ACCEPTED,
            "a holder's key is a key bound to the person",
        ));
    }
    Ok(())
}

impl AskRow {
    fn cast(&mut self, given: &AnswerGiven, now: Moment) -> Settlement {
        if given.reply.is_go() {
            self.votes.insert(given.by, given.reply);
        }
        Settlement {
            reply: given.reply,
            by: vec![given.by],
            proof: Some(given.proof),
            how: SettledBy::Answer,
            effect: self.act.effect,
            at: now,
        }
    }
}

// Only an ordinary ask can still be waiting after a valid answer.
fn keep_vote(
    view: &dyn View,
    mut ask: AskRow,
    prior: Row,
    now: Moment,
    quorum_met: bool,
) -> Result<AnswerOutcome, Refusal> {
    ask.state = ASK_LIFE.go(ask.state, AskMove::Answer, ask.state)?;
    let mut batch = Batch::new();
    if quorum_met {
        // The go has landed. Only the window is left, so the ladder stops climbing.
        ask.rung_ends = None;
        for rung in 0..ask.rungs.len() as u32 {
            batch = batch.and(disarm_waiting(view, &rung_due(ask.id, rung), now)?);
        }
    }
    Ok(AnswerOutcome {
        batch: batch.and(put_ask(&ask, Some(&prior))),
        settlement: None,
    })
}

fn settle_answer(
    view: &dyn View,
    ask: &mut AskRow,
    settlement: Settlement,
) -> Result<Batch, Refusal> {
    ask.state = ASK_LIFE.go(ask.state, AskMove::Answer, AskState::Answered)?;
    let now = settlement.at;
    ask.settlement = Some(settlement);
    ask.rung_ends = None;
    Ok(disarm_all(view, ask, now)?.owe(WORK_SETTLED, marker_key(ask.id)))
}

fn check_handover_waiting(ask: &AskRow, here: &Here) -> Result<(), Refusal> {
    decides_here(ask, here)?;
    if !ask.is_handover() {
        return Err(Refusal::new(
            words::PROOF_NOT_ACCEPTED,
            "this ask is not a device hand-over",
        ));
    }
    if ask.settlement.is_some() || matches!(ask.state, AskState::Spent | AskState::Bound) {
        return Err(Refusal::new(
            words::ALREADY_SETTLED,
            "the first valid answer landed; another changes nothing",
        ));
    }
    if ask.state.is_closed() {
        return Err(Refusal::new(
            words::CLOSED,
            "the ask was let go, withdrawn or replaced; a late answer is evidence only",
        ));
    }
    if ask.state == AskState::HeldByObjection || !ask.objections.is_empty() {
        return Err(Refusal::new(
            words::HELD_BY_OBJECTION,
            "an Owner's objection holds this ask",
        ));
    }
    if ask.cutoff.is_some_and(|cutoff| cutoff <= here.now) {
        return Err(Refusal::new(
            words::CLOSED,
            "the ask's cutoff has come; a late answer is evidence only",
        ));
    }
    Ok(())
}

fn check_handover_given(ask: &AskRow, owner: PersonId, given: &AnswerGiven) -> Result<(), Refusal> {
    if given.effect != ask.act.effect {
        return Err(Refusal::new(
            words::OTHER_EFFECT,
            "this answer is for another effect than the one asked about",
        ));
    }
    let AskTo::OwnProof(actor) = ask.to else {
        return Err(Refusal::new(
            words::PROOF_NOT_ACCEPTED,
            "a device hand-over asks only the target Owner's own proof",
        ));
    };
    let on_rung =
        actor == ask.asker && actor == owner && given.by == actor && ask.reached().contains(&actor);
    if !on_rung {
        return Err(Refusal::new(
            words::NOT_ON_RUNG,
            "a device hand-over is confirmed by that Owner alone",
        ));
    }
    check_handover_proof(ask, given)
}

fn check_handover_proof(ask: &AskRow, given: &AnswerGiven) -> Result<(), Refusal> {
    if given.proof == ProofKind::ModelJudgement {
        return Err(Refusal::new(
            words::MODEL_IS_NO_PROOF,
            "a model's judgement routes an ask; it is never proof of someone's right",
        ));
    }
    let Some(accepted) = &ask.proof.answer else {
        return Err(Refusal::new(
            words::NO_ANSWER_WANTED,
            "this ask wants a delay window, not an answer: an Owner objects or lets it pass",
        ));
    };
    let key_ok = accepted.contains(&given.proof)
        && given.proof == ProofKind::HolderKey
        && given.strength >= Strength::Key;
    if !key_ok {
        return Err(Refusal::new(
            words::PROOF_NOT_ACCEPTED,
            "a device hand-over requires a holder's key",
        ));
    }
    if matches!(given.reply, Reply::StopAsking | Reply::ApproveAlways) {
        return Err(Refusal::new(
            words::FLOOR_NOT_LOOSENED,
            "a device hand-over cannot give standing approval",
        ));
    }
    let blocked =
        ask.proof.quorum.is_some() || (ask.proof.window_ms.is_some() && !ask.window_passed);
    if given.reply.is_go() && blocked {
        return Err(Refusal::new(
            words::PROOF_NOT_ACCEPTED,
            "a device hand-over settles directly without quorum or delay window",
        ));
    }
    Ok(())
}

/// Settle a device hand-over ask directly and terminally on this machine.
///
/// Checks already-settled state before any person/reply shortcut, preserves cutoff,
/// closed, objection, effect, and proof-floor semantics, accepts only `ApproveOnce`
/// or `Deny`, moves `Answer` -> `Spend` in one expected-version replacement on
/// approval, expects and deletes the stored hand-over row, and owes no `WORK_SETTLED`.
pub fn settle_handover(
    view: &dyn View,
    given: &AnswerGiven,
    spent_by: Id,
    here: &Here,
) -> Result<AnswerOutcome, Refusal> {
    let (mut ask, prior) = read_ask(view, given.ask)?;
    check_handover_waiting(&ask, here)?;
    let (request, request_row) = read_handover(view, given.ask).map_err(|err| {
        if err.word == words::NO_SUCH_ASK {
            Refusal::new(
                words::PROOF_NOT_ACCEPTED,
                "an ordinary answer cannot release a device hand-over without its request",
            )
        } else {
            err
        }
    })?;
    check_handover_given(&ask, request.owner, given)?;
    let settlement = Settlement {
        reply: given.reply,
        by: vec![given.by],
        proof: Some(given.proof),
        how: SettledBy::Answer,
        effect: ask.act.effect,
        at: here.now,
    };
    let answered = ASK_LIFE.go(ask.state, AskMove::Answer, AskState::Answered)?;
    ask.state = match given.reply {
        Reply::ApproveOnce => {
            ask.bound_to = Some(spent_by);
            ask.votes.insert(given.by, Reply::ApproveOnce);
            ASK_LIFE.go(answered, AskMove::Spend, AskState::Spent)?
        }
        Reply::Deny => answered,
        Reply::StopAsking | Reply::ApproveAlways => {
            unreachable!("checked in check_handover_given")
        }
    };
    ask.settlement = Some(settlement.clone());
    ask.rung_ends = None;
    let request_key = handover_key(ask.id);
    let batch = disarm_all(view, &ask, here.now)?
        .and(put_ask(&ask, Some(&prior)))
        .expect(
            request_key.clone(),
            Expected::Version(request_row.version()),
        )
        .delete(request_key);
    Ok(AnswerOutcome {
        batch,
        settlement: Some(settlement),
    })
}

/// Whether the payer's yes on the payer's own rung settles the whole ask: when the payer alone was
/// asked ([`AskTo::Payer`]), or when the payer also stands on a later rung and could do the act
/// itself without asking (one answer of one person for the one exact effect). A quorum and a delay
/// window still want the ladder's own answer.
fn payers_rung_go_settles(
    to: AskTo,
    proof: &ProofWanted,
    rungs: &[Rung],
    rung: usize,
    payer: PersonId,
    may_answer: bool,
) -> bool {
    if matches!(to, AskTo::Payer(_)) {
        return true;
    }
    let on_a_later_rung = rungs
        .iter()
        .skip(rung + 1)
        .any(|r| r.people.contains(&payer));
    on_a_later_rung && may_answer && proof.quorum.is_none() && proof.window_ms.is_none()
}

fn payers_go_settles(ask: &AskRow, payer: PersonId, now_values: &AnswererNow) -> bool {
    payers_rung_go_settles(
        ask.to,
        &ask.proof,
        &ask.rungs,
        ask.rung as usize,
        payer,
        now_values.may_answer,
    )
}

fn answerer_settles_initial_rung(
    plan: &AskPlan,
    ladder: &Ladder,
    asker: PersonId,
    never_answers: &BTreeSet<Id>,
    by: PersonId,
    allow_early: bool,
) -> bool {
    if let AskTo::OwnProof(actor) = plan.to {
        // Only the acting Owner confirms on own proof; other Owners on rung 1 may only object.
        if by != actor {
            return false;
        }
    } else {
        // CK-2: nobody settles their own ask (neither the opener nor its lineage/forks).
        if by == asker || never_answers.contains(&by.0) {
            return false;
        }
        let Some(first_rung) = ladder.rungs.first() else {
            return false;
        };
        let on_first = first_rung.people.contains(&by);
        let early = allow_early
            && !on_first
            && plan.to == AskTo::Ladder
            && !ladder.rungs.iter().any(|r| r.kind == RungKind::Payer)
            && ladder
                .rungs
                .iter()
                .any(|r| r.kind == RungKind::Owners && r.people.contains(&by))
            && ladder.rungs.get(1..).is_some_and(|later| {
                later.iter().any(|r| {
                    matches!(
                        r.kind,
                        RungKind::Grantor
                            | RungKind::Lead
                            | RungKind::Board
                            | RungKind::Holders
                            | RungKind::Owners
                    ) && r.people.contains(&by)
                })
            });
        if !on_first && !early {
            return false;
        }
    }
    if ladder
        .rungs
        .first()
        .is_some_and(|rung| rung.kind == RungKind::Payer)
    {
        return payers_rung_go_settles(plan.to, &plan.proof, &ladder.rungs, 0, by, true);
    }
    true
}

/// Whether an opening ask's `settlement` (treated as a one-time go for this act, never
/// `StopAsking`) would have settled an ordinary Check-in ask of `(plan, ladder)` for `asker`
/// and `never_answers` against `live_holders` as an immediate `Go` under a direct `answer`
/// (including an Owner's early answer on a later ladder rung).
///
/// Reuses Check-in's own answerer, proof, payer-rung, quorum, and window rules so the Gate
/// never duplicates Check-in policy.
pub fn settlement_would_settle_ordinary_go(
    plan: &AskPlan,
    ladder: &Ladder,
    asker: PersonId,
    never_answers: &BTreeSet<Id>,
    settlement: &Settlement,
    live_holders: &BTreeSet<PersonId>,
) -> bool {
    settlement_would_settle_ordinary_go_inner(
        plan,
        ladder,
        asker,
        never_answers,
        settlement,
        live_holders,
        true,
    )
}

/// Whether an opening ask's `settlement` (treated as a one-time go for this act, never
/// `StopAsking`) settles an independent ordinary Check-in wait on resume without an early
/// Owner bypass: every answerer in `settlement.by` must stand on rung 0 (already reached),
/// in addition to satisfying Check-in's proof, payer-rung, quorum, and window rules.
///
/// Narrower than [`settlement_would_settle_ordinary_go`]: an Owner's `ApproveOnce` on a
/// missing-power ask does not implicitly settle an independent ordinary wait whose first rung
/// stands ahead of him.
pub fn settlement_would_settle_reached_ordinary_go(
    plan: &AskPlan,
    ladder: &Ladder,
    asker: PersonId,
    never_answers: &BTreeSet<Id>,
    settlement: &Settlement,
    live_holders: &BTreeSet<PersonId>,
) -> bool {
    settlement_would_settle_ordinary_go_inner(
        plan,
        ladder,
        asker,
        never_answers,
        settlement,
        live_holders,
        false,
    )
}

fn settlement_would_settle_ordinary_go_inner(
    plan: &AskPlan,
    ladder: &Ladder,
    asker: PersonId,
    never_answers: &BTreeSet<Id>,
    settlement: &Settlement,
    live_holders: &BTreeSet<PersonId>,
    allow_early: bool,
) -> bool {
    if settlement.how != SettledBy::Answer || !settlement.reply.is_go() || settlement.by.is_empty()
    {
        return false;
    }
    let Some(proof) = settlement.proof else {
        return false;
    };
    if check_proof_kind(&plan.proof, proof).is_err() {
        return false;
    }
    // A fresh ordinary ask has not yet passed any delay/objection window.
    if plan.proof.window_ms.is_some() {
        return false;
    }
    let mut eligible = BTreeSet::new();
    for &by in &settlement.by {
        if !answerer_settles_initial_rung(plan, ladder, asker, never_answers, by, allow_early) {
            return false;
        }
        eligible.insert(by);
    }
    if eligible.is_empty() {
        return false;
    }
    match plan.proof.quorum {
        None => true,
        Some(quorum) => {
            let live_votes = eligible
                .iter()
                .filter(|person| live_holders.contains(person))
                .count() as u32;
            live_votes >= quorum
        }
    }
}

// TRIAL[checkin-9]: step 3 says "approve and stop asking" is also a give of Grant (1.8); built as a standing mode row (rung 0), since a Grant gives powers, not modes.
fn write_standing_row(view: &dyn View, ask: &AskRow, by: PersonId) -> Result<Batch, Refusal> {
    let about = Subject::Class(ask.act.class.clone());
    let whom = Whom::Person(ask.asker);
    let author = Author::StopAsking(by);
    let id = mode_row_id(&about, &ask.act.reach, &whom, &author);
    let row = ModeRow {
        id,
        about,
        at: ask.act.reach,
        whom,
        mode: Mode::NeverAsk,
        author,
    };
    write_row(view, &RowChange::Put(row), ask.act.place)
}

/// Why the core withdraws an ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WithdrawReason {
    RunCancelled,
    ForkEnded,
    PackOff,
}

/// Withdraw: the asker's run was cancelled, its fork ended, or its pack was switched off. A go
/// that is not yet bound is withdrawn with it (CK-12); one already bound is not: the effect may
/// have left.
// CHOICE[C34]: a held ask stays answerable; a cancelled run, an ended fork, a pack switched off or a new ask for the slot voids the ask and its unbound go.
pub fn withdraw(
    view: &dyn View,
    id: AskId,
    why: WithdrawReason,
    here: &Here,
) -> Result<Batch, Refusal> {
    let word = match why {
        WithdrawReason::RunCancelled => words::WITHDRAWN_RUN_CANCELLED,
        WithdrawReason::ForkEnded => words::WITHDRAWN_FORK_ENDED,
        WithdrawReason::PackOff => words::WITHDRAWN_PACK_OFF,
    };
    withdraw_with(view, id, word, here)
}

/// Withdraw at a caller's word (the verb `checkin.withdraw`): an Owner withdraws any ask; anybody else only an ask they
/// made themselves, whose asker (the person whose act waits) is the caller (`by`, the proved caller when a person).
/// Another person's ask is refused with [`words::NOT_OWN_ASK`]; the rest is [`withdraw`].
pub fn withdraw_as(
    view: &dyn View,
    id: AskId,
    why: WithdrawReason,
    by: Option<PersonId>,
    by_is_owner: bool,
    here: &Here,
) -> Result<Batch, Refusal> {
    let (ask, _) = read_ask(view, id)?;
    if !by_is_owner && by != Some(ask.asker) {
        return Err(Refusal::new(
            words::NOT_OWN_ASK,
            "only an Owner withdraws an ask another person made",
        ));
    }
    withdraw(view, id, why, here)
}

/// Why the Gate itself withdraws an ask, beside the core's three reasons (gate-g6-12).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GateWithdrawReason {
    /// The Gate dropped the held act the ask is about while the ask still waited or held a go not
    /// yet bound (step 3, 1.17 row "drop"): the act can no longer go on.
    HeldActDropped,
}

/// Withdraw by the Gate: as [`withdraw`], closing with the Gate's own word.
// TRIAL[checkin-27]: the withdraw row of 1.15 names three reasons (run cancelled, fork ended, pack switched off); "the held act was dropped" is not among them, and 1.17's drop follows the ask's end rather than causing it.
pub fn withdraw_by_gate(
    view: &dyn View,
    id: AskId,
    why: GateWithdrawReason,
    here: &Here,
) -> Result<Batch, Refusal> {
    let word = match why {
        GateWithdrawReason::HeldActDropped => words::WITHDRAWN_HELD_ACT_DROPPED,
    };
    withdraw_with(view, id, word, here)
}

fn withdraw_with(view: &dyn View, id: AskId, word: Name, here: &Here) -> Result<Batch, Refusal> {
    let (mut ask, prior) = read_ask(view, id)?;
    decides_here(&ask, here)?;
    match ask.state {
        AskState::Bound | AskState::Spent => {
            return Err(Refusal::new(
                words::GO_BOUND,
                "a go bound to its act is not withdrawn: the effect may have left",
            ));
        }
        AskState::Answered if !ask.go_state() => {
            return Err(Refusal::new(
                words::NOTHING_TO_WITHDRAW,
                "a denied ask allows nothing already",
            ));
        }
        _ => {}
    }
    ask.state = ASK_LIFE.go(ask.state, AskMove::Withdraw, AskState::Withdrawn)?;
    ask.closed = Some(word);
    Ok(disarm_all(view, &ask, here.now)?
        .and(put_ask(&ask, Some(&prior)))
        .owe(WORK_SETTLED, marker_key(id)))
}

/// Close a waiting ask whose held act is now resumed directly by a live standing permission.
/// Checks exact act and effect binding, rejects objected/closed/expired asks, disarms due rows,
/// expects the exact ask row version, and owes no `WORK_SETTLED` marker because Gate consumes
/// the held act in the same commit.
pub fn close_covered_by_standing(
    view: &dyn View,
    id: AskId,
    act: Id,
    effect: Id,
    here: &Here,
) -> Result<Batch, Refusal> {
    let (mut ask, prior) = read_ask(view, id)?;
    decides_here(&ask, here)?;
    if ask.state.is_closed() || ask.cutoff.is_some_and(|cutoff| cutoff <= here.now) {
        return Err(Refusal::new(
            words::CLOSED,
            "the ask was closed or its cutoff has come",
        ));
    }
    if ask.state == AskState::HeldByObjection || !ask.objections.is_empty() {
        return Err(Refusal::new(
            words::HELD_BY_OBJECTION,
            "an Owner's objection holds this ask",
        ));
    }
    if !ask.state.is_waiting()
        || ask.window_ends.is_some()
        || !ask.votes.is_empty()
        || ask.settlement.is_some()
    {
        return Err(Refusal::new(
            words::ALREADY_SETTLED,
            "this ask is no longer waiting without answers or a veto window",
        ));
    }
    if act != ask.act.held_act {
        return Err(Refusal::new(
            words::OTHER_ACT,
            "this ask is for another act",
        ));
    }
    if effect != ask.act.effect {
        return Err(Refusal::new(
            words::OTHER_EFFECT,
            "this ask is for another effect",
        ));
    }
    ask.state = ASK_LIFE.go(ask.state, AskMove::Withdraw, AskState::Withdrawn)?;
    ask.closed = Some(words::WITHDRAWN_STANDING);
    ask.bound_to = Some(act);
    Ok(disarm_all(view, &ask, here.now)?.and(put_ask(&ask, Some(&prior))))
}

/// An Owner objects inside the delay window: the ask is held by the objection.
pub fn object(
    view: &dyn View,
    id: AskId,
    by: PersonId,
    by_is_owner: bool,
    here: &Here,
) -> Result<Batch, Refusal> {
    let (mut ask, prior) = read_ask(view, id)?;
    decides_here(&ask, here)?;
    if ask.proof.window_ms.is_none() || ask.window_passed {
        return Err(Refusal::new(
            words::NO_WINDOW,
            "only an ask inside its delay window takes an objection",
        ));
    }
    if !by_is_owner || by == ask.asker {
        return Err(Refusal::new(
            words::NOT_AN_OWNER,
            "another Owner objects inside the veto window",
        ));
    }
    ask.state = ASK_LIFE.go(ask.state, AskMove::Object, AskState::HeldByObjection)?;
    ask.objections.insert(by);
    Ok(put_ask(&ask, Some(&prior)))
}

/// How an objection ends (step 3, 1.15 row "held by objection").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ObjectionEnd {
    /// The Owner who objected takes it back.
    TakenBack { by: PersonId },
    /// Objectors who are no longer Owners: only live Owners' objections count.
    OwnersNow { live_owners: BTreeSet<PersonId> },
    /// The live Owners agree.
    OwnersAgree {
        agreeing: BTreeSet<PersonId>,
        live_owners: BTreeSet<PersonId>,
    },
}

/// An objection ends. "The act is free only when the window's end has also passed and no live
/// objection is left" [code, `src/federation/pending_act.rs:1059-1067`].
pub fn end_objection(
    view: &dyn View,
    id: AskId,
    how: &ObjectionEnd,
    here: &Here,
) -> Result<Batch, Refusal> {
    let (mut ask, prior) = read_ask(view, id)?;
    decides_here(&ask, here)?;
    if ask.state != AskState::HeldByObjection {
        return Err(Refusal::new(
            words::NOT_HELD_BY_OBJECTION,
            "no objection holds this ask",
        ));
    }
    match how {
        ObjectionEnd::TakenBack { by } => {
            ask.objections.remove(by);
        }
        ObjectionEnd::OwnersNow { live_owners } => {
            ask.objections.retain(|p| live_owners.contains(p))
        }
        ObjectionEnd::OwnersAgree {
            agreeing,
            live_owners,
        } => {
            if live_owners
                .iter()
                .filter(|p| **p != ask.asker)
                .all(|p| agreeing.contains(p))
            {
                ask.objections.clear();
            }
        }
    }
    let now = here.now;
    let mut batch = Batch::new();
    if ask.objections.is_empty() {
        if ask.window_ends.is_some_and(|w| w <= now) {
            ask.window_passed = true;
        }
        batch = settle_if_free(&mut ask, AskMove::ObjectionEnds, now)?;
        if ask.state == AskState::HeldByObjection {
            ask.state = ASK_LIFE.go(ask.state, AskMove::ObjectionEnds, AskState::Open)?;
        }
    }
    Ok(batch.and(put_ask(&ask, Some(&prior))))
}

fn spendable(ask: &AskRow, act: Id, effect: Id) -> Result<(), Refusal> {
    ask.ordinary_answer()?;
    if ask.state.is_closed() {
        return Err(Refusal::new(
            words::CLOSED,
            "the ask was let go, withdrawn or replaced: it allows nothing (CK-12)",
        ));
    }
    if act != ask.act.held_act {
        return Err(Refusal::new(
            words::OTHER_ACT,
            "this go is for another act; an answer is spent by no other act (GA-9)",
        ));
    }
    if effect != ask.act.effect {
        return Err(Refusal::new(
            words::OTHER_EFFECT,
            "this go is for another effect than the one asked about",
        ));
    }
    match ask.state {
        AskState::Spent => Err(Refusal::new(
            words::ALREADY_SPENT,
            "this go was spent once already",
        )),
        AskState::Bound | AskState::WindowPassed | AskState::GoneAhead => Ok(()),
        AskState::Answered if ask.go_state() => Ok(()),
        _ => Err(Refusal::new(
            words::NOT_A_GO,
            "this ask holds no go to spend",
        )),
    }
}

/// Bind: the Gate binds the go to its one act, in the commit that journals the intent of an effect
/// that leaves the Store. The batch expects the ask exactly as read, so two binds from one moment
/// cannot both land.
// CHOICE[C29]: bind the answer to its act before an effect leaves the Store; spend it after; never restart the act by itself after a crash.
pub fn bind(
    view: &dyn View,
    id: AskId,
    act: Id,
    effect: Id,
    here: &Here,
) -> Result<Batch, Refusal> {
    let (mut ask, prior) = read_ask(view, id)?;
    decides_here(&ask, here)?;
    spendable(&ask, act, effect)?;
    ask.state = ASK_LIFE.go(ask.state, AskMove::Bind, AskState::Bound)?;
    ask.bound_to = Some(act);
    Ok(put_ask(&ask, Some(&prior)))
}

/// Spend: the Gate spends the go once, in the commit of the effect it allows (an effect inside the
/// Store), or in the commit of the outcome (an effect that left). The batch expects the ask exactly
/// as read: joined with the effect's batch, the effect and the spend land in one commit or not at
/// all, and of two spends from one moment the second is stale (CK-5).
// CHOICE[C28]: only the Gate spends a settled answer and keeps the held act; Check-in never applies an effect.
// TRIAL[checkin-13]: step 3 keeps "used once" twice: here on the ask (CK-5) and on Grant's pass that "approve once" lands on (OP-1); the Gate must spend one of them, not both.
pub fn spend(
    view: &dyn View,
    id: AskId,
    act: Id,
    effect: Id,
    here: &Here,
) -> Result<Batch, Refusal> {
    let (mut ask, prior) = read_ask(view, id)?;
    decides_here(&ask, here)?;
    spendable(&ask, act, effect)?;
    ask.state = ASK_LIFE.go(ask.state, AskMove::Spend, AskState::Spent)?;
    ask.bound_to = Some(act);
    Ok(put_ask(&ask, Some(&prior)))
}

/// One open ask, as a host lists it when no notifier carries asks to people.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenAsk {
    pub id: AskId,
    pub held_act: Id,
    pub handover: bool,
    pub class: Name,
    pub effect: Id,
    pub asker: PersonId,
    pub rung: u32,
    pub state: AskState,
    /// "objector": the person may object inside the window, not answer.
    pub may_object: bool,
    /// True when the ask has reached a rung this person stands on; false when an Owner sees
    /// a waiting ladder ask early before it has climbed to his rung.
    pub reached: bool,
    pub opened_at: Moment,
    pub rung_ends: Option<Moment>,
    pub cutoff: Option<Moment>,
    pub silence_end: crate::SilenceEnd,
    pub answer_kinds: BTreeSet<ProofKind>,
    /// True when the ask carries the risky mark (risky missing power, program confirmation,
    /// legacy opening ask, or a guarded effect).
    pub risky: bool,
    /// Typed missing-power proposal data when opened for a missing power.
    pub power_ask: Option<PowerAsk>,
}

/// The waiting asks by the people they reach (row m3-go-open-asks-read-by-person): an ask's row is filed under each
/// person [`AskRow::reached`] names while its state waits, and under no one once it does not, so the rows filed under
/// a person are the asks [`open_asks`] keeps for that person, and no other. The store the Gate opens keeps it in
/// memory beside the asks (`core_store::WriteHandle::keep_index`); no row, stored form or peer's copy carries it.
pub const ASKS_BY_PERSON: RowIndex = RowIndex {
    name: Name::new("checkin.asks_by_person"),
    table: TABLE_ASK,
    keys: waiting_for,
};

/// Index key for a person standing on an unreached ladder rung (33 bytes, disjoint from the
/// 32-byte reached-person key so non-Owners never read unreached asks through the index).
fn early_index_key(person: PersonId) -> Vec<u8> {
    let mut key = Vec::with_capacity(33);
    key.push(1);
    key.extend_from_slice(&person.0.to_stored());
    key
}

/// The keys [`ASKS_BY_PERSON`] files an ask's row under: the stored id of each person it reaches
/// while it waits, plus [`early_index_key`] for each person on an unreached ladder rung eligible
/// for an Owner's early listing.
fn waiting_for(row: &Row) -> BTreeSet<Vec<u8>> {
    let Some(ask) = row.read::<AskRow>().filter(|a| a.state.is_waiting()) else {
        return BTreeSet::new();
    };
    let mut keys: BTreeSet<Vec<u8>> = ask
        .reached()
        .into_iter()
        .map(|person| person.0.to_stored().to_vec())
        .collect();
    for person in ask.early_ladder_people() {
        keys.insert(early_index_key(person));
    }
    keys
}

/// The open asks that `for_whom` may answer or object to, in id order. This is the empty
/// notifier's form: a host lists them and takes the answer with its proof. Where the view keeps
/// [`ASKS_BY_PERSON`] only the asks filed under `for_whom` are read; elsewhere every ask is, and
/// the same are kept.
pub fn open_asks(view: &dyn View, for_whom: PersonId) -> Vec<OpenAsk> {
    open_asks_inner(view, for_whom, None)
}

/// [`open_asks`] with the live Owner verdict from Grant + People: when `is_owner` is `true`,
/// includes waiting `AskTo::Ladder` asks where `for_whom` stands on an unreached rung (with
/// `OpenAsk::reached == false`), and when `false`, reads only asks that have reached `for_whom`.
pub fn open_asks_for(view: &dyn View, for_whom: PersonId, is_owner: bool) -> Vec<OpenAsk> {
    open_asks_inner(view, for_whom, Some(is_owner))
}

fn open_asks_inner(view: &dyn View, for_whom: PersonId, is_owner: Option<bool>) -> Vec<OpenAsk> {
    let rows: Vec<(Vec<u8>, Row)> = match view.indexed(&ASKS_BY_PERSON, &for_whom.0.to_stored()) {
        Some(reached_rows) => {
            if is_owner == Some(false) {
                reached_rows
            } else {
                match view.indexed(&ASKS_BY_PERSON, &early_index_key(for_whom)) {
                    Some(early_rows) if !early_rows.is_empty() => {
                        if reached_rows.is_empty() {
                            early_rows
                        } else {
                            let mut merged: BTreeMap<Vec<u8>, Row> =
                                reached_rows.into_iter().collect();
                            for (k, row) in early_rows {
                                merged.entry(k).or_insert(row);
                            }
                            merged.into_iter().collect()
                        }
                    }
                    _ => reached_rows,
                }
            }
        }
        None => view.scan(&TABLE_ASK, &[]),
    };
    rows.into_iter()
        .filter_map(|(_, stored)| stored.read::<AskRow>())
        .filter_map(|a| {
            if !a.state.is_waiting() {
                return None;
            }
            let reached = a.reached().contains(&for_whom);
            if !reached && !a.may_answer_early(for_whom, is_owner) {
                return None;
            }
            Some(OpenAsk {
                id: a.id,
                held_act: a.act.held_act,
                handover: a.is_handover(),
                class: a.act.class.clone(),
                effect: a.act.effect,
                asker: a.asker,
                rung: a.rung,
                state: a.state,
                may_object: a.to == AskTo::OtherOwners
                    || (matches!(a.to, AskTo::OwnProof(actor) if actor != for_whom)
                        && a.proof.window_ms.is_some()
                        && !a.window_passed),
                reached,
                opened_at: a.opened_at,
                rung_ends: a.rung_ends,
                cutoff: a.cutoff,
                silence_end: end_of_silence(&a),
                answer_kinds: a.proof.answer.clone().unwrap_or_default(),
                risky: a.is_risky(),
                power_ask: a.power_ask,
            })
        })
        .collect()
}

/// The notice owed for an ask now: who is to be told, on which rung. The Gate hands it to the
/// notifier when it drains a [`WORK_NOTICE`] marker.
pub fn notice(view: &dyn View, id: AskId) -> Option<Notice> {
    let (ask, _) = read_ask(view, id).ok()?;
    if !ask.state.is_waiting() {
        return None;
    }
    let held = ask.state == AskState::Held;
    let everyone = ask.all_rungs_reached();
    let to = if everyone {
        ask.reached()
    } else {
        ask.current().map(|r| r.people.clone()).unwrap_or_default()
    };
    Some(Notice {
        ask: id,
        to,
        rung: ask.rung,
        class: ask.act.class.clone(),
        effect: ask.act.effect,
        held,
    })
}

/// The markers Check-in's moves may owe for one ask, as (work, key): the settlement's
/// ([`WORK_SETTLED`]) and the notice's ([`WORK_NOTICE`]). The Gate clears those its snapshot holds
/// in the commit of the act the go allows (step 3, 1.17 row "apply": "One commit: the batch, the
/// receipt, the spent answer if there was an ask, ..., the markers"), instead of one commit each at
/// `tick` (NOTES-J2: tick-4 and the notice's clear). A settled ask owes no notice.
// TRIAL[checkin-21]: the short way (the answer and the act in the answer's own call) is against 1.17's row "resume" ("the Gate, at `tick`, from the marker"); not built: these keys let the tick's act clear both markers in its own commit.
pub fn owed_markers(id: AskId) -> Vec<(Name, Vec<u8>)> {
    vec![
        (WORK_SETTLED, marker_key(id)),
        (WORK_NOTICE, marker_key(id)),
    ]
}

/// On what a resumed act goes: the settled answer of its ask (gate-g6-3). `GoBasis` keeps its
/// variants, so this value stands beside it: the Gate writes it in the receipt of the resumed act
/// in place of the `NeverAsk` placeholder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettledGo {
    pub ask: AskId,
    /// Answered, the window passed, gone ahead on silence, or bound before an effect that left.
    pub state: AskState,
    pub how: SettledBy,
    pub by: Vec<PersonId>,
    pub proof: Option<ProofKind>,
    /// The exact effect the go is for (CK-4).
    pub effect: Id,
    pub at: Moment,
}

/// The settled go of an ask, when it holds one the Gate may still spend; `None` for an ask that
/// waits, was denied, closed, or whose go was spent.
pub fn settled_go(ask: &AskRow) -> Option<SettledGo> {
    if ask.is_handover() || !(ask.go_state() || ask.state == AskState::Bound) {
        return None;
    }
    let s = ask.settlement.as_ref()?;
    Some(SettledGo {
        ask: ask.id,
        state: ask.state,
        how: s.how,
        by: s.by.clone(),
        proof: s.proof,
        effect: s.effect,
        at: s.at,
    })
}

/// An answer given on a machine that does not decide the ask: written as a row that travels, so
/// that it reaches the deciding machine as data (CK-6, CK-11). There the Gate reads it with
/// [`answers_passed_on`], judges it again with [`answer`], and deletes the row in the same batch.
pub fn pass_answer_on(given: &AnswerGiven, given_on: Id, place: Place) -> Batch {
    let key = RowKey::new(
        TABLE_ANSWER_GIVEN,
        [
            given.ask.0.to_stored().as_slice(),
            given.by.0.to_stored().as_slice(),
            given_on.to_stored().as_slice(),
        ]
        .concat(),
    );
    Batch::new().put(Draft::of(key, KIND_ANSWER_GIVEN, place, given))
}

/// The answers passed on to this machine, with the key of each row.
pub fn answers_passed_on(view: &dyn View) -> Vec<(RowKey, AnswerGiven)> {
    view.scan(&TABLE_ANSWER_GIVEN, &[])
        .into_iter()
        .filter_map(|(key, row)| {
            row.read::<AnswerGiven>()
                .map(|a| (RowKey::new(TABLE_ANSWER_GIVEN, key), a))
        })
        .collect()
}

#[cfg(test)]
mod handover_settle_tests {
    use super::*;
    use crate::act::{Undo, classes, effects};
    use core_grant::Reach;
    use core_rows::scope::Axis;
    use core_rows::store::{Change, Stamp, Want};
    use core_store::{Store, WriteHandle};

    const P: Purpose = Purpose::new("test.handover_settle");

    fn tid(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    fn place() -> Place {
        Place {
            world: tid("world"),
            facet: Axis::Whole,
            relationship: Axis::Whole,
            project: Axis::Whole,
        }
    }

    fn here(ms: u64) -> Here {
        Here {
            machine: tid("machine-1"),
            copy: tid("copy-1"),
            now: Moment(ms),
        }
    }

    fn apply(writer: &mut WriteHandle, batch: Batch, ms: u64) {
        let stamp = Stamp {
            who: tid("actor"),
            when: Moment(ms),
            basis: tid("basis"),
            machine: tid("machine-1"),
        };
        writer
            .apply(Change::from_batch(batch, &stamp))
            .expect("commit lands");
    }

    fn open_handover(
        store: &Store,
        writer: &mut WriteHandle,
        owner: PersonId,
        cutoff: Option<Moment>,
    ) -> (AskId, Id) {
        let effect = tid("enrol-effect");
        let act = Act {
            held_act: tid("held-1"),
            effect,
            class: classes::REVERSIBLE_WORK,
            reaches: [effects::KEYS_OR_RECOVERY_CHANGE, KIND_HANDOVER]
                .into_iter()
                .collect(),
            undo: Undo::Undoable,
            reach: Reach::At(place()),
            place: place(),
            reads_only: false,
            own_data: None,
            owner_own: None,
            statutory_request: false,
        };
        let plan = AskPlan {
            to: AskTo::OwnProof(owner),
            proof: ProofWanted {
                answer: Some([ProofKind::HolderKey].into()),
                quorum: None,
                window_ms: None,
            },
            silence: Silence::Hold,
            mode: Mode::AlwaysAsk,
            bypassed_by: Vec::new(),
        };
        let ladder = Ladder {
            rungs: vec![Rung {
                kind: RungKind::Owners,
                people: vec![owner],
                waits_ms: None,
            }],
            skipped: Vec::new(),
        };
        let asker = Asker {
            person: owner,
            kind: PersonKind::Human,
            lineage: BTreeSet::new(),
            run: None,
            fork: None,
            pack: None,
            slot: None,
            longer_wait_ms: None,
            cutoff,
        };
        let snap = store.snapshot();
        let (row, batch) = open(&snap, &plan, &act, &asker, ladder, &here(100)).unwrap();
        let req = Handover {
            ask: row.id,
            call: tid("call-file"),
            owner,
            requester: core_people::ProofKind::SignIn,
            verb: Name::new("people.enrol_key"),
            place: place(),
            frame: vec![1, 2, 3],
            effect,
        };
        apply(writer, batch.and(req.file()), 100);
        (row.id, effect)
    }

    fn given(ask: AskId, by: PersonId, reply: Reply, effect: Id) -> AnswerGiven {
        AnswerGiven {
            ask,
            by,
            reply,
            proof: ProofKind::HolderKey,
            strength: Strength::Key,
            effect,
        }
    }

    #[test]
    fn settle_handover_spends_once_deletes_request_and_never_exposes_settled_go() {
        let (store, mut writer) = Store::open_in_memory();
        let owner = PersonId::of(&[b"owner"]);
        let (ask, effect) = open_handover(&store, &mut writer, owner, None);

        let snap = store.snapshot();
        let answer_call = tid("call-answer-1");
        let outcome = settle_handover(
            &snap,
            &given(ask, owner, Reply::ApproveOnce, effect),
            answer_call,
            &here(200),
        )
        .expect("approval settles");
        let settlement = outcome.settlement.expect("settled");
        assert_eq!(settlement.reply, Reply::ApproveOnce);
        assert_eq!(settlement.by, vec![owner]);
        assert!(
            !outcome
                .batch
                .wants
                .iter()
                .any(|w| matches!(w, Want::Owe { work, .. } if *work == WORK_SETTLED))
        );
        assert_eq!(
            outcome
                .batch
                .wants
                .iter()
                .filter(|w| matches!(w, Want::Put(d) if d.key == ask_key(ask)))
                .count(),
            1
        );
        assert!(
            outcome
                .batch
                .expects
                .iter()
                .any(|e| e.key == ask_key(ask) && matches!(e.is, Expected::Version(_)))
        );
        assert!(
            outcome
                .batch
                .expects
                .iter()
                .any(|e| e.key == handover_key(ask) && matches!(e.is, Expected::Version(_)))
        );

        apply(&mut writer, outcome.batch, 200);
        let after = store.snapshot();
        let (row, _) = read_ask(&after, ask).unwrap();
        assert_eq!(row.state, AskState::Spent);
        assert_eq!(row.bound_to, Some(answer_call));
        assert_eq!(settled_go(&row), None);
        assert_eq!(
            read_handover(&after, ask).unwrap_err().word,
            words::NO_SUCH_ASK
        );

        // Even the same Owner with the same reply and effect is refused ALREADY_SETTLED.
        let late = settle_handover(
            &after,
            &given(ask, owner, Reply::ApproveOnce, effect),
            tid("call-answer-2"),
            &here(201),
        );
        assert_eq!(late.unwrap_err().word, words::ALREADY_SETTLED);

        // Even a tampered hand-over ask in Answered(ApproveOnce) or Bound yields no settled_go.
        let mut fake = row.clone();
        fake.state = AskState::Answered;
        assert_eq!(settled_go(&fake), None);
        fake.state = AskState::Bound;
        assert_eq!(settled_go(&fake), None);
    }

    // Guards CK-3: a co-owner's objection must hold a device hand-over from settling.
    #[test]
    fn a_hand_over_held_by_a_co_owners_objection_cannot_settle() {
        let (store, mut writer) = Store::open_in_memory();
        let owner = PersonId::of(&[b"owner"]);
        let other = PersonId::of(&[b"other"]);
        let (ask, effect) = open_handover(&store, &mut writer, owner, None);
        let (mut row, prior) = read_ask(&store.snapshot(), ask).unwrap();
        row.state = AskState::HeldByObjection;
        row.objections.insert(other);
        apply(&mut writer, put_ask(&row, Some(&prior)), 150);
        assert_eq!(
            settle_handover(
                &store.snapshot(),
                &given(ask, owner, Reply::ApproveOnce, effect),
                tid("c-obj"),
                &here(200)
            )
            .unwrap_err()
            .word,
            words::HELD_BY_OBJECTION,
            "the objection holds the hand-over"
        );
    }
}

#[cfg(test)]
mod opening_settles_ordinary_tests {
    use super::*;
    use crate::act::{Undo, classes};
    use core_grant::Reach;
    use core_rows::scope::Axis;
    use core_rows::store::{Change, Stamp};
    use core_store::Store;

    const P: Purpose = Purpose::new("test.opening_settles_ordinary");

    fn tid(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    fn person(s: &str) -> PersonId {
        PersonId(tid(s))
    }

    fn place() -> Place {
        Place {
            world: tid("world"),
            facet: Axis::Whole,
            relationship: Axis::Whole,
            project: Axis::Whole,
        }
    }

    fn here(ms: u64) -> Here {
        Here {
            machine: tid("machine-1"),
            copy: tid("copy-1"),
            now: Moment(ms),
        }
    }

    fn plan(
        to: AskTo,
        answer: Option<&[ProofKind]>,
        quorum: Option<u32>,
        window_ms: Option<u64>,
    ) -> AskPlan {
        AskPlan {
            to,
            proof: ProofWanted {
                answer: answer.map(|list| list.iter().copied().collect()),
                quorum,
                window_ms,
            },
            silence: Silence::Hold,
            mode: Mode::AlwaysAsk,
            bypassed_by: Vec::new(),
        }
    }

    fn ladder(rungs: Vec<(RungKind, Vec<PersonId>)>) -> Ladder {
        Ladder {
            rungs: rungs
                .into_iter()
                .map(|(kind, people)| Rung {
                    kind,
                    people,
                    waits_ms: None,
                })
                .collect(),
            skipped: Vec::new(),
        }
    }

    fn settlement(reply: Reply, by: Vec<PersonId>, proof: Option<ProofKind>) -> Settlement {
        Settlement {
            reply,
            by,
            proof,
            how: SettledBy::Answer,
            effect: tid("effect"),
            at: Moment(100),
        }
    }

    /// Runs a real ordinary `open` + `answer` (treating the opening approval as `ApproveOnce`,
    /// never `StopAsking`) and reports whether it settled immediately as a `Go`.
    fn real_ordinary_answer_settles_go(
        p: &AskPlan,
        l: &Ladder,
        asker_id: PersonId,
        never_answers: &BTreeSet<Id>,
        s: &Settlement,
        live_holders: &BTreeSet<PersonId>,
    ) -> bool {
        if s.how != SettledBy::Answer || !s.reply.is_go() || s.by.len() != 1 {
            return false;
        }
        let Some(proof) = s.proof else {
            return false;
        };
        let (store, mut writer) = Store::open_in_memory();
        let act = Act {
            held_act: tid("held"),
            effect: s.effect,
            class: classes::REVERSIBLE_WORK,
            reaches: BTreeSet::new(),
            undo: Undo::Undoable,
            reach: Reach::Vault,
            place: place(),
            reads_only: false,
            own_data: None,
            owner_own: None,
            statutory_request: false,
        };
        let asker = Asker {
            person: asker_id,
            kind: PersonKind::Agent,
            lineage: never_answers.iter().copied().collect(),
            run: None,
            fork: None,
            pack: None,
            slot: None,
            longer_wait_ms: None,
            cutoff: None,
        };
        let (row, batch) = open(&store.snapshot(), p, &act, &asker, l.clone(), &here(10))
            .expect("ordinary ask opens");
        let stamp = Stamp {
            who: tid("gate"),
            when: Moment(10),
            basis: tid("basis"),
            machine: tid("machine-1"),
        };
        writer
            .apply(Change::from_batch(batch, &stamp))
            .expect("apply open");
        let given = AnswerGiven {
            ask: row.id,
            by: s.by[0],
            reply: Reply::ApproveOnce,
            proof,
            strength: if proof == ProofKind::HolderKey {
                Strength::Key
            } else {
                Strength::HostWord
            },
            effect: s.effect,
        };
        let now = AnswererNow {
            may_answer: true,
            live_holders: live_holders.clone(),
        };
        match answer(&store.snapshot(), &given, &now, &here(20)) {
            Ok(outcome) => outcome.settlement.is_some_and(|st| st.reply.is_go()),
            Err(_) => false,
        }
    }

    #[test]
    fn settlement_matches_ordinary_answer_across_plans_rungs_proofs_quorums_and_windows() {
        let agent = person("agent");
        let owner = person("owner");
        let other = person("other");
        let helper = person("helper");
        let never: BTreeSet<Id> = [agent.0].into_iter().collect();
        let owners_live: BTreeSet<PersonId> = [owner].into_iter().collect();
        let empty_live: BTreeSet<PersonId> = BTreeSet::new();

        let hk: &[ProofKind] = &[ProofKind::ConfirmByHand, ProofKind::HolderKey];
        let hand_only: &[ProofKind] = &[ProofKind::ConfirmByHand];
        let key_only: &[ProofKind] = &[ProofKind::HolderKey];

        let plans = [
            plan(AskTo::Ladder, Some(hk), None, None),
            plan(AskTo::Ladder, Some(hand_only), None, None),
            plan(AskTo::Ladder, Some(key_only), None, None),
            plan(AskTo::Ladder, None, None, None),
            plan(AskTo::Ladder, Some(hk), Some(1), None),
            plan(AskTo::Ladder, Some(hk), Some(2), None),
            plan(AskTo::Ladder, Some(hk), None, Some(60_000)),
            plan(AskTo::OwnProof(owner), Some(hk), None, None),
            plan(AskTo::OwnProof(owner), Some(hand_only), None, None),
            plan(AskTo::OwnProof(owner), Some(hk), None, Some(60_000)),
            plan(AskTo::OwnProof(other), Some(hk), None, None),
            plan(AskTo::Payer(owner), Some(hk), None, None),
            plan(AskTo::Payer(other), Some(hk), None, None),
            plan(AskTo::OtherOwners, None, None, Some(60_000)),
        ];

        let ladders = [
            ladder(vec![]),
            ladder(vec![(RungKind::Owners, vec![owner])]),
            ladder(vec![
                (RungKind::Holders, vec![helper]),
                (RungKind::Owners, vec![owner]),
            ]),
            ladder(vec![(RungKind::Payer, vec![owner])]),
            ladder(vec![
                (RungKind::Payer, vec![owner]),
                (RungKind::Holders, vec![helper]),
            ]),
            ladder(vec![
                (RungKind::Payer, vec![owner]),
                (RungKind::Holders, vec![helper]),
                (RungKind::Owners, vec![owner]),
            ]),
            ladder(vec![(RungKind::Owners, vec![owner, other])]),
        ];

        let proofs = [
            None,
            Some(ProofKind::HolderKey),
            Some(ProofKind::ConfirmByHand),
            Some(ProofKind::ModelJudgement),
            Some(ProofKind::Quorum),
            Some(ProofKind::DelayWindow),
        ];

        let replies = [Reply::ApproveOnce, Reply::ApproveAlways, Reply::Deny];
        let answerers = [owner, agent, other];

        for p in &plans {
            for l in &ladders {
                for &by in &answerers {
                    for &proof in &proofs {
                        for &reply in &replies {
                            let s = settlement(reply, vec![by], proof);
                            for live in [&owners_live, &empty_live] {
                                let predicted = settlement_would_settle_ordinary_go(
                                    p, l, agent, &never, &s, live,
                                );
                                let actual =
                                    real_ordinary_answer_settles_go(p, l, agent, &never, &s, live);
                                assert_eq!(
                                    predicted, actual,
                                    "mismatch for plan={p:?} ladder={l:?} by={by:?} proof={proof:?} reply={reply:?} live={live:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn asker_never_answers_binds_person_run_fork_and_lineage() {
        let agent = person("run-agent");
        let ancestor = person("ancestor-agent");
        let human = person("commissioning-human");
        let run_id = Id::of(Purpose::new("test.ask.run"), &[b"run-1"]);
        let fork_id = Id::of(Purpose::new("test.ask.run"), &[b"fork-1"]);
        let asker = Asker {
            person: agent,
            kind: PersonKind::Agent,
            lineage: [ancestor.0].into_iter().collect(),
            run: Some(run_id),
            fork: Some(fork_id),
            pack: None,
            slot: None,
            longer_wait_ms: None,
            cutoff: None,
        };
        let never = asker.never_answers();
        assert!(never.contains(&agent.0));
        assert!(never.contains(&ancestor.0));
        assert!(never.contains(&run_id));
        assert!(never.contains(&fork_id));
        assert!(!never.contains(&human.0));
    }
}

#[cfg(test)]
mod power_ask_unified_tests {
    use super::*;
    use crate::act::{Undo, classes};
    use core_grant::Reach;
    use core_rows::scope::Axis;
    use core_rows::store::{Change, Stamp};
    use core_store::Store;

    const P: Purpose = Purpose::new("test.power_ask_unified");

    fn tid(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    fn person(s: &str) -> PersonId {
        PersonId(tid(s))
    }

    fn place() -> Place {
        Place {
            world: tid("world"),
            facet: Axis::Whole,
            relationship: Axis::Whole,
            project: Axis::Whole,
        }
    }

    fn here(machine: &str, ms: u64) -> Here {
        Here {
            machine: tid(machine),
            copy: tid("copy-1"),
            now: Moment(ms),
        }
    }

    fn apply(writer: &mut core_store::WriteHandle, batch: Batch, ms: u64) {
        let stamp = Stamp {
            who: tid("gate"),
            when: Moment(ms),
            basis: tid("basis"),
            machine: tid("machine-1"),
        };
        writer
            .apply(Change::from_batch(batch, &stamp))
            .expect("commit lands");
    }

    #[derive(Serialize)]
    struct LegacyAskRow {
        id: AskId,
        state: AskState,
        act: Act,
        asker: PersonId,
        asker_kind: PersonKind,
        never_answers: BTreeSet<Id>,
        run: Option<Id>,
        fork: Option<Id>,
        pack: Option<Id>,
        slot: Option<Id>,
        to: AskTo,
        proof: ProofWanted,
        silence: Silence,
        mode: Mode,
        rungs: Vec<Rung>,
        skipped: Vec<RungKind>,
        rung: u32,
        rung_ends: Option<Moment>,
        cutoff: Option<Moment>,
        window_ends: Option<Moment>,
        window_passed: bool,
        objections: BTreeSet<PersonId>,
        votes: BTreeMap<PersonId, Reply>,
        settlement: Option<Settlement>,
        bound_to: Option<Id>,
        closed: Option<Name>,
        decides_on: Id,
        opened_at: Moment,
    }

    #[test]
    fn legacy_ask_row_bytes_decode_and_settle_through_unified_answer_and_truncated_fails_closed() {
        let owner = person("owner");
        let agent = person("agent");
        let effect = tid("legacy-effect");
        let mut reaches = BTreeSet::new();
        reaches.insert(Name::new("checkin.opening"));
        let act = Act {
            held_act: tid("legacy-held"),
            effect,
            class: classes::REVERSIBLE_WORK,
            reaches,
            undo: Undo::Undoable,
            reach: Reach::Vault,
            place: place(),
            reads_only: false,
            own_data: None,
            owner_own: None,
            statutory_request: false,
        };
        let legacy = LegacyAskRow {
            id: ask_id(&act),
            state: AskState::Open,
            act,
            asker: agent,
            asker_kind: PersonKind::Agent,
            never_answers: [agent.0].into_iter().collect(),
            run: None,
            fork: None,
            pack: None,
            slot: None,
            to: AskTo::Ladder,
            proof: ProofWanted {
                answer: Some([ProofKind::ConfirmByHand, ProofKind::HolderKey].into()),
                quorum: None,
                window_ms: None,
            },
            silence: Silence::Hold,
            mode: Mode::AlwaysAsk,
            rungs: vec![Rung {
                kind: RungKind::Owners,
                people: vec![owner],
                waits_ms: None,
            }],
            skipped: Vec::new(),
            rung: 0,
            rung_ends: None,
            cutoff: None,
            window_ends: None,
            window_passed: false,
            objections: BTreeSet::new(),
            votes: BTreeMap::new(),
            settlement: None,
            bound_to: None,
            closed: None,
            decides_on: tid("machine-1"),
            opened_at: Moment(10),
        };
        let old_bytes = postcard::to_allocvec(&legacy).expect("legacy encodes");
        let decoded: AskRow = postcard::from_bytes(&old_bytes).expect("old AskRow decodes");
        assert!(decoded.power_ask.is_none());
        assert!(decoded.is_power_ask());
        assert!(decoded.is_risky());
        assert!(!decoded.is_program_power_ask());
        assert_eq!(decoded.power_cause(), Some(RiskCause::RiskyPower));

        // Truncated trailing `Some` payload must fail closed.
        let mut truncated = old_bytes;
        truncated.push(1);
        assert!(postcard::from_bytes::<AskRow>(&truncated).is_err());
    }

    #[test]
    fn unified_power_ask_open_answer_spend_and_off_machine_checks() {
        let (store, mut writer) = Store::open_in_memory();
        let owner = person("owner");
        let agent = person("agent");
        let act = Act {
            held_act: tid("held-power"),
            effect: tid("eff-power"),
            class: classes::REVERSIBLE_WORK,
            reaches: BTreeSet::new(),
            undo: Undo::Undoable,
            reach: Reach::At(place()),
            place: place(),
            reads_only: false,
            own_data: None,
            owner_own: None,
            statutory_request: false,
        };
        let asker = Asker {
            person: agent,
            kind: PersonKind::Agent,
            lineage: BTreeSet::new(),
            run: None,
            fork: None,
            pack: None,
            slot: None,
            longer_wait_ms: None,
            cutoff: None,
        };
        let plan = AskPlan {
            to: AskTo::Ladder,
            proof: ProofWanted {
                answer: Some([ProofKind::ConfirmByHand, ProofKind::HolderKey].into()),
                quorum: None,
                window_ms: None,
            },
            silence: Silence::Hold,
            mode: Mode::AlwaysAsk,
            bypassed_by: Vec::new(),
        };
        let ladder = Ladder {
            rungs: vec![Rung {
                kind: RungKind::Owners,
                people: vec![owner],
                waits_ms: None,
            }],
            skipped: Vec::new(),
        };
        let power = PowerAsk {
            power: Name::new("fed.offer.make"),
            cause: RiskCause::RiskyPower,
            attached: true,
            program: false,
        };
        let (row, batch) = open_for_power(
            &store.snapshot(),
            &plan,
            &act,
            &asker,
            ladder,
            power.clone(),
            &here("machine-1", 10),
        )
        .expect("power ask opens");
        assert!(row.act.reaches.is_empty(), "no private reach tag pollution");
        assert_eq!(row.power_ask.as_ref(), Some(&power));
        assert!(row.is_power_ask() && row.is_risky());
        apply(&mut writer, batch, 10);

        let listed = open_asks(&store.snapshot(), owner);
        assert_eq!(listed.len(), 1);
        assert!(listed[0].risky);
        assert_eq!(listed[0].power_ask.as_ref(), Some(&power));

        let now_vals = AnswererNow {
            may_answer: true,
            live_holders: [owner].into_iter().collect(),
        };
        let ev = PowerEvidence {
            verified: Some(owner),
            live_authorizers: [(owner, PersonKind::Human)].into_iter().collect(),
            frozen_write: true,
            grant_decision: true,
            requires_owner: true,
        };
        let stop = AnswerGiven {
            ask: row.id,
            by: owner,
            reply: Reply::StopAsking,
            proof: ProofKind::HolderKey,
            strength: Strength::Key,
            effect: act.effect,
        };
        assert_eq!(
            answer_with(
                &store.snapshot(),
                &stop,
                &now_vals,
                Some(&ev),
                &here("machine-1", 20)
            )
            .unwrap_err()
            .word,
            words::PROOF_NOT_ACCEPTED
        );
        let once = AnswerGiven {
            reply: Reply::ApproveOnce,
            ..stop
        };
        // Off-machine answer refused.
        assert_eq!(
            answer_with(
                &store.snapshot(),
                &once,
                &now_vals,
                Some(&ev),
                &here("machine-2", 20)
            )
            .unwrap_err()
            .word,
            words::WRONG_MACHINE
        );
        // Missing Gate evidence refused.
        assert_eq!(
            answer(&store.snapshot(), &once, &now_vals, &here("machine-1", 20))
                .unwrap_err()
                .word,
            words::PROOF_NOT_ACCEPTED
        );
        let outcome = answer_with(
            &store.snapshot(),
            &once,
            &now_vals,
            Some(&ev),
            &here("machine-1", 20),
        )
        .expect("unified answer settles");
        apply(&mut writer, outcome.batch, 20);
        // Replay succeeds with empty batch.
        let replay_out = answer_with(
            &store.snapshot(),
            &once,
            &now_vals,
            Some(&ev),
            &here("machine-1", 21),
        )
        .expect("exact replay");
        assert!(replay_out.batch.is_empty());
        // Off-machine spend refused; deciding-machine spend succeeds once.
        assert_eq!(
            spend(
                &store.snapshot(),
                row.id,
                act.held_act,
                act.effect,
                &here("machine-2", 22),
            )
            .unwrap_err()
            .word,
            words::WRONG_MACHINE
        );
        let spent = spend(
            &store.snapshot(),
            row.id,
            act.held_act,
            act.effect,
            &here("machine-1", 22),
        )
        .expect("spend once");
        apply(&mut writer, spent, 22);
        assert_eq!(
            spend(
                &store.snapshot(),
                row.id,
                act.held_act,
                act.effect,
                &here("machine-1", 23),
            )
            .unwrap_err()
            .word,
            words::ALREADY_SPENT
        );
    }

    #[test]
    fn untimed_missing_power_ask_reaches_owners_beside_holders() {
        let (store, mut writer) = Store::open_in_memory();
        let holder = person("holder");
        let owner = person("owner");
        let requester = person("requester");
        let act = Act {
            held_act: tid("held-untimed"),
            effect: tid("eff-untimed"),
            class: classes::REVERSIBLE_WORK,
            reaches: BTreeSet::new(),
            undo: Undo::Undoable,
            reach: Reach::At(place()),
            place: place(),
            reads_only: false,
            own_data: None,
            owner_own: None,
            statutory_request: false,
        };
        let asker = Asker {
            person: requester,
            kind: PersonKind::Human,
            lineage: BTreeSet::new(),
            run: None,
            fork: None,
            pack: None,
            slot: None,
            longer_wait_ms: None,
            cutoff: None,
        };
        let plan = AskPlan {
            to: AskTo::Ladder,
            proof: ProofWanted {
                answer: Some([ProofKind::ConfirmByHand, ProofKind::HolderKey].into()),
                quorum: None,
                window_ms: None,
            },
            silence: Silence::Hold,
            mode: Mode::AlwaysAsk,
            bypassed_by: Vec::new(),
        };
        let ladder = Ladder {
            rungs: vec![
                Rung {
                    kind: RungKind::Holders,
                    people: vec![holder],
                    waits_ms: None,
                },
                Rung {
                    kind: RungKind::Owners,
                    people: vec![owner],
                    waits_ms: None,
                },
            ],
            skipped: Vec::new(),
        };
        let power = PowerAsk {
            power: Name::new("shelf.write"),
            cause: RiskCause::MissingPower,
            attached: true,
            program: false,
        };
        let (row, batch) = open_for_power(
            &store.snapshot(),
            &plan,
            &act,
            &asker,
            ladder,
            power.clone(),
            &here("machine-1", 10),
        )
        .expect("untimed non-risky power ask opens");
        assert_eq!(row.rung, 0);
        assert!(row.rung_ends.is_none());
        assert_eq!(row.reached(), vec![holder, owner]);
        apply(&mut writer, batch, 10);

        assert_eq!(open_asks(&store.snapshot(), holder).len(), 1);
        assert_eq!(open_asks(&store.snapshot(), owner).len(), 1);
        assert_eq!(
            notice(&store.snapshot(), row.id).expect("notice").to,
            vec![holder, owner]
        );

        let now_vals = AnswererNow {
            may_answer: true,
            live_holders: [holder, owner].into_iter().collect(),
        };
        let ev = PowerEvidence {
            verified: Some(owner),
            live_authorizers: [(owner, PersonKind::Human)].into_iter().collect(),
            frozen_write: true,
            grant_decision: true,
            requires_owner: false,
        };
        let always = AnswerGiven {
            ask: row.id,
            by: owner,
            reply: Reply::ApproveAlways,
            proof: ProofKind::HolderKey,
            strength: Strength::Key,
            effect: act.effect,
        };
        let outcome = answer_with(
            &store.snapshot(),
            &always,
            &now_vals,
            Some(&ev),
            &here("machine-1", 20),
        )
        .expect("Owner on rung 1 settles untimed power ask immediately");
        apply(&mut writer, outcome.batch, 20);
        let (settled, _) = read_ask(&store.snapshot(), row.id).expect("settled ask");
        assert_eq!(receipt_of(&settled).answered_on, vec![RungKind::Owners]);

        // A timed power ask still reaches only its active rung until the wait climbs.
        let timed_act = Act {
            held_act: tid("held-timed"),
            effect: tid("eff-timed"),
            ..act
        };
        let timed_ladder = Ladder {
            rungs: vec![
                Rung {
                    kind: RungKind::Holders,
                    people: vec![holder],
                    waits_ms: Some(1_000),
                },
                Rung {
                    kind: RungKind::Owners,
                    people: vec![owner],
                    waits_ms: None,
                },
            ],
            skipped: Vec::new(),
        };
        let (timed_row, _) = open_for_power(
            &store.snapshot(),
            &plan,
            &timed_act,
            &asker,
            timed_ladder,
            power,
            &here("machine-1", 30),
        )
        .expect("timed power ask opens");
        assert_eq!(timed_row.reached(), vec![holder]);
    }
}

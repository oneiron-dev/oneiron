// PORTED FROM crates/oneiron/src/check_in/resolve.rs @ fc850abbb26
//! The decision "does this act wait": a pure function from what the Gate found to go, ask (with
//! which proof, of whom, and what silence does) or refuse (DESIGN.md 3.7; ARCH-0082 `#modes-title`,
//! `#ladder-title`, `#no-answer-title`, `#catastrophe-floor`).

use crate::act::{
    Act, ActClassDecl, Actor, ContributorBasis, ContributorKind, GuardedEffect, ModelUse,
    OwnerOwnAct, ProofKind, floor_answer_proofs,
};
use crate::mode::{Mode, ModeInForce, ModeRowId, Start};
use crate::port::Sureness;
use core_grant::Verdict;
use core_people::{PersonId, PersonKind};
use core_base::register::Refusal;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// On what a go stands; the Gate writes it in the receipt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GoBasis {
    /// A read never waits (GA-8).
    Read,
    /// The mode in force is NeverAsk; `bypassed_by` names an Owner's loosening rows it went under.
    NeverAsk { bypassed_by: Vec<ModeRowId> },
    /// Rung 0: a standing row covers this exact act.
    StandingRow(ModeRowId),
    /// Rung 1: the model was sure. It routes the act; it proves no one's right (A6).
    ModelSure,
    /// The person the data is about acts on it.
    ItsOwnData,
    /// That person's standing yes covers it.
    OwnDataYes,
    /// One of the Owner's two acts that skip the guarded ask, with a receipt and an undo where one
    /// exists (ARCH-0082 `#owner-own-acts`).
    OwnerOwnAct(OwnerOwnAct),
    /// The Owner switched these guards off (each a risky Setting, [`crate::act::GuardedEffect::switch_key`]):
    /// his own act on them goes, with a receipt (card T10). For non-Owners, switching off
    /// [`GuardedEffect::WorldWideningByAgent`] lifts only that guard floor and lets the act's
    /// composed mode decide (F30).
    GuardOff(Vec<GuardedEffect>),
    /// A Grant of the Owner's names these guards for the actor: another actor's act on them goes with
    /// no ask (card T10).
    GuardGranted(Vec<GuardedEffect>),
    /// The pack's standing Grant covers its job's reversible work (card T13, ruling B50): the default of
    /// [`crate::mode::mode_in_force_under_standing_grant`] was the mode in force, and no row made it so.
    /// After the older variants, which keep their numbers in a stored form.
    StandingGrant,
    /// The mode in force is NeverAsk because these rows of a policy holder at the vault say so: they took the place
    /// of the default (a role's, or a pack's standing Grant), and no loosening row was needed.
    NeverAskByRow(Vec<ModeRowId>),
}

/// The guards as risky Settings, read by the Gate in force for this act (card T10): values in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Guards {
    /// The guards whose switch reads "off" ([`crate::guards_off`]).
    pub off: BTreeSet<GuardedEffect>,
    /// The guards a Grant of the Owner's names for this actor.
    pub granted: BTreeSet<GuardedEffect>,
}

/// Whom an ask goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AskTo {
    /// The ladder: grantor, the project's lead and board, the holders of the power, the Owners.
    Ladder,
    /// A person's own data: only that person; no ladder, no wait that runs out (CK-9).
    OwnData(PersonId),
    /// An agent's widening of a world: the people it affects.
    Affected,
    /// The other Owners, who may object inside the veto window.
    OtherOwners,
    /// The actor himself, an Owner, for the one confirm on his own proof over the exact effect of any
    /// guarded act he calls (card T10: "An Owner erases with one confirm on its own proof: H, or K
    /// when the Owner is an agent", DEC-0006 `#ladder-grants`, read for all nine). Only he settles
    /// it; no ladder, no wait; with two or more Owners the others may object inside the veto window
    /// of a vault delete or an erase.
    OwnProof(PersonId),
    /// The payer of a line alone: the act itself would go, and Line says the line's payer must be
    /// asked (`core_line::PayerVerdict::AskPayer`). One rung, the payer; only the payer settles it,
    /// for the exact pending request ([`ask_the_payer`]).
    Payer(PersonId),
}

/// The ask the Gate opens when the act itself would go and Line says the payer of the line must be
/// asked: the payer alone, for the exact effect (the pending request is part of it, CK-4). Silence
/// holds it. When the act asks the ladder as well, the Gate keeps the ladder's plan and hands the
/// payer in `LadderValues.pays`: the payer's own answer is then the first rung.
pub fn ask_the_payer(payer: PersonId, class: Option<&ActClassDecl>) -> AskPlan {
    always_ask(AskTo::Payer(payer), class)
}

/// An ask that no mode, row or wait moves: `to` is asked for one answer with the class's proofs, and
/// silence holds.
pub(crate) fn always_ask(to: AskTo, class: Option<&ActClassDecl>) -> AskPlan {
    required_answer(to, proofs_of(class, false), None, None)
}

fn required_answer(
    to: AskTo,
    proofs: BTreeSet<ProofKind>,
    quorum: Option<u32>,
    window_ms: Option<u64>,
) -> AskPlan {
    AskPlan {
        to,
        proof: ProofWanted { answer: Some(proofs), quorum, window_ms },
        silence: Silence::Hold,
        mode: Mode::AlwaysAsk,
        bypassed_by: Vec::new(),
    }
}

/// The proofs an Owner's one confirm on his own proof may carry: "H, or K when the Owner is an
/// agent" (DEC-0006 `#ladder-grants`; ARCH-0082 `#ai-owner`: "K replaces H"; "On C rows, K is the
/// 'one confirm by hand'"). A person's key over the effect digest is a stronger confirm than H.
pub fn own_proofs(kind: PersonKind) -> BTreeSet<ProofKind> {
    match kind {
        PersonKind::Agent => [ProofKind::HolderKey].into_iter().collect(),
        PersonKind::Human => [ProofKind::ConfirmByHand, ProofKind::HolderKey].into_iter().collect(),
    }
}

/// The proof an ask wants before it settles with a go.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProofWanted {
    /// The proofs one answer may carry; `None` when no answer is wanted (a delay window alone).
    pub answer: Option<BTreeSet<ProofKind>>,
    /// The number of distinct live holders whose answers make a quorum, when one is asked for.
    pub quorum: Option<u32>,
    /// A delay window with notice, in milliseconds: silence at its end is the proof.
    pub window_ms: Option<u64>,
}

/// What silence does when the ladder is used up (ARCH-0082 `#no-answer-title`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Silence {
    /// "It holds. A card explains the hold."
    Hold,
    /// "Chain exhausted, undoable act, AskWhenUnsure: the act proceeds with a receipt and an undo."
    GoAheadWithUndo,
}

/// An ask to open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskPlan {
    pub to: AskTo,
    pub proof: ProofWanted,
    pub silence: Silence,
    pub mode: Mode,
    pub bypassed_by: Vec<ModeRowId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Go(GoBasis),
    Ask(AskPlan),
    Refuse(Refusal),
}

/// Everything the decision is a function of, as values the Gate fetched.
pub struct DecideIn<'a> {
    pub act: &'a Act,
    pub actor: &'a Actor,
    /// Grant's verdict on the power, judged before (CK-7).
    pub power: &'a Verdict,
    pub mode: &'a ModeInForce,
    /// The declaration of the act's class; `None` for a class nobody declared.
    pub class: Option<&'a ActClassDecl>,
    /// Rung 0, from [`crate::mode::standing_row`].
    pub standing: Option<ModeRowId>,
    /// The model's answer, read by [`crate::port::sureness`]; `None` when no model answered.
    pub model: Option<Sureness>,
    /// How many live Owners the vault has now.
    pub live_owners: usize,
    /// The veto window in force (`checkin.veto_window_ms`); 0 is no window.
    pub veto_window_ms: u64,
    /// The quorum in force for multi-holder asks (`checkin.quorum_holders`);
    /// `None` or `<= 1` means no quorum.
    pub quorum_holders: Option<u32>,
}

fn proofs_of(class: Option<&ActClassDecl>, guarded: bool) -> BTreeSet<ProofKind> {
    let mut kinds = class.map(|c| c.answer_proofs.clone()).unwrap_or_default();
    // An answer is never proved by a model, whatever a declaration says (A6).
    kinds.remove(&ProofKind::ModelJudgement);
    kinds.remove(&ProofKind::DelayWindow);
    if kinds.is_empty() || guarded {
        kinds.extend(floor_answer_proofs());
    }
    kinds
}

impl DecideIn<'_> {
    fn quorum(&self) -> Option<u32> {
        self.quorum_holders.filter(|&q| q > 1)
    }

    fn veto_window(&self, guarded: &BTreeSet<GuardedEffect>) -> Option<u64> {
        let erase = guarded.contains(&GuardedEffect::Erase);
        let required = erase
            || guarded.contains(&GuardedEffect::VaultDelete)
            || self.class.is_some_and(|c| c.veto_window_with_two_owners);
        let skipped = self.act.statutory_request
            && (erase || self.class.is_some_and(|c| c.statutory_request_skips_window));
        (required && self.live_owners >= 2 && !skipped && self.veto_window_ms > 0)
            .then_some(self.veto_window_ms)
    }

    fn composed_mode(&self, guards: &Guards, guarded: &BTreeSet<GuardedEffect>) -> (Mode, &[ModeRowId]) {
        let widening = GuardedEffect::WorldWideningByAgent;
        if !self.actor.is_owner
            && guards.off.contains(&widening)
            && guarded.contains(&widening)
            && let Some(without) = &self.mode.without_widening
        {
            return (without.mode, &without.bypassed_by);
        }
        (self.mode.mode, &self.mode.bypassed_by)
    }

    fn model_sure(&self, bypassed_by: &[ModeRowId]) -> bool {
        self.model == Some(Sureness::Sure) && match self.class.map_or(ModelUse::UnsureTest, |c| c.model) {
            ModelUse::UnsureTest => true,
            ModelUse::OnlyAfterOwnerRow => !bypassed_by.is_empty(),
            ModelUse::SampledAuditAfter | ModelUse::Never => false,
        }
    }
}

/// The trial decision without Settings: keep erase and an agent's widening on, and read the
/// other guards as off for the Owner. The Gate passes live switches to [`decide_with_guards`].
pub fn decide(input: &DecideIn<'_>) -> Decision {
    let off = GuardedEffect::ALL
        .into_iter()
        .filter(|g| !matches!(g, GuardedEffect::Erase | GuardedEffect::WorldWideningByAgent))
        .collect();
    decide_with_guards(input, &Guards { off, granted: BTreeSet::new() })
}

/// Whether the Owner's own act of this kind skips every ask: switching off his own guard reaches
/// "a security control switched off" and nothing else guarded; his own export reaches at most
/// "secrets out in bulk" (the plain export reaches no guarded effect at all).
fn owner_own_skips(own: OwnerOwnAct, guarded: &BTreeSet<GuardedEffect>) -> bool {
    match own {
        OwnerOwnAct::OwnGuardOff => !guarded.is_empty() && guarded.iter().all(|g| *g == GuardedEffect::SecurityControlOff),
        OwnerOwnAct::OwnExport => guarded.iter().all(|g| *g == GuardedEffect::SecretsOutInBulk),
    }
}

fn window_only(ms: u64, mode: Mode, bypassed_by: Vec<ModeRowId>) -> Decision {
    Decision::Ask(AskPlan {
        to: AskTo::OtherOwners,
        proof: ProofWanted { answer: None, quorum: None, window_ms: Some(ms) },
        silence: Silence::Hold,
        mode,
        bypassed_by,
    })
}

/// Does this act wait? In order: the power; a read; a person's own data; an agent's widening; the
/// guarded acts (the Owner's own confirm, his two exempt acts, the switches and Grants of card T10);
/// then the mode with rung 0 and rung 1 of the ladder.
pub fn decide_with_guards(input: &DecideIn<'_>, guards: &Guards) -> Decision {
    // CHOICE[C17]: the power is judged by Grant apart from the ask; Check-in takes the verdict as a value.
    if let Verdict::No(refusal) = input.power {
        return Decision::Refuse(refusal.clone());
    }
    let act = input.act;
    let actor = input.actor;
    if act.reads_only {
        return Decision::Go(GoBasis::Read);
    }
    let mut guarded = act.guarded(actor.kind);
    let window = input.veto_window(&guarded);
    let quorum = input.quorum();

    if let Some(own) = act.own_data {
        if own.about == actor.person {
            return Decision::Go(GoBasis::ItsOwnData);
        }
        if own.standing_yes {
            return Decision::Go(GoBasis::OwnDataYes);
        }
        return Decision::Ask(always_ask(AskTo::OwnData(own.about), input.class));
    }

    // F30: the active widening guard asks the affected people, even for an agent Owner.
    // Only a non-Owner's composed bypass names rows covering every guarded effect; an
    // Owner's class row does not.
    let widening = GuardedEffect::WorldWideningByAgent;
    let ungranted = guarded.contains(&widening) && !guards.granted.contains(&widening);
    let widening_off = guards.off.contains(&widening);
    let loosened_by_row = !actor.is_owner
        && !input.mode.bypassed_by.is_empty()
        && input.mode.mode != Mode::AlwaysAsk;
    if ungranted && !widening_off && !loosened_by_row {
        return Decision::Ask(required_answer(
            AskTo::Affected,
            proofs_of(input.class, true),
            quorum,
            None,
        ));
    }

    // TRIAL[checkin-29]: "The ask stays for everyone else and for agents" may mean an AI Owner's own two acts ask; built: any Owner's skip, since "The table and the ladder do not change" for an AI Owner.
    if let Some(own) = act.owner_own.filter(|own| actor.is_owner && owner_own_skips(*own, &guarded)) {
        return Decision::Go(GoBasis::OwnerOwnAct(own));
    }

    // CHOICE[T10]: the veto window survives both a switched-off guard and a covering Grant.
    if actor.is_owner && !guarded.is_empty() {
        if !guarded.is_subset(&guards.off) {
            return Decision::Ask(required_answer(
                AskTo::OwnProof(actor.person),
                own_proofs(actor.kind),
                None,
                window,
            ));
        }
        if let Some(ms) = window {
            return window_only(ms, Mode::AlwaysAsk, Vec::new());
        }
        return Decision::Go(GoBasis::GuardOff(guarded.into_iter().collect()));
    }

    // A named Grant covering every effect takes precedence over a disabled widening
    // switch. Otherwise, lifting widening must leave all other guards and rows in force.
    let (mut mode, bypassed_by) = input.composed_mode(guards, &guarded);
    if widening_off && !guarded.is_subset(&guards.granted) {
        guarded.remove(&widening);
    }
    if !guarded.is_empty() && guarded.is_subset(&guards.granted) {
        if let Some(ms) = window {
            return window_only(ms, Mode::AlwaysAsk, Vec::new());
        }
        return Decision::Go(GoBasis::GuardGranted(guarded.into_iter().collect()));
    }

    // The Gate may pass a mode that did not go through mode_in_force.
    if input.mode.unreadable || (!guarded.is_empty() && !actor.is_owner && bypassed_by.is_empty()) {
        mode = Mode::AlwaysAsk;
    }
    let plan = |mode: Mode, silence: Silence| {
        Decision::Ask(AskPlan {
            to: AskTo::Ladder,
            proof: ProofWanted {
                answer: Some(proofs_of(input.class, !guarded.is_empty())),
                quorum,
                window_ms: window,
            },
            silence,
            mode,
            bypassed_by: bypassed_by.to_vec(),
        })
    };
    // A delay window is part of the proof: no mode lets the act go before it ends. Under an Owner's
    // loosening row to NeverAsk nobody is asked for an answer, and the Owners may still object.
    // TRIAL[checkin-11]: the page does not say whether a loosened erase or vault delete still asks the ladder inside the window; built: NeverAsk waits out the window only, any other mode asks and waits.
    if let Some(ms) = window {
        if mode == Mode::NeverAsk {
            return window_only(ms, mode, bypassed_by.to_vec());
        }
        return plan(Mode::AlwaysAsk, Silence::Hold);
    }
    match mode {
        Mode::NeverAsk => Decision::Go(match &input.mode.start {
            Start::StandingGrant if bypassed_by.is_empty() => GoBasis::StandingGrant,
            Start::VaultRow(rows) if bypassed_by.is_empty() => GoBasis::NeverAskByRow(rows.clone()),
            _ => GoBasis::NeverAsk { bypassed_by: bypassed_by.to_vec() },
        }),
        Mode::AskWhenUnsure | Mode::AlwaysAsk => {
            if let Some(row) = input.standing {
                return Decision::Go(GoBasis::StandingRow(row));
            }
            if mode == Mode::AlwaysAsk {
                return plan(mode, Silence::Hold);
            }
            if input.model_sure(bypassed_by) {
                return Decision::Go(GoBasis::ModelSure);
            }
            let silence = if act.undo.can_be_undone() { Silence::GoAheadWithUndo } else { Silence::Hold };
            plan(mode, silence)
        }
    }
}

/// A proposal Grant cannot authorize a write on its own. Keep stronger requirements,
/// including the original recipient, quorum and veto window. A window alone is insufficient.
pub fn require_proposal_ask(input: &DecideIn<'_>, decision: Decision) -> Decision {
    if input.act.reads_only {
        return decision;
    }
    let guarded = input.act.guarded(input.actor.kind);
    let required_proofs = || proofs_of(input.class, !guarded.is_empty());
    let (to, proofs, mut quorum, window) = match decision {
        Decision::Refuse(_) => return decision,
        Decision::Go(_) => {
            let to = input.act.own_data
                .filter(|o| o.about != input.actor.person)
                .map_or(AskTo::Ladder, |o| AskTo::OwnData(o.about));
            (to, required_proofs(), None, None)
        }
        Decision::Ask(plan) => {
            let (to, proofs) = match plan.proof.answer {
                Some(mut answer) if plan.to != AskTo::OtherOwners => {
                    if answer.is_empty() || !guarded.is_empty() {
                        answer.extend(floor_answer_proofs());
                    }
                    (plan.to, answer)
                }
                _ => (AskTo::Ladder, required_proofs()),
            };
            (to, proofs, plan.proof.quorum, plan.proof.window_ms)
        }
    };
    if matches!(to, AskTo::Ladder | AskTo::Affected) {
        quorum = quorum.or(input.quorum());
    }
    let window = window.or_else(|| input.veto_window(&guarded));
    Decision::Ask(required_answer(to, proofs, quorum, window))
}

/// Per-contributor check-in policy inputs evaluated when `scope.contributor_basis = "contributors"`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContributorSubject {
    pub person: PersonId,
    pub kind: ContributorKind,
    /// Effective Check-in mode for this contributor on this act class / reach.
    pub mode: Mode,
    /// True when this contributor's rate limit would be exceeded by the external act.
    pub rate_exceeded: bool,
    /// True when this contributor's spend cap would be exceeded by the external act.
    pub spend_exceeded: bool,
}

/// Truthful evidence emitted alongside [`decide_with_contributors`], distinguishing:
/// - guest-steered contributor asks (`scope.contributor_basis = "contributors"`),
/// - genuinely clean threads (no triggering contributors),
/// - explicit authorized `acting_only` overrides, and
/// - unauthorized `acting_only` attempts that failed closed to `contributors`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContributorEvaluation {
    /// The effective basis actually applied (fails closed to `Contributors` if `ActingOnly` was unauthorized).
    pub effective_basis: ContributorBasis,
    /// The basis requested prior to authorization verification.
    pub requested_basis: ContributorBasis,
    /// True only when an explicit authorized Setting/Grant permitted `ActingOnly`.
    pub basis_override_authorized: bool,
    /// Every contributor recorded on the run cut since the last clean checkpoint (sorted, unique).
    pub recorded_contributors: Vec<PersonId>,
    /// Subjects actually evaluated under `effective_basis`.
    pub evaluated_subjects: Vec<PersonId>,
    /// Contributors whose policy (ask mode, rate limit, or spend cap) triggered an ask.
    pub triggering_contributors: Vec<PersonId>,
    pub triggered_by_ask: bool,
    pub triggered_by_rate: bool,
    pub triggered_by_spend: bool,
}

/// An authorized ActingOnly override or direct human Owner call checks only the
/// acting person's limits. Keep all recorded contributors in the receipt either way.
pub fn decide_with_contributors(
    input: &DecideIn<'_>,
    guards: &Guards,
    requested_basis: ContributorBasis,
    basis_override_authorized: bool,
    contributors: &[ContributorSubject],
) -> (Decision, ContributorEvaluation) {
    let base = decide_with_guards(input, guards);
    let effective_basis = if basis_override_authorized {
        requested_basis
    } else {
        ContributorBasis::Contributors
    };
    let actor = input.actor.person;
    let mut recorded: BTreeSet<_> = contributors.iter().map(|c| c.person).collect();
    let mut evidence = ContributorEvaluation {
        effective_basis,
        requested_basis,
        basis_override_authorized: effective_basis == ContributorBasis::ActingOnly,
        recorded_contributors: recorded.iter().copied().collect(),
        evaluated_subjects: vec![actor],
        triggering_contributors: Vec::new(),
        triggered_by_ask: false,
        triggered_by_rate: false,
        triggered_by_spend: false,
    };
    if input.act.reads_only || matches!(base, Decision::Refuse(_)) {
        return (base, evidence);
    }

    let actor_only = evidence.basis_override_authorized
        || (input.actor.is_owner && input.actor.kind == PersonKind::Human);
    if !actor_only {
        recorded.insert(actor);
        evidence.evaluated_subjects = recorded.into_iter().collect();
    }
    let guarded = input.act.guarded(input.actor.kind);
    let (_, bypassed) = input.composed_mode(guards, &guarded);
    let sure = input.model_sure(bypassed);
    let mut triggering = BTreeSet::new();
    let mut mode = Mode::AskWhenUnsure;
    for subject in contributors {
        if actor_only && subject.person != actor {
            continue;
        }
        let ask = !actor_only && match subject.mode {
            Mode::AlwaysAsk => true,
            Mode::AskWhenUnsure => !sure,
            Mode::NeverAsk => false,
        };
        if ask || subject.rate_exceeded || subject.spend_exceeded {
            triggering.insert(subject.person);
            evidence.triggered_by_ask |= ask;
            evidence.triggered_by_rate |= subject.rate_exceeded;
            evidence.triggered_by_spend |= subject.spend_exceeded;
            if subject.mode == Mode::AlwaysAsk || subject.rate_exceeded || subject.spend_exceeded {
                mode = Mode::AlwaysAsk;
            }
        }
    }
    if triggering.is_empty() {
        return (base, evidence);
    }
    evidence.triggering_contributors = triggering.into_iter().collect();
    (contributor_ask(input, &guarded, base, mode), evidence)
}

fn contributor_ask(
    input: &DecideIn<'_>,
    guarded: &BTreeSet<GuardedEffect>,
    base: Decision,
    mode: Mode,
) -> Decision {
    let silence = if mode == Mode::AlwaysAsk || !input.act.undo.can_be_undone() {
        Silence::Hold
    } else {
        Silence::GoAheadWithUndo
    };
    let proofs = || proofs_of(input.class, !guarded.is_empty());
    let mut plan = match base {
        Decision::Refuse(_) => return base,
        Decision::Go(_) => return Decision::Ask(AskPlan {
            to: AskTo::Ladder,
            proof: ProofWanted {
                answer: Some(proofs()),
                quorum: input.quorum(),
                window_ms: input.veto_window(guarded),
            },
            silence,
            mode,
            bypassed_by: Vec::new(),
        }),
        Decision::Ask(plan) => plan,
    };
    if mode == Mode::AlwaysAsk || plan.mode == Mode::NeverAsk {
        plan.mode = mode;
        plan.bypassed_by.clear();
    }
    if silence == Silence::Hold {
        plan.silence = Silence::Hold;
    }
    if plan.proof.answer.is_none() {
        plan.to = AskTo::Ladder;
        plan.proof.answer = Some(proofs());
        plan.proof.quorum = plan.proof.quorum.or(input.quorum());
    }
    Decision::Ask(plan)
}

#[cfg(test)]
mod proposal_tests {
    use super::*;
    use crate::act::{OwnData, Undo, act_classes, classes, effects};
    use core_base::fingerprint::{Id, Purpose};
    use core_base::register::Name;
    use core_grant::{Allowed, Reach};
    use core_rows::scope::Place;
    use std::collections::BTreeMap;

    fn tid(label: &str) -> Id {
        Id::of(Purpose::new("test.checkin.proposal"), &[label.as_bytes()])
    }

    fn base_act(reads_only: bool, reaches: &[Name]) -> Act {
        Act {
            held_act: tid("held"),
            effect: tid("effect"),
            class: classes::REVERSIBLE_WORK,
            reaches: reaches.iter().cloned().collect(),
            undo: Undo::Undoable,
            reach: Reach::Vault,
            place: Place::whole_world(tid("world")),
            reads_only,
            own_data: None,
            owner_own: None,
            statutory_request: false,
        }
    }

    fn base_actor(kind: PersonKind, is_owner: bool) -> Actor {
        Actor {
            person: PersonId::of(&[b"agent-p"]),
            kind,
            role: None,
            is_owner,
        }
    }

    #[test]
    fn require_proposal_ask_blocks_every_automatic_go_and_keeps_reads_and_refusals() {
        let classes = act_classes();
        let class = classes.iter().find(|c| c.class == classes::REVERSIBLE_WORK);
        let power_yes = Verdict::Yes(Allowed {
            under: Vec::new(),
            line_maxima: BTreeMap::new(),
        });
        let mode = ModeInForce {
            mode: Mode::NeverAsk,
            start: Start::NoDefault,
            narrowed_by: Vec::new(),
            bypassed_by: Vec::new(),
            floor: false,
            unreadable: false,
            without_widening: None,
        };

        // Reads remain reads.
        let read_act = base_act(true, &[]);
        let actor = base_actor(PersonKind::Agent, false);
        let read_in = DecideIn {
            act: &read_act,
            actor: &actor,
            power: &power_yes,
            mode: &mode,
            class,
            standing: None,
            model: None,
            live_owners: 1,
            veto_window_ms: 0,
            quorum_holders: None,
        };
        assert_eq!(
            require_proposal_ask(&read_in, Decision::Go(GoBasis::Read)),
            Decision::Go(GoBasis::Read)
        );

        // Missing power refusal is preserved verbatim.
        let write_act = base_act(false, &[]);
        let missing = Refusal::new(core_grant::words::MISSING_POWER, "missing");
        let power_no = Verdict::No(missing.clone());
        let no_in = DecideIn {
            act: &write_act,
            actor: &actor,
            power: &power_no,
            mode: &mode,
            class,
            standing: None,
            model: None,
            live_owners: 1,
            veto_window_ms: 0,
            quorum_holders: None,
        };
        assert_eq!(
            require_proposal_ask(&no_in, Decision::Refuse(missing.clone())),
            Decision::Refuse(missing)
        );

        // Every GoBasis on a write becomes an explicit AlwaysAsk with Silence::Hold.
        let write_in = DecideIn {
            act: &write_act,
            actor: &actor,
            power: &power_yes,
            mode: &mode,
            class,
            standing: Some(ModeRowId::of(&[b"row"])),
            model: Some(Sureness::Sure),
            live_owners: 1,
            veto_window_ms: 0,
            quorum_holders: None,
        };
        let bases = [
            GoBasis::NeverAsk { bypassed_by: vec![ModeRowId::of(&[b"b"])] },
            GoBasis::NeverAskByRow(vec![ModeRowId::of(&[b"r"])]),
            GoBasis::StandingGrant,
            GoBasis::StandingRow(ModeRowId::of(&[b"s"])),
            GoBasis::ModelSure,
            GoBasis::ItsOwnData,
            GoBasis::OwnDataYes,
            GoBasis::OwnerOwnAct(OwnerOwnAct::OwnExport),
            GoBasis::GuardOff(vec![GuardedEffect::Erase]),
            GoBasis::GuardGranted(vec![GuardedEffect::Erase]),
        ];
        for basis in bases {
            let Decision::Ask(plan) = require_proposal_ask(&write_in, Decision::Go(basis)) else {
                panic!("write Go must become explicit Ask");
            };
            assert_eq!(plan.to, AskTo::Ladder);
            assert_eq!(plan.mode, Mode::AlwaysAsk);
            assert_eq!(plan.silence, Silence::Hold);
            assert!(plan.bypassed_by.is_empty());
            assert!(plan.proof.answer.as_ref().is_some_and(|p| !p.is_empty()));
        }

        // Standing yes over another person's own data asks that person explicitly.
        let other = PersonId::of(&[b"other-person"]);
        let mut own_act = base_act(false, &[]);
        own_act.own_data = Some(OwnData {
            about: other,
            standing_yes: true,
        });
        let own_in = DecideIn {
            act: &own_act,
            ..write_in
        };
        let Decision::Ask(plan) = require_proposal_ask(&own_in, Decision::Go(GoBasis::OwnDataYes))
        else {
            panic!("standing yes must ask own data owner");
        };
        assert_eq!(plan.to, AskTo::OwnData(other));
        assert_eq!(plan.silence, Silence::Hold);

        // Window-only OtherOwners upgrades to explicit Ladder and keeps veto window + floor.
        let guarded_act = base_act(false, &[effects::ERASE]);
        let guarded_in = DecideIn {
            act: &guarded_act,
            live_owners: 2,
            veto_window_ms: 60_000,
            ..write_in
        };
        let win_only = window_only(60_000, Mode::NeverAsk, vec![ModeRowId::of(&[b"b"])]);
        let Decision::Ask(plan) = require_proposal_ask(&guarded_in, win_only) else {
            panic!("window-only must upgrade to explicit ask");
        };
        assert_eq!(plan.to, AskTo::Ladder);
        assert_eq!(plan.proof.window_ms, Some(60_000));
        assert_eq!(plan.silence, Silence::Hold);
        assert_eq!(plan.mode, Mode::AlwaysAsk);
        assert!(plan.bypassed_by.is_empty());
        let answers = plan.proof.answer.expect("explicit answer proof required");
        assert!(floor_answer_proofs().is_subset(&answers));

        // Existing Ask with Silence::GoAheadWithUndo becomes Silence::Hold.
        let soft_ask = Decision::Ask(AskPlan {
            to: AskTo::Ladder,
            proof: ProofWanted {
                answer: Some(floor_answer_proofs()),
                quorum: None,
                window_ms: None,
            },
            silence: Silence::GoAheadWithUndo,
            mode: Mode::AskWhenUnsure,
            bypassed_by: vec![ModeRowId::of(&[b"b"])],
        });
        let Decision::Ask(plan) = require_proposal_ask(&write_in, soft_ask) else {
            panic!("must stay Ask");
        };
        assert_eq!(plan.silence, Silence::Hold);
        assert_eq!(plan.mode, Mode::AlwaysAsk);
        assert!(plan.bypassed_by.is_empty());
    }

    #[test]
    fn p10_contributors_human_owner_direct_act_not_held_while_agent_still_asks() {
        let classes = act_classes();
        let class = classes.iter().find(|c| c.class == classes::REVERSIBLE_WORK);
        let power_yes = Verdict::Yes(Allowed {
            under: Vec::new(),
            line_maxima: BTreeMap::new(),
        });
        let never_mode = ModeInForce {
            mode: Mode::NeverAsk,
            start: Start::NoDefault,
            narrowed_by: Vec::new(),
            bypassed_by: Vec::new(),
            floor: false,
            unreadable: false,
            without_widening: None,
        };
        let always_mode = ModeInForce {
            mode: Mode::AlwaysAsk,
            ..never_mode.clone()
        };
        let write_act = base_act(false, &[]);
        let guards = Guards::default();
        let guest_p = PersonId::of(&[b"guest-contrib"]);
        let guest_subject = ContributorSubject {
            person: guest_p,
            kind: ContributorKind::Human,
            mode: Mode::AlwaysAsk,
            rate_exceeded: true,
            spend_exceeded: true,
        };

        // 1. Human Owner direct act with base == Go is NOT promoted by a guest contributor,
        //    while recorded_contributors remains truthful.
        let human_owner = Actor {
            person: PersonId::of(&[b"human-owner"]),
            kind: PersonKind::Human,
            role: None,
            is_owner: true,
        };
        let owner_in = DecideIn {
            act: &write_act,
            actor: &human_owner,
            power: &power_yes,
            mode: &never_mode,
            class,
            standing: None,
            model: None,
            live_owners: 1,
            veto_window_ms: 0,
            quorum_holders: None,
        };
        let (owner_dec, owner_ev) = decide_with_contributors(
            &owner_in,
            &guards,
            ContributorBasis::Contributors,
            false,
            std::slice::from_ref(&guest_subject),
        );
        assert!(matches!(owner_dec, Decision::Go(_)), "got {owner_dec:?}");
        assert_eq!(owner_ev.recorded_contributors, vec![guest_p]);
        assert_eq!(owner_ev.evaluated_subjects, vec![human_owner.person]);
        assert!(owner_ev.triggering_contributors.is_empty());
        assert!(!owner_ev.triggered_by_ask);
        assert!(!owner_ev.triggered_by_rate);
        assert!(!owner_ev.triggered_by_spend);

        // 2. Non-Owner agent runner AND AI Owner (is_owner: true, kind: Agent) MUST still be
        //    promoted to AlwaysAsk / Hold by the exact same guest contributor.
        let guest_ask_only = ContributorSubject {
            person: guest_p,
            kind: ContributorKind::Human,
            mode: Mode::AlwaysAsk,
            rate_exceeded: false,
            spend_exceeded: false,
        };
        let non_owner_agent = Actor {
            person: PersonId::of(&[b"agent-runner"]),
            kind: PersonKind::Agent,
            role: None,
            is_owner: false,
        };
        let ai_owner = Actor {
            person: PersonId::of(&[b"ai-owner"]),
            kind: PersonKind::Agent,
            role: None,
            is_owner: true,
        };
        let non_owner_human = Actor {
            person: PersonId::of(&[b"member-human"]),
            kind: PersonKind::Human,
            role: None,
            is_owner: false,
        };
        for actor in [&non_owner_agent, &ai_owner, &non_owner_human] {
            let act_in = DecideIn {
                act: &write_act,
                actor,
                power: &power_yes,
                mode: &never_mode,
                class,
                standing: None,
                model: None,
                live_owners: 1,
                veto_window_ms: 0,
                quorum_holders: None,
            };
            let (dec, ev) = decide_with_contributors(
                &act_in,
                &guards,
                ContributorBasis::Contributors,
                false,
                std::slice::from_ref(&guest_ask_only),
            );
            let Decision::Ask(plan) = dec else {
                panic!("actor {actor:?} must still ask on guest contributor, got {dec:?}");
            };
            assert_eq!(plan.mode, Mode::AlwaysAsk);
            assert_eq!(plan.silence, Silence::Hold);
            assert!(ev.triggered_by_ask);
            assert_eq!(ev.triggering_contributors, vec![guest_p]);
        }

        // 3. Human Owner's own rate_exceeded and spend_exceeded remain enforced.
        let owner_rate = ContributorSubject {
            person: human_owner.person,
            kind: ContributorKind::Human,
            mode: Mode::NeverAsk,
            rate_exceeded: true,
            spend_exceeded: false,
        };
        let (rate_dec, rate_ev) = decide_with_contributors(
            &owner_in,
            &guards,
            ContributorBasis::Contributors,
            false,
            &[guest_subject.clone(), owner_rate],
        );
        let Decision::Ask(rate_plan) = rate_dec else {
            panic!("owner rate_exceeded must hold, got {rate_dec:?}");
        };
        assert_eq!(rate_plan.mode, Mode::AlwaysAsk);
        assert_eq!(rate_plan.silence, Silence::Hold);
        assert!(rate_ev.triggered_by_rate);
        assert!(!rate_ev.triggered_by_ask);
        assert_eq!(rate_ev.triggering_contributors, vec![human_owner.person]);

        let owner_spend = ContributorSubject {
            person: human_owner.person,
            kind: ContributorKind::Human,
            mode: Mode::NeverAsk,
            rate_exceeded: false,
            spend_exceeded: true,
        };
        let (spend_dec, spend_ev) = decide_with_contributors(
            &owner_in,
            &guards,
            ContributorBasis::Contributors,
            false,
            &[guest_subject.clone(), owner_spend],
        );
        let Decision::Ask(spend_plan) = spend_dec else {
            panic!("owner spend_exceeded must hold, got {spend_dec:?}");
        };
        assert_eq!(spend_plan.mode, Mode::AlwaysAsk);
        assert_eq!(spend_plan.silence, Silence::Hold);
        assert!(spend_ev.triggered_by_spend);
        assert!(!spend_ev.triggered_by_ask);
        assert_eq!(spend_ev.triggering_contributors, vec![human_owner.person]);

        // 4. Human Owner's own base == Decision::Ask (mode row + Owner-level guard / veto window)
        //    remains 100% enforced.
        let owner_ask_in = DecideIn {
            mode: &always_mode,
            ..owner_in
        };
        let (base_ask_dec, _) = decide_with_contributors(
            &owner_ask_in,
            &guards,
            ContributorBasis::Contributors,
            false,
            std::slice::from_ref(&guest_subject),
        );
        let Decision::Ask(base_plan) = base_ask_dec else {
            panic!("owner base AlwaysAsk must remain enforced, got {base_ask_dec:?}");
        };
        assert_eq!(base_plan.mode, Mode::AlwaysAsk);
        assert_eq!(base_plan.silence, Silence::Hold);

        let guarded_act = base_act(false, &[effects::ERASE]);
        let guarded_owner_in = DecideIn {
            act: &guarded_act,
            live_owners: 2,
            veto_window_ms: 60_000,
            ..owner_in
        };
        let (guarded_dec, _) = decide_with_contributors(
            &guarded_owner_in,
            &guards,
            ContributorBasis::Contributors,
            false,
            std::slice::from_ref(&guest_subject),
        );
        let Decision::Ask(guarded_plan) = guarded_dec else {
            panic!("owner guarded effect + veto window must stay Ask, got {guarded_dec:?}");
        };
        assert_eq!(guarded_plan.to, AskTo::OwnProof(human_owner.person));
        assert_eq!(guarded_plan.proof.window_ms, Some(60_000));
    }
}

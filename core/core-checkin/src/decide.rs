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
    use crate::tests::{act, asked, id, input, mode_in, person, strict_plan, yes};
    use core_grant::Reach;
    use core_rows::scope::Place;

    fn work() -> Act {
        Act {
            reach: Reach::Vault,
            place: Place::whole_world(id("world")),
            ..act(classes::REVERSIBLE_WORK, &[], Undo::Undoable)
        }
    }

    fn caller(kind: PersonKind, is_owner: bool) -> Actor {
        Actor { person: person("runner"), kind, role: None, is_owner }
    }

    #[test]
    fn require_proposal_ask_blocks_every_automatic_go_and_keeps_reads_and_refusals() {
        let classes = act_classes();
        let work = work();
        let actor = caller(PersonKind::Agent, false);
        let power = yes();
        let mode = ModeInForce { start: Start::NoDefault, ..mode_in(Mode::NeverAsk) };
        let base = input(&work, &actor, &power, &mode, &classes);
        let read = Act { reads_only: true, ..work.clone() };
        let read_in = DecideIn { act: &read, ..base };
        let allowed = Decision::Go(GoBasis::Read);
        assert_eq!(require_proposal_ask(&read_in, allowed.clone()), allowed);

        let missing = Refusal::new(core_grant::words::MISSING_POWER, "missing");
        let denied = DecideIn { power: &Verdict::No(missing.clone()), ..base };
        let refusal = Decision::Refuse(missing);
        assert_eq!(require_proposal_ask(&denied, refusal.clone()), refusal);

        let write = DecideIn {
            standing: Some(ModeRowId::of(&[b"row"])),
            model: Some(Sureness::Sure),
            ..base
        };
        let bypass = ModeRowId::of(&[b"b"]);
        for basis in [
            GoBasis::NeverAsk { bypassed_by: vec![bypass] },
            GoBasis::NeverAskByRow(vec![ModeRowId::of(&[b"r"])]),
            GoBasis::StandingGrant,
            GoBasis::StandingRow(ModeRowId::of(&[b"s"])),
            GoBasis::ModelSure,
            GoBasis::ItsOwnData,
            GoBasis::OwnDataYes,
            GoBasis::OwnerOwnAct(OwnerOwnAct::OwnExport),
            GoBasis::GuardOff(vec![GuardedEffect::Erase]),
            GoBasis::GuardGranted(vec![GuardedEffect::Erase]),
        ] {
            assert_eq!(require_proposal_ask(&write, Decision::Go(basis)), Decision::Ask(strict_plan()));
        }

        let other = person("other-person");
        let data = Act {
            own_data: Some(OwnData { about: other, standing_yes: true }),
            ..work.clone()
        };
        let own = DecideIn { act: &data, ..write };
        let expected = AskPlan { to: AskTo::OwnData(other), ..strict_plan() };
        assert_eq!(require_proposal_ask(&own, Decision::Go(GoBasis::OwnDataYes)), Decision::Ask(expected));

        let erase = Act { reaches: [effects::ERASE].into(), ..work.clone() };
        let guarded = DecideIn { act: &erase, live_owners: 2, veto_window_ms: 60_000, ..write };
        let delay = AskPlan {
            to: AskTo::OtherOwners,
            proof: ProofWanted { answer: None, quorum: None, window_ms: Some(60_000) },
            mode: Mode::NeverAsk,
            bypassed_by: vec![bypass],
            silence: Silence::Hold,
        };
        let mut explicit = strict_plan();
        explicit.proof.window_ms = Some(60_000);
        assert_eq!(require_proposal_ask(&guarded, Decision::Ask(delay)), Decision::Ask(explicit));
        let soft = AskPlan {
            mode: Mode::AskWhenUnsure,
            silence: Silence::GoAheadWithUndo,
            bypassed_by: vec![bypass],
            ..strict_plan()
        };
        assert_eq!(require_proposal_ask(&write, Decision::Ask(soft)), Decision::Ask(strict_plan()));
    }

    #[test]
    fn unsure_contributors_follow_class_sureness_and_preserve_the_erase_window() {
        let classes = act_classes();
        let agent = caller(PersonKind::Agent, false);
        let power = yes();
        let never = ModeInForce { start: Start::NoDefault, ..mode_in(Mode::NeverAsk) };
        let guards = Guards::default();
        let guest = ContributorSubject {
            person: person("guest"),
            kind: ContributorKind::TurnAuthor,
            mode: Mode::AskWhenUnsure,
            rate_exceeded: false,
            spend_exceeded: false,
        };
        let sure = Some(Sureness::Sure);
        for (class, model, asks) in [
            (classes::WIDEN_OTHERS_GRANT, sure, true),
            (classes::REVERSIBLE_WORK, sure, true),
            (classes::OUTBOUND_SEND, sure, false),
            (classes::ERASE, None, true),
        ] {
            let erase = class == classes::ERASE;
            let undo = if erase { Undo::OneWay } else { Undo::Undoable };
            let act = Act { class, undo, ..work() };
            let mut request = input(&act, &agent, &power, &never, &classes);
            request.model = model;
            if erase {
                request.live_owners = 2;
                request.veto_window_ms = 5_000;
                let base = decide_with_guards(&request, &guards);
                assert!(matches!(base, Decision::Ask(p) if p.mode == Mode::NeverAsk && p.proof.answer.is_none()));
            }
            let (decision, evidence) = decide_with_contributors(
                &request, &guards, ContributorBasis::Contributors, false, std::slice::from_ref(&guest),
            );
            assert_eq!(evidence.triggered_by_ask, asks, "{}", act.class);
            if !asks {
                assert!(matches!(decision, Decision::Go(_)));
                continue;
            }
            assert_eq!(evidence.triggering_contributors, [guest.person]);
            let Decision::Ask(plan) = decision else { panic!("{} must ask", act.class) };
            assert_eq!(plan.mode, Mode::AskWhenUnsure);
            if erase {
                assert_eq!(plan.to, AskTo::Ladder);
                assert!(plan.proof.answer.is_some());
                assert_eq!(plan.proof.window_ms, Some(5_000));
                assert_eq!(plan.silence, Silence::Hold);
            }
        }
    }

    #[test]
    fn p10_contributors_human_owner_direct_act_not_held_while_agent_still_asks() {
        use ContributorBasis::{ActingOnly, Contributors};
        use PersonKind::{Agent, Human};

        let classes = act_classes();
        let work = work();
        let owner = caller(Human, true);
        let power = yes();
        let never = ModeInForce { start: Start::NoDefault, ..mode_in(Mode::NeverAsk) };
        let base = input(&work, &owner, &power, &never, &classes);
        let guest = ContributorSubject {
            person: person("guest-contrib"),
            kind: ContributorKind::Human,
            mode: Mode::AlwaysAsk,
            rate_exceeded: true,
            spend_exceeded: true,
        };
        let ask_only = ContributorSubject {
            rate_exceeded: false,
            spend_exceeded: false,
            ..guest.clone()
        };
        let check = |input: &DecideIn<'_>, subjects: &[ContributorSubject]| {
            decide_with_contributors(input, &Guards::default(), Contributors, false, subjects)
        };
        let guests = std::slice::from_ref(&guest);
        let (go, evidence) = check(&base, guests);
        assert!(matches!(go, Decision::Go(_)));
        assert_eq!(evidence.recorded_contributors, [guest.person]);
        assert_eq!(evidence.evaluated_subjects, [owner.person]);
        assert!(evidence.triggering_contributors.is_empty());
        assert!(!evidence.triggered_by_ask && !evidence.triggered_by_rate && !evidence.triggered_by_spend);

        for (kind, is_owner) in [(Agent, false), (Agent, true), (Human, false)] {
            let actor = caller(kind, is_owner);
            let current = DecideIn { actor: &actor, ..base };
            let subjects = std::slice::from_ref(&ask_only);
            for requested in [Contributors, ActingOnly] {
                let (decision, evidence) = decide_with_contributors(
                    &current, &Guards::default(), requested, false, subjects,
                );
                assert_eq!(decision, Decision::Ask(strict_plan()));
                assert_eq!(evidence.effective_basis, Contributors);
                assert!(evidence.triggered_by_ask);
                assert_eq!(evidence.triggering_contributors, [guest.person]);
            }
            let (decision, evidence) = decide_with_contributors(
                &current, &Guards::default(), ActingOnly, true, subjects,
            );
            assert!(matches!(decision, Decision::Go(_)));
            assert_eq!(evidence.effective_basis, ActingOnly);
            assert_eq!(evidence.recorded_contributors, [guest.person]);
            assert_eq!(evidence.evaluated_subjects, [actor.person]);
        }

        for (rate_exceeded, spend_exceeded) in [(true, false), (false, true)] {
            let own = ContributorSubject {
                person: owner.person,
                kind: ContributorKind::Human,
                mode: Mode::NeverAsk,
                rate_exceeded,
                spend_exceeded,
            };
            let (held, evidence) = check(&base, &[guest.clone(), own]);
            assert_eq!(held, Decision::Ask(strict_plan()));
            assert!(!evidence.triggered_by_ask);
            assert_eq!(evidence.triggered_by_rate, rate_exceeded);
            assert_eq!(evidence.triggered_by_spend, spend_exceeded);
            assert_eq!(evidence.triggering_contributors, [owner.person]);
        }

        let always = ModeInForce { mode: Mode::AlwaysAsk, ..never.clone() };
        let strict = DecideIn { mode: &always, ..base };
        assert_eq!(check(&strict, guests).0, Decision::Ask(strict_plan()));
        let erase = Act { reaches: [effects::ERASE].into(), ..work.clone() };
        let guarded = DecideIn { act: &erase, live_owners: 2, veto_window_ms: 60_000, ..base };
        let plan = asked(check(&guarded, guests).0, AskTo::OwnProof(owner.person), Mode::AlwaysAsk);
        assert_eq!(plan.proof.window_ms, Some(60_000));
    }
}

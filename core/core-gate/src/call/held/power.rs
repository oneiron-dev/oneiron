//! Unified missing-power held-act entry (`held::hold_for_power`), single target-to-power
//! adapter, and single-use `Once` Grant basis revalidation at resume and commit.
//!
//! Both explicit `checkin.request_opening` calls and the direct-call row (`the-shipped-power-runs-or-asks`)
//! park the exact target as an ordinary [`HeldAct`] and one ordinary [`AskRow`] (with typed
//! [`PowerAsk`] and [`RiskCause`], never a held wrapper or private reach tag). Proposing requires
//! **no** grant of the missing power and authorizes no read or effect.

use super::{CalleeSight, FrozenActor, FrozenOrigin, HeldAct, callee_of, held_key};
use crate::Gate;
use crate::call::{Flight, Stage, hands, opening, refuse, session};
use crate::core_body::part_b::opening_request::words as req_words;
use crate::judge::{self, Judged, Power, ProvedActor, definition_proposal};
use crate::kinds::KIND_HELD;
use crate::life::{ActMove, ActState, GATE_LIFE};
use crate::types::{CallAnswer, CommitPlan, Origin, ReadState, ReceiptEnd, Times};
use crate::verbs::VerbBody;
use crate::view::NarrowedView;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::{
    Act, AskPlan, AskRow, AskTo, Asker, GuardedEffect, Ladder, Mode, PowerAsk, ProofKind,
    ProofWanted, Reply, RiskCause, Rung, RungKind, Silence, Undo, classes,
};
use core_decls::grant::{GrantId, Holder, Reach};
use core_decls::setting::Value;
use core_gate_read::opening::{OpeningSource, normalize_reach};
use core_grant::judge::{is_owner, is_owner_grant, setting_key_power};
use core_grant::{Allowed, Basis, Under};
use core_pack::CORE;
use core_pack_api::{Access, InputRead, VerbDecl};
use core_people::{PersonId, ProofKind as Credential};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Result of the single target-to-power adapter ([`target_power`]).
///
/// The new declaration row swaps only this adapter when `owner_open` Setting keys fold into
/// exact act powers on verb declarations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TargetPower {
    /// Exact missing power named by the registered target.
    pub(crate) power: Name,
    /// Risk classification of the missing power.
    pub(crate) cause: RiskCause,
    /// Legacy `owner_open` Setting key name when the target uses one on this parent; `None` for
    /// exact-act-power targets.
    pub(crate) legacy_key: Option<Name>,
}

/// Single target-to-power adapter for registered target verbs.
///
/// Consumes the power named by the registered target declaration, never blindly by the requester:
/// - When the target carries a registered `owner_open` control key on this parent, normalizes it
///   at the boundary to `setting_key_power(&key)` with `RiskCause::RiskyPower`.
/// - Otherwise uses the target's exact `verb.power` with `legacy_key: None`.
pub(crate) fn target_power(read: &ReadState, verb: &VerbDecl) -> Result<TargetPower, Refusal> {
    if let Some(desc) = read.folded.act_power_descriptor(&read.tables, &verb.name) {
        return Ok(TargetPower {
            power: desc.branch_power().clone(),
            cause: if desc.is_risky() {
                RiskCause::RiskyPower
            } else {
                RiskCause::MissingPower
            },
            legacy_key: None,
        });
    }
    let risky = verb.effects.iter().any(|e| {
        GuardedEffect::of_name(e).is_some()
            || read.tables.effects.get(e).is_some_and(|decl| decl.guarded)
    }) || matches!(
        &verb.access,
        Access::Write { class, .. }
            if *class == classes::ERASE
                || *class == classes::OWNERSHIP_TRANSFER
                || *class == classes::WIDEN_OTHERS_GRANT
                || *class == classes::VAULT_DELETE
                || *class == classes::SIGN_AS_VAULT
    );
    Ok(TargetPower {
        power: verb.power.clone(),
        cause: if risky {
            RiskCause::RiskyPower
        } else {
            RiskCause::MissingPower
        },
        legacy_key: None,
    })
}

/// Decodes a legacy `owner_open` key name at the boundary for keyless standing requests
/// (`checkin.request_opening` with `target: None`).
pub(crate) fn decode_legacy_key_power(
    read: &ReadState,
    key: &Name,
) -> Result<TargetPower, Refusal> {
    let Some(desc) = crate::judge::resolve_requested_act_power(read, key) else {
        return Err(Refusal::new(
            req_words::OPENING_KEY_INVALID,
            format!("{key} is not an active registered act power"),
        ));
    };
    Ok(TargetPower {
        power: desc.branch_power().clone(),
        cause: if desc.is_risky() {
            RiskCause::RiskyPower
        } else {
            RiskCause::MissingPower
        },
        legacy_key: None,
    })
}

/// Typed missing-power hold metadata frozen directly on an ordinary [`HeldAct`]'s [`FrozenOrigin`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerHoldFrozen {
    /// Exact missing power required by the registered target (or decoded from an old key name).
    pub power: Name,
    /// Risk cause of this missing-power ask.
    pub cause: RiskCause,
    /// Legacy `owner_open` key name if this hold maps to an `owner_open` key; `None` on the new
    /// exact-act-power route.
    pub legacy_key: Option<Name>,
    /// Effective normalized reach of the held act.
    pub reach: Reach,
    /// Registered owner of the target verb (`CORE` or pack name) frozen at hold time.
    pub owner: Name,
    /// Frozen declaration + pack pin identity digest.
    pub decl_digest: Id,
    /// True when an exact target write is attached; false for keyless standing requests.
    pub attached: bool,
    /// True when an independent Check-in wait stood at hold time.
    pub independent_wait: bool,
    /// True when the hold entered via `checkin.request_opening` and wraps output as
    /// `OpeningOutcome`; false for direct calls via [`hold_for_power`].
    pub wrap_opening_outcome: bool,
    /// Source of the proposal (`Direct` or `Program { outer }`).
    pub source: OpeningSource,
    /// True when an approved power hold transitioned into a follow-on ordinary wait.
    pub reheld_ordinary: bool,
    /// Row versions read by `select_power` when selecting this shortfall branch.
    #[serde(default)]
    pub bound_selection: Vec<(RowKey, Id)>,
}

/// Resolved missing-power metadata unifying new [`FrozenOrigin::PowerHold`] rows and older
/// stored [`FrozenOrigin::Opening`] / bare opening rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ResolvedPowerHold {
    pub(crate) power: Name,
    pub(crate) cause: RiskCause,
    pub(crate) legacy_key: Option<Name>,
    pub(crate) reach: Reach,
    pub(crate) owner: Option<Name>,
    pub(crate) decl_digest: Option<Id>,
    pub(crate) attached: bool,
    pub(crate) wrap_opening_outcome: bool,
    pub(crate) source: OpeningSource,
    pub(crate) reheld_ordinary: bool,
    pub(crate) bound_selection: Vec<(RowKey, Id)>,
}

impl ResolvedPowerHold {
    pub(crate) fn requires_owner(&self) -> bool {
        self.cause.is_risky() || self.legacy_key.is_some()
    }
}

/// Resolves missing-power hold metadata from `held` and `ask`, supporting both new typed
/// [`FrozenOrigin::PowerHold`] / [`AskRow::power_ask`] rows and older stored rows.
pub(crate) fn resolve_power_hold(held: &HeldAct, ask: &AskRow) -> Option<ResolvedPowerHold> {
    if !ask.is_power_ask() || ask.is_handover() {
        return None;
    }
    let program_meta = held.origin.program_opening_meta();
    if let Some(meta) = held.origin.power_hold_meta() {
        return Some(ResolvedPowerHold {
            power: meta.power.clone(),
            cause: meta.cause,
            legacy_key: meta.legacy_key.clone(),
            reach: normalize_reach(meta.reach),
            owner: Some(meta.owner.clone()),
            decl_digest: Some(meta.decl_digest),
            attached: meta.attached,
            wrap_opening_outcome: meta.wrap_opening_outcome,
            source: meta.source.clone(),
            reheld_ordinary: meta.reheld_ordinary,
            bound_selection: meta.bound_selection.clone(),
        });
    }
    // Legacy stored HeldAct (FrozenOrigin::Opening or bare HeldAct from old fixtures).
    let req = hands::opening::request_of(held)?;
    let power = ask
        .missing_power()
        .cloned()
        .or_else(|| setting_key_power(&req.key))
        .unwrap_or_else(|| req.key.clone());
    let cause = ask.power_cause().unwrap_or(if program_meta.is_some() {
        RiskCause::ProgramOwnProof
    } else {
        RiskCause::RiskyPower
    });
    let old_meta = held.origin.opening_meta();
    let attached = req.target.is_some();
    let wrap_opening_outcome =
        program_meta.is_none() && held.verb != core_gate_read::opening::REQUEST_OPENING;
    Some(ResolvedPowerHold {
        power,
        cause,
        legacy_key: Some(req.key),
        reach: normalize_reach(ask.act.reach),
        owner: old_meta.as_ref().map(|m| m.owner.clone()),
        decl_digest: old_meta.as_ref().map(|m| m.decl_digest),
        attached,
        wrap_opening_outcome,
        source: held.origin.opening_source(),
        reheld_ordinary: old_meta.is_some_and(|m| m.reheld_ordinary),
        bound_selection: Vec::new(),
    })
}

/// Parameters for [`hold_for_power`]: proved caller/chain and source, frozen target and claim on
/// its authority, effective place, exact needed power, validated plan/ladder, and live
/// dependencies. Needs **no** grant of the missing power.
pub(crate) struct PowerHold {
    /// Proved live requester proposing this act.
    pub(crate) requester: PersonId,
    /// Exact missing power named by the registered target (or decoded from an old key name).
    pub(crate) power: Name,
    /// Risk classification of this missing-power ask.
    pub(crate) cause: RiskCause,
    /// Legacy `owner_open` key name when entered through the old key boundary; `None` on the new
    /// exact-act-power route.
    pub(crate) legacy_key: Option<Name>,
    /// Effective place where the target act would run.
    pub(crate) effective_place: Place,
    /// Normalized reach of the target act.
    pub(crate) reach: Reach,
    /// Effects the target act reaches (declared + conditional).
    pub(crate) reaches: BTreeSet<Name>,
    /// Optional requester-supplied note, kept ONLY in `gate.opening` (never duplicated in `HeldAct`).
    pub(crate) reason: Option<String>,
    /// Proposal source (`Direct` or `Program { outer }`).
    pub(crate) source: OpeningSource,
    /// Trusted sole-Owner program provenance when `cause == RiskCause::ProgramOwnProof`.
    pub(crate) program_meta: Option<opening::ProgramHoldMeta>,
    /// True when an exact target write is attached; false for keyless standing requests.
    pub(crate) attached: bool,
    /// True when an independent Check-in wait stood at hold time.
    pub(crate) independent_wait: bool,
    /// True when entered via `checkin.request_opening` (wraps target output as `OpeningOutcome`).
    pub(crate) wrap_opening_outcome: bool,
    /// Grants the caller held on the proposal path (may be empty for a fresh role with no grant).
    pub(crate) under: Vec<Id>,
    /// Snapshot sequence read for the proposal.
    pub(crate) seq: u64,
    /// Optional pre-validated `(AskPlan, Ladder)`; when `None`, built and validated here.
    pub(crate) plan_and_ladder: Option<(AskPlan, Ladder)>,
    /// Optional lawful caller/callee views for freezing `ActInput::binds`; when `None`, computed
    /// strictly from the caller's own actual read scope (never elevating sight).
    pub(crate) caller_view: Option<NarrowedView>,
    pub(crate) callee_view: Option<NarrowedView>,
    pub(crate) bound_selection: Vec<(RowKey, Id)>,
}

/// Builds and validates the [`AskPlan`] and [`Ladder`] for a missing-power proposal.
#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_and_ladder(
    read: &ReadState,
    requester: PersonId,
    power: &Name,
    cause: RiskCause,
    reach: &Reach,
    place: &Place,
    never: &BTreeSet<Id>,
) -> Result<(AskPlan, Ladder), Refusal> {
    let owners = core_grant::owners(&read.folded.grant, &read.folded.people);
    match cause {
        RiskCause::ProgramOwnProof => {
            if owners.as_slice() != [requester] {
                return Err(Refusal::new(
                    core_checkin::words::OWNER_ONLY,
                    "only a sole Owner's program may ask for own proof",
                ));
            }
            let plan = AskPlan {
                to: AskTo::OwnProof(requester),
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
                    people: vec![requester],
                    waits_ms: None,
                }],
                skipped: Vec::new(),
            };
            Ok((plan, ladder))
        }
        RiskCause::RiskyPower => {
            let eligible: Vec<PersonId> = owners
                .into_iter()
                .filter(|p| !never.contains(&p.0))
                .collect();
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
            let mut ladder = Ladder {
                rungs: Vec::new(),
                skipped: Vec::new(),
            };
            if eligible.is_empty() {
                ladder.skipped.push(RungKind::Owners);
            } else {
                ladder.rungs.push(Rung {
                    kind: RungKind::Owners,
                    people: eligible,
                    waits_ms: None,
                });
            }
            Ok((plan, ladder))
        }
        RiskCause::MissingPower => {
            let chain = judge::parent_chain_of(read, place)?;
            let after = judge::pause_after(read, &chain).unwrap_or(Value::Absent);
            let mut holders: Vec<PersonId> =
                judge::holders_of_ordinary_answer_power_live(read, power, reach, &chain, false)
                    .into_iter()
                    .filter(|p| !never.contains(&p.0) && !owners.contains(p))
                    .filter(|p| {
                        judge::ordinary_answer_power_live(read, *p, power, reach, &chain, false)
                            .is_some_and(|allowed| {
                                judge::allowed_not_paused(read, &allowed, &after)
                            })
                    })
                    .collect();
            holders.sort();
            holders.dedup();
            let eligible_owners: Vec<PersonId> = owners
                .into_iter()
                .filter(|p| !never.contains(&p.0))
                .collect();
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
            let mut ladder = Ladder {
                rungs: Vec::new(),
                skipped: Vec::new(),
            };
            if !holders.is_empty() {
                ladder.rungs.push(Rung {
                    kind: RungKind::Holders,
                    people: holders,
                    waits_ms: None,
                });
            }
            if eligible_owners.is_empty() {
                ladder.skipped.push(RungKind::Owners);
            } else {
                ladder.rungs.push(Rung {
                    kind: RungKind::Owners,
                    people: eligible_owners,
                    waits_ms: None,
                });
            }
            Ok((plan, ladder))
        }
    }
}

/// Parks one missing-power proposal as an ordinary [`HeldAct`] and one ordinary [`AskRow`] (with
/// typed [`PowerAsk`] and [`RiskCause`]), reserving its local deduplication/cooldown slot in
/// `gate.opening`, in ONE atomic commit.
///
/// Exposed beside `held::hold_act` for both `checkin.request_opening` and the direct-call row.
/// Needs **no** grant of the missing power to propose; authorizes no read or effect.
pub(crate) fn hold_for_power(
    gate: &mut Gate,
    read: &ReadState,
    f: &Flight,
    hold: &PowerHold,
    times: Times,
) -> CallAnswer {
    if let Err(r) = GATE_LIFE.go(ActState::Called, ActMove::ProveAndJudge, ActState::Held) {
        return CallAnswer::Refused {
            refusal: r,
            receipt: None,
        };
    }
    if let Err(r) = judge::copy_may_act(read, &f.row.entry.decl) {
        return refuse(gate, f, None, r, Stage::Judging, times);
    }
    if let Err(r) = opening::decode_canonical_act_input(&f.input) {
        return refuse(gate, f, None, r, Stage::Judging, times);
    }
    if hold.attached && (!f.row.entry.decl.is_write() || matches!(f.row.body, VerbBody::NotHere)) {
        let r = Refusal::new(
            req_words::OPENING_INVALID_TARGET,
            format!(
                "{} is not an attachable local write verb",
                f.row.entry.decl.name
            ),
        );
        return refuse(gate, f, None, r, Stage::Judging, times);
    }
    // Never store a secret-bearing frame that cannot be held.
    if matches!(&f.row.body, VerbBody::Core(_))
        && hands::route_of(&f.row.entry.decl.name, read.folded.rooted)
            .is_some_and(hands::carries_a_value)
    {
        let r = Refusal::new(
            crate::call::words::VALUE_NEVER_HELD,
            format!(
                "{} carries a secret value in its input and cannot be held",
                f.row.entry.decl.name
            ),
        );
        return refuse(gate, f, None, r, Stage::Judging, times);
    }
    if let Some(r) = crate::call::refused_for_a_packs_input(read, f) {
        return refuse(gate, f, None, r, Stage::Judging, times);
    }
    if hold.attached
        && let VerbBody::Pack(body) = &f.row.body
        && !body.reads_input(&f.row.entry.decl.name, &f.input)
    {
        let r = Refusal::new(
            crate::words::INPUT_UNREADABLE,
            format!(
                "the pack of {} cannot read this frame as the verb's input form; nothing of it is held",
                f.row.entry.decl.name
            ),
        );
        return refuse(gate, f, None, r, Stage::Judging, times);
    }
    let chain = match judge::parent_chain_of(read, &hold.effective_place) {
        Ok(c) => c,
        Err(r) => return refuse(gate, f, None, r, Stage::Judging, times),
    };
    let role_table = match judge::role_table_in_force(read, &chain) {
        Ok(rt) => rt,
        Err(r) => return refuse(gate, f, None, r, Stage::Judging, times),
    };

    let program = hold.cause == RiskCause::ProgramOwnProof;
    let program_outer = match hold.source {
        OpeningSource::Direct => None,
        OpeningSource::Program { outer } if program => Some(outer),
        OpeningSource::Program { .. } => {
            let r = Refusal::new(
                core_checkin::words::OWNER_ONLY,
                "program opening source requires verified sole-Owner program provenance",
            );
            return refuse(gate, f, None, r, Stage::Judging, times);
        }
    };
    if program != hold.program_meta.is_some() || program != program_outer.is_some() {
        let r = Refusal::new(
            core_checkin::words::OWNER_ONLY,
            "program opening metadata disagrees with program provenance",
        );
        return refuse(gate, f, None, r, Stage::Judging, times);
    }

    let Some(requester_kind) = read.folded.people.kind(&hold.requester) else {
        let r = Refusal::new(
            req_words::OPENING_CALLER_INELIGIBLE,
            "the requester is not in the vault",
        );
        return refuse(gate, f, None, r, Stage::Judging, times);
    };
    if !read.folded.people.is_in(&hold.requester) {
        let r = Refusal::new(
            req_words::OPENING_CALLER_INELIGIBLE,
            "the requester is not live in the vault",
        );
        return refuse(gate, f, None, r, Stage::Judging, times);
    }

    let by_pack = f.from_outer.by_pack.as_ref();
    let core_verb_by_no_pack = f.row.owner == CORE && by_pack.is_none();
    let fallback_view;
    let caller_view_ref: &dyn View = match &hold.caller_view {
        Some(v) => v,
        None => {
            fallback_view =
                lawful_proposal_view(read, f, hold.requester, &role_table, hold.effective_place);
            &fallback_view
        }
    };
    let callee_view_ref: &dyn View = hold
        .callee_view
        .as_ref()
        .map_or(caller_view_ref, |v| v as &dyn View);
    let callee = callee_of(gate, &f.row.owner, by_pack).map(|(pack, nameable, others_refused)| {
        CalleeSight {
            pack,
            nameable,
            others_refused,
            view: callee_view_ref,
        }
    });

    let reach = normalize_reach(hold.reach);
    let frozen_meta = PowerHoldFrozen {
        power: hold.power.clone(),
        cause: hold.cause,
        legacy_key: hold.legacy_key.clone(),
        reach,
        owner: f.row.owner.clone(),
        decl_digest: opening::decl_digest(read, &f.row),
        attached: hold.attached,
        independent_wait: hold.independent_wait,
        wrap_opening_outcome: hold.wrap_opening_outcome,
        source: hold.source.clone(),
        reheld_ordinary: false,
        bound_selection: hold.bound_selection.clone(),
    };
    let origin = match FrozenOrigin::freeze(&f.origin).calling(by_pack).naming(
        &f.input,
        caller_view_ref,
        core_verb_by_no_pack,
        callee,
    ) {
        Ok(origin) => origin
            .scoped(session::kept(gate, f))
            .with_power_hold(frozen_meta)
            .with_heard_rows(f.from_outer.heard_rows.as_deref().map(Vec::as_slice)),
        Err(r) => return refuse(gate, f, None, r, Stage::Judging, times),
    };
    let origin = match (program_outer, hold.program_meta) {
        (Some(outer), Some(meta)) => {
            origin.with_program_opening(outer, meta.owner_key, meta.direct_only)
        }
        _ => origin,
    };

    let (lineage, run, fork) =
        opening::run_lineage_and_forks(&read.snapshot, &read.folded.people, hold.requester);
    let asker = Asker {
        person: hold.requester,
        kind: requester_kind,
        lineage,
        run,
        fork,
        pack: None,
        slot: None,
        longer_wait_ms: None,
        cutoff: None,
    };
    let never = asker.never_answers();
    let (plan, ladder) = match &hold.plan_and_ladder {
        Some((p, l)) => {
            // Validate caller-supplied ladder obeys CK-2 (unless program OwnProof).
            if !program
                && l.rungs
                    .iter()
                    .flat_map(|r| r.people.iter())
                    .any(|p| never.contains(&p.0))
            {
                let r = Refusal::new(
                    core_checkin::words::OWN_ASK,
                    "a missing-power ladder cannot include the asker, its lineage, or its forks",
                );
                return refuse(gate, f, None, r, Stage::Judging, times);
            }
            (p.clone(), l.clone())
        }
        None => match plan_and_ladder(
            read,
            hold.requester,
            &hold.power,
            hold.cause,
            &reach,
            &hold.effective_place,
            &never,
        ) {
            Ok(pl) => pl,
            Err(r) => return refuse(gate, f, None, r, Stage::Judging, times),
        },
    };

    let held_id = judge::held_of(f.call);
    let effect = judge::effect_of(
        f.call,
        &f.row.entry.decl.name,
        &f.input,
        &hold.effective_place,
    );
    let (class, undo) = match &f.row.entry.decl.access {
        Access::Write { class, undo } => (
            class.clone(),
            match undo {
                core_pack_api::Undo::ByVerb { .. } => Undo::Undoable,
                core_pack_api::Undo::ByVerbWithin { .. } => Undo::OneWayOnceSent,
                core_pack_api::Undo::OneWay => Undo::OneWay,
                core_pack_api::Undo::Unstated => Undo::Unstated,
            },
        ),
        Access::Read => (f.row.entry.decl.name.clone(), Undo::Undoable),
    };
    let act = Act {
        held_act: held_id.0,
        effect,
        class,
        reaches: hold.reaches.clone(),
        undo,
        reach,
        place: hold.effective_place,
        reads_only: false,
        own_data: None,
        owner_own: None,
        statutory_request: false,
    };
    let power_ask = PowerAsk {
        power: hold.power.clone(),
        cause: hold.cause,
        attached: hold.attached,
        program,
    };
    let (ask, ask_batch) = match core_checkin::open_for_power(
        &read.snapshot,
        &plan,
        &act,
        &asker,
        ladder,
        power_ask,
        &crate::call::here(gate, times),
    ) {
        Ok(opened) => opened,
        Err(r) => return refuse(gate, f, None, r, Stage::Judging, times),
    };

    let slot_key = hold.legacy_key.as_ref().unwrap_or(&hold.power).clone();
    let slot = crate::kinds::opening::Binding {
        requester: hold.requester,
        key: slot_key.clone(),
        reach,
        ask: ask.id,
        held: held_id,
        request: f.request,
        attached: hold.attached,
    };
    let reask_ms = if program {
        Some(0)
    } else {
        opening::reask_ms_in_force(read)
    };
    let reserve_batch = match crate::kinds::opening::reserve(
        &read.snapshot,
        &slot,
        hold.effective_place,
        hold.reason.as_deref(),
        times.authority,
        reask_ms,
    ) {
        Ok(batch) => batch,
        Err(crate::kinds::opening::Error::Occupied) => {
            let r = Refusal::new(
                req_words::OPENING_REQUEST_WAITS,
                format!("an opening request for {slot_key} at {reach:?} is already waiting"),
            );
            return refuse(gate, f, None, r, Stage::Judging, times);
        }
        Err(crate::kinds::opening::Error::TooSoon) => {
            let why = match opening::next_ask_moment_after_denial(
                &read.snapshot,
                &slot,
                hold.effective_place,
                reask_ms,
            ) {
                Some(next) => format!(
                    "an opening request for {slot_key} was recently denied; you may ask again from Moment({})",
                    next.0
                ),
                None => format!(
                    "an opening request for {slot_key} was recently denied and cannot be asked again while checkin.opening_reask_ms blocks re-asking"
                ),
            };
            let r = Refusal::new(req_words::OPENING_ASKED_TOO_SOON, why);
            return refuse(gate, f, None, r, Stage::Judging, times);
        }
        Err(_) => {
            let r = Refusal::new(
                req_words::OPENING_INVALID_TARGET,
                "the opening reservation could not be created",
            );
            return refuse(gate, f, None, r, Stage::Judging, times);
        }
    };

    let actor = match (program_outer, hold.program_meta) {
        // Never freeze owner_grade on a caller-program opening hold.
        (Some(outer), Some(_)) => FrozenActor::Carried {
            outer,
            chain: vec![Holder::person(hold.requester)],
        },
        _ => FrozenActor::freeze(&f.actor),
    };
    let row = HeldAct {
        id: held_id,
        call: f.call,
        verb: f.row.entry.decl.name.clone(),
        input: f.input.clone(),
        place: hold.effective_place,
        actor,
        for_whom: f.for_whom,
        origin,
        request: f.request,
        effect,
        ask: ask.id,
        under: hold.under.clone(),
        reaches: ask.act.reaches.iter().cloned().collect(),
        seq: hold.seq,
    };
    let key = held_key(&row.id);
    let mut batch = crate::call::give_back(gate, f, times)
        .and(reserve_batch)
        .and(ask_batch)
        .expect(key.clone(), Expected::Absent)
        .put(Draft::of(key, KIND_HELD, hold.effective_place, &row));
    for (bound_key, bound_ver) in &hold.bound_selection {
        batch = batch.expect(bound_key.clone(), Expected::Version(*bound_ver));
    }
    let plan = CommitPlan {
        header: f.header(hold.effective_place, hold.under.clone()),
        end: ReceiptEnd::Held,
        word: None,
        batch,
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: Vec::new(),
        keep_answer: None,
    };
    row.commit(gate, read, f, plan, &f.row.entry.decl, times)
}

/// Caller's own actual read scope for a proposal that has no grant of the missing power.
/// Never elevates sight beyond the caller's real standing read Grants.
fn lawful_proposal_view(
    read: &ReadState,
    f: &Flight,
    requester: PersonId,
    role_table: &Value,
    place: Place,
) -> NarrowedView {
    let holder = Holder::person(requester);
    let reader = judge::scope_of(read, &holder, role_table);
    let body = if f.row.owner == CORE {
        core_gate_read::view::BodyOf::Core
    } else {
        core_gate_read::view::BodyOf::Pack(f.row.owner.clone())
    };
    let view = NarrowedView::new(read, body.clone(), reader, Vec::new());
    if matches!(body, core_gate_read::view::BodyOf::Pack(_)) {
        view.kept_rows_from(place)
    } else {
        view
    }
}

/// Row agent-saves-a-document-version: the ask for a call its pack says was made on something that stands (a change of a
/// saved agent definition), whose caller, a live person or agent calling for itself from its host, may read all of that
/// and holds no power to make it. `None`: no such call, and it is refused for its missing power as every other. The
/// holder is asked for the call as it came: its input keeps the exact words and the version they were written on.
/// Nothing is granted, and the call is judged again on the yes.
pub(crate) fn request_change(
    gate: &mut Gate,
    read: &ReadState,
    f: &Flight,
    times: Times,
) -> Option<CallAnswer> {
    if f.went_on_before() || !matches!(f.origin, Origin::Host) {
        return None;
    }
    let VerbBody::Pack(body) = &f.row.body else {
        return None;
    };
    let verb = &f.row.entry.decl;
    let input = judge::read_input(verb, &f.as_request()).ok()?;
    let on = body.made_on(&verb.name, &input.args)?;
    let requester = definition_proposal::reader(read, &f.actor, f.for_whom, &input.place, &on)?;
    let chain = judge::parent_chain_of(read, &input.place).ok()?;
    let role_table = judge::role_table_in_force(read, &chain).ok()?;
    let own_view = lawful_proposal_view(read, f, requester, &role_table, input.place);
    if !definition_proposal::is_shown(&on, &own_view, &input.place) {
        return None;
    }
    let hold = PowerHold {
        requester,
        power: verb.power.clone(),
        cause: RiskCause::MissingPower,
        legacy_key: None,
        effective_place: input.place,
        reach: Reach::At(input.place),
        reaches: verb.effects.iter().cloned().collect(),
        reason: None,
        source: OpeningSource::Direct,
        program_meta: None,
        attached: true,
        independent_wait: false,
        wrap_opening_outcome: false,
        under: Vec::new(),
        seq: read.snapshot.seq(),
        plan_and_ladder: None,
        caller_view: None,
        callee_view: None,
        bound_selection: Vec::new(),
    };
    Some(hold_for_power(gate, read, f, &hold, times))
}

/// True when `held` is a resumed direct `hold_for_power` target (`legacy_key.is_none()`) settled
/// with `Reply::ApproveOnce` (requiring single-use Once Grant basis at resume and commit).
pub(crate) fn is_direct_once_power_resume(read: &ReadState, held: &HeldAct) -> bool {
    let Some(meta) = held.origin.power_hold_meta() else {
        return false;
    };
    if meta.reheld_ordinary || !meta.attached || meta.legacy_key.is_some() {
        return false;
    }
    let Ok((ask, _)) = core_checkin::read_ask(&read.snapshot, held.ask) else {
        return false;
    };
    ask.is_power_ask()
        && ask
            .settlement
            .as_ref()
            .is_some_and(|s| s.reply == Reply::ApproveOnce)
}

/// Constructs a single-use `Power` standing on a verified `ApproveOnce` missing-power ask when
/// resuming a direct [`hold_for_power`] call whose caller does not hold `verb.power` in Grant.
///
/// Never impersonates the answering holder or Owner: `holders` and `asked` stay strictly the
/// requester, so `readers` and `writer` stay the requester's own. Works across single-machine and
/// multi-machine vaults for both pack and core writes (backed by a verified unspent signed
/// `checkin.once_yes` in rooted vaults), refusing off-machine asks, authority drift, stale
/// always-to-once fallback, or changed declarations/inputs.
pub(crate) fn resumed_once_power(
    read: &ReadState,
    f: &Flight,
    held: &HeldAct,
    verb: &VerbDecl,
    input: &InputRead,
) -> Result<Option<Power>, Refusal> {
    if let Some(pmeta) = held.origin.program_opening_meta() {
        let Ok((ask, _)) = core_checkin::read_ask(&read.snapshot, held.ask) else {
            return Ok(None);
        };
        if !ask.is_program_power_ask()
            || !ask
                .settlement
                .as_ref()
                .is_some_and(|s| s.reply == Reply::ApproveOnce)
        {
            return Ok(None);
        }
        let Some(meta) = resolve_power_hold(held, &ask) else {
            return Ok(None);
        };
        for (bound_key, bound_ver) in &meta.bound_selection {
            if read.snapshot.get(bound_key).map(|r| r.version()) != Some(*bound_ver) {
                return Err(Refusal::new(
                    crate::call::words::OWNER_ACCESS_CHANGED,
                    "a row bound to the power selection changed while held",
                ));
            }
        }
        let holder = Holder::person(ask.asker);
        let chain = judge::parent_chain_of(read, &input.place)?;
        let role_table = judge::role_table_in_force(read, &chain)?;
        let reach = normalize_reach(meta.reach);
        let origin_ok = matches!(
            &f.origin,
            Origin::Nested {
                outer,
                carried: None,
                ..
            } if *outer == pmeta.outer
        ) || (pmeta.direct_only && matches!(f.origin, Origin::Host));
        if ask.decides_on != read.machine
            || !origin_ok
            || !opening::resume::signed_program_once_yes_stands(
                read,
                &ask,
                held,
                &verb.name,
                &meta.power,
                reach,
            )
        {
            return Err(Refusal::new(
                crate::call::words::OWNER_ACCESS_CHANGED,
                "program once-yes no longer stands",
            ));
        }
        let allowed = Allowed {
            under: vec![Under {
                holder,
                basis: Basis::Itself,
            }],
            line_maxima: BTreeMap::new(),
        };
        return Ok(Some(Power::single_use_once(
            meta.power,
            holder,
            input.place,
            chain,
            role_table,
            allowed,
            core_machine::agent_reach(
                &read.folded.machine,
                &read.folded.people,
                &read.folded.rooting(),
                core_machine::agent_reach_default(&read.folded.setting),
                &ask.asker,
                Some(core_machine::MachineId(read.machine)),
            ),
            held.ask.0,
        )));
    }
    if !is_direct_once_power_resume(read, held) {
        return Ok(None);
    }
    let Ok((ask, _)) = core_checkin::read_ask(&read.snapshot, held.ask) else {
        return Ok(None);
    };
    let Some(meta) = resolve_power_hold(held, &ask) else {
        return Ok(None);
    };
    let (holder, chain, role_table, _) =
        verify_direct_once_basis(read, f, held, &ask, &meta, verb, &input.place)?;
    let allowed = Allowed {
        under: vec![Under {
            holder,
            basis: Basis::Itself,
        }],
        line_maxima: BTreeMap::new(),
    };
    let mut power = Power::single_use_once(
        meta.power,
        holder,
        input.place,
        chain,
        role_table,
        allowed,
        core_machine::agent_reach(
            &read.folded.machine,
            &read.folded.people,
            &read.folded.rooting(),
            core_machine::agent_reach_default(&read.folded.setting),
            &ask.asker,
            Some(core_machine::MachineId(read.machine)),
        ),
        held.ask.0,
    );
    power.reach = meta.reach;
    Ok(Some(power))
}

/// Commit-time GA-2 revalidation for a resumed direct `ApproveOnce` missing-power call:
/// re-checks live evidence, frozen input, declaration/pins, reach, signed `checkin.once_yes`
/// standing, and answering authorizer standing; pins the authorizer's standing Grant row(s); and
/// returns the `core_checkin::spend` batch consumed atomically in the execution commit.
pub(crate) fn verify_once_commit_basis(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    held: &HeldAct,
) -> Result<(Allowed, Vec<Id>, Batch, Batch), Refusal> {
    let (ask, _) = core_checkin::read_ask(&read.snapshot, held.ask)?;
    let meta = resolve_power_hold(held, &ask).ok_or_else(|| {
        Refusal::new(
            crate::call::words::OWNER_ACCESS_CHANGED,
            "missing power-hold metadata at commit",
        )
    })?;
    let (holder, _, _, authorizers) = verify_direct_once_basis(
        read,
        f,
        held,
        &ask,
        &meta,
        &judged.verb,
        &judged.input.place,
    )?;
    let here = core_checkin::Here {
        machine: read.machine,
        copy: read.copy.storage,
        now: read.times.recording,
    };
    let spend = core_checkin::spend(&read.snapshot, held.ask, held.id.0, held.effect, &here)?;
    let mut pins = Batch::new();
    for auth in authorizers {
        for g in read.folded.grant.standing_of(&Holder::person(auth)) {
            if !meta.requires_owner() || is_owner_grant(g) {
                let key = RowKey::by_id(core_grant::rows::TABLE_GRANT, g.id.0);
                if let Some(row) = read.snapshot.get(&key) {
                    pins = pins.expect(key, Expected::Version(row.version()));
                }
            }
        }
    }
    let allowed = Allowed {
        under: vec![Under {
            holder,
            basis: Basis::Itself,
        }],
        line_maxima: BTreeMap::new(),
    };
    Ok((allowed, Vec::new(), pins, spend))
}

#[allow(clippy::too_many_arguments)]
fn verify_direct_once_basis(
    read: &ReadState,
    f: &Flight,
    held: &HeldAct,
    ask: &AskRow,
    meta: &ResolvedPowerHold,
    verb: &VerbDecl,
    place: &Place,
) -> Result<(Holder, core_scope::ParentChain, Value, Vec<PersonId>), Refusal> {
    let changed = |why: &str| Refusal::new(crate::call::words::OWNER_ACCESS_CHANGED, why);
    if ask.decides_on != read.machine {
        return Err(Refusal::new(
            core_checkin::words::WRONG_MACHINE,
            "this ask is decided on another machine",
        ));
    }
    if matches!(f.row.body, VerbBody::NotHere)
        || !verb.is_write()
        || !hands::opening::core_write_once_countable(
            read,
            &verb.name,
            &f.row.body,
            *place,
            meta.reach,
            &f.input,
            ask.asker,
            matches!(&f.actor, ProvedActor::Person(p) if judge::live_owner_grade(read, p)),
            &meta.source,
            meta.legacy_key.is_some()
                || read
                    .folded
                    .act_power_descriptor(&read.tables, &verb.name)
                    .is_some_and(|d| *d.branch_power() == meta.power),
            hands::opening::BatchOnceCheck::Resume { held, ask },
        )
    {
        return Err(changed(
            "ApproveOnce on a direct power hold requires a fold-countable local write verb",
        ));
    }
    if !matches!(f.origin, Origin::Host) {
        return Err(changed(
            "a direct missing-power ApproveOnce requires a direct host origin",
        ));
    }
    let ProvedActor::Person(proved) = &f.actor else {
        return Err(changed(
            "a direct missing-power ApproveOnce requires a proved person",
        ));
    };
    if proved.person != ask.asker || !read.folded.people.is_in(&proved.person) {
        return Err(Refusal::new(
            crate::words::POWER_ENDED,
            "the requester is no longer standing in the vault",
        ));
    }
    if let Credential::Key { key, .. } = proved.kind
        && read.folded.people.person_of_key(&key) != Some(proved.person)
    {
        return Err(Refusal::new(
            crate::words::POWER_ENDED,
            "the requester's key is no longer bound",
        ));
    }
    let holder = Holder::person(proved.person);
    if f.for_whom.is_some_and(|who| who != holder) {
        return Err(changed("the held act must act for the requester alone"));
    }
    if *place != held.place || *place != ask.act.place {
        return Err(changed("the held act's effective place changed"));
    }
    let is_setting_pin = opening::decode_canonical_act_input(&f.input)
        .ok()
        .is_some_and(|inp| judge::setting_pin_target(&verb.name, &inp.args).is_some());
    let expected_reach = if is_setting_pin {
        Reach::Vault
    } else {
        normalize_reach(Reach::At(*place))
    };
    if expected_reach != meta.reach {
        return Err(changed(
            "the held act's reach no longer matches its approved ask",
        ));
    }
    let power_ok = verb.power == meta.power
        || read
            .folded
            .act_power_descriptor(&read.tables, &verb.name)
            .is_some_and(|d| *d.branch_power() == meta.power);
    if !power_ok {
        return Err(changed("the verb's required power changed while held"));
    }
    if let Some(expected_owner) = &meta.owner
        && f.row.owner != *expected_owner
    {
        return Err(changed("the target verb owner changed while held"));
    }
    if let Some(expected_digest) = meta.decl_digest
        && opening::decl_digest(read, &f.row) != expected_digest
    {
        return Err(changed(
            "the target verb declaration or pack pin changed while held",
        ));
    }
    for (bound_key, bound_ver) in &meta.bound_selection {
        if read.snapshot.get(bound_key).map(|r| r.version()) != Some(*bound_ver) {
            return Err(changed(
                "a row bound to the power selection changed while held",
            ));
        }
    }
    let effect = judge::effect_of(f.call, &verb.name, &f.input, place);
    if effect != held.effect || effect != ask.act.effect {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the frozen input no longer matches the asked effect",
        ));
    }
    let Some((_, slot, joined)) = hands::opening::local_slot(&read.snapshot, ask, held) else {
        return Err(changed(
            "the local reservation no longer matches this held act",
        ));
    };
    // No stale always-to-once fallback: ApproveOnce MUST have approval == Some((_, None)).
    let Some((_, None)) = joined.approval else {
        return Err(changed(
            "the reservation does not hold an ApproveOnce approval",
        ));
    };
    if !slot.attached {
        return Err(changed("ApproveOnce requires an attached target act"));
    }
    let Some(settlement) = &ask.settlement else {
        return Err(changed("the ask has no settlement"));
    };
    if settlement.reply != Reply::ApproveOnce || settlement.by.is_empty() {
        return Err(changed("the ask did not settle with ApproveOnce"));
    }
    if read.folded.rooted {
        let verified_batch = if verb.name == core_pack::verbs::ACCEPT_NON_WIDENING_UPGRADES {
            Some(
                crate::call::pack_batch_once::read_verified_for_held(&read.snapshot, held, ask)
                    .ok_or_else(|| changed("missing verified batch upgrade approval record"))?,
            )
        } else {
            None
        };
        let target_digest = core_gate_bodies::core_body::opening::once_target_digest_with(
            read,
            &read.snapshot,
            &verb.name,
            held.place,
            &held.input,
            verified_batch.as_ref(),
        )?;
        let once_ok = read.folded.once_yes.for_ask(&ask.id).is_some_and(|entry| {
            entry.spent_by.is_none()
                && !read.folded.has_batch_pack_once_spent(&entry.act)
                && !entry.yes.program
                && (!meta.requires_owner() || (entry.approver_is_owner && entry.approver_step_up))
                && settlement.by.contains(&entry.approver)
                && entry.yes.held_act == held.id.0
                && entry.yes.effect == held.effect
                && entry.yes.requester == proved.person
                && entry.yes.verb == verb.name
                && entry.yes.power == meta.power
                && entry.yes.opening_key == meta.legacy_key
                && entry.yes.reach == meta.reach
                && entry.yes.target_digest == target_digest
        });
        if !once_ok {
            return Err(changed(
                "no live unspent signed checkin.once_yes authorizes this held write",
            ));
        }
    }
    let chain = judge::parent_chain_of(read, place)?;
    let role_table = judge::role_table_in_force(read, &chain)?;
    // Authority drift check: every answering authorizer must STILL stand and hold authority!
    for &auth in &settlement.by {
        if !read.folded.people.is_in(&auth) {
            return Err(changed("the approving holder is no longer in the vault"));
        }
        if meta.requires_owner() {
            if !is_owner(auth, &read.folded.grant, &read.folded.people) {
                return Err(changed(
                    "the approving Owner no longer holds live Owner standing",
                ));
            }
        } else {
            let holds = judge::ordinary_answer_power_live(
                read,
                auth,
                &meta.power,
                &meta.reach,
                &chain,
                false,
            )
            .is_some();
            if !holds {
                return Err(changed(
                    "the approving holder no longer holds the missing power at this reach",
                ));
            }
        }
    }
    // Check spendability on current snapshot (never consumes on preview; commit joins the batch).
    let here = core_checkin::Here {
        machine: read.machine,
        copy: read.copy.storage,
        now: read.times.recording,
    };
    core_checkin::spend(&read.snapshot, held.ask, held.id.0, held.effect, &here)?;
    Ok((holder, chain, role_table, settlement.by.clone()))
}

/// Checks that an `ApproveAlways` resume for a direct power hold cites the exact `approved_grant`
/// recorded at settlement (no stale always-to-once fallback).
pub(crate) fn verify_direct_always_grant(
    read: &ReadState,
    judged: &Judged,
    approved_grant: Option<GrantId>,
) -> Result<(), Refusal> {
    let Some(grant_id) = approved_grant else {
        return Err(Refusal::new(
            crate::call::words::OWNER_ACCESS_CHANGED,
            "ApproveAlways is missing its recorded GrantId",
        ));
    };
    let cited = judged
        .power
        .allowed
        .under
        .iter()
        .any(|u| u.basis.grant() == Some(grant_id));
    let stands = read
        .folded
        .grant
        .grant(&grant_id)
        .is_some_and(|(_, state)| state == core_grant::GrantState::Standing);
    if !cited || !stands {
        return Err(Refusal::new(
            crate::call::words::OWNER_ACCESS_CHANGED,
            "the Grant issued by ApproveAlways no longer stands at resume",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::tests::{
        at, done, held_of, refused,
        rooted::{Caller, Device, Vault, open_args},
    };
    use crate::call::{flight_of, read_held, resume_held};
    use crate::core_body::part_a::setting as setting_body;
    use crate::core_body::part_b::checkin::{
        ANSWER, AnswerArgs, AnswerWithGrantArgs, OPEN_ASKS, OWN_ASK_STATE, OWN_HELD_ACTS,
        OpenAskSeen, OwnAskSeen, OwnHeldActSeen,
    };
    use crate::core_body::part_b::grant::{GIVE, SHOW, Shown, TAKE_BACK};
    use crate::core_body::part_b::machine::ShowLinkArgs;
    use crate::core_body::part_b::secret::PUT as STORE_SECRET;
    use crate::open::{OpenArgs, Start, StoreAt, vault_place};
    use crate::tick::TickBudget;
    use crate::types::{CallId, HeldId};
    use core_base::fingerprint::Purpose;
    use core_checkin::Whom;
    use core_decls::grant::{GrantKind, roles};
    use core_gate_read::opening::{
        GrantBeneficiary, GrantChangeTarget, OfferedAnswer, OpeningPreview,
    };
    use core_grant::fold::{Give, TakeBack};
    use core_machine::MachineClass;
    use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
    use core_pack_api::{
        ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
        HookOutcome, HookPoint, Pin, VerbDecl, Version,
    };
    use core_people::PersonKind;
    use core_project::Slice;
    use core_project::moves::{NewCard, root_id};
    use core_rows::scope::Axis;
    use core_secret::Keystore;
    use proofs_host::openings::{at as frame_at, plain};
    use serde::de::DeserializeOwned;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tempfile::TempDir;

    const PACK: Name = Name::new("pw_probe");
    const VERB_DO: Name = Name::new("pw_probe.do_work");
    const VERB_GUARDED: Name = Name::new("pw_probe.do_guarded");
    const KIND_ITEM: Name = Name::new("pw_probe.item");
    const EFF_WORK: Name = Name::new("pw_probe.work");
    const EFF_GUARDED: Name = Name::new("pw_probe.guarded");

    fn probe_decl() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![core_rows::store::KindDecl::new(
            KIND_ITEM,
            KIND_ITEM,
            core_rows::store::Shape::Table,
        )];
        d.effects = vec![
            EffectDecl {
                name: EFF_WORK,
                guarded: false,
            },
            EffectDecl {
                name: EFF_GUARDED,
                guarded: true,
            },
        ];
        let write = |verb, effect| {
            VerbDecl::write(
                verb,
                Name::new("pw_probe.tag"),
                Name::new("pw_probe.done"),
                classes::REVERSIBLE_WORK,
                core_pack_api::Undo::Unstated,
                &[effect],
            )
        };
        d.verbs = vec![write(VERB_DO, EFF_WORK), write(VERB_GUARDED, EFF_GUARDED)];
        d
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    struct ItemWritten {
        tag: String,
        actor: Holder,
        place: Place,
    }

    struct ProbeBody {
        pin: Pin,
        runs: Arc<AtomicUsize>,
    }

    impl CompiledBody for ProbeBody {
        fn pin(&self) -> Pin {
            self.pin.clone()
        }

        fn call(
            &self,
            _name: &Name,
            cx: &ActContext,
            _view: &dyn View,
            input: &[u8],
            _core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            self.runs.fetch_add(1, Ordering::SeqCst);
            let frame: ActInput = postcard::from_bytes(input)
                .map_err(|_| Refusal::new(crate::words::INPUT_UNREADABLE, "bad frame"))?;
            let tag: String = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(crate::words::INPUT_UNREADABLE, "bad tag"))?;
            let item = ItemWritten {
                tag: tag.clone(),
                actor: cx.actor,
                place: cx.place,
            };
            let key = RowKey::new(KIND_ITEM, tag.as_bytes().to_vec());
            let batch = Batch::new().put(Draft::of(key, KIND_ITEM, cx.place, &item));
            Ok(Answer {
                output: postcard::to_allocvec(&item).expect("encodes"),
                batch,
                ..Answer::default()
            })
        }

        fn reads_input(&self, _verb: &Name, input: &[u8]) -> bool {
            postcard::from_bytes::<ActInput>(input)
                .ok()
                .and_then(|f| postcard::from_bytes::<String>(&f.args).ok())
                .is_some()
        }

        fn hook(
            &self,
            _hook: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    fn on_disk(dir: &TempDir, runs: &Arc<AtomicUsize>, times: Times) -> OpenArgs {
        let decl = probe_decl();
        let body = ProbeBody {
            pin: decl.pin(),
            runs: runs.clone(),
        };
        OpenArgs {
            store: StoreAt::Folder(dir.path().join("store")),
            keystore: Keystore::open(&dir.path().join("keys")).expect("owner keys"),
            first_person: "Ann".into(),
            times,
            ..open_args(vec![decl], vec![Arc::new(body)])
        }
    }

    fn decode<T: DeserializeOwned>(answer: CallAnswer) -> T {
        postcard::from_bytes(&done(answer).0).expect("decoded answer")
    }

    fn offered(preview: &OpeningPreview, reply: Reply) -> &OfferedAnswer {
        preview
            .choices
            .iter()
            .find(|choice| choice.choice == reply && choice.proof == ProofKind::HolderKey)
            .unwrap_or_else(|| panic!("missing {reply:?} for {:?}", preview.ask))
    }

    fn standing(gate: &Gate, dev: &Device) -> usize {
        gate.folded
            .grant
            .standing_of(&Holder::person(dev.person))
            .len()
    }

    impl Vault {
        fn project_with_rooms(&mut self, name: &str) -> Place {
            let project = self.start_project(NewCard {
                name: name.into(),
                goal: None,
                lead: None,
                board: vec![self.owner],
                members: vec![],
                parents: vec![root_id(self.owner)],
                world: vault_place().world,
                slice: Slice::default(),
            });
            Place {
                project: Axis::One(project.0),
                ..Place::whole_world(vault_place().world)
            }
        }

        fn make_room(&mut self, project: Place, name: &str) -> Place {
            let id = Id::of(Purpose::new("test.power.room"), &[name.as_bytes()]);
            let place = Place {
                facet: Axis::One(id),
                ..project
            };
            done(self.call_at(
                crate::core_body::part_a::scope::MAKE_ROOM,
                frame_at(place, &()),
                place,
            ));
            place
        }

        fn signed(&mut self, call: CallId, args: &impl Serialize, place: Place) -> CallAnswer {
            let t = self.next_time();
            let mut req = Caller::Owner.request(&self.gate, call, ANSWER, plain(args).encode(), t);
            req.place = place;
            self.gate.call(req, t)
        }

        fn preview(&mut self) -> OpeningPreview {
            let asks: Vec<OpenAskSeen> = decode(self.call(OPEN_ASKS, &()));
            assert_eq!(asks.len(), 1);
            let ask = asks.into_iter().next().unwrap();
            let preview = ask.opening.expect("missing-power preview");
            assert_eq!(preview.ask, ask.ask);
            assert_eq!(preview.risky, ask.risky);
            assert_eq!(preview.requester, ask.asker);
            assert_eq!(preview.grant_terms.power, ask.verb);
            preview
        }

        fn ask_for(&self, preview: &OpeningPreview) -> AskRow {
            core_checkin::read_ask(&self.gate.store.snapshot(), preview.ask)
                .expect("stored ask")
                .0
        }

        fn answer_preview(&mut self, preview: &OpeningPreview, reply: Reply) -> CallAnswer {
            let args = AnswerArgs {
                ask: preview.ask,
                reply,
                proof: ProofKind::HolderKey,
                effect: self.ask_for(preview).act.effect,
            };
            self.signed(offered(preview, reply).call_id, &args, vault_place())
        }

        fn work_grant(&mut self, dev: &Device) -> core_grant::Grant {
            let shown: Shown = decode(self.call(SHOW, &()));
            let mut grants = shown.grants.into_iter().filter(|(g, s)| {
                *s == core_grant::GrantState::Standing
                    && g.holder == Holder::person(dev.person)
                    && g.powers.contains(&VERB_DO)
            });
            let (g, _) = grants.next().expect("standing work grant");
            assert!(grants.next().is_none());
            assert_eq!(g.powers, BTreeSet::from([VERB_DO]));
            g
        }

        fn work(&mut self, dev: &Device, tag: &str, place: Place) -> CallAnswer {
            self.call_as(dev, VERB_DO, plain(&tag), place, None)
        }

        fn hold_direct(
            &mut self,
            dev: &Device,
            tag: &str,
            verb: Name,
            place: Place,
            cause: RiskCause,
            reason: Option<&str>,
        ) -> CallAnswer {
            let t = self.next_time();
            let read = self.gate.read_state(t);
            let req = dev.request(
                self,
                CallId::of(&[tag.as_bytes()]),
                verb,
                plain(&tag),
                place,
                t,
            );
            let flight = flight_of(
                &self.gate,
                &read,
                req,
                Origin::Host,
                judge::FirstProof::default(),
                t,
            )
            .expect("proved flight");
            let hold = PowerHold {
                requester: dev.person,
                power: flight.row.entry.decl.power.clone(),
                cause,
                legacy_key: None,
                effective_place: place,
                reach: normalize_reach(Reach::At(place)),
                reaches: flight.row.entry.decl.effects.iter().cloned().collect(),
                reason: reason.map(str::to_owned),
                source: OpeningSource::Direct,
                program_meta: None,
                attached: true,
                independent_wait: false,
                wrap_opening_outcome: false,
                under: Vec::new(),
                seq: read.snapshot.seq(),
                plan_and_ladder: None,
                caller_view: None,
                callee_view: None,
                bound_selection: Vec::new(),
            };
            hold_for_power(&mut self.gate, &read, &flight, &hold, t)
        }

        fn held_work(&mut self, dev: &Device, tag: &str) -> HeldId {
            held_of(self.hold_direct(
                dev,
                tag,
                VERB_DO,
                vault_place(),
                RiskCause::RiskyPower,
                None,
            ))
            .0
        }

        fn resume(&mut self, held: HeldId) -> CallAnswer {
            let t = self.next_time();
            resume_held(&mut self.gate, held, t)
        }

        fn item(&self, tag: &str) -> Option<ItemWritten> {
            self.gate
                .store
                .snapshot()
                .get(&RowKey::new(KIND_ITEM, tag.as_bytes().to_vec()))
                .and_then(|r| r.read())
        }

        fn pair_second_machine(&mut self) -> Gate {
            use crate::core_body::part_b::machine::{ResidenceArgs, SET_RESIDENCE};
            let mut peer = Gate::open(OpenArgs {
                start: Start::Joining,
                first_person: "Peer".into(),
                times: at(2_000),
                ..open_args(vec![], vec![])
            })
            .expect("peer opens");
            let link = ShowLinkArgs {
                reach: Reach::Vault,
                answer: Some(LinkAnswer {
                    owner: self.owner,
                    class: MachineClass::Yours,
                }),
                temporary: None,
            };
            let offer: ChallengeBoundPin = decode(self.call(Name::new("machine.show_link"), &link));
            let answer = peer
                .answer_pairing(&offer, self.next_time())
                .expect("pairing answer");
            done(self.call(Name::new("machine.redeem"), &answer));
            done(self.call(
                SET_RESIDENCE,
                &ResidenceArgs {
                    machine: core_machine::MachineId(peer.machine()),
                    level: core_machine::ResidenceLevel::FullCopy,
                },
            ));
            let t = self.next_time();
            assert!(crate::receive::exchange_until_quiet(&mut self.gate, &mut peer, t, 8).quiet);
            peer
        }
    }

    #[test]
    fn hold_for_power_once_always_deny_scopes_drift_restart_guards_and_off_machine() {
        let dir = TempDir::new().expect("tempdir");
        let runs = Arc::new(AtomicUsize::new(0));
        let mut vault = Vault::installed(on_disk(&dir, &runs, at(1_000)));
        let agent = vault.device(PersonKind::Agent, "FreshAgent");
        vault.name_agent(agent.person);
        let holder = Holder::person(agent.person);
        vault.grant(holder, &[core_decls::grant::powers::READ]);
        assert_eq!(
            refused(vault.work(&agent, "nope", vault_place())).0.word,
            core_grant::words::MISSING_POWER
        );

        let secret = vault.hold_direct(
            &agent,
            "secret-payload",
            STORE_SECRET,
            vault_place(),
            RiskCause::RiskyPower,
            None,
        );
        assert_eq!(refused(secret).0.word, crate::call::words::VALUE_NEVER_HELD);

        let (once, _) = held_of(vault.hold_direct(
            &agent,
            "once-tag",
            VERB_DO,
            vault_place(),
            RiskCause::RiskyPower,
            Some("please let this through once"),
        ));
        assert!(vault.item("once-tag").is_none());
        vault.gate.keystore.save().expect("save keys");
        let next = vault.next_time();
        let owner = vault.owner;
        drop(vault);
        let mut vault = Vault::open(on_disk(&dir, &runs, next));
        assert_eq!(vault.owner, owner);
        let held: Vec<OwnHeldActSeen> =
            decode(vault.call_as(&agent, OWN_HELD_ACTS, plain(&()), vault_place(), None));
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].verb, VERB_DO);
        let preview = vault.preview();
        assert!(preview.risky);
        assert_eq!(preview.grant_terms.power, Some(VERB_DO));
        assert_eq!(preview.requester, agent.person);
        let choice = offered(&preview, Reply::ApproveOnce);
        assert!(!choice.consequence.is_empty());
        let stale = AnswerArgs {
            ask: preview.ask,
            reply: Reply::ApproveOnce,
            proof: ProofKind::HolderKey,
            effect: Id::of(Purpose::new("test.wrong"), &[b"wrong"]),
        };
        refused(vault.signed(choice.call_id, &stale, vault_place()));
        done(vault.answer_preview(&preview, Reply::ApproveOnce));
        assert_eq!(
            refused(vault.answer_preview(&preview, Reply::Deny)).0.word,
            core_checkin::words::ALREADY_SETTLED
        );
        vault.tick();
        assert_eq!(vault.item("once-tag").unwrap().actor, holder);
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        refused(vault.resume(once));
        assert_eq!(
            refused(vault.work(&agent, "after-once", vault_place()))
                .0
                .word,
            core_grant::words::MISSING_POWER
        );
        assert_eq!(runs.load(Ordering::SeqCst), 1);

        project_scope(&mut vault, &agent);
        revoke_and_deny(&mut vault, &agent);
        check_independent_guards(&mut vault, &agent);
        revoke_authorizer(&mut vault, &agent);
        off_machine(&mut vault, &agent, &runs);
    }

    fn project_scope(vault: &mut Vault, agent: &Device) {
        let project = vault.project_with_rooms("orchard");
        let room_a = vault.make_room(project, "room-a");
        let room_b = vault.make_room(project, "room-b");
        let other = vault.project_with_rooms("meadow");
        done(vault.call(
            GIVE,
            &Give::new(
                Holder::person(agent.person),
                Some(roles::MEMBER),
                BTreeSet::new(),
                Reach::At(project),
                GrantKind::Ordinary,
            ),
        ));

        let (id, _) = held_of(vault.hold_direct(
            agent,
            "proj-room-a",
            VERB_DO,
            room_a,
            RiskCause::RiskyPower,
            Some("need in room-a"),
        ));
        let preview = vault.preview();
        let ask = vault.ask_for(&preview);
        assert_eq!(HeldId(ask.act.held_act), id);
        let (held, _) = read_held(&vault.gate.store.snapshot(), &id).unwrap();
        let read = vault.read_state();
        let (binding, _) =
            hands::opening::binding_with_slot(&read, vault.owner, &ask, &held).unwrap();
        let reply = Reply::ApproveAlways;
        let proof = ProofKind::HolderKey;
        let args = |target| AnswerWithGrantArgs {
            ask: ask.id,
            reply,
            proof,
            effect: ask.act.effect,
            grant_target: Some(target),
        };
        for target in [
            GrantChangeTarget::person(agent.person, Reach::At(other)),
            GrantChangeTarget::role(roles::ADMIN, Reach::At(project)),
        ] {
            let name = binding.call_name_for(reply, proof, Some(&target));
            refused(vault.signed(CallId::of(&[name.as_bytes()]), &args(target), room_a));
            assert!(vault.item("proj-room-a").is_none());
        }
        let target = GrantChangeTarget::role(roles::MEMBER, Reach::At(project));
        let preview = binding
            .preview_with(Some(VERB_DO), true, Some(&target))
            .expect("role and project");
        assert_eq!(preview.grant_terms.reach, Reach::At(project));
        assert_eq!(
            preview.grant_terms.beneficiary,
            Some(GrantBeneficiary::Role(roles::MEMBER))
        );
        done(vault.signed(offered(&preview, reply).call_id, &args(target), room_a));
        vault.tick();
        assert_eq!(vault.item("proj-room-a").unwrap().place, room_a);
        done(vault.work(agent, "proj-room-b", room_b));
        assert_eq!(vault.item("proj-room-b").unwrap().place, room_b);
        refused(vault.work(agent, "meadow-nope", other));
        assert!(vault.item("meadow-nope").is_none());

        let grant = vault.work_grant(agent);
        assert_eq!(grant.reach, Reach::At(project));
        done(vault.call(TAKE_BACK, &TakeBack { grant: grant.id }));
        refused(vault.work(agent, "room-b-after", room_b));
        assert!(vault.item("room-b-after").is_none());
    }

    fn revoke_and_deny(vault: &mut Vault, agent: &Device) {
        // Approval for a durable grant cannot turn into single-use authority after revocation.
        let id = vault.held_work(agent, "stale-always");
        let preview = vault.preview();
        done(vault.answer_preview(&preview, Reply::ApproveAlways));
        let grant = vault.work_grant(agent).id;
        done(vault.call(TAKE_BACK, &TakeBack { grant }));
        refused(vault.resume(id));
        assert!(vault.item("stale-always").is_none());

        vault.held_work(agent, "denied-tag");
        let preview = vault.preview();
        done(vault.answer_preview(&preview, Reply::Deny));
        let t = vault.next_time();
        vault.gate.tick(t, TickBudget::default());
        assert!(vault.item("denied-tag").is_none());
        let state: OwnAskSeen = decode(vault.call_as(
            agent,
            OWN_ASK_STATE,
            plain(&preview.ask),
            vault_place(),
            None,
        ));
        assert!(matches!(state, OwnAskSeen::Ended { .. }), "{state:?}");
        let again = vault.hold_direct(
            agent,
            "denied-reask",
            VERB_DO,
            vault_place(),
            RiskCause::RiskyPower,
            None,
        );
        assert_eq!(refused(again).0.word, req_words::OPENING_ASKED_TOO_SOON);
    }

    fn check_independent_guards(vault: &mut Vault, agent: &Device) {
        done(vault.call(
            setting_body::SET,
            &core_decls::setting::SlotValue {
                key: core_checkin::keys::OPENING_REASK_MS,
                place: core_setting::SettingPlace::Vault,
                value: Value::Int(0),
            },
        ));
        let helper = vault.device(PersonKind::Human, "GuardedHelper");
        vault.grant(Holder::person(helper.person), &[VERB_GUARDED]);
        for (person, mode) in [
            (helper.person, Mode::NeverAsk),
            (agent.person, Mode::AlwaysAsk),
        ] {
            vault.set_mode(classes::REVERSIBLE_WORK, Whom::Person(person), mode);
        }
        let (id, _) = held_of(vault.hold_direct(
            agent,
            "guarded-nope",
            VERB_GUARDED,
            vault_place(),
            RiskCause::RiskyPower,
            None,
        ));
        let preview = vault.preview();
        done(vault.answer_preview(&preview, Reply::ApproveOnce));
        assert_eq!(
            refused(vault.resume(id)).0.word,
            core_checkin::words::OTHER_ACT,
            "a missing-power approval cannot settle the guarded effect"
        );
        assert!(vault.item("guarded-nope").is_none());
    }

    fn revoke_authorizer(vault: &mut Vault, agent: &Device) {
        let bob = vault.device(PersonKind::Human, "HolderBob");
        let grant = vault.issue_grant(Give::new(
            Holder::person(bob.person),
            Some(roles::MEMBER),
            [VERB_DO, ANSWER, OPEN_ASKS].into(),
            Reach::Vault,
            GrantKind::Ordinary,
        ));
        let (id, _) = held_of(vault.hold_direct(
            agent,
            "drift-nope",
            VERB_DO,
            vault_place(),
            RiskCause::MissingPower,
            None,
        ));
        let asks: Vec<OpenAskSeen> =
            decode(vault.call_as(&bob, OPEN_ASKS, plain(&()), vault_place(), None));
        assert_eq!(asks.len(), 1);
        assert!(!asks[0].risky);
        let preview = asks[0].opening.as_ref().expect("holder preview");
        assert!(
            preview
                .choices
                .iter()
                .all(|c| c.choice != Reply::ApproveAlways),
            "Bob lacks grant.give"
        );
        let once = offered(preview, Reply::ApproveOnce);
        let args = AnswerArgs {
            ask: preview.ask,
            reply: Reply::ApproveOnce,
            proof: ProofKind::HolderKey,
            effect: vault.ask_for(preview).act.effect,
        };
        done(vault.call_as(
            &bob,
            ANSWER,
            plain(&args),
            vault_place(),
            Some(once.call_id),
        ));
        done(vault.call(TAKE_BACK, &TakeBack { grant }));
        assert_eq!(
            refused(vault.resume(id)).0.word,
            crate::call::words::OWNER_ACCESS_CHANGED
        );
        assert!(vault.item("drift-nope").is_none());
    }

    fn off_machine(vault: &mut Vault, agent: &Device, runs: &AtomicUsize) {
        let mut peer = vault.pair_second_machine();
        let before = runs.load(Ordering::SeqCst);
        let grants = standing(&vault.gate, agent);
        let id = vault.held_work(agent, "multi-once");
        let preview = vault.preview();
        assert_eq!(preview.choices[0].choice, Reply::ApproveOnce);
        for expected in [Reply::ApproveOnce, Reply::ApproveAlways, Reply::Deny] {
            assert!(
                preview.choices.iter().any(|c| c.choice == expected),
                "{expected:?}"
            );
        }
        done(vault.answer_preview(&preview, Reply::ApproveOnce));
        assert!(vault.gate.folded.once_yes.for_ask(&preview.ask).is_some());
        vault.tick();
        let item = vault.item("multi-once").expect("single use");
        assert_eq!(item.actor, Holder::person(agent.person));
        assert_eq!(standing(&vault.gate, agent), grants);
        refused(vault.resume(id));
        assert_eq!(
            refused(vault.work(agent, "multi-once-2", vault_place()))
                .0
                .word,
            core_grant::words::MISSING_POWER
        );
        assert_eq!(runs.load(Ordering::SeqCst), before + 1);
        let t = vault.next_time();
        assert!(crate::receive::exchange_until_quiet(&mut vault.gate, &mut peer, t, 8).quiet);
        assert!(peer.folded.once_yes.for_ask(&preview.ask).is_some());
        let peer_item = peer
            .store
            .snapshot()
            .get(&RowKey::new(KIND_ITEM, b"multi-once".to_vec()))
            .and_then(|row| row.read());
        assert_eq!(peer_item, Some(item));
        assert_eq!(standing(&peer, agent), grants);
    }
}

//! Unified missing-power held-act entry (`held::hold_for_power`), single target-to-power
//! adapter, and single-use `Once` Grant basis revalidation at resume and commit.
//!
//! Both explicit `checkin.request_opening` calls and the direct-call row (`the-shipped-power-runs-or-asks`)
//! park the exact target as an ordinary [`HeldAct`] and one ordinary [`AskRow`] (with typed
//! [`PowerAsk`] and [`RiskCause`], never a held wrapper or private reach tag). Proposing requires
//! **no** grant of the missing power and authorizes no read or effect.

use super::{
    CalleeSight, FrozenActor, FrozenOrigin, HeldAct, ProgramOpeningMeta, callee_of, held_key,
};
use crate::Gate;
use crate::call::{Flight, Stage, hands, opening, refuse, session};
use crate::core_body::part_b::opening_request::words as req_words;
use crate::judge::{self, Judged, Power, ProvedActor, definition_proposal};
use crate::kinds::KIND_HELD;
use crate::life::{ActMove, ActState, GATE_LIFE};
use crate::types::{CallAnswer, CommitPlan, HeldId, Origin, ReadState, ReceiptEnd, Times};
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
use core_grant::{Allowed, Basis, Under, Verdict};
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
    pub(crate) program_meta: Option<ProgramOpeningMeta>,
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
            program_meta,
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
        program_meta,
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
            let role_table = judge::role_table_in_force(read, &chain)?;
            let mut holders: Vec<PersonId> = core_checkin::holders_of_power(
                &read.folded.grant,
                power,
                reach,
                &role_table,
                &read.folded.people,
                &chain,
                read.times.authority,
            )
            .into_iter()
            .filter(|p| !never.contains(&p.0) && !owners.contains(p))
            .filter(|p| {
                // Only live holders holding the missing power non-proposally may authorize.
                matches!(
                    core_grant::judge(
                        &Holder::person(*p),
                        power,
                        reach,
                        &read.folded.grant,
                        &role_table,
                        &read.folded.people,
                        &chain,
                        read.times.authority,
                    ),
                    Verdict::Yes(a) if a.under.iter().all(|u| match u.basis {
                        Basis::Grant(id) => read.folded.grant.grant(&id).is_none_or(|(g, _)| !g.kind.is_proposal()),
                        _ => true,
                    })
                )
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
    let active_cut = crate::call::run_cut::cut_for(read, f).ok().flatten();
    let outer_read = match &f.origin {
        Origin::Nested { read: above, .. } => above
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    *v,
                    read.snapshot
                        .get(k)
                        .map_or(hold.effective_place, |r| r.place),
                )
            })
            .collect(),
        _ => Vec::new(),
    };
    let open_ctx = crate::commit::run_measure::CallContext {
        request_digest: f.request,
        output_digest: None,
        is_read: !f.row.entry.decl.is_write(),
        is_plain_read: false,
        is_money_hold: false,
        is_wait_call: true,
        has_prior_stage: true,
        producer: None,
        agent_id: active_cut.as_ref().map(|a| a.record.agent).or_else(|| {
            crate::call::run_cut::agent_run_of(read, f, active_cut.as_ref()).map(|r| r.agent)
        }),
        work_of_try: f
            .work_of_try()
            .or_else(|| active_cut.as_ref().map(|a| core_run::WorkId(a.record.work))),
        served: Vec::new(),
        inner_read: Vec::new(),
        outer_read,
        run_facts: Vec::new(),
        held_id: Some(row.id),
        ask_id: Some(row.ask),
        outcome_of_call: None,
    };
    match crate::commit::commit_measured_at(
        gate,
        plan,
        times,
        Some(f.request),
        crate::call::made_with::kept(&read.snapshot, f).into(),
        open_ctx,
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
    Ok(Some(Power::single_use_once(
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
            &ask.asker,
            Some(core_machine::MachineId(read.machine)),
        ),
        held.ask.0,
    )))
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
    if normalize_reach(Reach::At(*place)) != meta.reach {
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
            let verdict = core_grant::judge(
                &Holder::person(auth),
                &meta.power,
                &meta.reach,
                &read.folded.grant,
                &role_table,
                &read.folded.people,
                &chain,
                read.times.authority,
            );
            let holds = matches!(
                verdict,
                Verdict::Yes(a) if a.under.iter().all(|u| match u.basis {
                    Basis::Grant(id) => read.folded.grant.grant(&id).is_none_or(|(g, _)| !g.kind.is_proposal()),
                    _ => true,
                })
            );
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

/// Helper for tests and direct-call integration: checks if `held` is currently held under a
/// missing-power hold.
#[allow(dead_code)]
pub(crate) fn held_power_of(view: &dyn View, id: &HeldId) -> Option<Name> {
    let (held, _) = super::read_held(view, id)?;
    let (ask, _) = core_checkin::read_ask(view, held.ask).ok()?;
    resolve_power_hold(&held, &ask).map(|m| m.power)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::invitee::accept_on_own_proof;
    use crate::call::{Flight, FromOuter, HandedValue, read_held, resume_held};
    use crate::core_body::part_a::project as project_body;
    use crate::core_body::part_a::setting as setting_body;
    use crate::core_body::part_b::checkin::{
        ANSWER, AnswerArgs, AnswerWithGrantArgs, ModeChange, OPEN_ASKS, OWN_ASK_STATE,
        OWN_HELD_ACTS, OpenAskSeen, OwnAskSeen, OwnHeldActSeen, WRITE_MODE_ROW,
    };
    use crate::core_body::part_b::grant::{GIVE, SHOW, Shown, TAKE_BACK};
    use crate::core_body::part_b::machine::ShowLinkArgs;
    use crate::core_body::part_b::people::{InviteArgs, Invited};
    use crate::core_body::part_b::secret::PUT as STORE_SECRET;
    use crate::open::{OpenArgs, Start, StoreAt, vault_place};
    use crate::tick::TickBudget;
    use crate::types::{CallId, CallReq, Ports};
    use core_base::fingerprint::Purpose;
    use core_checkin::{Author, Mode, ModeRow, Subject, Whom, mode_row_id};
    use core_decls::grant::{GrantKind, roles};
    use core_gate_read::opening::{GrantBeneficiary, GrantChangeTarget};
    use core_grant::fold::{Give, TakeBack};
    use core_machine::MachineClass;
    use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
    use core_pack_api::{
        ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
        HookOutcome, HookPoint, Pin, VerbDecl, Version,
    };
    use core_people::proof::PURPOSE_CALLER_PROOF;
    use core_people::{PersonKind, Presented};
    use core_project::moves::{NewCard, birth_of, root_id};
    use core_project::revision::SignedRevision;
    use core_project::{CardId, Slice};
    use core_rows::scope::{Axis, Moment};
    use core_secret::{KeyHandle, Keystore};
    use std::path::PathBuf;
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
        d.verbs = vec![
            VerbDecl::write(
                VERB_DO,
                Name::new("pw_probe.tag"),
                Name::new("pw_probe.done"),
                classes::REVERSIBLE_WORK,
                core_pack_api::Undo::Unstated,
                &[EFF_WORK],
            ),
            VerbDecl::write(
                VERB_GUARDED,
                Name::new("pw_probe.tag"),
                Name::new("pw_probe.done"),
                classes::REVERSIBLE_WORK,
                core_pack_api::Undo::Unstated,
                &[EFF_GUARDED],
            ),
        ];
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

    struct Dev {
        id: PersonId,
        keys: Keystore,
        handle: KeyHandle,
    }

    impl Dev {
        fn present(&self, gate: &Gate, call: CallId, t: Times) -> Presented {
            let msg = gate.challenge_for(call, t).message();
            let sig = self
                .keys
                .sign(&self.handle, PURPOSE_CALLER_PROOF, &msg)
                .expect("sign");
            Presented::Key {
                key: self.keys.public(&self.handle).expect("pub"),
                signature: sig,
            }
        }
    }

    struct Bench {
        _dir: TempDir,
        store_dir: PathBuf,
        keys_dir: PathBuf,
        gate: Gate,
        owner: PersonId,
        clock: u64,
        runs: Arc<AtomicUsize>,
    }

    fn frame_of<T: Serialize>(args: &T) -> Vec<u8> {
        ActInput {
            args: postcard::to_allocvec(args).expect("args encode"),
            ..ActInput::default()
        }
        .encode()
    }

    impl Bench {
        fn open() -> Self {
            let dir = TempDir::new().expect("tempdir");
            let store_dir = dir.path().join("store");
            let keys_dir = dir.path().join("keys");
            let runs = Arc::new(AtomicUsize::new(0));
            let decl = probe_decl();
            let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(ProbeBody {
                pin: decl.pin(),
                runs: runs.clone(),
            });
            let ks = Keystore::open(&keys_dir).expect("keystore");
            let t0 = Times {
                recording: Moment(1_000),
                authority: Moment(1_000),
            };
            let gate = Gate::open(OpenArgs {
                store: StoreAt::Folder(store_dir.clone()),
                keystore: ks,
                compiled: vec![decl.clone()],
                bodies: vec![body],
                ports: Ports::default(),
                start: Start::OwnersKey,
                first_person: "Ann".into(),
                times: t0,
            })
            .expect("gate opens");
            let owner = gate.first_person().expect("first owner");
            let mut bench = Self {
                _dir: dir,
                store_dir,
                keys_dir,
                gate,
                owner,
                clock: 1_000,
                runs,
            };
            let install_frame = ActInput {
                args: decl.encode(),
                ..ActInput::default()
            }
            .encode();
            bench.owner_call_done(
                "install",
                Name::new("pack.install"),
                install_frame,
                vault_place(),
            );
            let rep = bench.tick();
            assert!(rep.refused.is_empty(), "install tick: {:?}", rep.refused);
            bench
        }

        fn reopen(mut self) -> Self {
            self.gate.keystore.save().expect("save ks");
            let t = self.next_time();
            let Self {
                _dir,
                store_dir,
                keys_dir,
                gate,
                owner,
                clock,
                runs,
            } = self;
            drop(gate);
            let decl = probe_decl();
            let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(ProbeBody {
                pin: decl.pin(),
                runs: runs.clone(),
            });
            let ks = Keystore::open(&keys_dir).expect("reopen ks");
            let gate = Gate::open(OpenArgs {
                store: StoreAt::Folder(store_dir.clone()),
                keystore: ks,
                compiled: vec![decl],
                bodies: vec![body],
                ports: Ports::default(),
                start: Start::OwnersKey,
                first_person: "Ann".into(),
                times: t,
            })
            .expect("gate reopens");
            Self {
                _dir,
                store_dir,
                keys_dir,
                gate,
                owner,
                clock,
                runs,
            }
        }

        fn next_time(&mut self) -> Times {
            self.clock += 100;
            Times {
                recording: Moment(self.clock),
                authority: Moment(self.clock),
            }
        }

        fn tick(&mut self) -> crate::tick::TickReport {
            let t = self.next_time();
            self.gate.tick(t, TickBudget::default())
        }

        fn owner_call_with_id(
            &mut self,
            call: CallId,
            verb: Name,
            input: Vec<u8>,
            place: Place,
        ) -> CallAnswer {
            let t = self.next_time();
            let presented = self.gate.present_signing_key(call, t).expect("owner key");
            self.gate.call(
                CallReq {
                    call,
                    verb,
                    input,
                    presented,
                    for_whom: None,
                    place,
                },
                t,
            )
        }

        fn owner_call_done(
            &mut self,
            label: &str,
            verb: Name,
            input: Vec<u8>,
            place: Place,
        ) -> Vec<u8> {
            let call = CallId::of(&[label.as_bytes(), &self.clock.to_le_bytes()]);
            match self.owner_call_with_id(call, verb, input, place) {
                CallAnswer::Done { output, .. } => output,
                other => panic!("{label}: expected Done, got {other:?}"),
            }
        }

        fn dev_call(
            &mut self,
            dev: &Dev,
            call: CallId,
            verb: Name,
            input: Vec<u8>,
            place: Place,
        ) -> CallAnswer {
            let t = self.next_time();
            for _ in 0..8 {
                let presented = dev.present(&self.gate, call, t);
                let answer = self.gate.call(
                    CallReq {
                        call,
                        verb: verb.clone(),
                        input: input.clone(),
                        presented: presented.clone(),
                        for_whom: None,
                        place,
                    },
                    t,
                );
                let CallAnswer::Refused { ref refusal, .. } = answer else {
                    return answer;
                };
                if refusal.word != crate::words::SIGN_THIS_FIRST {
                    return answer;
                }
                let frames = self.gate.acts_to_sign(call, &presented, t);
                let signed = frames
                    .into_iter()
                    .map(|frame| {
                        core_vault::SignedAct::sign(frame, &dev.keys, &dev.handle).unwrap()
                    })
                    .collect();
                self.gate.hand_signed_acts(call, signed);
            }
            panic!("device signing exceeded round limit")
        }

        fn invite(&mut self, label: &str, kind: PersonKind) -> Dev {
            let out = self.owner_call_done(
                &format!("invite-{label}"),
                crate::core_body::part_b::people::INVITE,
                frame_of(&InviteArgs {
                    kind,
                    label: label.into(),
                    lasts: 86_400_000,
                    by_link: true,
                    asks_account: false,
                }),
                vault_place(),
            );
            let handed: HandedValue = postcard::from_bytes(&out).expect("handed");
            let invited: Invited = postcard::from_bytes(&handed.answer).expect("invited");
            let mut keys = Keystore::in_memory();
            let handle = keys.generate();
            let t = self.next_time();
            let ans = accept_on_own_proof(
                &mut self.gate,
                &keys,
                &handle,
                invited.invitation,
                handed.value.as_slice().try_into().expect("32 bytes"),
                label,
                vault_place(),
                t,
            )
            .expect("accept");
            assert!(matches!(ans, CallAnswer::Done { .. }), "{ans:?}");
            Dev {
                id: invited.person,
                keys,
                handle,
            }
        }

        fn start_project(&mut self, name: &str) -> Place {
            let card = NewCard {
                name: name.into(),
                goal: None,
                lead: None,
                board: vec![self.owner],
                members: Vec::new(),
                parents: vec![root_id(self.owner)],
                world: vault_place().world,
                slice: Slice::default(),
            };
            let raw = self.owner_call_done(
                &format!("propose-{name}"),
                project_body::PROPOSE,
                frame_of(&project_body::CardProposal {
                    card,
                    shown_to: self.owner,
                }),
                vault_place(),
            );
            let card_id: CardId = postcard::from_bytes(&raw).expect("card id");
            let stored = core_project::moves::card(&self.gate.store.snapshot(), card_id)
                .expect("card stored");
            let key = self.gate.signing_key.expect("owner key");
            let birth =
                SignedRevision::sign(birth_of(&stored), self.owner, &self.gate.keystore, &key)
                    .expect("signed birth");
            let started_raw = self.owner_call_done(
                &format!("start-{name}"),
                project_body::START,
                frame_of(&project_body::StartInput {
                    card: card_id,
                    signed: Some(birth),
                }),
                vault_place(),
            );
            let started: project_body::Started =
                postcard::from_bytes(&started_raw).expect("started");
            Place {
                project: Axis::One(started.project.0),
                ..Place::whole_world(vault_place().world)
            }
        }

        fn make_room(&mut self, project: Place, name: &str) -> Place {
            let facet_id = Id::of(Purpose::new("test.power.room"), &[name.as_bytes()]);
            let room_place = Place {
                facet: Axis::One(facet_id),
                ..project
            };
            let room_frame = ActInput {
                place: Some(room_place),
                args: postcard::to_allocvec(&()).expect("encodes"),
                ..ActInput::default()
            }
            .encode();
            let _ = self.owner_call_done(
                &format!("room-{name}"),
                crate::core_body::part_a::scope::MAKE_ROOM,
                room_frame,
                room_place,
            );
            room_place
        }

        fn open_asks(&mut self) -> Vec<OpenAskSeen> {
            let raw = self.owner_call_done("asks", OPEN_ASKS, frame_of(&()), vault_place());
            postcard::from_bytes(&raw).expect("open asks")
        }

        fn give_role(&mut self, who: PersonId, role: Name, reach: Reach) -> GrantId {
            let give = Give::new(
                Holder::person(who),
                Some(role),
                BTreeSet::new(),
                reach,
                GrantKind::Ordinary,
            );
            let call = CallId::of(&[b"give-role", &self.clock.to_le_bytes()]);
            let ans = self.owner_call_with_id(call, GIVE, frame_of(&give), vault_place());
            let CallAnswer::Done { receipt, .. } = ans else {
                panic!("give role failed: {ans:?}");
            };
            GrantId::of(&[&receipt.acts[0].0.to_stored()])
        }

        fn hold_direct(
            &mut self,
            dev: &Dev,
            call: CallId,
            verb: Name,
            input: Vec<u8>,
            place: Place,
            cause: RiskCause,
            reason: Option<&str>,
        ) -> CallAnswer {
            let t = self.next_time();
            let read = self.gate.read_state(t);
            let row = read.verbs.get(&verb).cloned().expect("verb");
            let req = CallReq {
                call,
                verb: verb.clone(),
                input: input.clone(),
                presented: dev.present(&self.gate, call, t),
                for_whom: None,
                place,
            };
            let actor = judge::prove_actor(
                &read,
                &req,
                &Origin::Host,
                &self.gate.challenge_for(call, t),
            )
            .expect("actor proved");
            let request = crate::commit::request_digest(&req, &actor.holder());
            let flight = Flight {
                call,
                row: row.clone(),
                origin: Origin::Host,
                actor,
                request,
                input,
                place,
                for_whom: None,
                resumed: None,
                hold: None,
                clear: Vec::new(),
                waited: None,
                notes: Vec::new(),
                from_outer: FromOuter::default(),
                heard: None,
                hooks_floor: None,
            };
            let hold = PowerHold {
                requester: dev.id,
                power: row.entry.decl.power.clone(),
                cause,
                legacy_key: None,
                effective_place: place,
                reach: normalize_reach(Reach::At(place)),
                reaches: row.entry.decl.effects.iter().cloned().collect(),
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

        fn item(&self, tag: &str) -> Option<ItemWritten> {
            self.gate
                .store
                .snapshot()
                .get(&RowKey::new(KIND_ITEM, tag.as_bytes().to_vec()))
                .and_then(|r| r.read())
        }

        fn pair_second_machine(&mut self) -> Gate {
            let mut peer = Gate::open(OpenArgs {
                store: StoreAt::InMemory,
                keystore: Keystore::in_memory(),
                compiled: Vec::new(),
                bodies: Vec::new(),
                ports: Ports::default(),
                start: Start::Joining,
                first_person: "Peer".into(),
                times: Times {
                    recording: Moment(2_000),
                    authority: Moment(2_000),
                },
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
            let raw = self.owner_call_done(
                "show-link",
                Name::new("machine.show_link"),
                frame_of(&link),
                vault_place(),
            );
            let offer: ChallengeBoundPin = postcard::from_bytes(&raw).expect("offer");
            let t_peer = self.next_time();
            let peer_req = peer.answer_pairing(&offer, t_peer).expect("peer answer");
            let _ = self.owner_call_done(
                "admit-peer",
                Name::new("machine.redeem"),
                frame_of(&peer_req),
                vault_place(),
            );
            let _ = self.owner_call_done(
                "full-copy-peer",
                crate::core_body::part_b::machine::SET_RESIDENCE,
                frame_of(&crate::core_body::part_b::machine::ResidenceArgs {
                    machine: core_machine::MachineId(peer.machine()),
                    level: core_machine::ResidenceLevel::FullCopy,
                }),
                vault_place(),
            );
            let t_ex = self.next_time();
            assert!(crate::receive::exchange_until_quiet(&mut self.gate, &mut peer, t_ex, 8).quiet);
            peer
        }
    }

    #[test]
    fn hold_for_power_once_always_deny_scopes_drift_restart_guards_and_off_machine() {
        let mut b = Bench::open();
        let agent = b.invite("FreshAgent", PersonKind::Agent);
        let here_m = b.gate.machine();
        b.owner_call_done(
            "name-agent",
            crate::core_body::part_b::machine::NAME_AGENT,
            frame_of(&(agent.id.0, here_m, None::<Id>)),
            vault_place(),
        );
        // Fresh agent has NO grant for VERB_DO (only READ to inspect its own ask state).
        let read_give = Give::new(
            Holder::person(agent.id),
            None,
            [core_decls::grant::powers::READ].into_iter().collect(),
            Reach::Vault,
            GrantKind::Ordinary,
        );
        b.owner_call_done("give-read", GIVE, frame_of(&read_give), vault_place());
        // Direct call fails MISSING_POWER before hold_for_power.
        let direct_fail = b.dev_call(
            &agent,
            CallId::of(&[b"direct-no-grant"]),
            VERB_DO,
            frame_of(&"nope".to_string()),
            vault_place(),
        );
        assert!(matches!(
            direct_fail,
            CallAnswer::Refused { refusal, .. } if refusal.word == core_grant::words::MISSING_POWER
        ));

        // 0. Secret-bearing frame is NEVER held.
        let secret_call = CallId::of(&[b"secret-never-held"]);
        let secret_hold = b.hold_direct(
            &agent,
            secret_call,
            STORE_SECRET,
            frame_of(&"secret-payload".to_string()),
            vault_place(),
            RiskCause::RiskyPower,
            None,
        );
        assert!(matches!(
            secret_hold,
            CallAnswer::Refused { refusal, .. } if refusal.word == crate::call::words::VALUE_NEVER_HELD
        ));

        // 1. Hold via `hold_for_power` with NO grant of VERB_DO -> ApproveOnce across restart!
        let c1 = CallId::of(&[b"direct-once-1"]);
        let h1 = match b.hold_direct(
            &agent,
            c1,
            VERB_DO,
            frame_of(&"once-tag".to_string()),
            vault_place(),
            RiskCause::RiskyPower,
            Some("please let this through once"),
        ) {
            CallAnswer::Held { held, .. } => held,
            other => panic!("expected Held: {other:?}"),
        };
        assert!(
            b.item("once-tag").is_none(),
            "proposal authorizes no effect"
        );
        // Verify restart preserves hold, ask, and reservation!
        b = b.reopen();
        let own_held_raw = match b.dev_call(
            &agent,
            CallId::of(&[b"own-held-1"]),
            OWN_HELD_ACTS,
            frame_of(&()),
            vault_place(),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("own_held_acts: {other:?}"),
        };
        let own_held: Vec<OwnHeldActSeen> = postcard::from_bytes(&own_held_raw).expect("own held");
        assert_eq!(own_held.len(), 1);
        assert_eq!(own_held[0].verb, VERB_DO);

        let asks = b.open_asks();
        assert_eq!(asks.len(), 1);
        assert!(asks[0].risky);
        assert_eq!(asks[0].verb, Some(VERB_DO));
        assert_eq!(asks[0].asker, agent.id);
        let p1 = asks[0].opening.as_ref().expect("preview").clone();
        assert!(p1.risky);
        assert_eq!(p1.grant_terms.power, Some(VERB_DO));
        let once_choice = p1
            .choices
            .iter()
            .find(|c| c.choice == Reply::ApproveOnce && c.proof == ProofKind::HolderKey)
            .expect("ApproveOnce offered");
        assert!(!once_choice.consequence.is_empty());

        // Stale/different effect in AnswerArgs is refused!
        let wrong_eff = b.owner_call_with_id(
            once_choice.call_id,
            ANSWER,
            frame_of(&AnswerArgs {
                ask: p1.ask,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: Id::of(Purpose::new("test.wrong"), &[b"wrong"]),
            }),
            vault_place(),
        );
        assert!(matches!(wrong_eff, CallAnswer::Refused { .. }));

        // Valid ApproveOnce settles!
        let (ask1, _) = core_checkin::read_ask(&b.gate.store.snapshot(), p1.ask).expect("ask1");
        let ans1 = b.owner_call_with_id(
            once_choice.call_id,
            ANSWER,
            frame_of(&AnswerArgs {
                ask: p1.ask,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: ask1.act.effect,
            }),
            vault_place(),
        );
        assert!(matches!(ans1, CallAnswer::Done { .. }), "{ans1:?}");

        // Duplicate conflicting answer is refused ALREADY_SETTLED!
        let deny_choice = p1
            .choices
            .iter()
            .find(|c| c.choice == Reply::Deny && c.proof == ProofKind::HolderKey)
            .expect("Deny");
        let dup = b.owner_call_with_id(
            deny_choice.call_id,
            ANSWER,
            frame_of(&AnswerArgs {
                ask: p1.ask,
                reply: Reply::Deny,
                proof: ProofKind::HolderKey,
                effect: ask1.act.effect,
            }),
            vault_place(),
        );
        assert!(matches!(
            dup,
            CallAnswer::Refused { refusal, .. } if refusal.word == core_checkin::words::ALREADY_SETTLED
        ));

        let rep = b.tick();
        assert!(rep.refused.is_empty(), "{:?}", rep.refused);
        let written = b.item("once-tag").expect("once item landed");
        assert_eq!(
            written.actor,
            Holder::person(agent.id),
            "never Owner impersonation"
        );
        assert_eq!(b.runs.load(Ordering::SeqCst), 1);
        // Second resume refused, no standing Grant left!
        let t_r2 = b.next_time();
        assert!(matches!(
            resume_held(&mut b.gate, h1, t_r2),
            CallAnswer::Refused { .. }
        ));
        let still_denied = b.dev_call(
            &agent,
            CallId::of(&[b"after-once-direct"]),
            VERB_DO,
            frame_of(&"after-once".to_string()),
            vault_place(),
        );
        assert!(matches!(
            still_denied,
            CallAnswer::Refused { refusal, .. } if refusal.word == core_grant::words::MISSING_POWER
        ));

        // 2. Explicit Project scope & Role durable grant target on ApproveAlways!
        let proj = b.start_project("orchard");
        let room_a = b.make_room(proj, "room-a");
        let room_b = b.make_room(proj, "room-b");
        let other_proj = b.start_project("meadow");
        // Give agent MEMBER role at proj so Role(MEMBER) covers agent at proj & room_a!
        b.give_role(agent.id, roles::MEMBER, Reach::At(proj));

        let c_proj = CallId::of(&[b"direct-proj-scope"]);
        let _h_proj = match b.hold_direct(
            &agent,
            c_proj,
            VERB_DO,
            frame_of(&"proj-room-a".to_string()),
            room_a,
            RiskCause::RiskyPower,
            Some("need in room-a"),
        ) {
            CallAnswer::Held { held, .. } => held,
            other => panic!("expected Held: {other:?}"),
        };
        let asks = b.open_asks();
        assert_eq!(asks.len(), 1);
        let ask_proj_id = asks[0].ask;
        let (ask_proj, _) = core_checkin::read_ask(&b.gate.store.snapshot(), ask_proj_id).unwrap();
        let (held_proj, _) =
            read_held(&b.gate.store.snapshot(), &HeldId(ask_proj.act.held_act)).unwrap();
        let t_bind = b.next_time();
        let read_bind = b.gate.read_state(t_bind);
        let (binding, _) =
            hands::opening::binding_with_slot(&read_bind, b.owner, &ask_proj, &held_proj).unwrap();

        // Non-covering Project scope (`other_proj`) MUST be refused!
        let bad_proj_target = GrantChangeTarget::person(agent.id, Reach::At(other_proj));
        let bad_proj_call = CallId::of(&[binding
            .call_name_for(
                Reply::ApproveAlways,
                ProofKind::HolderKey,
                Some(&bad_proj_target),
            )
            .as_bytes()]);
        let bad_proj_ans = b.owner_call_with_id(
            bad_proj_call,
            ANSWER,
            frame_of(&AnswerWithGrantArgs {
                ask: ask_proj_id,
                reply: Reply::ApproveAlways,
                proof: ProofKind::HolderKey,
                effect: ask_proj.act.effect,
                grant_target: Some(bad_proj_target),
            }),
            room_a,
        );
        assert!(matches!(bad_proj_ans, CallAnswer::Refused { .. }));

        // Non-covering Role (`roles::ADMIN`, which agent does not hold) MUST be refused!
        let bad_role_target = GrantChangeTarget::role(roles::ADMIN, Reach::At(proj));
        let bad_role_call = CallId::of(&[binding
            .call_name_for(
                Reply::ApproveAlways,
                ProofKind::HolderKey,
                Some(&bad_role_target),
            )
            .as_bytes()]);
        let bad_role_ans = b.owner_call_with_id(
            bad_role_call,
            ANSWER,
            frame_of(&AnswerWithGrantArgs {
                ask: ask_proj_id,
                reply: Reply::ApproveAlways,
                proof: ProofKind::HolderKey,
                effect: ask_proj.act.effect,
                grant_target: Some(bad_role_target),
            }),
            room_a,
        );
        assert!(matches!(bad_role_ans, CallAnswer::Refused { .. }));

        // Valid explicit Role + Project scope covering asker & act succeeds!
        let good_target = GrantChangeTarget::role(roles::MEMBER, Reach::At(proj));
        let good_preview = binding
            .preview_with(Some(VERB_DO), true, Some(&good_target))
            .expect("preview with explicit role+project");
        assert_eq!(good_preview.grant_terms.reach, Reach::At(proj));
        assert_eq!(
            good_preview.grant_terms.beneficiary,
            Some(GrantBeneficiary::Role(roles::MEMBER))
        );
        let good_choice = good_preview
            .choices
            .iter()
            .find(|c| c.choice == Reply::ApproveAlways && c.proof == ProofKind::HolderKey)
            .expect("bound role+project choice");
        let ok_ans = b.owner_call_with_id(
            good_choice.call_id,
            ANSWER,
            frame_of(&AnswerWithGrantArgs {
                ask: ask_proj_id,
                reply: Reply::ApproveAlways,
                proof: ProofKind::HolderKey,
                effect: ask_proj.act.effect,
                grant_target: Some(good_target),
            }),
            room_a,
        );
        assert!(matches!(ok_ans, CallAnswer::Done { .. }), "{ok_ans:?}");
        let rep = b.tick();
        assert!(rep.refused.is_empty(), "{:?}", rep.refused);
        assert!(b.item("proj-room-a").is_some());

        // Distinct write in sibling room_b of the SAME Project succeeds without asking!
        let sibling_ok = b.dev_call(
            &agent,
            CallId::of(&[b"room-b-direct"]),
            VERB_DO,
            frame_of(&"proj-room-b".to_string()),
            room_b,
        );
        assert!(
            matches!(sibling_ok, CallAnswer::Done { .. }),
            "{sibling_ok:?}"
        );
        assert!(b.item("proj-room-b").is_some());
        // Other project is STILL refused!
        let other_denied = b.dev_call(
            &agent,
            CallId::of(&[b"other-proj-denied"]),
            VERB_DO,
            frame_of(&"meadow-nope".to_string()),
            other_proj,
        );
        assert!(matches!(other_denied, CallAnswer::Refused { .. }));

        // Inspect single Grant with exact act power (not setting.key.*), take it back in one act!
        let shown_raw = b.owner_call_done("show-grants", SHOW, frame_of(&()), vault_place());
        let shown: Shown = postcard::from_bytes(&shown_raw).expect("shown");
        let matching: Vec<_> = shown
            .grants
            .iter()
            .filter(|(g, s)| {
                *s == core_grant::GrantState::Standing
                    && g.holder == Holder::person(agent.id)
                    && g.powers.contains(&VERB_DO)
            })
            .collect();
        assert_eq!(matching.len(), 1);
        assert_eq!(matching[0].0.reach, Reach::At(proj));
        assert_eq!(matching[0].0.powers, BTreeSet::from([VERB_DO]));
        let granted_id = matching[0].0.id;
        b.owner_call_done(
            "take-back-proj",
            TAKE_BACK,
            frame_of(&TakeBack { grant: granted_id }),
            vault_place(),
        );
        // After take-back, room_b is refused again!
        assert!(matches!(
            b.dev_call(
                &agent,
                CallId::of(&[b"room-b-after-tb"]),
                VERB_DO,
                frame_of(&"room-b-after".to_string()),
                room_b,
            ),
            CallAnswer::Refused { .. }
        ));

        // 3. Stale always-to-once fallback is refused when ApproveAlways Grant is taken back before resume!
        let c_stale = CallId::of(&[b"stale-always-no-fallback"]);
        let h_stale = match b.hold_direct(
            &agent,
            c_stale,
            VERB_DO,
            frame_of(&"stale-always".to_string()),
            vault_place(),
            RiskCause::RiskyPower,
            None,
        ) {
            CallAnswer::Held { held, .. } => held,
            other => panic!("expected Held: {other:?}"),
        };
        let ps = b.open_asks()[0].opening.clone().unwrap();
        let (ask_s, _) = core_checkin::read_ask(&b.gate.store.snapshot(), ps.ask).unwrap();
        let ch_always = ps
            .choices
            .iter()
            .find(|c| c.choice == Reply::ApproveAlways && c.proof == ProofKind::HolderKey)
            .unwrap();
        b.owner_call_with_id(
            ch_always.call_id,
            ANSWER,
            frame_of(&AnswerArgs {
                ask: ps.ask,
                reply: Reply::ApproveAlways,
                proof: ProofKind::HolderKey,
                effect: ask_s.act.effect,
            }),
            vault_place(),
        );
        // Take back the newly issued Grant BEFORE resume!
        let shown2: Shown =
            postcard::from_bytes(&b.owner_call_done("show2", SHOW, frame_of(&()), vault_place()))
                .unwrap();
        let new_g = shown2
            .grants
            .iter()
            .find(|(g, s)| {
                *s == core_grant::GrantState::Standing
                    && g.holder == Holder::person(agent.id)
                    && g.powers.contains(&VERB_DO)
            })
            .unwrap()
            .0
            .id;
        b.owner_call_done(
            "tb-before-resume",
            TAKE_BACK,
            frame_of(&TakeBack { grant: new_g }),
            vault_place(),
        );
        let t_sr = b.next_time();
        assert!(matches!(
            resume_held(&mut b.gate, h_stale, t_sr),
            CallAnswer::Refused { .. }
        ));
        assert!(b.item("stale-always").is_none());

        // 4. Denied re-ask cooldown + caller sees refusal!
        let c_deny = CallId::of(&[b"deny-me"]);
        let _h_deny = match b.hold_direct(
            &agent,
            c_deny,
            VERB_DO,
            frame_of(&"denied-tag".to_string()),
            vault_place(),
            RiskCause::RiskyPower,
            None,
        ) {
            CallAnswer::Held { held, .. } => held,
            other => panic!("expected Held: {other:?}"),
        };
        let pd = b.open_asks()[0].opening.clone().unwrap();
        let (ask_d, _) = core_checkin::read_ask(&b.gate.store.snapshot(), pd.ask).unwrap();
        let ch_deny = pd
            .choices
            .iter()
            .find(|c| c.choice == Reply::Deny && c.proof == ProofKind::HolderKey)
            .unwrap();
        b.owner_call_with_id(
            ch_deny.call_id,
            ANSWER,
            frame_of(&AnswerArgs {
                ask: pd.ask,
                reply: Reply::Deny,
                proof: ProofKind::HolderKey,
                effect: ask_d.act.effect,
            }),
            vault_place(),
        );
        let _ = b.tick();
        assert!(b.item("denied-tag").is_none());
        let own_state_raw = match b.dev_call(
            &agent,
            CallId::of(&[b"own-state-denied"]),
            OWN_ASK_STATE,
            frame_of(&pd.ask),
            vault_place(),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("own_ask_state: {other:?}"),
        };
        let own_state: OwnAskSeen = postcard::from_bytes(&own_state_raw).unwrap();
        assert!(
            matches!(own_state, OwnAskSeen::Ended { .. }),
            "{own_state:?}"
        );
        // Re-ask immediately -> OPENING_ASKED_TOO_SOON!
        let too_soon = b.hold_direct(
            &agent,
            CallId::of(&[b"deny-reask"]),
            VERB_DO,
            frame_of(&"denied-reask".to_string()),
            vault_place(),
            RiskCause::RiskyPower,
            None,
        );
        assert!(matches!(
            too_soon,
            CallAnswer::Refused { refusal, .. } if refusal.word == req_words::OPENING_ASKED_TOO_SOON
        ));

        // 5. Separate independent guard: a non-Owner holder with NeverAsk stands on rung 0
        // ahead of Owners on a guarded-effect act, so the Owner's single ApproveOnce on the
        // missing-power ask does NOT settle the independent Check-in wait!
        let set_reask = core_decls::setting::SlotValue {
            key: core_checkin::keys::OPENING_REASK_MS,
            place: core_setting::SettingPlace::Vault,
            value: Value::Int(0),
        };
        let _ = b.owner_call_done(
            "zero-reask",
            setting_body::SET,
            frame_of(&set_reask),
            vault_place(),
        );
        let helper = b.invite("GuardedHelper", PersonKind::Human);
        let helper_give = Give::new(
            Holder::person(helper.id),
            None,
            [VERB_GUARDED].into_iter().collect(),
            Reach::Vault,
            GrantKind::Ordinary,
        );
        let _ = b.owner_call_done("give-helper", GIVE, frame_of(&helper_give), vault_place());
        let about = Subject::Class(classes::REVERSIBLE_WORK);
        let author = Author::PolicyHolder(b.owner);
        let helper_row = ModeRow {
            id: mode_row_id(&about, &Reach::Vault, &Whom::Person(helper.id), &author),
            about: about.clone(),
            at: Reach::Vault,
            whom: Whom::Person(helper.id),
            mode: Mode::NeverAsk,
            author: author.clone(),
        };
        let _ = b.owner_call_done(
            "never-ask-helper",
            WRITE_MODE_ROW,
            frame_of(&ModeChange::Put(helper_row)),
            vault_place(),
        );
        let agent_row = ModeRow {
            id: mode_row_id(&about, &Reach::Vault, &Whom::Person(agent.id), &author),
            about,
            at: Reach::Vault,
            whom: Whom::Person(agent.id),
            mode: Mode::AlwaysAsk,
            author,
        };
        let _ = b.owner_call_done(
            "always-ask-agent",
            WRITE_MODE_ROW,
            frame_of(&ModeChange::Put(agent_row)),
            vault_place(),
        );
        let h_guard = match b.hold_direct(
            &agent,
            CallId::of(&[b"guard-independent"]),
            VERB_GUARDED,
            frame_of(&"guarded-nope".to_string()),
            vault_place(),
            RiskCause::RiskyPower,
            None,
        ) {
            CallAnswer::Held { held, .. } => held,
            other => panic!("expected Held: {other:?}"),
        };
        let pg = b.open_asks()[0].opening.clone().unwrap();
        let (ask_g, _) = core_checkin::read_ask(&b.gate.store.snapshot(), pg.ask).unwrap();
        let ch_g_once = pg
            .choices
            .iter()
            .find(|c| c.choice == Reply::ApproveOnce && c.proof == ProofKind::HolderKey)
            .unwrap();
        b.owner_call_with_id(
            ch_g_once.call_id,
            ANSWER,
            frame_of(&AnswerArgs {
                ask: pg.ask,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: ask_g.act.effect,
            }),
            vault_place(),
        );
        let t_gr = b.next_time();
        let guard_res = resume_held(&mut b.gate, h_guard, t_gr);
        assert!(
            matches!(guard_res, CallAnswer::Refused { ref refusal, .. } if refusal.word == core_checkin::words::OTHER_ACT),
            "independent guard must not be bypassed: {guard_res:?}"
        );
        assert!(b.item("guarded-nope").is_none());

        // 6. Authority drift: non-Owner holder approves ApproveOnce, then loses power before resume!
        let holder_dev = b.invite("HolderBob", PersonKind::Human);
        let holder_give = Give::new(
            Holder::person(holder_dev.id),
            Some(roles::MEMBER),
            [VERB_DO, ANSWER, OPEN_ASKS].into_iter().collect(),
            Reach::Vault,
            GrantKind::Ordinary,
        );
        let hg_call = CallId::of(&[b"give-holder-bob"]);
        let hg_ans = b.owner_call_with_id(hg_call, GIVE, frame_of(&holder_give), vault_place());
        let CallAnswer::Done {
            receipt: hg_rec, ..
        } = hg_ans
        else {
            panic!("give holder failed: {hg_ans:?}");
        };
        let holder_grant_id = GrantId::of(&[&hg_rec.acts[0].0.to_stored()]);

        let h_drift = match b.hold_direct(
            &agent,
            CallId::of(&[b"drift-hold"]),
            VERB_DO,
            frame_of(&"drift-nope".to_string()),
            vault_place(),
            RiskCause::MissingPower,
            None,
        ) {
            CallAnswer::Held { held, .. } => held,
            other => panic!("expected Held: {other:?}"),
        };
        // HolderBob sees the non-risky missing-power ask (without ApproveAlways because Bob lacks GIVE!).
        let bob_asks_raw = match b.dev_call(
            &holder_dev,
            CallId::of(&[b"bob-asks"]),
            OPEN_ASKS,
            frame_of(&()),
            vault_place(),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("bob open_asks: {other:?}"),
        };
        let bob_asks: Vec<OpenAskSeen> = postcard::from_bytes(&bob_asks_raw).unwrap();
        assert_eq!(bob_asks.len(), 1);
        assert!(!bob_asks[0].risky);
        let pb = bob_asks[0].opening.as_ref().expect("bob preview");
        assert!(
            pb.choices.iter().all(|c| c.choice != Reply::ApproveAlways),
            "holder without grant.give cannot be offered ApproveAlways"
        );
        let bob_once = pb
            .choices
            .iter()
            .find(|c| c.choice == Reply::ApproveOnce && c.proof == ProofKind::HolderKey)
            .expect("bob ApproveOnce");
        let (ask_dr, _) = core_checkin::read_ask(&b.gate.store.snapshot(), pb.ask).unwrap();
        let bob_ans = b.dev_call(
            &holder_dev,
            bob_once.call_id,
            ANSWER,
            frame_of(&AnswerArgs {
                ask: pb.ask,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: ask_dr.act.effect,
            }),
            vault_place(),
        );
        assert!(matches!(bob_ans, CallAnswer::Done { .. }), "{bob_ans:?}");
        // Revoke HolderBob's Grant BEFORE resume -> authority drift must refuse!
        b.owner_call_done(
            "revoke-holder-bob",
            TAKE_BACK,
            frame_of(&TakeBack {
                grant: holder_grant_id,
            }),
            vault_place(),
        );
        let t_dr = b.next_time();
        let drift_res = resume_held(&mut b.gate, h_drift, t_dr);
        assert!(
            matches!(drift_res, CallAnswer::Refused { ref refusal, .. } if refusal.word == crate::call::words::OWNER_ACCESS_CHANGED),
            "authority drift must refuse: {drift_res:?}"
        );
        assert!(b.item("drift-nope").is_none());

        // 7. Multi-machine vault: signed ApproveOnce IS offered (default), executes once across
        //    machines, and leaves no standing Grant on either machine!
        let mut peer = b.pair_second_machine();
        let runs_before_multi = b.runs.load(Ordering::SeqCst);
        let grants_before_multi = b
            .gate
            .folded
            .grant
            .standing_of(&Holder::person(agent.id))
            .len();
        let h_multi = match b.hold_direct(
            &agent,
            CallId::of(&[b"multi-machine-hold"]),
            VERB_DO,
            frame_of(&"multi-once".to_string()),
            vault_place(),
            RiskCause::RiskyPower,
            None,
        ) {
            CallAnswer::Held { held, .. } => held,
            other => panic!("expected Held: {other:?}"),
        };
        let pm = b.open_asks()[0].opening.clone().unwrap();
        assert_eq!(
            pm.choices[0].choice,
            Reply::ApproveOnce,
            "multi-machine vault offers signed ApproveOnce first (default)"
        );
        for expected in [Reply::ApproveOnce, Reply::ApproveAlways, Reply::Deny] {
            assert!(
                pm.choices.iter().any(|c| c.choice == expected),
                "multi-machine vault must offer {expected:?}"
            );
        }
        let multi_once = pm
            .choices
            .iter()
            .find(|c| c.choice == Reply::ApproveOnce && c.proof == ProofKind::HolderKey)
            .expect("multi-machine ApproveOnce choice");
        let (ask_m, _) = core_checkin::read_ask(&b.gate.store.snapshot(), pm.ask).unwrap();
        let ans_m = b.owner_call_with_id(
            multi_once.call_id,
            ANSWER,
            frame_of(&AnswerArgs {
                ask: pm.ask,
                reply: Reply::ApproveOnce,
                proof: ProofKind::HolderKey,
                effect: ask_m.act.effect,
            }),
            vault_place(),
        );
        assert!(matches!(ans_m, CallAnswer::Done { .. }), "{ans_m:?}");
        assert!(b.gate.folded.once_yes.for_ask(&pm.ask).is_some());
        let rep_m = b.tick();
        assert!(rep_m.refused.is_empty(), "{:?}", rep_m.refused);
        let written_m = b.item("multi-once").expect("multi-once item landed");
        assert_eq!(written_m.actor, Holder::person(agent.id));
        assert_eq!(b.runs.load(Ordering::SeqCst), runs_before_multi + 1);
        assert_eq!(
            b.gate
                .folded
                .grant
                .standing_of(&Holder::person(agent.id))
                .len(),
            grants_before_multi
        );
        // Second resume refused and second direct call still fails MISSING_POWER (single-use!).
        let t_mr2 = b.next_time();
        assert!(matches!(
            resume_held(&mut b.gate, h_multi, t_mr2),
            CallAnswer::Refused { .. }
        ));
        let multi_again = b.dev_call(
            &agent,
            CallId::of(&[b"multi-after-once"]),
            VERB_DO,
            frame_of(&"multi-once-2".to_string()),
            vault_place(),
        );
        assert!(matches!(
            multi_again,
            CallAnswer::Refused { refusal, .. } if refusal.word == core_grant::words::MISSING_POWER
        ));
        // Exchange with peer machine: both machines' folds count checkin.once_yes and hold the item,
        // with no standing Grant on either machine.
        let t_ex2 = b.next_time();
        assert!(crate::receive::exchange_until_quiet(&mut b.gate, &mut peer, t_ex2, 8).quiet);
        assert!(peer.folded.once_yes.for_ask(&pm.ask).is_some());
        let peer_item: Option<ItemWritten> = peer
            .store
            .snapshot()
            .get(&RowKey::new(KIND_ITEM, b"multi-once".to_vec()))
            .and_then(|r| r.read());
        assert_eq!(peer_item, Some(written_m));
        assert_eq!(
            peer.folded
                .grant
                .standing_of(&Holder::person(agent.id))
                .len(),
            grants_before_multi
        );
    }
}

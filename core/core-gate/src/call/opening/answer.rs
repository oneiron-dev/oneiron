//! Real-door missing-power decision for `checkin.answer` (on rooted, unrooted, and hosted
//! vaults, for both legacy `owner_open` requests and direct `held::hold_for_power` asks).
//!
//! Recomputes the binding from the stored ask, held act, and local `gate.opening` reservation,
//! delegates to `core_gate_bodies::core_body::opening::decide_power` (which settles through
//! Check-in's single `core_checkin::answer_with`), signs any `grant.give` draft with normal
//! device signing, extracts the actual produced [`GrantId`] (never predicted), and joins
//! settlement, local approval/denial, sudo step-up, `Give`, and settled marker in ONE atomic
//! commit.

use super::{decl_digest, run_lineage_and_forks};
use crate::Gate;
use crate::call::hands::{opening as hands_opening, plain};
use crate::call::held;
use crate::call::nested::opening as nested_opening;
use crate::call::{BodyOut, Flight, FromOuter, HeldAct, last_uses_at_give, read_held, sign};
use crate::core_body::part_b::checkin::AnswerArgs;
use crate::judge::{Judged, ProvedActor};
use crate::types::{
    ActDraft, CoreAnswer, CoreFacts, HeldId, ReadState, ReceiptEnd, ReceiptId, Times,
};
use crate::view::NarrowedView;
use core_base::register::Refusal;
use core_checkin::{AskRow, AskState, AskTo, Reply, SettledBy};
use core_decls::grant::{GrantId, Holder};
use core_gate_bodies::core_body::opening::{Direct, PowerDirect, SudoUse, decide_power};
use core_gate_read::opening::GrantChangeTarget;
use core_grant::fold::act_kinds;
use core_grant::rows::{GrantRow, TABLE_GRANT};
use core_pack_api::ActContext;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Want};
use std::collections::BTreeMap;

/// Read-only preflight validation used by `call::body_would_answer` before Check-in holds an
/// agent-Owner's world-widening `ApproveAlways` answer. Rejects invalid callers, bindings,
/// non-Owners, demoted Owners, CK-2 exclusions, and lapsed sudo immediately instead of holding.
#[allow(clippy::too_many_arguments)]
pub(crate) fn preflight(
    gate: &Gate,
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    cx: &ActContext,
    facts: &CoreFacts<'_>,
    args: &AnswerArgs,
    grant_target: Option<&GrantChangeTarget>,
    ask: &AskRow,
) -> Result<(), Refusal> {
    let _ = decide_checked(
        gate,
        None,
        read,
        judged,
        f,
        cx,
        facts,
        args,
        grant_target,
        ask,
    )?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn answer(
    gate: &Gate,
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    cx: &ActContext,
    view: &NarrowedView,
    facts: &CoreFacts<'_>,
    args: &AnswerArgs,
    grant_target: Option<&GrantChangeTarget>,
    ask: &AskRow,
    times: Times,
) -> Result<BodyOut, Refusal> {
    let (mut ans, sudo_use, slot, pack_batch_once_record) = decide_checked(
        gate,
        Some(gate),
        read,
        judged,
        f,
        cx,
        facts,
        args,
        grant_target,
        ask,
    )?;
    if ans.batch.is_empty() && ans.acts.is_empty() {
        return Ok(plain(ans.output, Batch::new(), view));
    }

    if let Some((person, row, idle)) = sudo_use {
        ans.batch = ans.batch.and(core_checkin::use_sudo(
            &read.snapshot,
            person,
            times.authority,
            idle,
            core_vault::log::log_place(),
        )?);
        if read.folded.rooted && !ans.acts.is_empty() {
            let mark = core_people::acts::SudoMark {
                person,
                opened_by_key: row.opened_by == core_checkin::ProofKind::HolderKey,
                opened_at: row.opened_at,
                last_use: row.last_use,
            };
            ans.acts.insert(
                0,
                ActDraft {
                    kind: core_people::acts::KIND_SUDO_MARK,
                    payload: postcard::to_allocvec(&mark).expect("SudoMark encodes"),
                },
            );
        }
    }

    let acts = sign::sign_drafts(gate, read, &judged.actor, &ans.acts, times)?;

    let actual_grant = if args.reply == Reply::ApproveAlways {
        Some(extract_actual_grant_for_answer(
            read,
            ask,
            grant_target,
            &acts,
            &ans.batch,
        )?)
    } else {
        None
    };

    let local_batch = match args.reply {
        Reply::Deny => crate::kinds::opening::deny(&read.snapshot, &slot, times.authority)
            .map_err(|_| {
                Refusal::new(
                    core_checkin::words::ALREADY_SETTLED,
                    "the opening reservation could not be marked denied",
                )
            })?,
        Reply::ApproveOnce | Reply::ApproveAlways => {
            let receipt_id = ReceiptId(crate::commit::basis_of_next(
                gate,
                &f.call,
                ReceiptEnd::Applied,
            ));
            crate::kinds::opening::approve(&read.snapshot, &slot, receipt_id, actual_grant)
                .map_err(|_| {
                    Refusal::new(
                        core_checkin::words::ALREADY_SETTLED,
                        "the opening reservation could not be marked approved",
                    )
                })?
        }
        Reply::StopAsking => {
            return Err(Refusal::new(
                core_checkin::words::PROOF_NOT_ACCEPTED,
                "StopAsking is refused on a missing-power ask",
            ));
        }
    };

    let approving_owner = match &judged.actor {
        ProvedActor::Person(proved)
            if args.reply == Reply::ApproveOnce
                && ask.power_cause() == Some(core_checkin::RiskCause::OwnerCommits) =>
        {
            crate::call::owner_commit::keep_approval(
                &read.snapshot,
                slot.held,
                ask.act.place,
                *proved,
            )
        }
        _ => Batch::new(),
    };
    let pack_batch_once_batch = if let Some(record) = pack_batch_once_record {
        crate::call::pack_batch_once::put_record(&read.snapshot, &record)
    } else {
        Batch::new()
    };

    let last_uses = last_uses_at_give(read, &acts, times);
    let mut out = plain(ans.output, ans.batch.and(last_uses), view);
    out.bound = local_batch.and(pack_batch_once_batch).and(approving_owner);
    out.acts = acts;
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn decide_checked(
    gate: &Gate,
    program_check_gate: Option<&Gate>,
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    cx: &ActContext,
    facts: &CoreFacts<'_>,
    args: &AnswerArgs,
    grant_target: Option<&GrantChangeTarget>,
    ask: &AskRow,
) -> Result<
    (
        CoreAnswer,
        Option<SudoUse>,
        crate::kinds::opening::Binding,
        Option<crate::call::pack_batch_once::PackBatchOnceRecord>,
    ),
    Refusal,
> {
    if ask.is_handover() || !ask.is_power_ask() {
        return Err(Refusal::new(
            core_checkin::words::OTHER_ACT,
            "this ask is not a missing-power ask",
        ));
    }
    if ask.decides_on != read.machine {
        return Err(Refusal::new(
            core_checkin::words::WRONG_MACHINE,
            "this ask is decided on another machine",
        ));
    }
    let ProvedActor::Person(proved) = &judged.actor else {
        return Err(Refusal::new(
            core_checkin::words::OWNER_ONLY,
            "a missing-power answer requires a direct person",
        ));
    };
    let answerer = proved.person;

    let is_replay = ask.state == AskState::Answered
        && ask.settlement.as_ref().is_some_and(|first| {
            first.how == SettledBy::Answer
                && first.by.contains(&answerer)
                && first.reply == args.reply
                && first.effect == args.effect
                && first.proof == Some(args.proof)
        });
    if !is_replay
        && (ask.settlement.is_some() || matches!(ask.state, AskState::Bound | AskState::Spent))
    {
        return Err(Refusal::new(
            core_checkin::words::ALREADY_SETTLED,
            "this ask has already settled",
        ));
    }
    if !is_replay && !ask.state.is_waiting() {
        return Err(Refusal::new(
            core_checkin::words::CLOSED,
            "this ask is already closed",
        ));
    }

    // Live CK-2 exclusion: self, stored never_answers, and live Run lineage/forks cannot settle
    // (even if promoted to Owner after the ask opened), except a verified sole-Owner program ask.
    let has_program = ask.is_program_power_ask();
    let own_proof = matches!(ask.to, AskTo::OwnProof(p) if p == ask.asker);
    if has_program != own_proof {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "the ask program provenance disagrees with its OwnProof target",
        ));
    }
    let program = has_program && own_proof;
    if !program {
        let (live_lineage, _, _) =
            run_lineage_and_forks(&read.snapshot, &read.folded.people, ask.asker);
        if answerer == ask.asker
            || ask.never_answers.contains(&answerer.0)
            || live_lineage.contains(&answerer.0)
        {
            return Err(Refusal::new(
                core_checkin::words::OWN_ASK,
                "nobody settles their own ask: not the opener, its lineage, or its forks",
            ));
        }
    }

    let held = load_matching_held(read, ask, program)?;
    let meta = held::resolve_power_hold(&held, ask).ok_or_else(|| {
        Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "missing power-hold metadata on held act",
        )
    })?;
    let Some((binding, slot)) =
        hands_opening::binding_with_slot_for(read, answerer, ask, &held, is_replay)
    else {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "no live reservation matches this ask and held act",
        ));
    };
    if program {
        verify_program_answer(program_check_gate, read, proved, args, &held, &slot)?;
    }
    if args.reply != Reply::Deny
        && !is_replay
        && !super::bound_selection_stands(&read.snapshot, &meta.bound_selection)
    {
        return Err(Refusal::new(
            core_checkin::words::OTHER_ACT,
            "a row this act names changed after it was asked about: ask for it again",
        ));
    }
    let is_batch_upgrade = binding
        .request
        .target
        .as_ref()
        .is_some_and(|t| t.verb == core_pack::verbs::ACCEPT_NON_WIDENING_UPGRADES);
    let verified_batch_upgrades = if is_batch_upgrade && args.reply == Reply::ApproveOnce {
        if is_replay {
            crate::call::pack_batch_once::read_verified_for_held(&read.snapshot, &held, ask)
        } else {
            crate::call::pack_batch_once::plan_eligible(gate, read, binding.place, &held.input)
                .ok()
                .flatten()
        }
    } else {
        None
    };
    let batch_check = if is_batch_upgrade && args.reply == Reply::ApproveOnce {
        hands_opening::BatchOnceCheck::Precomputed(verified_batch_upgrades.as_ref())
    } else {
        hands_opening::BatchOnceCheck::Offer(gate)
    };
    let local_write =
        hands_opening::local_write(read, &binding, Some(&held), Some(ask), batch_check);
    let direct = Direct {
        call: f.call,
        origin: &f.origin,
        actor: &judged.actor,
        binding: &binding,
        local_write,
    };
    let power_direct = PowerDirect {
        direct,
        exact_power: Some(meta.power.clone()),
        legacy_key: meta.legacy_key.clone(),
        requires_owner: meta.requires_owner(),
        grant_target,
        verified_batch_upgrades: verified_batch_upgrades.as_ref(),
        owner_commits: meta.owner_commits(),
    };
    let (ans, sudo_use) = decide_power(read, cx, &read.snapshot, facts, args, &power_direct)?;
    if meta.owner_commits() && args.reply == Reply::ApproveOnce && !is_replay {
        crate::call::owner_commit::preflight(gate, read, &held, ask, proved, args.proof)?;
    }
    let pack_batch_once_record = if args.reply == Reply::ApproveOnce
        && !is_replay
        && !ans.batch.is_empty()
        && let Some(verified) = verified_batch_upgrades
    {
        Some(crate::call::pack_batch_once::PackBatchOnceRecord {
            ask: args.ask,
            held: held.id,
            effect: ask.act.effect,
            place: held.place,
            pins: verified.into_pins(),
        })
    } else {
        None
    };
    Ok((ans, sudo_use, slot, pack_batch_once_record))
}

fn load_matching_held(read: &ReadState, ask: &AskRow, program: bool) -> Result<HeldAct, Refusal> {
    let id = HeldId(ask.act.held_act);
    let (held, _) = read_held(&read.snapshot, &id).ok_or_else(|| {
        Refusal::new(
            crate::words::HELD_ACT_GONE,
            "the held act for this ask is gone",
        )
    })?;
    let actor_matches = if program {
        let holder = Holder::person(ask.asker);
        held.origin.program_opening_meta().is_some_and(|meta| {
            held.origin
                .opening_meta()
                .is_some_and(|open| open.program_outer == Some(meta.outer) && !open.reheld_ordinary)
                && matches!(
                    &held.actor,
                    crate::call::FrozenActor::Carried { outer, chain }
                        if *outer == meta.outer && chain.as_slice() == [holder]
                )
                && !held.actor.thaw().carries_owner_grade()
        })
    } else {
        held.origin.program_opening_meta().is_none()
            && held
                .origin
                .opening_meta()
                .is_none_or(|open| open.program_outer.is_none())
            && matches!(&held.actor, crate::call::FrozenActor::Person(p) if p.person == ask.asker)
    };
    let matches = held.id == id
        && held.ask == ask.id
        && held.effect == ask.act.effect
        && held.place == ask.act.place
        && actor_matches;
    if !matches {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the stored held act does not match this ask",
        ));
    }
    Ok(held)
}

/// Rechecks every sole-Owner caller-program invariant at answer time: sole live Owner, exact same
/// active holder key that authenticated the outer program call, declaration/row versions, and all
/// direct/nested constraints.
fn verify_program_answer(
    gate: Option<&Gate>,
    read: &ReadState,
    proved: &core_people::Proved,
    args: &AnswerArgs,
    held: &HeldAct,
    slot: &crate::kinds::opening::Binding,
) -> Result<(), Refusal> {
    let Some(meta) = held.origin.program_opening_meta() else {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "missing sole-Owner program metadata on held act",
        ));
    };
    let Some(open_meta) = held.origin.opening_meta() else {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "missing opening metadata on held act",
        ));
    };
    if proved.person != slot.requester {
        return Err(Refusal::new(
            core_checkin::words::OWNER_ONLY,
            "only the sole live Owner who started the program may confirm it",
        ));
    }
    if args.proof != core_checkin::ProofKind::HolderKey
        || !matches!(args.reply, Reply::ApproveOnce | Reply::Deny)
    {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "a sole-Owner program ask accepts only ApproveOnce or Deny with HolderKey proof",
        ));
    }
    let Some(ans_key) = nested_opening::extract_proved_owner_key(proved) else {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "a sole-Owner program confirmation requires an active owner-grade holder key",
        ));
    };
    if ans_key != meta.owner_key {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "a sole-Owner program confirmation must be signed by the same active key that started the program",
        ));
    }
    let live_proved = nested_opening::verify_sole_live_owner(read, proved.person, meta.owner_key)?;

    if args.reply != Reply::ApproveOnce {
        return Ok(());
    }

    let Some(verb) = read.verbs.get(&held.verb) else {
        return Err(Refusal::new(
            crate::words::NO_SUCH_VERB,
            format!("the held verb {} is no longer registered", held.verb),
        ));
    };
    if verb.owner != open_meta.owner || decl_digest(read, verb) != open_meta.decl_digest {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the target verb declaration changed while the program act was held",
        ));
    }
    let matches_desc = read
        .folded
        .act_power_descriptor(&read.tables, &verb.entry.decl.name)
        .is_some_and(|d| *d.branch_power() == slot.key || d.legacy_key() == Some(&slot.key));
    if !verb.entry.decl.is_write()
        || matches!(verb.body, crate::verbs::VerbBody::NotHere)
        || !matches_desc
    {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the program target no longer pairs with its approved opening key",
        ));
    }
    if !held.origin.rows_stand(&read.snapshot) {
        return Err(Refusal::new(
            crate::effect::words::ENVELOPE_CHANGED,
            "a row bound or read by the program act changed before confirmation",
        ));
    }
    crate::judge::parent_chain_of(read, &held.place)?;
    let thawed_origin = held.origin.thaw();
    if meta.direct_only {
        if !matches!(thawed_origin, crate::types::Origin::Host)
            || !verb.entry.decl.callers.is_holders_of_power()
        {
            return Err(Refusal::new(
                core_checkin::words::OTHER_EFFECT,
                "direct-only program target origin or callers constraint no longer holds",
            ));
        }
    } else if !matches!(
        thawed_origin,
        crate::types::Origin::Nested {
            outer,
            carried: None,
            ..
        } if outer == meta.outer
    ) || read
        .tables
        .verbs
        .get(&held.verb)
        .is_some_and(|entry| entry.direct_only_in_program)
    {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "nested program target origin or direct-only constraint changed before confirmation",
        ));
    }
    crate::call::callers_admit(&verb.entry.decl, &verb.owner, &thawed_origin)?;
    if let Some(gate) = gate {
        if !crate::call::held_rows_stand(gate, read, held) {
            return Err(Refusal::new(
                crate::effect::words::ENVELOPE_CHANGED,
                "a named row of the program act changed before confirmation",
            ));
        }
        let check_actor = if meta.direct_only {
            ProvedActor::Person(live_proved)
        } else {
            held.actor.thaw()
        };
        let check_flight = Flight {
            call: held.call,
            row: verb.clone(),
            origin: thawed_origin,
            actor: check_actor,
            request: held.request,
            input: held.input.clone(),
            place: held.place,
            for_whom: held.for_whom,
            resumed: None,
            hold: None,
            clear: Vec::new(),
            waited: None,
            notes: Vec::new(),
            from_outer: FromOuter::of_row(&held.origin),
            heard: None,
            hooks_floor: None,
        };
        let (eff_place, eff_reach) =
            match crate::call::judge_flight_or_shortfall(gate, read, &check_flight, false) {
                Ok(checked) => (checked.input.place, checked.power.reach),
                Err(crate::call::required_power::JudgePowerOutcome::Shortfall(sf)) => {
                    (sf.effective_place, sf.reach)
                }
                Err(crate::call::required_power::JudgePowerOutcome::Refused(r)) => return Err(r),
                Err(crate::call::required_power::JudgePowerOutcome::Power(_)) => unreachable!(),
            };
        if eff_place != held.place
            || core_gate_read::opening::normalize_reach(eff_reach)
                != core_gate_read::opening::normalize_reach(slot.reach)
        {
            return Err(Refusal::new(
                core_checkin::words::OTHER_EFFECT,
                "the program target effective place no longer matches its opening",
            ));
        }
    }
    Ok(())
}

/// Extracts the actual authorizing `GrantId` produced by `ApproveAlways`:
/// - For personal `grant.give`: the fresh `GrantId` of the drafted/stored Grant.
/// - For expressly role-targeted `ROLE_POWER_CHANGE`: the requester's standing membership Grant
///   for that role covering the ask's reach (verified in `give::draft_and_verify`).
fn extract_actual_grant_for_answer(
    read: &ReadState,
    ask: &AskRow,
    grant_target: Option<&GrantChangeTarget>,
    acts: &[core_vault::SignedAct],
    batch: &Batch,
) -> Result<GrantId, Refusal> {
    if let Some(target) = grant_target
        && let core_gate_read::opening::GrantBeneficiary::Role(role) = &target.beneficiary
    {
        let is_rpc = if read.folded.rooted {
            acts.iter()
                .any(|a| a.body.kind == act_kinds::ROLE_POWER_CHANGE)
        } else {
            batch
                .wants
                .iter()
                .any(|w| matches!(w, Want::Put(d) if d.key.table == core_grant::rows::TABLE_GRANT && d.key.key.starts_with(b"role_power:")))
        };
        if is_rpc {
            let ask_reach = core_gate_read::opening::normalize_reach(ask.act.reach);
            let ask_chain = crate::judge::parent_chain_of(read, &ask.act.place)?;
            use core_grant::ReachRule;
            return read
                .folded
                .grant
                .standing_of(&Holder::person(ask.asker))
                .into_iter()
                .find(|g| {
                    !g.kind.is_proposal()
                        && g.role.as_ref() == Some(role)
                        && g.reach.reaches(&ask_reach, &ask_chain)
                })
                .map(|g| g.id)
                .ok_or_else(|| {
                    Refusal::new(
                        core_grant::words::UNKNOWN_GRANT,
                        "role-targeted ApproveAlways found no standing covering membership Grant",
                    )
                });
        }
    }
    extract_actual_grant(read.folded.rooted, acts, batch)
}

/// Extracts the actual GrantId produced by the `grant.give` draft/batch — never predicted.
pub(crate) fn extract_actual_grant(
    rooted: bool,
    acts: &[core_vault::SignedAct],
    batch: &Batch,
) -> Result<GrantId, Refusal> {
    if rooted {
        let give_act = acts
            .iter()
            .find(|a| a.body.kind == act_kinds::GIVE)
            .ok_or_else(|| {
                Refusal::new(
                    core_grant::words::UNKNOWN_GRANT,
                    "rooted ApproveAlways produced no signed grant.give act",
                )
            })?;
        return Ok(GrantId::of(&[&give_act.id().0.to_stored()]));
    }
    for want in &batch.wants {
        if let Want::Put(draft) = want
            && draft.key.table == TABLE_GRANT
        {
            let row = decode_grant_row(&draft.body)?;
            if let GrantRow::Vault { grant, .. } = row {
                return Ok(grant.id);
            }
        }
    }
    Err(Refusal::new(
        core_grant::words::UNKNOWN_GRANT,
        "one-machine ApproveAlways produced no Grant row",
    ))
}

fn decode_grant_row(body: &[u8]) -> Result<GrantRow, Refusal> {
    let invalid = || {
        Refusal::new(
            core_grant::words::PAYLOAD_UNREADABLE,
            "one-machine ApproveAlways Grant row did not decode",
        )
    };
    let (row, tail) = postcard::take_from_bytes::<GrantRow>(body).map_err(|_| invalid())?;
    if !tail.is_empty() {
        let (_, rest) =
            postcard::take_from_bytes::<BTreeMap<core_base::register::Name, Moment>>(tail)
                .map_err(|_| invalid())?;
        if !rest.is_empty() {
            return Err(invalid());
        }
    }
    Ok(row)
}

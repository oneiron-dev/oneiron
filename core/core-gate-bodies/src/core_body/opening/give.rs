//! `ApproveAlways` durable Grant change drafting and verification for missing-power answers.
//!
//! Common settlement point for durable answers:
//! - Default: personal ordinary `grant.give` for the single requester at the ask's effective reach
//!   naming only the exact missing power (`x.power.y` for registered act powers even from old
//!   `owner_open` request spellings; `verb.power` for ordinary powers). Never silently expands.
//! - Expressly Project-targeted personal answer: `grant.give` at that explicit covering Project
//!   reach, rechecked against the held actor and ask reach.
//! - Expressly Role-targeted answer for a validated act power (`x.power.y`): routed through the
//!   exact same Grant change as `grant.set_power` (`act_kinds::ROLE_POWER_CHANGE` /
//!   `RolePowerChange::give`) at Vault or Project reach, rechecked via `judge_act_power` that the
//!   resulting authority actually covers the held actor and place.
//! - Never writes any Setting row or mode row.

use crate::core_body::part_b;
use crate::types::{CoreAnswer, CoreFacts, CoreVerb, ReadState};
use core_base::register::{Name, Refusal};
use core_checkin::ask::AskRow;
use core_decls::grant::{GrantId, GrantKind, Holder, powers, roles};
use core_decls::setting::Value;
use core_gate_read::judge::{self, Power, ProvedActor};
use core_gate_read::opening::{GrantBeneficiary, GrantChangeTarget, normalize_reach};
use core_grant::access::TABLE_LAST_USE;
use core_grant::fold::{Give, GrantPart, act_kinds, payload};
use core_grant::judge::is_owner_grant;
use core_grant::rows::{GrantRow, TABLE_GRANT, apply_on_one_machine_with_authority};
use core_grant::{
    ActPowerContext, ActPowerDescriptor, ActPowerQuery, ActPowerRoute, ActPowerSource, Giver,
    Grant, GrantState, Reach, ReachRule, RolePowerCell, RolePowerChange, RoleTable, Verdict,
    is_valid_role_power_reach, judge_act_power, verb_of_act_power,
};
use core_pack_api::{ActContext, ActInput};
use core_people::{PersonId, PersonKind, SignerSeen, Standing, whom_signer_proves};
use core_rows::scope::{Axis, Moment};
use core_rows::store::{Batch, RowKey, View, Want};
use core_scope::ParentChain;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

/// Verified preflight witness for an `ApproveAlways` durable Grant change; only constructed after
/// all target-coverage, `grant.give` / `RolePowerChange` authority, standing, and rooted-signer
/// checks succeed.
pub(super) struct CheckedGive {
    giver: PersonId,
    requester: PersonId,
    requester_kind: PersonKind,
    power: Name,
    descriptor: Option<ActPowerDescriptor>,
    ask_reach: Reach,
    ask_chain: ParentChain,
    target: GrantChangeTarget,
    requires_owner: bool,
    give_verb: CoreVerb,
    power_judged: Power,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn preflight(
    read: &ReadState,
    facts: &CoreFacts<'_>,
    ask: &AskRow,
    giver: PersonId,
    power: Name,
    target: GrantChangeTarget,
    requires_owner: bool,
    actor: &ProvedActor,
) -> Result<CheckedGive, Refusal> {
    if giver == ask.asker {
        return Err(Refusal::new(
            core_grant::words::OWN_WIDENING,
            "nobody gives a Grant to themself",
        ));
    }
    if read.folded.people.standing(&ask.asker) == Some(Standing::Out) {
        return Err(Refusal::new(
            core_grant::words::NOT_STANDING,
            "the requester is no longer in the vault",
        ));
    }
    // Always settle onto the new exact power (`x.power.y`), even from old request spellings.
    let descriptor = read
        .folded
        .active_act_power_descriptors(&read.tables)
        .find(|d| {
            *d.branch_power() == power
                || d.legacy_key()
                    .and_then(core_grant::judge::setting_key_power)
                    .as_ref()
                    == Some(&power)
        });
    let power = descriptor
        .as_ref()
        .map_or(power, |d| d.branch_power().clone());

    let ask_reach = normalize_reach(ask.act.reach);
    let target_reach = normalize_reach(target.reach);
    let ask_chain = judge::parent_chain_of(read, &ask.act.place)?;
    if !target_reach.reaches(&ask_reach, &ask_chain) {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the durable Grant reach must cover the held act's effective place",
        ));
    }
    let target_place = match target_reach {
        Reach::Vault => core_vault::log::log_place(),
        Reach::At(place) => place,
    };
    let target_chain = judge::parent_chain_of(read, &target_place)?;
    let is_project_scope = matches!(
        target_reach,
        Reach::At(p)
            if matches!(p.project, Axis::One(_))
                && p.facet == Axis::Whole
                && p.relationship == Axis::Whole
    );
    if target_reach != ask_reach && !is_project_scope {
        let role_vault =
            matches!(target.beneficiary, GrantBeneficiary::Role(_)) && target_reach == Reach::Vault;
        if !role_vault {
            return Err(Refusal::new(
                core_checkin::words::OTHER_EFFECT,
                "a wider durable Grant reach must be an explicit Project scope covering the act",
            ));
        }
    }

    let give_verb = grant_give_verb()?;
    judge::copy_may_act(read, &give_verb.decl)?;
    let power_judged = judge::judge_power_under(
        read,
        &give_verb.decl,
        &powers::GIVE,
        target_reach,
        actor,
        None,
        &target_place,
    )?;
    if power_judged.is_proposal_grant() {
        return Err(Refusal::new(
            core_grant::words::MISSING_POWER,
            "a proposal-only grant.give grant cannot authorize ApproveAlways",
        ));
    }

    match &target.beneficiary {
        GrantBeneficiary::Person(person) => {
            if *person != ask.asker {
                return Err(Refusal::new(
                    core_checkin::words::OTHER_EFFECT,
                    "a personal durable Grant must name the ask's requester",
                ));
            }
        }
        GrantBeneficiary::Role(role) => {
            if *role == roles::OWNER {
                return Err(Refusal::new(
                    core_grant::words::OWNER_ONLY,
                    "ApproveAlways cannot target the Owner role",
                ));
            }
            if verb_of_act_power(&power).is_some() && !is_valid_role_power_reach(&target_reach) {
                return Err(Refusal::new(
                    core_checkin::words::OTHER_EFFECT,
                    "a role-targeted act-power answer requires Vault or Project reach",
                ));
            }
            let table = RoleTable::read(&power_judged.role_table)?;
            if table.powers_of(role).is_none() {
                return Err(Refusal::new(
                    core_grant::words::UNKNOWN_ROLE,
                    format!("the role table has no role {role}"),
                ));
            }
            let asker_holds_role = read
                .folded
                .grant
                .standing_of(&Holder::person(ask.asker))
                .into_iter()
                .any(|g| {
                    !g.kind.is_proposal()
                        && g.role.as_ref() == Some(role)
                        && g.kind.ends().is_none_or(|end| facts.times.authority < end)
                        && g.reach.reaches(&ask_reach, &ask_chain)
                        && g.reach.reaches(&target_reach, &target_chain)
                });
            if !asker_holds_role {
                return Err(Refusal::new(
                    core_checkin::words::OTHER_EFFECT,
                    format!("the requester does not hold role {role} covering this act and reach"),
                ));
            }
            // Role-targeted durable Grant requires actual role-assignment authority too.
            let assign_judged = judge::judge_power_under(
                read,
                &give_verb.decl,
                &powers::ASSIGN_ROLE,
                target_reach,
                actor,
                None,
                &target_place,
            )?;
            if assign_judged.is_proposal_grant() {
                return Err(Refusal::new(
                    core_grant::words::MISSING_POWER,
                    "a proposal-only grant.assign_role grant cannot authorize role-targeted ApproveAlways",
                ));
            }
        }
    }

    if requires_owner {
        if !has_standing_owner_grant(&read.folded.grant, giver) {
            return Err(Refusal::new(
                core_grant::words::OWNER_ONLY,
                "the answering Owner has no standing Owner Grant to parent the Grant change",
            ));
        }
    } else {
        // Non-Owner holder answering a non-risky missing power must hold the power itself to pass on.
        let target_power_judged = judge::judge_power_under(
            read,
            &give_verb.decl,
            &power,
            target_reach,
            actor,
            None,
            &target_place,
        )?;
        if target_power_judged.is_proposal_grant() {
            return Err(Refusal::new(
                core_grant::words::MISSING_POWER,
                "a proposal-only grant cannot pass on authority in ApproveAlways",
            ));
        }
    }
    if facts.folded.rooted {
        verify_rooted_signer(read, facts, giver, actor)?;
    }
    Ok(CheckedGive {
        giver,
        requester: ask.asker,
        requester_kind: ask.asker_kind,
        power,
        descriptor,
        ask_reach,
        ask_chain,
        target: GrantChangeTarget {
            beneficiary: target.beneficiary,
            reach: target_reach,
        },
        requires_owner,
        give_verb,
        power_judged,
    })
}

/// Common settlement point for the durable Grant change on `ApproveAlways`.
pub(super) fn draft_and_verify(
    read: &ReadState,
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    checked: &CheckedGive,
) -> Result<CoreAnswer, Refusal> {
    if let GrantBeneficiary::Role(role) = &checked.target.beneficiary
        && verb_of_act_power(&checked.power).is_some()
    {
        return draft_and_verify_role_power_change(read, cx, view, facts, checked, role);
    }

    let grant_id = GrantId::of(&[&part_b::act_id(cx).to_stored()]);
    if read.folded.grant.grant(&grant_id).is_some() {
        return Err(Refusal::new(
            core_checkin::words::ALREADY_SETTLED,
            "ApproveAlways must draft a fresh, separate Grant",
        ));
    }
    let give = match &checked.target.beneficiary {
        GrantBeneficiary::Person(person) => Give::new(
            Holder::person(*person),
            None,
            BTreeSet::from([checked.power.clone()]),
            checked.target.reach,
            GrantKind::Ordinary,
        ),
        GrantBeneficiary::Role(role) => Give::new(
            Holder::person(checked.requester),
            Some(role.clone()),
            BTreeSet::from([checked.power.clone()]),
            checked.target.reach,
            GrantKind::Ordinary,
        ),
    };
    let frame = ActInput {
        args: postcard::to_allocvec(&give).expect("Give encodes"),
        ..ActInput::default()
    }
    .encode();
    let mut give_cx = cx.clone();
    give_cx
        .settings
        .entry(core_grant::KEY_ROLE_TABLE)
        .or_insert_with(|| checked.power_judged.role_table.clone());
    let answer = (checked.give_verb.run)(&give_cx, view, &frame, facts)?;
    if facts.folded.rooted {
        verify_rooted_answer(read, cx, view, facts, checked, grant_id, &answer)?;
    } else {
        verify_one_machine_answer(read, cx, view, facts, checked, grant_id, &give, &answer)?;
    }
    Ok(answer)
}

/// Routes an expressly role-targeted `ApproveAlways` for an act power (`x.power.y`) through the
/// exact same Grant change as `grant.set_power` (`act_kinds::ROLE_POWER_CHANGE`), and rechecks
/// via `judge_act_power` that the resulting authority covers the held actor and ask reach.
fn draft_and_verify_role_power_change(
    read: &ReadState,
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    checked: &CheckedGive,
    role: &Name,
) -> Result<CoreAnswer, Refusal> {
    let cell = RolePowerCell::new(role.clone(), checked.power.clone(), checked.target.reach)?;
    let heads = read.folded.grant.role_power_heads(&cell, None);
    let change = RolePowerChange::give(
        role.clone(),
        checked.power.clone(),
        checked.target.reach,
        heads,
    )?;
    let bytes = payload(&change);
    let mut give_cx = cx.clone();
    give_cx
        .settings
        .entry(core_grant::KEY_ROLE_TABLE)
        .or_insert_with(|| checked.power_judged.role_table.clone());
    let answer = part_b::grant::grant_act(
        &give_cx,
        view,
        facts,
        act_kinds::ROLE_POWER_CHANGE,
        bytes.clone(),
        &checked.target.reach,
    )?;
    if facts.folded.rooted {
        if !answer.batch.wants.is_empty() || answer.acts.len() != 1 {
            return Err(Refusal::new(
                core_grant::words::PAYLOAD_UNREADABLE,
                "rooted role-targeted ApproveAlways must draft exactly one RolePowerChange act",
            ));
        }
        if answer.acts[0].kind != act_kinds::ROLE_POWER_CHANGE {
            return Err(Refusal::new(
                core_grant::words::PAYLOAD_UNREADABLE,
                "rooted role-targeted ApproveAlways must draft grant.act.role_power_change",
            ));
        }
    } else if !answer.acts.is_empty() {
        return Err(Refusal::new(
            core_grant::words::PAYLOAD_UNREADABLE,
            "one-machine role-targeted ApproveAlways must not draft signed acts",
        ));
    }

    let (next, _) = apply_on_one_machine_with_authority(
        view,
        &read.folded.grant,
        Some(checked.giver),
        &act_kinds::ROLE_POWER_CHANGE,
        &bytes,
        part_b::act_id(cx),
        cx.at,
        facts.times.authority,
        &read.folded.people,
        &checked.power_judged.role_table,
        &checked.power_judged.chain,
        &core_vault::log::log_place(),
    )?;
    verify_role_power_covers_requester(read, facts, checked, role, &next)?;
    Ok(answer)
}

fn verify_role_power_covers_requester(
    read: &ReadState,
    facts: &CoreFacts<'_>,
    checked: &CheckedGive,
    role: &Name,
    next: &GrantPart,
) -> Result<(), Refusal> {
    let desc = checked.descriptor.as_ref().ok_or_else(|| {
        Refusal::new(
            core_grant::words::MISSING_POWER,
            format!("{} is not an active registered act power", checked.power),
        )
    })?;
    let people = people_for_access_check(read, checked);
    let table = RoleTable::read(&checked.power_judged.role_table);
    let query = ActPowerQuery {
        descriptor: desc,
        holder: Holder::person(checked.requester),
        reach: &checked.ask_reach,
        chain: &checked.ask_chain,
        route: ActPowerRoute::Direct {
            direct_owner_eligible: false,
            machine_reach: core_grant::AgentReach::Acts,
            run_grants: None,
        },
        context: ActPowerContext::Live {
            authority_now: facts.times.authority,
            recording_now: facts.times.recording,
            pause_after: &Value::Absent,
            last_use_of: &|_| None,
        },
        role_presets: Some(read.verbs.role_presets()),
    };
    let mut next_folded = (*read.folded).clone();
    next_folded.grant = next.clone().into();
    if let Cow::Owned(updated_people) = people {
        next_folded.people = updated_people.into();
    }
    let effective =
        judge::grant_with_max_hops_folded(&next_folded, &facts.tables.keys, &checked.ask_chain);
    let allowed = judge_act_power(
        &effective,
        &next_folded.people,
        table.as_ref(),
        &query,
        true,
        None,
    )
    .into_result()
    .map_err(|_| {
        Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            format!(
                "role power change for {role} does not cover the requester at the held act's place"
            ),
        )
    })?;
    let covered_by_role = !allowed.proposal_only
        && allowed.sources.iter().any(|s| {
            matches!(
                s,
                ActPowerSource::Role { role: r, .. } if r == role
            )
        });
    if !covered_by_role {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            format!(
                "role power change for {role} did not authorize the requester at the held act's place"
            ),
        ));
    }
    Ok(())
}

fn grant_give_verb() -> Result<CoreVerb, Refusal> {
    part_b::grant::verbs()
        .into_iter()
        .find(|v| v.decl.name == part_b::grant::GIVE)
        .ok_or_else(|| Refusal::new(core_checkin::words::OTHER_ACT, "grant.give verb missing"))
}

fn has_standing_owner_grant(part: &GrantPart, owner: PersonId) -> bool {
    part.standing_of(&Holder::person(owner))
        .into_iter()
        .any(is_owner_grant)
}

fn verify_rooted_signer(
    read: &ReadState,
    facts: &CoreFacts<'_>,
    giver: PersonId,
    actor: &ProvedActor,
) -> Result<(), Refusal> {
    let Some(signer) = facts.signer else {
        return Ok(());
    };
    if whom_signer_proves(
        &read.folded.people,
        &read.folded.rooting(),
        &SignerSeen::key_now(signer),
    )
    .is_some_and(|proves| proves.person == giver)
    {
        return Ok(());
    }
    if signer_matches_proved_fallback(read, signer, actor) {
        return Ok(());
    }
    Err(Refusal::new(
        core_grant::words::SIGNER_UNKNOWN,
        "the signing key does not speak for the answering holder",
    ))
}

fn signer_matches_proved_fallback(
    read: &ReadState,
    signer: core_secret::PublicKey,
    actor: &ProvedActor,
) -> bool {
    let ProvedActor::Person(proved) = actor else {
        return false;
    };
    let kit_signer = matches!(
        proved.kind,
        core_people::ProofKind::Key {
            key,
            class: core_people::KeyClass::RecoveryRoot,
        } if key == signer
    );
    let machine_sign_in = proved.kind == core_people::ProofKind::SignIn
        && read.folded.people.key_record(&signer).is_none()
        && read
            .folded
            .machine
            .machine_of_key(&signer)
            .is_some_and(|m| read.folded.machine.is_in(&m));
    kit_signer || machine_sign_in
}

fn verify_rooted_answer(
    read: &ReadState,
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    checked: &CheckedGive,
    grant_id: GrantId,
    answer: &CoreAnswer,
) -> Result<(), Refusal> {
    if !answer.batch.wants.is_empty() || answer.acts.len() != 1 {
        return Err(Refusal::new(
            core_grant::words::PAYLOAD_UNREADABLE,
            "rooted ApproveAlways must draft exactly one Give act and no rows",
        ));
    }
    let draft = &answer.acts[0];
    if draft.kind != act_kinds::GIVE {
        return Err(Refusal::new(
            core_grant::words::PAYLOAD_UNREADABLE,
            "rooted ApproveAlways must draft grant.give",
        ));
    }
    let drafted: Give = postcard::from_bytes(&draft.payload).map_err(|_| {
        Refusal::new(
            core_grant::words::PAYLOAD_UNREADABLE,
            "drafted Give payload failed to decode",
        )
    })?;
    check_give_shape(checked, &drafted)?;
    let (next, _) = apply_on_one_machine_with_authority(
        view,
        &read.folded.grant,
        Some(checked.giver),
        &act_kinds::GIVE,
        &draft.payload,
        part_b::act_id(cx),
        cx.at,
        facts.times.authority,
        &read.folded.people,
        &checked.power_judged.role_table,
        &part_b::chain_of(&checked.target.reach),
        &core_vault::log::log_place(),
    )?;
    let (grant, state) = next.grant(&grant_id).ok_or_else(|| {
        Refusal::new(
            core_grant::words::UNKNOWN_GRANT,
            "simulated Give did not produce the expected fresh Grant",
        )
    })?;
    verify_exact_power_grant(read, facts, checked, grant, state, &next)
}

#[allow(clippy::too_many_arguments)]
fn verify_one_machine_answer(
    read: &ReadState,
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    checked: &CheckedGive,
    grant_id: GrantId,
    base_give: &Give,
    answer: &CoreAnswer,
) -> Result<(), Refusal> {
    if !answer.acts.is_empty() {
        return Err(Refusal::new(
            core_grant::words::PAYLOAD_UNREADABLE,
            "one-machine ApproveAlways must not draft signed acts",
        ));
    }
    let grant_key = RowKey::by_id(TABLE_GRANT, grant_id.0);
    let (grant, state) = find_one_machine_grant_row(&answer.batch, &grant_key)?;
    let resolved = Give {
        kind: grant.kind,
        ..base_give.clone()
    };
    check_give_shape(checked, &resolved)?;
    let (next, _) = apply_on_one_machine_with_authority(
        view,
        &read.folded.grant,
        Some(checked.giver),
        &act_kinds::GIVE,
        &payload(&resolved),
        part_b::act_id(cx),
        cx.at,
        facts.times.authority,
        &read.folded.people,
        &checked.power_judged.role_table,
        &part_b::chain_of(&checked.target.reach),
        &core_vault::log::log_place(),
    )?;
    if next.grant(&grant_id) != Some((&grant, state)) {
        return Err(Refusal::new(
            core_grant::words::UNKNOWN_GRANT,
            "one-machine Grant row disagreed with Grant fold",
        ));
    }
    verify_exact_power_grant(read, facts, checked, &grant, state, &next)
}

fn find_one_machine_grant_row(
    batch: &Batch,
    grant_key: &RowKey,
) -> Result<(Grant, GrantState), Refusal> {
    let mut found = None;
    for want in &batch.wants {
        let Want::Put(draft) = want else {
            return Err(Refusal::new(
                core_grant::words::PAYLOAD_UNREADABLE,
                "one-machine ApproveAlways must only put Grant rows",
            ));
        };
        if draft.key.table != TABLE_GRANT && draft.key.table != TABLE_LAST_USE {
            return Err(Refusal::new(
                core_grant::words::PAYLOAD_UNREADABLE,
                "one-machine ApproveAlways must never write Setting or non-Grant rows",
            ));
        }
        if &draft.key == grant_key {
            found = Some(decode_one_machine_grant_row(&draft.body)?);
        }
    }
    let Some(GrantRow::Vault { grant, state }) = found else {
        return Err(Refusal::new(
            core_grant::words::UNKNOWN_GRANT,
            "one-machine ApproveAlways did not put the fresh Grant row",
        ));
    };
    Ok((grant, state))
}

fn decode_one_machine_grant_row(body: &[u8]) -> Result<GrantRow, Refusal> {
    let invalid = || {
        Refusal::new(
            core_grant::words::PAYLOAD_UNREADABLE,
            "one-machine Grant row did not decode",
        )
    };
    let (row, tail) = postcard::take_from_bytes::<GrantRow>(body).map_err(|_| invalid())?;
    if !tail.is_empty() {
        let (_, rest) =
            postcard::take_from_bytes::<BTreeMap<Name, Moment>>(tail).map_err(|_| invalid())?;
        if !rest.is_empty() {
            return Err(invalid());
        }
    }
    Ok(row)
}

fn expected_role(target: &GrantChangeTarget) -> Option<Name> {
    match &target.beneficiary {
        GrantBeneficiary::Person(_) => None,
        GrantBeneficiary::Role(role) => Some(role.clone()),
    }
}

fn check_give_shape(checked: &CheckedGive, give: &Give) -> Result<(), Refusal> {
    let valid = give.holder == Holder::person(checked.requester)
        && give.role == expected_role(&checked.target)
        && give.powers.len() == 1
        && give.powers.contains(&checked.power)
        && give.reach == checked.target.reach
        && give.line_maxima.is_empty()
        && give.widens.is_none()
        && matches!(
            give.kind,
            GrantKind::Ordinary | GrantKind::OrdinaryEnding { .. }
        );
    if !valid {
        return Err(Refusal::new(
            core_grant::words::PAYLOAD_UNREADABLE,
            "ApproveAlways Give shape violated single-power ordinary Grant bounds",
        ));
    }
    Ok(())
}

fn people_for_access_check<'a>(
    read: &'a ReadState,
    checked: &CheckedGive,
) -> Cow<'a, core_people::PeoplePart> {
    if read.folded.people.is_in(&checked.requester) {
        Cow::Borrowed(&read.folded.people)
    } else {
        let mut people = core_people::PeoplePart::clone(&read.folded.people);
        people.admit(checked.requester, checked.requester_kind);
        Cow::Owned(people)
    }
}

fn verify_exact_power_grant(
    read: &ReadState,
    facts: &CoreFacts<'_>,
    checked: &CheckedGive,
    grant: &Grant,
    state: GrantState,
    next: &GrantPart,
) -> Result<(), Refusal> {
    let people = people_for_access_check(read, checked);
    let parent_ok = if checked.requires_owner {
        grant.parent.is_some_and(|parent_id| {
            read.folded
                .grant
                .standing_of(&Holder::person(checked.giver))
                .into_iter()
                .any(|own| is_owner_grant(own) && own.id == parent_id)
        })
    } else {
        grant.parent.is_some()
    };
    let table = RoleTable::read(&checked.power_judged.role_table);
    let mut next_folded = (*read.folded).clone();
    next_folded.grant = next.clone().into();
    if let Cow::Owned(updated_people) = people {
        next_folded.people = updated_people.into();
    }
    let grants_power = if let Some(desc) = &checked.descriptor {
        let query = ActPowerQuery {
            descriptor: desc,
            holder: Holder::person(checked.requester),
            reach: &checked.ask_reach,
            chain: &checked.ask_chain,
            route: ActPowerRoute::Direct {
                direct_owner_eligible: false,
                machine_reach: core_grant::AgentReach::Acts,
                run_grants: None,
            },
            context: ActPowerContext::Live {
                authority_now: facts.times.authority,
                recording_now: facts.times.recording,
                pause_after: &Value::Absent,
                last_use_of: &|_| None,
            },
            role_presets: Some(read.verbs.role_presets()),
        };
        let effective =
            judge::grant_with_max_hops_folded(&next_folded, &facts.tables.keys, &checked.ask_chain);
        matches!(
            judge_act_power(&effective, &next_folded.people, table.as_ref(), &query, true, None),
            core_grant::ActPowerJudgement::Allowed(a)
                if !a.proposal_only
                    && a.sources
                        .iter()
                        .any(|s| s.grant_id() == grant.id)
        )
    } else {
        let verdict = judge::judge_with_table_max_hops_folded(
            &next_folded,
            &facts.tables.keys,
            &Holder::person(checked.requester),
            &checked.power,
            &checked.ask_reach,
            table.as_ref(),
            &checked.ask_chain,
            facts.times.authority,
        );
        matches!(
            verdict,
            Verdict::Yes(a) if a.under.iter().any(|u| u.basis.grant() == Some(grant.id))
        )
    };
    let ok = state == GrantState::Standing
        && grant.holder == Holder::person(checked.requester)
        && grant.giver == Giver::Person(checked.giver)
        && parent_ok
        && grant.role == expected_role(&checked.target)
        && grant.powers.len() == 1
        && grant.powers.contains(&checked.power)
        && grant.reach == checked.target.reach
        && grant.line_maxima.is_empty()
        && grant.narrowings.is_empty()
        && !grant.kind.is_delegate()
        && grants_power;
    if !ok {
        return Err(Refusal::new(
            core_grant::words::OWNER_ONLY,
            "drafted ApproveAlways Grant failed exact-power giver, parent, or reach rules",
        ));
    }
    Ok(())
}

//! `ApproveAlways` Grant drafting and Owner-access verification for opening answers.
//!
//! Drafts a fresh, separate ordinary `grant.give` for the single requester at the fixed normalized
//! reach naming only `setting_key_power(K)`, through the very same `grant.give` body (`kind_at_give`
//! and `grant_act`) used on rooted and one-machine stores, and verifies actual giver, parent, and
//! key under Owner-access rules. Never writes any Setting row.

use crate::core_body::part_b;
use crate::types::{CoreAnswer, CoreFacts, CoreVerb, ReadState};
use core_base::register::{Name, Refusal};
use core_checkin::ask::AskRow;
use core_decls::grant::{GrantId, GrantKind, Holder, owner_open_key, powers};
use core_decls::setting::Value;
use core_gate_read::judge::{self, Power, ProvedActor};
use core_grant::access::TABLE_LAST_USE;
use core_grant::fold::{Give, GrantPart, act_kinds, payload};
use core_grant::judge::{
    OwnerAccessIn, is_owner_grant, owner_grants_naming, setting_key_power, setting_keys_named,
};
use core_grant::rows::{GrantRow, TABLE_GRANT, apply_on_one_machine_with_authority};
use core_grant::{Giver, Grant, GrantState, Reach};
use core_pack_api::{ActContext, ActInput};
use core_people::{PersonId, PersonKind, SignerSeen, Standing, whom_signer_proves};
use core_rows::scope::Moment;
use core_rows::store::{Batch, RowKey, View, Want};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

/// Verified preflight witness for an `ApproveAlways` Give; only constructed after all `grant.give`
/// policies, standing, and rooted-signer checks succeed.
pub(super) struct CheckedGive {
    owner: PersonId,
    requester: PersonId,
    requester_kind: PersonKind,
    key: Name,
    power: Name,
    reach: Reach,
    give_verb: CoreVerb,
    power_judged: Power,
}

pub(super) fn preflight(
    read: &ReadState,
    facts: &CoreFacts<'_>,
    ask: &AskRow,
    owner: PersonId,
    key: &Name,
    reach: Reach,
    actor: &ProvedActor,
) -> Result<CheckedGive, Refusal> {
    if owner == ask.asker {
        return Err(Refusal::new(
            core_grant::words::OWN_WIDENING,
            "nobody gives an opening Grant to themself",
        ));
    }
    if read.folded.people.standing(&ask.asker) == Some(Standing::Out) {
        return Err(Refusal::new(
            core_grant::words::NOT_STANDING,
            "the opening requester is no longer in the vault",
        ));
    }
    let power = setting_key_power(key).ok_or_else(|| {
        Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "this Setting key has no valid setting.key.<K> Grant power",
        )
    })?;
    let give_verb = grant_give_verb()?;
    judge::copy_may_act(read, &give_verb.decl)?;
    let power_judged = judge::judge_power_under(
        read,
        &give_verb.decl,
        &powers::GIVE,
        reach,
        actor,
        None,
        &ask.act.place,
    )?;
    if !has_standing_owner_grant(&read.folded.grant, owner) {
        return Err(Refusal::new(
            core_grant::words::OWNER_ONLY,
            "the answering Owner has no standing Owner Grant to parent the Give",
        ));
    }
    if facts.folded.rooted {
        verify_rooted_signer(read, facts, owner, actor)?;
    }
    Ok(CheckedGive {
        owner,
        requester: ask.asker,
        requester_kind: ask.asker_kind,
        key: key.clone(),
        power,
        reach,
        give_verb,
        power_judged,
    })
}

pub(super) fn draft_and_verify(
    read: &ReadState,
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    checked: &CheckedGive,
) -> Result<CoreAnswer, Refusal> {
    let grant_id = GrantId::of(&[&part_b::act_id(cx).to_stored()]);
    if read.folded.grant.grant(&grant_id).is_some() {
        return Err(Refusal::new(
            core_checkin::words::ALREADY_SETTLED,
            "ApproveAlways must draft a fresh, separate Grant",
        ));
    }
    let give = Give::new(
        Holder::person(checked.requester),
        None,
        BTreeSet::from([checked.power.clone()]),
        checked.reach,
        GrantKind::Ordinary,
    );
    let frame = ActInput {
        args: postcard::to_allocvec(&give).expect("Give encodes"),
        ..ActInput::default()
    }
    .encode();
    let answer = (checked.give_verb.run)(cx, view, &frame, facts)?;
    if facts.folded.rooted {
        verify_rooted_answer(read, cx, view, facts, checked, grant_id, &answer)?;
    } else {
        verify_one_machine_answer(read, cx, view, facts, checked, grant_id, &give, &answer)?;
    }
    Ok(answer)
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
    owner: PersonId,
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
    .is_some_and(|proves| proves.person == owner)
    {
        return Ok(());
    }
    if signer_matches_proved_fallback(read, signer, actor) {
        return Ok(());
    }
    Err(Refusal::new(
        core_grant::words::SIGNER_UNKNOWN,
        "the signing key does not speak for the answering Owner",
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
        Some(checked.owner),
        &act_kinds::GIVE,
        &draft.payload,
        part_b::act_id(cx),
        cx.at,
        facts.times.authority,
        &read.folded.people,
        &checked.power_judged.role_table,
        &part_b::chain_of(&checked.reach),
        &core_vault::log::log_place(),
    )?;
    let (grant, state) = next.grant(&grant_id).ok_or_else(|| {
        Refusal::new(
            core_grant::words::UNKNOWN_GRANT,
            "simulated Give did not produce the expected fresh Grant",
        )
    })?;
    verify_owner_access_grant(read, facts, checked, grant, state, &next)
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
        Some(checked.owner),
        &act_kinds::GIVE,
        &payload(&resolved),
        part_b::act_id(cx),
        cx.at,
        facts.times.authority,
        &read.folded.people,
        &checked.power_judged.role_table,
        &part_b::chain_of(&checked.reach),
        &core_vault::log::log_place(),
    )?;
    if next.grant(&grant_id) != Some((&grant, state)) {
        return Err(Refusal::new(
            core_grant::words::UNKNOWN_GRANT,
            "one-machine Grant row disagreed with Grant fold",
        ));
    }
    verify_owner_access_grant(read, facts, checked, &grant, state, &next)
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

fn check_give_shape(checked: &CheckedGive, give: &Give) -> Result<(), Refusal> {
    let valid = give.holder == Holder::person(checked.requester)
        && give.role.is_none()
        && give.powers.len() == 1
        && give.powers.contains(&checked.power)
        && give.reach == checked.reach
        && give.line_maxima.is_empty()
        && give.widens.is_none()
        && matches!(
            give.kind,
            GrantKind::Ordinary | GrantKind::OrdinaryEnding { .. }
        );
    if !valid {
        return Err(Refusal::new(
            core_grant::words::PAYLOAD_UNREADABLE,
            "ApproveAlways Give shape violated single-key ordinary Grant bounds",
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
        let mut people = read.folded.people.clone();
        people.admit(checked.requester, checked.requester_kind);
        Cow::Owned(people)
    }
}

fn verify_owner_access_grant(
    read: &ReadState,
    facts: &CoreFacts<'_>,
    checked: &CheckedGive,
    grant: &Grant,
    state: GrantState,
    next: &GrantPart,
) -> Result<(), Refusal> {
    let people = people_for_access_check(read, checked);
    let parent_is_live_owner = grant.parent.is_some_and(|parent_id| {
        read.folded
            .grant
            .standing_of(&Holder::person(checked.owner))
            .into_iter()
            .any(|own| is_owner_grant(own) && own.id == parent_id)
    });
    let keys_named = setting_keys_named(grant);
    let named_ids = owner_grants_naming(
        &Holder::person(checked.requester),
        &checked.key,
        &checked.reach,
        next,
        &people,
        &checked.power_judged.chain,
        facts.times.authority,
    );
    let ok = state == GrantState::Standing
        && grant.holder == Holder::person(checked.requester)
        && grant.giver == Giver::Person(checked.owner)
        && parent_is_live_owner
        && grant.role.is_none()
        && grant.powers.len() == 1
        && grant.powers.contains(&checked.power)
        && keys_named.as_slice() == [checked.key.clone()]
        && grant.reach == checked.reach
        && grant.line_maxima.is_empty()
        && grant.narrowings.is_empty()
        && !grant.kind.is_delegate()
        && named_ids.contains(&grant.id);
    if !ok {
        return Err(Refusal::new(
            core_grant::words::OWNER_ONLY,
            "drafted ApproveAlways Grant failed Owner-access giver, parent, or key rules",
        ));
    }
    verify_named_owner_access(&people, facts, checked, grant.id, next)
}

fn verify_named_owner_access(
    people: &core_people::PeoplePart,
    facts: &CoreFacts<'_>,
    checked: &CheckedGive,
    grant_id: GrantId,
    next: &GrantPart,
) -> Result<(), Refusal> {
    let Some(verb) = verb_of_owner_open_key(&checked.key) else {
        return Ok(());
    };
    let input = OwnerAccessIn {
        caller: Some(checked.requester),
        direct_eligible: false,
        verb: &verb,
        at: &checked.reach,
        grants: next,
        people,
        chain: &checked.power_judged.chain,
        authority_now: facts.times.authority,
        recording_now: facts.times.recording,
        pause_after: &Value::Absent,
        setting_open: false,
    };
    if !input.named_candidate(grant_id, |_| None) {
        return Err(Refusal::new(
            core_grant::words::OWNER_ONLY,
            "drafted ApproveAlways Grant did not open Owner-access as Named for the requester",
        ));
    }
    Ok(())
}

fn verb_of_owner_open_key(key: &Name) -> Option<Name> {
    let (first, rest) = key.as_str().split_once(".owner_open.")?;
    let verb = Name::parse(&format!("{first}.{rest}")).ok()?;
    (owner_open_key(verb.as_str()).as_ref() == Some(key)).then_some(verb)
}

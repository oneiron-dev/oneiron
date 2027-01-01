//! Fold rule and single-use consumption of signed Check-in once-yes approvals (`checkin.once_yes`).
//!
//! Every machine folds `checkin.once_yes` into `Folded::once_yes` using only verified authority-log
//! state at the act's parents, and each counted once-yes authorizes at most ONE matching bound
//! target act whose ancestors include that once-yes.

use super::{
    KIND_NOT_OWNED, PowerOf, act_at, ancestors_of_act, direct_signer, historical_act_power,
    in_the_rooting, owner_at, owner_grade_at, project_chain_at, sign_in_changes_risky_settings,
    signer_proves, sudo_mark_stands_in,
};
use crate::folded::{FoldContext, Folded};
use crate::opening::{OnceTarget, normalize_reach};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::CountedOnceYes;
use core_decls::grant::{PactEndKind, act_power_name, owner_open_key};
use core_decls::setting::SetBy;
use core_grant::fold::act_kinds as grant_kinds;
use core_grant::{Reach, ReachRule};
use core_people::PersonId;
use core_rows::store::View;
use core_scope::ParentChain;
use core_vault::{ActId, SignedAct};
use std::collections::BTreeSet;

/// Folds a signed Check-in act (`checkin.once_yes`) into `f.once_yes`.
pub(super) fn fold_checkin(
    f: &mut Folded,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
) -> Result<(), Refusal> {
    if act.body.kind != core_checkin::ACT_ONCE_YES {
        return Err(Refusal::new(
            KIND_NOT_OWNED,
            format!("no rule for check-in signed act {}", act.body.kind),
        ));
    }
    let proves = signer_proves(f, act).ok_or_else(|| {
        Refusal::new(
            core_grant::words::SIGNER_UNKNOWN,
            "the signer of this once-yes does not prove a standing person",
        )
    })?;
    let (once, rest) = postcard::take_from_bytes::<core_checkin::OnceYes>(&act.body.payload)
        .map_err(|_| {
            Refusal::new(
                core_checkin::words::UNREADABLE,
                "the once-yes payload does not decode",
            )
        })?;
    if !rest.is_empty() {
        return Err(Refusal::new(
            core_checkin::words::UNREADABLE,
            "the once-yes payload carries trailing bytes",
        ));
    }
    if normalize_reach(once.reach) != once.reach {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the once-yes reach is not normalized",
        ));
    }
    if !f.people.is_in(&once.requester) {
        return Err(Refusal::new(
            core_grant::words::NOT_STANDING,
            "the once-yes requester is not standing in the vault",
        ));
    }
    let approver = proves.person;
    let is_owner_grade = owner_grade_at(f, act, &proves);
    let approver_step_up = is_owner_grade
        && (in_the_rooting(f, act)
            || sign_in_changes_risky_settings(&f.setting, &cx.tables.keys)
            || sudo_mark_stands_in(f, cx, act, approver)
            || core_people::asks_more_than_a_sign_in(&f.rooting(), proves.how()).is_ok());
    // A joining peer can fold the log before its pack catalogue arrives.
    // Until the verb is known only the shape of its power can be checked.
    let desc = f.act_power_descriptor(cx.tables, &once.verb);
    let matches_branch = desc
        .as_ref()
        .is_some_and(|d| *d.branch_power() == once.power);
    if once.opening_key.is_some()
        || act_power_name(once.verb.as_str()).as_ref() == Some(&once.power)
        || matches_branch
    {
        if !is_owner_grade {
            let message = if once.opening_key.is_some() {
                "an opening once-yes requires a live Owner proved at owner grade"
            } else {
                "an act-power once-yes requires a live Owner proved at owner grade"
            };
            return Err(Refusal::new(core_people::words::NOT_OWNER_GRADE, message));
        }
        if !approver_step_up {
            core_people::asks_more_than_a_sign_in(&f.rooting(), proves.how())?;
        }
        check_opening_approver_identity(f, act, &proves, &once)?;
        if let Some(key) = &once.opening_key {
            let ancestors = ancestors_of_act(&f.values.ancestry, act);
            if !valid_opening_key_for_once_yes(f, &cx.tables.keys, &once.verb, key, &ancestors)
                || core_grant::judge::setting_key_power(key).as_ref() != Some(&once.power)
            {
                return Err(Refusal::new(
                    core_checkin::words::OTHER_EFFECT,
                    "the once-yes opening key does not pair with a risky owner_open key",
                ));
            }
        } else if cx.tables.verbs.get(&once.verb).is_some() && !matches_branch {
            return Err(Refusal::new(
                core_checkin::words::OTHER_EFFECT,
                "the once-yes power does not match an active declared act power for this verb",
            ));
        }
    } else {
        if once.program || approver == once.requester {
            return Err(Refusal::new(
                core_checkin::words::OWN_ASK,
                "nobody signs an ordinary once-yes for themself",
            ));
        }
        if !is_owner_grade {
            let chain = project_chain_at(view, f, Some(once.reach));
            if !holder_may_approve_ordinary(f, act, approver, &once.power, &once.reach, &chain)
                && !approver_has_power(f, act, desc.as_ref(), approver, &once.reach, &chain)
            {
                return Err(Refusal::new(
                    core_checkin::words::ANSWERER_WOULD_ASK,
                    "the signer of this once-yes does not hold authority for the approved power",
                ));
            }
        }
    }
    f.once_yes
        .record(act.id().0, approver, is_owner_grade, approver_step_up, once)
}

fn approver_has_power(
    authority: &Folded,
    act: &SignedAct,
    desc: Option<&core_grant::ActPowerDescriptor>,
    person: PersonId,
    reach: &Reach,
    chain: &ParentChain,
) -> bool {
    desc.and_then(|d| {
        historical_act_power(authority, act, d, PowerOf::Approver(person), reach, chain)
    })
    .is_some_and(|allowed| !allowed.proposal_only)
}

fn check_opening_approver_identity(
    f: &Folded,
    act: &SignedAct,
    proves: &core_people::SignerProves,
    once: &core_checkin::OnceYes,
) -> Result<(), Refusal> {
    let approver = proves.person;
    if !once.program {
        if approver == once.requester {
            return Err(Refusal::new(
                core_checkin::words::OWN_ASK,
                "nobody signs an opening once-yes for themself",
            ));
        }
        return Ok(());
    }
    let at = act_at(f, act.id(), act);
    let owners_at: BTreeSet<PersonId> = f
        .grant
        .all()
        .filter(|(g, _)| {
            g.role == Some(core_grant::roles::OWNER)
                && g.reach == Reach::Vault
                && core_grant::stands_for(&f.grant, &g.id, &at)
        })
        .filter_map(|(g, _)| core_grant::HolderPerson::as_person(&g.holder))
        .filter(|p| f.people.is_in(p))
        .collect();
    if approver != once.requester
        || owners_at.len() != 1
        || !owners_at.contains(&approver)
        || !proves.how().more_than_a_sign_in()
    {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "a program once-yes requires the sole live Owner proving by holder key",
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn matching_opening_once_yes(
    once_state: &core_checkin::OnceYesPart,
    authority: &Folded,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    verb: &Name,
    reach: &Reach,
    target_digest: Id,
) -> Option<Id> {
    once_state.find_unspent(opening_approval(
        authority,
        view,
        cx,
        act,
        verb,
        *reach,
        target_digest,
    )?)
}

/// Each pack spends one slot of the named batch. A signer with independent
/// authority must still consume the matching approval.
#[allow(clippy::too_many_arguments)]
pub(super) fn matching_batch_pack_once_yes(
    once_state: &core_checkin::OnceYesPart,
    batch_spent: &std::collections::BTreeMap<Id, std::collections::BTreeMap<Name, Id>>,
    authority: &Folded,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    once_id: Id,
    pack_name: &Name,
    batch_digest: Id,
    require_non_owner: bool,
) -> Option<Id> {
    let entry = once_state.get(&once_id)?;
    if entry.spent_by.is_some()
        || batch_spent
            .get(&once_id)
            .is_some_and(|spent| spent.contains_key(pack_name))
    {
        return None;
    }
    let verb = &core_pack::verbs::ACCEPT_NON_WIDENING_UPGRADES;
    if require_non_owner {
        let approves =
            opening_approval(authority, view, cx, act, verb, Reach::Vault, batch_digest)?;
        approves(entry).then_some(entry.act)
    } else {
        matching_batch_pack_once_yes_close(once_state, authority, view, act, once_id, batch_digest)
    }
}

/// Verifies that `act` (`core_pack::ACT_BATCH_ONCE_CLOSE`) may permanently spend the exact
/// unspent `pack.accept_non_widening_upgrades` once-yes `once_id` without installing any pack.
pub(super) fn matching_batch_pack_once_yes_close(
    once_state: &core_checkin::OnceYesPart,
    authority: &Folded,
    view: &dyn View,
    act: &SignedAct,
    once_id: Id,
    batch_digest: Id,
) -> Option<Id> {
    let proves = direct_signer(authority, act)?;
    if !proves.how().more_than_a_sign_in() {
        return None;
    }
    let entry = once_state.get(&once_id)?;
    if entry.spent_by.is_some()
        || entry.yes.program
        || entry.approver == proves.person
        || entry.yes.requester != proves.person
        || entry.yes.verb != core_pack::verbs::ACCEPT_NON_WIDENING_UPGRADES
        || entry.yes.target_digest != batch_digest
    {
        return None;
    }
    let target_reach = normalize_reach(Reach::Vault);
    let chain = project_chain_at(view, authority, Some(target_reach));
    if !entry.yes.reach.reaches(&target_reach, &chain)
        || !authority
            .values
            .ancestry
            .is_ancestor(&ActId(entry.act), &act.id())
    {
        return None;
    }
    Some(entry.act)
}

/// Both the ordinary scan and the exact batch lookup bind a once-yes to
/// the same requester, target and authority at the consuming act's parents.
fn opening_approval<'a>(
    authority: &'a Folded,
    view: &dyn View,
    cx: &'a FoldContext<'_>,
    act: &'a SignedAct,
    verb: &'a Name,
    reach: Reach,
    target_digest: Id,
) -> Option<impl Fn(&CountedOnceYes) -> bool + 'a> {
    let signer = direct_signer(authority, act)?;
    // Direct owners must pass the owner-grade check instead.
    if owner_at(authority, act, signer.person) || !signer.how().more_than_a_sign_in() {
        return None;
    }
    let desc = authority.act_power_descriptor(cx.tables, verb);
    let legacy_key = desc
        .as_ref()
        .and_then(|d| d.legacy_key().cloned())
        .or_else(|| owner_open_key(verb.as_str()));
    if desc.is_none() {
        let key = legacy_key.as_ref()?;
        let ancestors = ancestors_of_act(&authority.values.ancestry, act);
        if cx.tables.keys.get(key).is_none()
            || !valid_opening_key_for_once_yes(authority, &cx.tables.keys, verb, key, &ancestors)
        {
            return None;
        }
    }
    let legacy_power = legacy_key
        .as_ref()
        .and_then(core_grant::judge::setting_key_power);
    let base_power = cx
        .tables
        .verbs
        .get(verb)
        .map_or(verb, |entry| &entry.decl.power);
    let reach = normalize_reach(reach);
    let chain = project_chain_at(view, authority, Some(reach));
    let power = desc.as_ref().and_then(|d| {
        historical_act_power(authority, act, d, PowerOf::Signer(&signer), &reach, &chain)
    });
    let act_id = act.id();

    Some(move |entry: &CountedOnceYes| {
        if entry.yes.program
            || entry.approver == signer.person
            || entry.yes.requester != signer.person
            || entry.yes.verb != *verb
            || entry.yes.target_digest != target_digest
            || !entry.yes.reach.reaches(&reach, &chain)
            || !authority
                .values
                .ancestry
                .is_ancestor(&ActId(entry.act), &act_id)
        {
            return false;
        }
        let owner_authorizes = || {
            entry.approver_is_owner
                && entry.approver_step_up
                && owner_at(authority, act, entry.approver)
        };

        if let Some(key) = &entry.yes.opening_key {
            return legacy_key.as_ref() == Some(key)
                && legacy_power.as_ref() == Some(&entry.yes.power)
                && owner_authorizes();
        }
        if desc
            .as_ref()
            .is_some_and(|d| *d.branch_power() == entry.yes.power)
        {
            return owner_authorizes();
        }

        // An ordinary approval cannot grant the requester a missing opening.
        let Some(allowed) = &power else {
            return false;
        };
        if (!allowed.proposal_only && allowed.primary().is_none())
            || (entry.yes.power != *verb && entry.yes.power != *base_power)
        {
            return false;
        }
        owner_authorizes()
            || approver_has_power(
                authority,
                act,
                desc.as_ref(),
                entry.approver,
                &reach,
                &chain,
            )
            || (!allowed.proposal_only
                && holder_may_approve_ordinary(
                    authority,
                    act,
                    entry.approver,
                    &entry.yes.power,
                    &reach,
                    &chain,
                ))
    })
}

/// A direct approval must still cover the exact target and both powers at
/// the consuming act's parents.
#[allow(clippy::too_many_arguments)]
pub(super) fn matching_direct_power_once_yes(
    once_state: &core_checkin::OnceYesPart,
    authority: &Folded,
    view: &dyn View,
    act: &SignedAct,
    verb: &Name,
    expected_once_power: &Name,
    required_fold_power: &Name,
    reach: &Reach,
    target_digest: Id,
) -> Option<Id> {
    let proves = direct_signer(authority, act)?;
    if !proves.how().more_than_a_sign_in() {
        return None;
    }
    let target_reach = normalize_reach(*reach);
    let chain = project_chain_at(view, authority, Some(target_reach));
    let act_id = act.id();
    once_state.find_unspent(|entry| {
        if entry.yes.program
            || entry.yes.opening_key.is_some()
            || entry.approver == proves.person
            || entry.yes.requester != proves.person
            || entry.yes.verb != *verb
            || entry.yes.power != *expected_once_power
            || entry.yes.target_digest != target_digest
            || !entry.yes.reach.reaches(&target_reach, &chain)
            || !authority
                .values
                .ancestry
                .is_ancestor(&ActId(entry.act), &act_id)
        {
            return false;
        }
        let owner_authorizes = entry.approver_is_owner
            && entry.approver_step_up
            && owner_at(authority, act, entry.approver);
        let holds = |power| {
            holder_may_approve_ordinary(
                authority,
                act,
                entry.approver,
                power,
                &target_reach,
                &chain,
            )
        };
        owner_authorizes
            || (holds(required_fold_power)
                && (expected_once_power == required_fold_power || holds(expected_once_power)))
    })
}

/// Decodes the canonical [`OnceTarget`] of an Owner-openable local pact signed act (`PACT_END_V2`
/// local disconnect, or `PACT_RESIGN`). Returns `None` for peer-ended or Dissolve acts.
pub(super) fn pact_once_target(act: &SignedAct) -> Option<OnceTarget> {
    if act.body.kind == grant_kinds::PACT_END_V2 {
        let end: core_grant::pact::PactEndV2 = act.read()?;
        if end.proof.is_some() || end.ending.kind != PactEndKind::Disconnect {
            return None;
        }
        return Some(OnceTarget::GrantPactDisconnect {
            pact: end.ending.pact,
        });
    }
    if act.body.kind == grant_kinds::PACT_RESIGN {
        let signed: core_grant::pact::PactSignedTerms = act.read()?;
        return Some(OnceTarget::GrantPactResign {
            peer_vault: signed.peer_vault,
            terms: signed.terms,
        });
    }
    None
}

/// Validates an opening key when folding `checkin.once_yes` itself.
///
/// Joining peers fold the authority log before pack catalogues arrive, so a pack verb's key may
/// not yet sit in `keys`: structural `owner_open_key` pairing and the Setting mark still hold,
/// while every key present in `keys` (including all core keys) is checked strictly against its
/// declaration.
fn valid_opening_key_for_once_yes(
    f: &Folded,
    keys: &core_setting::KeyTable,
    verb: &Name,
    key: &Name,
    ancestors: &BTreeSet<Id>,
) -> bool {
    if owner_open_key(verb.as_str()).as_ref() != Some(key) {
        return false;
    }
    match keys.get(key) {
        Some(decl) => {
            super::old_powers::is_valid_legacy_owner_open_decl(decl)
                && f.setting.mark_among(key, ancestors).unwrap_or(decl.set_by) == SetBy::Risky
        }
        None => f.setting.mark_among(key, ancestors).unwrap_or(SetBy::Risky) == SetBy::Risky,
    }
}

fn holder_may_approve_ordinary(
    f: &Folded,
    act: &SignedAct,
    approver: PersonId,
    power: &Name,
    reach: &Reach,
    chain: &ParentChain,
) -> bool {
    let at = act_at(f, act.id(), act);
    crate::judge::ordinary_answer_power(
        f,
        approver,
        power,
        reach,
        chain,
        act.body.at,
        Some(&at),
        false,
    )
    .is_some()
}

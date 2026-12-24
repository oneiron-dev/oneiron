//! Fold rule and single-use consumption of signed Check-in once-yes approvals (`checkin.once_yes`).
//!
//! Every machine folds `checkin.once_yes` into `Folded::once_yes` using only verified authority-log
//! state at the act's parents, and each counted once-yes authorizes at most ONE matching bound
//! target act whose ancestors include that once-yes.

use super::{
    KIND_NOT_OWNED, act_at, ancestors_of_act, in_the_rooting, owner_at, owner_grade_at,
    project_chain_at, sign_in_changes_risky_settings, signer_machine, signer_proves,
    sudo_mark_stands_in,
};
use crate::folded::{FoldContext, Folded};
use crate::opening::{OnceTarget, normalize_reach};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, PactEndKind, act_power_name, owner_open_key};
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SetBy, Value, ValueType};
use core_grant::fold::act_kinds as grant_kinds;
use core_grant::{Reach, ReachRule};
use core_people::PersonId;
use core_rows::store::View;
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
    match &once.opening_key {
        Some(key) => {
            check_opening_once_yes(
                f,
                cx,
                act,
                &proves,
                &once,
                key,
                is_owner_grade,
                approver_step_up,
            )?;
        }
        None if act_power_name(once.verb.as_str()).as_ref() == Some(&once.power)
            || f.act_power_descriptor(cx.tables, &once.verb)
                .is_some_and(|d| *d.branch_power() == once.power) =>
        {
            check_act_power_once_yes(f, cx, act, &proves, &once, is_owner_grade, approver_step_up)?;
        }
        None => {
            check_ordinary_once_yes(f, view, cx, act, approver, &once, is_owner_grade)?;
        }
    }
    f.once_yes
        .record(act.id().0, approver, is_owner_grade, approver_step_up, once)
}

#[allow(clippy::too_many_arguments)]
fn check_opening_once_yes(
    f: &Folded,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    proves: &core_people::SignerProves,
    once: &core_checkin::OnceYes,
    key: &Name,
    is_owner_grade: bool,
    approver_step_up: bool,
) -> Result<(), Refusal> {
    if !is_owner_grade {
        return Err(Refusal::new(
            core_people::words::NOT_OWNER_GRADE,
            "an opening once-yes requires a live Owner proved at owner grade",
        ));
    }
    if !approver_step_up {
        core_people::asks_more_than_a_sign_in(&f.rooting(), proves.how())?;
    }
    check_opening_approver_identity(f, act, proves, once)?;
    let ancestors = ancestors_of_act(&f.values.ancestry, act);
    if !valid_opening_key_for_once_yes(f, &cx.tables.keys, &once.verb, key, &ancestors)
        || core_grant::judge::setting_key_power(key).as_ref() != Some(&once.power)
    {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the once-yes opening key does not pair with a risky owner_open key",
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn check_act_power_once_yes(
    f: &Folded,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    proves: &core_people::SignerProves,
    once: &core_checkin::OnceYes,
    is_owner_grade: bool,
    approver_step_up: bool,
) -> Result<(), Refusal> {
    if !is_owner_grade {
        return Err(Refusal::new(
            core_people::words::NOT_OWNER_GRADE,
            "an act-power once-yes requires a live Owner proved at owner grade",
        ));
    }
    if !approver_step_up {
        core_people::asks_more_than_a_sign_in(&f.rooting(), proves.how())?;
    }
    check_opening_approver_identity(f, act, proves, once)?;
    // When the verb is already loaded in the active tables, require that it declares this exact
    // registered act power; joining peers before pack catalogues arrive rely on structural
    // `x.power.y` pairing just as historical `owner_open` keys did.
    if cx.tables.verbs.get(&once.verb).is_some()
        && !f
            .act_power_descriptor(cx.tables, &once.verb)
            .is_some_and(|d| *d.branch_power() == once.power)
    {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the once-yes power does not match an active declared act power for this verb",
        ));
    }
    Ok(())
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

fn check_ordinary_once_yes(
    f: &Folded,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    approver: PersonId,
    once: &core_checkin::OnceYes,
    is_owner_grade: bool,
) -> Result<(), Refusal> {
    if once.program || approver == once.requester {
        return Err(Refusal::new(
            core_checkin::words::OWN_ASK,
            "nobody signs an ordinary once-yes for themself",
        ));
    }
    if !is_owner_grade
        && !holder_may_approve_ordinary(
            f,
            view,
            Some(cx.tables),
            act,
            approver,
            &once.power,
            &once.reach,
        )
        && !super::person_holds_act_power_non_proposal_at(
            f,
            view,
            cx,
            act,
            approver,
            &once.verb,
            &once.reach,
        )
    {
        return Err(Refusal::new(
            core_checkin::words::ANSWERER_WOULD_ASK,
            "the signer of this once-yes does not hold authority for the approved power",
        ));
    }
    Ok(())
}

/// Finds an unspent, verified opening `checkin.once_yes` in `once_state` that cryptographically
/// authorizes `act` (exact requester, verb, power, reach, and canonical `target_digest`),
/// is an ancestor of `act`, and whose approving signer still held authority at `act`'s parents.
///
/// An explicit opening once-yes (`opening_key == Some(key)`) is the ONLY `checkin.once_yes` that
/// may open a closed `owner_open` gate. An ordinary once-yes (`opening_key == None`) may ONLY
/// authorize missing ordinary execution power when the `owner_open` gate is ALREADY open for the
/// requester at `act`'s ancestors (vault `owner_open` setting open or requester's own standing
/// `Named` opening for `verb`).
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
    matching_opening_once_yes_inner(
        once_state,
        authority,
        view,
        cx,
        act,
        verb,
        reach,
        target_digest,
        true,
        |_| false,
    )
}

/// Verifies the exact unspent `pack.accept_non_widening_upgrades` once-yes identified by
/// `once_id` (direct lookup, never scanning `find_unspent`) whose canonical batch digest matches
/// `batch_digest` and whose `pack_name` slot has not yet been consumed in `batch_spent`.
///
/// When `require_non_owner` is `true`, full non-Owner opening/proposal authorization rules are
/// enforced. When `false` (signer already has live Owner or standing `pack.power.accept_upgrade`
/// authority), the exact entry still matches only for its own unspent requester so the batch
/// approval is still atomically consumed instead of left open.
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
        matching_opening_once_yes_entry(
            entry,
            authority,
            view,
            cx,
            act,
            verb,
            &Reach::Vault,
            batch_digest,
            true,
        )
        .then_some(entry.act)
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
    if act.body.actor.is_some() || signer_machine(authority, act).is_some() {
        return None;
    }
    let proves = signer_proves(authority, act)?;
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

#[allow(clippy::too_many_arguments)]
fn matching_opening_once_yes_entry(
    entry: &core_checkin::CountedOnceYes,
    authority: &Folded,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    verb: &Name,
    reach: &Reach,
    target_digest: Id,
    allow_opening_key: bool,
) -> bool {
    if entry.spent_by.is_some()
        || act.body.actor.is_some()
        || signer_machine(authority, act).is_some()
    {
        return false;
    }
    let Some(proves) = signer_proves(authority, act) else {
        return false;
    };
    // Direct Owners stay on `owner_grade_at` so owner-grade rules remain intact.
    if owner_at(authority, act, proves.person) || !proves.how().more_than_a_sign_in() {
        return false;
    }
    let desc = authority.act_power_descriptor(cx.tables, verb);
    let legacy_key = desc
        .as_ref()
        .and_then(|d| d.legacy_key().cloned())
        .or_else(|| owner_open_key(verb.as_str()));
    let expected_legacy_power = legacy_key
        .as_ref()
        .and_then(core_grant::judge::setting_key_power);
    let base_power = cx
        .tables
        .verbs
        .get(verb)
        .map_or(verb, |entry| &entry.decl.power);
    let ancestors = ancestors_of_act(&authority.values.ancestry, act);
    if desc.is_none()
        && !legacy_key.as_ref().is_some_and(|k| {
            valid_opening_key_strict(authority, &cx.tables.keys, verb, k, &ancestors)
        })
    {
        return false;
    }
    let target_reach = normalize_reach(*reach);
    let chain = project_chain_at(view, authority, Some(target_reach));
    let gate_already_open =
        super::signer_act_power_opened_at(authority, view, cx, act, verb, &target_reach)
            .is_granted();
    let gate_proposal_open = !gate_already_open
        && super::signer_act_power_proposal_at(authority, view, cx, act, verb, &target_reach);
    let act_id = act.id();
    opening_once_yes_entry_authorized(
        entry,
        authority,
        view,
        cx,
        act,
        act_id,
        proves.person,
        verb,
        &target_reach,
        &chain,
        target_digest,
        allow_opening_key,
        desc.as_ref(),
        legacy_key.as_ref(),
        expected_legacy_power.as_ref(),
        base_power,
        gate_already_open,
        gate_proposal_open,
    )
}

#[allow(clippy::too_many_arguments)]
fn opening_once_yes_entry_authorized(
    entry: &core_checkin::CountedOnceYes,
    authority: &Folded,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    act_id: ActId,
    signer_person: PersonId,
    verb: &Name,
    target_reach: &Reach,
    chain: &core_scope::ParentChain,
    target_digest: Id,
    allow_opening_key: bool,
    desc: Option<&core_grant::ActPowerDescriptor>,
    legacy_key: Option<&Name>,
    expected_legacy_power: Option<&Name>,
    base_power: &Name,
    gate_already_open: bool,
    gate_proposal_open: bool,
) -> bool {
    if entry.yes.program
        || entry.approver == signer_person
        || entry.yes.requester != signer_person
        || entry.yes.verb != *verb
        || entry.yes.target_digest != target_digest
        || !entry.yes.reach.reaches(target_reach, chain)
        || !authority
            .values
            .ancestry
            .is_ancestor(&ActId(entry.act), &act_id)
    {
        return false;
    }
    match &entry.yes.opening_key {
        Some(entry_key) => {
            allow_opening_key
                && legacy_key == Some(entry_key)
                && expected_legacy_power == Some(&entry.yes.power)
                && entry.approver_is_owner
                && entry.approver_step_up
                && owner_at(authority, act, entry.approver)
        }
        None if desc.is_some_and(|d| *d.branch_power() == entry.yes.power) => {
            allow_opening_key
                && entry.approver_is_owner
                && entry.approver_step_up
                && owner_at(authority, act, entry.approver)
        }
        None => {
            if !gate_already_open && !gate_proposal_open {
                return false;
            }
            let power_matches = entry.yes.power == *verb || entry.yes.power == *base_power;
            if !power_matches {
                return false;
            }
            let owner_authorizes = entry.approver_is_owner
                && entry.approver_step_up
                && owner_at(authority, act, entry.approver);
            let approver_holds_act_power = super::person_holds_act_power_non_proposal_at(
                authority,
                view,
                cx,
                act,
                entry.approver,
                verb,
                target_reach,
            );
            if gate_proposal_open {
                owner_authorizes || approver_holds_act_power
            } else {
                owner_authorizes
                    || approver_holds_act_power
                    || holder_may_approve_ordinary(
                        authority,
                        view,
                        Some(cx.tables),
                        act,
                        entry.approver,
                        &entry.yes.power,
                        target_reach,
                    )
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn matching_opening_once_yes_inner(
    once_state: &core_checkin::OnceYesPart,
    authority: &Folded,
    view: &dyn View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    verb: &Name,
    reach: &Reach,
    target_digest: Id,
    allow_opening_key: bool,
    already_spent_for_slot: impl Fn(&Id) -> bool,
) -> Option<Id> {
    if act.body.actor.is_some() || signer_machine(authority, act).is_some() {
        return None;
    }
    let proves = signer_proves(authority, act)?;
    // Direct Owners stay on `owner_grade_at` so owner-grade rules remain intact.
    if owner_at(authority, act, proves.person) {
        return None;
    }
    if !proves.how().more_than_a_sign_in() {
        return None;
    }
    let desc = authority.act_power_descriptor(cx.tables, verb);
    let legacy_key = desc
        .as_ref()
        .and_then(|d| d.legacy_key().cloned())
        .or_else(|| owner_open_key(verb.as_str()));
    let expected_legacy_power = legacy_key
        .as_ref()
        .and_then(core_grant::judge::setting_key_power);
    let base_power = cx
        .tables
        .verbs
        .get(verb)
        .map_or(verb, |entry| &entry.decl.power);
    let ancestors = ancestors_of_act(&authority.values.ancestry, act);
    if desc.is_none()
        && !legacy_key.as_ref().is_some_and(|k| {
            valid_opening_key_strict(authority, &cx.tables.keys, verb, k, &ancestors)
        })
    {
        return None;
    }
    let target_reach = normalize_reach(*reach);
    let chain = project_chain_at(view, authority, Some(target_reach));
    let gate_already_open =
        super::signer_act_power_opened_at(authority, view, cx, act, verb, &target_reach)
            .is_granted();
    let gate_proposal_open = !gate_already_open
        && super::signer_act_power_proposal_at(authority, view, cx, act, verb, &target_reach);
    let act_id = act.id();
    once_state.find_unspent(|entry| {
        !already_spent_for_slot(&entry.act)
            && opening_once_yes_entry_authorized(
                entry,
                authority,
                view,
                cx,
                act,
                act_id,
                proves.person,
                verb,
                &target_reach,
                &chain,
                target_digest,
                allow_opening_key,
                desc.as_ref(),
                legacy_key.as_ref(),
                expected_legacy_power.as_ref(),
                base_power,
                gate_already_open,
                gate_proposal_open,
            )
    })
}

/// Finds an unspent, verified direct-power `checkin.once_yes` (`opening_key == None`,
/// `program == false`) in `once_state` that cryptographically authorizes `act` (exact requester,
/// verb, power, reach, and canonical `target_digest`), is an ancestor of `act`, and whose
/// approving signer still held live authority for `required_fold_power` (and `expected_once_power`)
/// or live Owner standing at `act`'s parents.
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
    if act.body.actor.is_some() || signer_machine(authority, act).is_some() {
        return None;
    }
    let proves = signer_proves(authority, act)?;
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
        owner_authorizes
            || (holder_may_approve_ordinary(
                authority,
                view,
                None,
                act,
                entry.approver,
                required_fold_power,
                &target_reach,
            ) && (expected_once_power == required_fold_power
                || holder_may_approve_ordinary(
                    authority,
                    view,
                    None,
                    act,
                    entry.approver,
                    expected_once_power,
                    &target_reach,
                )))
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

fn is_valid_owner_open_decl(decl: &KeyDecl) -> bool {
    decl.value_type == ValueType::Bool
        && decl.default == Value::Bool(false)
        && decl.strictest == Value::Bool(false)
        && decl.rule == CompareRule::FalseIsStricter
        && decl.set_by == SetBy::Risky
        && decl.places == [PlaceKind::Vault]
}

fn valid_opening_key_strict(
    f: &Folded,
    keys: &core_setting::KeyTable,
    verb: &Name,
    key: &Name,
    ancestors: &BTreeSet<Id>,
) -> bool {
    if owner_open_key(verb.as_str()).as_ref() != Some(key) {
        return false;
    }
    let Some(decl) = keys.get(key) else {
        return false;
    };
    is_valid_owner_open_decl(decl)
        && f.setting.mark_among(key, ancestors).unwrap_or(decl.set_by) == SetBy::Risky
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
            is_valid_owner_open_decl(decl)
                && f.setting.mark_among(key, ancestors).unwrap_or(decl.set_by) == SetBy::Risky
        }
        None => f.setting.mark_among(key, ancestors).unwrap_or(SetBy::Risky) == SetBy::Risky,
    }
}

fn effective_ordinary_role_table(
    f: &Folded,
    tables: Option<&core_pack::Tables>,
) -> Result<core_grant::RoleTable, Refusal> {
    let table = f.role_table().map_err(Clone::clone)?.clone();
    let Some(tables) = tables else {
        return Ok(table);
    };
    let active_pins = f.active_in_force_pins();
    let active_owner = |owner: &Name| {
        if active_pins.is_empty() {
            *owner == core_pack::CORE
        } else {
            active_pins.contains_key(owner)
        }
    };
    let mut ordinary: std::collections::BTreeMap<Name, BTreeSet<Name>> =
        std::collections::BTreeMap::new();
    for (role, powers) in &tables.role_presets {
        for power in powers {
            if core_grant::verb_of_act_power(power).is_some() {
                continue;
            }
            if tables
                .verbs
                .iter()
                .any(|d| active_owner(&d.owner) && d.what.decl.power == *power)
            {
                ordinary
                    .entry(role.clone())
                    .or_default()
                    .insert(power.clone());
            }
        }
    }
    if ordinary.is_empty() {
        Ok(table)
    } else {
        Ok(table.with_presets(&ordinary))
    }
}

fn holder_may_approve_ordinary(
    f: &Folded,
    view: &dyn View,
    tables: Option<&core_pack::Tables>,
    act: &SignedAct,
    approver: PersonId,
    power: &Name,
    reach: &Reach,
) -> bool {
    let chain = project_chain_at(view, f, Some(*reach));
    let role_table = effective_ordinary_role_table(f, tables);
    let verdict = core_grant::judge_act(
        &Holder::person(approver),
        power,
        reach,
        &f.grant,
        role_table.as_ref(),
        &f.people,
        &chain,
        act.body.at,
        &act_at(f, act.id(), act),
    );
    match verdict {
        core_grant::Verdict::Yes(allowed) => !allowed.under.iter().any(|u| {
            u.basis.grant().is_some_and(|id| {
                f.grant
                    .grant(&id)
                    .is_some_and(|(g, _)| g.kind.is_proposal())
            })
        }),
        core_grant::Verdict::No(_) => false,
    }
}

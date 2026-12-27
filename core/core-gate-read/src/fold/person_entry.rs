//! Mechanical extraction of `fold_people` and its people-only helpers from `fold.rs`,
//! preserving historical replay and verified signer / parent authority semantics.

use super::{
    grants_end_with_a_put_out, once_yes, owner_at, person_holds, root_machine_at,
    signer_act_power_opened_at, signer_machine, signer_person, signs_people_in,
};
use crate::folded::{FoldContext, Folded};
use crate::opening::OnceTarget;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_grant::Reach;
use core_people::acts as people_acts;
use core_secret::PublicKey;
use core_vault::SignedAct;
use core_vault::life::RootState;

pub(super) fn fold_people(
    f: &mut Folded,
    proved_at: Option<&Folded>,
    view: &dyn core_rows::store::View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
) -> Result<(), Refusal> {
    use people_acts::*;
    let k = &act.body.kind;
    let (h, consumed_once) = {
        // The state the rule's values are read from: the one folded so far, or a proved end's own branch.
        let s: &Folded = proved_at.unwrap_or(f);
        // People's: the person the act is about (the invitee for an accept); for a kind People names
        // nobody for, the person the signer proves.
        let about =
            core_people::acts::person_about(&s.people, act).or_else(|| signer_person(s, act));
        let mut h = Handed::new(s.rooting(), cx.times.authority);
        h.lockout_override = *k == KIND_PERSON_PUT_OUT && super::lockout_override(s, cx, act);
        h.person_is_owner = about.is_some_and(|p| core_grant::is_owner(p, &s.grant, &s.people));
        // Count usable seats as well as standing Owner Grants: a Limit can suppress a survivor.
        h.person_is_last_owner = *k == KIND_PERSON_PUT_OUT
            && about.is_some_and(|p| core_grant::would_leave_no_owner(p, &s.grant, &s.people));
        if *k == KIND_PERSON_PUT_OUT && !h.lockout_override {
            let available = core_grant::judge::available_owners(&f.grant, &f.people, act.body.at);
            h.person_is_last_owner |= available.len() == 1 && about == available.first().copied();
        }
        let power = if [
            KIND_PERSON_ADMITTED,
            KIND_KEY_ENROLLED,
            KIND_INVITEE_ACCEPTED,
            KIND_INVITEE_ACCEPTED_BY_ACCOUNT,
        ]
        .contains(k)
        {
            Some(core_decls::grant::powers::INVITE)
        } else if *k == KIND_PERSON_PUT_OUT || *k == KIND_KEY_REMOVED {
            Some(core_decls::grant::powers::REMOVE)
        } else if *k == KIND_COMPANION_BOUND {
            Some(BIND_COMPANION)
        } else if *k == KIND_COMPANION_UNBOUND {
            Some(UNBIND_COMPANION)
        } else {
            None
        };
        // People's `power_judged_for`: the signer's person, but the INVITER for the invitee's accept
        // (whose signer is a key nobody knew before it).
        let judged_for =
            core_people::acts::power_judged_for(&s.people, act).or_else(|| signer_person(s, act));
        h.judged_for = judged_for;
        let power_once = people_power_once_yes(&f.once_yes, s, view, act);
        h.power = match (power, judged_for) {
            (Some(p), Some(person)) => {
                if person_holds(s, act, person, &p) == Power::Holds || power_once.is_some() {
                    Power::Holds
                } else {
                    Power::Lacks
                }
            }
            _ => Power::Lacks,
        };
        // Grant's half of "an Owner, with an owner key" for People's two owning acts on an Owner, read at the act's own
        // parents: a key keeps its owner grade when its person's role as Owner is taken back, so the grade alone is
        // not asked. This closes the plain case of the audit's H4 (a signer who never was an Owner, and a former
        // Owner who signs at the tip). A signer at parents from before a take-back, a give or a put-out is judged
        // as card T2 has it: which removals of one moment count waits for the owner's ruling.
        h.signer_is_owner = Some(judged_for.is_some_and(|p| owner_at(s, act, p)));
        let (opened, let_back_in_once) = let_back_in_opened(&f.once_yes, s, view, cx, act);
        h.let_back_in_opened = opened;
        let consumed_once = let_back_in_once.or(power_once);
        // Card T24: the id of the machine whose key signed, for the settler of a hold.
        let machine = signer_machine(s, act);
        h.signer_is_machine = machine.is_some();
        h.signer_machine = machine.map(|m| m.0);
        h.root_machine = root_machine_at(s, act).map(|m| m.0);
        h.signs_people_in = signs_people_in(s, act);
        h.recovery_wait = recovery_wait_at(s, cx, act);
        (h, consumed_once)
    };
    // Vault's notes: on a vault of start B, the owner's own binding of an owner key ends "the
    // account alone vouches" in Vault's part too. Only that kind moves two parts, so only it keeps
    // People's part as it was until Vault's has taken its half.
    let binds = *k == KIND_HUMAN_BINDING && f.vault.state() == RootState::RootedNoOwnerKey;
    // S1 of the pin line: an act that may bind a key is judged after People's rule and Vault's pins have moved, so
    // the two parts are kept as they were until it is.
    let binding = key_the_act_binds(act);
    let before = (binds || binding.is_some()).then(|| (f.people.clone(), f.vault.clone()));
    // Card T24: with the ancestry, so that a cancel counts for a landing only when it is among
    // the landing's own ancestors. People's rule leaves its part as it was when it refuses.
    let folded = match proved_at {
        Some(at) => core_people::acts::fold_act_at(&mut f.people, act, &h, &at.values.ancestry),
        None => core_people::acts::fold_act_at(&mut f.people, act, &h, &f.values.ancestry),
    };
    if let Err(r) = folded {
        // S3 of the pin line: a binding refused only because the key's binding on a branch beside it came first in
        // Vault's order still binds the key for the acts that descend from it (People's `key_bound_among`).
        if let Some(key) = binding.filter(|_| r.word == core_people::words::KEY_NOT_FRESH)
            && f.people
                .key_bound_by(&key)
                .is_some_and(|other| f.values.ancestry.concurrent(&other, &act.id()))
        {
            let id = act.id();
            f.people.note_bound_beside(key, id);
            // Its own pins stand for the acts that descend from it (a build that keeps the raise closed takes none).
            if cx.tables.line_raise_allowed && core_vault::keys_offered(&f.vault).contains(&key) {
                core_vault::vouch_for_offer(
                    &mut f.vault,
                    &key,
                    &act.body.signer,
                    &act.body.parents,
                    id,
                );
                core_vault::take_pins_beside(&mut f.vault, &key, id, &[id], &f.values.ancestry);
            }
        }
        return Err(r);
    }
    if binds
        && let Some(b) = act.read::<HumanBinding>()
        && f.people.key_record(&b.key).is_some_and(|r| r.owner_grade)
        && let Err(r) = f.vault.owner_key_enrolled()
    {
        f.people = before
            .map(|(people, _)| people)
            .expect("kept for a binding");
        return Err(r);
    }
    grants_end_with_a_put_out(f, act);
    if *k == KIND_PERSON_PUT_OUT && f.owners().is_empty() {
        f.grant.note_zero_owners(h.lockout_override);
    }
    // Under a build that keeps the raise closed, no key but the root takes pins: an offer is not taken, so no such key
    // signs a dual act whose pins one copy holds and another does not (the second key's pins are not built yet).
    if cx.tables.line_raise_allowed {
        pins_at_binding(f, act);
    }
    if let Some(key) = binding.filter(|key| f.people.key_bound_by(key) == Some(act.id()))
        && let Err(r) = owner_key_pinned_at_binding(f, cx, act, &key)
    {
        (f.people, f.vault) = before.expect("kept for a binding");
        return Err(r);
    }
    if let Some(once_id) = consumed_once {
        f.once_yes.spend(once_id, act.id().0);
    }
    Ok(())
}

/// S1 of the pin line, IN THE FOLD where every act is judged, whatever flow or machine signed it: while line 2 stands
/// among the act's ancestors, an act that binds a key of owner grade counts only when the key's pins stand from it
/// (an offer it vouched for, [`pins_at_binding`]). The Gate's door before signing is the early refusal; this is the
/// rule. What it can NOT reach: a key of no owner grade, a recovery root (it signs as the kit and enrols a key).
fn owner_key_pinned_at_binding(
    f: &Folded,
    cx: &FoldContext<'_>,
    act: &SignedAct,
    key: &PublicKey,
) -> Result<(), Refusal> {
    let id = act.id();
    let owner_grade = f
        .people
        .key_record(key)
        .is_some_and(|r| r.owner_grade && r.class != core_people::KeyClass::RecoveryRoot);
    if !owner_grade
        || f.vault.pinned_by(&key.id()) == Some(id)
        || f.vault.pins_among(key, &f.values.ancestry, &id).is_some()
    {
        return Ok(());
    }
    let line =
        crate::crypto_policy::line_among(&f.setting, &cx.tables.keys, &f.values.ancestry, &id);
    if line < core_secret::SIGNATURE_FORMAT_DUAL {
        return Ok(());
    }
    let why = format!(
        "line {line} stands among the act's ancestors and the owner key {} it binds holds no pins: the key offers its pins before the act that binds it",
        key.id()
    );
    Err(Refusal::new(
        core_secret::words::POLICY_LINE_OWNER_KEY_NOT_PINNED,
        why,
    ))
}

/// The pins a key offered stand from the act that BOUND it to its person (People's `key_bound_by`: an Owner's or the
/// kit's enrolment, our host's key's own binding, a way back's landing) when an offer that an act naming the key
/// vouched for (the offer one of its parents, signed by its own signer: Vault's `vouch_for_offer`) is among that act's
/// ancestors (Vault's `take_pins_at_binding`). Read only while an offer waits. What it can NOT reach: a key this act
/// does not name or bind.
fn pins_at_binding(f: &mut Folded, act: &SignedAct) {
    // An invitee's accept that carries its key's own pins: the accept's signer is the key it binds.
    if act.body.kind == people_acts::KIND_INVITEE_ACCEPTED
        && f.people.key_bound_by(&act.body.signer) == Some(act.id())
        && let Some(own) = act.read::<people_acts::InviteeAcceptedPinned>()
    {
        core_vault::part::pin_at_own_binding(&mut f.vault, &act.body.signer, &own.pinned, act.id());
    }
    let offered = core_vault::keys_offered(&f.vault);
    if offered.is_empty() {
        return;
    }
    let id = act.id();
    if let Some(named) = key_the_act_names(act).filter(|key| offered.contains(key)) {
        core_vault::vouch_for_offer(
            &mut f.vault,
            &named,
            &act.body.signer,
            &act.body.parents,
            id,
        );
    }
    for key in offered
        .into_iter()
        .filter(|key| f.people.key_bound_by(key) == Some(id))
    {
        // S2 of the pin line: the vouchers are the binding itself and the act it binds for: the enrolment a hosted
        // binding binds, the hold a way back's landing lands. No other act's vouch pins.
        let mut vouchers = vec![id];
        if act.body.kind == people_acts::KIND_HUMAN_BINDING {
            vouchers.extend(f.people.key_standing_acts(&key).0);
        }
        if let (Some(machine), Some(person)) =
            (signer_machine(f, act), f.people.person_of_key(&key))
        {
            vouchers.extend(
                f.people
                    .hold_landed_for(&key, &person, &act.body.parents, machine.0),
            );
        }
        core_vault::take_pins_at_binding(&mut f.vault, &key, id, &vouchers, &f.values.ancestry);
    }
}

/// The key a People act binds to its person: an enrolment's, a binding's, an invitee's accept's (its signer).
fn key_the_act_binds(act: &SignedAct) -> Option<PublicKey> {
    let k = &act.body.kind;
    if *k == people_acts::KIND_KEY_ENROLLED {
        act.read::<people_acts::KeyEnrolment>().map(|e| e.key)
    } else if *k == people_acts::KIND_HUMAN_BINDING {
        act.read::<people_acts::HumanBinding>().map(|b| b.key)
    } else if *k == people_acts::KIND_INVITEE_ACCEPTED {
        Some(act.body.signer)
    } else {
        None
    }
}

/// The key a People act binds, or holds a way back for (the acts that may vouch for an offer of its pins).
fn key_the_act_names(act: &SignedAct) -> Option<PublicKey> {
    match act.body.kind == people_acts::KIND_WAY_BACK_HELD {
        true => act.read::<people_acts::WayBackHeld>().map(|h| h.new_key),
        false => key_the_act_binds(act),
    }
}

/// Card T24: the recovery wait in force for a hold, read from the Setting as it stood AT THE HOLD'S
/// PARENTS, so that a hold's end is checked and not trusted. `None` for every other kind.
fn recovery_wait_at(f: &Folded, cx: &FoldContext<'_>, act: &SignedAct) -> Option<u64> {
    if act.body.kind != people_acts::KIND_WAY_BACK_HELD {
        return None;
    }
    // TRIAL[join-t24-wait]: on the trunk of a log and at the tip of a step the part folded so far IS the part at the hold's parents. After a fork it is not: Setting's part gives no reading among an act's ancestors (the call wanted: `SettingPart::read_among(slot, keys, empty, ancestors)`, as `mark_among` reads a mark), so a change of the wait of the same moment as the hold that sorts first is read there, against the card.
    let decl = cx.tables.keys.get(&people_acts::RECOVERY_WAIT)?;
    let slot = core_setting::SlotId {
        key: people_acts::RECOVERY_WAIT,
        place: core_setting::SettingPlace::Vault,
    };
    // The value set at the vault, over the key's declared default; one that does not read is the strictest.
    let value = match f.setting.read(
        &slot,
        &cx.tables.keys,
        &core_setting::SlotRead::Value(decl.default.clone()),
    ) {
        Some((core_setting::SlotRead::Value(v), _)) => v,
        _ => decl.strictest.clone(),
    };
    match value {
        core_decls::setting::Value::Int(ms) => u64::try_from(ms).ok(),
        _ => None,
    }
}

const VERB_ACCEPT: Name = Name::new("people.accept");
const VERB_ENROL_KEY: Name = Name::new("people.enrol_key");
const VERB_PUT_OUT: Name = Name::new("people.put_out");
const VERB_REMOVE_KEY: Name = Name::new("people.remove_key");
const VERB_LET_BACK_IN: Name = Name::new("people.let_back_in");

/// Single-use direct-power `checkin.once_yes` check for fold-power-checked People signed acts
/// (`people.person_admitted`, `people.key_enrolled`, `people.person_put_out`,
/// `people.key_removed`). Never elevates `signer_is_owner` or weakens Owner-target / last-Owner
/// guards.
fn people_power_once_yes(
    once_state: &core_checkin::OnceYesPart,
    s: &Folded,
    view: &dyn core_rows::store::View,
    act: &SignedAct,
) -> Option<Id> {
    use core_decls::grant::powers;
    let k = &act.body.kind;
    if *k == people_acts::KIND_PERSON_ADMITTED {
        let a = act.read::<people_acts::Admitted>()?;
        if a.rooting || a.first {
            return None;
        }
        let digest = OnceTarget::PeopleAdmit {
            person: a.person,
            kind: a.kind,
            invitation: a.invitation,
        }
        .digest();
        return once_yes::matching_direct_power_once_yes(
            once_state,
            s,
            view,
            act,
            &VERB_ACCEPT,
            &VERB_ACCEPT,
            &powers::INVITE,
            &Reach::Vault,
            digest,
        );
    }
    if *k == people_acts::KIND_KEY_ENROLLED {
        let e = act.read::<people_acts::KeyEnrolment>()?;
        if e.class == people_acts::KeyClass::RecoveryRoot {
            return None;
        }
        let digest = OnceTarget::PeopleEnrolKey {
            person: e.person,
            key: e.key,
            class: e.class,
        }
        .digest();
        return once_yes::matching_direct_power_once_yes(
            once_state,
            s,
            view,
            act,
            &VERB_ENROL_KEY,
            &VERB_ENROL_KEY,
            &powers::INVITE,
            &Reach::Vault,
            digest,
        );
    }
    if *k == people_acts::KIND_PERSON_PUT_OUT {
        let x = act.read::<people_acts::PutOut>()?;
        let digest = OnceTarget::PeoplePutOut {
            person: x.person,
            how: x.how,
        }
        .digest();
        return once_yes::matching_direct_power_once_yes(
            once_state,
            s,
            view,
            act,
            &VERB_PUT_OUT,
            &powers::REMOVE,
            &powers::REMOVE,
            &Reach::Vault,
            digest,
        );
    }
    if *k == people_acts::KIND_KEY_REMOVED {
        let r = act.read::<people_acts::KeyRemoval>()?;
        let digest = OnceTarget::PeopleRemoveKey {
            person: r.person,
            key: r.key,
        }
        .digest();
        return once_yes::matching_direct_power_once_yes(
            once_state,
            s,
            view,
            act,
            &VERB_REMOVE_KEY,
            &VERB_REMOVE_KEY,
            &powers::REMOVE,
            &Reach::Vault,
            digest,
        );
    }
    None
}

/// Verified Owner-access opening for `people.person_let_back_in` alone, evaluated at the act's
/// own parents and stamp (never for any other People kind).
fn let_back_in_opened(
    once_state: &core_checkin::OnceYesPart,
    s: &Folded,
    view: &dyn core_rows::store::View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
) -> (bool, Option<Id>) {
    if act.body.kind != people_acts::KIND_PERSON_LET_BACK_IN {
        return (false, None);
    }
    if signer_act_power_opened_at(s, view, cx, act, &VERB_LET_BACK_IN, &Reach::Vault).is_granted() {
        return (true, None);
    }
    let Some(let_back) = act.read::<people_acts::LetBackIn>() else {
        return (false, None);
    };
    let digest = OnceTarget::PeopleLetBackIn {
        person: let_back.person,
    }
    .digest();
    match once_yes::matching_opening_once_yes(
        once_state,
        s,
        view,
        cx,
        act,
        &VERB_LET_BACK_IN,
        &Reach::Vault,
        digest,
    ) {
        Some(once_id) => (true, Some(once_id)),
        None => (false, None),
    }
}

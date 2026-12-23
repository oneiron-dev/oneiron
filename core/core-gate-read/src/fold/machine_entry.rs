//! Mechanical extraction of `fold_machine` from `fold.rs`, preserving historical replay and
//! verified signer / parent authority semantics.

use super::{
    once_yes, owner_grade_at, signer_act_power_opened_at, signer_holds, signer_person,
    signer_proves,
};
use crate::folded::{FoldContext, Folded};
use crate::opening::OnceTarget;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_grant::Reach;
use core_machine::MachineId;
use core_vault::{ActId, SignedAct};
use std::collections::BTreeMap;

/// Machine's rule for one act, on values of the log alone. THE FOLD IS A FUNCTION OF THE LOG: Machine is
/// handed NO proof of a full copy (`Handed::full_copies` stays "none proved"), because the only proof in
/// the tree, Replica's record of a compare, is a row of this machine and no act. So on every machine the
/// removal of the home counts for nothing with `machine.last_full_copy` unless the vault's risky Setting
/// `machine.remove_last_full_copy` stood on at the act's parents, and the home moves by its hand-over
/// (`machine.home_picked`). Only the home is guarded at the fold.
// TRIAL[join-machine-full-copies]: until Replica gives its proof as a value of the log (the removal carries the id of the compare's record, or the compare is an act: a question for the design), no machine beside the home counts as a full copy at the fold, so Machine's rule for the ends of one moment finds no second full machine and no end loses its moment.
pub(super) fn fold_machine(
    f: &mut Folded,
    proved_at: Option<&Folded>,
    view: &dyn core_rows::store::View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
) -> Result<(), Refusal> {
    let (power, name_agent_once, proves, last_copy_allowed) = {
        let s: &Folded = proved_at.unwrap_or(f);
        // Setting's risky `machine.remove_last_full_copy`, for Machine's one guard of a signed removal that arrives.
        // TRIAL[join-machine-home-pick]: Setting's verdict on `machine.home_pick` for the signer (`Handed::home_pick_allowed`) is not handed yet: only an Owner picks the home. The switch is read from Setting's part as folded so far, which is the part at the act's parents on the trunk and at the tip (as `TRIAL[join-t24-wait]`).
        let last_copy_allowed = core_machine::settings::allows_removing_last_full_copy(&s.setting);
        let (power, name_agent_once) = if act.body.kind == core_machine::acts::KIND_AGENT_NAMED {
            let held = signer_holds(s, act, &core_machine::powers::NAME_AGENT);
            let once = name_agent_once_yes(&f.once_yes, s, view, act);
            let power = if held == core_people::Power::Holds || once.is_some() {
                core_people::Power::Holds
            } else {
                core_people::Power::Lacks
            };
            (Some(power), once)
        } else {
            (None, None)
        };
        // Card T23: People's one answer; Machine keeps no rule of its own of who a key speaks for.
        let proves = match signer_person(s, act) {
            Some(p) => core_machine::SignerProves::Person(p),
            None => core_machine::SignerProves::Nobody,
        };
        (power, name_agent_once, proves, last_copy_allowed)
    };
    // The values of the state folded so far, or of a proved end's own branch; Machine's part is
    // folded in place (Machine's rule leaves it as it was when it refuses).
    let (rooting, people, grant, ancestry) = match proved_at {
        Some(at) => (at.rooting(), &at.people, &at.grant, &at.values.ancestry),
        None => (f.rooting(), &f.people, &f.grant, &f.values.ancestry),
    };
    let mut h = core_machine::Handed::new(rooting, people, grant, ancestry);
    if let Some(power) = power {
        h.power = power;
    }
    // Replica's: only this machine's own copy is known to have joined (RP-15).
    h.signer_joined = MachineId::of_key(&act.body.signer).0 == cx.machine && cx.copy.joined;
    h.signer_proves = proves;
    h.last_copy_allowed = last_copy_allowed;
    // THE SAME IN EVERY ORDER OF ARRIVAL (the owner's ruling): the ends of one moment are walked in
    // the order Vault gives, which is the order this fold walks in (the acts folded so far; the
    // act itself comes after them all), never in the order of the acts' ids.
    h.order = Some(f.values.order.as_slice());
    // The encryption switch, piece 6 (card T24): the Owner's verdict for the three acts of a key record, the same
    // reading as Setting's fold takes for a risky key: People proves the signer at owner grade and that person
    // held an Owner's Grant as the act knew the Grants. Never our host's key alone.
    h.signer_acts_as_owner = {
        let s: &Folded = proved_at.unwrap_or(f);
        signer_proves(s, act).is_some_and(|proves| owner_grade_at(s, act, &proves))
    };
    let (opened, name_set_once) =
        name_set_opened(&f.once_yes, proved_at.unwrap_or(f), view, cx, act);
    h.name_set_opened = opened;
    let consumed_once = name_set_once.or(name_agent_once);
    // The retirement's guard holds HERE, on every machine alike (the second reading of the switch's join, MED 1):
    // the inventory's answer is a value of the log. A capsule's naming of key records and its release are signed
    // acts of Machine's, and the answer handed is what THIS act saw: named among its ancestors, not yet released.
    // A retirement signed apart from a naming counts, and its record still opens what names it (`KeyRecord::opens`).
    let seen_by_the_act = (act.body.kind == core_machine::acts::KIND_KEY_RECORD_RETIRED)
        .then(|| f.machine.live_capsules_seen_by(&act.body.parents, ancestry));
    h.live_capsules = seen_by_the_act.as_ref();
    let lost_before: BTreeMap<ActId, MachineId> = f
        .machine
        .ends_lost()
        .map(|(end, (taken, _))| (*end, taken.machine))
        .collect();
    core_machine::fold_act(&mut f.machine, act, &h)?;
    // Machine's notes (second pass): each record's level follows Setting's `machine.residence`.
    f.machine.follow_setting(&f.setting);
    // A fold of Machine's can turn an end other than the one that arrives: every end held follows Machine's word.
    f.follow_machine_ends(lost_before);
    // Machine folds an end that loses its moment `Ok` and names the end because of which: the
    // end counts for nothing with Machine's word, and Machine's part keeps it as such.
    if f.machine
        .end_counts_for_nothing_because(&act.id())
        .is_some()
    {
        return Err(Refusal::new(
            core_machine::words::LAST_FULL_COPY,
            "the ends of this moment would leave no machine that is proved to keep everything: the end later in Vault's order counts for nothing",
        ));
    }
    if let Some(once_id) = consumed_once {
        f.once_yes.spend(once_id, act.id().0);
    }
    Ok(())
}

const VERB_NAME_AGENT: Name = Name::new("machine.name_agent");
const VERB_SET_NAME: Name = Name::new("machine.set_name");

/// Single-use direct-power `checkin.once_yes` check for `machine.agent_named`.
fn name_agent_once_yes(
    once_state: &core_checkin::OnceYesPart,
    s: &Folded,
    view: &dyn core_rows::store::View,
    act: &SignedAct,
) -> Option<Id> {
    let named = act.read::<core_machine::acts::AgentNamed>()?;
    let digest = OnceTarget::MachineNameAgent {
        agent: named.agent,
        machine: named.machine,
        moved_from: named.moved_from,
    }
    .digest();
    once_yes::matching_direct_power_once_yes(
        once_state,
        s,
        view,
        act,
        &VERB_NAME_AGENT,
        &core_machine::powers::NAME_AGENT,
        &core_machine::powers::NAME_AGENT,
        &Reach::Vault,
        digest,
    )
}

/// Verified Owner-access opening for `machine.name_set` alone, evaluated at the act's own parents
/// and stamp (never for any other Machine kind).
fn name_set_opened(
    once_state: &core_checkin::OnceYesPart,
    s: &Folded,
    view: &dyn core_rows::store::View,
    cx: &FoldContext<'_>,
    act: &SignedAct,
) -> (bool, Option<Id>) {
    if act.body.kind != core_machine::acts::KIND_NAME_SET {
        return (false, None);
    }
    if signer_act_power_opened_at(s, view, cx, act, &VERB_SET_NAME, &Reach::Vault).is_granted() {
        return (true, None);
    }
    let Some(name_set) = act.read::<core_machine::acts::NameSet>() else {
        return (false, None);
    };
    let digest = OnceTarget::MachineSetName {
        machine: name_set.machine,
        name: name_set.name.as_str().to_owned(),
    }
    .digest();
    match once_yes::matching_opening_once_yes(
        once_state,
        s,
        view,
        cx,
        act,
        &VERB_SET_NAME,
        &Reach::Vault,
        digest,
    ) {
        Some(once_id) => (true, Some(once_id)),
        None => (false, None),
    }
}

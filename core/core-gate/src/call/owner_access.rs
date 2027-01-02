//! Request-time access through the folded grant table.

use crate::types::ReadState;
use core_base::register::Name;
use core_decls::grant::{Holder, Reach};
use core_grant::AgentReach;
use core_grant::judge::is_owner;
use core_grant::{ActPowerContext, ActPowerQuery, ActPowerRoute};
use core_people::PersonId;
use core_rows::scope::Place;

/// True when the requested act power (`x.power.y` or historical `x.owner_open.y` spelling) is
/// already open for direct `person` at `(place, reach)` via `Folded::act_power_at` (never via
/// live `SettingOpen`).
pub(crate) fn is_already_open(
    read: &ReadState,
    person: PersonId,
    direct_owner_eligible: bool,
    key: &Name,
    place: &Place,
    reach: &Reach,
) -> bool {
    if direct_owner_eligible && is_owner(person, &read.folded.grant, &read.folded.people) {
        return true;
    }
    let Ok(chain) = crate::judge::parent_chain_of(read, place) else {
        return false;
    };
    let Some(desc) = crate::judge::resolve_requested_act_power(read, key) else {
        // A core write asked for by its own ordinary power (`missing_power::CORE_WRITE_POLICIES`).
        return super::held::power::standing_core_power(read, key).is_some()
            && crate::judge::ordinary_answer_power_live(read, person, key, reach, &chain, false)
                .is_some_and(|allowed| crate::judge::not_paused(read, &allowed, &chain).is_ok());
    };
    let Ok(pause_after) = crate::judge::pause_after(read, &chain) else {
        return false;
    };
    let query = ActPowerQuery {
        descriptor: &desc,
        holder: Holder::person(person),
        reach,
        chain: &chain,
        route: ActPowerRoute::Direct {
            direct_owner_eligible,
            machine_reach: AgentReach::Acts,
            run_grants: None,
        },
        context: ActPowerContext::Live {
            authority_now: read.times.authority,
            recording_now: read.times.recording,
            pause_after: &pause_after,
            last_use_of: &|id| core_grant::access::last_use_of(&read.snapshot, id),
        },
        role_presets: Some(read.verbs.role_presets()),
    };
    matches!(
        crate::judge::judge_act_power_with_max_hops(read, &chain, &query),
        core_grant::ActPowerJudgement::Allowed(allowed) if !allowed.proposal_only
    )
}

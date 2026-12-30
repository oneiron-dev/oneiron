//! Thin compatibility adapter over [`super::required_power`] for request-time checks,
//! kept-answer re-checks, and receipt read-back. Live `Tracker`, `BoundRun`, `SettingOpen`,
//! and live `owner_open` Setting checks are retired.

use super::{Flight, required_power};
use crate::Gate;
use crate::commit::KeptCall;
use crate::judge::Judged;
use crate::types::{ReadState, Receipt};
use core_base::register::Name;
use core_decls::grant::{Holder, Reach};
use core_grant::AgentReach;
use core_grant::judge::is_owner;
use core_grant::{ActPowerContext, ActPowerQuery, ActPowerRoute};
use core_pack_api::AnswerNotAtHand;
use core_people::PersonId;
use core_rows::scope::Place;
use core_rows::store::View;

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
    let Some(desc) = crate::judge::resolve_requested_act_power(read, key) else {
        return false;
    };
    let Ok(chain) = crate::judge::parent_chain_of(read, place) else {
        return false;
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

/// Kept-answer repeat check delegating to [`required_power::kept_basis_stands`].
pub(crate) fn kept_opening_stands(
    gate: &Gate,
    read: &ReadState,
    kept: &KeptCall,
    f: &Flight,
) -> Result<Option<Judged>, AnswerNotAtHand> {
    required_power::kept_basis_stands(gate, read, kept, f)
}

/// Receipt head provenance check delegating to [`required_power::receipt_head_made_by_act_power_parts`].
pub(crate) fn receipt_head_made_by_owner_access(
    view: &dyn View,
    tables: &core_pack::Tables,
    folded: &core_gate_read::folded::Folded,
    receipt: &Receipt,
) -> bool {
    required_power::receipt_head_made_by_act_power_parts(view, tables, folded, receipt)
}

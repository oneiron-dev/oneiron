//! Whose request a change of what a pack keeps is, where the caller holds no power to make it (row
//! agent-saves-a-document-version: the save or the fork of a definition). A caller with a Grant that proposes the power
//! is asked for by that Grant ([`super::proposal_grant`]); one with none fails at the power, before any body runs. The
//! pack then says what the call was made on and which power reads that (`CompiledBody::made_on`), and the Gate asks a
//! holder for this one call, frozen as it came with the version it was made on: nothing changes until one settles it.
//!
//! It is request-only and gives nothing: no power, no read. A call made on nothing that stands (a first save), and one
//! made on what its caller may not read, are refused for their missing power as before.

use super::{ProvedActor, parent_chain_of, proposal, role_table_in_force};
use crate::types::ReadState;
use core_decls::grant::Holder;
use core_grant::{HolderPerson, Reach, Verdict, judge};
use core_pack_api::MadeOn;
use core_people::PersonId;
use core_rows::scope::Place;
use core_rows::store::{RowKey, View};

/// The person, human or agent, who calls for itself and holds at `place` the power that reads what the call was made
/// `on`: whose request it is. `None`: nobody is asked for this caller.
pub fn reader(
    read: &ReadState,
    actor: &ProvedActor,
    for_whom: Option<Holder>,
    place: &Place,
    on: &MadeOn,
) -> Option<PersonId> {
    let holder = proposal::direct_self_person(read, actor, for_whom)?;
    let chain = parent_chain_of(read, place).ok()?;
    let role_table = role_table_in_force(read, &chain).ok()?;
    let (grant, people) = (&read.folded.grant, &read.folded.people);
    let verdict = judge(
        &holder,
        &on.read,
        &Reach::At(*place),
        grant,
        &role_table,
        people,
        &chain,
        read.times.authority,
    );
    matches!(verdict, Verdict::Yes(_))
        .then(|| holder.as_person())
        .flatten()
}

/// True when `view`, the caller's own, gives at `place` all that the call was made `on`.
pub fn is_shown(on: &MadeOn, view: &dyn View, place: &Place) -> bool {
    let shown = |key: &RowKey| view.get(key).is_some_and(|row| row.place.is_inside(place));
    on.rows.iter().all(shown)
}

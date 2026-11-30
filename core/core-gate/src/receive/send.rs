//! What this machine sends a peer (step 2, 4.5 "A machine that joins later", step 3: "the
//! authority log first ... Then the catalogue rows. Then the rest"; RP-4, RP-6): decided here, by
//! the machine that sends, from the peer's wants.

use super::handed::peer_wants;
use crate::types::Times;
use crate::Gate;
use core_machine::MachineId;
use core_pack::TABLE_CATALOGUE;
use core_replica::behind::{StoredBehind, peer_copy};
use core_replica::Unit;
use core_vault::{ActId, Ancestry, SignedAct};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn units_for(gate: &Gate, peer: MachineId, times: Times) -> Vec<Vec<u8>> {
    // RP-16: the rows of a copy that has not joined are bounds, not the vault; it sends nothing.
    // CHOICE[C58]: until a restored copy joins it does only reads, the work to join and its own pending updates.
    // TRIAL[gate-g7r-12]: seam 11 lists what waits on a copy that has not joined (claims, sends that leave, holds); a send to a peer is none of them. Built: such a copy sends nothing to a peer, so its old rows cannot spread before it joins.
    if !gate.copy.joined {
        return Vec::new();
    }
    let snapshot = gate.store.snapshot();
    let wants = peer_wants(gate, &snapshot, peer, times);
    let this = MachineId(gate.machine);
    let units = match peer_copy(&snapshot, peer).state {
        // RP-4: a machine behind an erase is given a fresh state of the part, by the home machine
        // only; any other machine sends it nothing.
        StoredBehind::BehindErase => {
            core_replica::fresh_state_for(&snapshot, this, &gate.folded.machine, &wants, Some(&TABLE_CATALOGUE)).unwrap_or_default()
        }
        _ => core_replica::units_for_peer(&snapshot, &gate.folded.machine, &wants, Some(&TABLE_CATALOGUE)),
    };
    let rooted = gate.folded.rooted;
    in_sending_order(units).into_iter().filter(|u| !(rooted && is_view_of_the_fold(u)) && !carries_a_roster_row(u)).map(|u| core_replica::encode(&u)).collect()
}

/// Scope's two roster tables (a room's, a private thread's). A roster is made on every machine from counted acts,
/// by Scope's signed fold: its rows are not sent, and no row of one is taken from a unit that arrives.
pub(crate) const ROSTER_TABLES: &[core_base::register::Name] = &[core_scope::TABLE_ROOM, core_scope::TABLE_THREAD];

/// True when a unit carries a row of a roster's table: as the row itself, as a row that lands with it, as a mark
/// or as a catalogue row. Replica refuses the first; the Gate refuses every one of them before anything is judged.
pub(crate) fn carries_a_roster_row(unit: &Unit) -> bool {
    let roster = |table: &core_base::register::Name| ROSTER_TABLES.contains(table);
    match unit {
        Unit::Row(c) => roster(&c.key.table) || c.with.iter().any(|(key, _)| roster(&key.table)),
        Unit::DeleteMark(m) | Unit::EraseMark(m) => roster(&m.key.table),
        Unit::Catalogue(c) => roster(&c.key.table),
        Unit::Act(_) => false,
    }
}

/// The tables whose rows each machine of a rooted vault writes from its own fold of the log: a
/// view of the fold, never a fact of its own. Grant's (`grant.grant`, from `GrantPart` by
/// `rewrite_rows`); Machine's and Project's views already stay on one machine by their kinds.
/// Passes and guests are written by the same `rewrite_rows`, but a pass's row may run ahead of
/// the part (Grant keeps the higher state), so they still travel.
pub(crate) const FOLD_VIEW_TABLES: &[core_base::register::Name] = &[core_grant::rows::TABLE_GRANT];

/// A row of a view of the fold. Sent, it arrives on a machine whose fold wrote the same row, wins
/// by its later stamp or loses, and in either case changes the next round: one more round and one
/// more commit after every act (NOTES-G7-RECEIVE, "Views of the fold travel back"). Made again
/// from the log on every machine (VA-9), it does not travel.
// TRIAL[gate-j3-6]: Grant declares `grant.grant` as a kind that travels; the second design (C.4 step 5) says "the fold view wins for a key both name"; built: a rooted vault does not send it and does not take it in, and Grant should declare it as staying on one machine.
pub(crate) fn is_view_of_the_fold(unit: &Unit) -> bool {
    matches!(unit, Unit::Row(c) if FOLD_VIEW_TABLES.contains(&c.key.table))
}

/// The signed acts first, parents before children (the fold's own order, so a peer that takes
/// all of them holds none aside), then the catalogue rows, then the rest in key order. A receipt
/// of an arrival is not among them: its kind, `gate.receipt_of_arrival`, is declared to stay on one
/// machine (card T21), and Replica sends no row of such a kind.
pub(super) fn in_sending_order(units: Vec<Unit>) -> Vec<Unit> {
    let mut acts: Vec<SignedAct> = Vec::new();
    let mut catalogue = Vec::new();
    let mut rest = Vec::new();
    for unit in units {
        match unit {
            Unit::Act(a) => acts.push(a),
            Unit::Catalogue(_) => catalogue.push(unit),
            _ => rest.push(unit),
        }
    }
    let order = Ancestry::of(acts.iter()).order(&BTreeSet::new());
    let mut by_id: BTreeMap<ActId, SignedAct> = acts.into_iter().map(|a| (a.id(), a)).collect();
    let mut out: Vec<Unit> = order.acts.iter().filter_map(|id| by_id.remove(id)).map(Unit::Act).collect();
    // Acts the order cannot place (a parent this machine does not hold either) go last.
    out.extend(by_id.into_values().map(Unit::Act));
    out.extend(catalogue);
    out.extend(rest);
    out
}

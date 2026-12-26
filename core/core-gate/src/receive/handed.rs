//! The values the Gate fetches and hands down for an arrival (step 2, 4.1 rule 2: values, not
//! handles): Replica's `Handed`, and what a peer wants when this machine sends it units. Each value
//! is filled from the read state; a value nothing in the Gate can give is handed as the strictest
//! stand-in and marked.

use crate::types::Times;
use crate::Gate;
use core_grant::GrantPart;
use core_machine::settings::{KEY_RESIDENCE, residence_in_force};
use core_machine::{MachineId, MachinePart, MachineStanding};
use core_pack::Tables;
use core_base::register::Name;
use core_replica::{Carriage, Handed, Level, PeerWants};
use core_rows::scope::Moment;
use core_setting::{ReadAt, value_in_force};
use core_rows::store::{RowKey, View};
use core_vault::log;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Replica's `Handed`, held as owned values so that the Gate can commit between two arrivals.
pub(crate) struct HandedValues {
    pub(crate) this: MachineId,
    pub(crate) from: MachineId,
    pub(crate) machines: MachinePart,
    pub(crate) this_carries: Carriage,
    pub(crate) sender_carries: Carriage,
    pub(crate) tables: Arc<Tables>,
    pub(crate) under_hold: BTreeSet<RowKey>,
    pub(crate) protected: Vec<Name>,
    pub(crate) removed_through: BTreeMap<MachineId, Moment>,
    pub(crate) pins: BTreeMap<RowKey, BTreeSet<[u8; 32]>>,
    pub(crate) at: Moment,
}

impl HandedValues {
    pub(crate) fn of(gate: &Gate, view: &dyn View, from: MachineId, times: Times) -> HandedValues {
        let this = MachineId(gate.machine);
        HandedValues {
            this,
            from,
            machines: core_machine::MachinePart::clone(&gate.folded.machine),
            this_carries: carriage_of(&gate.folded.grant, this, times.authority),
            sender_carries: carriage_of(&gate.folded.grant, from, times.authority),
            tables: gate.tables.clone(),
            // F10 (gate-g7r-6 mended): the engine's own holds travel with every receive, read from the same view: each
            // row a held act is bound to. A replayed purge of one, or of a row its reach meets here, waits for release.
            under_hold: crate::call::rows_under_hold(view),
            protected: protected_tables(),
            removed_through: removal_cuts(&gate.folded.machine, view),
            // F17 (PK-7): the hashes the install acts folded here named for each pack, at the key of its catalogue row.
            // A catalogue row of such a pack is proved by them (Pack's rule); one of a pack no act names yet (installed
            // before its act was drafted, or in a vault with no root) is proved by its own digest, as before.
            pins: install_pins(&gate.folded.pins),
            at: times.recording,
        }
    }

    pub(crate) fn handed(&self, sweep_owed: bool) -> Handed<'_> {
        Handed {
            this: self.this,
            from: self.from,
            machines: &self.machines,
            this_carries: &self.this_carries,
            sender_carries: &self.sender_carries,
            kinds: &self.tables.kinds,
            under_hold: &self.under_hold,
            sweep_owed,
            protected: &self.protected,
            removed_through: &self.removed_through,
            pins: &self.pins,
            proves: core_pack::proved_by_installs,
            catalogue_table: Some(const { &core_pack::TABLE_CATALOGUE }),
            at: self.at,
        }
    }
}

/// The install acts' pins, at the key of each pack's catalogue row (`core_pack::row_key`).
fn install_pins(pins: &BTreeMap<Name, BTreeSet<[u8; 32]>>) -> BTreeMap<RowKey, BTreeSet<[u8; 32]>> {
    pins.iter().map(|(pack, hashes)| (core_pack::row_key(pack), hashes.clone())).collect()
}

/// What a machine may carry by its standing Grants: Replica's own reading (`Carriage::of`, of the
/// ONE power for holding, Machine's `machine.hold`, which pairing gives; gate-j3-1 closed). A
/// narrowing that takes the power away stays an exception of the carriage.
pub(crate) fn carriage_of(grants: &GrantPart, machine: MachineId, now: Moment) -> Carriage {
    Carriage::of_at(grants, machine, now)
}

/// Tables of rows the engine protects beside the authority log (RP-3): Replica's list, each with
/// its reason (`core_replica::PROTECTED_TABLES`; gate-g7r-9 closed, replica-26 for "their kin").
pub(crate) fn protected_tables() -> Vec<Name> {
    // A receipt is a head and lines (card T21): what it says changed is in its lines, so the lines that travel are
    // protected as the head is; no other machine's delete mark takes one. Nor does one take a short number: it names
    // one thing for good, and no machine takes one back.
    core_replica::protected_tables().into_iter().chain([crate::kinds::TABLE_RECEIPT_LINE]).chain(crate::kinds::model_numbers::tables()).collect()
}

/// For each removed machine, the last moment of its rows that its remover saw (RP-13): the moment
/// of the act that removed it. A removed machine whose removing act is not here is believed in
/// nothing (moment 0), the strictest.
// TRIAL[gate-g7r-10]: "the point the remover saw" is a point of the log (replica-7); the removing act's own moment stands in for it.
fn removal_cuts(machines: &MachinePart, view: &dyn View) -> BTreeMap<MachineId, Moment> {
    machines
        .all_machines()
        .into_iter()
        .filter(|m| machines.record(m).is_some_and(|r| r.standing == MachineStanding::Removed))
        .map(|m| {
            let cut = machines.standing_acts(&m).1.and_then(|a| log::act(view, &a)).map_or(Moment(0), |a| a.body.at);
            (m, cut)
        })
        .collect()
}

/// What `peer` wants, as this machine knows it: its Grant's reach, its residence level (the
/// Setting `machine.residence` at the machine, capped by its Grant), and the rest of the dial.
pub(crate) fn peer_wants(gate: &Gate, view: &dyn View, peer: MachineId, times: Times) -> PeerWants {
    PeerWants {
        machine: peer,
        level: residence_level(gate, view, peer, times),
        carriage: carriage_of(&gate.folded.grant, peer, times.authority),
        // TRIAL[gate-g7r-11]: no notion keeps which worlds a machine follows, the start of its window, or what is predicted for it (replica-6, machine-9); the strictest stand-ins are handed: no world, no window, nothing predicted.
        follows: BTreeSet::new(),
        since: None,
        predicted: BTreeSet::new(),
    }
}

/// The level in force for `peer`. A value that cannot be read reads as thin (SG-2: the strictest).
fn residence_level(gate: &Gate, view: &dyn View, peer: MachineId, times: Times) -> Level {
    level_in_force(view, &gate.tables, &gate.folded.grant, peer, times.authority)
}

/// The residence level in force for `machine`: the Setting `machine.residence` at the machine,
/// capped by its Grant (Machine's `residence_in_force`), as Replica names it; thin when unread.
pub(crate) fn level_in_force(view: &dyn View, tables: &Tables, grants: &GrantPart, machine: MachineId, now: Moment) -> Level {
    let at = ReadAt { machine: Some(machine.0), ..ReadAt::default() };
    match value_in_force(view, &tables.keys, &KEY_RESIDENCE, &at) {
        Ok(in_force) => residence_in_force(&in_force.value, grants, &machine, now).map_or(Level::Thin, |l| Level::of(l.residence())),
        Err(_) => Level::Thin,
    }
}

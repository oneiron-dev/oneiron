//! Machine's rows. A machine profile row is a VIEW of the part (step 2, 4.3: "machine profiles, as
//! a view of its part"): what proves a machine's standing is the signed acts, so the Gate rewrites
//! these rows from the part in the commit that folds an act (VA-10). With no root there is no
//! profile: the vault is one machine and its storage id names it (step 2, 4.5 start C), so no part
//! is ever made from these rows.
//!
//! The pairing link's waiting row is the one row Machine's moves write directly; it stays on the
//! machine that showed it (MA-5).

use crate::{DeviceClass, MachineClass, MachineId, MachinePart, MachineRecord, MachineState};
use core_people::PersonId;
use core_base::register::Name;
use core_rows::scope::Place;
use core_rows::form::FormError;
use core_rows::store::{Batch, Draft, Expected, KindDecl, OverLive, Row, RowKey, Shape, View};
use serde::{Deserialize, Serialize};

/// The machine rows: "Each computer, phone or cloud node is a MACHINE entity" (CROSS-ARCH-0024
/// `#my-network`, item 01).
pub const TABLE_MACHINE: Name = Name::new("machine.machine");
pub const KIND_MACHINE: Name = Name::new("machine.machine");
/// Owner-set display text, keyed by the machine id, never by the text.
pub const TABLE_DISPLAY_NAME: Name = Name::new("machine.display_name");
pub const KIND_DISPLAY_NAME: Name = Name::new("machine.display_name");
/// The waiting rows of pairing links.
pub const TABLE_LINK: Name = Name::new("machine.pairing_link");
pub const KIND_LINK: Name = Name::new("machine.pairing_link");

/// The body of a machine row: the record, its state in table 1.9, the class and owner in force,
/// and whether it is the owner's pick of the home machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineRow {
    pub record: MachineRecord,
    pub state: MachineState,
    pub class_in_force: Option<MachineClass>,
    pub owner: Option<PersonId>,
    pub home_pick: bool,
    /// The device class the profile records; a computer is not written.
    #[serde(default, skip_serializing_if = "DeviceClass::is_computer")]
    pub device: DeviceClass,
}

impl MachineRow {
    /// The one reader of a machine row. Its body is the stored form (`core_rows::form`, fields by
    /// name); a body that does not read is an error, not an absent row.
    pub fn from_row(row: &Row) -> Result<MachineRow, FormError> {
        of_kind(row, &KIND_MACHINE)?;
        row.read_in_form()
    }
}

/// A row of another kind is not read as this one, whatever its body holds.
pub(crate) fn of_kind(row: &Row, kind: &Name) -> Result<(), FormError> {
    if row.kind == *kind { Ok(()) } else { Err(FormError::Unreadable(format!("a row of kind {} is not a row of kind {kind}", row.kind))) }
}

pub(crate) fn profile_kind() -> KindDecl {
    let mut k = KindDecl::new(KIND_MACHINE, TABLE_MACHINE, Shape::Table)
        .stays_on_one_machine("a view of the fold: the signed acts travel and each machine writes this row from its own fold");
    k.over_live = OverLive::NotImaged;
    k
}

pub(crate) fn display_name_kind() -> KindDecl {
    let mut k = KindDecl::new(KIND_DISPLAY_NAME, TABLE_DISPLAY_NAME, Shape::Table)
        .stays_on_one_machine("a view of the signed Owner name acts, which travel in the log");
    k.over_live = OverLive::NotImaged;
    k
}

pub(crate) fn link_kind() -> KindDecl {
    let mut k = KindDecl::new(KIND_LINK, TABLE_LINK, Shape::Table)
        .stays_on_one_machine("a pairing link works once, on the machine that showed it (MA-5)");
    // A restore never brings a used link back to life.
    k.over_live = OverLive::NotImaged;
    k
}

/// The row a machine should have, from the part.
pub fn machine_row(part: &MachinePart, machine: &MachineId) -> Option<MachineRow> {
    let record = part.record(machine)?.clone();
    let (state, answer) = part.profile(machine);
    Some(MachineRow {
        state,
        class_in_force: answer.map(|a| a.class),
        owner: answer.map(|a| a.owner),
        home_pick: part.home_pick().is_some_and(|(h, _)| h == *machine),
        device: part.device_class(machine).unwrap_or_default(),
        record,
    })
}

/// The batch that rewrites the machine rows from the part: a row is put where it differs, each put
/// expecting the row exactly as this view saw it. Every machine the part holds has a row; a removed
/// machine keeps its row, in the state "removed".
// CHOICE[T5]: there is no place for the whole vault; the Gate hands in the one it uses.
// TRIAL[machine-12]: like Grant's rows (grant-2) and the log (vault-7), a row of the whole vault has no `Place`; the Gate hands in the place it uses for the vault's own rows.
pub fn rewrite_rows(view: &dyn View, part: &MachinePart, vault_place: &Place) -> Batch {
    let mut batch = Batch::new();
    for machine in part.all_machines() {
        let Some(row) = machine_row(part, &machine) else { continue };
        let key = RowKey::by_id(TABLE_MACHINE, machine.0);
        let draft = Draft::in_form(key, KIND_MACHINE, *vault_place, &row)
            .expect("a machine row is plain data: ids, a key, names and numbers");
        batch = put_changed(batch, view, draft);
    }
    batch.and(display_name_rows(view, part, vault_place))
}

fn put_changed(batch: Batch, view: &dyn View, draft: Draft) -> Batch {
    let key = draft.key.clone();
    let expected = match view.get(&key) {
        None => Expected::Absent,
        Some(old)
            if old.kind == draft.kind && old.place == draft.place && old.body == draft.body =>
        {
            return batch;
        }
        Some(old) => Expected::Version(old.version()),
    };
    batch.expect(key, expected).put(draft)
}

/// A removal drops the name in the same commit. A fresh fold may also lose a name act
/// altogether, so reconcile with the rows on disk rather than just the latest removal.
fn display_name_rows(view: &dyn View, part: &MachinePart, place: &Place) -> Batch {
    let mut wanted = std::collections::BTreeSet::new();
    let mut batch = Batch::new();
    for id in part.display_names.keys() {
        let Some(name) = part.display_name(id) else { continue };
        let key = RowKey::by_id(TABLE_DISPLAY_NAME, id.0);
        wanted.insert(key.clone());
        let draft = Draft::in_form(key, KIND_DISPLAY_NAME, *place, &name)
            .expect("a display name is plain text");
        batch = put_changed(batch, view, draft);
    }
    for (key, old) in view.scan(&TABLE_DISPLAY_NAME, b"") {
        let key = RowKey::new(TABLE_DISPLAY_NAME, key);
        if !wanted.contains(&key) {
            batch = batch.expect(key.clone(), Expected::Version(old.version())).delete(key);
        }
    }
    batch
}

/// Reads a machine row back.
pub fn read_machine_row(view: &dyn View, machine: &MachineId) -> Option<MachineRow> {
    MachineRow::from_row(&view.get(&RowKey::by_id(TABLE_MACHINE, machine.0))?).ok()
}

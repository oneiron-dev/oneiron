// PORTED FROM crates/oneiron-setting-contract/src/scope.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/setting/mod.rs @ fc850abbb26
//! The rows of Setting: a value of a key at a place, the default the vault accepted for each key,
//! and the rows that name the keys whose default it accepted. Every move here answers with a `Batch`; the
//! Gate applies it (step 2, 4.1 rule 1).

use crate::compare::value_fits;
use crate::key::KeyTable;
use crate::shape::{KIND_SHAPE, TABLE_SHAPE};
use crate::slot::{RowWrite, SettingPart, SlotStanding, SlotWrite};
use crate::{KIND_ACCEPTED, KIND_DEFAULT, KIND_VALUE, KIND_VALUE_CONTENT, TABLE_ACCEPTED, TABLE_DEFAULT, TABLE_VALUE};
use crate::{Value, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::setting::{ChangeSigner, KeyDecl, Restore, Sync, WriteMode};
use core_rows::scope::{Axis, Location, Place};
use core_rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Where a value of a key sits: a form of the seam (a pack names it in the input of `setting.set`), defined once there.
pub use core_decls::setting::SettingPlace;

pub(crate) const PURPOSE_ROW_PLACE: Purpose = Purpose::new("setting.row_place");

/// A row of a pack's declared kind that stands, as a place of a Setting (need G80). Made only by [`row_place`], from
/// the row the Gate fetched, so a value is read and written at a row only while that row stands. A value at a row
/// belongs to that row as it was made: the place binds the row's making where the row has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowPlace {
    id: Id,
    kind: Name,
    place: Place,
    made: Option<Id>,
}

/// The place of a Setting at the row `row` of the declared kind `kind`. `held` is what the Gate's view holds there at
/// the moment of the act or the read, and only while the row stands: for a row removed or erased the Gate hands
/// `None`. `None` back: no row of that kind stands there, so no value is in force at it and none is written. Setting
/// reads no table of a pack: the Gate fetches the row, and judges first whether the caller may reach it. `made`: the
/// making of the row as it stands, as for [`row_place_id`].
pub fn row_place(kind: &Name, row: &RowKey, held: Option<&Row>, made: Option<&Id>) -> Option<RowPlace> {
    let held = held.filter(|r| r.kind == *kind)?;
    Some(RowPlace { id: row_place_id(kind, row, made), kind: kind.clone(), place: held.place, made: made.copied() })
}

/// The place at the row `row` of the kind `kind` and the slot of `key` there (`person: None`) or of one person there:
/// the one call of a verb, and of a pack's read, that names a row. `held` as for [`row_place`]: what the caller's own
/// view holds there. Refused `setting.no_row_there` when no row of that kind stands there within the caller's reach
/// (one word for "not there" and "not reachable": the refusal tells nothing of a row the caller may not see), and
/// `setting.place_not_admitted` when the key takes no value at a row of that kind. A key names only kinds of its own
/// pack, so a row of another pack's kind is refused here.
pub fn slot_at_row(keys: &KeyTable, key: &Name, kind: &Name, row: &RowKey, held: Option<&Row>, made: Option<&Id>, person: Option<Id>) -> Result<(RowPlace, SettingPlace), Refusal> {
    let decl = keys.require(key)?;
    let place = row_place(kind, row, held, made)
        .ok_or_else(|| Refusal::new(words::NO_ROW_THERE, format!("no row of the kind {kind} stands there within the caller's reach")))?;
    let slot = place.slot(decl, person)?;
    Ok((place, slot))
}

/// The id that names the place at the row `row` of the kind `kind`, whether the row stands or not: it binds the kind,
/// the table, the row's key and the row's making. It gives no leave to read or write there ([`row_place`] does, for a
/// row that stands); it names the place for the commit that removes the row and for the fact the Gate hands the fold.
///
/// `made` is the id of the signed act that made the row as it stands. The Gate hands it for a row of a kind whose
/// rows travel as signed acts: it is the same on every machine and through every later rewrite of the row, and a row
/// removed and made again under the same key has another, so it is another place and no value of the old row is read
/// for it, whoever removed the old row. `None` for a row of every other kind: a stored row holds the stamp of its
/// last write only, which every rewrite replaces and which differs from machine to machine, so such a row has no
/// mark of its making. A value there is never signed and no signed act reaches it ([`RowWrite`] names a making, and
/// the fold holds a write at a row from no other act); it is stored on the machine where it was set, and it leaves by
/// hand in every commit by which the row leaves that machine's view ([`end_values_at_row`]).
pub fn row_place_id(kind: &Name, row: &RowKey, made: Option<&Id>) -> Id {
    let made = made.map(Id::to_stored);
    let named: [&[u8]; 3] = [kind.as_str().as_bytes(), row.table.as_str().as_bytes(), &row.key];
    Id::of(PURPOSE_ROW_PLACE, &named.into_iter().chain(made.as_ref().map(|m| &m[..])).collect::<Vec<_>>())
}

impl RowPlace {
    pub fn kind(&self) -> &Name {
        &self.kind
    }

    /// Where the row itself sits: the place an act that writes a value at the row is made at ([`slot_fits`]), and the
    /// place whose chain of parents a read at the row walks (`ReadAt::chain`).
    pub fn place(&self) -> &Place {
        &self.place
    }

    /// The signed act that made the row ([`row_place_id`]). `Some`: in a rooted vault a value of a key that travels is
    /// written here as a signed act that names the row and this making ([`RowWrite::naming`]). `None`: a value here
    /// is written unsigned in every vault ([`set_as`] and [`clear_as`] with `folded: None`), whatever the key.
    pub fn made(&self) -> Option<&Id> {
        self.made.as_ref()
    }

    /// The slot of the key at this row (`person: None`) or of one person at it. Refused, by the word
    /// `setting.place_not_admitted`, when the key did not declare the row's kind or takes no such value there.
    pub fn slot(&self, decl: &KeyDecl, person: Option<Id>) -> Result<SettingPlace, Refusal> {
        let place = match person {
            Some(person) => SettingPlace::PersonAtRow { row: self.id, person },
            None => SettingPlace::Row(self.id),
        };
        admit(decl, &place)?;
        if decl.row_kinds.contains(&self.kind) {
            return Ok(place);
        }
        Err(Refusal::new(
            words::PLACE_NOT_ADMITTED,
            format!("the setting key {} takes no value at a row of the kind {}; it names {:?}", decl.name, self.kind, decl.row_kinds),
        ))
    }
}

/// All stored Values for this making of a row, including keys from removed packs.
pub fn values_at_row(view: &dyn View, kind: &Name, row: &RowKey, made: Option<&Id>) -> Vec<SlotId> {
    slots_at_row(view, row_place_id(kind, row, made), WriteMode::Value).collect()
}

/// All stored Pins for this making of a row.
pub fn pins_at_row(view: &dyn View, kind: &Name, row: &RowKey, made: Option<&Id>) -> Vec<SlotId> {
    slots_at_row(view, row_place_id(kind, row, made), WriteMode::Pin).collect()
}

fn slots_at_row(view: &dyn View, id: Id, mode: WriteMode) -> impl Iterator<Item = SlotId> {
    let prefix = prefix(mode);
    view.scan(&TABLE_VALUE, prefix)
        .into_iter()
        .filter_map(move |(key, _)| decode_slot(key.strip_prefix(prefix)?))
        .filter(move |slot| slot.place.row() == Some(id))
}

/// How a row leaves, for [`end_values_at_row`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowLeaves {
    /// The row is removed; its key may stay named in signed acts.
    Removed,
    /// The row is erased: no act is signed that names it.
    Erased,
}

/// What a commit by which the row `row` of the kind `kind` leaves this machine's view does with the values at it
/// (`made` as for [`row_place_id`]: the making of the row that leaves): a removal or an erase made here, and a removal
/// that arrives from another machine through the replica's merge. Asked by the row's kind and key, so it answers the
/// same before the row goes and after it is gone. A row made again with a making is another place by its id, and for
/// it this is tidying. A ROW WITH NO MAKING made again under the same key is the same place: the read of the row made
/// again leans on this batch having landed, so every such commit takes it, in the same commit as the row, with no
/// power to change a Setting asked and no supplied check (`folded` and `leaves` change nothing for such a row).
///
/// The batch takes every stored value at the row that no clear of the list takes. The list holds acts to sign as
/// [`crate::ACT_SET_AT_ROW`], and is empty for an erase, for a row with no making (a kind whose rows do not travel as
/// signed acts) and with no root (`folded: None`): there no act is signed. For a removal of a row with a making in a
/// rooted vault it holds one clear for each slot at the row whose counted read is a value of a key that travels; the
/// fold of a clear that counts takes its stored row on every machine, and one that counts for nothing leaves a
/// stored row at a place no read asks again. Nothing at another row, another making or another place is named.
pub fn end_values_at_row(
    view: &dyn View,
    keys: &KeyTable,
    folded: Option<&SettingPart>,
    kind: &Name,
    row: &RowKey,
    made: Option<&Id>,
    leaves: RowLeaves,
) -> (Batch, Vec<RowWrite>) {
    let id = row_place_id(kind, row, made);
    let signed = folded.zip(made).filter(|_| leaves == RowLeaves::Removed);
    let clears: Vec<RowWrite> = signed.map_or(Vec::new(), |(part, made)| {
        let travels = |s: &SlotId| keys.get(&s.key).is_some_and(|d| d.sync != Sync::Install);
        let gives_a_value = |s: &SlotId| part.read(s, keys, &SlotRead::NoRow).is_some_and(|(read, _)| read != SlotRead::NoRow);
        let gives_a_pin = |s: &SlotId| {
            part.read_pin(s, keys)
                .is_some_and(|(read, _)| read != SlotRead::NoRow)
        };
        let value_clears = part
            .slots()
            .filter(|s| s.place.row() == Some(id) && travels(s) && gives_a_value(s))
            .filter_map(|s| {
                let clear = SlotWrite::clear(s.key.clone(), s.place, part.heads(s));
                RowWrite::naming(kind, row, made, clear)
            });
        let pin_clears = part
            .pins()
            .filter(|s| s.place.row() == Some(id) && travels(s) && gives_a_pin(s))
            .filter_map(|s| {
                let clear = SlotWrite::pin_clear(s.key.clone(), s.place, part.pin_heads(s));
                RowWrite::naming(kind, row, made, clear)
            });
        value_clears.chain(pin_clears).collect()
    });
    let cleared: BTreeSet<_> = clears
        .iter()
        .map(|c| (&c.write.key, c.write.place, c.write.value.is_pin()))
        .collect();
    let mut batch = Batch::new();
    for mode in [WriteMode::Value, WriteMode::Pin] {
        for slot in slots_at_row(view, id, mode) {
            if !cleared.contains(&(&slot.key, slot.place, mode == WriteMode::Pin)) {
                let rk = row_key(TABLE_VALUE, &slot.key, &slot.place, mode);
                batch = expect_as_seen(view, &rk, batch).delete(rk);
            }
        }
    }
    (batch, clears)
}

/// An explicit, namespaced reference to a Scope roster. No room name, raw roster id,
/// or setting value alone proves a circle. Activity and membership come from Scope's
/// folded log, not from the reference, and can change without moving the slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct CircleRecord {
    pub vault: Id,
    pub area: Place,
    pub personal: Option<Id>,
    pub roster: Id,
}

impl CircleRecord {
    pub fn of(vault: Id, room: &core_scope::room::RoomRoster, personal: Option<Id>) -> Self {
        Self { vault, area: *room.place(), personal, roster: room.room() }
    }

    pub fn place(&self) -> SettingPlace {
        let bytes = postcard::to_allocvec(self).expect("a circle reference encodes");
        SettingPlace::Circle(Id::of(Purpose::new("setting.circle"), &[&bytes]))
    }
}

/// What the Gate proved of an act that changes a Setting, for [`slot_fits`].
#[derive(Clone, Copy, Debug)]
pub struct ActAt<'a> {
    /// The place the act was made at.
    pub place: &'a Place,
    /// Who acts.
    pub actor: Id,
    /// The person the act is for.
    pub for_whom: Id,
    /// The machine the act is made on.
    pub machine: Id,
    /// The row the act names, as [`slot_at_row`] gave it from the caller's own view; `None` when it names none.
    pub row: Option<&'a RowPlace>,
}

/// The physical slot check. For a circle edit use [`crate::ReadContext::slot_fits`]
/// instead: the physical vault row does not prove its namespace or status.
/// Whether the slot a change writes is the act's own: vault-level slots (vault, item and circle)
/// at a whole world, a project's at that project, a person's for the actor or the one the act is for, a
/// machine's on that machine; a row's slot when the act names that row and is made at the row's own place, and a
/// person's slot at a row when that person is also the actor or the one the act is for. It does not ask who may
/// change the key ([`crate::may_change`]) nor whether the caller reaches the row ([`slot_at_row`]).
pub fn slot_fits(act: &ActAt<'_>, slot: &SettingPlace) -> bool {
    let p = act.place;
    let whole = p.facet == Axis::Whole && p.relationship == Axis::Whole && p.project == Axis::Whole;
    let own = |person: &Id| *person == act.actor || *person == act.for_whom;
    let named = |row: &Id| act.row.is_some_and(|r| r.id == *row && r.place == *p);
    match slot {
        SettingPlace::Vault | SettingPlace::Item(_) | SettingPlace::Circle(_) => whole,
        SettingPlace::Project(id) => p.project == Axis::One(*id),
        SettingPlace::Person(id) => own(id),
        SettingPlace::Machine(id) => *id == act.machine,
        SettingPlace::Row(row) => named(row),
        SettingPlace::PersonAtRow { row, person } => named(row) && own(person),
    }
}

impl crate::ReadContext<'_> {
    /// A circle's row lives at vault level, but the edit is made in its actual area.
    pub fn slot_fits(&self, act: &ActAt<'_>, slot: &SettingPlace) -> bool {
        if let SettingPlace::Circle(_) = slot {
            return self.area == *act.place
                && self.actor == Some(act.actor)
                && self.circle_fits(slot);
        }
        slot_fits(act, slot)
    }
}

/// One stored key at one place: the unit a row and a signed act write.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SlotId {
    pub key: Name,
    pub place: SettingPlace,
}

/// The value a row holds. `Unreadable` is written by the projection for a slot whose signed value
/// cannot be read here, so that the read gives the strictest value and not the default (SG-2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RowValue {
    Set(Value),
    Unreadable,
}

// CHOICE[C13]: a stored choice has no table of states; only a signed slot has a standing (step 3, 1.7).
/// The body of a row of `setting.value`: a value of a key at a place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValueRow {
    pub key: Name,
    pub place: SettingPlace,
    pub value: RowValue,
    /// `Settled` on a vault with no root; in a rooted vault, what the fold says of the slot.
    pub standing: SlotStanding,
}

/// The body of a row of `setting.default`: the default the vault accepted for one key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefaultRow {
    pub key: Name,
    pub value: Value,
}

/// The body of a row of `setting.accepted`: keys whose default this vault accepted. The keys accepted are those of
/// every row of the table together. The first commit writes one row with the keys of the build that made the vault
/// ([`accepted_row_key`]); a key accepted later has a row of its own ([`accepted_key_row_key`]), so two machines that
/// accept different keys apart both keep theirs when their rows meet, and no row is written a second time with a
/// longer or a shorter set. Together they tell a key that is new in a build from a key whose accepted default was lost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptedKeys {
    pub keys: BTreeSet<Name>,
}

/// What one slot's row says, as read here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SlotRead {
    NoRow,
    Value(Value),
    Unreadable,
}

impl SlotRead {
    /// An unreadable slot contributes the strictest value, an absent slot nothing (SG-2).
    pub(crate) fn value_ref<'a>(&'a self, decl: &'a KeyDecl) -> Option<&'a Value> {
        match self {
            Self::Value(value) => Some(value),
            Self::Unreadable => Some(&decl.strictest),
            Self::NoRow => None,
        }
    }

    pub(crate) fn as_value(&self, decl: &KeyDecl) -> Option<Value> {
        self.value_ref(decl).cloned()
    }
}

/// What the accepted default of a key is, as read here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DefaultRead {
    Accepted(Value),
    /// No row: the accepted default was lost (or the open under this build has not written it).
    Lost,
    /// A row that does not decode, names another key, or holds a value of the wrong type.
    Unreadable,
}

pub(crate) const PURPOSE_VAULT_PLACE: Purpose = Purpose::new("setting.vault_place");

/// The `core_rows::scope::Place` a Setting row carries in the Store: its [`SettingPlace::location`].
// TRIAL[setting-2]: a project's world is not handed in, and a Draft takes a Place, not a Location: a vault-level row carries a stand-in world until the Draft carries a Location (seam T5).
pub fn store_place(place: &SettingPlace) -> Place {
    let stand_in = Id::of(PURPOSE_VAULT_PLACE, &[b"vault"]);
    match place.location(stand_in) {
        Location::At(inside) => inside,
        Location::Vault => Place::whole_world(stand_in),
    }
}

/// Names contain no zero bytes. This prefix keeps Pins out of every Value scan.
pub(crate) const PIN_PREFIX: &[u8] = b"\0pin\0";

fn prefix(mode: WriteMode) -> &'static [u8] {
    match mode {
        WriteMode::Value => b"",
        WriteMode::Pin => PIN_PREFIX,
    }
}

// Wire layout: optional Pin prefix, name, zero, place tag, then zero to two stored ids.
fn row_key(table: Name, key: &Name, place: &SettingPlace, mode: WriteMode) -> RowKey {
    let (tag, ids): (u8, &[Id]) = match *place {
        SettingPlace::Vault => (0, &[]),
        SettingPlace::Project(id) => (1, &[id]),
        SettingPlace::Person(id) => (2, &[id]),
        SettingPlace::Machine(id) => (3, &[id]),
        SettingPlace::Item(id) => (4, &[id]),
        SettingPlace::Row(id) => (5, &[id]),
        SettingPlace::PersonAtRow { row, person } => (6, &[row, person]),
        SettingPlace::Circle(id) => (7, &[id]),
    };
    let prefix = prefix(mode);
    let name = key.as_str().as_bytes();
    let id_bytes = ids.iter().map(|id| id.to_stored().len()).sum::<usize>();
    let mut bytes = Vec::with_capacity(prefix.len() + name.len() + 2 + id_bytes);
    bytes.extend_from_slice(prefix);
    bytes.extend_from_slice(name);
    bytes.extend_from_slice(&[0, tag]);
    for id in ids {
        bytes.extend_from_slice(&id.to_stored());
    }
    RowKey::new(table, bytes)
}

pub(crate) fn write_key(decl: &KeyDecl, place: &SettingPlace, mode: WriteMode) -> RowKey {
    let table = if decl.retired { TABLE_SHAPE } else { TABLE_VALUE };
    row_key(table, &decl.name, place, mode)
}

pub fn value_row_key(key: &Name, place: &SettingPlace) -> RowKey {
    row_key(TABLE_VALUE, key, place, WriteMode::Value)
}

pub fn pin_value_row_key(key: &Name, place: &SettingPlace) -> RowKey {
    row_key(TABLE_VALUE, key, place, WriteMode::Pin)
}

/// Retired keys use the same slot layout in `setting.shape`.
pub fn slot_row_key(decl: &KeyDecl, place: &SettingPlace) -> RowKey {
    write_key(decl, place, WriteMode::Value)
}

pub fn pin_row_key(decl: &KeyDecl, place: &SettingPlace) -> RowKey {
    write_key(decl, place, WriteMode::Pin)
}

/// A feed entry names a row by key. Recover the Value slot without reading its body.
pub fn slot_of_row_key(row_key: &RowKey) -> Option<SlotId> {
    slot_for(row_key, WriteMode::Value)
}

pub fn pin_of_row_key(row_key: &RowKey) -> Option<SlotId> {
    slot_for(row_key, WriteMode::Pin)
}

fn slot_for(row_key: &RowKey, mode: WriteMode) -> Option<SlotId> {
    if row_key.table != TABLE_VALUE && row_key.table != TABLE_SHAPE {
        return None;
    }
    decode_slot(row_key.key.strip_prefix(prefix(mode))?)
}

fn decode_slot(bytes: &[u8]) -> Option<SlotId> {
    let zero = bytes.iter().position(|b| *b == 0)?;
    let key = Name::parse(std::str::from_utf8(&bytes[..zero]).ok()?).ok()?;
    let rest = &bytes[zero + 1..];
    let (tag, id) = rest.split_first()?;
    let place = match (tag, id.is_empty()) {
        (0, true) => SettingPlace::Vault,
        (1, false) => SettingPlace::Project(Id::from_stored(id)?),
        (2, false) => SettingPlace::Person(Id::from_stored(id)?),
        (3, false) => SettingPlace::Machine(Id::from_stored(id)?),
        (4, false) => SettingPlace::Item(Id::from_stored(id)?),
        (5, false) => SettingPlace::Row(Id::from_stored(id)?),
        (6, false) => {
            let (row, person) = id.split_at_checked(id.len() / 2)?;
            SettingPlace::PersonAtRow { row: Id::from_stored(row)?, person: Id::from_stored(person)? }
        }
        (7, false) => SettingPlace::Circle(Id::from_stored(id)?),
        _ => return None,
    };
    Some(SlotId { key, place })
}

pub fn default_row_key(key: &Name) -> RowKey {
    RowKey::new(TABLE_DEFAULT, key.as_str().as_bytes().to_vec())
}

/// The row of `setting.accepted` the first commit writes, with the keys of the build that made the vault. A vault
/// written when this row was the whole list holds in it the keys accepted since as well: they are read as they are.
pub fn accepted_row_key() -> RowKey {
    RowKey::new(TABLE_ACCEPTED, b"keys".to_vec())
}

/// The row of `setting.accepted` of one key accepted after the first commit. A name has no zero byte, so it is the
/// row of no other key and never the first commit's row.
pub fn accepted_key_row_key(key: &Name) -> RowKey {
    RowKey::new(TABLE_ACCEPTED, [b"key\0", key.as_str().as_bytes()].concat())
}

/// The kind of a key's value rows: one kind per restore class, because a kind of row has one.
pub(crate) fn value_kind(decl: &KeyDecl) -> Name {
    if decl.retired {
        return KIND_SHAPE;
    }
    match decl.restore {
        Restore::Live => KIND_VALUE,
        Restore::Content => KIND_VALUE_CONTENT,
    }
}

pub(crate) fn read_slot(view: &dyn View, decl: &KeyDecl, place: &SettingPlace) -> (SlotRead, SlotStanding) {
    read_at(view, decl, place, WriteMode::Value)
}

/// Read the explicit Pin separately from the ordinary Value (SG-2).
pub fn read_pin_slot(view: &dyn View, decl: &KeyDecl, place: &SettingPlace) -> (SlotRead, SlotStanding) {
    read_at(view, decl, place, WriteMode::Pin)
}

pub(crate) fn read_at(
    view: &dyn View,
    decl: &KeyDecl,
    place: &SettingPlace,
    mode: WriteMode,
) -> (SlotRead, SlotStanding) {
    let Some(row) = view.get(&write_key(decl, place, mode)) else {
        return (SlotRead::NoRow, SlotStanding::Empty);
    };
    if let Some(body) = row.read::<ValueRow>() {
        let standing = body.standing;
        if let Some(value) = stored_value(body, &decl.name, place, Some(decl)) {
            return (SlotRead::Value(value), standing);
        }
    }
    (SlotRead::Unreadable, SlotStanding::Unreadable)
}

/// The value a stored row of `setting.value` gives, or `None` when it cannot be read: it names another slot, holds
/// no value, holds a value that does not fit the key (when the key is known), or its standing says it cannot be read.
/// Every reader of a stored row goes through here (the ordered read, the fold of a vault with no root, the rooting's
/// batch act), so a row unreadable for one is unreadable for all (SG-2, SG4).
pub(crate) fn stored_value(body: ValueRow, key: &Name, place: &SettingPlace, decl: Option<&KeyDecl>) -> Option<Value> {
    match body.value {
        RowValue::Set(v)
            if body.key == *key
                && body.place == *place
                && body.standing != SlotStanding::Unreadable
                && decl.is_none_or(|d| value_fits(d, &v)) =>
        {
            Some(v)
        }
        _ => None,
    }
}

/// The accepted default of a key as stored: accepted, lost, or not readable. A retired key's default is the field of the
/// preset its pack ships: no vault accepts it again, so none is lost; a vault that had accepted one keeps it.
pub fn read_default(view: &dyn View, decl: &KeyDecl) -> DefaultRead {
    match view.get(&default_row_key(&decl.name)) {
        None if decl.retired => DefaultRead::Accepted(decl.default.clone()),
        None => DefaultRead::Lost,
        Some(row) => match row.read::<DefaultRow>() {
            Some(d) if d.key == decl.name && value_fits(decl, &d.value) => DefaultRead::Accepted(d.value),
            _ => DefaultRead::Unreadable,
        },
    }
}

/// The keys whose default the vault accepted: those of every row of `setting.accepted` that reads. `None`: the
/// first commit's row is gone or does not read, so the list is lost.
pub(crate) fn read_accepted(view: &dyn View) -> Option<BTreeSet<Name>> {
    view.get(&accepted_row_key())?.read::<AcceptedKeys>()?;
    Some(view.scan(&TABLE_ACCEPTED, b"").into_iter().filter_map(|(_, row)| row.read::<AcceptedKeys>()).flat_map(|row| row.keys).collect())
}

/// The accepted default of a key as the commit of an open under its build leaves it: for a key new in the build,
/// whose default [`keys_new_in_build`] writes in that commit, the declared default already. `accepted`: the keys
/// accepted, `None` with the list lost (then nothing is written, and a default that is not there stays lost).
pub(crate) fn default_after_open(view: &dyn View, accepted: Option<&BTreeSet<Name>>, decl: &KeyDecl) -> DefaultRead {
    match read_default(view, decl) {
        DefaultRead::Lost if accepted.is_some_and(|keys| !keys.contains(&decl.name)) => DefaultRead::Accepted(decl.default.clone()),
        read => read,
    }
}

/// Adds an expectation that the row is still as this view saw it: a batch judged on one moment
/// is refused when the row moved before it lands (SG-3).
pub(crate) fn expect_as_seen(view: &dyn View, key: &RowKey, batch: Batch) -> Batch {
    match view.get(key) {
        Some(row) => batch.expect(key.clone(), Expected::Version(row.version())),
        None => batch.expect(key.clone(), Expected::Absent),
    }
}

fn admit(decl: &KeyDecl, place: &SettingPlace) -> Result<(), Refusal> {
    if decl.admits(place.kind()) {
        Ok(())
    } else {
        Err(Refusal::new(
            words::PLACE_NOT_ADMITTED,
            format!("the setting key {} admits no value at a {:?}", decl.name, place.kind()),
        ))
    }
}

pub(crate) fn fits(decl: &KeyDecl, value: &Value) -> Result<(), Refusal> {
    if value_fits(decl, value) {
        Ok(())
    } else {
        Err(Refusal::new(words::WRONG_TYPE, format!("the setting key {} takes a {:?}", decl.name, decl.value_type)))
    }
}

pub(crate) fn value_draft(decl: &KeyDecl, body: &ValueRow) -> Draft {
    Draft::of(slot_row_key(decl, &body.place), value_kind(decl), store_place(&body.place), body)
}

pub(crate) fn pin_draft(decl: &KeyDecl, body: &ValueRow) -> Draft {
    Draft::of(pin_row_key(decl, &body.place), value_kind(decl), store_place(&body.place), body)
}

impl SlotId {
    // A signed change replaces the heads the fold sees. An installation-local
    // change or a vault without a root has only the stored row to check.
    fn check_write<'a>(
        &self,
        view: &dyn View,
        keys: &'a KeyTable,
        mode: WriteMode,
        after: Option<&Value>,
        signer: ChangeSigner,
        folded: Option<&SettingPart>,
    ) -> Result<&'a KeyDecl, Refusal> {
        let decl = keys.require(&self.key)?;
        admit(decl, &self.place)?;
        if let Some(value) = after {
            fits(decl, value)?;
        }
        if let Some(part) = folded.filter(|_| decl.sync != Sync::Install) {
            match mode {
                WriteMode::Value => part.check_next(self, keys, after, signer)?,
                WriteMode::Pin => part.check_next_pin(self, keys, after, signer)?,
            }
        } else {
            crate::change::check_stored_change(view, keys, decl, self.place, after, signer, mode)?;
        }
        Ok(decl)
    }

    fn settled(
        self,
        view: &dyn View,
        keys: &KeyTable,
        mode: WriteMode,
        value: Value,
        signer: ChangeSigner,
        folded: Option<&SettingPart>,
    ) -> Result<Draft, Refusal> {
        let decl = self.check_write(view, keys, mode, Some(&value), signer, folded)?;
        let body = ValueRow {
            key: self.key,
            place: self.place,
            value: RowValue::Set(value),
            standing: SlotStanding::Settled,
        };
        Ok(match mode {
            WriteMode::Value => value_draft(decl, &body),
            WriteMode::Pin => pin_draft(decl, &body),
        })
    }
}

/// Set a local Value under a Grant. The Gate authorizes the caller and applies the batch.
/// In a rooted vault, signed changes instead reach the store through [`crate::projection`].
pub fn set(view: &dyn View, keys: &KeyTable, key: &Name, place: SettingPlace, value: Value) -> Result<Batch, Refusal> {
    set_as(view, keys, key, place, value, ChangeSigner::UnderGrant, None)
}

/// [`set`] by a signer the Gate proved: the key's supplied check is told who signs. `folded` is Setting's part of the
/// folded state in a rooted vault, `None` in a vault with no root.
pub fn set_as(
    view: &dyn View,
    keys: &KeyTable,
    key: &Name,
    place: SettingPlace,
    value: Value,
    signer: ChangeSigner,
    folded: Option<&SettingPart>,
) -> Result<Batch, Refusal> {
    let slot = SlotId { key: key.clone(), place };
    let draft = slot.settled(view, keys, WriteMode::Value, value, signer, folded)?;
    Ok(expect_as_seen(view, &draft.key, Batch::new()).put(draft))
}

/// Clears a key's row at a place. With no row there, the batch changes nothing and still expects
/// the slot to be empty when it lands. A key's supplied check is told "under a Grant", as in [`set`].
pub fn clear(view: &dyn View, keys: &KeyTable, key: &Name, place: SettingPlace) -> Result<Batch, Refusal> {
    clear_as(view, keys, key, place, ChangeSigner::UnderGrant, None)
}

/// [`clear`] by a signer the Gate proved, with the folded state of a rooted vault, as [`set_as`].
pub fn clear_as(view: &dyn View, keys: &KeyTable, key: &Name, place: SettingPlace, signer: ChangeSigner, folded: Option<&SettingPart>) -> Result<Batch, Refusal> {
    let slot = SlotId { key: key.clone(), place };
    let decl = slot.check_write(view, keys, WriteMode::Value, None, signer, folded)?;
    let rk = slot_row_key(decl, &place);
    let present = view.get(&rk).is_some();
    let batch = expect_as_seen(view, &rk, Batch::new());
    Ok(if present { batch.delete(rk) } else { batch })
}

/// Writes an explicit Pin row for `key` at `place`, checked against the key's supplied rule.
pub fn pin_as(
    view: &dyn View,
    keys: &KeyTable,
    key: &Name,
    place: SettingPlace,
    value: Value,
    signer: ChangeSigner,
    folded: Option<&SettingPart>,
) -> Result<Batch, Refusal> {
    let slot = SlotId { key: key.clone(), place };
    let draft = slot.settled(view, keys, WriteMode::Pin, value, signer, folded)?;
    Ok(expect_as_seen(view, &draft.key, Batch::new()).put(draft))
}

/// Clears an explicit Pin row for `key` at `place`.
pub fn clear_pin_as(
    view: &dyn View,
    keys: &KeyTable,
    key: &Name,
    place: SettingPlace,
    signer: ChangeSigner,
    folded: Option<&SettingPart>,
) -> Result<Batch, Refusal> {
    let slot = SlotId { key: key.clone(), place };
    let decl = slot.check_write(view, keys, WriteMode::Pin, None, signer, folded)?;
    let rk = pin_row_key(decl, &place);
    let present = view.get(&rk).is_some();
    let batch = expect_as_seen(view, &rk, Batch::new());
    Ok(if present { batch.delete(rk) } else { batch })
}

/// Writes the default the vault accepts for a key that exists. The pack door uses it after the
/// Gate judged the change of a default ([`crate::classify_default_change`]).
pub fn accept_default(view: &dyn View, keys: &KeyTable, key: &Name, value: Value) -> Result<Batch, Refusal> {
    let decl = keys.require(key)?;
    fits(decl, &value)?;
    let accepted = read_accepted(view).ok_or_else(accepted_list_lost)?;
    let rk = default_row_key(key);
    let batch = expect_as_seen(view, &rk, Batch::new())
        .put(Draft::of(rk, KIND_DEFAULT, store_place(&SettingPlace::Vault), &DefaultRow { key: key.clone(), value }));
    Ok(if accepted.contains(key) { batch } else { put_accepted(view, batch, key) })
}

/// Adds the row that says the vault accepted the default of `key`: the key's own row, never the first commit's.
fn put_accepted(view: &dyn View, batch: Batch, key: &Name) -> Batch {
    let rk = accepted_key_row_key(key);
    let accepted = AcceptedKeys { keys: [key.clone()].into() };
    expect_as_seen(view, &rk, batch).put(Draft::of(rk, KIND_ACCEPTED, store_place(&SettingPlace::Vault), &accepted))
}

fn accepted_list_lost() -> Refusal {
    Refusal::new(
        words::ACCEPTED_LIST_LOST,
        "the list of keys whose default this vault accepted is lost; no default is written again until a holder sets it",
    )
}

/// The first commit's rows (step 2, 4.5): one row per declared key with its default ("It writes
/// one row per key when a vault is made", ARCH-0086 5.1), and the list of the keys accepted. Every
/// row expects to be absent: the first commit lands on an empty store only.
pub fn first_commit(keys: &KeyTable) -> Batch {
    let vault = store_place(&SettingPlace::Vault);
    let mut batch = Batch::new();
    for decl in keys.iter() {
        let rk = default_row_key(&decl.name);
        batch = batch.expect(rk.clone(), Expected::Absent).put(Draft::of(
            rk,
            KIND_DEFAULT,
            vault,
            &DefaultRow { key: decl.name.clone(), value: decl.default.clone() },
        ));
    }
    let accepted = AcceptedKeys { keys: keys.iter().map(|d| d.name.clone()).collect() };
    let rk = accepted_row_key();
    batch.expect(rk.clone(), Expected::Absent).put(Draft::of(rk, KIND_ACCEPTED, vault, &accepted))
}

/// At an open under a new build: the default rows of the keys this build declares that the vault
/// has not accepted yet ("A new key exists only when a new engine build declares it", ARCH-0086
/// 1.5), and for each such key the row that says it is accepted ([`accepted_key_row_key`]). A default row that
/// stands for such a key is taken as it is: another machine accepted the key first and its default row arrived
/// before its row of accepted keys, or the key's name left a list that was merged whole. A key the vault accepted
/// whose row is gone is NOT written again: a lost default reads as the strictest until a holder sets it (SG-2).
/// With the list itself lost, nothing is written.
pub fn keys_new_in_build(view: &dyn View, keys: &KeyTable) -> Result<Batch, Refusal> {
    let accepted = read_accepted(view).ok_or_else(accepted_list_lost)?;
    let vault = store_place(&SettingPlace::Vault);
    let mut batch = Batch::new();
    for decl in keys.iter().filter(|decl| !accepted.contains(&decl.name)) {
        let rk = default_row_key(&decl.name);
        if view.get(&rk).is_none() {
            let default = DefaultRow { key: decl.name.clone(), value: decl.default.clone() };
            batch = batch.expect(rk.clone(), Expected::Absent).put(Draft::of(rk, KIND_DEFAULT, vault, &default));
        }
        batch = put_accepted(view, batch, &decl.name);
    }
    Ok(batch)
}

/// The check for a pack installed while the vault runs (DESIGN.md 3.8, "Keys arrive with a
/// build"): it brings values for keys that exist and no new key. A key it declares must be the
/// build's own declaration, unchanged; every value it brings must be for a key of this build and
/// fit it. The values themselves are proposed defaults; the Gate judges each change.
pub fn check_pack_install(keys: &KeyTable, declared: &[KeyDecl], values: &[(Name, Value)]) -> Result<(), Refusal> {
    for decl in declared {
        match keys.get(&decl.name) {
            None => {
                return Err(Refusal::new(
                    words::NEW_KEY_WHILE_RUNNING,
                    format!("the setting key {} is not in this build; a pack installed while the vault runs brings no new key", decl.name),
                ));
            }
            Some(ours) if ours != decl => {
                return Err(Refusal::new(
                    words::DECLARATION_INVALID,
                    format!("the setting key {} is declared otherwise than in this build", decl.name),
                ));
            }
            Some(_) => {}
        }
    }
    for (key, value) in values {
        let decl = keys.get(key).ok_or_else(|| {
            Refusal::new(
                words::NEW_KEY_WHILE_RUNNING,
                format!("a value for {key}, a key this build does not declare; a pack installed while the vault runs brings no new key"),
            )
        })?;
        fits(decl, value)?;
    }
    Ok(())
}

// PORTED FROM crates/oneiron-setting-contract/src/scope.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/setting/mod.rs @ fc850abbb26
//! The rows of Setting: a value of a key at a place, the default the vault accepted for each key,
//! and the rows that name the keys whose default it accepted. Every move here answers with a `Batch`; the
//! Gate applies it (step 2, 4.1 rule 1).

use crate::compare::value_fits;
use core_decls::setting::{ChangeSigner, KeyDecl, Restore, Sync};
use crate::key::KeyTable;
use crate::shape::{KIND_SHAPE, TABLE_SHAPE};
use crate::slot::{RowWrite, SettingPart, SlotStanding, SlotWrite};
use crate::{KIND_ACCEPTED, KIND_DEFAULT, KIND_VALUE, KIND_VALUE_CONTENT, TABLE_ACCEPTED, TABLE_DEFAULT, TABLE_VALUE};
use crate::{Value, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Axis, Location, Place};
use core_rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Where a value of a key sits: a form of the seam (a pack names it in the input of `setting.set`), defined once there.
pub use core_decls::setting::SettingPlace;

/// How a place is written in the key of a value's row. The key's layout is Setting's, so it stays here.
trait InRowKey {
    fn tag(&self) -> u8;
    /// The ids that name the place, in the order the row's key writes them.
    fn ids(&self) -> Vec<Id>;
}

impl InRowKey for SettingPlace {
    fn tag(&self) -> u8 {
        match self {
            SettingPlace::Vault => 0,
            SettingPlace::Project(_) => 1,
            SettingPlace::Person(_) => 2,
            SettingPlace::Machine(_) => 3,
            SettingPlace::Item(_) => 4,
            SettingPlace::Row(_) => 5,
            SettingPlace::PersonAtRow { .. } => 6,
            SettingPlace::Circle(_) => 7,
        }
    }
    fn ids(&self) -> Vec<Id> {
        match self {
            SettingPlace::Vault => Vec::new(),
            SettingPlace::Project(i)
            | SettingPlace::Person(i)
            | SettingPlace::Machine(i)
            | SettingPlace::Item(i)
            | SettingPlace::Row(i)
            | SettingPlace::Circle(i) => vec![*i],
            SettingPlace::PersonAtRow { row, person } => vec![*row, *person],
        }
    }
}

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

/// The slots that hold a stored value at the row `row` of the kind `kind` as it was made (`made` as for
/// [`row_place_id`]), of every key and every person: what leaves in the commit that removes or erases the row. Asked
/// by the row's kind, key and making, so the answer is the same before the row goes and after it is gone; found by one
/// scan of the stored values, with no table of keys, so a value is named also under a key that did not declare the
/// row's kind or that has left the table (its pack removed).
pub fn values_at_row(view: &dyn View, kind: &Name, row: &RowKey, made: Option<&Id>) -> Vec<SlotId> {
    let id = row_place_id(kind, row, made);
    let stored = view.scan(&TABLE_VALUE, b"").into_iter().filter_map(|(key, _)| slot_of_row_key(&RowKey::new(TABLE_VALUE, key)));
    stored.filter(|slot| slot.place.row() == Some(id)).collect()
}

/// The Pin slots that hold a stored Pin at the row `row` of the kind `kind` as it was made.
pub fn pins_at_row(view: &dyn View, kind: &Name, row: &RowKey, made: Option<&Id>) -> Vec<SlotId> {
    let id = row_place_id(kind, row, made);
    let stored = view
        .scan(&TABLE_VALUE, PIN_PREFIX)
        .into_iter()
        .filter_map(|(key, _)| pin_of_row_key(&RowKey::new(TABLE_VALUE, key)));
    stored.filter(|slot| slot.place.row() == Some(id)).collect()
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
    let cleared_value = |s: &SlotId| {
        clears
            .iter()
            .any(|c| !c.write.value.is_pin() && c.write.key == s.key && c.write.place == s.place)
    };
    let cleared_pin = |s: &SlotId| {
        clears
            .iter()
            .any(|c| c.write.value.is_pin() && c.write.key == s.key && c.write.place == s.place)
    };
    let batch = values_at_row(view, kind, row, made)
        .iter()
        .filter(|s| !cleared_value(s))
        .fold(Batch::new(), |batch, slot| {
            let rk = value_row_key(&slot.key, &slot.place);
            expect_as_seen(view, &rk, batch).delete(rk)
        });
    let batch = pins_at_row(view, kind, row, made)
        .iter()
        .filter(|s| !cleared_pin(s))
        .fold(batch, |batch, slot| {
            let rk = pin_value_row_key(&slot.key, &slot.place);
            expect_as_seen(view, &rk, batch).delete(rk)
        });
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
    /// The read as a value of its key: a row that cannot be read stands as the key's strictest (SG-2), no row as none.
    /// The one place this is written: the read in force, the judgement of a change and the fold's check all ask here.
    pub(crate) fn as_value(&self, decl: &KeyDecl) -> Option<Value> {
        match self {
            SlotRead::Value(v) => Some(v.clone()),
            SlotRead::Unreadable => Some(decl.strictest.clone()),
            SlotRead::NoRow => None,
        }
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

fn key_prefix(key: &Name) -> Vec<u8> {
    let mut k = key.as_str().as_bytes().to_vec();
    k.push(0);
    k
}

/// The key of the row of `setting.value` for one slot. A name has no zero byte, so the prefix
/// `name 0x00` holds exactly the rows of one key.
pub fn value_row_key(key: &Name, place: &SettingPlace) -> RowKey {
    let mut k = key_prefix(key);
    k.push(place.tag());
    place.ids().iter().for_each(|id| k.extend_from_slice(&id.to_stored()));
    RowKey::new(TABLE_VALUE, k)
}

/// The row the value of `decl` at a place is stored in: of `setting.value`, and for a retired key of `setting.shape`,
/// under the same key.
pub fn slot_row_key(decl: &KeyDecl, place: &SettingPlace) -> RowKey {
    let row = value_row_key(&decl.name, place);
    if decl.retired { RowKey::new(TABLE_SHAPE, row.key) } else { row }
}

/// The slot a row of `setting.value` or of `setting.shape` is for, read from its key: a feed entry names a row by its
/// key, so a pack or the Gate learns from it which key changed (DESIGN.md 4.3 item 6).
pub fn slot_of_row_key(row_key: &RowKey) -> Option<SlotId> {
    if row_key.table != TABLE_VALUE && row_key.table != TABLE_SHAPE {
        return None;
    }
    let zero = row_key.key.iter().position(|b| *b == 0)?;
    let key = Name::parse(std::str::from_utf8(&row_key.key[..zero]).ok()?).ok()?;
    let rest = &row_key.key[zero + 1..];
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

/// Disjoint keyspace prefix for explicit Pin rows inside [`TABLE_VALUE`] (and [`TABLE_SHAPE`] for
/// retired keys). A [`Name`] never contains `0x00`, so Pin keys never collide with ordinary Value
/// keys `name 0x00 ...` and `view.scan(&TABLE_VALUE, &key_prefix(key))` stays Value-only.
pub(crate) const PIN_PREFIX: &[u8] = b"\0pin\0";

/// The key of the Pin row of `setting.value` for one slot: `b"\0pin\0"` + [`value_row_key`].
pub fn pin_value_row_key(key: &Name, place: &SettingPlace) -> RowKey {
    let base = value_row_key(key, place);
    let mut k = Vec::with_capacity(PIN_PREFIX.len() + base.key.len());
    k.extend_from_slice(PIN_PREFIX);
    k.extend_from_slice(&base.key);
    RowKey::new(TABLE_VALUE, k)
}

/// The row the Pin of `decl` at a place is stored in: of `setting.value`, and for a retired key of
/// `setting.shape`, under the same key.
pub fn pin_row_key(decl: &KeyDecl, place: &SettingPlace) -> RowKey {
    let row = pin_value_row_key(&decl.name, place);
    if decl.retired { RowKey::new(TABLE_SHAPE, row.key) } else { row }
}

/// The slot a Pin row of `setting.value` or of `setting.shape` is for, read from its key.
pub fn pin_of_row_key(row_key: &RowKey) -> Option<SlotId> {
    if row_key.table != TABLE_VALUE && row_key.table != TABLE_SHAPE {
        return None;
    }
    let rest = row_key.key.strip_prefix(PIN_PREFIX)?;
    slot_of_row_key(&RowKey::new(row_key.table.clone(), rest.to_vec()))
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

/// Reads the row of one slot. A row that does not decode, names another slot or holds a value
/// that does not fit the key reads `Unreadable`.
pub(crate) fn read_slot(view: &dyn View, decl: &KeyDecl, place: &SettingPlace) -> (SlotRead, SlotStanding) {
    let Some(row) = view.get(&slot_row_key(decl, place)) else {
        return (SlotRead::NoRow, SlotStanding::Empty);
    };
    match row.read::<ValueRow>() {
        Some(body) => {
            let standing = body.standing;
            match stored_value(body, &decl.name, place, Some(decl)) {
                Some(v) => (SlotRead::Value(v), standing),
                None => (SlotRead::Unreadable, SlotStanding::Unreadable),
            }
        }
        None => (SlotRead::Unreadable, SlotStanding::Unreadable),
    }
}

/// Reads the Pin row of one slot. A Pin row that does not decode, names another slot, or holds a
/// value that does not fit the key reads `Unreadable` (`SG-2`).
pub fn read_pin_slot(
    view: &dyn View,
    decl: &KeyDecl,
    place: &SettingPlace,
) -> (SlotRead, SlotStanding) {
    let Some(row) = view.get(&pin_row_key(decl, place)) else {
        return (SlotRead::NoRow, SlotStanding::Empty);
    };
    match row.read::<ValueRow>() {
        Some(body) => {
            let standing = body.standing;
            match stored_value(body, &decl.name, place, Some(decl)) {
                Some(v) => (SlotRead::Value(v), standing),
                None => (SlotRead::Unreadable, SlotStanding::Unreadable),
            }
        }
        None => (SlotRead::Unreadable, SlotStanding::Unreadable),
    }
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

/// The supplied check of a change before it is written. In a rooted vault a key that travels is judged by every
/// machine inside the fold, and the answer here is the fold's own, from the heads the act will replace
/// ([`SettingPart::check_next`]). Anywhere else nothing judges afterwards: the check runs against the row
/// ([`crate::check_change`]), and a row in conflict is not passed on.
fn supplied_check(
    view: &dyn View,
    keys: &KeyTable,
    decl: &KeyDecl,
    place: SettingPlace,
    after: Option<&Value>,
    signer: ChangeSigner,
    folded: Option<&SettingPart>,
) -> Result<(), Refusal> {
    match folded {
        Some(part) if decl.sync != Sync::Install => part.check_next(&SlotId { key: decl.name.clone(), place }, keys, after, signer),
        _ => crate::check_change(view, keys, &decl.name, place, after, signer),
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

fn supplied_pin_check(
    view: &dyn View,
    keys: &KeyTable,
    decl: &KeyDecl,
    place: SettingPlace,
    after: Option<&Value>,
    signer: ChangeSigner,
    folded: Option<&SettingPart>,
) -> Result<(), Refusal> {
    match folded {
        Some(part) if decl.sync != Sync::Install => {
            part.check_next_pin(&SlotId { key: decl.name.clone(), place }, keys, after, signer)
        }
        _ => crate::check_pin_change(view, keys, &decl.name, place, after, signer),
    }
}

/// Sets a key's value at a place: a new row, or a new value in the row there.
///
/// This is the write of a vault with no root, and of a `sync: install` key in any vault. In a
/// rooted vault a `sync: vault` key changes by a signed act; the Gate folds it and writes the rows
/// with [`crate::projection`]. Who may make the change, and whether it waits, is judged by the Gate
/// before it applies this batch, with [`crate::classify_change`]. A key whose owning notion supplies a check is
/// checked here as a change made under a Grant against the row alone, the stricter reading; the Owner's own change,
/// and a change in a rooted vault, go through [`set_as`].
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
    let decl = keys.require(key)?;
    admit(decl, &place)?;
    fits(decl, &value)?;
    supplied_check(view, keys, decl, place, Some(&value), signer, folded)?;
    let body = ValueRow {
        key: key.clone(),
        place,
        value: RowValue::Set(value),
        standing: SlotStanding::Settled,
    };
    let draft = value_draft(decl, &body);
    Ok(expect_as_seen(view, &draft.key, Batch::new()).put(draft))
}

/// Clears a key's row at a place. With no row there, the batch changes nothing and still expects
/// the slot to be empty when it lands. A key's supplied check is told "under a Grant", as in [`set`].
pub fn clear(view: &dyn View, keys: &KeyTable, key: &Name, place: SettingPlace) -> Result<Batch, Refusal> {
    clear_as(view, keys, key, place, ChangeSigner::UnderGrant, None)
}

/// [`clear`] by a signer the Gate proved, with the folded state of a rooted vault, as [`set_as`].
pub fn clear_as(view: &dyn View, keys: &KeyTable, key: &Name, place: SettingPlace, signer: ChangeSigner, folded: Option<&SettingPart>) -> Result<Batch, Refusal> {
    let decl = keys.require(key)?;
    admit(decl, &place)?;
    supplied_check(view, keys, decl, place, None, signer, folded)?;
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
    let decl = keys.require(key)?;
    admit(decl, &place)?;
    fits(decl, &value)?;
    supplied_pin_check(view, keys, decl, place, Some(&value), signer, folded)?;
    let body = ValueRow {
        key: key.clone(),
        place,
        value: RowValue::Set(value),
        standing: SlotStanding::Settled,
    };
    let draft = pin_draft(decl, &body);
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
    let decl = keys.require(key)?;
    admit(decl, &place)?;
    supplied_pin_check(view, keys, decl, place, None, signer, folded)?;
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

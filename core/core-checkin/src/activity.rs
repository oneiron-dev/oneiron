//! The activity entry of an erase (the owner's ruling ERASE-WAIT, 2 Dec 2026): with two or more Owners an erase goes
//! at once after its confirm, and "the erase is written to the vault's activity log (who, what, when), where any
//! owner sees it". No one is notified.
//!
//! What Check-in keeps: one row per erase, written by the erase's own commit (the Gate adds [`record_erase`] to the
//! erase's batch), in a table of its own, so the delete of the erased row leaves it standing. It travels like any
//! row of the vault, so every Owner reads the same entries on every machine. What it can NOT reach: it holds the
//! erased row's KEY, never its bytes; it reads no other table; it gives no one a right to read it: the read verb is
//! the Gate's, and only an Owner of the vault calls it.
//!
//! The erase of the WHOLE vault (or its delete) writes an entry too, in the same commit; it ends with the vault it
//! records. The other Owners keep it only as far as they keep the vault: nothing copies it into their own vaults.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::Holder;
use core_people::PersonId;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use serde::{Deserialize, Serialize};

/// The erase entries of the vault's activity, keyed by the entry's id.
pub const TABLE_ACTIVITY: Name = Name::new("checkin.activity");
pub const KIND_ERASE_ENTRY: Name = Name::new("checkin.erase_entry");
pub(crate) const PURPOSE_ERASE_ENTRY: Purpose = Purpose::new("checkin.erase_entry");

/// What an erase erased: one row, by its key; a person (their row's key is their id, so it is not kept: CK23); or
/// the whole vault.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Erased {
    Row(RowKey),
    Person,
    WholeVault,
}

/// One erase, as every Owner of the vault reads it: who, the verb, the moment, what.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EraseEntry {
    /// The proved actor of the erase: a person, or a pack or machine for work no person started.
    pub by: Holder,
    pub verb: Name,
    pub at: Moment,
    pub what: Erased,
}

/// The key of an entry: made from the erase's own act id, so one act is one entry and the key names nobody (CK23:
/// no one holding a person's id can recompute it and learn which erases they made or underwent).
pub fn erase_entry_key(act: Id) -> RowKey {
    RowKey::by_id(TABLE_ACTIVITY, Id::of(PURPOSE_ERASE_ENTRY, &[&act.to_stored()]))
}

/// The entry of the erase `act`, for the erase's own batch: the Gate joins it to the batch that deletes what is
/// erased, so both land in one commit or neither does. `erased` is the person the act erases, if any: their id is
/// written nowhere in the entry, not even as its `by` when they erase themselves (CK23 in the same commit). The
/// same act entered twice is refused by its expectation.
pub fn record_erase(entry: &EraseEntry, act: Id, erased: Option<PersonId>, place: Place) -> Batch {
    let key = erase_entry_key(act);
    let entry = erased.and_then(|person| without(entry, &key.key, person)).unwrap_or_else(|| entry.clone());
    Batch::new().expect(key.clone(), Expected::Absent).put(Draft::of(key, KIND_ERASE_ENTRY, place, &entry))
}

/// The entry with `person` taken out of it, or None when it does not name them: `by` becomes a stand-in made from
/// the entry's key (never from the person, `ask::PURPOSE_ERASED` as in every ask), a row keyed by their id becomes
/// `Erased::Person`. The rest is the vault's record and stays as it was.
fn without(entry: &EraseEntry, key: &[u8], person: PersonId) -> Option<EraseEntry> {
    let names_them = matches!(&entry.what, Erased::Row(row) if row.key == person.0.to_stored());
    let made_by_them = entry.by.person_id() == Some(person.0);
    if !made_by_them && !names_them {
        return None;
    }
    let mut entry = entry.clone();
    if made_by_them {
        entry.by = Holder::person(Id::of(crate::ask::PURPOSE_ERASED, &[PURPOSE_ERASE_ENTRY.as_str().as_bytes(), key]));
    }
    if names_them {
        entry.what = Erased::Person;
    }
    Some(entry)
}

/// Every erase entry of the vault, oldest first (by moment, then by key: the same in every order).
pub fn read_erase_entries(view: &dyn View) -> Vec<EraseEntry> {
    let mut entries: Vec<(Moment, Vec<u8>, EraseEntry)> =
        view.scan(&TABLE_ACTIVITY, &[]).into_iter().filter_map(|(key, row)| row.read::<EraseEntry>().map(|e| (e.at, key, e))).collect();
    entries.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    entries.into_iter().map(|(_, _, e)| e).collect()
}

/// CK23 for the entries, a part of [`crate::erase_person`]: an entry the erased person made or that names them is
/// rewritten in place by [`without`]; its key, made from the act, names nobody and stays.
pub(crate) fn erase_person_from_entries(view: &dyn View, person: PersonId) -> Batch {
    let mut batch = Batch::new();
    for (key, stored) in view.scan(&TABLE_ACTIVITY, &[]) {
        let Some(entry) = stored.read::<EraseEntry>().and_then(|entry| without(&entry, &key, person)) else { continue };
        let key = RowKey::new(TABLE_ACTIVITY, key);
        batch = batch.expect(key.clone(), Expected::Version(stored.version())).put(Draft::of(key, KIND_ERASE_ENTRY, stored.place, &entry));
    }
    batch
}

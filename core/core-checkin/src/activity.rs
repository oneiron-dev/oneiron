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
const PURPOSE_ERASE_ENTRY: Purpose = Purpose::new("checkin.erase_entry");
const PURPOSE_ERASED_ERASER: Purpose = Purpose::new("checkin.erase_entry.erased_eraser");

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

/// The key of an entry: one erase of one thing by one person at one moment is one entry.
pub fn erase_entry_key(entry: &EraseEntry) -> RowKey {
    let what = match &entry.what {
        Erased::Row(key) => [key.table.as_str().as_bytes(), b"\0", &key.key].concat(),
        Erased::Person => b"person".to_vec(),
        Erased::WholeVault => Vec::new(),
    };
    let id = Id::of(PURPOSE_ERASE_ENTRY, &[&entry.by.id.to_stored(), entry.verb.as_str().as_bytes(), &entry.at.0.to_le_bytes(), &what]);
    RowKey::by_id(TABLE_ACTIVITY, id)
}

/// The entry of an erase, for the erase's own batch: the Gate joins it to the batch that deletes what is erased, so
/// both land in one commit or neither does. The same entry written twice is refused by its expectation.
pub fn record_erase(entry: &EraseEntry, place: Place) -> Batch {
    let key = erase_entry_key(entry);
    Batch::new().expect(key.clone(), Expected::Absent).put(Draft::of(key, KIND_ERASE_ENTRY, place, entry))
}

/// Every erase entry of the vault, oldest first (by moment, then by key: the same in every order).
pub fn read_erase_entries(view: &dyn View) -> Vec<EraseEntry> {
    let mut entries: Vec<(Moment, Vec<u8>, EraseEntry)> =
        view.scan(&TABLE_ACTIVITY, &[]).into_iter().filter_map(|(key, row)| row.read::<EraseEntry>().map(|e| (e.at, key, e))).collect();
    entries.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    entries.into_iter().map(|(_, _, e)| e).collect()
}

/// CK23 for the entries, a part of [`crate::erase_person`]: an entry the erased person made stays, its `by` a
/// stand-in made from the entry's key (never from the person), and an entry that names a row keyed by their id
/// names `Erased::Person`. The rest of the entry is the vault's record and stays as it was.
pub(crate) fn erase_person_from_entries(view: &dyn View, person: PersonId) -> Batch {
    let mut batch = Batch::new();
    for (key, stored) in view.scan(&TABLE_ACTIVITY, &[]) {
        let Some(mut entry) = stored.read::<EraseEntry>() else { continue };
        let names_them = matches!(&entry.what, Erased::Row(row) if row.key == person.0.to_stored());
        let made_by_them = entry.by.person_id() == Some(person.0);
        if !made_by_them && !names_them {
            continue;
        }
        if made_by_them {
            entry.by = Holder::person(Id::of(PURPOSE_ERASED_ERASER, &[&key]));
        }
        if names_them {
            entry.what = Erased::Person;
        }
        let key = RowKey::new(TABLE_ACTIVITY, key);
        batch = batch.expect(key.clone(), Expected::Version(stored.version())).put(Draft::of(key, KIND_ERASE_ENTRY, stored.place, &entry));
    }
    batch
}

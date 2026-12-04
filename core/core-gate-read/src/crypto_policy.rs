//! The encryption switch in a vault, as far as the Gate's read side carries it (the switch's design, version 2,
//! parts 8 and 9): the ONE read of the policy that every seal to a public key and every open of a capsule is
//! handed, and the vault's inventory of capsules as stored rows.
//!
//! - [`policy_read`] makes Secret's read ([`PolicyRead`]) from Setting's read of `vault.crypto_policy` on one
//!   snapshot. Nothing keeps it between two seals: a body asks for it at the seal, on the view it runs on.
//! - A capsule's registration is a row of the kind `secret.capsule_registration`, found by the capsule's id
//!   ([`store_registration`], in the one batch that stores or sends the capsule; [`retire_registration`], in the batch
//!   that ends it).
//! - [`not_under_read`] answers the question "which live rows are not under read" from those rows alone. It opens
//!   nothing, needs no key and can NOT reach a capsule's bytes: a registration holds none.

use core_base::fingerprint::Id;
use core_base::register::Name;
use core_decls::setting::{SlotStanding, Value};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, RowKey, View};
use core_secret::inventory::{KIND_CAPSULE_REGISTRATION, TABLE_CAPSULE_REGISTRATION};
use core_secret::policy::KEY_CRYPTO_POLICY;
use core_secret::{PolicyRead, PolicyStanding, Registration};
use core_setting::{KeyTable, ReadAt};
use std::collections::{BTreeMap, BTreeSet};

/// THE ONE READ of the encryption policy: Setting's value in force of `vault.crypto_policy` at the vault with the
/// standing of its slot, and whether this copy has joined a live machine (`joined`; a restored copy that has not
/// is never sealed under: the live vault's policy stands). A table that declares no such key, or rows that do not
/// read, give the strict end: an absent value on a slot that cannot be read, under which no public key is sealed
/// to and no capsule opens. It reads one key and can NOT change it.
pub fn policy_read(view: &dyn View, keys: &KeyTable, joined: bool) -> PolicyRead {
    let restored_copy = !joined;
    match core_setting::value_in_force(view, keys, &KEY_CRYPTO_POLICY, &ReadAt::vault()) {
        Ok(in_force) => PolicyRead { value: in_force.value, standing: standing(in_force.standing), restored_copy },
        Err(_) => PolicyRead { value: Value::Absent, standing: PolicyStanding::Unreadable, restored_copy },
    }
}

/// Setting's standing of a slot as Secret names it, name for name.
fn standing(of_the_slot: SlotStanding) -> PolicyStanding {
    match of_the_slot {
        SlotStanding::Empty => PolicyStanding::Empty,
        SlotStanding::Settled => PolicyStanding::Settled,
        SlotStanding::Pending => PolicyStanding::Pending,
        SlotStanding::Held => PolicyStanding::Held,
        SlotStanding::Conflict => PolicyStanding::Conflict,
        SlotStanding::Unreadable => PolicyStanding::Unreadable,
    }
}

impl crate::types::ReadState {
    /// [`policy_read`] on this read state: its snapshot, its table of keys, and whether its copy has joined.
    pub fn crypto_policy(&self) -> PolicyRead {
        policy_read(&self.snapshot, &self.tables.keys, self.copy.joined)
    }
}

/// THE ONE ANSWER to "does this act write the crypto policy": an act of a kind of Setting's whose writes (a set or a
/// batch) name `vault.crypto_policy`. The signer asks it to sign the act under the policy act's rule, and the fold
/// asks it to hold the act to the signature line, so the two never disagree. It reads the payload and can NOT reach
/// a row or a key.
pub fn writes_the_policy(kind: &Name, payload: &[u8]) -> bool {
    [core_setting::ACT_SET, core_setting::ACT_BATCH].contains(kind)
        && core_setting::SettingActPayload::decode(payload).is_some_and(|payload| payload.writes.iter().any(|write| write.key == KEY_CRYPTO_POLICY))
}

/// The values of `vault.crypto_policy` that an act on it REPLACES: the latest acts on the policy's slot among the act's
/// own `ancestors` (an act cannot pretend it did not see one it was written after), each value read from the act that
/// wrote it in the log. A function of the act's ancestry alone, so every machine judges the act alike in every order
/// of arrival, and never by the value in force when this machine happens to fold it (the second readings of the
/// switch's join 2, the HIGH). The walk starts at the slot's heads and goes back through the acts each one names as
/// seen, only through acts that are not ancestors: the latest ancestor is the first one met on every path. A head
/// whose value does not read (a clear, bytes no value reads from, an act the log does not hand) is handed as the
/// absent value, the key's strictest end. What it can NOT reach: a row other than the log's acts, or any write.
pub(crate) fn policy_heads_replaced(view: &dyn View, setting: &core_setting::SettingPart, ancestry: &core_vault::Ancestry, ancestors: &BTreeSet<Id>) -> Vec<Value> {
    use core_setting::{SettingActPayload, SettingPlace, SlotId, SlotWrite, Written};
    let slot = SlotId { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault };
    let write_of = |id: &Id| -> Option<SlotWrite> {
        let act = core_vault::log::act(view, &core_vault::ActId(*id))?;
        SettingActPayload::decode(&act.body.payload)?.writes.into_iter().find(|w| w.key == slot.key && w.place == slot.place)
    };
    let (mut todo, mut walked, mut latest) = (setting.heads(&slot), BTreeSet::new(), BTreeMap::new());
    while let Some(id) = todo.pop() {
        if !walked.insert(id) {
            continue;
        }
        let write = write_of(&id);
        if ancestors.contains(&id) {
            let value = match write.map(|w| w.value) {
                Some(Written::Set(bytes)) => postcard::from_bytes::<Value>(&bytes).unwrap_or(Value::Absent),
                _ => Value::Absent,
            };
            latest.insert(id, value);
            continue;
        }
        match write {
            Some(w) => todo.extend(w.seen.into_iter().filter(|s| setting.holds(s))),
            // An act of the slot the log does not hand: what it saw cannot be walked, so the strictest end stands in.
            None => drop(latest.insert(id, Value::Absent)),
        }
    }
    let met: Vec<Id> = latest.keys().copied().collect();
    latest.retain(|id, _| !met.iter().any(|later| later != id && ancestry.is_ancestor(&core_vault::ActId(*id), &core_vault::ActId(*later))));
    latest.into_values().collect()
}

/// The key of the row that holds the registration of the capsule `capsule` (the digest of the capsule's bytes).
pub fn registration_key(capsule: Id) -> RowKey {
    RowKey::by_id(TABLE_CAPSULE_REGISTRATION, capsule)
}

/// Adds the registration's row to `batch`: the ONE batch that stores or sends its capsule, so both land whole or
/// not at all. The row is written in the stored form with names, so a field a later build adds still reads.
pub fn store_registration(batch: Batch, place: Place, registration: &Registration) -> Batch {
    let row = Draft::in_form(registration_key(registration.capsule), KIND_CAPSULE_REGISTRATION, place, registration).expect("a registration is plain data: ids, numbers and names");
    batch.put(row)
}

/// Retires the registration with its capsule: the batch that ends the capsule deletes the registration's row.
pub fn retire_registration(batch: Batch, capsule: Id) -> Batch {
    batch.delete(registration_key(capsule))
}

/// The registration stored for the capsule `capsule`; none when the capsule was made before the inventory or its
/// registration was retired. For Secret's `in_inventory`, which checks it against the capsule and never obeys it.
pub fn registration_of(view: &dyn View, capsule: Id) -> Option<Registration> {
    view.get(&registration_key(capsule))?.read_in_form().ok()
}

/// The vault's inventory as stored: the registration of every live capsule, and the keys of the rows of the table
/// that do not read as one (reported, never skipped: a row that cannot be read is not known to be under "read").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    pub live: Vec<Registration>,
    pub unreadable: Vec<RowKey>,
}

impl Inventory {
    /// One pass over the table of registrations. It reads no other table.
    pub fn read(view: &dyn View) -> Inventory {
        let mut inventory = Inventory::default();
        for (key, row) in view.scan(&TABLE_CAPSULE_REGISTRATION, &[]) {
            match row.read_in_form::<Registration>() {
                Ok(registration) if registration_key(registration.capsule).key == key => inventory.live.push(registration),
                _ => inventory.unreadable.push(RowKey { table: TABLE_CAPSULE_REGISTRATION, key }),
            }
        }
        inventory
    }

    /// True when the question's answer is "none": nothing is left that the policy does not read.
    pub fn is_none(&self) -> bool {
        self.live.is_empty() && self.unreadable.is_empty()
    }
}

/// THE QUESTION (the switch's design, part 9): the live rows whose class, list, object epoch and payload cipher
/// are not under "read" in the policy in force. A point under "leaving" is in the answer: it is read only while
/// it is wrapped again. Under a value that is no readable policy every live row is in the answer, since this build
/// cannot know which points left. Rows that do not read as a registration are answered beside them. From stored
/// rows alone: nothing is opened and no key is asked for.
pub fn not_under_read(view: &dyn View, policy: &PolicyRead) -> Inventory {
    let mut inventory = Inventory::read(view);
    // Secret's one rule of "read alone" (`PolicyRead::reads_under_read_alone`): false under an unreadable policy.
    inventory.live.retain(|registration| !policy.reads_under_read_alone(registration));
    inventory
}

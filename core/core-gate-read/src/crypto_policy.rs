//! The encryption switch in a vault, as far as the Gate's read side carries it (the switch's design, version 2,
//! parts 8 and 9): the ONE read of the policy that every seal to a public key and every open of a capsule is
//! handed, and the vault's inventory of capsules as stored rows.
//!
//! - [`policy_read`] makes Secret's read ([`PolicyRead`]) from Setting's read of `vault.crypto_policy` on one
//!   snapshot. Nothing keeps it between two seals: a body asks for it at the seal, on the view it runs on.
//! - A capsule's registration is a row of the kind `secret.capsule_registration`, found by the capsule's id
//!   ([`registration_key`]) and written in the one batch that stores or sends the capsule ([`store_registration`]).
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
use std::collections::BTreeSet;

/// THE ONE READ of the encryption policy: Setting's value in force of `vault.crypto_policy` at the vault with the
/// standing of its slot, and whether this copy has joined a live machine (`joined`; a restored copy that has not
/// is never sealed under: the live vault's policy stands). A table that declares no such key, or rows that do not
/// read, give the strict end: an absent value on a slot that cannot be read, under which no public key is sealed
/// to and no capsule opens. It reads one key and can NOT change it. A seal or an open reads it through
/// [`crate::types::ReadState::crypto_policy`], which hands the value of every head under a Conflict and holds seals on
/// a copy joined on the Owner's word: this function alone gives neither.
pub fn policy_read(view: &dyn View, keys: &KeyTable, joined: bool) -> PolicyRead {
    let restored_copy = !joined;
    match core_setting::value_in_force(view, keys, &KEY_CRYPTO_POLICY, &ReadAt::vault()) {
        Ok(in_force) => PolicyRead { value: in_force.value, standing: standing(in_force.standing), restored_copy, heads: Vec::new() },
        Err(_) => PolicyRead { value: Value::Absent, standing: PolicyStanding::Unreadable, restored_copy, heads: Vec::new() },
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
    /// [`policy_read`] on this read state: its snapshot, its table of keys, and whether its copy has joined. In a vault
    /// whose log holds a join on the Owner's word that no other machine is left (on every machine, not only the copy
    /// that landed), the policy the backup held reads Unreadable FOR SEALING ([`stated_again_after_the_join`]) until
    /// the Owner states it again by an act of his own written after the join (`fold::policy_restated_by_an_owner`);
    /// what it covers still opens.
    ///
    /// Under a Conflict it hands the value of every head of the slot as well ([`PolicyRead::heads`], Setting's counted
    /// values of the heads through refused acts): a point opens only where every head covers it.
    pub fn crypto_policy(&self) -> PolicyRead {
        let mut read = policy_read(&self.snapshot, &self.tables.keys, self.copy.joined);
        if read.standing == PolicyStanding::Conflict {
            let slot = core_setting::SlotId { key: KEY_CRYPTO_POLICY, place: core_setting::SettingPlace::Vault };
            let heads = self.folded.setting.heads(&slot);
            read.heads = self.folded.setting.values_replaced(&slot, &self.tables.keys, &heads, &BTreeSet::new()).unwrap_or_else(|| vec![Value::Absent]);
        }
        // Every join on the Owner's word the fold holds (Replica's part: alike on every machine that folded the
        // join act), with this copy's own row: a machine that came into the
        // vault after the join holds as the landed copy does.
        let joins = self.folded.copies.joined_on_owners_word.values().copied().chain(core_replica::copies::joined_on_owners_word(&self.snapshot));
        let restated = |join: core_vault::ActId| {
            stated_again_after_the_join(&self.folded.setting, &self.tables.keys, &self.folded.values.ancestry, &join, &read.value)
                && crate::fold::policy_restated_by_an_owner(&self.folded, &self.snapshot, &join)
        };
        if joins.into_iter().any(|join| !restated(join)) {
            read.standing = PolicyStanding::Unreadable;
        }
        read
    }
}

/// The switch's design, part 15, R7 (the switch review's second HIGH): a backup landed and joined on the Owner's word
/// `replica.no_other_machine_left` (`join`) brings its log, its old acts on the policy among them; sealed under, that
/// old policy would put back in force what the lost machines' later acts counted as nothing. True only when the value
/// in force (`in_force`) states a revision above every value that stood at the join (the counted values among the
/// join act's own ancestors; revision 1 where none): an act written after the join stated it again, one revision up,
/// under the policy's own eight conditions. What it can NOT reach: a row, a key, or any write.
pub(crate) fn stated_again_after_the_join(setting: &core_setting::SettingPart, keys: &KeyTable, ancestry: &core_vault::Ancestry, join: &core_vault::ActId, in_force: &Value) -> bool {
    use core_secret::policy::revision_of;
    let slot = core_setting::SlotId { key: KEY_CRYPTO_POLICY, place: core_setting::SettingPlace::Vault };
    let before_the_join: BTreeSet<Id> = ancestry.ancestors(join).into_iter().map(|act| act.0).collect();
    let at_the_join = setting.values_replaced(&slot, keys, &[], &before_the_join).unwrap_or_else(|| vec![Value::Absent]);
    // A value no grammar's fields read stands for no revision: the read of it is Unreadable anyway, and no value may
    // hold every later revision back for good.
    let stood = at_the_join.iter().filter_map(revision_of).max().unwrap_or(1);
    revision_of(in_force).is_some_and(|revision| revision > stood)
}

/// THE ONE ANSWER to "does this act write the crypto policy": an act of a kind of Setting's whose writes (a set or a
/// batch) name `vault.crypto_policy`. The signer asks it to sign the act under the policy act's rule, and the fold
/// asks it to hold the act to the signature line, so the two never disagree. It reads the payload and can NOT reach
/// a row or a key.
pub fn writes_the_policy(kind: &Name, payload: &[u8]) -> bool {
    [core_setting::ACT_SET, core_setting::ACT_BATCH].contains(kind)
        && core_setting::SettingActPayload::decode(payload).is_some_and(|payload| payload.writes.iter().any(|write| write.key == KEY_CRYPTO_POLICY))
}

/// The values of `vault.crypto_policy` that an act on it REPLACES: Setting's one answer
/// ([`core_setting::SettingPart::values_replaced`]) for the act's write on the policy, the very values Setting's judge
/// hands the policy's check, through refused acts. A function of the acts held and the act's own `ancestors`, so every
/// machine judges the act alike in every order of arrival, and never by the value in force when this machine happens
/// to fold it. A table that declares no policy key hands the absent value, the key's strictest end. What it can NOT
/// reach: a row, the log, or any write.
pub(crate) fn policy_values_replaced(setting: &core_setting::SettingPart, keys: &KeyTable, payload: &[u8], ancestors: &BTreeSet<Id>) -> Vec<Value> {
    let writes = core_setting::SettingActPayload::decode(payload).map(|p| p.writes).unwrap_or_default();
    let on_the_policy = writes.into_iter().filter(|w| w.key == KEY_CRYPTO_POLICY);
    on_the_policy
        .flat_map(|w| setting.values_replaced(&core_setting::SlotId { key: w.key, place: w.place }, keys, &w.seen, ancestors).unwrap_or_else(|| vec![Value::Absent]))
        .collect()
}

/// The values an act writes on `vault.crypto_policy` (Setting's one read of a payload,
/// [`core_setting::SettingActPayload::values_written`]).
pub(crate) fn policy_values_written(kind: &Name, payload: &[u8]) -> Vec<Value> {
    core_setting::SettingActPayload::values_written(kind, payload, &KEY_CRYPTO_POLICY)
}

/// The highest signature line the policy's values among an act's own ancestors ask (format 1 when none asks one): what
/// S1 of the pin line reads for an act that binds an owner key or gives the Owner's Grant, the same on every machine.
pub(crate) fn line_among(setting: &core_setting::SettingPart, keys: &KeyTable, ancestry: &core_vault::Ancestry, act: &core_vault::ActId) -> u8 {
    let slot = core_setting::SlotId { key: KEY_CRYPTO_POLICY, place: core_setting::SettingPlace::Vault };
    let ancestors: BTreeSet<Id> = ancestry.ancestors(act).into_iter().map(|a| a.0).collect();
    let values = setting.values_replaced(&slot, keys, &[], &ancestors).unwrap_or_default();
    values.iter().filter_map(core_secret::policy::line_asked).max().unwrap_or(core_secret::SIGNATURE_FORMAT)
}

/// Line 2 is ENTERED only where every key that signs as an Owner holds hash-based pins (the switch review, its first
/// HIGH): a key with none signs no act at that line, so a raise by another would leave its Owner with no say over
/// the policy for good. An act whose `written` values ask a line of format 2 or above, higher than every value it
/// REPLACED asks (`before`; revision 1 where it replaced none), is refused while one of `owner_keys` holds no pins
/// (`pinned`, judged by the caller among the act's own ancestors), and while there is NO such key (the sequences
/// reading's HIGH: a hosted vault's root, which is no Owner's key, raising before the Owner's first key is bound and
/// pinned would leave that key below the line for good). A key pins itself at its enrolment (Vault's
/// `fold_pins_offered`, taken at its binding). An act that keeps or lowers the line is not judged here. What it can NOT reach: a row, a key's
/// secret part, or any write.
pub(crate) fn owners_pinned_for_a_raise(written: &[Value], before: &[Value], owner_keys: &[core_secret::PublicKey], pinned: impl Fn(&core_secret::PublicKey) -> bool) -> Result<(), core_base::register::Refusal> {
    use core_secret::policy::line_asked;
    let asked = written.iter().filter_map(line_asked).max();
    let replaced = before.iter().filter_map(line_asked).max().unwrap_or(core_secret::SIGNATURE_FORMAT);
    let Some(asked) = asked.filter(|asked| *asked >= core_secret::SIGNATURE_FORMAT_DUAL && *asked > replaced) else {
        return Ok(());
    };
    if owner_keys.is_empty() {
        let why = format!("the act raises the signature line to format {asked} while no key signs as an Owner: the Owner's first key is bound and pinned first");
        return Err(core_base::register::Refusal::new(core_secret::words::POLICY_LINE_OWNER_KEY_NOT_PINNED, why));
    }
    match owner_keys.iter().find(|key| !pinned(key)) {
        None => Ok(()),
        Some(key) => Err(core_base::register::Refusal::new(
            core_secret::words::POLICY_LINE_OWNER_KEY_NOT_PINNED,
            format!("the act raises the signature line to format {asked} while the Owner's key {} holds no hash-based pins: it could sign no act on the policy after it", key.id()),
        )),
    }
}

/// THE CLOSE NAMES WHAT IT DROPS (the switch review's close MED): an act whose `written` values of the policy CLOSE
/// a window (`closes` stated) is refused while a live registration stands at a point that leaves, [`not_under_read`]
/// under the value written, unless the value's own `drops` (grammar 2, the Owner's screen's list, so the SIGNED
/// record names it) holds each of them; a registration that does not read is named by its capsule's id, the key of
/// its row. A value with no `drops` (grammar 1, an old record) names none: its close stands only where it drops
/// nothing live. An act that closes nothing is not judged here. What it can NOT reach: a capsule's bytes, a key, or
/// any write.
pub fn close_names_its_drops(view: &dyn View, written: &[Value]) -> Result<(), core_base::register::Refusal> {
    let catalogue = core_secret::rule::catalogue_facts();
    let closing = written.iter().filter_map(|value| core_secret::policy::Policy::read(value, &catalogue).ok().filter(|policy| policy.closes.is_some()).map(|policy| (value, policy.drops)));
    for (value, named) in closing {
        let after = PolicyRead { value: value.clone(), standing: PolicyStanding::Settled, restored_copy: false, heads: Vec::new() };
        let left = not_under_read(view, &after);
        let unnamed_live = left.live.iter().map(|registration| registration.capsule).find(|capsule| !named.contains(capsule));
        let unnamed_unreadable = left.unreadable.iter().find(|row| !named.iter().any(|capsule| registration_key(*capsule) == **row)).map(|row| row.key.clone());
        if let Some(capsule) = unnamed_live {
            let why = format!("the close drops the live capsule {capsule:?}, which the value's drops do not name: the close names every capsule it drops");
            return Err(core_base::register::Refusal::new(core_secret::words::POLICY_CLOSE_DROPS_UNNAMED, why));
        }
        if let Some(row) = unnamed_unreadable {
            let why = format!("the close drops a registration that does not read (row {row:?}), which the value's drops do not name by its capsule's id");
            return Err(core_base::register::Refusal::new(core_secret::words::POLICY_CLOSE_DROPS_UNNAMED, why));
        }
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;
    use core_secret::policy::Policy;

    fn key(seed: u8) -> core_secret::PublicKey {
        let mut stored = [core_secret::SIGNATURE_FORMAT; 33];
        stored[1..].fill(seed);
        core_secret::PublicKey::from_stored(&stored).expect("a key of this test")
    }

    // Guards against a raise that locks out an Owner whose key holds no pins.
    #[test]
    fn the_line_is_raised_to_format_2_only_while_every_owners_key_holds_pins() {
        let pinned_key = key(1);
        let keys = [pinned_key, key(2)];
        let raise = Policy { signed_as: 2, ..Policy::default_of_the_build().next_revision() }.to_value();
        assert_eq!(
            owners_pinned_for_a_raise(&[raise.clone()], &[], &keys, |key| *key == pinned_key).unwrap_err().word,
            core_secret::words::POLICY_LINE_OWNER_KEY_NOT_PINNED,
            "a second Owner's key holds no pins"
        );
        assert_eq!(
            owners_pinned_for_a_raise(&[raise.clone()], &[], &[], |_| true).unwrap_err().word,
            core_secret::words::POLICY_LINE_OWNER_KEY_NOT_PINNED,
            "no key signs as an Owner"
        );
        assert!(
            owners_pinned_for_a_raise(&[raise], &[], &keys[..1], |key| *key == pinned_key).is_ok(),
            "every Owner's key holds pins"
        );
        let keep = Policy::default_of_the_build().next_revision().to_value();
        assert!(
            owners_pinned_for_a_raise(&[keep], &[], &[], |_| false).is_ok(),
            "an act that does not raise the line is not judged here"
        );
    }
}

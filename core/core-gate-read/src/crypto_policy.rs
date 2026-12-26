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
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, SetBy, SlotStanding, Value};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, RowKey, View};
use core_secret::inventory::{KIND_CAPSULE_REGISTRATION, TABLE_CAPSULE_REGISTRATION};
use core_secret::policy::KEY_CRYPTO_POLICY;
use core_secret::signing::{
    DUAL_SUITE_NAME_ED25519_MLDSA87, DUAL_SUITE_NAME_ED25519_SLHDSA, SEED_BATCH_DUAL_SUITE,
};
use core_secret::{DualSuite, PolicyRead, PolicyStanding, Registration};
use core_setting::{Caller, KeyTable, MayChange, ReadAt};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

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

/// Stored wire version for direct per-receipt signatures (legacy classical Ed25519-only and
/// direct v1 Ed25519 + ML-DSA-87 receipts). Byte-identical to `core_rows::form::FORM_V1`.
pub const RECEIPT_WIRE_V1: u8 = 1;
/// Stored wire version for v2 group-commit batch receipts (N4=B: versioned batch head, leaf,
/// domain-separated Merkle inclusion proof, and authorized place openings).
pub const RECEIPT_WIRE_V2_BATCH: u8 = 2;

/// Stored wire version discriminator for receipt proof dispatch. Verifiers MUST dispatch strictly
/// by stored wire version, never by whatever suite is currently configured.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ReceiptWireVersion {
    /// Wire version 1: direct per-receipt signature (`ReceiptSignature`).
    DirectV1,
    /// Wire version 2: group-commit batch receipt with Merkle inclusion proof.
    GroupBatchV2,
}

impl ReceiptWireVersion {
    /// Parses the stored wire version byte strictly. Unknown bytes return `None`.
    pub const fn from_wire_byte(byte: u8) -> Option<Self> {
        match byte {
            RECEIPT_WIRE_V1 => Some(Self::DirectV1),
            RECEIPT_WIRE_V2_BATCH => Some(Self::GroupBatchV2),
            _ => None,
        }
    }

    /// The canonical wire version byte.
    pub const fn to_wire_byte(self) -> u8 {
        match self {
            Self::DirectV1 => RECEIPT_WIRE_V1,
            Self::GroupBatchV2 => RECEIPT_WIRE_V2_BATCH,
        }
    }
}

/// Risky Vault Setting key selecting the dual signature suite for new v2 group-commit batch roots.
/// Seed default is `ed25519+slh-dsa-sha2-256s`; `ed25519+ml-dsa-87` is selectable only by the
/// Owner or under a standing Owner Grant naming this key.
pub const KEY_BATCH_RECEIPT_SUITE: Name = Name::new("vault.crypto.batch_receipt_suite");
/// Canonical Setting value for the seeded default batch suite (`Ed25519 + SLH-DSA-SHA2-256s`).
pub const BATCH_SUITE_ED25519_SLHDSA: &str = DUAL_SUITE_NAME_ED25519_SLHDSA;
/// Canonical Setting value for the selectable override batch suite (`Ed25519 + ML-DSA-87`).
pub const BATCH_SUITE_ED25519_MLDSA87: &str = DUAL_SUITE_NAME_ED25519_MLDSA87;

/// Declaration of [`KEY_BATCH_RECEIPT_SUITE`]: Vault-scoped, risky, seeded and strictest at
/// `Ed25519 + SLH-DSA-SHA2-256s`.
pub fn batch_receipt_suite_key_decl() -> KeyDecl {
    KeyDecl::new(
        KEY_BATCH_RECEIPT_SUITE,
        Value::Text(BATCH_SUITE_ED25519_SLHDSA.into()),
        Value::Text(BATCH_SUITE_ED25519_SLHDSA.into()),
        CompareRule::NotComparable,
    )
    .at(&[PlaceKind::Vault])
    .risky()
}

/// Reads the policy revision (epoch) in force from a [`PolicyRead`]: `Some(1)` on an empty
/// un-overridden slot, `Some(rev)` on a settled readable policy, and `None` on a restored copy or
/// any pending/held/conflicted/unreadable standing.
pub fn policy_revision_of_read(policy: &PolicyRead) -> Option<u64> {
    if policy.restored_copy {
        return None;
    }
    match policy.standing {
        PolicyStanding::Empty => Some(1),
        PolicyStanding::Settled => core_secret::policy::revision_of(&policy.value),
        PolicyStanding::Pending
        | PolicyStanding::Held
        | PolicyStanding::Conflict
        | PolicyStanding::Unreadable => None,
    }
}

/// How an authorized group-commit batch suite selection arose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatchSuiteOrigin {
    /// No override configured: seeded default (`Ed25519 + SLH-DSA-SHA2-256s`).
    SeedDefault,
    /// Authorized override through the risky Setting key (by the Owner or under an Owner Grant).
    SettingOverride(MayChange),
}

/// Truthful judgement of a Setting/Grant request to configure or override the batch receipt suite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatchSuiteOverrideVerdict {
    /// Seed default or authorized Setting/Grant suite selection.
    Allowed {
        suite: DualSuite,
        origin: BatchSuiteOrigin,
        policy_revision: u64,
    },
    /// Caller lacked authority (neither Owner nor standing Owner Grant naming
    /// [`KEY_BATCH_RECEIPT_SUITE`]). The override is NOT applied; `fallback` remains the seed
    /// default.
    Unauthorized {
        requested: Option<DualSuite>,
        fallback: DualSuite,
        policy_revision: u64,
        refusal: core_base::register::Refusal,
    },
    /// Caller had authority, but the requested value is not a valid selectable batch dual suite
    /// (or policy revision is invalid). Never silently substitutes another suite.
    InvalidValue {
        fallback: DualSuite,
        policy_revision: u64,
    },
}

impl BatchSuiteOverrideVerdict {
    /// Effective suite that may be used (always falls back to [`SEED_BATCH_DUAL_SUITE`] on
    /// unauthorized or invalid overrides).
    pub const fn effective_suite(&self) -> DualSuite {
        match self {
            Self::Allowed { suite, .. } => *suite,
            Self::Unauthorized { fallback, .. } | Self::InvalidValue { fallback, .. } => *fallback,
        }
    }

    /// True only when the selection was authorized and valid.
    pub const fn is_authorized(&self) -> bool {
        matches!(self, Self::Allowed { .. })
    }

    /// Converts this verdict into the single-epoch policy rule it authorizes. An unauthorized or
    /// invalid override NEVER adds the requested suite to the allowed set.
    pub fn policy_epoch(&self) -> BatchPolicyEpoch {
        match self {
            Self::Allowed { suite, policy_revision, .. } => {
                BatchPolicyEpoch::with_suites(*policy_revision, vec![*suite])
            }
            Self::Unauthorized {
                fallback,
                policy_revision,
                ..
            }
            | Self::InvalidValue {
                fallback,
                policy_revision,
            } => BatchPolicyEpoch::with_suites(*policy_revision, vec![*fallback]),
        }
    }
}

/// Judges a Setting/Grant request to select or override [`KEY_BATCH_RECEIPT_SUITE`] at
/// `policy_revision`. Enforces Setting's risky-key authorization (`core_setting::may_change`):
/// only the Owner or a standing Owner Grant naming [`KEY_BATCH_RECEIPT_SUITE`] may select an
/// override; unauthorized overrides return [`BatchSuiteOverrideVerdict::Unauthorized`].
pub fn judge_batch_suite_override(
    requested: &Value,
    mark: SetBy,
    caller: &Caller<'_>,
    policy_revision: u64,
) -> BatchSuiteOverrideVerdict {
    if policy_revision == 0 {
        return BatchSuiteOverrideVerdict::InvalidValue {
            fallback: SEED_BATCH_DUAL_SUITE,
            policy_revision,
        };
    }
    if matches!(requested, Value::Absent) {
        return BatchSuiteOverrideVerdict::Allowed {
            suite: SEED_BATCH_DUAL_SUITE,
            origin: BatchSuiteOrigin::SeedDefault,
            policy_revision,
        };
    }
    match core_setting::may_change(&KEY_BATCH_RECEIPT_SUITE, mark, caller) {
        Err(refusal) => BatchSuiteOverrideVerdict::Unauthorized {
            requested: requested.as_text().and_then(DualSuite::parse),
            fallback: SEED_BATCH_DUAL_SUITE,
            policy_revision,
            refusal,
        },
        Ok(may_change) => match requested.as_text().and_then(DualSuite::parse) {
            Some(suite) if suite.is_batch_selectable() => BatchSuiteOverrideVerdict::Allowed {
                suite,
                origin: BatchSuiteOrigin::SettingOverride(may_change),
                policy_revision,
            },
            _ => BatchSuiteOverrideVerdict::InvalidValue {
                fallback: SEED_BATCH_DUAL_SUITE,
                policy_revision,
            },
        },
    }
}

/// Snapshot read of [`KEY_BATCH_RECEIPT_SUITE`] from Setting's value in force at the vault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatchSuiteSelection {
    /// Resolved suite (seed default when empty, invalid, or non-settled).
    pub suite: DualSuite,
    /// Standing of the Setting slot.
    pub standing: PolicyStanding,
    /// Policy revision associated with this read.
    pub policy_revision: u64,
    /// True when the seed default is active with no override row.
    pub is_default: bool,
    /// True when the slot is cleanly Empty (seed default) or Settled with a valid suite value.
    pub valid: bool,
}

/// Reads the vault's configured group-commit batch suite from Setting. Empty slots yield the seed
/// default (`Ed25519 + SLH-DSA-SHA2-256s`); conflicted, pending, held, unreadable, or malformed
/// values report `valid: false` and fall back to the seed default without silently authorizing an
/// override.
pub fn batch_receipt_suite_read(
    view: &dyn View,
    keys: &KeyTable,
    policy_revision: u64,
) -> BatchSuiteSelection {
    match core_setting::value_in_force(view, keys, &KEY_BATCH_RECEIPT_SUITE, &ReadAt::vault()) {
        Ok(in_force) => {
            let slot_standing = standing(in_force.standing);
            match slot_standing {
                PolicyStanding::Empty => BatchSuiteSelection {
                    suite: SEED_BATCH_DUAL_SUITE,
                    standing: slot_standing,
                    policy_revision,
                    is_default: true,
                    valid: policy_revision >= 1,
                },
                PolicyStanding::Settled => {
                    match in_force.value.as_text().and_then(DualSuite::parse) {
                        Some(suite) if suite.is_batch_selectable() => BatchSuiteSelection {
                            suite,
                            standing: slot_standing,
                            policy_revision,
                            is_default: false,
                            valid: policy_revision >= 1,
                        },
                        _ => BatchSuiteSelection {
                            suite: SEED_BATCH_DUAL_SUITE,
                            standing: slot_standing,
                            policy_revision,
                            is_default: false,
                            valid: false,
                        },
                    }
                }
                PolicyStanding::Pending
                | PolicyStanding::Held
                | PolicyStanding::Conflict
                | PolicyStanding::Unreadable => BatchSuiteSelection {
                    suite: SEED_BATCH_DUAL_SUITE,
                    standing: slot_standing,
                    policy_revision,
                    is_default: false,
                    valid: false,
                },
            }
        }
        Err(_) => BatchSuiteSelection {
            suite: SEED_BATCH_DUAL_SUITE,
            standing: PolicyStanding::Unreadable,
            policy_revision,
            is_default: false,
            valid: false,
        },
    }
}

/// Policy-epoch rule recording which dual suite(s) were authorized for v2 group-commit batch roots
/// at `revision`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchPolicyEpoch {
    /// Policy revision (epoch), strictly `>= 1`.
    pub revision: u64,
    /// Dual suites authorized at this policy revision.
    pub allowed_suites: Vec<DualSuite>,
}

impl BatchPolicyEpoch {
    /// Seed-default epoch authorizing ONLY `Ed25519 + SLH-DSA-SHA2-256s`.
    pub fn seed_default(revision: u64) -> Self {
        Self { revision, allowed_suites: vec![SEED_BATCH_DUAL_SUITE] }
    }

    /// Epoch authorizing the exact `allowed_suites` list.
    pub fn with_suites(revision: u64, allowed_suites: Vec<DualSuite>) -> Self {
        Self { revision, allowed_suites }
    }

    /// True iff `revision >= 1`, `self.revision == revision`, and `suite` is authorized in this
    /// epoch.
    pub fn allows(&self, revision: u64, suite: DualSuite) -> bool {
        self.revision >= 1 && self.revision == revision && self.allowed_suites.contains(&suite)
    }
}

/// Historical map of policy epochs for verifying stored v2 batch receipts independently of
/// whatever suite is currently configured for new commits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BatchPolicyHistory {
    epochs: BTreeMap<u64, BatchPolicyEpoch>,
}

impl BatchPolicyHistory {
    /// History with a single seed-default epoch at `revision`.
    pub fn seed_only(revision: u64) -> Self {
        let mut history = Self::default();
        history.record_epoch(BatchPolicyEpoch::seed_default(revision));
        history
    }

    /// Builds a history from an iterator of epochs.
    pub fn from_epochs(epochs: impl IntoIterator<Item = BatchPolicyEpoch>) -> Self {
        let mut history = Self::default();
        for epoch in epochs {
            history.record_epoch(epoch);
        }
        history
    }

    /// Records (or replaces) the authorized suites for `epoch.revision`. Ignores invalid revision 0.
    pub fn record_epoch(&mut self, epoch: BatchPolicyEpoch) {
        if epoch.revision >= 1 {
            self.epochs.insert(epoch.revision, epoch);
        }
    }

    /// Builder-style helper adding one epoch.
    pub fn with_epoch(mut self, epoch: BatchPolicyEpoch) -> Self {
        self.record_epoch(epoch);
        self
    }

    /// True iff `policy_revision` is recorded in history and authorizes `suite`.
    pub fn allows(&self, policy_revision: u64, suite: DualSuite) -> bool {
        self.epochs.get(&policy_revision).is_some_and(|epoch| epoch.allows(policy_revision, suite))
    }
}

/// Why a receipt or event is intentionally unreceipted (never fabricated as verified, and distinct
/// from refusal).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnreceiptedReason {
    /// Local arrival receipt (`ReceiptEnd::Received`): stays on this machine and is never signed.
    ArrivalStaysLocal,
    /// Plain read that changed no rows: leaves no commit, no receipt, and no signature.
    PlainReadLeavesNothing,
    /// Explicitly unreceipted by policy for this operation class.
    ExplicitPolicySkip,
}

/// Why a receipt is currently pending / unproved (never fabricated as verified, and distinct from
/// cryptographic refusal).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingProofReason {
    /// Write is committed or queued in a group-commit batch awaiting its sealed batch signature.
    AwaitingBatchSeal,
    /// Inclusion proof is present or expected, but the signed batch head is not yet available.
    MissingBatchHead,
    /// Signed batch head is available, but this receipt's Merkle inclusion proof is missing.
    MissingInclusionProof,
    /// The verifier holds no trusted pin for the signing machine yet.
    MissingTrustedPin,
    /// The signer's trusted pin record lacks the post-quantum key required for `DualSuite`.
    MissingRequiredSuitePin(DualSuite),
    /// Travelling lines or authorized place openings are incomplete/pending arrival.
    LinesOrOpeningsIncomplete,
}

/// Truthful verification verdict across mixed receipt histories (legacy classical-only, direct v1
/// Ed25519 + ML-DSA-87, versioned v2 group-commit batch receipts, pending/unproved, intentionally
/// unreceipted, or refused). Never fabricates a verified flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixedReceiptVerdict {
    /// Legacy format-1 Ed25519-only direct receipt (wire v1). Never reported as PQ dual-verified.
    LegacyClassicalOnly,
    /// Direct v1 receipt verified under Ed25519 + ML-DSA-87 (wire v1).
    DirectV1Dual {
        suite: DualSuite,
        all_places_here: bool,
    },
    /// Versioned v2 group-commit batch receipt verified with exact Merkle inclusion proof,
    /// authorized place openings, trusted signer pin, and valid policy epoch.
    BatchV2Dual {
        suite: DualSuite,
        policy_revision: u64,
        all_places_here: bool,
    },
    /// Receipt is pending or lacks an available pin/head/proof. Never fabricated as verified.
    PendingUnproved(PendingProofReason),
    /// Receipt or event is intentionally unreceipted. Never fabricated as verified.
    IntentionallyUnreceipted(UnreceiptedReason),
    /// Cryptographic, wire-version, structural, signer, opening, or policy-epoch check failed.
    Refused,
}

impl MixedReceiptVerdict {
    /// True ONLY when both classical and post-quantum parts verified cleanly (direct v1 or batch v2).
    /// Always `false` for legacy classical-only, pending/unproved, intentionally unreceipted, and refused.
    pub const fn is_dual_verified(&self) -> bool {
        matches!(self, Self::DirectV1Dual { .. } | Self::BatchV2Dual { .. })
    }

    /// True ONLY for a legacy classical-only mark.
    pub const fn is_legacy(&self) -> bool {
        matches!(self, Self::LegacyClassicalOnly)
    }

    /// True ONLY for a pending/unproved receipt.
    pub const fn is_pending(&self) -> bool {
        matches!(self, Self::PendingUnproved(_))
    }

    /// True ONLY for an intentionally unreceipted entry.
    pub const fn is_intentionally_unreceipted(&self) -> bool {
        matches!(self, Self::IntentionallyUnreceipted(_))
    }

    /// True ONLY for a refused entry.
    pub const fn is_refused(&self) -> bool {
        matches!(self, Self::Refused)
    }

    /// The stored wire version that verified, or `None` for non-verified outcomes.
    pub const fn wire_version(&self) -> Option<ReceiptWireVersion> {
        match self {
            Self::LegacyClassicalOnly | Self::DirectV1Dual { .. } => {
                Some(ReceiptWireVersion::DirectV1)
            }
            Self::BatchV2Dual { .. } => Some(ReceiptWireVersion::GroupBatchV2),
            Self::PendingUnproved(_) | Self::IntentionallyUnreceipted(_) | Self::Refused => None,
        }
    }

    /// The verified dual suite, or `None` for legacy, pending, unreceipted, or refused.
    pub const fn dual_suite(&self) -> Option<DualSuite> {
        match self {
            Self::DirectV1Dual { suite, .. } | Self::BatchV2Dual { suite, .. } => Some(*suite),
            Self::LegacyClassicalOnly
            | Self::PendingUnproved(_)
            | Self::IntentionallyUnreceipted(_)
            | Self::Refused => None,
        }
    }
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

    #[test]
    fn batch_suite_override_enforces_seed_default_and_setting_grant_auth() {
        let decl = batch_receipt_suite_key_decl();
        assert_eq!(decl.name, KEY_BATCH_RECEIPT_SUITE);
        assert_eq!(decl.set_by, SetBy::Risky);
        assert_eq!(decl.default, Value::Text(BATCH_SUITE_ED25519_SLHDSA.into()));
        assert_eq!(decl.strictest, Value::Text(BATCH_SUITE_ED25519_SLHDSA.into()));

        let non_owner = Caller { is_owner: false, owner_grants: &[] };
        let owner = Caller { is_owner: true, owner_grants: &[] };
        let grant_purpose = core_base::fingerprint::Purpose::new("test.gate_read.batch_suite");
        let grant_id = Id::of(grant_purpose, &[b"grant"]);
        let matching_grant = [core_setting::OwnerGrant {
            grant: grant_id,
            keys: vec![KEY_BATCH_RECEIPT_SUITE],
        }];
        let other_grant = [core_setting::OwnerGrant {
            grant: grant_id,
            keys: vec![KEY_CRYPTO_POLICY],
        }];
        let granted_caller = Caller { is_owner: false, owner_grants: &matching_grant };
        let wrong_grant_caller = Caller { is_owner: false, owner_grants: &other_grant };

        // 1. Seed default (absent override) yields Ed25519 + SLH-DSA-SHA2-256s.
        let seed = judge_batch_suite_override(&Value::Absent, SetBy::Risky, &non_owner, 1);
        assert_eq!(
            seed,
            BatchSuiteOverrideVerdict::Allowed {
                suite: DualSuite::Ed25519SlhDsa,
                origin: BatchSuiteOrigin::SeedDefault,
                policy_revision: 1,
            }
        );
        assert!(seed.is_authorized());
        assert!(seed.policy_epoch().allows(1, DualSuite::Ed25519SlhDsa));
        assert!(!seed.policy_epoch().allows(1, DualSuite::Ed25519MlDsa87));

        // 2. Authorized Owner override to Ed25519 + ML-DSA-87.
        let ml_val = Value::Text(BATCH_SUITE_ED25519_MLDSA87.into());
        let by_owner = judge_batch_suite_override(&ml_val, SetBy::Risky, &owner, 2);
        assert_eq!(
            by_owner,
            BatchSuiteOverrideVerdict::Allowed {
                suite: DualSuite::Ed25519MlDsa87,
                origin: BatchSuiteOrigin::SettingOverride(MayChange::Owner),
                policy_revision: 2,
            }
        );
        assert!(by_owner.is_authorized());
        assert!(by_owner.policy_epoch().allows(2, DualSuite::Ed25519MlDsa87));
        assert!(!by_owner.policy_epoch().allows(2, DualSuite::Ed25519SlhDsa));

        // 3. Authorized Owner Grant override naming KEY_BATCH_RECEIPT_SUITE.
        let by_grant = judge_batch_suite_override(&ml_val, SetBy::Risky, &granted_caller, 3);
        assert_eq!(
            by_grant,
            BatchSuiteOverrideVerdict::Allowed {
                suite: DualSuite::Ed25519MlDsa87,
                origin: BatchSuiteOrigin::SettingOverride(MayChange::UnderOwnerGrant(grant_id)),
                policy_revision: 3,
            }
        );
        assert!(by_grant.is_authorized());

        // 4. Unauthorized caller (no owner, no grant; or grant naming another key) is refused and
        //    never authorizes ML-DSA-87.
        for caller in [&non_owner, &wrong_grant_caller] {
            let denied = judge_batch_suite_override(&ml_val, SetBy::Risky, caller, 2);
            match &denied {
                BatchSuiteOverrideVerdict::Unauthorized {
                    requested,
                    fallback,
                    policy_revision,
                    refusal,
                } => {
                    assert_eq!(*requested, Some(DualSuite::Ed25519MlDsa87));
                    assert_eq!(*fallback, DualSuite::Ed25519SlhDsa);
                    assert_eq!(*policy_revision, 2);
                    assert_eq!(refusal.word, core_setting::words::RISKY_NEEDS_OWNER);
                }
                other => panic!("expected Unauthorized, got {other:?}"),
            }
            assert!(!denied.is_authorized());
            assert_eq!(denied.effective_suite(), DualSuite::Ed25519SlhDsa);
            let epoch = denied.policy_epoch();
            assert_eq!(epoch.revision, 2);
            assert!(epoch.allows(2, DualSuite::Ed25519SlhDsa));
            assert!(!epoch.allows(2, DualSuite::Ed25519MlDsa87));
        }

        // 5. Unknown suite value even by Owner yields InvalidValue and never fabricates an override.
        let bogus_val = Value::Text("ed25519-only".into());
        let bogus = judge_batch_suite_override(&bogus_val, SetBy::Risky, &owner, 4);
        assert_eq!(
            bogus,
            BatchSuiteOverrideVerdict::InvalidValue {
                fallback: DualSuite::Ed25519SlhDsa,
                policy_revision: 4,
            }
        );
        assert!(!bogus.is_authorized());
        assert_eq!(bogus.effective_suite(), DualSuite::Ed25519SlhDsa);

        // 6. Historical policy epochs validate each batch strictly by its stored revision.
        let history = BatchPolicyHistory::seed_only(1)
            .with_epoch(by_owner.policy_epoch())
            .with_epoch(by_grant.policy_epoch());
        assert!(history.allows(1, DualSuite::Ed25519SlhDsa));
        assert!(!history.allows(1, DualSuite::Ed25519MlDsa87));
        assert!(history.allows(2, DualSuite::Ed25519MlDsa87));
        assert!(!history.allows(2, DualSuite::Ed25519SlhDsa));
        assert!(!history.allows(99, DualSuite::Ed25519SlhDsa));
        assert!(!history.allows(0, DualSuite::Ed25519SlhDsa));
    }

    #[test]
    fn wire_version_dispatch_and_mixed_history_verdicts_never_fabricate_verified_flags() {
        assert_eq!(
            ReceiptWireVersion::from_wire_byte(RECEIPT_WIRE_V1),
            Some(ReceiptWireVersion::DirectV1)
        );
        assert_eq!(
            ReceiptWireVersion::from_wire_byte(RECEIPT_WIRE_V2_BATCH),
            Some(ReceiptWireVersion::GroupBatchV2)
        );
        for unknown in [0u8, 3, 4, 255] {
            assert_eq!(ReceiptWireVersion::from_wire_byte(unknown), None);
        }

        let legacy = MixedReceiptVerdict::LegacyClassicalOnly;
        let direct = MixedReceiptVerdict::DirectV1Dual {
            suite: DualSuite::Ed25519MlDsa87,
            all_places_here: true,
        };
        let batch = MixedReceiptVerdict::BatchV2Dual {
            suite: DualSuite::Ed25519SlhDsa,
            policy_revision: 1,
            all_places_here: false,
        };
        let pending = MixedReceiptVerdict::PendingUnproved(PendingProofReason::AwaitingBatchSeal);
        let unreceipted = MixedReceiptVerdict::IntentionallyUnreceipted(
            UnreceiptedReason::ArrivalStaysLocal,
        );
        let refused = MixedReceiptVerdict::Refused;

        assert!(legacy.is_legacy() && !legacy.is_dual_verified());
        assert_eq!(legacy.wire_version(), Some(ReceiptWireVersion::DirectV1));
        assert!(direct.is_dual_verified());
        assert_eq!(direct.dual_suite(), Some(DualSuite::Ed25519MlDsa87));
        assert!(batch.is_dual_verified());
        assert_eq!(batch.wire_version(), Some(ReceiptWireVersion::GroupBatchV2));
        for non_verified in [legacy, pending, unreceipted, refused] {
            assert!(
                !non_verified.is_dual_verified(),
                "{non_verified:?} must never claim dual verification"
            );
            assert_eq!(non_verified.dual_suite(), None);
        }
        assert!(pending.is_pending() && !pending.is_refused());
        assert!(!pending.is_intentionally_unreceipted());
        assert!(unreceipted.is_intentionally_unreceipted() && !unreceipted.is_pending());
        assert!(!unreceipted.is_refused());
        assert!(refused.is_refused());
    }

    #[test]
    fn p18_hold_unauthorized_override_preserves_policy_revision_without_clobbering_rev1() {
        let non_owner = Caller {
            is_owner: false,
            owner_grants: &[],
        };
        let grant_id = Id::of(
            core_base::fingerprint::Purpose::new("test.gate_read.p18_hold_policy"),
            &[b"wrong-key-grant"],
        );
        let wrong_grant = [core_setting::OwnerGrant {
            grant: grant_id,
            keys: vec![KEY_CRYPTO_POLICY],
        }];
        let wrong_grant_caller = Caller {
            is_owner: false,
            owner_grants: &wrong_grant,
        };
        let ml_val = Value::Text(BATCH_SUITE_ED25519_MLDSA87.into());

        for caller in [&non_owner, &wrong_grant_caller] {
            let verdict = judge_batch_suite_override(&ml_val, SetBy::Risky, caller, 4);
            match &verdict {
                BatchSuiteOverrideVerdict::Unauthorized {
                    requested,
                    fallback,
                    policy_revision,
                    refusal,
                } => {
                    assert_eq!(*requested, Some(DualSuite::Ed25519MlDsa87));
                    assert_eq!(*fallback, DualSuite::Ed25519SlhDsa);
                    assert_eq!(*policy_revision, 4);
                    assert_eq!(refusal.word, core_setting::words::RISKY_NEEDS_OWNER);
                }
                other => panic!("expected Unauthorized, got {other:?}"),
            }
            let epoch = verdict.policy_epoch();
            assert_eq!(epoch.revision, 4);
            assert!(epoch.allows(4, DualSuite::Ed25519SlhDsa));
            assert!(!epoch.allows(4, DualSuite::Ed25519MlDsa87));

            // Inserting rev 4's unauthorized fallback epoch MUST NOT clobber revision 1.
            let history_distinct_rev1 =
                BatchPolicyHistory::from_epochs([BatchPolicyEpoch::with_suites(
                    1,
                    vec![DualSuite::Ed25519MlDsa87],
                )])
                .with_epoch(epoch.clone());
            assert!(
                history_distinct_rev1.allows(1, DualSuite::Ed25519MlDsa87),
                "revision 1 must stay intact and not be clobbered"
            );
            assert!(!history_distinct_rev1.allows(1, DualSuite::Ed25519SlhDsa));
            assert!(history_distinct_rev1.allows(4, DualSuite::Ed25519SlhDsa));
            assert!(!history_distinct_rev1.allows(4, DualSuite::Ed25519MlDsa87));

            let history_seed_rev1 = BatchPolicyHistory::seed_only(1).with_epoch(epoch);
            assert!(history_seed_rev1.allows(1, DualSuite::Ed25519SlhDsa));
            assert!(!history_seed_rev1.allows(1, DualSuite::Ed25519MlDsa87));
            assert!(history_seed_rev1.allows(4, DualSuite::Ed25519SlhDsa));
            assert!(!history_seed_rev1.allows(4, DualSuite::Ed25519MlDsa87));
        }
    }
}

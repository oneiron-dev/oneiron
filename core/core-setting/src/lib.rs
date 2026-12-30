// PORTED FROM crates/oneiron/src/settings/device_local.rs @ fc850abbb26
//! Notion 9: **Setting** (DESIGN.md 3.8; step 2, 5.1 row 9 and seam 9; step 3, 1.7).
//!
//! The one decision it hides: how a choice is stored, layered and read: one function that gives
//! the value in force, from the rows at each place and the key's own rule for comparing two
//! values. Who may change a row is judged at the Gate like any act; Setting reads no Grant.
//!
//! FIXED SURFACE (other crates are built against it; extend, do not break): [`Value`].
//!
//! What this crate gives:
//! - the declaration of a key ([`KeyDecl`], the pack contract's handle D3) and the table of keys
//!   ([`KeyTable`]), which refuses a default that refuses work and names no carrier;
//! - the rows ([`ValueRow`], [`DefaultRow`], [`AcceptedKeys`]) and the moves that write them as a
//!   `Batch`: [`set`], [`clear`], [`accept_default`], [`first_commit`], [`keys_new_in_build`];
//! - the ONE read of the value in force, [`value_in_force`], along a `ParentChain` handed in, and the read of keys
//!   bound by a rule across keys, a broken combination read as the strictest ([`values_under_rules`]);
//! - the classification the Gate judges a change by: [`classify_change`], [`classify_default`]; and the entry of the
//!   vault's list of changes the Gate adds to the change's commit ([`record_change`], [`value_change`]);
//! - the ONE mark of a key, risky or normal: who may change it ([`may_change`]), the Owner's move of the mark
//!   ([`move_mark`]) and the risky keys now relaxed, which the taint line reads ([`relaxed_risky`], the read, over
//!   [`relaxation`], the pure classification);
//! - the rule a key's owning notion supplies ([`SuppliedRule`], handed in with [`KeyTable::build_with`]): the order of a
//!   key that is ordered and never merged ([`direction_under`]), and the check of a change against the values it
//!   replaces, run inside the fold at every read and before a write ([`check_change`], [`SettingPart::check_next`],
//!   [`set_as`], [`clear_as`]);
//! - a value at a row of a declared kind of the key's own pack, and one person's value there ([`slot_at_row`],
//!   `ReadAt::row`), written by an act made at the row's own place ([`slot_fits`]). It belongs to the row as it was
//!   made ([`row_place_id`]): a row made again is another place. For a row with a making it is signed with the row
//!   and the making named in clear ([`ACT_SET_AT_ROW`], [`RowWrite`]); for every other row it is never signed, and
//!   its stored rows leave with the row ([`end_values_at_row`]);
//! - a value fitted from runs, kept per slot and never wider than the value in force ([`record_fit`],
//!   [`fitted_value`]);
//! - a pack's proposed default, kept until the Owner or a pack-trust Grant for its class accepts it
//!   ([`propose_default`], [`accept_proposed`]);
//! - the signed slot and its standing ([`SLOT_LIFE`]), [`ACT_KINDS`], [`SettingPart`],
//!   the one fold rule ([`SettingFold`]), the rooting batch act ([`rooting_payload`], and [`rooting_row_writes`] for the
//!   values at rows) and the rows as a view of the fold ([`projection`]; at the open of a rooted vault, under a table of
//!   keys that may be new, [`projection_at_open`]).
//!
//! A key's one hook ([`ChangeHook`]) is data: the Gate arms the jobs and clears the waits in the
//! commit of the change, and Setting calls nothing for it (SG-4). A change reaches a pack as an
//! entry of the feed for the row's key ([`slot_of_row_key`]); nothing more is built for it.

mod body_read;
mod change;
mod compare;
mod fit;
mod key;
mod mark;
mod pack_default;
mod read;
mod row;
mod rules;
mod shape;
mod slot;

pub use body_read::{
    Origin, PersonReader, value_at_place, value_of_person, value_with_contributors,
    value_with_origin,
};
pub use change::{
    Actor, ChangeOf, ChangeRow, Kin, MoveClass, RowRelation, SlotRef, check_change,
    check_pin_change, classify_change, classify_default, classify_default_change, classify_move,
    classify_pin_change, decode_write_args, pin_change, record_change, record_pin_change,
    relation, value_change,
};
pub use compare::{
    Direction, ValueBoundRules, direction, direction_under, meet, meet_of, no_wider, no_wider_of,
    value_fits,
};
/// A supplied rule as used for comparison, from [`KeyTable::supplied`].
pub use core_decls::setting::SuppliedRule as SuppliedOrder;
pub use core_decls::setting::{
    AbsentEnd, AcrossKeys, Carrier, ChangeHook, ChangeSigner, Combination, CompareRule, KeyDecl,
    Loss, PlaceKind, RefusesWork, Restore, RuleAcrossKeys, SetBy, Slot, SlotValue,
    SlotValueWithMode, SlotWithMode, SubjectRole, SuppliedRule, Sync, VALUE_DEPTH_LIMIT, Value,
    ValueBound, ValueType, WorkBound, WriteMode,
};
pub use fit::{FitRow, fit_row_key, fitted_value, record_fit};
pub use key::{KeyDeclRules, KeyTable};
pub use mark::{
    ACT_MOVE_MARK, Caller, Electorate, GovernanceAt, GovernanceProof, GovernanceReviewPayload,
    Governors, MarkMove, MarkRow, MayChange, OwnerGrant, RecoveryPolicy, RelaxedRisky, SettingFold,
    SettingHanded, mark_row_key, may_change, move_mark, relaxation, rooting_mark_moves,
};
pub use pack_default::{
    Acceptor, POWER_ACCEPT_DEFAULT_NORMAL, POWER_ACCEPT_DEFAULT_RISKY, ProposedDefault, accept_proposed, may_accept_default, power_to_accept_default,
    propose_default, proposed_row_key,
};
pub use read::{
    CIRCLE_VISIBILITY, CircleAccess, Crossing, Explanation, InForce, PreferenceConflict, ReadAt,
    ReadContext, Source, crossing, crossing_under, mark_in_force, relaxed_risky, value_in_force,
    value_in_force_in_part,
};
pub use row::{
    AcceptedKeys, ActAt, CircleRecord, DefaultRead, DefaultRow, RowLeaves, RowPlace, RowValue,
    SettingPlace, SlotId, SlotRead, ValueRow, accept_default, accepted_key_row_key,
    accepted_row_key, check_pack_install, clear, clear_as, clear_pin_as, default_row_key,
    end_values_at_row, first_commit, keys_new_in_build, pin_as, pin_of_row_key, pin_row_key,
    pin_value_row_key, pins_at_row, read_default, read_pin_slot, row_place, row_place_id, set,
    set_as, slot_at_row, slot_fits, slot_of_row_key, slot_row_key, store_place, value_row_key,
    values_at_row,
};
pub use shape::{KIND_SHAPE, TABLE_SHAPE, moved_at_open};
pub use rules::{AcrossKeysRules, values_under_rules};
pub use slot::{
    ACT_BATCH, ACT_KINDS, ACT_SET, ACT_SET_AT_ROW, ActProofs, CountsFor, Doubt, RowWrite,
    SLOT_LIFE, SettingActPayload, SettingPart, SlotMove, SlotStanding, SlotWrite, Written,
    counts_for, encode_value, pin_counts_for, projection, projection_at_open, recount,
    rooting_payload, rooting_row_writes, row_named,
};

use core_base::register::{Invariant, Name};
use core_rows::store::{KindDecl, OverLive, Shape};

/// The table of values of keys at places. It holds rows of two kinds, one per restore class.
pub const TABLE_VALUE: Name = Name::new("setting.value");
/// A value row of a `restore: live` key.
pub const KIND_VALUE: Name = Name::new("setting.value");
/// A value row of a `restore: content` key.
pub const KIND_VALUE_CONTENT: Name = Name::new("setting.value_content");
/// The table of the defaults the vault accepted, one row per key.
pub const TABLE_DEFAULT: Name = Name::new("setting.default");
pub const KIND_DEFAULT: Name = Name::new("setting.default");
/// The table of the keys whose default the vault accepted: the first commit's row, and one row for each key accepted since.
pub const TABLE_ACCEPTED: Name = Name::new("setting.accepted");
pub const KIND_ACCEPTED: Name = Name::new("setting.accepted");
/// The table of the marks the Owner moved, one row per key; no row: the key's declared mark.
pub const TABLE_MARK: Name = Name::new("setting.mark");
pub const KIND_MARK: Name = Name::new("setting.mark");
/// The table of the vault's list of changes of Settings: one row per change of a value or of a mark.
pub const TABLE_CHANGE: Name = Name::new("setting.change");
pub const KIND_CHANGE: Name = Name::new("setting.change");
/// The table of the values fitted from runs, one row per slot (a cache of Learning's fit).
pub const TABLE_FIT: Name = Name::new("setting.fit");
pub const KIND_FIT: Name = Name::new("setting.fit");
/// The table of the defaults packs propose, one row per key and pack, kept until accepted.
pub const TABLE_PROPOSED: Name = Name::new("setting.proposed");
pub const KIND_PROPOSED: Name = Name::new("setting.proposed");

const VALUE_ROWS_STAY: &str = "a view: in a rooted vault the signed act travels and each machine writes this row from its own \
     fold (ARCH-0086 1.6); with no root the vault is this one machine; a sync: install value is a choice about this machine";

const MARK_ROWS_STAY: &str = "a view: in a rooted vault the Owner's signed move of a mark travels and each machine writes this \
     row from its own fold; with no root the vault is this one machine";

/// The open kind-to-name map declared by Tasks and projected for dispatch.
pub const KEY_FORK_TEMPLATE: Name = Name::new("tasks.fork_template");

/// Undo send: how long a send waits before it leaves, so that it can be taken back. One core Setting for every
/// channel, off by default (draft.md, `PQ6`; `DEC-0006`); a verb's `Undo::ByVerbWithin` names it as its window.
pub const KEY_UNDO_SEND_WINDOW_MS: Name = Name::new("gate.undo_send_window_ms");

pub const GOVERNANCE_RECOVERY_DELAY_MS: Name = Name::new("setting.governance.recovery_delay_ms");

pub fn governance_recovery_delay_key() -> KeyDecl {
    KeyDecl::new(
        GOVERNANCE_RECOVERY_DELAY_MS,
        Value::Int(7 * 24 * 3_600_000),
        Value::Int(i64::MAX),
        CompareRule::LargerIsStricter,
    )
    .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Circle])
    .risky()
}

// CHOICE[PQ6]: off is a window of 0 ms; an unreadable row reads off as well, since the longest window would hold every send.
/// The declaration of [`KEY_UNDO_SEND_WINDOW_MS`]: a longer window is stricter; the default, 0, is off.
pub fn undo_send_window_key() -> KeyDecl {
    KeyDecl::new(KEY_UNDO_SEND_WINDOW_MS, Value::Int(0), Value::Int(0), CompareRule::LargerIsStricter)
        .at(&[PlaceKind::Vault, PlaceKind::Person])
}

/// Setting's kinds of row.
pub fn kinds() -> Vec<KindDecl> {
    let value = KindDecl { over_live: OverLive::Live, ..KindDecl::new(KIND_VALUE, TABLE_VALUE, Shape::Table) };
    let content = KindDecl { over_live: OverLive::Content, ..KindDecl::new(KIND_VALUE_CONTENT, TABLE_VALUE, Shape::Table) };
    // TRIAL[setting-9]: the accepted defaults travel as rows; ARCH-0086 1.6 carries the default layer as one signed head act per pack, not built here.
    let default = KindDecl { over_live: OverLive::Live, ..KindDecl::new(KIND_DEFAULT, TABLE_DEFAULT, Shape::Table) };
    let accepted = KindDecl { over_live: OverLive::Live, ..KindDecl::new(KIND_ACCEPTED, TABLE_ACCEPTED, Shape::Table) };
    // The mark's row is a view: in a rooted vault the Owner's signed move travels (`setting.move_mark`) and each machine writes the row from its fold.
    let mark = KindDecl { over_live: OverLive::Live, ..KindDecl::new(KIND_MARK, TABLE_MARK, Shape::Table) }
        .stays_on_one_machine(MARK_ROWS_STAY);
    let proposed = KindDecl { over_live: OverLive::Live, ..KindDecl::new(KIND_PROPOSED, TABLE_PROPOSED, Shape::Table) };
    vec![
        value.stays_on_one_machine(VALUE_ROWS_STAY),
        content.stays_on_one_machine(VALUE_ROWS_STAY),
        default,
        accepted,
        mark,
        proposed,
        // CHOICE[list-of-changes]: the list travels as the accepted defaults do, so every machine reads the vault's one list.
        KindDecl { over_live: OverLive::Live, ..KindDecl::new(KIND_CHANGE, TABLE_CHANGE, Shape::Table) },
        KindDecl { over_live: OverLive::Live, ..KindDecl::new(KIND_FIT, TABLE_FIT, Shape::Table) }
            .stays_on_one_machine("a cache: each machine fits a value from the runs it holds"),
        KindDecl { over_live: OverLive::Live, ..KindDecl::new(KIND_SHAPE, TABLE_SHAPE, Shape::Table) }.stays_on_one_machine(VALUE_ROWS_STAY),
    ]
}

/// Setting's invariants (step 3, 1.7).
pub const INVARIANTS: &[Invariant] = &[
    Invariant {
        id: "SG-1",
        says: "Two machines that hold the same signed Settings, and the same inputs of their own, read the same value in force \
               whatever order the acts arrived in; on a key with an order, two acts that did not see each other meet at the stricter.",
    },
    Invariant {
        id: "SG-2",
        says: "A row that cannot be read counts as the strictest value. A missing row never loosens: at the vault's slot it counts \
               as the accepted default, below it as no bound of its own, and a lost default as the strictest.",
    },
    Invariant {
        id: "SG-3",
        says: "An act is judged on the Settings as read at one moment. A loosening after that does not reach back; a tightening \
               binds the next act.",
    },
    Invariant { id: "SG-4", says: "No code of a pack runs inside the write of a Setting: the key's hook is data." },
];

/// The words a refusal of Setting can end in.
pub mod words {
    use core_base::register::Name;
    /// No key of that name is declared in this build.
    pub const UNKNOWN_KEY: Name = Name::new("setting.unknown_key");
    /// The key admits no value at that kind of place.
    pub const PLACE_NOT_ADMITTED: Name = Name::new("setting.place_not_admitted");
    /// The value is not of the key's type or shape.
    pub const WRONG_TYPE: Name = Name::new("setting.wrong_type");
    /// A key is declared twice when the table of keys is put together.
    pub const DECLARED_TWICE: Name = Name::new("setting.declared_twice");
    /// A declaration does not hold together (type, rule, strictest value, places).
    pub const DECLARATION_INVALID: Name = Name::new("setting.declaration_invalid");
    /// A default that refuses work names no carrier (DESIGN.md 3.8 and part 5).
    pub const DEFAULT_WITHOUT_CARRIER: Name = Name::new("setting.default_without_carrier");
    /// A pack installed while the vault runs brings a key this build does not declare.
    pub const NEW_KEY_WHILE_RUNNING: Name = Name::new("setting.new_key_while_running");
    /// The list of accepted keys is gone; no default is written again from the build.
    pub const ACCEPTED_LIST_LOST: Name = Name::new("setting.accepted_list_lost");
    /// The act handed in is not of a Setting kind.
    pub const NOT_A_SETTING_ACT: Name = Name::new("setting.not_a_setting_act");
    /// The act's payload does not decode or does not hold together.
    pub const ACT_UNREADABLE: Name = Name::new("setting.act_unreadable");
    /// A signed act names a `sync: install` key.
    pub const INSTALL_KEY_DOES_NOT_TRAVEL: Name = Name::new("setting.install_key_does_not_travel");
    /// A recount names an act no slot holds.
    pub const ACT_NOT_HELD: Name = Name::new("setting.act_not_held");
    /// A risky key is changed by one who is not the Owner and holds no Grant of the Owner's that names it.
    pub const RISKY_NEEDS_OWNER: Name = Name::new("setting.risky_needs_owner");
    /// A key's mark is moved by one who is not the Owner.
    pub const MARK_MOVE_NEEDS_OWNER: Name = Name::new("setting.mark_move_needs_owner");
    pub const MARK_NEEDS_OWNER: Name = MARK_MOVE_NEEDS_OWNER;
    pub const BOUND_REFUSED: Name = Name::new("setting.bound_refused");
    pub const GOVERNANCE_QUORUM_UNMET: Name = Name::new("setting.governance_quorum_unmet");
    pub const GOVERNANCE_RECOVERY_PENDING: Name = Name::new("setting.governance_recovery_pending");
    /// A pack's new default is accepted by one who is neither the Owner nor holds the pack-trust power for its class.
    pub const DEFAULT_NEEDS_OWNER: Name = Name::new("setting.default_needs_owner");
    /// No readable proposal of that pack for that key is kept.
    pub const NO_PROPOSAL: Name = Name::new("setting.no_proposal");
    /// The accepted default moved since the pack proposed.
    pub const PROPOSAL_MOVED: Name = Name::new("setting.proposal_moved");
    /// No row of the kind named stands at the key named within the caller's reach.
    pub const NO_ROW_THERE: Name = Name::new("setting.no_row_there");
    /// A body asked for a value at a place that is not inside the place its act was judged at.
    pub const OUTSIDE_THE_JUDGED_PLACE: Name = Name::new("setting.outside_the_judged_place");
    /// An act by hand asked for the value of a person who is neither its actor nor the one it is made for.
    pub const ANOTHER_PERSONS_VALUE: Name = Name::new("setting.another_persons_value");
}

/// Every word a refusal of Setting can end in.
pub fn words() -> Vec<Name> {
    use words::*;
    vec![
        UNKNOWN_KEY,
        PLACE_NOT_ADMITTED,
        WRONG_TYPE,
        DECLARED_TWICE,
        DECLARATION_INVALID,
        DEFAULT_WITHOUT_CARRIER,
        NEW_KEY_WHILE_RUNNING,
        ACCEPTED_LIST_LOST,
        NOT_A_SETTING_ACT,
        ACT_UNREADABLE,
        INSTALL_KEY_DOES_NOT_TRAVEL,
        ACT_NOT_HELD,
        RISKY_NEEDS_OWNER,
        MARK_NEEDS_OWNER,
        BOUND_REFUSED,
        GOVERNANCE_QUORUM_UNMET,
        GOVERNANCE_RECOVERY_PENDING,
        DEFAULT_NEEDS_OWNER,
        NO_PROPOSAL,
        PROPOSAL_MOVED,
        NO_ROW_THERE,
        OUTSIDE_THE_JUDGED_PLACE,
        ANOTHER_PERSONS_VALUE,
    ]
}

/// Every purpose of an id Setting fingerprints, for the Gate's list of purposes.
pub fn purposes() -> Vec<core_base::fingerprint::Purpose> {
    vec![change::PURPOSE_CHANGE, row::PURPOSE_VAULT_PLACE, row::PURPOSE_ROW_PLACE]
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod wire_golden;

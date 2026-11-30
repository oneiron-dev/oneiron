//! The constraints of the store (the design, chapter 2, "The constraints of the store"): the three
//! checks of this crate that reject a write to keep the stored state right, the way a database
//! does. Each is a rejected write by default and has a RISKY Setting that lets it through (every
//! Setting carries one mark, risky or normal; a risky one is changed by the Owner or under a Grant
//! of the Owner's that names it). The Store reads no Setting: the Gate reads the three keys and
//! hands the answer in at the door as a [`Relaxed`]; a refusal of the Store names the key, and a
//! relaxed constraint shows on the Gate's taint line ([`Relaxed::keys`]).

use core_base::register::{Name, Refusal};
use core_decls::setting::{CompareRule, KeyDecl, Value};
use serde::{Deserialize, Serialize};

/// True (the default): a second writer on one data folder of one machine is refused (ST-1).
pub const KEY_REFUSE_A_SECOND_WRITER: Name = Name::new("store.refuse_a_second_writer_on_one_data_folder");
/// True (the default): a change made from a view that is no longer the newest, whose expectations
/// no longer hold, is refused (a stale batch; a lost update when let through).
pub const KEY_REFUSE_A_STALE_CHANGE: Name = Name::new("store.refuse_a_change_whose_expectations_no_longer_hold");
/// True (the default): a marker of work owed is cleared only with the token it was taken with, so
/// a token used twice clears nothing (ST-3; work owed since is lost when let through).
pub const KEY_REFUSE_A_TOKEN_USED_TWICE: Name = Name::new("store.refuse_a_marker_cleared_with_a_token_used_before");

/// The Store's own part of the declaration: its three constraints, each a risky Setting that is
/// on by default and whose unreadable value reads as on.
pub fn setting_keys() -> Vec<KeyDecl> {
    [KEY_REFUSE_A_SECOND_WRITER, KEY_REFUSE_A_STALE_CHANGE, KEY_REFUSE_A_TOKEN_USED_TWICE]
        .into_iter()
        .map(|key| KeyDecl::new(key, Value::Bool(true), Value::Bool(true), CompareRule::TrueIsStricter).risky())
        .collect()
}

/// Which constraints of the store are relaxed: the value the Gate hands in at the door, at open
/// (`Store::open_on_relaxed`) and whenever one of the three Settings changes
/// (`WriteHandle::relax`). The default relaxes none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relaxed {
    /// [`KEY_REFUSE_A_SECOND_WRITER`] is false: the store opens beside the writer that holds the lock.
    pub second_writer: bool,
    /// [`KEY_REFUSE_A_STALE_CHANGE`] is false: a change's expectations are not checked.
    pub stale_change: bool,
    /// [`KEY_REFUSE_A_TOKEN_USED_TWICE`] is false: a clear takes the marker whatever its token.
    pub token_used_twice: bool,
}

impl Relaxed {
    pub fn is_none(&self) -> bool {
        *self == Relaxed::default()
    }

    /// The keys of the constraints relaxed, for the taint line.
    pub fn keys(&self) -> Vec<Name> {
        [
            (self.second_writer, KEY_REFUSE_A_SECOND_WRITER),
            (self.stale_change, KEY_REFUSE_A_STALE_CHANGE),
            (self.token_used_twice, KEY_REFUSE_A_TOKEN_USED_TWICE),
        ]
        .into_iter()
        .filter_map(|(relaxed, key)| relaxed.then_some(key))
        .collect()
    }
}

/// The refusal of a constraint: it names the risky Setting that would let the write through.
pub(crate) fn refused(word: Name, key: Name, why: impl std::fmt::Display) -> Refusal {
    Refusal::new(word, format!("{why} (a constraint of the store: the risky Setting {key}, set to false, lets it through)"))
}

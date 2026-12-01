//! Secret's Settings: the guards before a secret leaves custody.
//!
//! The owner's ruling of 1 Dec 2026 (draft.md chapter 2, "Unsafe switches and the list of
//! changes", read as "a risky Setting"): a guard before a loss that cannot be undone is a RISKY
//! Setting, on by default, changed only by the Owner or under a Grant of his that names it; a
//! secret leaving is such a loss. So a reveal and a lend each have one, risky. The Owner's own
//! archive carries his secrets, as he ruled, so its Setting starts on and normal.
//!
//! The Gate reads the values in force and hands them in as [`LeavingGuards`]. Secret adds no ask
//! and no wait: a refusal before a secret leaves names the Setting that would let it through.
//!
//! Secret's fourth key, the vault's crypto policy, is declared in [`crate::policy`] beside the rule
//! Secret supplies for it; it joins [`setting_keys`] where the table of keys is handed that rule.

use core_base::register::Refusal;
use core_decls::setting::{CompareRule, KeyDecl, Value};
use core_base::register::Name;

/// On: a reveal needs a covering Grant or an Owner's yes. Risky.
pub const KEY_REVEAL_NEEDS_BASIS: Name = Name::new("secret.reveal_needs_basis");
/// On: a lend needs a further Grant or an Owner's yes. Risky.
pub const KEY_LEND_NEEDS_BASIS: Name = Name::new("secret.lend_needs_basis");
/// On: the Owner's archive carries the values of his kept secrets; off, their handles only. Normal.
pub const KEY_ARCHIVE_CARRIES_VALUES: Name = Name::new("secret.archive_carries_values");

/// The declarations of Secret's Setting keys, Secret's own part of the declaration. An unreadable
/// row reads as the strictest value: a basis needed, an archive without values.
pub fn setting_keys() -> Vec<KeyDecl> {
    vec![
        KeyDecl::new(KEY_REVEAL_NEEDS_BASIS, Value::Bool(true), Value::Bool(true), CompareRule::TrueIsStricter).risky(),
        KeyDecl::new(KEY_LEND_NEEDS_BASIS, Value::Bool(true), Value::Bool(true), CompareRule::TrueIsStricter).risky(),
        KeyDecl::new(KEY_ARCHIVE_CARRIES_VALUES, Value::Bool(true), Value::Bool(false), CompareRule::FalseIsStricter),
    ]
}

/// The values in force of Secret's three Settings, as the Gate reads them for one act.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeavingGuards {
    pub reveal_needs_basis: bool,
    pub lend_needs_basis: bool,
    pub archive_carries_values: bool,
}

impl LeavingGuards {
    /// The declared defaults: what an act reads where no row changed a key.
    pub const DEFAULTS: LeavingGuards = LeavingGuards { reveal_needs_basis: true, lend_needs_basis: true, archive_carries_values: true };

    /// From the values in force: `value_of(key)` gives a key's value, `None` when it cannot be read;
    /// a key that is missing or not a `Bool` reads as its declared strictest.
    pub fn in_force(value_of: &dyn Fn(&Name) -> Option<Value>) -> LeavingGuards {
        let decls = setting_keys();
        let read = |key: Name| {
            let decl = decls.iter().find(|d| d.name == key).expect("each key is declared above");
            value_of(&key).and_then(|v| v.as_bool()).or_else(|| decl.strictest.as_bool()).expect("each key is a Bool")
        };
        LeavingGuards {
            reveal_needs_basis: read(KEY_REVEAL_NEEDS_BASIS),
            lend_needs_basis: read(KEY_LEND_NEEDS_BASIS),
            archive_carries_values: read(KEY_ARCHIVE_CARRIES_VALUES),
        }
    }
}

/// A refusal before a secret leaves: it names the Setting that would let it through.
pub(crate) fn refused_by_setting(word: Name, key: Name, why: &str) -> Refusal {
    Refusal::new(word, format!("{why}; the Setting {key} would let it through"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_decls::setting::SetBy;

    /// The owner's ruling: the guard before a reveal and before a lend is risky; his archive's is
    /// on and normal. An unreadable value reads as the strictest.
    #[test]
    fn the_guards_before_a_secret_leaves_are_secrets_settings_risky_but_the_owners_archive() {
        let keys = setting_keys();
        let mark = |key: Name| keys.iter().find(|d| d.name == key).map(|d| d.set_by);
        assert_eq!(mark(KEY_REVEAL_NEEDS_BASIS), Some(SetBy::Risky));
        assert_eq!(mark(KEY_LEND_NEEDS_BASIS), Some(SetBy::Risky));
        assert_eq!(mark(KEY_ARCHIVE_CARRIES_VALUES), Some(SetBy::Normal));
        assert!(keys.iter().all(|d| d.name.as_str().starts_with("secret.") && d.default.as_bool().is_some()));
        assert_eq!(LeavingGuards::in_force(&|k| keys.iter().find(|d| d.name == *k).map(|d| d.default.clone())), LeavingGuards::DEFAULTS);
        let strictest = LeavingGuards::in_force(&|_| None);
        assert!(strictest.reveal_needs_basis && strictest.lend_needs_basis && !strictest.archive_carries_values);
        let relaxed = LeavingGuards::in_force(&|_| Some(Value::Bool(false)));
        assert!(!relaxed.reveal_needs_basis && !relaxed.lend_needs_basis && !relaxed.archive_carries_values);
    }
}

//! The pack's own list of the Setting changes it makes, and its comparison with the vault's list (draft.md chapter 2,
//! "The pack's own list, and the vault's"; the owner's words of 30 Nov 2026: "a pack has its own list and vault
//! generates a new one and agent can compare"). The vault writes its own list (brief 22); no pack writes that one.
//! What is here is the pack's side, read from its declaration, and the one comparison any agent that reads both
//! lists runs. A difference is a notice for the Owner; it refuses nothing.

use crate::declaration::Declaration;
use core_base::register::Name;
use core_decls::setting::Value;
use std::collections::BTreeSet;

/// One change of a Setting key: the value it lands, or, for a risky key the pack asks the Owner to relax, no value
/// (the Owner picks it).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ChangeLine {
    pub key: Name,
    pub value: Option<Value>,
}

/// The pack's own list: the values it brings for keys that exist, and the risky keys it asks to be relaxed.
pub fn pack_list(decl: &Declaration) -> Vec<ChangeLine> {
    let values = decl.values.iter().map(|v| ChangeLine {
        key: v.key.clone(),
        value: Some(v.value.clone()),
    });
    let asked = decl.risky_asked.iter().map(|r| ChangeLine {
        key: r.key.clone(),
        value: None,
    });
    let overrides = decl.overrides().map(|(key, value)| ChangeLine {
        key: key.clone(),
        value: Some(value),
    });
    values
        .chain(asked)
        .chain(overrides)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// What an agent finds when it compares the two lists. Empty both ways: nothing to say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    /// Lines the pack says it made that the vault's list does not hold.
    pub only_in_pack: Vec<ChangeLine>,
    /// Lines the vault wrote for this pack that the pack's list does not hold: the ones the Owner is told of first.
    pub only_in_vault: Vec<ChangeLine>,
}

impl Comparison {
    pub fn agrees(&self) -> bool {
        self.only_in_pack.is_empty() && self.only_in_vault.is_empty()
    }
}

/// The comparison of the pack's list with the vault's list for that pack. A risky key the vault shows relaxed to a
/// value matches the pack's line that asked for it with no value.
pub fn compare(pack: &[ChangeLine], vault: &[ChangeLine]) -> Comparison {
    let matches = |p: &ChangeLine, v: &ChangeLine| p.key == v.key && (p.value.is_none() || p.value == v.value);
    Comparison {
        only_in_pack: pack.iter().filter(|p| !vault.iter().any(|v| matches(p, v))).cloned().collect(),
        only_in_vault: vault.iter().filter(|v| !pack.iter().any(|p| matches(p, v))).cloned().collect(),
    }
}

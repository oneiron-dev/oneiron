// PORTED FROM crates/oneiron/src/setting/mod.rs @ fc850abbb26
//! The rules of a setting key's declaration, and the table of keys in force. The declaration itself is data and
//! lives in `core_decls::setting` (the pack contract's handle D3; DESIGN.md 4.2 item 3; step 2, 5.2 and seam 9).
//! The Gate builds the table of keys from the build's declarations when the vault opens and hands it down
//! ([`KeyTable`]).

use crate::compare::{no_wider_of, no_wider_under, value_fits};
use crate::{Combination, SetBy, words};
use core_base::register::{Name, Refusal, Register, RegisterBuilder};
use core_decls::setting::{AbsentEnd, Carrier, CompareRule, KeyDecl, PlaceKind, SuppliedRule, Value};
use core_decls::setting::ValueType;
use std::collections::BTreeMap;

/// The checks of one declaration, made when the table of keys is put together.
pub trait KeyDeclRules {
    fn check(&self) -> Result<(), Refusal>;
}

impl KeyDeclRules for KeyDecl {
    fn check(&self) -> Result<(), Refusal> {
        let invalid = |why: &str| {
            Err(Refusal::new(words::DECLARATION_INVALID, format!("the setting key {}: {why}", self.name)))
        };
        if self.places.is_empty() {
            return invalid("it admits no place");
        }
        // Need G80: a place at a row and the kinds of row are said together, so no value sits at a row of no kind.
        if (self.admits(PlaceKind::Row) || self.admits(PlaceKind::PersonAtRow)) == self.row_kinds.is_empty() {
            return invalid("it takes a value at a row exactly when it names the kinds of row");
        }
        if let Some(t) = self.rule.takes() {
            if t != self.value_type {
                return invalid("its compare rule does not take a value of its type");
            }
        }
        match self.combination {
            Some(Combination::OrderedNeverMerged) if self.rule == CompareRule::NotComparable => {
                return invalid("ordered non-merge needs an order");
            }
            Some(Combination::StrictestWithinArea | Combination::GovernedAlternative { .. })
                if !self.rule.has_meet() =>
            {
                return invalid("combining bounds needs a meet");
            }
            _ => {}
        }
        if self.map_holds_names && self.value_type != ValueType::Map {
            return invalid("it says that its map holds names, and its value is no map");
        }
        if !value_fits(self, &self.default) {
            return invalid("its default is not of its type");
        }
        if !value_fits(self, &self.strictest) {
            return invalid("its strictest value is not of its type");
        }
        if self.rule.has_meet() && !no_wider_of(self, &self.strictest, &self.default) {
            return invalid("its strictest value is wider than its default");
        }
        // Card T30: the absent value stands at one end of an order, so a key with no order declares none (its read
        // takes no meet and could not rank it); and the absent value at the loosest end ("no cap") is never what an
        // unreadable or lost row reads as. A key ordered and never merged has an order and no meet: its absent value
        // may stand at the strictest end alone (a narrower "nothing allowed" masks nothing looser above it).
        let strictest_of_a_supplied_order = self.rule == CompareRule::OrderedNeverMerged && self.absent == Some(AbsentEnd::Strictest);
        if self.absent.is_some() && !self.rule.has_meet() && !strictest_of_a_supplied_order {
            return invalid("it declares an absent value and has no order to place it in");
        }
        if self.rule == CompareRule::OrderedNeverMerged && self.supplied_rule.is_none() {
            return invalid("its order is supplied by its owning notion and it names no supplied rule");
        }
        // The read of a key with no meet lets the narrowest value decide, so a value below the vault could be looser
        // than the vault's by the supplied order while the taint line reads the vault alone. Until the design says how
        // such a key combines along the chain, it is declared at the vault and nowhere else.
        if self.rule == CompareRule::OrderedNeverMerged && self.places != [PlaceKind::Vault] {
            return invalid("it is ordered and never merged, and such a key takes a value at the vault alone");
        }
        if self.absent == Some(AbsentEnd::Loosest) && self.strictest == Value::Absent {
            return invalid("its strictest value is the absent value at the loosest end of its order");
        }
        // DESIGN.md 3.8 and part 5: "a default that refuses work names its carrier, or it does not refuse".
        if let Some(r) = &self.refuses_work {
            if !r.carrier.as_ref().is_some_and(Carrier::is_named) {
                return Err(Refusal::new(
                    words::DEFAULT_WITHOUT_CARRIER,
                    format!("the setting key {}: its default refuses work and names no carrier", self.name),
                ));
            }
        }
        Ok(())
    }
}

/// The table of keys in force: the build's declarations, closed, each with the rule its owning notion supplies for it
/// (`KeyDecl::supplied_rule`). Handed down by the Gate.
#[derive(Clone, Debug)]
pub struct KeyTable {
    keys: Register<KeyDecl>,
    /// The supplied rule of each key that names one, by the key's name.
    supplied: BTreeMap<Name, SuppliedRule>,
}

impl KeyTable {
    /// Puts the table together from `(owner, declaration)` pairs: each declaration is checked
    /// ([`KeyDecl::check`]), and a key declared twice is refused naming both owners. No supplied rule is handed in, so a
    /// key that names one is refused.
    pub fn build(decls: impl IntoIterator<Item = (Name, KeyDecl)>) -> Result<KeyTable, Refusal> {
        KeyTable::build_with(decls, [])
    }

    /// As [`KeyTable::build`], with the rules the owning notions supply: `(owner, name, rule)`, the name a declaration
    /// gives it. A rule is found by its owner and its name: a key that names a rule not handed in, or a rule another
    /// owner supplies (a pack's key that names a notion's rule), is refused, never passed with no check or under a
    /// check that is not its owner's; a name handed in twice is refused.
    pub fn build_with(
        decls: impl IntoIterator<Item = (Name, KeyDecl)>,
        supplied: impl IntoIterator<Item = (Name, Name, SuppliedRule)>,
    ) -> Result<KeyTable, Refusal> {
        let mut by_name = BTreeMap::new();
        for (owner, name, rule) in supplied {
            if by_name.insert(name.clone(), (owner, rule)).is_some() {
                return Err(Refusal::new(words::DECLARED_TWICE, format!("the supplied rule {name} is handed in twice")));
            }
        }
        let mut builder = RegisterBuilder::new("setting key");
        let mut supplied = BTreeMap::new();
        for (owner, decl) in decls {
            decl.check()?;
            let name = decl.name.clone();
            if let Some(rule) = &decl.supplied_rule {
                let (_, held) = by_name.get(rule).filter(|(supplier, _)| *supplier == owner).ok_or_else(|| {
                    Refusal::new(
                        words::DECLARATION_INVALID,
                        format!("the setting key {name} of {owner} names the supplied rule {rule}, which the table of keys was not handed by {owner}"),
                    )
                })?;
                // As for a key with a meet: what an unreadable row reads as is no wider than the default (SG-2).
                if decl.rule == CompareRule::OrderedNeverMerged && !no_wider_under(&decl, Some(held), &decl.strictest, &decl.default) {
                    return Err(Refusal::new(
                        words::DECLARATION_INVALID,
                        format!("the setting key {name}: its strictest value is wider than its default by the supplied order"),
                    ));
                }
                supplied.insert(name.clone(), *held);
            }
            builder
                .declare(&owner, name, decl)
                .map_err(|twice| Refusal::new(words::DECLARED_TWICE, twice.to_string()))?;
        }
        let table = KeyTable { keys: builder.close(), supplied };
        for decl in table.iter() {
            if let Some(Combination::GovernedAlternative { switch }) = &decl.combination {
                let policy = table.require(switch)?;
                if table.owner_of(switch) != table.owner_of(&decl.name)
                    || policy.places != [PlaceKind::Vault]
                    || policy.set_by != SetBy::Risky
                    || policy.rule != CompareRule::FalseIsStricter
                    || policy.default != Value::Bool(false)
                    || policy.retired
                    || policy.combination.is_some()
                    || switch == &decl.name
                {
                    return Err(Refusal::new(
                        words::DECLARATION_INVALID,
                        format!("{switch} must be the owner's risky, default-off vault switch"),
                    ));
                }
            }
        }
        Ok(table)
    }

    /// The rule the owning notion supplies for a key; `None` when the key names none.
    pub fn supplied(&self, key: &Name) -> Option<&SuppliedRule> {
        self.supplied.get(key)
    }

    pub fn empty() -> KeyTable {
        KeyTable { keys: Register::empty("setting key"), supplied: BTreeMap::new() }
    }
    pub fn get(&self, key: &Name) -> Option<&KeyDecl> {
        self.keys.get(key)
    }
    /// The declaration, or a refusal that ends in [`words::UNKNOWN_KEY`].
    pub fn require(&self, key: &Name) -> Result<&KeyDecl, Refusal> {
        self.get(key)
            .ok_or_else(|| Refusal::new(words::UNKNOWN_KEY, format!("no setting key {key} is declared in this build")))
    }
    pub fn owner_of(&self, key: &Name) -> Option<&Name> {
        self.keys.owner_of(key)
    }
    /// The declarations of the Settings in use, sorted by name. A retired key is none of them: it is found by its name
    /// alone ([`KeyTable::get`]).
    pub fn iter(&self) -> impl Iterator<Item = &KeyDecl> {
        self.all().filter(|key| !key.retired)
    }
    /// The keys that are only a route to a field of a preset ([`KeyDecl::retired`]), sorted by name.
    pub fn retired(&self) -> impl Iterator<Item = &KeyDecl> {
        self.all().filter(|key| key.retired)
    }
    /// Every declaration, in use and retired.
    pub fn all(&self) -> impl Iterator<Item = &KeyDecl> {
        self.keys.iter().map(|d| &d.what)
    }
    pub fn len(&self) -> usize {
        self.iter().count()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod declaration_tests {
    use super::*;
    use core_decls::setting::{CompareRule, ValueType};

    /// Card T30: the absent value is declared only where an order places it, and never as the strictest at the loosest
    /// end, so that an unreadable or lost row of a cap never reads as "no cap".
    #[test]
    fn an_absent_value_needs_an_order_and_is_never_a_loosest_strictest() {
        let name = Name::new("test.cap");
        let refused = |d: KeyDecl| KeyTable::build(vec![(Name::new("core"), d)]).unwrap_err().to_string();
        let no_order = KeyDecl::new(name.clone(), Value::Int(3), Value::Int(0), CompareRule::NotComparable)
            .absent(AbsentEnd::Loosest, ValueType::Int);
        assert!(refused(no_order).contains("no order"));
        let loose_floor = KeyDecl::new(name.clone(), Value::Absent, Value::Absent, CompareRule::SmallerIsStricter)
            .absent(AbsentEnd::Loosest, ValueType::Int);
        assert!(refused(loose_floor).contains("loosest end"));
        let cap = KeyDecl::new(name, Value::Absent, Value::Int(0), CompareRule::SmallerIsStricter).absent(AbsentEnd::Loosest, ValueType::Int);
        assert!(KeyTable::build(vec![(Name::new("core"), cap)]).is_ok(), "no cap by default, zero when unreadable");
    }
}

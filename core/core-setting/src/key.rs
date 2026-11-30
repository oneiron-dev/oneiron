// PORTED FROM crates/oneiron/src/setting/mod.rs @ fc850abbb26
//! The rules of a setting key's declaration, and the table of keys in force. The declaration itself is data and
//! lives in `core_decls::setting` (the pack contract's handle D3; DESIGN.md 4.2 item 3; step 2, 5.2 and seam 9).
//! The Gate builds the table of keys from the build's declarations when the vault opens and hands it down
//! ([`KeyTable`]).

use crate::compare::{no_wider_of, value_fits};
use crate::words;
use core_base::register::{Name, Refusal, Register, RegisterBuilder};
use core_decls::setting::{Carrier, KeyDecl};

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
        if let Some(t) = self.rule.takes() {
            if t != self.value_type {
                return invalid("its compare rule does not take a value of its type");
            }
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

/// The table of keys in force: the build's declarations, closed. Handed down by the Gate.
#[derive(Clone, Debug)]
pub struct KeyTable {
    keys: Register<KeyDecl>,
}

impl KeyTable {
    /// Puts the table together from `(owner, declaration)` pairs: each declaration is checked
    /// ([`KeyDecl::check`]), and a key declared twice is refused naming both owners.
    pub fn build(decls: impl IntoIterator<Item = (Name, KeyDecl)>) -> Result<KeyTable, Refusal> {
        let mut builder = RegisterBuilder::new("setting key");
        for (owner, decl) in decls {
            decl.check()?;
            let name = decl.name.clone();
            builder
                .declare(&owner, name, decl)
                .map_err(|twice| Refusal::new(words::DECLARED_TWICE, twice.to_string()))?;
        }
        Ok(KeyTable { keys: builder.close() })
    }

    pub fn empty() -> KeyTable {
        KeyTable { keys: Register::empty("setting key") }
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
    /// The declarations, sorted by name.
    pub fn iter(&self) -> impl Iterator<Item = &KeyDecl> {
        self.keys.iter().map(|d| &d.what)
    }
    pub fn len(&self) -> usize {
        self.keys.len()
    }
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
}

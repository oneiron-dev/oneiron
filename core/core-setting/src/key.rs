//! The declaration of a setting key: the pack contract's handle D3 (DESIGN.md 4.2 item 3; step 2,
//! 5.2 and seam 9). Pack holds it as data; the Gate builds the table of keys from the build's
//! declarations when the vault opens and hands it down ([`KeyTable`]).

use crate::compare::{no_wider, value_fits};
use crate::{Value, words};
use core_base::register::{Name, Refusal, Register, RegisterBuilder};
use serde::{Deserialize, Serialize};

/// The type of a key's value: one variant of [`Value`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValueType {
    Bool,
    Int,
    Text,
    Name,
    List,
    Map,
}

impl ValueType {
    pub fn of(value: &Value) -> ValueType {
        match value {
            Value::Bool(_) => ValueType::Bool,
            Value::Int(_) => ValueType::Int,
            Value::Text(_) => ValueType::Text,
            Value::Name(_) => ValueType::Name,
            Value::List(_) => ValueType::List,
            Value::Map(_) => ValueType::Map,
        }
    }
}

/// The places a value of a key may sit (DESIGN.md 3.8: "the vault, a project, a person, a machine").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PlaceKind {
    Vault,
    Project,
    Person,
    Machine,
}

/// The key's own rule for comparing two values: which of two is stricter. A closed list
/// (ARCH-0086 1.5, "The order"); every rule that has a meet has a lawful one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompareRule {
    /// An `Int`: the smaller is stricter (a cap, a lifetime, a threshold). The docs' `lower`.
    SmallerIsStricter,
    /// An `Int`: the larger is stricter (a wait, a rest, a count of agreeing rulings). `higher`.
    LargerIsStricter,
    /// A `Bool` whose `false` refuses (a capability switched off).
    FalseIsStricter,
    /// A `Bool` whose `true` refuses (ask first, the secret scan on).
    TrueIsStricter,
    /// A `List` read as a set, a permit list: the subset is stricter; the meet is the intersection.
    SubsetIsStricter,
    /// A `List` read as a set, a protect list: the superset is stricter; the meet is the union.
    SupersetIsStricter,
    // TRIAL[setting-6]: the brief's closed set has no rule for a Map; ARCH-0093 gives `grant.role_scope` the order `each`.
    /// A `Map` whose entries are `List`s: entry by entry the subset is stricter, and an entry that
    /// is absent permits nothing (ARCH-0086 1.5: "an absent entry of a map ... permits nothing").
    SubsetPerEntryIsStricter,
    /// No value is stricter than another: a move is safe only when it changes nothing (`none`).
    NotComparable,
}

impl CompareRule {
    /// True when rows of the key combine by their meet: only then does "the strictest wins".
    pub fn has_meet(self) -> bool {
        !matches!(self, CompareRule::NotComparable)
    }

    /// The type of value the rule compares; `None` when it takes any type.
    pub fn takes(self) -> Option<ValueType> {
        use CompareRule::*;
        match self {
            SmallerIsStricter | LargerIsStricter => Some(ValueType::Int),
            FalseIsStricter | TrueIsStricter => Some(ValueType::Bool),
            SubsetIsStricter | SupersetIsStricter => Some(ValueType::List),
            SubsetPerEntryIsStricter => Some(ValueType::Map),
            NotComparable => None,
        }
    }
}

/// What a key's rows do when a saved image is restored over a live vault (ARCH-0086 1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Restore {
    /// The live vault's choice stands; the default.
    Live,
    /// The choice is part of what records mean and comes back with them.
    Content,
}

/// Whether a key's value holds on every machine of the vault or is a choice about one machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sync {
    /// The owner's choice holds on every machine: in a rooted vault each change is a signed act.
    Vault,
    /// A choice about this machine: it never travels and is never a signed act.
    Install,
}

/// The key's ONE hook, as data (ARCH-0086 1.2: "re-arm a schedule, clear parks that wait on the
/// key"; step 2, seam 9). Names only: the Gate writes the due rows and clears the waits in the
/// commit of the change, and no code of a pack runs inside the write (SG-4).
// CHOICE[C72]: D3 declares only the accepted page's one hook, as data; a connection's state stays the pack's row.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ChangeHook {
    /// The declared jobs (Schedule's names) that are armed again from the new value in force.
    pub jobs_armed_again: Vec<Name>,
    /// The kinds of wait (Run's names) on this key that are cleared.
    pub waits_cleared: Vec<Name>,
}

impl ChangeHook {
    pub fn is_empty(&self) -> bool {
        self.jobs_armed_again.is_empty() && self.waits_cleared.is_empty()
    }
}

/// What a default that refuses work bounds (DESIGN.md 3.8: "a cap, a count, an expiry").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkBound {
    Cap,
    Count,
    Expiry,
}

/// The four losses a limit may stand before (DESIGN.md part 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Loss {
    DataWithNoCopy,
    MoneyLeaving,
    SecretLeaving,
    OwnerLockedOut,
}

/// What carries a default that refuses work (DESIGN.md part 5, "Carrier"): one of the four
/// losses, an accepted page, his own words, or a proof or a physical fact that is not a quota
/// (DESIGN.md part 5, "Not limits": a one-time challenge, a vendor's own expiry, a parser's bound).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Carrier {
    Loss(Loss),
    AcceptedPage { page: String, anchor: String },
    OwnerWords { words: String, said_on: String },
    ProofOrFact { what: String },
}

impl Carrier {
    /// True when the carrier names something: a text carrier with an empty text names nothing.
    pub fn is_named(&self) -> bool {
        match self {
            Carrier::Loss(_) => true,
            Carrier::AcceptedPage { page, anchor } => !page.trim().is_empty() && !anchor.trim().is_empty(),
            Carrier::OwnerWords { words, said_on } => !words.trim().is_empty() && !said_on.trim().is_empty(),
            Carrier::ProofOrFact { what } => !what.trim().is_empty(),
        }
    }
}

/// Said by a key whose default refuses work. The carrier is optional in the data so that a
/// declaration that arrives without one can be refused by name when the table is put together.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefusesWork {
    pub bound: WorkBound,
    pub carrier: Option<Carrier>,
}

/// The declaration of one setting key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyDecl {
    pub name: Name,
    pub value_type: ValueType,
    /// The good default, "today's value" for an existing choice (DESIGN.md 3.8).
    pub default: Value,
    /// The value an unreadable row or a lost default reads as (SG-2). For a key with a meet it
    /// must be no wider than the default; for a key with no order nothing can check it.
    pub strictest: Value,
    pub places: Vec<PlaceKind>,
    pub rule: CompareRule,
    pub restore: Restore,
    pub sync: Sync,
    pub on_change: ChangeHook,
    pub refuses_work: Option<RefusesWork>,
}

impl KeyDecl {
    /// A key at the vault only, `restore: live`, `sync: vault`, with no hook, whose default
    /// refuses no work. The type is the default's.
    pub fn new(name: Name, default: Value, strictest: Value, rule: CompareRule) -> KeyDecl {
        KeyDecl {
            name,
            value_type: ValueType::of(&default),
            default,
            strictest,
            places: vec![PlaceKind::Vault],
            rule,
            restore: Restore::Live,
            sync: Sync::Vault,
            on_change: ChangeHook::default(),
            refuses_work: None,
        }
    }
    pub fn at(mut self, places: &[PlaceKind]) -> KeyDecl {
        self.places = places.to_vec();
        self
    }
    pub fn restore(mut self, restore: Restore) -> KeyDecl {
        self.restore = restore;
        self
    }
    pub fn sync(mut self, sync: Sync) -> KeyDecl {
        self.sync = sync;
        self
    }
    pub fn on_change(mut self, hook: ChangeHook) -> KeyDecl {
        self.on_change = hook;
        self
    }
    pub fn refuses_work(mut self, bound: WorkBound, carrier: Option<Carrier>) -> KeyDecl {
        self.refuses_work = Some(RefusesWork { bound, carrier });
        self
    }

    pub fn admits(&self, kind: PlaceKind) -> bool {
        self.places.contains(&kind)
    }

    /// The checks of one declaration, made when the table of keys is put together.
    pub fn check(&self) -> Result<(), Refusal> {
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
        if self.rule.has_meet() && !no_wider(self.rule, &self.strictest, &self.default) {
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

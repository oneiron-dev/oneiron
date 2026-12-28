//! Setting's declared forms: a value, the declaration of a key (the pack contract's handle D3), the place a value
//! sits at, and the input form of `setting.set` and the output form of `setting.read` (the packs' need TRAIN-N1).
//!
//! Owner: Setting (`core-setting`). Data and its own readers only. Whether a declaration holds together
//! (`KeyDeclRules::check`), the table of keys in force, comparing two values, the key of a value's row and every
//! read of a value in force are rules, and stay in `core-setting`.

use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::scope::{Axis, Location, Place};
use serde::{Deserialize, Deserializer, Serialize};
use std::cell::Cell;
use std::collections::BTreeMap;

mod by_place;
pub use by_place::{AtPlace, place_key};

/// The value of a Setting: a small closed data model, the same on every machine.
///
/// The role table (the key `grant.role_scope`) is a `Map` from a role's name to a `List` of
/// `Name`s (the powers of that role); Grant reads it as a value handed down (step 2, 4.1).
///
/// A value nests at most [`VALUE_DEPTH_LIMIT`] levels: bytes that nest deeper do not read as a `Value`, in any format.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Text(String),
    Name(Name),
    List(#[serde(deserialize_with = "read_one_level_down")] Vec<Value>),
    Map(#[serde(deserialize_with = "read_one_level_down")] BTreeMap<String, Value>),
    /// The absent value of a key that declares one (`KeyDecl::absent`, card T30): "no cap", "no limit". It stands at one
    /// end of the key's order. Added last, so the bytes of every older value stay as they were.
    Absent,
}

/// The levels a [`Value`] may nest, the value itself counted: a text is one level, a list of texts two, the role table
/// (a map of lists of names) three. A read uses stack for every level, and the bytes of a value come from a signed act
/// or a row another machine wrote, so the read counts the levels and refuses a list or a map at the last level, full or
/// empty, before it reads what that one holds. It can not be raised by a caller.
pub const VALUE_DEPTH_LIMIT: usize = 64;

thread_local! {
    /// The lists and maps of a `Value`, one inside the other, whose read is under way on this thread.
    static LEVELS_BEING_READ: Cell<usize> = const { Cell::new(0) };
}

/// One list or map of a `Value` being read: counted from its making to its drop, also when the read fails or unwinds.
struct LevelBeingRead;

impl Drop for LevelBeingRead {
    fn drop(&mut self) {
        LEVELS_BEING_READ.with(|levels| levels.set(levels.get() - 1));
    }
}

/// Reads what a list or a map of a [`Value`] holds, one level below it. The value at the top is the first level, so
/// the list or map that stands at the last level is refused here, before anything it holds is read.
fn read_one_level_down<'de, D: Deserializer<'de>, T: Deserialize<'de>>(from: D) -> Result<T, D::Error> {
    let level = LEVELS_BEING_READ.with(|levels| {
        levels.set(levels.get() + 1);
        levels.get()
    });
    let _counted = LevelBeingRead;
    if level >= VALUE_DEPTH_LIMIT {
        return Err(serde::de::Error::custom(format_args!("a setting value nests at most {VALUE_DEPTH_LIMIT} levels")));
    }
    T::deserialize(from)
}

impl Value {
    pub fn as_bool(&self) -> Option<bool> {
        if let Value::Bool(b) = self { Some(*b) } else { None }
    }
    pub fn as_int(&self) -> Option<i64> {
        if let Value::Int(i) = self { Some(*i) } else { None }
    }
    pub fn as_text(&self) -> Option<&str> {
        if let Value::Text(t) = self { Some(t) } else { None }
    }
    pub fn as_name(&self) -> Option<&Name> {
        if let Value::Name(n) = self { Some(n) } else { None }
    }
    pub fn as_list(&self) -> Option<&[Value]> {
        if let Value::List(l) = self { Some(l) } else { None }
    }
    pub fn as_map(&self) -> Option<&BTreeMap<String, Value>> {
        if let Value::Map(m) = self { Some(m) } else { None }
    }
}

/// The values a scoped delegation of a risky setting permits. Setting judges the bound
/// by the key's own order; an unordered choice can be delegated by listing its modes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValueBound {
    /// No wider than the value already in force.
    Meet,
    /// No wider than this fixed limit.
    NoWiderThan(Value),
    /// Exactly one of these values, regardless of order.
    OneOf(Vec<Value>),
    /// The project or circle chooses freely.
    Any,
}

/// The type of a key's value: one variant of [`Value`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValueType {
    Bool,
    Int,
    Text,
    Name,
    List,
    Map,
    /// The type of `Value::Absent` alone. It fits a key of any type that declares an absent end. Added last.
    Absent,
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
            Value::Absent => ValueType::Absent,
        }
    }
}

/// The places a value of a key may sit (DESIGN.md 3.8: "the vault, a project, a person, a machine").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PlaceKind {
    /// The level of the whole vault: `core_rows::scope::Location::Vault`, the one vault-level place.
    Vault,
    Project,
    Person,
    Machine,
    /// One item of a family of keys (cards T28 and T30): one value per item, a line or a machine's device, named by its
    /// id. An item's row sits at the level of the whole vault and meets the vault's row as a machine's does. Added last,
    /// so the bytes of every older place stay as they were.
    Item,
    /// One row of a declared kind of the key's own pack (need G80: a mail account, a room, a platform): one value per
    /// row, in force only while the row stands. The declaration names the kinds ([`KeyDecl::row_kinds`]). In the chain
    /// it stands narrower than the project the row lies in. Added last, so the bytes of every older place stay.
    Row,
    /// One person at one such row: that person's own value there (an agent's posture in one room), narrower than the
    /// row's value. Added last.
    PersonAtRow,
    /// One trust circle. Keep last to preserve the tags of all older places.
    Circle,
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
    /// Ordered and never merged (the encryption switch's design, part 8, seam 1). The order is not Setting's to know:
    /// the key's owning notion supplies it ([`SuppliedRule::no_wider`], named by [`KeyDecl::supplied_rule`]). It gives a
    /// change its direction and places the key on the taint line; it never combines two rows: two acts that differ and
    /// saw the same head stay a conflict until an act that saw both ends it. Added last, so older bytes stay.
    OrderedNeverMerged,
}

impl CompareRule {
    /// True when rows of the key combine by their meet: only then does "the strictest wins".
    pub fn has_meet(self) -> bool {
        !matches!(self, CompareRule::NotComparable | CompareRule::OrderedNeverMerged)
    }

    /// The type of value the rule compares; `None` when it takes any type.
    pub fn takes(self) -> Option<ValueType> {
        use CompareRule::*;
        match self {
            SmallerIsStricter | LargerIsStricter => Some(ValueType::Int),
            FalseIsStricter | TrueIsStricter => Some(ValueType::Bool),
            SubsetIsStricter | SupersetIsStricter => Some(ValueType::List),
            SubsetPerEntryIsStricter => Some(ValueType::Map),
            NotComparable | OrderedNeverMerged => None,
        }
    }
}

/// Who signed a change of a key, as its check is told it (the encryption switch's design, part 8, seam 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeSigner {
    /// The Owner of the vault.
    Owner,
    /// Anyone else whose change counts at all: the holder of a Grant of the Owner's that names the key, or of the
    /// ordinary Grant for Settings on a normal key.
    UnderGrant,
}

impl ChangeSigner {
    /// This signer with the core's signature format its act verified in (the switch's piece 11).
    pub const fn signed_in(self, format: u8) -> ChangeSignature {
        ChangeSignature { signer: self, format }
    }
}

/// Who signed a change of a key, and the core's signature format of the act: 1, Ed25519 alone; 2, the dual record
/// (the encryption switch's design, part 12). It stands beside [`ChangeSigner`], which the supplied rules are handed
/// as before. In a stored form with names, one written before the format was carried reads as format 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeSignature {
    pub signer: ChangeSigner,
    #[serde(default = "format_1")]
    pub format: u8,
}

const fn format_1() -> u8 {
    1
}

/// What the notion that owns a key supplies for it, by a name the key's declaration gives
/// ([`KeyDecl::supplied_rule`]): two pure functions. They are plain function pointers, so they hold no state: each
/// depends on nothing but its inputs and answers alike on every machine, inside the fold. Setting sits below the
/// owning notion, so the Gate hands the functions in beside the declarations (`core_setting::KeyTable::build_with`);
/// neither reaches a row, a clock or a Grant.
#[derive(Clone, Copy, Debug)]
pub struct SuppliedRule {
    /// The order of two values of the key: true when `a` is no wider (at least as strict) than `b`. Read only by a key
    /// whose rule is [`CompareRule::OrderedNeverMerged`]; a key with a rule of the closed list keeps that rule's order.
    pub no_wider: fn(a: &Value, b: &Value) -> bool,
    /// Whether a change of the key's value at one place counts. `before` holds the values the change replaces, sorted
    /// and each once: none when the place held no value of its own, one in the ordinary case, two or more when the act
    /// saw heads that differ (the conflict it ends). `after` is the value it writes (`None`: it clears the place). A
    /// value that cannot be read is handed in as the key's strictest. `Ok` counts; a refusal leaves the change with
    /// no effect.
    pub check: fn(before: &[Value], after: Option<&Value>, signer: ChangeSigner) -> Result<(), Refusal>,
    /// [`Self::check`] for an act whose OWN signature the fold judged: handed the signer with the line that signature
    /// meets ([`ChangeSignature::format`]: 0 none, 1 a classical mark or a dual record below the key's rule, 2 a dual
    /// record of it), so a condition on the signature is judged against the values the act replaced, again at every
    /// fold, the same in every order of arrival. `None`: every act is judged by `check`. Like `check`, it reaches no
    /// row, clock, key or Grant.
    pub check_signed: Option<fn(before: &[Value], after: Option<&Value>, signed: ChangeSignature) -> Result<(), Refusal>>,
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

/// Who may change a key: the catalogue's `set_by` class, the ONE mark of a Setting (the owner's ruling of 1 Dec 2026,
/// draft.md chapter 2, "Unsafe switches and the list of changes", read as "a risky Setting"). A key declares the mark it
/// starts with; the Owner moves it, both ways, and the move is a row in the list of changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SetBy {
    /// Changed by whoever holds the ordinary Grant for Settings.
    #[default]
    Normal,
    /// Changed only by the Owner, or under a Grant of the Owner's that names the key.
    Risky,
}

impl SetBy {
    pub fn is_normal(&self) -> bool {
        matches!(self, SetBy::Normal)
    }
}

/// Which proved person a read is about. Missing evidence never substitutes another role.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubjectRole {
    #[default]
    Acting,
    Audience,
    Contributor,
}

/// How applicable peers decide. An alternative needs a separate, settled risky switch
/// of the same owner. It affects peers only, never an ancestor's ceiling.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Combination {
    StrictestWithinArea,
    GovernedAlternative { switch: Name },
    OrderedNeverMerged,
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
    /// The mark the key starts with. Left out of the bytes when normal, so a declaration written before the mark keeps
    /// its bytes and its pin.
    #[serde(default, skip_serializing_if = "SetBy::is_normal")]
    pub set_by: SetBy,
    /// Where the key's absent value (`Value::Absent`) stands in its order; `None`, the key has none. Added last and left
    /// out of the bytes when none, so a declaration written before it keeps its bytes and its pin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub absent: Option<AbsentEnd>,
    /// The name of the [`SuppliedRule`] the key's owning notion supplies: the order of a key that is
    /// [`CompareRule::OrderedNeverMerged`], and the check every change of the key must pass. `None`: the key has
    /// neither. A key that names a rule the table of keys was not handed is refused when the table is put together.
    /// Added last and left out of the bytes when none, so a declaration written before it keeps its bytes and its pin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supplied_rule: Option<Name>,
    /// The declared kinds of row, of the key's own pack, at whose rows the key takes a value ([`PlaceKind::Row`],
    /// [`PlaceKind::PersonAtRow`]); a value at a row of any other kind is refused. Added last and left out of the
    /// bytes when empty, so a declaration written before it keeps its bytes and its pin.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub row_kinds: Vec<Name>,
    /// Each value of the key's map is one name: a text that is not blank. A list, a map or a blank under an entry is
    /// refused, and a stored value that holds one is unreadable. Added last and left out of the bytes when it is not
    /// said, so a declaration written before it keeps its bytes and its pin.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub map_holds_names: bool,
    /// Omission keeps the original read subject and the exact bytes of older declarations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<SubjectRole>,
    /// Omitted: meet bounded peers, leave unordered disagreements in conflict.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub combination: Option<Combination>,
    /// Its pack keeps the choice no longer as a Setting but as a field of a preset it ships
    /// (`core_pack_api::Declaration::retired_keys`): the name is a route to that field for the callers that still use
    /// it. The table of keys sets it, from the list the key was declared in; it is no part of a declaration's bytes.
    #[serde(skip)]
    pub retired: bool,
}

/// The end of a key's order where its absent value stands (card T30; old
/// `crates/oneiron-setting-contract/src/order.rs`, `AbsentEnd`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AbsentEnd {
    /// The absent value is looser than every value ("no cap": any cap is stricter).
    Loosest,
    /// The absent value is stricter than every value ("nothing allowed").
    Strictest,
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
            set_by: SetBy::Normal,
            absent: None,
            supplied_rule: None,
            row_kinds: Vec::new(),
            map_holds_names: false,
            subject: None,
            combination: None,
            retired: false,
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

    /// The key starts risky: changed only by the Owner or under a Grant of the Owner's that names it.
    pub fn risky(mut self) -> KeyDecl {
        self.set_by = SetBy::Risky;
        self
    }

    /// The key has an absent value at `end` of its order; `of` is the type of its other values (the default may be the
    /// absent value itself).
    pub fn absent(mut self, end: AbsentEnd, of: ValueType) -> KeyDecl {
        self.absent = Some(end);
        self.value_type = of;
        self
    }

    /// The key's owning notion supplies the rule of this name ([`SuppliedRule`]): its check, and its order when the
    /// key's rule is [`CompareRule::OrderedNeverMerged`].
    pub fn supplied_rule(mut self, name: Name) -> KeyDecl {
        self.supplied_rule = Some(name);
        self
    }

    /// The declared kinds of row at whose rows the key takes a value (need G80). The places still say whether the row
    /// holds one value ([`PlaceKind::Row`]), one per person ([`PlaceKind::PersonAtRow`]) or both.
    pub fn rows_of(mut self, kinds: &[Name]) -> KeyDecl {
        self.row_kinds = kinds.to_vec();
        self
    }

    /// Each value of the key's map is one name, and no list, map or blank stands under one.
    pub fn map_holds_names(mut self) -> KeyDecl {
        self.map_holds_names = true;
        self
    }

    pub fn subject(mut self, subject: SubjectRole) -> KeyDecl {
        self.subject = Some(subject);
        self
    }

    pub fn combination(mut self, rule: Combination) -> KeyDecl {
        self.combination = Some(rule);
        self
    }

    pub fn admits(&self, kind: PlaceKind) -> bool {
        self.places.contains(&kind)
    }

    /// True when the values along a chain of places meet at the strictest. A retired key's never do: its values are
    /// edits of a preset, and the narrowest edit is the field.
    pub fn values_meet(&self) -> bool {
        self.rule.has_meet() && !self.retired
    }
}

/// The last part of the name of a pack's import Setting: the pack declares it as `<pack>.import.settles`
/// ([`import_settles_key`]).
pub const IMPORT_SETTLES: &str = "import.settles";

/// A pack's import Setting (the design, chapter on sources, "The laws": "Imported claims are proposed by default ...; a
/// Setting of the import lets them land settled"; the Owner's ruling of 2 Dec 2026: a connected calendar syncs with no
/// OK per event). One value per connected account, a row of the pack's `account_kinds`: `true` is the standing admission
/// the Owner gives when he connects that account, after which a claim labelled imported that names the account among
/// its sources, and on which nothing critical hangs, is approved at birth (`core_memory::approval_at_birth_admitted`).
/// Default `false`, proposed as the design has it; risky: set only by the Owner or under a Grant of his that names it.
/// It can NOT settle a critical claim, a claim of another label, a claim that disagrees with a person's word, nor a
/// claim of an account whose row no longer stands. A value at a row stays on the machine it was set on
/// (`Sync::Install`, as the install check asks of every key at a row). The key has no order: the value set at the
/// account's row decides there (with an order the default `false` would be met at every row and nothing could admit).
pub fn import_settles_key(name: Name, account_kinds: &[Name]) -> KeyDecl {
    KeyDecl::new(name, Value::Bool(false), Value::Bool(false), CompareRule::NotComparable).at(&[PlaceKind::Row]).rows_of(account_kinds).sync(Sync::Install).risky()
}

/// True when `decl` is declared exactly as [`import_settles_key`] declares a key of its name and rows: a key whose
/// value admits an import. It reads the declaration only; whose key it is, is the register's to say.
pub fn is_import_settles_key(decl: &KeyDecl) -> bool {
    *decl == import_settles_key(decl.name.clone(), &decl.row_kinds)
}

/// What a rule across keys asks of their values in force (card T30). Each key is set, read and folded alone, so two
/// acts that each were valid can break such a rule together; Setting reads a broken combination as the strictest
/// (`core-setting`, `values_under_rules`), and the rule's repair stays there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AcrossKeys {
    /// Of these keys (each a `Bool` whose `true` turns a thing on), at most one is on.
    AtMostOneOn(Vec<Name>),
    /// The first key's value is no wider than the second's, by the first key's rule.
    NoWiderThan { key: Name, than: Name },
}

impl AcrossKeys {
    /// The keys the rule reads.
    pub fn keys(&self) -> Vec<Name> {
        match self {
            AcrossKeys::AtMostOneOn(ks) => ks.clone(),
            AcrossKeys::NoWiderThan { key, than } => vec![key.clone(), than.clone()],
        }
    }
}

/// A rule across keys, by its name, as a pack or the core declares it beside its keys.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleAcrossKeys {
    pub name: Name,
    pub rule: AcrossKeys,
}

/// Where a value of a key sits (DESIGN.md 3.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SettingPlace {
    Vault,
    Project(Id),
    Person(Id),
    Machine(Id),
    /// One item of a family of keys: a line, a machine's device (cards T28, T30). Its row sits at the level of the whole
    /// vault and meets the vault's row as a machine's does.
    Item(Id),
    /// One row of a declared kind of the key's own pack (need G80: an account, a room), named by the id Setting's
    /// `row_place` gives it. Its value is read only while the row stands. Added last, so the bytes of every older place stay.
    Row(Id),
    /// One person's own value at one such row. Added last.
    PersonAtRow { row: Id, person: Id },
    /// One trust circle, stored at vault level. Added last, as in [`PlaceKind`].
    Circle(Id),
}

impl SettingPlace {
    pub fn kind(&self) -> PlaceKind {
        match self {
            SettingPlace::Vault => PlaceKind::Vault,
            SettingPlace::Project(_) => PlaceKind::Project,
            SettingPlace::Person(_) => PlaceKind::Person,
            SettingPlace::Machine(_) => PlaceKind::Machine,
            SettingPlace::Item(_) => PlaceKind::Item,
            SettingPlace::Row(_) => PlaceKind::Row,
            SettingPlace::PersonAtRow { .. } => PlaceKind::PersonAtRow,
            SettingPlace::Circle(_) => PlaceKind::Circle,
        }
    }
    // CHOICE[T5]: the vault's row, a person's, a machine's, an item's and a value at a pack's row sit at `Location::Vault`, the one vault-level place; a project's inside a world.
    /// Where the row sits: a project's row inside a world, every other row at the level of the whole vault.
    pub fn location(&self, world: Id) -> Location {
        match self {
            SettingPlace::Project(p) => Location::At(Place { project: Axis::One(*p), ..Place::whole_world(world) }),
            _ => Location::Vault,
        }
    }
    /// The id of the place at a row (Setting's `row_place_id`) the value sits at; `None` for every other place.
    pub fn row(&self) -> Option<Id> {
        match self {
            SettingPlace::Row(row) | SettingPlace::PersonAtRow { row, .. } => Some(*row),
            _ => None,
        }
    }
}

/// The standing of a signed slot (step 3, 1.7; ARCH-0086 1.6 "Fold states").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SlotStanding {
    /// No act on the slot yet (not a state of step 3's table: the start of every slot).
    Empty,
    /// Every head counts in full and every value is here.
    Settled,
    /// A head waits for a proof, a yes or a holder's tap; it changes nothing meanwhile.
    Pending,
    /// The log proves a head and this machine's own counting keeps it back: a safe move here.
    Held,
    /// Two acts that did not see each other, on a key with no order, give different values.
    Conflict,
    /// Not a standing of its own in step 3: a value that does not decode or does not fit its key.
    Unreadable,
}

impl SlotStanding {
    /// The worse of two standings, for a read that several rows take part in: a row in conflict or that cannot be read
    /// is never hidden by a healthy one (SG-2).
    pub fn worse(self, other: SlotStanding) -> SlotStanding {
        let rank = |s: SlotStanding| s as u8;
        if rank(other) > rank(self) { other } else { self }
    }
}

/// What decided the value in force, so that a receipt can say "the default decided".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    Row(SettingPlace),
    Default,
    /// A row on the chain could not be read (`None`: the accepted default could not be read).
    Unreadable(Option<SettingPlace>),
    /// The accepted default is gone.
    DefaultLost,
    /// Two rows at the same distance on a key with no order disagree.
    Conflict,
    /// A rule across keys is broken, and this key reads the rule's repair (Setting's `values_under_rules`).
    BrokenRule,
    /// A circle contributed but the reader may not inspect its identity.
    HiddenCircle,
    /// An explicit Pin override at this place decided (ARCH-0086 `#the-read`).
    Pin(SettingPlace),
}

/// Whether `setting.set` / `setting.clear` writes an ordinary value row or an explicit Pin
/// override (ARCH-0086 `#the-read` / `#the-rule`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WriteMode {
    #[default]
    Value,
    Pin,
}

/// The input of `setting.set`: a value of a key at a place. A body sends it as the arguments of an input frame
/// (`core_pack_api::ActInput::args`, encoded with `postcard`), also for a key ANOTHER pack declared.
/// It can NOT set what the caller could not set by hand: the Gate asks the power `setting.set` of everyone the
/// call travels under, Setting's own rule judges a risky key (the Owner, or a Grant of the Owner's that names
/// the key) and the slot must be one of the place the act was made at. It can NOT name a row of a pack's kind
/// by its key (that is `setting.set_at_row`), and the verb's answer (how Setting classified the change) is not
/// named here: a body reads that the call is done, held or refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotValue {
    pub key: Name,
    pub place: SettingPlace,
    pub value: Value,
}

/// One slot of a Setting: a key at a place. Input of `setting.clear` and `setting.read_slot`.
impl SlotValue {
    /// Pair this value write with an explicit [`WriteMode`] (wire-encoded identically to
    /// `(SlotValue, WriteMode)`).
    pub fn with_mode(self, mode: WriteMode) -> SlotValueWithMode {
        SlotValueWithMode { slot: self, mode }
    }

    /// Construct a [`WriteMode::Pin`] value write.
    pub fn pin(key: Name, place: SettingPlace, value: Value) -> SlotValueWithMode {
        SlotValue { key, place, value }.with_mode(WriteMode::Pin)
    }
}

/// Typed `setting.set` request carrying an explicit [`WriteMode`], wire-identical in postcard
/// to `(SlotValue, WriteMode)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotValueWithMode {
    pub slot: SlotValue,
    pub mode: WriteMode,
}

/// One slot of a Setting: a key at a place. Input of `setting.clear` and `setting.read_slot`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slot {
    pub key: Name,
    pub place: SettingPlace,
}

impl Slot {
    /// Pair this clear request with an explicit [`WriteMode`] (wire-encoded identically to
    /// `(Slot, WriteMode)`).
    pub fn with_mode(self, mode: WriteMode) -> SlotWithMode {
        SlotWithMode { slot: self, mode }
    }

    /// Construct a [`WriteMode::Pin`] clear request.
    pub fn pin(key: Name, place: SettingPlace) -> SlotWithMode {
        Slot { key, place }.with_mode(WriteMode::Pin)
    }
}

/// Typed `setting.clear` request carrying an explicit [`WriteMode`], wire-identical in postcard
/// to `(Slot, WriteMode)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotWithMode {
    pub slot: Slot,
    pub mode: WriteMode,
}

/// The output of `setting.read_slot`: one slot's own value (none when absent and inherited),
/// standing, and signed heads at this moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotRevision {
    pub key: Name,
    pub place: SettingPlace,
    /// The slot's own value at `place`; `None` when no row stands at `place` (it inherits from a
    /// wider place or the accepted default).
    pub value: Option<Value>,
    pub standing: SlotStanding,
    /// The signed heads of this slot (sorted, each once). Empty when no signed act has written this
    /// slot yet, or for a `sync: install` key.
    pub heads: Vec<Id>,
}

/// The Setting key that binds model roles to ordered offer lists (`pack-model-routing`).
pub const KEY_MODEL_ROLES: Name = Name::new("model.roles");

/// The core verb that reads one slot's own value, standing, and signed heads.
pub const VERB_READ_SLOT: Name = Name::new("setting.read_slot");

/// The ONE seat operation exposed to a body: replace or restore one role's offer list in
/// `model.roles` at a place against its observed slot heads.
pub const VERB_SEAT_SLOT: Name = Name::new("setting.seat_slot");

/// The exact previous state of one role's entry in `model.roles` at a place, so an undo restores
/// it losslessly — including absence when the slot was inherited.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeatSlotPrevious {
    /// The slot had no row of its own at `place` (inherited from a wider place or default).
    /// Restoring removes this role and clears the slot (`Written::Clear`) when no other
    /// roles remain.
    SlotAbsent,
    /// The slot held an explicit `Value::Map` row at `place`, without an entry for this role.
    /// Restoring removes this role from the map and keeps the explicit slot row.
    RoleAbsent,
    /// The slot held this exact offer list for this role (`Value::List` of offer entries).
    Offers(Vec<Value>),
}

/// What `setting.seat_slot` does to one role's entry in `model.roles` at a place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeatSlotChange {
    /// Replace `role`'s offer list with these offer names (`Value::List` of `Value::Text`).
    Replace(Vec<String>),
    /// Restore `role` to its exact previous slot state.
    Restore(SeatSlotPrevious),
}

/// Input of `setting.seat_slot`: binds place, `model.roles` (implicit and fixed), role, observed
/// slot heads, and replacement or restoration to the signer's act.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatSlotWrite {
    pub place: SettingPlace,
    pub role: String,
    /// Observed signed heads of `(model.roles, place)` this change replaces.
    pub seen: Vec<Id>,
    pub change: SeatSlotChange,
}

/// Output of `setting.seat_slot`: the slot changed, the exact previous state of `role` for undo,
/// the new slot heads after this change, and whether it landed as a signed act.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatSlotDone {
    pub place: SettingPlace,
    pub role: String,
    pub previous: SeatSlotPrevious,
    pub heads: Vec<Id>,
    pub signed: bool,
}

/// The output of `setting.read`, whose input is the key alone (a `Name`), and each entry of `setting.list`: the value
/// in force, with what decided it, the standing of the deciding row and the key's mark (risky or normal).
/// It can NOT be read at a place the caller picks: the read walks from the place of the act, for the person the act
/// is for, on this machine. It tells nothing of who set the value (`core_pack_api::CoreCalls::setting_origin` names
/// the signed acts for the calling pack's own key), and a value at a pack's row is not on this walk
/// (`core_pack_api::CoreCalls::setting_at_row` reads the calling pack's own).
/// The answer is written positionally (postcard, as every core verb's output): read with [`ValueInForce`]'s own
/// reader, an answer written before the mark ends after `standing` and reads with no mark.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ValueInForce {
    pub key: Name,
    pub value: Value,
    pub source: Source,
    pub standing: SlotStanding,
    /// The key's mark in force, as a change of the key is judged now (need OPS-MARK-READ of the fan-out). `None`
    /// only in an answer written before this field: those bytes still read, and are written again the same.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<SetBy>,
}

impl<'de> Deserialize<'de> for ValueInForce {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Positional;
        impl<'de> serde::de::Visitor<'de> for Positional {
            type Value = ValueInForce;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a value in force: key, value, source, standing, and the mark when it was written")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<ValueInForce, A::Error> {
                let missing = |at: usize| serde::de::Error::invalid_length(at, &"four fields at least");
                let (key, value) = (seq.next_element()?.ok_or_else(|| missing(0))?, seq.next_element()?.ok_or_else(|| missing(1))?);
                let (source, standing) = (seq.next_element()?.ok_or_else(|| missing(2))?, seq.next_element()?.ok_or_else(|| missing(3))?);
                // An answer written before the mark ends here: a positional reader reaches the end of its bytes.
                let mark = seq.next_element::<Option<SetBy>>().ok().flatten().flatten();
                Ok(ValueInForce { key, value, source, standing, mark })
            }
        }
        deserializer.deserialize_struct("ValueInForce", &["key", "value", "source", "standing", "mark"], Positional)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_rows::form::{decode, encode};

    /// The door: the mark travels in a declaration's stored form, and a normal key's bytes are the bytes written
    /// before the mark existed (no `set_by` in them), so every older pin still opens them.
    #[test]
    fn the_mark_is_in_the_bytes_only_when_risky_and_reads_back() {
        let normal = KeyDecl::new(Name::new("mail.fetch.every_ms"), Value::Int(300_000), Value::Int(3_600_000), CompareRule::LargerIsStricter);
        let bytes = encode(&normal).unwrap();
        assert!(!bytes.windows(6).any(|w| w == b"set_by"), "a normal key's bytes do not name the mark");
        assert_eq!(decode::<KeyDecl>(&bytes).unwrap(), normal);
        let risky = normal.clone().risky();
        let bytes = encode(&risky).unwrap();
        assert!(bytes.windows(6).any(|w| w == b"set_by"));
        assert_eq!(decode::<KeyDecl>(&bytes).unwrap().set_by, SetBy::Risky);
    }

    /// The door: a family key's place (one value per item) travels in a declaration's stored form, and a key declared at
    /// the four older places keeps the bytes it had before the item existed.
    #[test]
    fn a_family_key_declares_one_value_per_item_and_older_places_keep_their_bytes() {
        let cap = KeyDecl::new(Name::new("line.cap_per_day"), Value::Int(10), Value::Int(0), CompareRule::SmallerIsStricter);
        let older = cap.clone().at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person, PlaceKind::Machine]);
        let bytes = encode(&older).unwrap();
        assert!(!bytes.windows(4).any(|w| w == b"Item"), "a key at the older places does not name the item");
        assert_eq!(decode::<KeyDecl>(&bytes).unwrap(), older);
        let family = cap.at(&[PlaceKind::Vault, PlaceKind::Item]);
        let bytes = encode(&family).unwrap();
        assert!(bytes.windows(4).any(|w| w == b"Item"));
        assert_eq!(decode::<KeyDecl>(&bytes).unwrap(), family);
        assert!(family.admits(PlaceKind::Item) && !family.admits(PlaceKind::Machine));
    }

    /// The door (card T30): a key's absent value and its end travel in a declaration's stored form, and a key with no
    /// absent value keeps the bytes it had before the field existed.
    #[test]
    fn a_keys_absent_value_travels_in_its_stored_form_and_older_keys_keep_their_bytes() {
        let cap = KeyDecl::new(Name::new("line.cap_per_day"), Value::Int(10), Value::Int(0), CompareRule::SmallerIsStricter);
        let bytes = encode(&cap).unwrap();
        assert!(!bytes.windows(6).any(|w| w == b"absent"), "a key with no absent value does not name it");
        assert_eq!(decode::<KeyDecl>(&bytes).unwrap(), cap);
        let no_cap = KeyDecl::new(cap.name.clone(), Value::Absent, Value::Int(0), cap.rule).absent(AbsentEnd::Loosest, ValueType::Int);
        let back = decode::<KeyDecl>(&encode(&no_cap).unwrap()).unwrap();
        assert_eq!((back.absent, back.value_type, &back.default), (Some(AbsentEnd::Loosest), ValueType::Int, &Value::Absent));
        assert_eq!(back, no_cap);
    }

    /// The door (the encryption switch's seams 1 and 2): the name of a supplied rule and the order with no merge
    /// travel in a declaration's stored form, and a key that names no rule keeps the bytes it had before the field.
    #[test]
    fn a_supplied_rules_name_travels_in_the_stored_form_and_older_keys_keep_their_bytes() {
        let plain = KeyDecl::new(Name::new("test.policy"), Value::Int(1), Value::Int(9), CompareRule::NotComparable);
        let bytes = encode(&plain).unwrap();
        assert!(!bytes.windows(13).any(|w| w == b"supplied_rule"), "a key with no supplied rule does not name the field");
        assert_eq!(decode::<KeyDecl>(&bytes).unwrap(), plain);
        let ordered = KeyDecl::new(plain.name.clone(), Value::Int(1), Value::Int(9), CompareRule::OrderedNeverMerged)
            .supplied_rule(Name::new("test.policy_rule"));
        let back = decode::<KeyDecl>(&encode(&ordered).unwrap()).unwrap();
        assert_eq!((back.rule, back.supplied_rule.clone()), (CompareRule::OrderedNeverMerged, Some(Name::new("test.policy_rule"))));
        assert_eq!(back, ordered);
        assert!(!CompareRule::OrderedNeverMerged.has_meet() && CompareRule::OrderedNeverMerged.takes().is_none());
    }

    /// The door (need G80): a key's places at a row and the kinds of row it names travel in a declaration's stored
    /// form, and a key that names no kind of row keeps the bytes it had before the field existed.
    #[test]
    fn a_keys_kinds_of_row_travel_in_the_stored_form_and_older_keys_keep_their_bytes() {
        let keep = KeyDecl::new(Name::new("mail.copy.keep"), Value::Int(30), Value::Int(0), CompareRule::NotComparable);
        let bytes = encode(&keep).unwrap();
        assert!(!bytes.windows(9).any(|w| w == b"row_kinds"), "a key at no row does not name the field");
        assert_eq!(decode::<KeyDecl>(&bytes).unwrap(), keep);
        let per_account = keep.at(&[PlaceKind::Vault, PlaceKind::Row, PlaceKind::PersonAtRow]).rows_of(&[Name::new("mail.account")]);
        let back = decode::<KeyDecl>(&encode(&per_account).unwrap()).unwrap();
        assert_eq!(back, per_account);
        assert!(back.admits(PlaceKind::Row) && back.admits(PlaceKind::PersonAtRow) && back.row_kinds == [Name::new("mail.account")]);
    }

    /// The door: a key's word that its map holds names travels in a declaration's stored form, and a key that does not
    /// say it keeps the bytes it had before the item existed.
    #[test]
    fn a_key_whose_map_holds_names_says_so_in_its_stored_form_and_older_keys_keep_their_bytes() {
        let (name, empty) = (Name::new("sundial.keeper"), || Value::Map(Default::default()));
        let plain = KeyDecl::new(name, empty(), empty(), CompareRule::NotComparable);
        let bytes = encode(&plain).unwrap();
        let says = bytes.windows(15).any(|w| w == b"map_holds_names");
        assert!(!says, "a key that does not say it is stored as before the item");
        assert_eq!(decode::<KeyDecl>(&bytes).unwrap(), plain);
        let names = plain.map_holds_names();
        assert_eq!(decode::<KeyDecl>(&encode(&names).unwrap()).unwrap(), names);
    }

    /// The door: a rule across keys has a stored form of its own; it reads back as written and names its keys. No
    /// older form changes: the rule is a new type beside `KeyDecl`, not a field of it.
    #[test]
    fn a_rule_across_keys_reads_back_from_its_stored_form() {
        let (a, b) = (Name::new("calendar.source.a"), Name::new("calendar.source.b"));
        let rules = [
            RuleAcrossKeys { name: Name::new("calendar.one_source"), rule: AcrossKeys::AtMostOneOn(vec![a.clone(), b.clone()]) },
            RuleAcrossKeys { name: Name::new("line.within_vault"), rule: AcrossKeys::NoWiderThan { key: a.clone(), than: b.clone() } },
        ];
        for rule in rules {
            assert_eq!(decode::<RuleAcrossKeys>(&encode(&rule).unwrap()).unwrap(), rule);
            assert_eq!(rule.rule.keys(), vec![a.clone(), b.clone()]);
        }
    }

    /// The door: a value is read from bytes a signed act or another machine's row carries. The promise: bytes that
    /// nest past the limit do not read, whatever holds the value, and a read that was refused leaves the next one whole.
    #[test]
    fn a_value_nested_past_the_limit_does_not_read_and_the_next_value_does() {
        let nested = |levels: usize| (1..levels).fold(Value::Bool(true), |inner, _| Value::List(vec![inner]));
        let key = |default: Value| KeyDecl::new(Name::new("test.nested"), default, Value::List(vec![]), CompareRule::NotComparable);
        let (at_the_limit, past_it) = (nested(VALUE_DEPTH_LIMIT), nested(VALUE_DEPTH_LIMIT + 1));
        for _ in 0..2 {
            assert!(decode::<Value>(&encode(&past_it).unwrap()).is_err());
            assert!(decode::<KeyDecl>(&encode(&key(past_it.clone())).unwrap()).is_err());
            assert_eq!(decode::<Value>(&encode(&at_the_limit).unwrap()).unwrap(), at_the_limit);
            assert_eq!(decode::<KeyDecl>(&encode(&key(at_the_limit.clone())).unwrap()).unwrap().default, at_the_limit);
        }
    }

    #[test]
    fn seat_slot_forms_round_trip() {
        let head = Id::of(core_base::fingerprint::Purpose::new("test.seat_head"), &[b"h1"]);
        let slot = Slot { key: KEY_MODEL_ROLES, place: SettingPlace::Vault };
        assert_eq!(decode::<Slot>(&encode(&slot).unwrap()).unwrap(), slot);
        let rev = SlotRevision {
            key: KEY_MODEL_ROLES,
            place: SettingPlace::Vault,
            value: None,
            standing: SlotStanding::Empty,
            heads: vec![head],
        };
        assert_eq!(decode::<SlotRevision>(&encode(&rev).unwrap()).unwrap(), rev);
        let write = SeatSlotWrite {
            place: SettingPlace::Project(head),
            role: "chat".into(),
            seen: vec![head],
            change: SeatSlotChange::Restore(SeatSlotPrevious::SlotAbsent),
        };
        assert_eq!(decode::<SeatSlotWrite>(&encode(&write).unwrap()).unwrap(), write);
        let done = SeatSlotDone {
            place: SettingPlace::Project(head),
            role: "chat".into(),
            previous: SeatSlotPrevious::Offers(vec![Value::Text("offer-a".into())]),
            heads: vec![head],
            signed: true,
        };
        assert_eq!(decode::<SeatSlotDone>(&encode(&done).unwrap()).unwrap(), done);
    }

    #[test]
    fn write_mode_wrappers_and_source_pin_round_trip() {
        let place = SettingPlace::Project(Id::of(
            core_base::fingerprint::Purpose::new("test.pin_wire"),
            &[b"p1"],
        ));
        let sv = SlotValue {
            key: Name::new("board.budget.total"),
            place,
            value: Value::Int(5_000),
        };
        let wrapped_set = sv.clone().with_mode(WriteMode::Pin);
        assert_eq!(
            SlotValue::pin(sv.key.clone(), sv.place, sv.value.clone()),
            wrapped_set
        );
        assert_eq!(
            decode::<SlotValueWithMode>(&encode(&wrapped_set).unwrap()).unwrap(),
            wrapped_set
        );
        let slot = Slot {
            key: sv.key.clone(),
            place,
        };
        let wrapped_clear = slot.clone().with_mode(WriteMode::Pin);
        assert_eq!(Slot::pin(slot.key.clone(), slot.place), wrapped_clear);
        assert_eq!(
            decode::<SlotWithMode>(&encode(&wrapped_clear).unwrap()).unwrap(),
            wrapped_clear
        );
        assert_eq!(WriteMode::default(), WriteMode::Value);
        assert_eq!(decode::<WriteMode>(&encode(&WriteMode::Pin).unwrap()).unwrap(), WriteMode::Pin);

        let pin_src = Source::Pin(place);
        assert_eq!(decode::<Source>(&encode(&pin_src).unwrap()).unwrap(), pin_src);
    }
}

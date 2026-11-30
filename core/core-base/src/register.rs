//! Notion 2: **Register** (DESIGN.md 3.17; step 2, 5.1 row 2; step 3, 1.18: no table).
//!
//! The one decision it hides: how a name is declared once and kept stable on disk and on the wire.
//!
//! Four rules of form (DESIGN.md 3.17): declared once, one door, the engine stamps, a duplicate is
//! refused. What this crate gives every other notion:
//!
//! - [`Name`]: a fixed name (a verb, a kind of row, a setting key, a word a receipt can end in).
//!   Its spelling is its stored form; a stored name keeps its spelling and its meaning.
//! - [`Register`]: one closed list of declarations of one sort. A name declared twice is refused
//!   when the list is put together ([`RegisterBuilder::declare`]), naming both owners.
//! - [`Refusal`]: a refusal that ends in a declared word.
//! - [`Life`]: the form of a table of states and moves (step 3). Every notion that has a life
//!   writes its table in this form, and every change of state in its code passes [`Life::go`].
//! - [`Words`]: a closed list of words that is a plain enum (`#[derive(Words)]`): the name table,
//!   the reverse table and the list of all rows follow from the one declaration.
//!
//! The list of what a vault has installed is NOT a Register: it grows while the engine runs and is
//! the Pack's catalogue (DESIGN.md 3.17, "Where closed is drawn").

mod words;

pub use words::Words;

use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;

// ---------------------------------------------------------------------------------------------
// Name
// ---------------------------------------------------------------------------------------------

/// A fixed name. Segments of `a-z`, `0-9`, `_`, `-`, joined by `.`; 1 to 96 bytes; no empty segment.
///
/// Declared as a constant by its owner: `const PUT: Name = Name::new("memory.record.put");`
/// (an invalid spelling fails the build). Read back from stored bytes with [`Name::parse`].
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Name(Cow<'static, str>);

/// Why a text is not a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotAName(pub String);

impl fmt::Display for NotAName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not a name: {:?}", self.0)
    }
}
impl std::error::Error for NotAName {}

const fn name_is_valid(b: &[u8]) -> bool {
    if b.is_empty() || b.len() > 96 {
        return false;
    }
    let mut i = 0;
    let mut segment_len = 0usize;
    while i < b.len() {
        let c = b[i];
        if c == b'.' {
            if segment_len == 0 {
                return false;
            }
            segment_len = 0;
        } else if c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-' {
            segment_len += 1;
        } else {
            return false;
        }
        i += 1;
    }
    segment_len > 0
}

impl Name {
    /// Declares a name. In a `const`, an invalid spelling fails the build.
    pub const fn new(text: &'static str) -> Name {
        assert!(name_is_valid(text.as_bytes()), "a name is segments of a-z, 0-9, '_', '-' joined by '.'; 1 to 96 bytes");
        Name(Cow::Borrowed(text))
    }

    /// Reads a name that was stored or sent.
    pub fn parse(text: &str) -> Result<Name, NotAName> {
        if name_is_valid(text.as_bytes()) {
            Ok(Name(Cow::Owned(text.to_string())))
        } else {
            Err(NotAName(text.to_string()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The first segment: by convention the owner's prefix (`mail` in `mail.message.send`).
    pub fn first_segment(&self) -> &str {
        self.0.split('.').next().unwrap_or("")
    }

    /// True when this name is `prefix` or sits under it (`mail.message` is under `mail`).
    pub fn is_under(&self, prefix: &Name) -> bool {
        self.0.as_ref() == prefix.0.as_ref()
            || (self.0.len() > prefix.0.len()
                && self.0.starts_with(prefix.0.as_ref())
                && self.0.as_bytes()[prefix.0.len()] == b'.')
    }
}

impl TryFrom<String> for Name {
    type Error = NotAName;
    fn try_from(s: String) -> Result<Name, NotAName> {
        if name_is_valid(s.as_bytes()) { Ok(Name(Cow::Owned(s))) } else { Err(NotAName(s)) }
    }
}
impl From<Name> for String {
    fn from(n: Name) -> String {
        n.0.into_owned()
    }
}
impl fmt::Debug for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}`", self.0)
    }
}
impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

// ---------------------------------------------------------------------------------------------
// Register
// ---------------------------------------------------------------------------------------------

/// A name that was declared twice in one list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredTwice {
    /// Which list ("verb", "kind", "setting key", ...).
    pub list: &'static str,
    pub name: Name,
    pub first_owner: Name,
    pub second_owner: Name,
}

impl fmt::Display for DeclaredTwice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the {} {} is declared twice: by {} and by {}",
            self.list, self.name, self.first_owner, self.second_owner
        )
    }
}
impl std::error::Error for DeclaredTwice {}

/// One declaration in a closed list: the name, who declared it, and what was declared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declared<T> {
    pub name: Name,
    /// The notion or the pack that declared it.
    pub owner: Name,
    pub what: T,
}

/// A list of declarations that is still being put together.
#[derive(Debug)]
pub struct RegisterBuilder<T> {
    list: &'static str,
    rows: BTreeMap<Name, Declared<T>>,
}

impl<T> RegisterBuilder<T> {
    /// `list` says what is declared here ("verb", "kind", ...); it appears in refusals.
    pub fn new(list: &'static str) -> Self {
        RegisterBuilder { list, rows: BTreeMap::new() }
    }

    /// Declares one name. A name declared twice is refused, whoever declares it second.
    pub fn declare(&mut self, owner: &Name, name: Name, what: T) -> Result<(), DeclaredTwice> {
        if let Some(first) = self.rows.get(&name) {
            return Err(DeclaredTwice {
                list: self.list,
                name,
                first_owner: first.owner.clone(),
                second_owner: owner.clone(),
            });
        }
        self.rows.insert(name.clone(), Declared { name, owner: owner.clone(), what });
        Ok(())
    }

    /// Closes the list. After this nothing is added.
    pub fn close(self) -> Register<T> {
        Register { list: self.list, rows: self.rows }
    }
}

/// A closed list of declarations, read by name. Iteration is sorted by name, the same on every
/// platform (DESIGN.md 4.5).
#[derive(Debug, Clone)]
pub struct Register<T> {
    list: &'static str,
    rows: BTreeMap<Name, Declared<T>>,
}

impl<T> Register<T> {
    /// An empty closed list.
    pub fn empty(list: &'static str) -> Self {
        Register { list, rows: BTreeMap::new() }
    }
    pub fn list(&self) -> &'static str {
        self.list
    }
    pub fn get(&self, name: &Name) -> Option<&T> {
        self.rows.get(name).map(|d| &d.what)
    }
    pub fn declared(&self, name: &Name) -> Option<&Declared<T>> {
        self.rows.get(name)
    }
    pub fn owner_of(&self, name: &Name) -> Option<&Name> {
        self.rows.get(name).map(|d| &d.owner)
    }
    pub fn contains(&self, name: &Name) -> bool {
        self.rows.contains_key(name)
    }
    pub fn len(&self) -> usize {
        self.rows.len()
    }
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
    /// All declarations, sorted by name.
    pub fn iter(&self) -> impl Iterator<Item = &Declared<T>> {
        self.rows.values()
    }
}

// ---------------------------------------------------------------------------------------------
// Refusal
// ---------------------------------------------------------------------------------------------

/// A refusal: a judgement that said no. It ends in a declared word, so a receipt can carry it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refusal {
    /// The declared word this refusal ends in (`grant.missing_power`, `store.stale`, ...).
    pub word: Name,
    /// One plain sentence for a person. Never a secret, never a row's content.
    pub why: String,
}

impl Refusal {
    pub fn new(word: Name, why: impl Into<String>) -> Refusal {
        Refusal { word, why: why.into() }
    }
}
impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "refused ({}): {}", self.word, self.why)
    }
}
impl std::error::Error for Refusal {}

/// The word of a move that is not in a notion's table.
pub const WORD_NO_SUCH_MOVE: Name = Name::new("register.no_such_move");

// ---------------------------------------------------------------------------------------------
// Life: the form of a table of states and moves (step 3)
// ---------------------------------------------------------------------------------------------

/// One invariant of step 3, by id (`ST-1`, `RN-2`, ...), so that code and tests name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Invariant {
    pub id: &'static str,
    /// The invariant in one plain line.
    pub says: &'static str,
}

/// One row of a table: in state `from`, the move `by` may end in state `to`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row<S: 'static, M: 'static> {
    pub from: S,
    pub by: M,
    pub to: S,
    /// Ids of the invariants this move must keep (`"ST-2"`).
    pub keeps: &'static [&'static str],
}

/// A table of states and moves: the life of one kind of row of one notion.
///
/// The table is data, declared as a `static`. Code that changes a state calls [`Life::go`] with
/// the state it found, the move, and the state it is about to write; a change that is not a row of
/// the table is refused. So the table of step 3 is the one place the order is written.
#[derive(Debug, Clone, Copy)]
pub struct Life<S: 'static, M: 'static> {
    /// The notion and the part of step 3 the table is taken from (`"Store, step 3 1.3"`).
    pub of: &'static str,
    pub rows: &'static [Row<S, M>],
}

impl<S, M> Life<S, M>
where
    S: Copy + PartialEq + fmt::Debug + 'static,
    M: Copy + PartialEq + fmt::Debug + 'static,
{
    /// Checks that `from --by--> to` is a row of the table. Gives back `to`.
    pub fn go(&self, from: S, by: M, to: S) -> Result<S, Refusal> {
        if self.rows.iter().any(|r| r.from == from && r.by == by && r.to == to) {
            Ok(to)
        } else {
            Err(Refusal::new(
                WORD_NO_SUCH_MOVE,
                format!("{}: no move {:?} from {:?} to {:?}", self.of, by, from, to),
            ))
        }
    }

    /// The one state the move `by` leads to from `from`. Refused when the table has no such row,
    /// or more than one (then the outcome decides, and the caller uses [`Life::go`]).
    pub fn only(&self, from: S, by: M) -> Result<S, Refusal> {
        let mut found = self.rows.iter().filter(|r| r.from == from && r.by == by);
        match (found.next(), found.next()) {
            (Some(r), None) => Ok(r.to),
            (None, _) => Err(Refusal::new(
                WORD_NO_SUCH_MOVE,
                format!("{}: no move {:?} from {:?}", self.of, by, from),
            )),
            (Some(_), Some(_)) => Err(Refusal::new(
                WORD_NO_SUCH_MOVE,
                format!("{}: the move {:?} from {:?} has several ends; name one", self.of, by, from),
            )),
        }
    }

    /// True when the move may be made from this state at all.
    pub fn allows(&self, from: S, by: M) -> bool {
        self.rows.iter().any(|r| r.from == from && r.by == by)
    }

    /// The states a move may end in.
    pub fn ends(&self, from: S, by: M) -> Vec<S> {
        self.rows.iter().filter(|r| r.from == from && r.by == by).map(|r| r.to).collect()
    }

    /// The moves that may be made from a state, with their ends.
    pub fn from_state(&self, from: S) -> Vec<(M, S)> {
        self.rows.iter().filter(|r| r.from == from).map(|r| (r.by, r.to)).collect()
    }

    /// True when no move leaves this state.
    pub fn is_end(&self, state: S) -> bool {
        !self.rows.iter().any(|r| r.from == state)
    }

    /// Faults of form in the table: a row written twice; an invariant id that `known` does not
    /// hold. Every notion's tests assert that this is empty.
    pub fn faults(&self, known: &[Invariant]) -> Vec<String> {
        let mut out = Vec::new();
        for (i, r) in self.rows.iter().enumerate() {
            if self.rows[..i].iter().any(|q| q.from == r.from && q.by == r.by && q.to == r.to) {
                out.push(format!("{}: the row {:?} --{:?}--> {:?} is written twice", self.of, r.from, r.by, r.to));
            }
            for id in r.keeps {
                if !known.iter().any(|k| k.id == *id) {
                    out.push(format!("{}: the row {:?} --{:?}--> {:?} names the unknown invariant {}", self.of, r.from, r.by, r.to, id));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_checked() {
        assert!(Name::parse("memory.record.put").is_ok());
        assert!(Name::parse("a").is_ok());
        for bad in ["", ".", "a.", ".a", "a..b", "A", "a b", "é"] {
            assert!(Name::parse(bad).is_err(), "{bad:?} must not be a name");
        }
        assert!(Name::parse(&"a".repeat(97)).is_err());
    }

    #[test]
    fn a_name_is_under_its_prefix_only_at_a_dot() {
        let mail = Name::new("mail");
        assert!(Name::new("mail.message").is_under(&mail));
        assert!(Name::new("mail").is_under(&mail));
        assert!(!Name::new("mailbox.message").is_under(&mail));
        assert_eq!(Name::new("mail.message.send").first_segment(), "mail");
    }

    #[test]
    fn a_stored_name_reads_back_and_a_bad_one_does_not() {
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct Holder {
            n: Name,
        }
        // serde round trip through the `String` form.
        let text: String = Name::new("store.stale").into();
        assert_eq!(Name::try_from(text).unwrap(), Name::new("store.stale"));
        assert!(Name::try_from("Not A Name".to_string()).is_err());
        // The same through stored bytes: a name inside a record reads back, a bad one does not.
        let held = Holder { n: Name::new("store.stale") };
        let stored = crate::fingerprint::canonical_bytes(&held).unwrap();
        assert_eq!(rmp_serde::from_slice::<Holder>(&stored).unwrap(), held);
        let bad = crate::fingerprint::canonical_bytes(&BTreeMap::from([("n", "Not A Name")])).unwrap();
        assert!(rmp_serde::from_slice::<Holder>(&bad).is_err());
    }

    #[test]
    fn a_name_declared_twice_is_refused_and_names_both_owners() {
        let core = Name::new("core");
        let mail = Name::new("mail");
        let mut b = RegisterBuilder::new("verb");
        b.declare(&core, Name::new("vault.packs.put"), 1).unwrap();
        b.declare(&mail, Name::new("mail.send"), 2).unwrap();
        let err = b.declare(&mail, Name::new("vault.packs.put"), 3).unwrap_err();
        assert_eq!(err.first_owner, core);
        assert_eq!(err.second_owner, mail);
        let r = b.close();
        assert_eq!(r.len(), 2);
        assert_eq!(r.get(&Name::new("mail.send")), Some(&2));
        assert_eq!(r.owner_of(&Name::new("mail.send")), Some(&mail));
        let names: Vec<_> = r.iter().map(|d| d.name.as_str().to_string()).collect();
        assert_eq!(names, ["mail.send", "vault.packs.put"], "sorted by name");
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum S {
        Closed,
        Open,
    }
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum M {
        Open,
        Close,
        Apply,
    }
    const INV: &[Invariant] = &[Invariant { id: "X-1", says: "one writer" }];
    static LIFE: Life<S, M> = Life {
        of: "test",
        rows: &[
            Row { from: S::Closed, by: M::Open, to: S::Open, keeps: &["X-1"] },
            Row { from: S::Open, by: M::Close, to: S::Closed, keeps: &[] },
            Row { from: S::Open, by: M::Apply, to: S::Open, keeps: &[] },
        ],
    };

    #[test]
    fn a_move_that_is_not_a_row_is_refused() {
        assert_eq!(LIFE.go(S::Closed, M::Open, S::Open).unwrap(), S::Open);
        assert_eq!(LIFE.only(S::Open, M::Close).unwrap(), S::Closed);
        let err = LIFE.go(S::Closed, M::Apply, S::Closed).unwrap_err();
        assert_eq!(err.word, WORD_NO_SUCH_MOVE);
        assert!(LIFE.only(S::Closed, M::Close).is_err());
        assert!(LIFE.allows(S::Open, M::Apply));
        assert!(!LIFE.allows(S::Closed, M::Apply));
        assert!(LIFE.faults(INV).is_empty());
        assert_eq!(LIFE.faults(&[]).len(), 1, "an unknown invariant id is a fault of the table");
    }
}

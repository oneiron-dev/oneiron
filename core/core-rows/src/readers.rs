//! The readers of a row: who may read it beside the Owner (the served floor, decision D1).
//!
//! A row's readers are a CONJUNCTION OF TERMS: a reader must pass every term. A term is NAMED (a set of persons; the
//! empty set admits nobody but the Owner), ROSTER (one room's or thread's id) or LEVEL (a band, `scope::level`: the
//! reader's sight at the row's place must reach it). A term this build does not know is kept as its bytes and admits
//! the Owner alone. The field on a row is `Option<Readers>`: absent means the row is not held; it never collapses with
//! an empty named set.
//!
//! Each term travels as a pair (its number, its bytes), so a later term needs no new format of a row, a unit or an
//! image. The bytes of a value are canonical: terms sorted by (number, bytes), no term twice, at most one named term
//! (several are met into one: their common persons) and at most one level term (several are met into one: the
//! stricter band), the persons of a named term sorted with none twice. A value with no term is not a value: it would
//! admit everyone, and absence never opens. Bytes that are not canonical do not read. A term of a later number may
//! stand more than once (a build that does not know it cannot meet two into one): a later build reads its repeats as
//! a conjunction, never as bytes to refuse.
//!
//! For a content row the band in its body stays a judge beside a level term: a reader passes both, so the stricter
//! of the two holds and neither can widen the other.
//!
//! Nothing here judges a reader: `admits` is the Gate's (a later run). A roster term's judge reads the term's id, the
//! row's own moment (`Stamp::when`) and the roster rows' join and leave moments; a named term's judge reads the ids.

use core_base::fingerprint::Id;
use serde::{Deserialize, Serialize};

/// The number of a named term on the wire.
pub const TERM_NAMED: u32 = 1;
/// The number of a roster term on the wire.
pub const TERM_ROSTER: u32 = 2;
/// The number of a level term on the wire: one byte, the band.
pub const TERM_LEVEL: u32 = 3;

/// One term of a row's readers.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Term {
    /// The persons named, sorted, none twice. Empty: nobody but the Owner.
    Named(Vec<Id>),
    /// One room's or thread's id: a member of its roster passes (now, or at the row's own moment).
    Roster(Id),
    /// A band (`scope::level`): a reader whose sight at the row's place reaches it passes. `level::SEALED`: the Owner alone.
    Level(u8),
    /// A term of a later build: its number and bytes, kept as they came. It admits the Owner alone here.
    Later { number: u32, bytes: Vec<u8> },
}

impl Term {
    fn number(&self) -> u32 {
        match self {
            Term::Named(_) => TERM_NAMED,
            Term::Roster(_) => TERM_ROSTER,
            Term::Level(_) => TERM_LEVEL,
            Term::Later { number, .. } => *number,
        }
    }
    fn bytes(&self) -> Vec<u8> {
        match self {
            Term::Named(ids) => ids.iter().flat_map(|id| id.to_stored()).collect(),
            Term::Roster(id) => id.to_stored().to_vec(),
            Term::Level(band) => vec![*band],
            Term::Later { bytes, .. } => bytes.clone(),
        }
    }
    fn wire(&self) -> TermWire {
        TermWire(self.number(), self.bytes())
    }
    fn of_wire(TermWire(number, bytes): TermWire) -> Result<Term, String> {
        let ids = || -> Result<Vec<Id>, String> {
            if bytes.len() % 33 != 0 {
                return Err("a term's ids are not whole".into());
            }
            bytes.chunks(33).map(|b| Id::from_stored(b).ok_or_else(|| "a term holds a byte run that is no id".to_string())).collect()
        };
        match number {
            TERM_NAMED => {
                let ids = ids()?;
                if !ids.windows(2).all(|w| w[0].to_stored() < w[1].to_stored()) {
                    return Err("a named term's persons are not sorted once each".into());
                }
                Ok(Term::Named(ids))
            }
            TERM_ROSTER => match ids()?.as_slice() {
                [one] => Ok(Term::Roster(*one)),
                _ => Err("a roster term names one id".into()),
            },
            TERM_LEVEL => match bytes.as_slice() {
                [band] => Ok(Term::Level(*band)),
                _ => Err("a level term is one byte".into()),
            },
            _ => Ok(Term::Later { number, bytes }),
        }
    }
}

/// A term as it travels: its number, then its bytes as one binary.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct TermWire(u32, #[serde(with = "crate::form::bytes")] Vec<u8>);

/// The readers of a row: a conjunction of terms, canonical (see the module).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Readers {
    terms: Vec<Term>,
}

impl Readers {
    /// The persons named, and nobody else but the Owner. `named(vec![])` is nobody but the Owner.
    pub fn named(persons: impl IntoIterator<Item = Id>) -> Readers {
        Readers::of_terms(vec![Term::Named(persons.into_iter().collect())])
    }
    /// The members of one room's or thread's roster.
    pub fn roster(of: Id) -> Readers {
        Readers::of_terms(vec![Term::Roster(of)])
    }
    /// The readers that pass both: every term of both, the named sets met into one (their common persons).
    /// Associative, commutative and idempotent.
    pub fn meet(&self, other: &Readers) -> Readers {
        Readers::of_terms(self.terms.iter().chain(&other.terms).cloned().collect())
    }
    /// A band: readers whose sight at the row's place reaches it.
    pub fn level(band: u8) -> Readers {
        Readers::of_terms(vec![Term::Level(band)])
    }
    /// The meet of two fields of rows: an absent field adds no term, so a row made from a held row and an
    /// unheld one is held as the held one is. Absent only when both are.
    pub fn meet_fields(a: Option<&Readers>, b: Option<&Readers>) -> Option<Readers> {
        match (a, b) {
            (Some(a), Some(b)) => Some(a.meet(b)),
            (one, other) => one.or(other).cloned(),
        }
    }
    /// The terms, in their canonical order.
    pub fn terms(&self) -> &[Term] {
        &self.terms
    }
    /// The persons of the named term, when there is one.
    pub fn named_persons(&self) -> Option<&[Id]> {
        self.terms.iter().find_map(|t| match t {
            Term::Named(ids) => Some(ids.as_slice()),
            _ => None,
        })
    }
    /// The band of the level term, when there is one.
    pub fn level_band(&self) -> Option<u8> {
        self.terms.iter().find_map(|t| match t {
            Term::Level(band) => Some(*band),
            _ => None,
        })
    }
    /// The rosters a reader must be on.
    pub fn rosters(&self) -> impl Iterator<Item = Id> + '_ {
        self.terms.iter().filter_map(|t| match t {
            Term::Roster(id) => Some(*id),
            _ => None,
        })
    }
    /// True when nobody but the Owner can pass: an empty named set, the sealed band, or a term this build does not know.
    pub fn owner_alone(&self) -> bool {
        self.terms.iter().any(|t| match t {
            Term::Named(ids) => ids.is_empty(),
            Term::Roster(_) => false,
            Term::Level(band) => *band == crate::scope::level::SEALED,
            Term::Later { .. } => true,
        })
    }
    /// The canonical bytes of these readers (postcard of the terms as they travel), for a version or a digest.
    pub fn to_bytes(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("readers are plain data")
    }

    fn of_terms(terms: Vec<Term>) -> Readers {
        let mut named: Option<Vec<Id>> = None;
        let mut level: Option<u8> = None;
        let mut rest = Vec::new();
        for t in terms {
            match t {
                Term::Named(mut ids) => {
                    ids.sort_by_key(Id::to_stored);
                    ids.dedup();
                    named = Some(match named {
                        None => ids,
                        Some(was) => was.into_iter().filter(|id| ids.contains(id)).collect(),
                    });
                }
                Term::Level(band) => level = Some(level.map_or(band, |was| was.max(band))),
                other => rest.push(other),
            }
        }
        rest.extend(named.map(Term::Named));
        rest.extend(level.map(Term::Level));
        let mut wire: Vec<TermWire> = rest.iter().map(Term::wire).collect();
        wire.sort();
        wire.dedup();
        Readers { terms: wire.into_iter().map(|w| Term::of_wire(w).expect("a term this build made reads back")).collect() }
    }
}

impl Serialize for Readers {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        self.terms.iter().map(Term::wire).collect::<Vec<_>>().serialize(to)
    }
}

impl<'de> Deserialize<'de> for Readers {
    /// Only canonical bytes read: terms sorted once each, at most one named term, at least one term.
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Readers, D::Error> {
        let wire = Vec::<TermWire>::deserialize(from)?;
        let refuse = |why: &str| Err(serde::de::Error::custom(why));
        if wire.is_empty() {
            return refuse("readers with no term would admit everyone");
        }
        if !wire.windows(2).all(|w| w[0] < w[1]) {
            return refuse("the terms are not sorted once each");
        }
        if wire.iter().filter(|w| w.0 == TERM_NAMED).count() > 1 || wire.iter().filter(|w| w.0 == TERM_LEVEL).count() > 1 {
            return refuse("two named terms, or two level terms, are one met term");
        }
        let terms = wire.into_iter().map(Term::of_wire).collect::<Result<_, _>>().map_err(serde::de::Error::custom)?;
        Ok(Readers { terms })
    }
}

#[cfg(test)]
#[path = "tests_readers.rs"]
mod tests;

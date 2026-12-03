//! The referee's rule: an agent that proves must not weaken what it proves (the design, parts 2.3 and 4.1).
//! The statement list of a candidate is compared with green's, statement by statement, and every difference has a
//! direction. Weakening (held for a person when `verification.person_sees` lists it): a statement removed, its text
//! changed, a rung lowered, a bound lowered, a sample count lowered, an assumption added, a checker's pin moved.
//! Strengthening (never held): a statement added, a rung raised, a bound or a sample count raised, an assumption
//! removed. A text change, a moved pin and a bound that appears or goes away weaken both ways: the statement is no
//! longer the one that was judged. A statement's identity is its file and its whole path inside the file.
//! `// CHOICE[FV-direction]`: this pack judges the statement list (the brief's section 8).

use crate::forms::{ListedEntry, Rung, StatementList};
use crate::tokens;
use std::collections::{BTreeMap, BTreeSet};

/// Ceilings in code on a list read from bytes a candidate's tree produced (they keep the process alive; no policy).
pub const STATEMENTS_AT_MOST: usize = 1 << 20;
pub const TEXT_BYTES_AT_MOST: usize = 4096;
pub const ASSUMPTIONS_AT_MOST: usize = 4096;

/// One difference between two lists, for one statement.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Difference {
    Removed,
    Added,
    TextChanged,
    RungLowered { from: Rung, to: Rung },
    RungRaised { from: Rung, to: Rung },
    BoundLowered,
    BoundRaised,
    /// The statement stated a bound and states none now: held as a bound lowered.
    BoundRemoved,
    /// The statement states a bound where it stated none: held as a bound lowered.
    BoundStated,
    SamplesLowered,
    SamplesRaised,
    AssumptionAdded(String),
    AssumptionRemoved(String),
    PinMoved,
    /// The file was not read in one of the two lists (its identity has no symbol).
    FileNotRead,
    /// A Cargo file differs from green's: changed, added or gone (its identity has no symbol).
    CargoFileChanged,
}

impl Difference {
    /// Whether it weakens what was proved.
    pub fn weakens(&self) -> bool {
        self.token().is_some()
    }
    /// The token of `verification.person_sees` a weakening difference is held under; `None` for a strengthening one.
    pub fn token(&self) -> Option<&'static str> {
        match self {
            Difference::Removed => Some(tokens::STATEMENT_REMOVED),
            Difference::TextChanged => Some(tokens::STATEMENT_TEXT_CHANGED),
            Difference::RungLowered { .. } => Some(tokens::RUNG_LOWERED),
            Difference::BoundLowered | Difference::BoundRemoved | Difference::BoundStated => Some(tokens::BOUND_LOWERED),
            Difference::SamplesLowered => Some(tokens::SAMPLE_COUNT_LOWERED),
            Difference::AssumptionAdded(_) => Some(tokens::ASSUMPTION_ADDED),
            Difference::PinMoved => Some(tokens::CHECKER_PIN_MOVED),
            Difference::FileNotRead => Some(tokens::FILE_NOT_READ),
            Difference::CargoFileChanged => Some(tokens::CARGO_FILE_CHANGED),
            Difference::Added | Difference::RungRaised { .. } | Difference::BoundRaised | Difference::SamplesRaised | Difference::AssumptionRemoved(_) => None,
        }
    }
}

/// A difference and the statement it is about (`file`, `symbol`: a statement's identity).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Found {
    pub file: String,
    pub symbol: String,
    pub difference: Difference,
}

/// Why a statement list does not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListUnreadable {
    NotTheForm,
    TrailingBytes,
    TooManyStatements,
    TooManyAssumptions,
    TextTooLong,
    /// Two entries with one identity (one file, one path inside it): a judge must not pick between them. The
    /// adapter folds two functions of one path in one file (two `cfg` arms) into one statement before it writes.
    StatementTwice { file: String, symbol: String },
}

/// Reads a statement list strictly: the whole bytes, every ceiling, no identity twice.
pub fn read_list(bytes: &[u8]) -> Result<StatementList, ListUnreadable> {
    let (list, rest) = postcard::take_from_bytes::<StatementList>(bytes).map_err(|_| ListUnreadable::NotTheForm)?;
    if !rest.is_empty() {
        return Err(ListUnreadable::TrailingBytes);
    }
    if list.entries.len().max(list.unread_files.len()) > STATEMENTS_AT_MOST {
        return Err(ListUnreadable::TooManyStatements);
    }
    if list.cargo_files.len() > STATEMENTS_AT_MOST {
        return Err(ListUnreadable::TooManyStatements);
    }
    if list.unread_files.iter().chain(list.cargo_files.iter().map(|(p, _)| p)).any(|f| f.len() > TEXT_BYTES_AT_MOST) {
        return Err(ListUnreadable::TextTooLong);
    }
    let mut seen = BTreeSet::new();
    for e in &list.entries {
        if e.assumptions.len() > ASSUMPTIONS_AT_MOST {
            return Err(ListUnreadable::TooManyAssumptions);
        }
        let texts = [&e.statement.file, &e.statement.symbol, &e.checker_pin].into_iter().chain(&e.assumptions);
        if texts.into_iter().any(|t| t.len() > TEXT_BYTES_AT_MOST) {
            return Err(ListUnreadable::TextTooLong);
        }
        if !seen.insert((e.statement.file.as_str(), e.statement.symbol.as_str())) {
            return Err(ListUnreadable::StatementTwice { file: e.statement.file.clone(), symbol: e.statement.symbol.clone() });
        }
    }
    Ok(list)
}

fn by_identity(list: &StatementList) -> BTreeMap<(&str, &str), &ListedEntry> {
    let mut map = BTreeMap::new();
    for e in &list.entries {
        map.entry((e.statement.file.as_str(), e.statement.symbol.as_str())).or_insert(e);
    }
    map
}

/// `None` is a bound the statement does not state: the tool then takes the command's or the package's own, which
/// the list cannot see. So a bound that goes away is never "raised": the tool may prove less, and it is held as
/// lowered; a bound stated where none stood is held the same way (the command's may have been larger).
fn bound_moved(green: Option<u64>, candidate: Option<u64>) -> Option<Difference> {
    match (green, candidate) {
        (Some(g), Some(c)) if c < g => Some(Difference::BoundLowered),
        (Some(g), Some(c)) if c > g => Some(Difference::BoundRaised),
        (Some(_), None) => Some(Difference::BoundRemoved),
        (None, Some(_)) => Some(Difference::BoundStated),
        _ => None,
    }
}

/// `None` is a count that no longer reads: the weaker end, so a count that disappears is held.
fn samples_moved(green: Option<u64>, candidate: Option<u64>) -> Option<Difference> {
    match (green, candidate) {
        (Some(g), Some(c)) if c < g => Some(Difference::SamplesLowered),
        (Some(g), Some(c)) if c > g => Some(Difference::SamplesRaised),
        (Some(_), None) => Some(Difference::SamplesLowered),
        (None, Some(_)) => Some(Difference::SamplesRaised),
        _ => None,
    }
}

fn compare(g: &ListedEntry, c: &ListedEntry, out: &mut Vec<Difference>) {
    if g.statement.text_digest != c.statement.text_digest {
        out.push(Difference::TextChanged);
    }
    match c.rung.cmp(&g.rung) {
        std::cmp::Ordering::Less => out.push(Difference::RungLowered { from: g.rung, to: c.rung }),
        std::cmp::Ordering::Greater => out.push(Difference::RungRaised { from: g.rung, to: c.rung }),
        // A bound, a sample count and the checker's pin are compared on one rung only: a rung raised drops the
        // count, states a bound and is checked by the next rung's tool (whose pin is another tool's, not a moved
        // one), and that is no weakening; a rung lowered is held as such.
        std::cmp::Ordering::Equal => {
            out.extend(bound_moved(g.bound, c.bound));
            out.extend(samples_moved(g.samples, c.samples));
            if g.checker_pin != c.checker_pin {
                out.push(Difference::PinMoved);
            }
        }
    }
    let (ga, ca): (BTreeSet<&String>, BTreeSet<&String>) = (g.assumptions.iter().collect(), c.assumptions.iter().collect());
    out.extend(ca.difference(&ga).map(|a| Difference::AssumptionAdded((*a).clone())));
    out.extend(ga.difference(&ca).map(|a| Difference::AssumptionRemoved((*a).clone())));
}

/// Every difference from green's list to the candidate's, sorted; the order of either list does not matter.
pub fn differences(green: &StatementList, candidate: &StatementList) -> Vec<Found> {
    let (g, c) = (by_identity(green), by_identity(candidate));
    let mut found = Vec::new();
    let ids: BTreeSet<&(&str, &str)> = g.keys().chain(c.keys()).collect();
    for id in ids {
        let mut here = Vec::new();
        match (g.get(id), c.get(id)) {
            (Some(_), None) => here.push(Difference::Removed),
            (None, Some(_)) => here.push(Difference::Added),
            (Some(ge), Some(ce)) => compare(ge, ce, &mut here),
            (None, None) => {}
        }
        found.extend(here.into_iter().map(|difference| Found { file: id.0.to_owned(), symbol: id.1.to_owned(), difference }));
    }
    let unread: BTreeSet<&String> = green.unread_files.iter().chain(&candidate.unread_files).collect();
    found.extend(unread.into_iter().map(|file| Found { file: file.clone(), symbol: String::new(), difference: Difference::FileNotRead }));
    let digests = |list: &StatementList| {
        let mut by_path: BTreeMap<String, Vec<[u8; 32]>> = BTreeMap::new();
        list.cargo_files.iter().for_each(|(path, digest)| by_path.entry(path.clone()).or_default().push(*digest));
        by_path.values_mut().for_each(|d| d.sort());
        by_path
    };
    let (gd, cd) = (digests(green), digests(candidate));
    let paths: BTreeSet<&String> = gd.keys().chain(cd.keys()).collect();
    let changed = paths.into_iter().filter(|p| gd.get(*p) != cd.get(*p));
    found.extend(changed.map(|file| Found { file: file.clone(), symbol: String::new(), difference: Difference::CargoFileChanged }));
    found.sort();
    found
}

/// The reasons a person must see the change: the token of every weakening difference that `person_sees` lists,
/// once each, sorted; then each token of `tokens::HELD_ALWAYS` found, whatever `person_sees` lists, last. A
/// strengthening difference is never held, whatever the list holds.
pub fn held_for_person(found: &[Found], person_sees: &[String]) -> Vec<String> {
    let listed: BTreeSet<&str> = person_sees.iter().map(String::as_str).collect();
    let tokens: BTreeSet<&str> = found.iter().filter_map(|f| f.difference.token()).collect();
    let chosen = tokens.iter().filter(|t| listed.contains(*t) && !tokens::HELD_ALWAYS.contains(*t));
    chosen.chain(tokens::HELD_ALWAYS.iter().filter(|t| tokens.contains(*t))).map(|t| (*t).to_owned()).collect()
}

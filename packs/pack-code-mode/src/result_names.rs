// PORTED FROM crates/oneiron/src/code_run/replay.rs @ fc850abbb26
//! The names a program binds to the results of its run (`r7`, or a name it gave `store`): the program's handle on a
//! kept result across steps and restarts. A name grants nothing by itself: a result is read through the reader's
//! view. The checks are those the old codec held for bindings (`crates/oneiron/src/code_run/codec.rs`, FIX 16:
//! linear in the record, never bindings times results).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The longest result name, in ASCII characters.
pub const MAX_NAME_BYTES: usize = 64;

/// The most names one run binds: a ceiling on a count the program chooses.
pub const MAX_NAMES: usize = 1 << 16;

/// One kept result a name is bound to: its handle, and the occurrence it was bound to (FIX 1393 follow-up). An
/// empty occurrence is a binding made before occurrences were kept: it meets any occurrence with its handle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundResult {
    pub handle: String,
    pub occurrence: String,
}

/// Why a binding is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameFault {
    NotAName,
    TooManyNames,
    DuplicateName,
    NamesNoResultOfThisRun,
}

/// Whether `name` can name a result: `[A-Za-z_][A-Za-z0-9_]{0,63}`, so it reads as an identifier of the program.
pub fn is_result_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|first| first.is_ascii_alphabetic() || first == b'_')
        && name.len() <= MAX_NAME_BYTES
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// A run's bound names. A name bound again replaces its binding in place.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultNames {
    by_name: BTreeMap<String, BoundResult>,
}

impl ResultNames {
    /// Binds `name` to `result`, in place of an earlier binding of the name.
    pub fn bind(&mut self, name: &str, result: BoundResult) -> Result<(), NameFault> {
        if !is_result_name(name) {
            return Err(NameFault::NotAName);
        }
        if !self.by_name.contains_key(name) && self.by_name.len() >= MAX_NAMES {
            return Err(NameFault::TooManyNames);
        }
        self.by_name.insert(name.to_owned(), result);
        Ok(())
    }

    pub fn resolve(&self, name: &str) -> Option<&BoundResult> {
        self.by_name.get(name)
    }

    /// Names read back from stored pairs, checked as one fact: each a name, none twice, each bound to a result
    /// whose handle is among the run's `handles`.
    pub fn read_back(pairs: Vec<(String, BoundResult)>, handles: &BTreeSet<&str>) -> Result<Self, NameFault> {
        if pairs.len() > MAX_NAMES {
            return Err(NameFault::TooManyNames);
        }
        let mut by_name = BTreeMap::new();
        for (name, result) in pairs {
            if !is_result_name(&name) {
                return Err(NameFault::NotAName);
            }
            if !handles.contains(result.handle.as_str()) {
                return Err(NameFault::NamesNoResultOfThisRun);
            }
            if by_name.insert(name, result).is_some() {
                return Err(NameFault::DuplicateName);
            }
        }
        Ok(ResultNames { by_name })
    }
}

/// Whether the result bound to a name is the occurrence `(handle, occurrence)`: two stores of the same bytes are
/// two occurrences under one handle, and a name resolves to its own, never the first with its bytes (FIX 1393).
pub fn bound_to_occurrence(bound: &BoundResult, handle: &str, occurrence: &str) -> bool {
    bound.handle == handle && (bound.occurrence.is_empty() || bound.occurrence == occurrence)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn bound(handle: &str, occurrence: &str) -> BoundResult {
        BoundResult { handle: handle.into(), occurrence: occurrence.into() }
    }

    #[test]
    fn a_name_reads_as_an_identifier_of_at_most_64_bytes() {
        assert!(is_result_name("r7") && is_result_name("_x") && is_result_name(&"a".repeat(64)));
        assert!(!is_result_name("") && !is_result_name("7r") && !is_result_name("a-b") && !is_result_name("é"));
        assert!(!is_result_name(&"a".repeat(65)));
    }

    #[test]
    fn a_name_bound_again_replaces_its_binding() {
        let mut names = ResultNames::default();
        names.bind("r1", bound("h1", "p1")).unwrap();
        names.bind("r1", bound("h2", "p2")).unwrap();
        assert_eq!(names.resolve("r1"), Some(&bound("h2", "p2")));
        assert_eq!(names.bind("1r", bound("h", "p")), Err(NameFault::NotAName));
    }

    #[test]
    fn a_name_resolves_to_its_own_occurrence_fix_1393() {
        let own = bound("h", "run/2");
        assert!(bound_to_occurrence(&own, "h", "run/2"));
        assert!(!bound_to_occurrence(&own, "h", "run/1"));
        assert!(bound_to_occurrence(&bound("h", ""), "h", "run/1"));
        assert!(!bound_to_occurrence(&bound("h", ""), "g", "run/1"));
    }

    #[test]
    fn names_read_back_are_one_fact() {
        let handles: BTreeSet<&str> = ["h1"].into();
        let ok = ResultNames::read_back(vec![("r1".into(), bound("h1", ""))], &handles);
        assert!(ok.is_ok());
        let twice = vec![("r1".into(), bound("h1", "")), ("r1".into(), bound("h1", ""))];
        assert_eq!(ResultNames::read_back(twice, &handles).err(), Some(NameFault::DuplicateName));
        let foreign = vec![("r1".into(), bound("h9", ""))];
        assert_eq!(ResultNames::read_back(foreign, &handles).err(), Some(NameFault::NamesNoResultOfThisRun));
    }

    proptest! {
        #[test]
        fn a_valid_name_is_ascii_and_short(name in "\\PC{0,80}") {
            if is_result_name(&name) {
                prop_assert!(name.is_ascii() && !name.is_empty() && name.len() <= MAX_NAME_BYTES);
            }
        }
    }
}

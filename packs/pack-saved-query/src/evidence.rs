//! The staged decision for one entity, and the fingerprint of its evidence. PORT of old
//! `crates/oneiron/src/saved_query/evaluator.rs` (the order of `evaluate_staged`, `hidden_undecides`), old
//! `S/evidence.rs` (`compute_evidence_hash`: which fields enter the hash) and old `S/value_fingerprint.rs` (one
//! framing of values: here the core's fingerprint over the postcard of sorted pairs).
//!
//! Kept, in this order: scope first (the entity inside the query's place, read by the reader's view; never kept),
//! then the evidence and its fingerprint, then a dependency the reader may not read fails closed BEFORE a kept
//! verdict is used (SQ-I4), then the kept verdict (SQ-I3), then the hard filter, then the matcher, reached only from
//! the filter's "yes", so a failing filter spends no judge.

use crate::filter::{self, Dependencies, Evidence, Filter, Hidden};
use crate::forms::{DecidedBy, Matcher, QueryView};
use crate::purposes;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Place;
use serde::Serialize;

/// The "why" of a verdict (old `SAVED_QUERY_WHY_*`, fixed text).
pub const WHY_DEPENDENCY_UNREADABLE: &str = "a relevant row is not readable under the owner's authority";
pub const WHY_FILTER_NO: &str = "stage-1 filter did not match";
pub const WHY_MATCHED: &str = "stage-1 filter and the hard matcher matched";
pub const WHY_MATCHER_NO: &str = "the hard matcher did not match";

/// A query's definition, read: the filter and the matcher parsed once.
pub struct Definition {
    pub view: QueryView,
    pub filter: Filter,
    pub matcher: Option<Filter>,
    pub deps: Dependencies,
}

impl Definition {
    /// Reads a definition; a filter that does not parse is refused as the put refuses it.
    /// `text_max`: the longest text of a term, in bytes (a put: the Setting; a stored definition: the ceiling).
    pub fn read(view: QueryView, text_max: usize) -> Result<Definition, filter::Refused> {
        let filter = filter::parse(&view.filter, text_max)?;
        let matcher = match &view.matcher {
            Matcher::Hard { expression } => Some(filter::parse(expression, text_max)?),
            _ => None,
        };
        let deps = Dependencies::of(&[Some(&filter), matcher.as_ref()].into_iter().flatten().collect::<Vec<_>>());
        Ok(Definition { view, filter, matcher, deps })
    }
}

/// What stage 2 must do after the filter's "yes".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Decided now: keep it.
    Decided { matched: bool, why: &'static str },
    /// Undecided: a row it reads is hidden, or its matcher cannot be read yet. No verdict used, none written.
    Undecided(&'static str),
    /// The filter said yes and a judge must decide (G9; `// NAMES[typed-judgments]`).
    Judge,
}

/// Stage 1 and stage 2 over the admitted evidence. Called only after scope and the kept verdict.
pub fn decide(definition: &Definition, evidence: &Evidence, hidden: &Hidden) -> Decision {
    match filter::evaluate(&definition.filter, evidence, hidden) {
        None => Decision::Undecided(WHY_DEPENDENCY_UNREADABLE),
        Some(false) => Decision::Decided { matched: false, why: WHY_FILTER_NO },
        Some(true) => match (&definition.view.matcher, &definition.matcher) {
            (_, Some(hard)) => match filter::evaluate(hard, evidence, hidden) {
                None => Decision::Undecided(WHY_DEPENDENCY_UNREADABLE),
                Some(matched) => Decision::Decided { matched, why: if matched { WHY_MATCHED } else { WHY_MATCHER_NO } },
            },
            // Likeness needs the entity's vector, which a pack cannot read yet (CORE-CHANGE-REQUESTS SQ-N3).
            (Matcher::Likeness { .. }, None) => Decision::Undecided("likeness to an example cannot be read yet"),
            (_, None) => Decision::Judge,
        },
    }
}

/// True when a hidden row could change the verdict (old `hidden_undecides`): checked BEFORE a kept verdict is used.
pub fn hidden_undecides(definition: &Definition, evidence: &Evidence, hidden: &Hidden) -> bool {
    !hidden.is_empty() && matches!(decide(definition, evidence, hidden), Decision::Undecided(_) | Decision::Judge)
}

#[derive(Serialize)]
struct Fingerprinted<'a> {
    version: u64,
    owner: Id,
    scope: &'a Place,
    entity: Id,
    entity_place: &'a Place,
    entity_level: u8,
    evidence: (&'a [(String, String)], &'a [(String, String)], &'a [(String, Id)]),
    rows: &'a [DecidedBy],
}

/// The fingerprint a verdict is kept under: the definition's version and owner, the scope as evaluated (the query's
/// place), the entity, its own place and its sensitivity level, only the evidence the definition reads, sorted, and
/// the sorted keys of the claim and edge rows it was read from, each with its level and its place (`rows`). A change
/// of reach that the version cannot see still moves it. A kept verdict is read by the readers its sources had when
/// it was written, so a claim replaced by a claim of the same value, and a row whose level or place moved (a claim
/// stated again from the same origin at another place keeps its key), are new evidence.
pub fn fingerprint(definition: &Definition, scope: &Place, entity: Id, entity_place: &Place, entity_level: u8, evidence: &Evidence, rows: &[DecidedBy]) -> Id {
    let framed = Fingerprinted {
        version: definition.view.version,
        owner: definition.view.owner,
        scope,
        entity,
        entity_place,
        entity_level,
        evidence: (&evidence.claims, &evidence.fields, &evidence.edges),
        rows,
    };
    Id::of(purposes::EVIDENCE, &[&postcard::to_allocvec(&framed).expect("plain data")])
}

/// Cuts a "why" at `max` bytes, on a character boundary: a longer text is cut, not refused.
pub fn cut_why(why: &str, max: usize) -> String {
    let mut end = why.len().min(max);
    while !why.is_char_boundary(end) {
        end -= 1;
    }
    why[..end].to_string()
}

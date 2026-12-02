// PORTED FROM crates/oneiron-store/src/model_decision/questions/records.rs @ fc850abbb26
//! A question's binding: the later fact its answers are labelled by, how long after an answer that fact counts, how
//! the fact's value maps to a label, and the label's weight. A question has no binding unless its author names one
//! (`CHOICE[STANDQ-2]`): no default binding and no default horizon.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The value a binding maps to label a window that closed with no fact ("a reply, a meeting or silence"). A binding
/// without it closes such a window unknown. From `crates/oneiron/src/llm/decision/questions/windows.rs` line 24.
pub const SILENCE_OUTCOME: &str = "silence";

/// The predicate a stage fact carries (`arrival.rs` line 193).
pub const STAGE_PREDICATE: &str = "crm.stage";

/// The predicate an edge's provenance fact carries (`arrival.rs` line 194).
pub const EDGE_PROVENANCE_PREDICATE: &str = "edge.provenance";

/// The most bytes a source's name (a predicate, a relation, a campaign) may hold.
pub const SOURCE_NAME_BYTES_AT_MOST: usize = 256;

/// The most bytes one mapping key may hold.
pub const MAPPING_KEY_BYTES_AT_MOST: usize = 4096;

/// The most entries a mapping may hold. A ceiling that keeps the process alive, set far above any author's mapping:
/// below it the count is no refusal (fix 9915).
pub const MAPPING_ENTRIES_AT_MOST: usize = 16_384;

/// The whole weight of a label, in thousandths (the old weight 1).
pub const WEIGHT_PERMILLE_AT_MOST: u16 = 1_000;

/// A source name may not start with this: a judgment is never the fact that labels another judgment.
const JUDGMENT_PREFIX: &str = "judgment.";

/// Which later fact labels an answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum OutcomeSource {
    /// A claim with this predicate.
    Claim { predicate: String },
    /// The provenance of an edge of this relation: confirmed, disputed or retracted.
    Edge { relation: String },
    /// The stage of a person in this campaign.
    Stage { campaign: String },
    /// An event with this predicate.
    Event { predicate: String },
}

impl OutcomeSource {
    /// The name the author wrote: the predicate, the relation or the campaign.
    pub fn name(&self) -> &str {
        match self {
            Self::Claim { predicate } | Self::Event { predicate } => predicate,
            Self::Edge { relation } => relation,
            Self::Stage { campaign } => campaign,
        }
    }

    /// The predicate a fact must carry to be this source's.
    pub fn fact_predicate(&self) -> &str {
        match self {
            Self::Claim { predicate } | Self::Event { predicate } => predicate,
            Self::Stage { .. } => STAGE_PREDICATE,
            Self::Edge { .. } => EDGE_PROVENANCE_PREDICATE,
        }
    }
}

/// A question's binding to the fact that labels its answers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutcomeBinding {
    pub source: OutcomeSource,
    /// Seconds after the answer; an earlier fact is no outcome, a later one is outside the window.
    pub horizon: u64,
    /// The fact's value, as text, to the label it gives; [`SILENCE_OUTCOME`] for a window that closed with no fact.
    pub mapping: BTreeMap<String, bool>,
    /// The weight of a label, in thousandths: from 0 to 1000 (the old weight from 0 to 1).
    pub weight_permille: u16,
    /// The relation from the answered unit to the fact's subject, when the fact is about another row.
    pub linked_by: Option<String>,
}

/// Why a binding is not a valid one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingRefused {
    /// A horizon of 0, an empty mapping, or a weight over [`WEIGHT_PERMILLE_AT_MOST`].
    Malformed,
    /// A source name that is empty, too long, holds a NUL or names a judgment; or a mapping key over
    /// [`MAPPING_KEY_BYTES_AT_MOST`].
    BadSourceName,
    /// More than [`MAPPING_ENTRIES_AT_MOST`] mapping entries.
    TooManyMappingEntries,
    /// An edge source whose relation is no known relation.
    UnknownEdgeRelation,
    /// A `linked_by` that is no known relation.
    UnknownUnitRelation,
}

impl OutcomeBinding {
    /// The checks of the old `OutcomeBinding::validate`, in its order. `is_known_relation` answers whether a
    /// relation name is one the vault's edges know (the spine asks the core).
    pub fn validate(&self, is_known_relation: impl Fn(&str) -> bool) -> Result<(), BindingRefused> {
        if self.horizon == 0
            || self.mapping.is_empty()
            || self.weight_permille > WEIGHT_PERMILLE_AT_MOST
        {
            return Err(BindingRefused::Malformed);
        }
        if self.mapping.len() > MAPPING_ENTRIES_AT_MOST {
            return Err(BindingRefused::TooManyMappingEntries);
        }
        let name = self.source.name();
        if name.is_empty()
            || name.len() > SOURCE_NAME_BYTES_AT_MOST
            || name.contains('\0')
            || name.starts_with(JUDGMENT_PREFIX)
            || self.mapping.keys().any(|key| key.len() > MAPPING_KEY_BYTES_AT_MOST)
        {
            return Err(BindingRefused::BadSourceName);
        }
        if let OutcomeSource::Edge { relation } = &self.source
            && !is_known_relation(relation)
        {
            return Err(BindingRefused::UnknownEdgeRelation);
        }
        if self.linked_by.as_deref().is_some_and(|relation| !is_known_relation(relation)) {
            return Err(BindingRefused::UnknownUnitRelation);
        }
        Ok(())
    }

    /// The label a window that closed with no fact takes, when the mapping names [`SILENCE_OUTCOME`].
    pub fn silence_label(&self) -> Option<bool> {
        self.mapping.get(SILENCE_OUTCOME).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binding(source: OutcomeSource) -> OutcomeBinding {
        OutcomeBinding {
            source,
            horizon: 3_600,
            mapping: BTreeMap::from([("won".to_owned(), true), ("lost".to_owned(), false)]),
            weight_permille: 500,
            linked_by: None,
        }
    }

    fn known(relation: &str) -> bool {
        relation == "works_at"
    }

    #[test]
    fn a_horizon_of_zero_an_empty_mapping_or_a_weight_out_of_range_is_refused() {
        let claim = || binding(OutcomeSource::Claim { predicate: "deal.result".into() });
        assert_eq!(claim().validate(known), Ok(()));
        assert_eq!(OutcomeBinding { horizon: 0, ..claim() }.validate(known), Err(BindingRefused::Malformed));
        assert_eq!(OutcomeBinding { mapping: BTreeMap::new(), ..claim() }.validate(known), Err(BindingRefused::Malformed));
        for weight in [1_001, u16::MAX] {
            assert_eq!(OutcomeBinding { weight_permille: weight, ..claim() }.validate(known), Err(BindingRefused::Malformed));
        }
        assert_eq!(OutcomeBinding { weight_permille: 1000, ..claim() }.validate(known), Ok(()));
    }

    #[test]
    fn a_source_name_empty_too_long_with_nul_or_a_judgment_is_refused() {
        for name in ["", "a\0b", "judgment.score"] {
            let bad = binding(OutcomeSource::Event { predicate: name.into() });
            assert_eq!(bad.validate(known), Err(BindingRefused::BadSourceName));
        }
        let long = binding(OutcomeSource::Stage { campaign: "c".repeat(SOURCE_NAME_BYTES_AT_MOST + 1) });
        assert_eq!(long.validate(known), Err(BindingRefused::BadSourceName));
        let mut key = binding(OutcomeSource::Claim { predicate: "p".into() });
        key.mapping.insert("k".repeat(MAPPING_KEY_BYTES_AT_MOST + 1), true);
        assert_eq!(key.validate(known), Err(BindingRefused::BadSourceName));
    }

    #[test]
    fn fix_9915_a_large_mapping_is_no_refusal_below_the_ceiling() {
        let mut large = binding(OutcomeSource::Claim { predicate: "p".into() });
        large.mapping = (0..5_000).map(|at| (format!("v{at}"), at % 2 == 0)).collect();
        assert_eq!(large.validate(known), Ok(()));
        large.mapping = (0..=MAPPING_ENTRIES_AT_MOST).map(|at| (format!("v{at}"), true)).collect();
        assert_eq!(large.validate(known), Err(BindingRefused::TooManyMappingEntries));
    }

    #[test]
    fn an_unknown_relation_is_refused_on_the_edge_and_on_the_link() {
        assert_eq!(binding(OutcomeSource::Edge { relation: "likes".into() }).validate(known), Err(BindingRefused::UnknownEdgeRelation));
        assert_eq!(binding(OutcomeSource::Edge { relation: "works_at".into() }).validate(known), Ok(()));
        let linked = OutcomeBinding { linked_by: Some("likes".into()), ..binding(OutcomeSource::Claim { predicate: "p".into() }) };
        assert_eq!(linked.validate(known), Err(BindingRefused::UnknownUnitRelation));
    }

    #[test]
    fn each_source_names_the_predicate_its_fact_carries() {
        assert_eq!(binding(OutcomeSource::Stage { campaign: "spring".into() }).source.fact_predicate(), STAGE_PREDICATE);
        assert_eq!(binding(OutcomeSource::Edge { relation: "works_at".into() }).source.fact_predicate(), EDGE_PROVENANCE_PREDICATE);
        assert_eq!(binding(OutcomeSource::Claim { predicate: "deal.result".into() }).source.fact_predicate(), "deal.result");
        let mut silent = binding(OutcomeSource::Claim { predicate: "p".into() });
        assert_eq!(silent.silence_label(), None);
        silent.mapping.insert(SILENCE_OUTCOME.into(), false);
        assert_eq!(silent.silence_label(), Some(false));
    }
}

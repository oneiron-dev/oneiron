// PORTED FROM crates/oneiron/src/llm/decision/questions/records.rs @ fc850abbb26
//! The checks a question's definition passes before a version is written, of the parts this pack keeps: its cadence,
//! its criteria and its binding (`records.rs` lines 97-128); and the checks of a recipe's joins, the units it asks with
//! the sources each answer must rest on (`recipe.rs` lines 102-119). A larger definition is no malformed one: the
//! count of units, criteria lines and mapping entries is no refusal (fix 9915), and neither is the count of a recipe's
//! inputs (fix 9914). The pack adds no bound of its own on how many units a question covers (the brief's ruling (a)).

use crate::criteria::{CriteriaRefused, QuestionCriteria};
use crate::outcome_binding::{BindingRefused, OutcomeBinding};
use crate::refresh_plan::{BackfillJoin, RefreshCadence};
use core_pack_api::rows::memory::EntityId;
use std::collections::BTreeSet;

/// The most sources one join may name. A ceiling that keeps the process alive, set far above any recipe: below it
/// the count is no refusal (fix 9914).
pub const JOIN_SOURCES_AT_MOST: usize = 65_536;

/// Why a definition is not a valid one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefinitionRefused {
    /// A cadence of 0 seconds.
    ZeroCadence,
    Criteria(CriteriaRefused),
    Binding(BindingRefused),
}

/// The definition's checks in the old order: the cadence, then the criteria, then the binding when there is one.
pub fn validate_definition(
    cadence: RefreshCadence,
    criteria: &QuestionCriteria,
    binding: Option<&OutcomeBinding>,
    is_known_relation: impl Fn(&str) -> bool,
) -> Result<(), DefinitionRefused> {
    if cadence.every_seconds == Some(0) {
        return Err(DefinitionRefused::ZeroCadence);
    }
    criteria.validate().map_err(DefinitionRefused::Criteria)?;
    if let Some(binding) = binding {
        binding.validate(is_known_relation).map_err(DefinitionRefused::Binding)?;
    }
    Ok(())
}

/// Why a recipe's joins are refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinRefused {
    /// The join's unit is not one of the version's units.
    NotAUnit(EntityId),
    /// The join names its own unit among its sources.
    UnitAmongItsSources(EntityId),
    /// The join names a source twice.
    SourceTwice(EntityId),
    /// The join names more than [`JOIN_SOURCES_AT_MOST`] sources.
    TooManySources(EntityId),
}

/// Each join asks one of the version's units, with sources that are not its unit and that it names once.
pub fn validate_joins(units: &[EntityId], joins: &[BackfillJoin]) -> Result<(), JoinRefused> {
    let units: BTreeSet<&EntityId> = units.iter().collect();
    for join in joins {
        if !units.contains(&join.unit) {
            return Err(JoinRefused::NotAUnit(join.unit));
        }
        if join.sources.len() > JOIN_SOURCES_AT_MOST {
            return Err(JoinRefused::TooManySources(join.unit));
        }
        if join.sources.contains(&join.unit) {
            return Err(JoinRefused::UnitAmongItsSources(join.unit));
        }
        let mut named = BTreeSet::new();
        if !join.sources.iter().all(|source| named.insert(source)) {
            return Err(JoinRefused::SourceTwice(join.unit));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outcome_binding::OutcomeSource;
    use std::collections::BTreeMap;

    fn id(at: u8) -> EntityId {
        EntityId::of(&[&[at]])
    }

    fn cadence(every_seconds: Option<u64>) -> RefreshCadence {
        RefreshCadence { on_arrival: true, every_seconds }
    }

    #[test]
    fn the_cadence_the_criteria_and_the_binding_are_checked_in_order() {
        let criteria = QuestionCriteria { yes_if_all: vec!["paid".into()], ..QuestionCriteria::default() };
        let mut binding = OutcomeBinding {
            source: OutcomeSource::Claim { predicate: "deal.result".into() },
            horizon: 60,
            mapping: BTreeMap::from([("won".to_owned(), true)]),
            weight_permille: 1000,
            linked_by: None,
        };
        let any = |_: &str| true;
        assert_eq!(validate_definition(cadence(Some(60)), &criteria, Some(&binding), any), Ok(()));
        assert_eq!(validate_definition(cadence(None), &criteria, None, any), Ok(()));
        let empty_line = QuestionCriteria { yes_if_all: vec![" ".into()], ..QuestionCriteria::default() };
        assert_eq!(validate_definition(cadence(Some(0)), &empty_line, Some(&binding), any), Err(DefinitionRefused::ZeroCadence));
        binding.horizon = 0;
        assert_eq!(
            validate_definition(cadence(None), &empty_line, Some(&binding), any),
            Err(DefinitionRefused::Criteria(CriteriaRefused::EmptyLine))
        );
        assert_eq!(
            validate_definition(cadence(None), &criteria, Some(&binding), any),
            Err(DefinitionRefused::Binding(BindingRefused::Malformed))
        );
    }

    #[test]
    fn fix_9914_a_recipe_of_many_joins_is_no_refusal() {
        let units: Vec<EntityId> = (0..=255).map(id).collect();
        let joins: Vec<BackfillJoin> =
            units.iter().map(|unit| BackfillJoin { unit: *unit, sources: units.iter().filter(|s| *s != unit).copied().collect() }).collect();
        assert_eq!(validate_joins(&units, &joins), Ok(()));
    }

    #[test]
    fn a_join_outside_the_units_on_its_own_unit_or_naming_a_source_twice_is_refused() {
        let units = [id(1), id(2)];
        let join = |unit, sources: &[EntityId]| vec![BackfillJoin { unit, sources: sources.to_vec() }];
        assert_eq!(validate_joins(&units, &join(id(3), &[])), Err(JoinRefused::NotAUnit(id(3))));
        assert_eq!(validate_joins(&units, &join(id(1), &[id(2), id(1)])), Err(JoinRefused::UnitAmongItsSources(id(1))));
        assert_eq!(validate_joins(&units, &join(id(1), &[id(2), id(2)])), Err(JoinRefused::SourceTwice(id(1))));
        let many = vec![id(2); JOIN_SOURCES_AT_MOST + 1];
        assert_eq!(validate_joins(&units, &join(id(1), &many)), Err(JoinRefused::TooManySources(id(1))));
    }
}

// PORTED FROM crates/oneiron/src/pipeline/filters.rs @ fc850abbb26
// lines 296 to 483 (the facet and relationship filters) and 1104 to 1114 (base or named world), with the modes of
// crates/oneiron/src/claim/retrieval_scope.rs (lines 1 to 38) and the scope test of
// crates/oneiron-store/src/write_envelope/claim_body/relationship_scope.rs (lines 99 to 113).
//! The facet, relationship and world filters a caller names as inputs of a ranked search. They narrow the
//! rows the view already gave; who may read a row is the view's and is not here. The spine reads each claim's
//! facet edges, relationship set and world, and hands the answers in.

use std::collections::BTreeSet;

/// How the active facet narrows: strictly (a claim only of other facets leaves), or by preference (nothing
/// leaves; a claim of the active facet is boosted once).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FacetMode {
    Strict,
    Prefer { boost: f32 },
}

/// A boost that is not a finite number above zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FacetBoostRefused(pub f32);

impl FacetMode {
    /// The caller's boost must be finite and above zero; refused, never clamped.
    pub fn checked(self) -> Result<Self, FacetBoostRefused> {
        match self {
            Self::Prefer { boost } if !(boost.is_finite() && boost > 0.0) => Err(FacetBoostRefused(boost)),
            mode => Ok(mode),
        }
    }
}

/// A claim's facets measured against the active one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FacetScope {
    /// No facet edge: passes every mode. Not evidence that the claim may be shown to anyone.
    Unfaceted,
    ActiveFacet,
    OtherFacetsOnly,
}

/// The scope of a claim from the targets of its facet edges.
pub fn facet_scope<I: PartialEq>(facet_targets: impl IntoIterator<Item = I>, active: &I) -> FacetScope {
    let mut any = false;
    for target in facet_targets {
        if target == *active {
            return FacetScope::ActiveFacet;
        }
        any = true;
    }
    if any { FacetScope::OtherFacetsOnly } else { FacetScope::Unfaceted }
}

/// Narrows scored rows by the active facet. `scope_of` answers a claim's scope and `None` for a row that is
/// no claim (or whose envelope did not read): such a row passes untouched. A strict filter never rescores.
pub fn filter_by_facet<I>(rows: &mut Vec<(I, f32)>, mode: FacetMode, mut scope_of: impl FnMut(&I) -> Option<FacetScope>) {
    rows.retain_mut(|(row, score)| match (scope_of(row), mode) {
        (None | Some(FacetScope::Unfaceted), _) => true,
        (Some(FacetScope::ActiveFacet), FacetMode::Prefer { boost }) => {
            *score *= boost;
            true
        }
        (Some(FacetScope::ActiveFacet), FacetMode::Strict) => true,
        (Some(FacetScope::OtherFacetsOnly), FacetMode::Prefer { .. }) => true,
        (Some(FacetScope::OtherFacetsOnly), FacetMode::Strict) => false,
    });
}

/// How the active relationship narrows: rows of another relationship leave, or go after every row in scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelationshipMode {
    Filter,
    Demote,
}

/// Whether a claim's relationship set holds the active relationship; no set (every relationship, or a row
/// that is no claim) always does.
pub fn relationship_scope_includes<I: Ord>(set: Option<&BTreeSet<I>>, active: &I) -> bool {
    set.is_none_or(|set| set.contains(active))
}

/// Narrows scored rows by the active relationship, keeping each part's order.
pub fn filter_by_relationship<T>(rows: &mut Vec<T>, mode: RelationshipMode, mut in_scope: impl FnMut(&T) -> bool) {
    let (mut kept, other): (Vec<T>, Vec<T>) = std::mem::take(rows).into_iter().partition(|row| in_scope(row));
    if mode == RelationshipMode::Demote {
        kept.extend(other);
    }
    *rows = kept;
}

/// Whether a row of `world` (`None` is the base world) is inside the base scope (`named` is `None`) or a named
/// world's scope (the base world and that world). A row that is no claim has no world and is base.
pub fn base_or_named_world_holds<W: PartialEq>(named: Option<&W>, world: Option<&W>) -> bool {
    world.is_none() || world == named
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_drops_claims_only_of_other_facets_and_prefer_boosts_the_active_once() {
        assert_eq!(facet_scope([3_u32, 4], &4), FacetScope::ActiveFacet);
        assert_eq!(facet_scope([3_u32], &4), FacetScope::OtherFacetsOnly);
        assert_eq!(facet_scope(Vec::<u32>::new(), &4), FacetScope::Unfaceted);
        let scope = |row: &u32| match row {
            1 => Some(FacetScope::ActiveFacet),
            2 => Some(FacetScope::OtherFacetsOnly),
            3 => Some(FacetScope::Unfaceted),
            _ => None,
        };
        let rows = vec![(1_u32, 1.0), (2, 1.0), (3, 1.0), (4, 1.0)];
        let mut strict = rows.clone();
        filter_by_facet(&mut strict, FacetMode::Strict, scope);
        assert_eq!(strict, vec![(1, 1.0), (3, 1.0), (4, 1.0)]);
        let mut prefer = rows;
        filter_by_facet(&mut prefer, FacetMode::Prefer { boost: 2.0 }, scope);
        assert_eq!(prefer, vec![(1, 2.0), (2, 1.0), (3, 1.0), (4, 1.0)]);
        assert!(FacetMode::Prefer { boost: 0.0 }.checked().is_err());
        assert!(FacetMode::Prefer { boost: f32::INFINITY }.checked().is_err());
    }

    #[test]
    fn another_relationships_rows_leave_or_go_last_and_no_set_is_every_relationship() {
        let set = BTreeSet::from([5_u32]);
        assert!(relationship_scope_includes(None, &9_u32));
        assert!(relationship_scope_includes(Some(&set), &5));
        assert!(!relationship_scope_includes(Some(&set), &9));
        let in_scope = |row: &u32| row % 2 == 0;
        let mut filtered = vec![1_u32, 2, 3, 4];
        filter_by_relationship(&mut filtered, RelationshipMode::Filter, in_scope);
        assert_eq!(filtered, vec![2, 4]);
        let mut demoted = vec![1_u32, 2, 3, 4];
        filter_by_relationship(&mut demoted, RelationshipMode::Demote, in_scope);
        assert_eq!(demoted, vec![2, 4, 1, 3]);
    }

    #[test]
    fn a_named_world_holds_the_base_and_itself_and_the_base_scope_holds_the_base_alone() {
        assert!(base_or_named_world_holds(None, None::<&u32>));
        assert!(!base_or_named_world_holds(None, Some(&7_u32)));
        assert!(base_or_named_world_holds(Some(&7_u32), Some(&7)));
        assert!(base_or_named_world_holds(Some(&7_u32), None));
        assert!(!base_or_named_world_holds(Some(&7_u32), Some(&8)));
    }
}

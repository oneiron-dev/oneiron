// PORTED FROM crates/oneiron/src/store/scope_stamps.rs @ fc850abbb26
//! The placement stamp written with a stored row (SC22), as a rule over values.
//!
//! The old engine ran eight hooks over a store handle to stamp, restamp and backfill a row's
//! place. Here a row is stamped once, at the write, and Scope says only where a new row is born.
//! The Store keeps the stamp; the Gate hands the values in. A [`Placement`] is where a row was WRITTEN; what a read is
//! bounded by is a [`crate::ScopeValue`], another type, so the two are never mistaken (SC15).

use crate::disclosure::{Clamp, DisclosureProfile, DisclosureSurface, PresentReader, Tier};
use crate::{Moment, Place, ScopeValue, ScopeValueRules, level, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Refusal;
use core_rows::store::RowKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Where a row sits and its band, as stamped at the write.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Placement {
    pub place: Place,
    /// One of [`crate::level`].
    pub band: u8,
}

/// Where a new row is born: at the placement of the act that produces it, or else at the default
/// its kind declares. Nothing else is asked: no list from a caller and no place of another row can
/// be handed in. When neither says, the row has no proved place and is not written.
pub fn birth(producing_act: Option<Placement>, declared_default: Option<Placement>) -> Result<Placement, Refusal> {
    producing_act
        .or(declared_default)
        .ok_or_else(|| Refusal::new(words::PLACEMENT_UNPROVED, "neither the producing act nor the kind's declaration says where the row sits"))
}

/// Fingerprint purpose binding a derivative to its exact sorted source dependencies and target sink.
pub const PURPOSE_DERIVATIVE_BINDING: Purpose = Purpose::new("scope.derivative_binding");

/// Omission-safe verb output placement rule resolved by Scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerbOutputTarget {
    /// Caller's personal Home at the declared sensitivity band (default `level::UNSTAMPED`).
    CallerHome { band: u8 },
    /// Derived from explicit source dependencies (strictest placement across sources; fails closed
    /// to caller Home at `UNSTAMPED` when sources cannot be intersected).
    FromSources,
    /// Placed at the producing act's placement (fails closed to caller Home at `UNSTAMPED` if absent).
    ProducingAct,
}

/// Resolves where a verb's output is placed.
///
/// Omitted or unknown declarations (`None`) default safely to caller's Home at [`level::UNSTAMPED`],
/// preventing personal tool output from silently landing in a mixed room.
pub fn resolve_verb_output_placement(
    declared: Option<VerbOutputTarget>,
    caller_home: Place,
    producing_act: Option<Placement>,
    source_placements: &[Placement],
) -> Placement {
    let default_home = Placement {
        place: caller_home,
        band: level::UNSTAMPED,
    };
    match declared {
        None => default_home,
        Some(VerbOutputTarget::CallerHome { band }) => Placement {
            place: caller_home,
            band,
        },
        Some(VerbOutputTarget::ProducingAct) => producing_act.unwrap_or(default_home),
        Some(VerbOutputTarget::FromSources) => {
            let Some((first, rest)) = source_placements.split_first() else {
                return default_home;
            };
            let mut place = first.place;
            let mut band = first.band;
            for next in rest {
                let Some(stricter) = place.stricter(&next.place) else {
                    return default_home;
                };
                place = stricter;
                band = band.max(next.band);
            }
            Placement { place, band }
        }
    }
}

/// Returns `true` ONLY when an output and all of its source dependencies are already at/inside
/// `room_place` AND admitted by every reader in `room_readers`.
///
/// Personal tool output sitting at caller Home (outside `room_place`) or backed by sources any
/// room reader cannot see MUST NOT be automatically echoed into a mixed room; releasing it
/// requires explicit authorized `scope.release`.
pub fn may_auto_echo_to_room(
    output_placement: Placement,
    source_placements: &[(Placement, Moment)],
    room_place: Place,
    room_readers: &[ScopeValue],
    at: Moment,
) -> bool {
    if room_readers.is_empty() {
        return false;
    }
    if !output_placement.place.is_inside(&room_place) {
        return false;
    }
    if !source_placements
        .iter()
        .all(|(s, _)| s.place.is_inside(&room_place))
    {
        return false;
    }
    let admitted_by_all = |pl: Placement, moment: Moment| {
        room_readers
            .iter()
            .all(|r| r.admits(&pl.place, moment, pl.band))
    };
    admitted_by_all(output_placement, at)
        && source_placements
            .iter()
            .copied()
            .all(|(pl, written)| admitted_by_all(pl, written))
}

/// One proved source dependency carried into a derivative (stored row key, source row/act id,
/// content/version hash, stamped placement, and written moment).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SourceDependency {
    pub source_key: RowKey,
    pub source_id: Id,
    pub content_hash: Id,
    pub placement: Placement,
    pub written: Moment,
}

/// A derivative explicitly bound to its sorted source dependencies and target sink via
/// [`PURPOSE_DERIVATIVE_BINDING`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerivativeSpec {
    pub derivative_id: Id,
    pub content_hash: Id,
    pub sources: Vec<SourceDependency>,
    pub binding_digest: Id,
}

impl DerivativeSpec {
    fn canonical_sources(sources: &[SourceDependency]) -> Vec<SourceDependency> {
        let unique: BTreeSet<SourceDependency> = sources.iter().cloned().collect();
        unique.into_iter().collect()
    }

    /// Deterministically computes the binding digest over `(derivative_id, content_hash, sink, sorted sources)`.
    pub fn compute_binding(
        derivative_id: Id,
        content_hash: Id,
        sources: &[SourceDependency],
        sink: Place,
    ) -> Id {
        let canonical = Self::canonical_sources(sources);
        let payload = crate::encode(&(derivative_id, content_hash, sink, canonical));
        Id::of(PURPOSE_DERIVATIVE_BINDING, &[&payload])
    }

    /// Creates a validly bound derivative from explicit `sources` for target `sink`.
    pub fn bind(
        derivative_id: Id,
        content_hash: Id,
        sources: Vec<SourceDependency>,
        sink: Place,
    ) -> Self {
        let canonical = Self::canonical_sources(&sources);
        let binding_digest = Self::compute_binding(derivative_id, content_hash, &canonical, sink);
        Self {
            derivative_id,
            content_hash,
            sources: canonical,
            binding_digest,
        }
    }

    /// Propagates all transitive source dependencies from `parents` plus `additional` into a new
    /// bound derivative for `sink` so source lineage is never lost.
    pub fn derive_from_parents(
        derivative_id: Id,
        content_hash: Id,
        parents: &[&DerivativeSpec],
        additional: &[SourceDependency],
        sink: Place,
    ) -> Self {
        let mut combined = BTreeSet::new();
        for parent in parents {
            combined.extend(parent.sources.iter().cloned());
        }
        combined.extend(additional.iter().cloned());
        Self::bind(derivative_id, content_hash, combined.into_iter().collect(), sink)
    }

    /// Verifies that `self` carries non-empty source dependencies matching `declared_sources`
    /// verbatim and that `self.binding_digest` matches `(self.derivative_id, self.content_hash,
    /// declared_sources, sink)`.
    pub fn verify_binding(
        &self,
        declared_sources: &[SourceDependency],
        sink: Place,
    ) -> Result<(), Refusal> {
        if declared_sources.is_empty() || self.sources.is_empty() {
            return Err(Refusal::new(
                words::RELEASE_UNBOUND_DERIVATIVE,
                "scope.release requires non-empty explicit source dependencies",
            ));
        }
        let expected_sources = Self::canonical_sources(declared_sources);
        let carried_sources = Self::canonical_sources(&self.sources);
        if expected_sources != carried_sources {
            return Err(Refusal::new(
                words::RELEASE_UNBOUND_DERIVATIVE,
                "derivative source dependencies do not match declared sources",
            ));
        }
        let expected_digest =
            Self::compute_binding(self.derivative_id, self.content_hash, &expected_sources, sink);
        if self.binding_digest != expected_digest {
            return Err(Refusal::new(
                words::RELEASE_UNBOUND_DERIVATIVE,
                "derivative binding digest does not match declared sources, content, and sink",
            ));
        }
        Ok(())
    }
}

/// Gate-verified release authority of the caller.
///
/// Ordinary `Role` membership and caller-supplied booleans can never construct an authorized variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReleaseAuthority {
    /// Caller lacks Gate-verified release authority (ordinary `Role` membership or no Grant).
    None,
    /// Caller holds an explicit non-Role Gate-verified Grant (`GrantBasis::Explicit` or `GrantBasis::Once`).
    Explicit,
    /// Caller is a Gate-verified vault Owner (`is_owner` / `GrantBasis::Owner`).
    Owner,
}

/// Durable release record written to [`crate::TABLE_RELEASE`] when `scope.release` executes
/// (`preview == false`), binding the released derivative to its store-verified sources and sink.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseRecord {
    pub derivative_id: Id,
    pub content_hash: Id,
    pub bound_digest: Id,
    pub sink: Place,
    pub target_band: u8,
    pub sources: Vec<SourceDependency>,
    pub disclosure_profile: DisclosureProfile,
    pub presence_notice: bool,
}

/// Outcome of judging a `scope.release(sources, derivative, sink)` call (preview or execute).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseDecision {
    pub preview: bool,
    pub permitted: bool,
    pub published: bool,
    pub sink: Place,
    pub target_band: u8,
    pub derivative_id: Id,
    pub bound_digest: Id,
    pub source_count: usize,
    pub disclosure_profile: DisclosureProfile,
    pub presence_notice: bool,
}

/// Centrally judges `scope.release(sources, derivative, sink)` in preview or execute mode.
///
/// 1. Verifies derivative provenance and cryptographic source/sink binding against store-verified
///    `sources` (`scope.release_unbound_derivative`).
/// 2. Verifies caller can read every declared source (`scope.release_unauthorized`).
/// 3. Evaluates the unified disclosure clamp over ALL present sink readers (including present
///    Owners and private-thread readers) under `profile`:
///    - `level::SEALED` sources are strictly Owner-only (`ReleaseAuthority::Owner`), even if an
///      Owner is present at the sink or the caller holds an explicit non-Owner Grant.
///    - Cross-boundary or clamp-refused sources require Gate-verified `ReleaseAuthority::Owner` or
///      `ReleaseAuthority::Explicit` (never ordinary `Role` membership or self-asserted consent).
/// 4. In `preview == true` sets `published = false`, and in `preview == false` sets `published = true`.
#[allow(clippy::too_many_arguments)]
pub fn judge_release(
    sources: &[SourceDependency],
    derivative: &DerivativeSpec,
    sink: Place,
    preview: bool,
    caller_scope: &ScopeValue,
    present_readers: &[PresentReader],
    profile: DisclosureProfile,
    authority: ReleaseAuthority,
) -> Result<ReleaseDecision, Refusal> {
    derivative.verify_binding(sources, sink)?;

    // Caller must be able to read every store-verified source.
    for src in sources {
        if !caller_scope.admits(&src.placement.place, src.written, src.placement.band) {
            return Err(Refusal::new(
                words::RELEASE_UNAUTHORIZED,
                format!("caller lacks read access to declared source {}", src.source_id),
            ));
        }
    }

    // Sealed sources are strictly Owner-only (even explicit non-Owner Grants cannot release them).
    if sources.iter().any(|s| s.placement.band == level::SEALED)
        && authority != ReleaseAuthority::Owner
    {
        return Err(Refusal::new(
            words::RELEASE_UNAUTHORIZED,
            "sealed source derivative cannot be released without Owner authority",
        ));
    }

    let clamp = Clamp::for_present_readers(caller_scope, present_readers, profile);
    let source_checks: Vec<(Tier, Place, Moment, u8)> = sources
        .iter()
        .map(|s| {
            let tier = if s.placement.band >= level::RESTRICTED {
                Tier::A
            } else {
                Tier::B
            };
            (tier, s.placement.place, s.written, s.placement.band)
        })
        .collect();
    let clamped = clamp.admits_derived(DisclosureSurface::DerivedResult, &source_checks);

    let has_cross_boundary_source = sources.iter().any(|s| s.placement.place != sink);

    if (!clamped.admitted || has_cross_boundary_source) && authority == ReleaseAuthority::None {
        return Err(Refusal::new(
            words::RELEASE_UNAUTHORIZED,
            "release of personal or non-admitted source derivative into sink requires Gate-verified Owner or explicit release authority",
        ));
    }

    let target_band = if has_cross_boundary_source {
        level::UNSTAMPED
    } else {
        sources
            .iter()
            .map(|s| s.placement.band)
            .max()
            .unwrap_or(level::UNSTAMPED)
    };

    Ok(ReleaseDecision {
        preview,
        permitted: true,
        published: !preview,
        sink,
        target_band,
        derivative_id: derivative.derivative_id,
        bound_digest: derivative.binding_digest,
        source_count: derivative.sources.len(),
        disclosure_profile: profile,
        presence_notice: clamped.presence_notice,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_values::{band, place};
    use proptest::prelude::*;

    proptest! {
        /// SC22: a row is born where its producing act sits, else at its kind's declared default,
        /// else not at all.
        #[test]
        fn sc_22_a_row_is_born_where_its_act_sits_or_at_its_kinds_default_and_else_not_at_all(
            act in proptest::option::of((place(), band())), default in proptest::option::of((place(), band())),
        ) {
            let stamp = |(place, band): (Place, u8)| Placement { place, band };
            let (act, default) = (act.map(stamp), default.map(stamp));
            let born = birth(act, default);
            prop_assert_eq!(born.clone().ok(), act.or(default));
            let nowhere = act.is_none() && default.is_none();
            let refused = nowhere.then_some(words::PLACEMENT_UNPROVED);
            prop_assert_eq!(born.err().map(|r| r.word), refused);
        }
    }

    #[test]
    fn p10_auto_echo_refuses_pre_join_source_for_from_now_member() {
        use crate::log::History;
        use crate::roles::RoomRoles;
        use crate::room::RoomRoster;
        use crate::test_values::{human, id};
        use crate::Axis;

        let world = Place::whole_world(id("echo-world"));
        let room_place = Place {
            relationship: Axis::One(id("echo-room")),
            ..world
        };
        let owner = human(id("owner"));
        let newcomer_id = id("newcomer");
        let t_join = Moment(20);
        let at = Moment(30);

        let room = RoomRoster::make(
            id("echo-room"),
            room_place,
            RoomRoles::shipped(),
            &owner,
            Moment(1),
        )
        .unwrap()
        .roster
        .add(&owner, newcomer_id, History::FromNow, None, t_join)
        .unwrap()
        .roster;

        let owner_scope = ScopeValue {
            reader: owner.who,
            at,
            sights: room.sights_of(&owner.who),
        };
        let newcomer_scope = ScopeValue {
            reader: newcomer_id,
            at,
            sights: room.sights_of(&newcomer_id),
        };
        let readers = [owner_scope, newcomer_scope];

        let room_output = Placement {
            place: room_place,
            band: level::UNSTAMPED,
        };
        let pre_join_source = (
            Placement {
                place: room_place,
                band: level::UNSTAMPED,
            },
            Moment(10), // strictly before t_join (20)
        );
        let at_join_source = (
            Placement {
                place: room_place,
                band: level::UNSTAMPED,
            },
            t_join, // equal to t_join (20)
        );
        let post_join_source = (
            Placement {
                place: room_place,
                band: level::UNSTAMPED,
            },
            Moment(25), // after t_join (20)
        );

        assert!(
            !may_auto_echo_to_room(room_output, &[pre_join_source], room_place, &readers, at),
            "pre-join source written before History::FromNow member's t_join must NOT auto-echo at at >= t_join"
        );
        assert!(
            !may_auto_echo_to_room(
                room_output,
                &[post_join_source, pre_join_source],
                room_place,
                &readers,
                at,
            ),
            "mixed sources containing any pre-join source must NOT auto-echo"
        );
        assert!(
            may_auto_echo_to_room(room_output, &[at_join_source], room_place, &readers, at),
            "source written at t_join must be admitted for auto-echo"
        );
        assert!(
            may_auto_echo_to_room(room_output, &[post_join_source], room_place, &readers, at),
            "source written after t_join must be admitted for auto-echo"
        );
    }
}

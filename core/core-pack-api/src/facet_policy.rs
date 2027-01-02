//! The narrowing an agent's facet puts on the one person it is a mask of, and the lanes its memory is kept in.
//!
//! A facet is no person and holds no Grant. What it may do is what its person may do at this moment, cut by the
//! facet's own ceiling: [`FacetGrantCeiling::narrow_live`] gives an [`EffectiveFacetAuthority`] that lies inside the
//! [`LiveCoreAuthority`] on every axis. Pure values: nothing here reads a row, a clock or a Grant.
//!
//! On every optional axis `None` adds no restriction and `Some(empty)` admits nothing. The two never turn into each
//! other, whether by a meet or by being stored.

use crate::carry::RunCut;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::scope::{Axis, Place};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

/// The purpose a facet's key is made under.
pub const PURPOSE_FACET: Purpose = Purpose::new("agentdef.facet");

/// The most bytes a facet's id has.
pub const FACET_SLUG_MAX: usize = 32;

/// True when `text` is a facet's id: `[a-z0-9][a-z0-9_-]{0,31}`.
pub fn is_facet_slug(text: &str) -> bool {
    let plain = |byte: &u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    let bytes = text.as_bytes();
    bytes.len() <= FACET_SLUG_MAX
        && bytes.first().is_some_and(plain)
        && bytes
            .iter()
            .all(|byte| plain(byte) || matches!(byte, b'_' | b'-'))
}

/// The key of a person's facet: the same on every machine, and another for each person and each facet id.
pub fn facet_key(person: Id, facet_id: &str) -> Id {
    Id::of(
        PURPOSE_FACET,
        &[person.to_stored().as_slice(), b":", facet_id.as_bytes()],
    )
}

/// How a facet shares its person's memory.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum MemorySharingMode {
    /// Reads the core notes and its own, and writes to the core.
    SharedCoreReadWrite,
    /// Reads the core notes and its own, and writes only its own.
    SharedCoreReadOnlyLocalWrite,
    /// Reads and writes only its own.
    #[default]
    IsolatedNotes,
}

impl MemorySharingMode {
    pub const ALL: [MemorySharingMode; 3] = [
        MemorySharingMode::SharedCoreReadWrite,
        MemorySharingMode::SharedCoreReadOnlyLocalWrite,
        MemorySharingMode::IsolatedNotes,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            MemorySharingMode::SharedCoreReadWrite => "shared_core_read_write",
            MemorySharingMode::SharedCoreReadOnlyLocalWrite => "shared_core_read_only_local_write",
            MemorySharingMode::IsolatedNotes => "isolated_notes",
        }
    }

    fn reads_core(self) -> bool {
        self != MemorySharingMode::IsolatedNotes
    }
}

/// The text is no memory-sharing mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotASharingMode;

impl FromStr for MemorySharingMode {
    type Err = NotASharingMode;
    fn from_str(text: &str) -> Result<MemorySharingMode, NotASharingMode> {
        let named = |mode: &MemorySharingMode| mode.as_str() == text;
        MemorySharingMode::ALL
            .into_iter()
            .find(named)
            .ok_or(NotASharingMode)
    }
}

/// Whose notes a row of memory is among.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MemoryLane {
    /// The person's own, shared by those of its facets that read the core.
    Core { person: Id },
    /// One facet's.
    FacetLocal { person: Id, facet_key: Id },
}

impl MemoryLane {
    pub fn person(&self) -> Id {
        match self {
            MemoryLane::Core { person } | MemoryLane::FacetLocal { person, .. } => *person,
        }
    }
}

/// What one facet reads and writes of memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryLanePolicy {
    pub person: Id,
    pub facet_key: Id,
    pub mode: MemorySharingMode,
}

impl MemoryLanePolicy {
    fn core(&self) -> MemoryLane {
        MemoryLane::Core {
            person: self.person,
        }
    }

    fn local(&self) -> MemoryLane {
        MemoryLane::FacetLocal {
            person: self.person,
            facet_key: self.facet_key,
        }
    }

    /// True for the facet's own lane, and for its person's core where the mode reads it. Never for a sibling's.
    pub fn can_read(&self, row_lane: &MemoryLane) -> bool {
        *row_lane == self.local() || (self.mode.reads_core() && *row_lane == self.core())
    }

    /// The one lane a new row lands in.
    pub fn write_target(&self) -> MemoryLane {
        match self.mode {
            MemorySharingMode::SharedCoreReadWrite => self.core(),
            MemorySharingMode::SharedCoreReadOnlyLocalWrite | MemorySharingMode::IsolatedNotes => {
                self.local()
            }
        }
    }

    /// True when a row of `target_lane` may be edited, superseded, archived or erased: only where a new one lands.
    pub fn allows_mutation(&self, target_lane: &MemoryLane) -> bool {
        *target_lane == self.write_target()
    }

    /// The places a recall at `base_place` reads, never wider than it. An EMPTY list means the facet recalls nothing
    /// there; do not hand one to [`Place::is_inside_one_of`], for which an empty list narrows nothing.
    ///
    /// The core place is whole on its facet axis, so siblings' places sit inside it: each row a scan of it gives is
    /// judged again with [`Self::admits_row_place`].
    pub fn recall_scope_places(&self, base_place: &Place) -> Vec<Place> {
        let own = Axis::One(self.facet_key);
        match base_place.facet {
            Axis::Whole => {
                let core = self.mode.reads_core().then_some(*base_place);
                core.into_iter()
                    .chain([Place {
                        facet: own,
                        ..*base_place
                    }])
                    .collect()
            }
            at if at == own => vec![*base_place],
            Axis::One(_) => Vec::new(),
        }
    }

    /// True when a row at `row_place` may be recalled at `base_place`: one of the facet's own, or a core one where the
    /// mode reads the core. A row on any other named facet is somebody else's.
    pub fn admits_row_place(&self, base_place: &Place, row_place: &Place) -> bool {
        let lane = match row_place.facet {
            Axis::Whole => self.core(),
            Axis::One(facet_key) => MemoryLane::FacetLocal {
                person: self.person,
                facet_key,
            },
        };
        row_place.is_inside(base_place) && self.can_read(&lane)
    }
}

/// The most a facet may do of what its person may. It only narrows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FacetGrantCeiling {
    pub allowed_verbs: Option<BTreeSet<Name>>,
    /// A union: a place is allowed when it is inside one of them.
    pub allowed_places: Option<Vec<Place>>,
    /// Every write waits as a proposal.
    pub propose_only: bool,
    /// The highest sensitivity band it is shown.
    pub max_exposure_band: Option<u8>,
    /// The most one act may draw on a budget line. A line not named has the person's own maximum.
    pub line_maxima: BTreeMap<Id, u64>,
    pub allowed_skills: Option<BTreeSet<String>>,
    pub allowed_models: Option<BTreeSet<String>>,
}

/// What the person of a facet may do at this moment, as the Gate resolved it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveCoreAuthority {
    pub person: Id,
    pub verbs: BTreeSet<Name>,
    /// A union. Empty: no place at all.
    pub places: Vec<Place>,
    pub propose_only: bool,
    pub exposure_band: u8,
    /// The most one act may draw on each line. A line not named may not be drawn on.
    pub line_maxima: BTreeMap<Id, u64>,
    pub skills: BTreeSet<String>,
    pub models: BTreeSet<String>,
}

/// What a facet may do now. Made only by narrowing its person's [`LiveCoreAuthority`]; an empty set is none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectiveFacetAuthority {
    pub person: Id,
    pub verbs: BTreeSet<Name>,
    pub places: Vec<Place>,
    pub propose_only: bool,
    pub exposure_band: u8,
    pub line_maxima: BTreeMap<Id, u64>,
    pub skills: BTreeSet<String>,
    pub models: BTreeSet<String>,
}

impl EffectiveFacetAuthority {
    pub fn allows_place(&self, place: &Place) -> bool {
        inside_any(place, &self.places)
    }

    /// The most one act may draw on `line`: nothing on a line the person has no maximum for.
    pub fn line_maximum(&self, line: &Id) -> u64 {
        self.line_maxima.get(line).copied().unwrap_or(0)
    }

    /// True when nothing here is more than `live` gives, on every axis.
    pub fn is_within(&self, live: &LiveCoreAuthority) -> bool {
        self.person == live.person
            && self.verbs.is_subset(&live.verbs)
            && self
                .places
                .iter()
                .all(|place| inside_any(place, &live.places))
            && (self.propose_only || !live.propose_only)
            && self.exposure_band <= live.exposure_band
            && self
                .line_maxima
                .iter()
                .all(|(line, most)| live.line_maxima.get(line).is_some_and(|held| most <= held))
            && self.skills.is_subset(&live.skills)
            && self.models.is_subset(&live.models)
    }
}

/// True when `place` is inside one of `places`; an empty list holds nothing.
fn inside_any(place: &Place, places: &[Place]) -> bool {
    places.iter().any(|outer| place.is_inside(outer))
}

/// The same union of places, sorted, each once, without those that sit inside another of them.
pub fn canonical_places(places: &[Place]) -> Vec<Place> {
    let each: BTreeSet<Place> = places.iter().copied().collect();
    let held = |place: &Place| {
        each.iter()
            .any(|outer| outer != place && place.is_inside(outer))
    };
    each.iter().copied().filter(|place| !held(place)).collect()
}

/// The places inside both unions.
fn meet_places(a: &[Place], b: &[Place]) -> Vec<Place> {
    let both: Vec<Place> = a
        .iter()
        .flat_map(|x| b.iter().filter_map(|y| x.stricter(y)))
        .collect();
    canonical_places(&both)
}

fn meet_axis<T: Clone>(a: &Option<T>, b: &Option<T>, both: impl FnOnce(&T, &T) -> T) -> Option<T> {
    match (a, b) {
        (Some(a), Some(b)) => Some(both(a, b)),
        _ => a.as_ref().or(b.as_ref()).cloned(),
    }
}

fn cut<T: Ord + Clone>(held: &BTreeSet<T>, allowed: &Option<BTreeSet<T>>) -> BTreeSet<T> {
    allowed
        .as_ref()
        .map_or_else(|| held.clone(), |allowed| held & allowed)
}

impl FacetGrantCeiling {
    /// The ceiling a run's own cut is, on the axes a run cut has. Its proposal rules for single verbs are not here:
    /// whoever judges an act asks the cut for them.
    pub fn of_run_cut(cut: &RunCut) -> FacetGrantCeiling {
        FacetGrantCeiling {
            allowed_verbs: cut.verbs.clone(),
            allowed_places: cut
                .places
                .as_ref()
                .map(|places| places.iter().copied().collect()),
            propose_only: cut.proposals.all_writes,
            ..FacetGrantCeiling::default()
        }
    }

    /// The same ceiling with its places in canonical form: equal ceilings are then equal values.
    pub fn canonical(&self) -> FacetGrantCeiling {
        FacetGrantCeiling {
            allowed_places: self.allowed_places.as_deref().map(canonical_places),
            ..self.clone()
        }
    }

    /// What both ceilings allow, in canonical form.
    pub fn meet(&self, other: &Self) -> Self {
        let mut line_maxima = self.line_maxima.clone();
        for (line, most) in &other.line_maxima {
            line_maxima
                .entry(*line)
                .and_modify(|held| *held = (*held).min(*most))
                .or_insert(*most);
        }
        FacetGrantCeiling {
            allowed_verbs: meet_axis(&self.allowed_verbs, &other.allowed_verbs, |a, b| a & b),
            allowed_places: meet_axis(&self.allowed_places, &other.allowed_places, |a, b| {
                meet_places(a, b)
            }),
            propose_only: self.propose_only || other.propose_only,
            max_exposure_band: meet_axis(
                &self.max_exposure_band,
                &other.max_exposure_band,
                |a, b| *a.min(b),
            ),
            line_maxima,
            allowed_skills: meet_axis(&self.allowed_skills, &other.allowed_skills, |a, b| a & b),
            allowed_models: meet_axis(&self.allowed_models, &other.allowed_models, |a, b| a & b),
        }
        .canonical()
    }

    /// What the facet may do of what its person may now. Never more, on any axis
    /// ([`EffectiveFacetAuthority::is_within`]): a ceiling that names what the person has not gives nothing of it.
    pub fn narrow_live(&self, live: &LiveCoreAuthority) -> EffectiveFacetAuthority {
        let most = |line: &Id, held: u64| {
            self.line_maxima
                .get(line)
                .map_or(held, |most| held.min(*most))
        };
        EffectiveFacetAuthority {
            person: live.person,
            verbs: cut(&live.verbs, &self.allowed_verbs),
            places: match &self.allowed_places {
                None => canonical_places(&live.places),
                Some(allowed) => meet_places(&live.places, allowed),
            },
            propose_only: live.propose_only || self.propose_only,
            exposure_band: self
                .max_exposure_band
                .map_or(live.exposure_band, |band| band.min(live.exposure_band)),
            line_maxima: live
                .line_maxima
                .iter()
                .map(|(line, held)| (*line, most(line, *held)))
                .collect(),
            skills: cut(&live.skills, &self.allowed_skills),
            models: cut(&live.models, &self.allowed_models),
        }
    }
}

/// One message as it is committed: who sends it, under which facet, where, what (the digest of the whole envelope),
/// whether people are shown it, and the revision of the facet's policy it was judged under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageWitnessEnvelope {
    pub actor: Id,
    /// The key of the facet; `None`: the person without a mask.
    pub active_facet: Option<Id>,
    pub destination_room: Id,
    pub envelope_digest: Id,
    pub is_visible: bool,
    pub policy_revision: u32,
}

/// The first part of a message that is not what was approved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageWitnessFault {
    Actor,
    ActiveFacet,
    DestinationRoom,
    EnvelopeDigest,
    Visibility,
    PolicyRevision,
}

/// An approval covers exactly the message it was given for: every part of `sent` is the `approved` one's.
pub fn verify_message_witness(
    approved: &MessageWitnessEnvelope,
    sent: &MessageWitnessEnvelope,
) -> Result<(), MessageWitnessFault> {
    use MessageWitnessFault as Fault;
    let parts = [
        (approved.actor == sent.actor, Fault::Actor),
        (
            approved.active_facet == sent.active_facet,
            Fault::ActiveFacet,
        ),
        (
            approved.destination_room == sent.destination_room,
            Fault::DestinationRoom,
        ),
        (
            approved.envelope_digest == sent.envelope_digest,
            Fault::EnvelopeDigest,
        ),
        (approved.is_visible == sent.is_visible, Fault::Visibility),
        (
            approved.policy_revision == sent.policy_revision,
            Fault::PolicyRevision,
        ),
    ];
    parts
        .into_iter()
        .find(|(same, _)| !same)
        .map_or(Ok(()), |(_, fault)| Err(fault))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> Id {
        Id::of(Purpose::new("test.facet_policy"), &[&[n]])
    }

    fn lab(mode: MemorySharingMode) -> MemoryLanePolicy {
        MemoryLanePolicy {
            person: id(1),
            facet_key: facet_key(id(1), "lab"),
            mode,
        }
    }

    fn places() -> [Place; 5] {
        let world = Place::whole_world(id(20));
        let project = Place {
            project: Axis::One(id(21)),
            ..world
        };
        [
            world,
            project,
            Place {
                facet: Axis::One(id(22)),
                ..project
            },
            Place {
                relationship: Axis::One(id(23)),
                ..world
            },
            Place::whole_world(id(24)),
        ]
    }

    fn live() -> LiveCoreAuthority {
        let [_, project, _, related, other] = places();
        LiveCoreAuthority {
            person: id(1),
            verbs: [Name::new("notes.read"), Name::new("notes.put")].into(),
            places: vec![project, related, other],
            propose_only: false,
            exposure_band: 2,
            line_maxima: [(id(30), 100), (id(31), 5)].into(),
            skills: ["a".into(), "b".into()].into(),
            models: ["m".into(), "n".into()].into(),
        }
    }

    /// Ceilings that differ on every axis, `None`, empty and overlapping ones among them.
    fn ceilings() -> Vec<FacetGrantCeiling> {
        let [world, project, faceted, related, other] = places();
        let names = [
            None,
            Some([].into()),
            Some([Name::new("notes.put"), Name::new("mail.send")].into()),
            Some([Name::new("notes.read")].into()),
        ];
        let wheres = [
            None,
            Some(vec![]),
            Some(vec![world, project]),
            Some(vec![faceted, related, faceted]),
            Some(vec![other, project]),
        ];
        let texts = |list: &[&str]| {
            Some(
                list.iter()
                    .map(|text| text.to_string())
                    .collect::<BTreeSet<_>>(),
            )
        };
        let rest = [
            (false, None, BTreeMap::new(), None, None),
            (
                true,
                Some(3),
                [(id(30), 7), (id(99), 9)].into(),
                texts(&[]),
                texts(&["m", "x"]),
            ),
            (
                false,
                Some(1),
                [(id(30), 900), (id(31), 0)].into(),
                texts(&["a", "z"]),
                texts(&[]),
            ),
        ];
        let mut made = Vec::new();
        for allowed_verbs in &names {
            for allowed_places in &wheres {
                for (propose_only, band, lines, skills, models) in &rest {
                    made.push(FacetGrantCeiling {
                        allowed_verbs: allowed_verbs.clone(),
                        allowed_places: allowed_places.clone(),
                        propose_only: *propose_only,
                        max_exposure_band: *band,
                        line_maxima: lines.clone(),
                        allowed_skills: skills.clone(),
                        allowed_models: models.clone(),
                    });
                }
            }
        }
        made
    }

    #[test]
    fn the_meet_of_ceilings_is_a_lattice_and_narrowing_twice_is_narrowing_by_the_meet() {
        let (all, live) = (ceilings(), live());
        for a in &all {
            assert_eq!(a.meet(a), a.canonical());
            assert_eq!(a.meet(&FacetGrantCeiling::default()), a.canonical());
            for b in &all {
                let both = a.meet(b);
                assert_eq!(both, b.meet(a));
                let once = a.narrow_live(&live);
                let again = LiveCoreAuthority {
                    person: once.person,
                    verbs: once.verbs,
                    places: once.places,
                    propose_only: once.propose_only,
                    exposure_band: once.exposure_band,
                    line_maxima: once.line_maxima,
                    skills: once.skills,
                    models: once.models,
                };
                let twice = b.narrow_live(&again);
                assert_eq!(both.narrow_live(&live), twice);
                assert!(twice.is_within(&live) && twice.is_within(&again));
                for c in all.iter().step_by(7) {
                    assert_eq!(both.meet(c), a.meet(&b.meet(c)));
                }
            }
        }
    }

    #[test]
    fn a_narrowed_place_is_allowed_exactly_when_both_allow_it() {
        let live = live();
        for ceiling in ceilings() {
            let facet = ceiling.narrow_live(&live);
            for place in places() {
                let by_ceiling = ceiling
                    .allowed_places
                    .as_ref()
                    .is_none_or(|all| inside_any(&place, all));
                assert_eq!(
                    facet.allows_place(&place),
                    by_ceiling && inside_any(&place, &live.places)
                );
            }
        }
    }

    #[test]
    fn an_empty_set_denies_all_is_never_none_and_stays_so_when_stored() {
        let none = FacetGrantCeiling {
            allowed_verbs: Some([].into()),
            allowed_places: Some(vec![]),
            allowed_skills: Some([].into()),
            allowed_models: Some([].into()),
            ..FacetGrantCeiling::default()
        };
        let facet = none.narrow_live(&live());
        assert!(facet.verbs.is_empty() && facet.skills.is_empty() && facet.models.is_empty());
        assert!(places().iter().all(|place| !facet.allows_place(place)));
        assert_eq!(none.meet(&FacetGrantCeiling::default()), none);
        for ceiling in ceilings() {
            let bytes = postcard::to_allocvec(&ceiling).unwrap();
            assert_eq!(
                postcard::from_bytes::<FacetGrantCeiling>(&bytes).unwrap(),
                ceiling
            );
            let text = serde_json::to_string(&ceiling).unwrap();
            assert_eq!(
                serde_json::from_str::<FacetGrantCeiling>(&text).unwrap(),
                ceiling
            );
        }
    }

    #[test]
    fn redundant_places_leave_one_canonical_union() {
        let [world, project, faceted, related, other] = places();
        assert_eq!(
            canonical_places(&[faceted, world, project, world, related]),
            [world]
        );
        let mut apart = vec![project, related, other];
        apart.sort();
        assert_eq!(canonical_places(&[other, related, faceted, project]), apart);
        assert!(canonical_places(&[]).is_empty());
    }

    #[test]
    fn a_line_the_person_has_not_gives_a_facet_nothing() {
        let ceiling = FacetGrantCeiling {
            line_maxima: [(id(99), 50), (id(30), 7)].into(),
            ..Default::default()
        };
        let facet = ceiling.narrow_live(&live());
        assert_eq!(
            [id(30), id(31), id(99)].map(|line| facet.line_maximum(&line)),
            [7, 5, 0]
        );
    }

    #[test]
    fn each_mode_reads_and_writes_its_lanes_and_never_a_siblings() {
        use MemorySharingMode::*;
        let core = MemoryLane::Core { person: id(1) };
        let own = MemoryLane::FacetLocal {
            person: id(1),
            facet_key: facet_key(id(1), "lab"),
        };
        let others = [
            MemoryLane::FacetLocal {
                person: id(1),
                facet_key: facet_key(id(1), "daily"),
            },
            MemoryLane::Core { person: id(2) },
            MemoryLane::FacetLocal {
                person: id(2),
                facet_key: facet_key(id(1), "lab"),
            },
        ];
        for (mode, reads_core, target) in [
            (SharedCoreReadWrite, true, core),
            (SharedCoreReadOnlyLocalWrite, true, own),
            (IsolatedNotes, false, own),
        ] {
            let lanes = lab(mode);
            assert_eq!(
                (lanes.can_read(&core), lanes.can_read(&own)),
                (reads_core, true),
                "{mode:?}"
            );
            assert_eq!(lanes.write_target(), target);
            for lane in [core, own].iter().chain(&others) {
                assert_eq!(
                    lanes.allows_mutation(lane),
                    *lane == target,
                    "{mode:?} {lane:?}"
                );
            }
            assert!(others.iter().all(|lane| !lanes.can_read(lane)));
            assert_eq!(mode.as_str().parse(), Ok(mode));
            assert_eq!(serde_json::to_value(mode).unwrap(), mode.as_str());
        }
        assert_eq!("shared".parse::<MemorySharingMode>(), Err(NotASharingMode));
    }

    #[test]
    fn a_recall_stays_inside_its_base_and_never_admits_a_siblings_row() {
        let base = places()[1];
        let own = Place {
            facet: Axis::One(facet_key(id(1), "lab")),
            ..base
        };
        let sibling = Place {
            facet: Axis::One(facet_key(id(1), "daily")),
            ..base
        };
        for mode in MemorySharingMode::ALL {
            let lanes = lab(mode);
            let core = mode != MemorySharingMode::IsolatedNotes;
            let scope = lanes.recall_scope_places(&base);
            assert_eq!(scope, if core { vec![base, own] } else { vec![own] });
            assert!(scope.iter().all(|place| place.is_inside(&base)));
            assert_eq!(lanes.admits_row_place(&base, &base), core);
            assert!(lanes.admits_row_place(&base, &own));
            assert!(!lanes.admits_row_place(&base, &sibling));
            assert!(!lanes.admits_row_place(&base, &places()[4]));
            assert_eq!(lanes.recall_scope_places(&own), [own]);
            assert!(lanes.recall_scope_places(&sibling).is_empty());
        }
    }

    #[test]
    fn facet_ids_are_slugs_and_keys_are_apart() {
        for good in ["lab", "a", "0", "night-shift_2", &"a".repeat(32)] {
            assert!(is_facet_slug(good), "{good}");
        }
        for bad in [
            "",
            "Lab",
            "-lab",
            "_lab",
            "bad space",
            "a:b",
            "é",
            &"a".repeat(33),
        ] {
            assert!(!is_facet_slug(bad), "{bad}");
        }
        assert_eq!(facet_key(id(1), "lab"), facet_key(id(1), "lab"));
        assert_ne!(facet_key(id(1), "lab"), facet_key(id(1), "daily"));
        assert_ne!(facet_key(id(1), "lab"), facet_key(id(2), "lab"));
    }

    #[test]
    fn an_approval_covers_one_message_and_no_other() {
        use MessageWitnessFault as Fault;
        let approved = MessageWitnessEnvelope {
            actor: id(1),
            active_facet: Some(id(2)),
            destination_room: id(3),
            envelope_digest: id(4),
            is_visible: true,
            policy_revision: 5,
        };
        assert_eq!(verify_message_witness(&approved, &approved), Ok(()));
        for (sent, fault) in [
            (
                MessageWitnessEnvelope {
                    actor: id(9),
                    ..approved
                },
                Fault::Actor,
            ),
            (
                MessageWitnessEnvelope {
                    active_facet: None,
                    ..approved
                },
                Fault::ActiveFacet,
            ),
            (
                MessageWitnessEnvelope {
                    destination_room: id(9),
                    ..approved
                },
                Fault::DestinationRoom,
            ),
            (
                MessageWitnessEnvelope {
                    envelope_digest: id(9),
                    ..approved
                },
                Fault::EnvelopeDigest,
            ),
            (
                MessageWitnessEnvelope {
                    is_visible: false,
                    ..approved
                },
                Fault::Visibility,
            ),
            (
                MessageWitnessEnvelope {
                    policy_revision: 6,
                    ..approved
                },
                Fault::PolicyRevision,
            ),
        ] {
            assert_eq!(verify_message_witness(&approved, &sent), Err(fault));
        }
    }
}

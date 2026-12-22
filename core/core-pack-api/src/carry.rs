//! Carried calls (need G34, ruling G34-DECIDED-B; the design "Carried calls", parts a to e): a BRIDGE pack forwards a
//! call of the PROVED person who started its run, over a CARRY SESSION the Gate alone opens and ends. The forwarded
//! act is judged as that person's own direct call (their power, their holds and asks, their payer line); the bridge
//! adds no power and can only narrow. "Carried" in these names always means such a forward over a session.
//!
//! What a pack sees of it: the bridge declares [`CarryDecl`] (`Declaration::carries`); a step of its run calls
//! [`crate::CoreCalls::forward`] with a [`Narrowing`] and reads [`crate::CoreCalls::carry_session`]. A verb may mark
//! itself direct-only (`Declaration::direct_only`, read with [`crate::Declaration::is_direct_only`]): no forward and
//! no call nested inside a forward reaches it.

use crate::declaration::VerbPattern;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::scope::Place;
use core_rows::store::RowKey;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// One carry a bridge declares: the entry whose run or try forwards, the verbs it may forward, and in what kind of
/// life its session lives. The Gate opens a session for it ONLY in the commit of a call of `entry` whose proved actor
/// is a person, and binds that person, the bridge's pin, the run, the place and the targets in the session's row.
/// It can NOT name a caller, a key, a signer, a power, a payer or a place: it says only what the bridge may carry. A
/// target pattern never means "every verb" (`VerbPattern::Under` names one pack's verbs), never a direct-only verb
/// (refused at install and again at every forward), never another bridge's entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarryDecl {
    /// The bridge's own verb whose call opens the session (the verb a person calls to start the run).
    pub entry: Name,
    /// The verbs it may forward: exact verbs, or one pack's verbs (`VerbPattern::Under(pack)`).
    pub targets: Vec<VerbPattern>,
    /// Only reads are carried (LENS-N1): admitted only over read verbs, refused at a forward
    /// (`gate.carry_not_a_read`) when a target became a write by an upgrade.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    pub reads_only: bool,
    /// The life the session lives and ends with.
    pub live: CarryLive,
}

/// The life a carry session lives in: it ends, in the same commit, when that life ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CarryLive {
    /// The run of work the entry's call enqueued (need G4): the session ends when the run ends or is stopped.
    Run,
    /// One try of that work.
    Try,
    /// A seat's attachment (seat-attach, SEAT-1): built by the second run of the carried call; refused until then.
    Attachment,
}

/// The id of a carry session: minted by the Gate from the opening call's id, never taken from a body or an input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CarrySessionId(pub Id);

/// What a step narrows a forward to. The Gate INTERSECTS it with its session (a verb set with the session's targets;
/// a place must lie inside the session's place), so it can only narrow: an empty intersection is refused
/// `gate.carry_not_this_target`, a place outside `gate.carry_outside_place`.
/// It can NOT widen the targets or the place, name a caller, a payer or a session.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Narrowing {
    /// The verbs this forward may be one of; `None`: the session's targets.
    pub verbs: Option<BTreeSet<Name>>,
    /// The place the forward must lie inside; `None`: the session's place.
    pub place: Option<Place>,
}

/// Outer framing magic for [`RunCut::frame`]. Its leading byte (`0xFC`) cannot begin a postcard
/// `Option<Place>` (`0x00` or `0x01`), so legacy [`crate::body::ActInput`] bytes never collide.
const RUN_CUT_TAG: u8 = 0xFC;
const RUN_CUT_MAGIC: [u8; 4] = [RUN_CUT_TAG, b'R', b'C', 0x01];

/// Target constraint for one write verb under a [`RunCut`] proposal-only rule.
///
/// Intersecting two distinct subjects yields [`ProposalTarget::Empty`], which admits no row
/// (never widens and never reverts to unrestricted).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProposalTarget {
    /// Only invocations targeting this exact canonical row are admitted, and only as proposals.
    Row(RowKey),
    /// Disjoint target constraints intersected to empty: no invocation of this verb is admitted.
    Empty,
}

impl ProposalTarget {
    /// Intersects two target constraints for the same verb.
    pub fn meet(&self, other: &ProposalTarget) -> ProposalTarget {
        match (self, other) {
            (ProposalTarget::Row(a), ProposalTarget::Row(b)) if a == b => {
                ProposalTarget::Row(a.clone())
            }
            _ => ProposalTarget::Empty,
        }
    }

    /// True when `row` satisfies this target constraint.
    pub fn allows_row(&self, row: &RowKey) -> bool {
        matches!(self, ProposalTarget::Row(expected) if expected == row)
    }

    /// The single admitted target row, or `None` when intersected to [`ProposalTarget::Empty`].
    pub fn row(&self) -> Option<&RowKey> {
        match self {
            ProposalTarget::Row(row) => Some(row),
            ProposalTarget::Empty => None,
        }
    }
}

/// Proposal-only write constraints carried inside a [`RunCut`].
///
/// Terms union across layers (`all_writes` ORs; per-verb keys union), while target constraints
/// for the same verb intersect via [`ProposalTarget::meet`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunProposals {
    /// When true, every otherwise allowed write in the run (and descendants) waits as a proposal.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    pub all_writes: bool,
    /// Per-verb proposal-only rules, each bound to a canonical target row (or `Empty` after
    /// disjoint intersection). Never adds a verb to [`RunCut::verbs`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub verbs: BTreeMap<Name, ProposalTarget>,
}

impl RunProposals {
    /// True when no proposal constraint is set.
    pub fn is_empty(&self) -> bool {
        !self.all_writes && self.verbs.is_empty()
    }

    /// True when `verb` (if a write) is forced to wait as a proposal by these terms.
    pub fn forces_proposal(&self, verb: &Name) -> bool {
        self.all_writes || self.verbs.contains_key(verb)
    }

    /// The target constraint bound to `verb`, if any.
    pub fn target_for(&self, verb: &Name) -> Option<&ProposalTarget> {
        self.verbs.get(verb)
    }

    /// True when `row` satisfies any per-verb target constraint on `verb`.
    pub fn allows_target(&self, verb: &Name, row: &RowKey) -> bool {
        self.verbs
            .get(verb)
            .is_none_or(|target| target.allows_row(row))
    }

    /// Combines two proposal constraint sets across layers: terms union, per-verb target
    /// constraints intersect.
    pub fn meet(&self, other: &RunProposals) -> RunProposals {
        let mut verbs = self.verbs.clone();
        for (verb, target) in &other.verbs {
            verbs
                .entry(verb.clone())
                .and_modify(|existing| *existing = existing.meet(target))
                .or_insert_with(|| target.clone());
        }
        RunProposals {
            all_writes: self.all_writes || other.all_writes,
            verbs,
        }
    }
}

/// Optional restriction wrapped around a declared Run entry's [`crate::body::ActInput`] for
/// `Gate::call`: exact allowed verbs, a union of allowed places, and/or proposal-only write rules.
///
/// Absence (`None`) of an axis adds no restriction on that axis; an explicit empty set (`Some(empty)`)
/// admits nothing on that axis. Within `places`, membership is OR via [`Place::is_inside`] on all
/// four axes; between layers, restrictions combine with AND ([`RunCut::meet`]), where an empty
/// intersection stays `Some(empty)` and never reverts to `None`, proposal terms union across
/// layers, and per-verb proposal target constraints intersect.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunCut {
    /// Exact allowed verb names; `None` adds no verb restriction, `Some(empty)` allows no verb.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verbs: Option<BTreeSet<Name>>,
    /// Allowed union of places (matched by `Place::is_inside` on all axes); `None` adds no place
    /// restriction, `Some(empty)` allows no place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub places: Option<BTreeSet<Place>>,
    /// Proposal-only write constraints; omitted from canonical bytes when empty so R-only frames
    /// keep their exact bytes.
    #[serde(default, skip_serializing_if = "RunProposals::is_empty")]
    pub proposals: RunProposals,
}

impl RunCut {
    /// Wraps an otherwise standard [`crate::body::ActInput`] for `Gate::call` with a distinct
    /// length-checked outer envelope carrying this cut.
    pub fn frame(&self, entry: &crate::body::ActInput) -> Vec<u8> {
        let cut_bytes = core_rows::form::encode(self)
            .expect("a run cut encodes in canonical form: plain names and places");
        let entry_bytes = entry.encode();
        let cut_len = u32::try_from(cut_bytes.len()).expect("run cut length fits in u32");
        let entry_len = u32::try_from(entry_bytes.len()).expect("entry frame length fits in u32");
        let mut out = Vec::with_capacity(12 + cut_bytes.len() + entry_bytes.len());
        out.extend_from_slice(&RUN_CUT_MAGIC);
        out.extend_from_slice(&cut_len.to_be_bytes());
        out.extend_from_slice(&cut_bytes);
        out.extend_from_slice(&entry_len.to_be_bytes());
        out.extend_from_slice(&entry_bytes);
        out
    }

    /// True when `bytes` begins with the outer run-cut wrapper tag (valid or malformed).
    pub fn is_framed(bytes: &[u8]) -> bool {
        bytes.first() == Some(&RUN_CUT_TAG)
    }

    /// Parses a run-cut envelope. Returns `Ok(None)` for unwrapped bytes, `Ok(Some((cut, inner)))`
    /// for a valid length-checked wrapper around a complete legacy [`crate::body::ActInput`], and
    /// `Err(pack.input_frame)` for malformed, truncated, trailing, or duplicate wrappers.
    pub fn unframe(
        bytes: &[u8],
    ) -> Result<Option<(RunCut, Vec<u8>)>, core_base::register::Refusal> {
        if !Self::is_framed(bytes) {
            return Ok(None);
        }
        let (cut_bytes, entry_bytes) = split_run_cut_frame(bytes)?;
        if Self::is_framed(entry_bytes) {
            return Err(bad_cut_frame("duplicate run cut wrapper"));
        }
        let cut: RunCut =
            core_rows::form::decode(cut_bytes).map_err(|_| bad_cut_frame("invalid cut payload"))?;
        let (_, rest) = postcard::take_from_bytes::<crate::body::ActInput>(entry_bytes)
            .map_err(|_| bad_cut_frame("invalid inner act input"))?;
        if !rest.is_empty() {
            return Err(bad_cut_frame("trailing bytes in inner act input"));
        }
        Ok(Some((cut, entry_bytes.to_vec())))
    }

    /// True when `verb` is permitted by this cut's verb axis.
    pub fn allows_verb(&self, verb: &Name) -> bool {
        self.verbs
            .as_ref()
            .is_none_or(|allowed| allowed.contains(verb))
    }

    /// True when `place` sits inside at least one allowed place (on all four axes via `is_inside`).
    pub fn allows_place(&self, place: &Place) -> bool {
        self.places
            .as_ref()
            .is_none_or(|allowed| allowed.iter().any(|outer| place.is_inside(outer)))
    }

    /// Marks every otherwise allowed write in this run (and its descendants) as proposal-only.
    /// Never adds a verb or widens places; reads remain reads.
    pub fn propose_writes(mut self) -> Self {
        self.proposals.all_writes = true;
        self
    }

    /// Marks every invocation of `verb` as proposal-only and restricts it to the canonical row
    /// `subject`. Never adds `verb` to `self.verbs`. Calling this twice for the same `verb` with
    /// distinct subjects intersects the target constraint to [`ProposalTarget::Empty`].
    pub fn propose_only(mut self, verb: Name, subject: RowKey) -> Self {
        let next = ProposalTarget::Row(subject);
        self.proposals
            .verbs
            .entry(verb)
            .and_modify(|existing| *existing = existing.meet(&next))
            .or_insert(next);
        self
    }

    /// Intersects two run cuts (AND between layers). An empty intersection stays `Some(empty)`.
    /// Proposal terms union across layers while per-verb target constraints intersect.
    pub fn meet(&self, other: &RunCut) -> RunCut {
        let verbs = match (&self.verbs, &other.verbs) {
            (None, None) => None,
            (Some(a), None) => Some(a.clone()),
            (None, Some(b)) => Some(b.clone()),
            (Some(a), Some(b)) => Some(a.intersection(b).cloned().collect()),
        };
        let places = match (&self.places, &other.places) {
            (None, None) => None,
            (Some(a), None) => Some(a.clone()),
            (None, Some(b)) => Some(b.clone()),
            (Some(a), Some(b)) => Some(meet_place_unions(a, b)),
        };
        let proposals = self.proposals.meet(&other.proposals);
        RunCut {
            verbs,
            places,
            proposals,
        }
    }
}

fn bad_cut_frame(why: &str) -> core_base::register::Refusal {
    core_base::register::Refusal::new(
        crate::words::INPUT_FRAME,
        format!("malformed run cut frame: {why}"),
    )
}

fn split_run_cut_frame(bytes: &[u8]) -> Result<(&[u8], &[u8]), core_base::register::Refusal> {
    if bytes.len() < 12 || bytes[..4] != RUN_CUT_MAGIC {
        return Err(bad_cut_frame("bad header"));
    }
    let cut_len = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let cut_end = 8usize
        .checked_add(cut_len)
        .ok_or_else(|| bad_cut_frame("cut length overflow"))?;
    let entry_len_end = cut_end
        .checked_add(4)
        .ok_or_else(|| bad_cut_frame("entry length overflow"))?;
    if entry_len_end > bytes.len() {
        return Err(bad_cut_frame("truncated cut payload"));
    }
    let entry_len = u32::from_be_bytes([
        bytes[cut_end],
        bytes[cut_end + 1],
        bytes[cut_end + 2],
        bytes[cut_end + 3],
    ]) as usize;
    let total = entry_len_end
        .checked_add(entry_len)
        .ok_or_else(|| bad_cut_frame("total length overflow"))?;
    if total != bytes.len() {
        return Err(bad_cut_frame("length mismatch or trailing bytes"));
    }
    Ok((&bytes[8..cut_end], &bytes[entry_len_end..total]))
}

fn meet_place_unions(a: &BTreeSet<Place>, b: &BTreeSet<Place>) -> BTreeSet<Place> {
    let mut raw = BTreeSet::new();
    for pa in a {
        for pb in b {
            if let Some(m) = pa.stricter(pb) {
                raw.insert(m);
            }
        }
    }
    raw.iter()
        .copied()
        .filter(|p| !raw.iter().any(|q| q != p && p.is_inside(q)))
        .collect()
}

#[cfg(test)]
mod run_cut_tests {
    use super::*;
    use crate::body::ActInput;
    use core_base::fingerprint::{Id, Purpose};
    use core_rows::scope::Axis;

    fn place(world: &[u8], proj: Option<&[u8]>) -> Place {
        let p = Purpose::new("test.run_cut");
        Place {
            world: Id::of(p, &[world]),
            facet: Axis::Whole,
            relationship: Axis::Whole,
            project: proj.map_or(Axis::Whole, |k| Axis::One(Id::of(p, &[k]))),
        }
    }

    #[test]
    fn frame_round_trip_and_rejects_malformed() {
        let entry = ActInput {
            args: b"hello".to_vec(),
            ..ActInput::default()
        };
        let cut = RunCut {
            verbs: Some(BTreeSet::from([Name::new("notes.read")])),
            places: Some(BTreeSet::from([place(b"w1", Some(b"p1"))])),
            ..RunCut::default()
        };
        let framed = cut.frame(&entry);
        assert!(RunCut::is_framed(&framed));
        let (got, inner) = RunCut::unframe(&framed).unwrap().unwrap();
        assert_eq!(got, cut);
        assert_eq!(inner, entry.encode());
        assert_eq!(RunCut::unframe(&entry.encode()).unwrap(), None);

        let mut trailing = framed.clone();
        trailing.push(0);
        assert!(RunCut::unframe(&trailing).is_err());
        assert!(RunCut::unframe(&framed[..framed.len() - 1]).is_err());
        assert!(RunCut::unframe(&[RUN_CUT_TAG]).is_err());

        let inner_framed = cut.frame(&ActInput::default());
        let cut_bytes = core_rows::form::encode(&cut).unwrap();
        let mut dup = Vec::new();
        dup.extend_from_slice(&RUN_CUT_MAGIC);
        dup.extend_from_slice(&(cut_bytes.len() as u32).to_be_bytes());
        dup.extend_from_slice(&cut_bytes);
        dup.extend_from_slice(&(inner_framed.len() as u32).to_be_bytes());
        dup.extend_from_slice(&inner_framed);
        assert!(RunCut::unframe(&dup).is_err());
    }

    #[test]
    fn run_cut_meet_lattice_laws_and_multiaxis_inside() {
        let w1 = Id::of(Purpose::new("test.world"), &[b"w1"]);
        let w2 = Id::of(Purpose::new("test.world"), &[b"w2"]);
        let f1 = Id::of(Purpose::new("test.facet"), &[b"f1"]);
        let f2 = Id::of(Purpose::new("test.facet"), &[b"f2"]);
        let r1 = Id::of(Purpose::new("test.rel"), &[b"r1"]);
        let p1 = Id::of(Purpose::new("test.proj"), &[b"p1"]);
        let p2 = Id::of(Purpose::new("test.proj"), &[b"p2"]);

        let whole_w1 = Place::whole_world(w1);
        let proj_p1 = Place {
            world: w1,
            facet: Axis::Whole,
            relationship: Axis::Whole,
            project: Axis::One(p1),
        };
        let proj_p1_f1 = Place {
            world: w1,
            facet: Axis::One(f1),
            relationship: Axis::Whole,
            project: Axis::One(p1),
        };
        let proj_p1_f2 = Place {
            world: w1,
            facet: Axis::One(f2),
            relationship: Axis::Whole,
            project: Axis::One(p1),
        };
        let proj_p1_r1 = Place {
            world: w1,
            facet: Axis::Whole,
            relationship: Axis::One(r1),
            project: Axis::One(p1),
        };
        let proj_p2 = Place {
            world: w1,
            facet: Axis::Whole,
            relationship: Axis::Whole,
            project: Axis::One(p2),
        };
        let whole_w2 = Place::whole_world(w2);

        let all_places = [
            whole_w1, proj_p1, proj_p1_f1, proj_p1_f2, proj_p1_r1, proj_p2, whole_w2,
        ];
        let v_a = Name::new("t.a");
        let v_b = Name::new("t.b");
        let v_c = Name::new("t.c");
        let all_verbs = [v_a.clone(), v_b.clone(), v_c.clone()];

        let verb_choices: Vec<Option<BTreeSet<Name>>> = vec![
            None,
            Some(BTreeSet::new()),
            Some(BTreeSet::from([v_a.clone()])),
            Some(BTreeSet::from([v_b.clone()])),
            Some(BTreeSet::from([v_a.clone(), v_b.clone()])),
        ];
        let place_choices: Vec<Option<BTreeSet<Place>>> = vec![
            None,
            Some(BTreeSet::new()),
            Some(BTreeSet::from([whole_w1])),
            Some(BTreeSet::from([proj_p1])),
            Some(BTreeSet::from([proj_p1_f1])),
            Some(BTreeSet::from([proj_p1_f1, proj_p2])),
            Some(BTreeSet::from([proj_p1_r1, whole_w2])),
        ];

        let mut samples = Vec::new();
        for vs in &verb_choices {
            for ps in &place_choices {
                samples.push(RunCut {
                    verbs: vs.clone(),
                    places: ps.clone(),
                    ..RunCut::default()
                });
            }
        }
        let top = RunCut::default();
        let bottom = RunCut {
            verbs: Some(BTreeSet::new()),
            places: Some(BTreeSet::new()),
            ..RunCut::default()
        };

        for a in &samples {
            assert_eq!(a.meet(&top), *a);
            assert_eq!(top.meet(a), *a);
            assert_eq!(a.meet(&bottom), bottom);
            assert_eq!(bottom.meet(a), bottom);
            for v in &all_verbs {
                assert_eq!(a.meet(a).allows_verb(v), a.allows_verb(v));
            }
            for pl in &all_places {
                assert_eq!(a.meet(a).allows_place(pl), a.allows_place(pl));
            }
        }

        for a in &samples {
            for b in &samples {
                let ab = a.meet(b);
                let ba = b.meet(a);
                for v in &all_verbs {
                    let expected = a.allows_verb(v) && b.allows_verb(v);
                    assert_eq!(ab.allows_verb(v), expected);
                    assert_eq!(ba.allows_verb(v), expected);
                }
                for pl in &all_places {
                    let expected = a.allows_place(pl) && b.allows_place(pl);
                    assert_eq!(ab.allows_place(pl), expected);
                    assert_eq!(ba.allows_place(pl), expected);
                }
            }
        }

        let entry = ActInput {
            place: Some(proj_p1_f1),
            args: b"payload-bytes".to_vec(),
            ..ActInput::default()
        };
        let plain = entry.encode();
        assert!(!RunCut::is_framed(&plain));
        assert_eq!(RunCut::unframe(&plain).expect("unwrapped is None"), None);
        for a in &samples {
            let framed = a.frame(&entry);
            assert!(RunCut::is_framed(&framed));
            let (dec_cut, dec_inner) = RunCut::unframe(&framed).expect("valid").expect("some");
            assert_eq!(dec_cut, *a);
            assert_eq!(dec_inner, plain);

            for cut_len in 4..framed.len() {
                assert!(RunCut::unframe(&framed[..cut_len]).is_err());
            }
            let mut trailing = framed.clone();
            trailing.push(0);
            assert!(RunCut::unframe(&trailing).is_err());
            let mut dbl = RUN_CUT_MAGIC.to_vec();
            let cut_bytes = core_rows::form::encode(a).expect("cut encodes");
            dbl.extend_from_slice(&(cut_bytes.len() as u32).to_be_bytes());
            dbl.extend_from_slice(&cut_bytes);
            dbl.extend_from_slice(&(framed.len() as u32).to_be_bytes());
            dbl.extend_from_slice(&framed);
            assert!(RunCut::unframe(&dbl).is_err());
        }
    }

    #[test]
    fn meet_preserves_empty_and_checks_all_axes() {
        let w1 = place(b"w1", None);
        let p1 = place(b"w1", Some(b"p1"));
        let p2 = place(b"w1", Some(b"p2"));
        let a = RunCut {
            verbs: Some(BTreeSet::from([Name::new("a.x")])),
            places: Some(BTreeSet::from([p1])),
            ..RunCut::default()
        };
        let b = RunCut {
            verbs: Some(BTreeSet::from([Name::new("a.y")])),
            places: Some(BTreeSet::from([p2])),
            ..RunCut::default()
        };
        let m = a.meet(&b);
        assert_eq!(m.verbs, Some(BTreeSet::new()));
        assert_eq!(m.places, Some(BTreeSet::new()));
        assert!(!m.allows_verb(&Name::new("a.x")));
        assert!(!m.allows_place(&p1));
        assert!(!m.allows_place(&w1));

        let wide = RunCut {
            verbs: None,
            places: Some(BTreeSet::from([w1])),
            ..RunCut::default()
        };
        let narrow = wide.meet(&a);
        assert!(narrow.allows_place(&p1));
        assert!(!narrow.allows_place(&w1));
        assert!(!narrow.allows_place(&p2));
    }

    #[test]
    fn r_only_frame_bytes_match_legacy_two_field_encoding() {
        #[derive(Serialize, Deserialize)]
        struct LegacyRunCut {
            #[serde(default, skip_serializing_if = "Option::is_none")]
            verbs: Option<BTreeSet<Name>>,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            places: Option<BTreeSet<Place>>,
        }

        let entry = ActInput {
            place: Some(place(b"w1", Some(b"p1"))),
            args: b"payload".to_vec(),
            ..ActInput::default()
        };
        let cases = [
            (None, None),
            (Some(BTreeSet::from([Name::new("notes.read")])), None),
            (None, Some(BTreeSet::from([place(b"w1", Some(b"p1"))]))),
            (
                Some(BTreeSet::from([Name::new("notes.read")])),
                Some(BTreeSet::from([place(b"w1", Some(b"p1"))])),
            ),
        ];
        for (verbs, places) in cases {
            let cut = RunCut {
                verbs: verbs.clone(),
                places: places.clone(),
                ..RunCut::default()
            };
            let legacy = LegacyRunCut { verbs, places };
            let legacy_cut_bytes = core_rows::form::encode(&legacy).expect("legacy encodes");
            let entry_bytes = entry.encode();
            let mut expected = Vec::new();
            expected.extend_from_slice(&RUN_CUT_MAGIC);
            expected.extend_from_slice(&(legacy_cut_bytes.len() as u32).to_be_bytes());
            expected.extend_from_slice(&legacy_cut_bytes);
            expected.extend_from_slice(&(entry_bytes.len() as u32).to_be_bytes());
            expected.extend_from_slice(&entry_bytes);

            let actual = cut.frame(&entry);
            assert_eq!(actual, expected, "R-only frame bytes must stay identical");
            let (decoded, inner) = RunCut::unframe(&expected).unwrap().unwrap();
            assert_eq!(decoded, cut);
            assert!(decoded.proposals.is_empty());
            assert_eq!(inner, entry_bytes);
        }
    }

    #[test]
    fn proposals_meet_unions_terms_intersects_targets_and_never_adds_verb() {
        let archive = Name::new("memory.archive");
        let other = Name::new("notes.write");
        let row_a = RowKey::new(Name::new("memory.entity"), b"row-a".to_vec());
        let row_b = RowKey::new(Name::new("memory.entity"), b"row-b".to_vec());

        let restricted = RunCut {
            verbs: Some(BTreeSet::from([other.clone()])),
            ..RunCut::default()
        }
        .propose_only(archive.clone(), row_a.clone());
        assert!(!restricted.allows_verb(&archive));
        assert!(restricted.allows_verb(&other));
        assert!(restricted.proposals.forces_proposal(&archive));
        assert!(!restricted.proposals.forces_proposal(&other));

        let all_w = RunCut::default().propose_writes();
        let only_a = RunCut::default().propose_only(archive.clone(), row_a.clone());
        let only_b = RunCut::default().propose_only(archive.clone(), row_b.clone());
        let only_other_a = RunCut::default().propose_only(other.clone(), row_a.clone());

        let combined = all_w.meet(&only_a);
        assert!(combined.proposals.all_writes);
        assert_eq!(
            combined.proposals.target_for(&archive),
            Some(&ProposalTarget::Row(row_a.clone()))
        );
        assert_eq!(only_a.meet(&all_w), combined);
        assert_eq!(combined.meet(&combined), combined);

        let union_verbs = only_a.meet(&only_other_a);
        assert!(union_verbs.proposals.forces_proposal(&archive));
        assert!(union_verbs.proposals.forces_proposal(&other));
        assert!(union_verbs.proposals.allows_target(&archive, &row_a));
        assert!(!union_verbs.proposals.allows_target(&archive, &row_b));
        assert!(union_verbs.proposals.allows_target(&other, &row_a));

        let disjoint = only_a.meet(&only_b);
        assert!(disjoint.proposals.forces_proposal(&archive));
        assert_eq!(
            disjoint.proposals.target_for(&archive),
            Some(&ProposalTarget::Empty)
        );
        assert!(!disjoint.proposals.allows_target(&archive, &row_a));
        assert!(!disjoint.proposals.allows_target(&archive, &row_b));
        assert_eq!(disjoint.meet(&only_a), disjoint);

        let entry = ActInput {
            args: b"run-payload".to_vec(),
            ..ActInput::default()
        };
        for sample in [all_w, only_a, combined, disjoint] {
            let framed = sample.frame(&entry);
            let (decoded, inner) = RunCut::unframe(&framed).unwrap().unwrap();
            assert_eq!(decoded, sample);
            assert_eq!(inner, entry.encode());
        }
    }
}

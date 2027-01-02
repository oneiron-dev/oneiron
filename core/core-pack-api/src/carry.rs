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

/// A facet's ceiling narrows the authority of its person as a [`RunCut`] narrows a run's.
#[path = "facet_policy.rs"]
pub mod facet_policy;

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
        if self == other { self.clone() } else { Self::Empty }
    }

    /// True when `row` satisfies this target constraint.
    pub fn allows_row(&self, row: &RowKey) -> bool {
        self.row() == Some(row)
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
        self.target_for(verb).is_none_or(|target| target.allows_row(row))
    }

    /// Combines two proposal constraint sets across layers: terms union, per-verb target
    /// constraints intersect.
    pub fn meet(&self, other: &RunProposals) -> RunProposals {
        let mut combined = self.clone();
        combined.all_writes |= other.all_writes;
        for (verb, target) in &other.verbs {
            combined.restrict(verb.clone(), target.clone());
        }
        combined
    }

    fn restrict(&mut self, verb: Name, target: ProposalTarget) {
        self.verbs
            .entry(verb)
            .and_modify(|existing| *existing = existing.meet(&target))
            .or_insert(target);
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
        self.proposals.restrict(verb, ProposalTarget::Row(subject));
        self
    }

    /// Intersects two run cuts (AND between layers). An empty intersection stays `Some(empty)`.
    /// Proposal terms union across layers while per-verb target constraints intersect.
    pub fn meet(&self, other: &RunCut) -> RunCut {
        fn axis<T: Clone>(a: &Option<T>, b: &Option<T>, both: impl FnOnce(&T, &T) -> T) -> Option<T> {
            match (a, b) {
                (Some(a), Some(b)) => Some(both(a, b)),
                _ => a.as_ref().or(b.as_ref()).cloned(),
            }
        }
        RunCut {
            verbs: axis(&self.verbs, &other.verbs, |a, b| a & b),
            places: axis(&self.places, &other.places, meet_place_unions),
            proposals: self.proposals.meet(&other.proposals),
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
    use crate::carry::{ProposalTarget, RunCut};
    use crate::{ActInput, words};
    use core_base::fingerprint::{Id, Purpose};
    use core_base::register::Name;
    use core_rows::scope::{Axis::One, Place};
    use core_rows::store::RowKey;
    use std::collections::BTreeSet;

    const A: Name = Name::new("memory.archive");
    const B: Name = Name::new("notes.write");
    const C: Name = Name::new("notes.read");

    fn check_frame(cut: &RunCut, entry: &ActInput) {
        #[derive(serde::Serialize)]
        struct Legacy<'a> {
            #[serde(skip_serializing_if = "Option::is_none")]
            verbs: &'a Option<BTreeSet<Name>>,
            #[serde(skip_serializing_if = "Option::is_none")]
            places: &'a Option<BTreeSet<Place>>,
        }
        let plain = entry.encode();
        let framed = cut.frame(entry);
        assert!(RunCut::is_framed(&framed));
        assert_eq!(RunCut::unframe(&framed).unwrap(), Some((cut.clone(), plain.clone())));

        let payload = if cut.proposals == Default::default() {
            assert!(cut.proposals.is_empty());
            core_rows::form::encode(&Legacy { verbs: &cut.verbs, places: &cut.places }).unwrap()
        } else {
            core_rows::form::encode(cut).unwrap()
        };
        let wrap = |inner: &[u8]| {
            let mut frame = b"\xfcRC\x01".to_vec();
            for part in [payload.as_slice(), inner] {
                frame.extend_from_slice(&(part.len() as u32).to_be_bytes());
                frame.extend_from_slice(part);
            }
            frame
        };
        assert_eq!(framed, wrap(&plain));
        let malformed = |bytes: &[u8]| assert_eq!(RunCut::unframe(bytes).unwrap_err().word, words::INPUT_FRAME);
        for end in 1..framed.len() {
            malformed(&framed[..end]);
        }
        malformed(&wrap(&framed));
        malformed(&wrap(&[]));
        // A single zero after a legacy entry is the optional deadline's None tag.
        let explicit_none = [&plain[..], &[0]].concat();
        assert_eq!(RunCut::unframe(&wrap(&explicit_none)), Ok(Some((cut.clone(), explicit_none))));
        malformed(&wrap(&[&plain[..], &[0, 0]].concat()));
        malformed(&wrap(&[&plain[..], &[2]].concat()));
        malformed(&[&framed[..], &[0]].concat());
    }

    #[test]
    fn run_cut_meet_lattice_laws_and_multiaxis_inside() {
        let id = |n: u8| Id::of(Purpose::new("test.run_cut"), &[&[n]]);
        let w = Place::whole_world(id(0));
        let p = Place { project: One(id(1)), ..w };
        let f = Place { facet: One(id(2)), ..p };
        let r = Place { relationship: One(id(3)), ..p };
        let both = Place { facet: f.facet, ..r };
        let p2 = Place { project: One(id(4)), ..w };
        let f2 = Place { facet: One(id(5)), ..p };
        let r2 = Place { relationship: One(id(6)), ..f };
        let w2 = Place::whole_world(id(7));
        let elsewhere = Place { world: w2.world, ..both };
        let all = [w, p, f, r, both, p2, f2, r2, w2, elsewhere];

        let entry = ActInput { place: Some(f), args: b"payload".to_vec(), ..ActInput::default() };
        assert!(!RunCut::is_framed(&entry.encode()));
        assert_eq!(RunCut::unframe(&entry.encode()), Ok(None));

        // The second column names the exact witnesses. Only `both` satisfies both compound cuts.
        let places = [
            (None, all.to_vec()),
            (Some([].into()), vec![]),
            (Some([w].into()), vec![w, p, f, r, both, p2, f2, r2]),
            (Some([p].into()), vec![p, f, r, both, f2, r2]),
            (Some([p2].into()), vec![p2]),
            (Some([f].into()), vec![f, both, r2]),
            (Some([f, p2].into()), vec![f, both, r2, p2]),
            (Some([r, w2].into()), vec![r, both, w2, elsewhere]),
        ];
        let mut samples = Vec::new();
        for (verbs, names) in [
            (None, vec![A, B, C]),
            (Some([].into()), vec![]),
            (Some([A].into()), vec![A]),
            (Some([B].into()), vec![B]),
            (Some([A, B].into()), vec![A, B]),
        ] {
            for (axis, inside) in &places {
                let cut = RunCut { verbs: verbs.clone(), places: axis.clone(), ..RunCut::default() };
                check_frame(&cut, &entry);
                samples.push((cut, names.clone(), inside));
            }
        }
        let top = RunCut::default();
        let bottom = RunCut { verbs: Some([].into()), places: Some([].into()), ..top.clone() };
        for (a, names, inside) in &samples {
            assert_eq!(a.meet(a), *a);
            assert_eq!(a.meet(&top), *a);
            assert_eq!(top.meet(a), *a);
            assert_eq!(a.meet(&bottom), bottom);
            assert_eq!(bottom.meet(a), bottom);
            for (b, others, there) in &samples {
                let meet = a.meet(b);
                assert_eq!(meet, b.meet(a));
                if names.iter().all(|v| !others.contains(v)) && inside.iter().all(|p| !there.contains(p)) {
                    assert_eq!(meet, bottom);
                }
                for verb in [A, B, C] {
                    assert_eq!(meet.allows_verb(&verb), names.contains(&verb) && others.contains(&verb));
                }
                for place in all {
                    assert_eq!(meet.allows_place(&place), inside.contains(&place) && there.contains(&place));
                }
            }
        }
    }

    #[test]
    fn proposals_meet_unions_terms_intersects_targets_and_never_adds_verb() {
        let row = |k: u8| RowKey::new(Name::new("memory.entity"), vec![k]);
        let only = RunCut::default().propose_only(A, row(1));
        let restricted = RunCut { verbs: Some([B].into()), ..only.clone() };
        assert!(!restricted.allows_verb(&A));
        assert!(restricted.allows_verb(&B));
        assert!(restricted.proposals.forces_proposal(&A));
        assert!(!restricted.proposals.forces_proposal(&B));

        let all = RunCut::default().propose_writes();
        let both = all.meet(&only);
        assert!(both.proposals.all_writes && both.proposals.forces_proposal(&C));
        assert_eq!(both.proposals.target_for(&A), Some(&ProposalTarget::Row(row(1))));
        assert_eq!(only.meet(&all), both);
        let union = only.meet(&RunCut::default().propose_only(B, row(1)));
        for verb in [A, B] {
            assert!(union.proposals.forces_proposal(&verb));
            assert!(union.proposals.allows_target(&verb, &row(1)));
            assert!(!union.proposals.allows_target(&verb, &row(2)));
        }

        let none = only.meet(&RunCut::default().propose_only(A, row(2)));
        assert_eq!(none, only.clone().propose_only(A, row(2)));
        assert!(none.proposals.forces_proposal(&A));
        assert_eq!(none.proposals.target_for(&A), Some(&ProposalTarget::Empty));
        for key in [1, 2] {
            assert!(!none.proposals.allows_target(&A, &row(key)));
        }
        assert_eq!(none.meet(&only), none);
        let entry = ActInput { args: b"run".to_vec(), ..ActInput::default() };
        assert_eq!(RunCut::unframe(&entry.encode()), Ok(None));
        for cut in [all, only, both, union, none, restricted] {
            assert_eq!(cut.meet(&cut), cut);
            check_frame(&cut, &entry);
        }
    }
}

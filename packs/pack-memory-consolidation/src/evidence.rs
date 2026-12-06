// PORTED FROM crates/oneiron/src/dreamer_consolidation/conflict.rs @ fc850abbb26
// (lines 26 to 300: the candidate buckets, a child's citation and the collapse of siblings' evidence)
//! Children work on disjoint parts and return REFERENCES, not bytes, hashes or trust labels of their own; the
//! parent reads every citation itself and collapses them: siblings citing one stored (source, content hash) are
//! ONE signal, at the meet of their trust. And the buckets a round's candidates fall into: one per subject,
//! predicate root and place (a facet stays in the key: one person's two facets never merge; so does the
//! project: a consolidated claim never mixes scopes).

use crate::cohort::{key_parts, predicate_root};
use crate::trust::source_meet;
use core_pack_api::base::{Id, Purpose};
use core_pack_api::rows::memory::{EntityId, Source};
use core_pack_api::rows::scope::Place;
use std::collections::BTreeMap;

/// The purpose a bucket's id is made under.
pub const BUCKET_PURPOSE: Purpose = Purpose::new("consolidate.bucket");

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BucketKey {
    pub subject: EntityId,
    pub predicate_root: String,
    pub place: Place,
}

impl BucketKey {
    /// The core's fingerprint of the key.
    pub fn id(&self) -> Id {
        let parts = key_parts(self.subject, &self.predicate_root, &self.place);
        Id::of(BUCKET_PURPOSE, &parts.iter().map(Vec::as_slice).collect::<Vec<_>>())
    }
}

/// Groups candidates (subject, full predicate, place) into buckets by predicate root; buckets in key order,
/// indexes ascending.
pub fn plan_buckets(candidates: &[(EntityId, String, Place)]) -> Vec<(BucketKey, Vec<usize>)> {
    let mut buckets: BTreeMap<BucketKey, Vec<usize>> = BTreeMap::new();
    for (index, (subject, predicate, place)) in candidates.iter().enumerate() {
        let key = BucketKey { subject: *subject, predicate_root: predicate_root(predicate).to_owned(), place: *place };
        buckets.entry(key).or_default().push(index);
    }
    buckets.into_iter().collect()
}

/// A child's citation only: a turn by itself cites its whole stored words, a byte range narrows it, a claim id
/// names a stored claim (or note). No hash and no trust label crosses this boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct EvidenceRef {
    pub source: EntityId,
    pub claim: Option<EntityId>,
    pub byte_range: Option<(usize, usize)>,
}

/// What the parent found the cited source to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CitedKind {
    Turn,
    /// A stored claim or note.
    Claim,
    Other,
}

/// A citation's shape must match its source: a claim (or note) is cited whole by its own id; a turn by no
/// claim id. Anything else is refused before any byte is read.
pub fn citation_matches_source(citation: &EvidenceRef, kind: CitedKind) -> bool {
    match citation.claim {
        Some(claim) => claim == citation.source && citation.byte_range.is_none() && kind == CitedKind::Claim,
        None => kind == CitedKind::Turn,
    }
}

/// Evidence the parent verified from one snapshot: the source, the hash of the bytes it read, the trust.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VerifiedEvidence {
    pub source: EntityId,
    pub content_hash: [u8; 32],
    pub trust: Source,
}

/// Siblings' evidence collapsed: one entry per (source, content hash), ascending, at the meet of the trust of
/// every citation of it; and how many citations were folded into another.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CollapsedEvidence {
    pub independent: Vec<VerifiedEvidence>,
    pub duplicates_collapsed: u64,
}

pub fn collapse_verified_evidence(verified: Vec<VerifiedEvidence>) -> CollapsedEvidence {
    let mut independent: BTreeMap<(EntityId, [u8; 32]), VerifiedEvidence> = BTreeMap::new();
    let mut duplicates_collapsed = 0;
    for entry in verified {
        match independent.entry((entry.source, entry.content_hash)) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(entry);
            }
            std::collections::btree_map::Entry::Occupied(mut slot) => {
                duplicates_collapsed += 1;
                let kept = slot.get_mut();
                kept.trust = source_meet(kept.trust, entry.trust);
            }
        }
    }
    CollapsedEvidence { independent: independent.into_values().collect(), duplicates_collapsed }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::rows::scope::Axis;

    fn place(facet: Axis) -> Place {
        Place { world: Id::of(BUCKET_PURPOSE, &[b"world"]), facet, relationship: Axis::Whole, project: Axis::Whole }
    }

    /// Siblings citing one stored source and content are one signal, at the least trust any of them read.
    #[test]
    fn siblings_citing_one_source_are_one_signal_at_the_meet() {
        let (a, b) = (EntityId::of(&[b"a"]), EntityId::of(&[b"b"]));
        let v = |source, hash, trust| VerifiedEvidence { source, content_hash: [hash; 32], trust };
        let collapsed = collapse_verified_evidence(vec![v(a, 1, Source::UserStated), v(b, 1, Source::UserStated), v(a, 1, Source::Imported), v(a, 2, Source::UserStated)]);
        assert_eq!(collapsed.independent.len(), 3);
        assert_eq!(collapsed.duplicates_collapsed, 1);
        assert_eq!(collapsed.independent.iter().find(|e| e.source == a && e.content_hash == [1; 32]).unwrap().trust, Source::Imported);
    }

    #[test]
    fn a_citation_s_shape_must_match_its_source() {
        let s = EntityId::of(&[b"s"]);
        let turn = EvidenceRef { source: s, claim: None, byte_range: Some((0, 4)) };
        let claim = EvidenceRef { source: s, claim: Some(s), byte_range: None };
        assert!(citation_matches_source(&turn, CitedKind::Turn) && citation_matches_source(&claim, CitedKind::Claim));
        assert!(!citation_matches_source(&turn, CitedKind::Claim));
        assert!(!citation_matches_source(&EvidenceRef { byte_range: Some((0, 1)), ..claim }, CitedKind::Claim));
        assert!(!citation_matches_source(&EvidenceRef { claim: Some(EntityId::of(&[b"x"])), ..claim }, CitedKind::Claim));
        assert!(!citation_matches_source(&claim, CitedKind::Other));
    }

    /// One person's two facets never share a bucket; two leaves of one root do.
    #[test]
    fn a_bucket_is_one_subject_root_and_place() {
        let ana = EntityId::of(&[b"ana"]);
        let work = Axis::One(Id::of(BUCKET_PURPOSE, &[b"work"]));
        let set = [(ana, "person.name.given".to_owned(), place(Axis::Whole)), (ana, "person.name.family".to_owned(), place(Axis::Whole)), (ana, "person.name.given".to_owned(), place(work))];
        let buckets = plan_buckets(&set);
        assert_eq!(buckets.len(), 2);
        assert!(buckets.iter().any(|(_, members)| members == &vec![0, 1]));
        assert_ne!(buckets[0].0.id(), buckets[1].0.id());
    }
}

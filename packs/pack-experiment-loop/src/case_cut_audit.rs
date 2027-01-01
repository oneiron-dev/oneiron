// PORTED FROM crates/oneiron/src/skill_optimize/eval_set/cut_audit.rs @ fc850abbb26
//! The near-copy audit a cut of cases commits with: each case the cut takes is compared with every case of another
//! purpose for the same thing, by token 5-gram Jaccard over normalised text, and each pair at or above the threshold
//! is flagged. A flag only asks for review: it changes no membership and no purpose; similarity proves nothing.
//!
//! The text is read for this comparison alone; a shingle is kept only as its hash, and nothing here serves a cohort.
//! Which cases are compared, the coverage gaps and the audit's row are the spine's (they read rows).
//!
//! One range is new in this port: [`SHINGLE_SIZE_MAX`], so that a shingle size set by a Setting keeps the shingling
//! linear in the text. A cut of any size is audited whole, as the old code did.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

/// The method's name, as the old rows pinned it.
pub const METHOD_NAME: &str = "token-5gram-jaccard";
/// The method's revision; a later revision changes it here and names itself on every row it writes.
pub const METHOD_REVISION: u32 = 1;
/// Unicode NFKC, then lower case as the case fold, then whitespace tokens.
pub const NORMALIZER: &str = "nfkc-casefold-whitespace";
/// The old shingle size: the default of the Setting `experiment.cases.shingle_size`.
pub const SHINGLE_SIZE: usize = 5;
/// The old threshold 0.8: the default of the Setting `experiment.cases.near_copy_threshold`.
pub const THRESHOLD_PER_MILLE: u32 = 800;
/// The largest shingle size the audit takes (new): each window is joined once, so the shingling costs at most this
/// many tokens per token of text.
pub const SHINGLE_SIZE_MAX: usize = 32;

/// The method a cut was audited by, pinned on its row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuditMethodPin {
    pub name: String,
    pub revision: u32,
    pub normalizer: String,
    pub shingle_size: u64,
    pub threshold_per_mille: u32,
}

impl AuditMethodPin {
    /// The method of this revision at the shingle size and threshold the Settings hold (FIX 10144: the probe
    /// import's advisory audit pins the same method the sealed cuts use).
    #[must_use]
    pub fn current(shingle_size: usize, threshold_per_mille: u32) -> Self {
        Self {
            name: METHOD_NAME.to_owned(),
            revision: METHOD_REVISION,
            normalizer: NORMALIZER.to_owned(),
            shingle_size: u64::try_from(shingle_size).unwrap_or(u64::MAX),
            threshold_per_mille,
        }
    }
}

/// A cut member and a case of another purpose whose texts overlap at or above the threshold: flagged for review,
/// never moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NearCopyFlag<K> {
    pub member_case: K,
    pub other_case: K,
    pub intersection: u64,
    pub union: u64,
}

impl<K> NearCopyFlag<K> {
    /// The pair's Jaccard score, `intersection / union`.
    #[must_use]
    pub fn score(&self) -> f64 {
        self.intersection as f64 / self.union as f64
    }
}

/// Why an audit is refused before it scores a pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CutAuditRefusal {
    /// The shingle size is 0 or above [`SHINGLE_SIZE_MAX`].
    ShingleSizeOutOfRange { given: usize, max: usize },
    /// The threshold is above 1000 per mille: no pair could ever be flagged.
    ThresholdAboveWhole { given: u32 },
}

/// Token shingles of `texts` under the pinned normaliser, each kept only as its `hash`. A text shorter than one
/// shingle is one shingle; a text with no token gives none. The size is taken in `1..=SHINGLE_SIZE_MAX`.
pub fn shingles(
    texts: &[String],
    shingle_size: usize,
    hash: impl Fn(&[u8]) -> u64,
) -> BTreeSet<u64> {
    let size = shingle_size.clamp(1, SHINGLE_SIZE_MAX);
    let mut set = BTreeSet::new();
    let mut joined = String::new();
    for text in texts {
        let normalized: String = text.as_str().nfkc().flat_map(char::to_lowercase).collect();
        let tokens: Vec<&str> = normalized.split_whitespace().collect();
        if tokens.is_empty() {
            continue;
        }
        for window in tokens.windows(size.min(tokens.len())) {
            joined.clear();
            for (at, token) in window.iter().enumerate() {
                if at > 0 {
                    joined.push(' ');
                }
                joined.push_str(token);
            }
            set.insert(hash(joined.as_bytes()));
        }
    }
    set
}

/// Scores each member with text against each compared case with text, in the order given, and flags each pair
/// whose score is at or above `threshold_per_mille`. A case without text compares nothing (FIX 10144). Gives the
/// pairs scored and the flags.
pub fn near_copies<K: Copy>(
    members: &[(K, Vec<String>)],
    compared: &[(K, Vec<String>)],
    shingle_size: usize,
    threshold_per_mille: u32,
    hash: impl Fn(&[u8]) -> u64,
) -> Result<(u64, Vec<NearCopyFlag<K>>), CutAuditRefusal> {
    let (comparisons, flags, _) = near_copies_bounded(
        members,
        compared,
        shingle_size,
        threshold_per_mille,
        usize::MAX,
        hash,
    )?;
    Ok((comparisons, flags))
}

/// Like [`near_copies`], retaining at most the first `keep_max` flagged pairs in memory (in the
/// same audit order) while still counting every flagged pair. Gives
/// `(comparisons, kept_flags, total_flagged)`.
pub fn near_copies_bounded<K: Copy>(
    members: &[(K, Vec<String>)],
    compared: &[(K, Vec<String>)],
    shingle_size: usize,
    threshold_per_mille: u32,
    keep_max: usize,
    hash: impl Fn(&[u8]) -> u64,
) -> Result<(u64, Vec<NearCopyFlag<K>>, u64), CutAuditRefusal> {
    if shingle_size == 0 || shingle_size > SHINGLE_SIZE_MAX {
        return Err(CutAuditRefusal::ShingleSizeOutOfRange {
            given: shingle_size,
            max: SHINGLE_SIZE_MAX,
        });
    }
    if threshold_per_mille > 1000 {
        return Err(CutAuditRefusal::ThresholdAboveWhole {
            given: threshold_per_mille,
        });
    }
    let shingled = |cases: &[(K, Vec<String>)]| {
        cases
            .iter()
            .map(|(case, texts)| (*case, shingles(texts, shingle_size, &hash)))
            .filter(|(_, set)| !set.is_empty())
            .collect::<Vec<_>>()
    };
    let left = shingled(members);
    let right = shingled(compared);
    let comparisons = (left.len() as u64).saturating_mul(right.len() as u64);
    // The compared cases that hold each shingle. A pair that shares none scores nothing without being walked, so a
    // cut of any size costs what its texts share.
    let mut holders: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
    for (at, (_, other_set)) in right.iter().enumerate() {
        for shingle in other_set {
            holders.entry(*shingle).or_default().push(at);
        }
    }
    let mut flags = Vec::new();
    let mut total_flagged = 0u64;
    for (member, member_set) in &left {
        if threshold_per_mille == 0 && flags.len() >= keep_max {
            // Every pair is flagged at threshold 0; once the prefix is full, count directly.
            total_flagged = total_flagged.saturating_add(right.len() as u64);
            continue;
        }
        let mut shared: BTreeMap<usize, u64> = BTreeMap::new();
        if threshold_per_mille == 0 {
            // Every pair is flagged, one that shares nothing too.
            shared.extend((0..right.len()).map(|at| (at, 0)));
        }
        let met = member_set.iter().filter_map(|shingle| holders.get(shingle));
        for at in met.flatten() {
            *shared.entry(*at).or_default() += 1;
        }
        for (at, intersection) in shared {
            let (other, other_set) = &right[at];
            let union = member_set.len() as u64 + other_set.len() as u64 - intersection;
            // `intersection / union >= threshold / 1000`, in whole numbers: no rounding.
            if intersection * 1000 >= u64::from(threshold_per_mille) * union {
                total_flagged = total_flagged.saturating_add(1);
                if flags.len() < keep_max {
                    if flags.len() == flags.capacity() {
                        let next = flags.capacity().max(4).saturating_mul(2).min(keep_max);
                        flags.reserve_exact(next - flags.len());
                    }
                    flags.push(NearCopyFlag {
                        member_case: *member,
                        other_case: *other,
                        intersection,
                        union,
                    });
                }
            }
        }
    }
    Ok((comparisons, flags, total_flagged))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// A stand-in hash for the tests: FNV-1a, 64 bits. The spine passes the core's digest.
    fn fnv(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
    }

    /// No cut is too large to audit: more than a million pairs are scored, the last of them too.
    #[test]
    fn a_cut_of_more_than_a_million_pairs_is_audited_whole() {
        let cases = |of: &str| -> Vec<(u32, Vec<String>)> {
            (0..1_001).map(|n| (n, vec![format!("{of} number {n}")])).collect()
        };
        let (mut members, compared) = (cases("a member"), cases("another"));
        members.push(compared[1_000].clone());
        let (comparisons, flags) =
            near_copies(&members, &compared, SHINGLE_SIZE, THRESHOLD_PER_MILLE, fnv).unwrap();
        assert_eq!((comparisons, flags.len()), (1_002 * 1_001, 1));
        assert_eq!(flags[0].other_case, 1_000);
    }

    #[test]
    fn bounded_audit_retains_prefix_and_exact_total_without_materializing_all() {
        let shared = "alpha beta gamma delta epsilon zeta eta theta";
        let sample = |base: u32, count: u32, stride: u32| {
            (0..count)
                .map(|n| {
                    let text = if n % stride == 0 {
                        format!("unique text {base} number {n}")
                    } else {
                        shared.to_owned()
                    };
                    (base + n, vec![text])
                })
                .collect::<Vec<_>>()
        };
        let (members, compared) = (sample(0, 20, 3), sample(100, 25, 4));
        let (pairs, flags) =
            near_copies(&members, &compared, SHINGLE_SIZE, THRESHOLD_PER_MILLE, fnv).unwrap();
        assert_eq!((pairs, flags.len()), (20 * 25, 13 * 18));
        for limit in [0, 7, flags.len(), flags.len() + 50] {
            let (n, kept, total) =
                near_copies_bounded(&members, &compared, SHINGLE_SIZE, THRESHOLD_PER_MILLE, limit, fnv)
                    .unwrap();
            assert_eq!((n, total), (pairs, flags.len() as u64));
            assert_eq!(kept, flags[..flags.len().min(limit)]);
            assert!(kept.capacity() <= limit);
        }
        let many: Vec<_> = (0..100u32).map(|n| (n, vec![shared.to_owned()])).collect();
        for threshold in [THRESHOLD_PER_MILLE, 0] {
            for limit in [0, 16] {
                let (pairs, kept, total) =
                    near_copies_bounded(&many, &many, SHINGLE_SIZE, threshold, limit, fnv).unwrap();
                assert_eq!((pairs, total, kept.len()), (10_000, 10_000, limit));
                assert!(kept.capacity() <= limit);
                for (i, flag) in kept.iter().enumerate() {
                    assert_eq!((flag.member_case, flag.other_case), (0, i as u32));
                    assert_eq!(flag.score(), 1.0);
                    assert!(flag.union > 0);
                }
            }
        }
    }

    fn texts() -> impl Strategy<Value = Vec<String>> {
        proptest::collection::vec(
            proptest::collection::vec("[a-e]{1,2}| |\t", 0..14).prop_map(|t| t.concat()),
            0..3,
        )
    }

    proptest! {
        /// FIX 10144: a case without text compares nothing; every other pair is scored once, and a pair is flagged
        /// exactly when the old floating rule `intersection / union >= 0.8` flags it.
        #[test]
        fn pairs_and_flags_are_the_old_rule(
            members in proptest::collection::vec(texts(), 0..6),
            compared in proptest::collection::vec(texts(), 0..6),
        ) {
            let members: Vec<(usize, Vec<String>)> = members.into_iter().enumerate().collect();
            let compared: Vec<(usize, Vec<String>)> = compared.into_iter().enumerate().collect();
            let (comparisons, flags) = near_copies(&members, &compared, 5, 800, fnv).unwrap();
            let with_text = |cases: &[(usize, Vec<String>)]| {
                cases.iter().map(|(k,t)| (*k,shingles(t,5,fnv))).filter(|(_,s)| !s.is_empty()).collect::<Vec<_>>()
            };
            let (left, right) = (with_text(&members), with_text(&compared));
            prop_assert_eq!(comparisons, (left.len() * right.len()) as u64);
            let mut old = Vec::new();
            for (m, ms) in &left {
                for (o, os) in &right {
                    let i = ms.intersection(os).count();
                    let u = ms.len() + os.len() - i;
                    if i as f64 / u as f64 >= 0.8 {
                        old.push((*m, *o));
                    }
                }
            }
            let new: Vec<(usize, usize)> = flags.iter().map(|f| (f.member_case, f.other_case)).collect();
            prop_assert_eq!(new, old);
        }
    }
}

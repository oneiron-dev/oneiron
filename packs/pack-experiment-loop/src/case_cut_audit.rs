// PORTED FROM crates/oneiron/src/skill_optimize/eval_set/cut_audit.rs @ fc850abbb26
//! The near-copy audit a cut of cases commits with: each case the cut takes is compared with every case of another
//! purpose for the same thing, by token 5-gram Jaccard over normalised text, and each pair at or above the threshold
//! is flagged. A flag only asks for review: it changes no membership and no purpose; similarity proves nothing.
//!
//! The text is read for this comparison alone; a shingle is kept only as its hash, and nothing here serves a cohort.
//! Which cases are compared, the coverage gaps and the audit's row are the spine's (they read rows).
//!
//! Two limits are new in this port (the old code took any count): [`SHINGLE_SIZE_MAX`], so that a shingle size set
//! by a Setting keeps the shingling linear in the text, and [`COMPARISONS_MAX`], on members times compared cases.

use std::collections::BTreeSet;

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
/// The most pairs one audit scores (new). It lets the 256 members of one authoring pass (the default of
/// `experiment.cases.authoring_max_candidates`) meet about 3,900 cases of other purposes, and holds one audit to a
/// few seconds: a million pairs of about 300 shingles each took 4.3 s on one core of the builders' machine. A larger
/// cut is audited in parts.
pub const COMPARISONS_MAX: u64 = 1_000_000;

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
    /// Members with text times compared cases with text is above [`COMPARISONS_MAX`].
    TooManyComparisons {
        members: u64,
        compared: u64,
        max: u64,
    },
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
    let (members_with_text, compared_with_text) = (left.len() as u64, right.len() as u64);
    let comparisons = members_with_text.saturating_mul(compared_with_text);
    if comparisons > COMPARISONS_MAX {
        return Err(CutAuditRefusal::TooManyComparisons {
            members: members_with_text,
            compared: compared_with_text,
            max: COMPARISONS_MAX,
        });
    }
    let mut flags = Vec::new();
    for (member, member_set) in &left {
        for (other, other_set) in &right {
            let intersection = member_set.intersection(other_set).count() as u64;
            let union = member_set.len() as u64 + other_set.len() as u64 - intersection;
            // `intersection / union >= threshold / 1000`, in whole numbers: no rounding.
            if intersection * 1000 >= u64::from(threshold_per_mille) * union {
                flags.push(NearCopyFlag {
                    member_case: *member,
                    other_case: *other,
                    intersection,
                    union,
                });
            }
        }
    }
    Ok((comparisons, flags))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// A stand-in hash for the tests: FNV-1a, 64 bits. The spine passes the core's digest.
    fn fnv(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
        })
    }

    fn case(key: u32, text: &str) -> (u32, Vec<String>) {
        (key, vec![text.to_owned()])
    }

    #[test]
    fn the_method_pin_is_the_old_one() {
        let pin = AuditMethodPin::current(SHINGLE_SIZE, THRESHOLD_PER_MILLE);
        assert_eq!(
            pin,
            AuditMethodPin {
                name: "token-5gram-jaccard".into(),
                revision: 1,
                normalizer: "nfkc-casefold-whitespace".into(),
                shingle_size: 5,
                threshold_per_mille: 800,
            }
        );
    }

    #[test]
    fn the_normaliser_folds_width_case_and_spacing() {
        let plain = shingles(&["Hello World one two three".into()], 5, fnv);
        // Full-width letters (NFKC), upper case, and a run of mixed whitespace read as the same tokens.
        let folded = shingles(&["ＨＥＬＬＯ  world\tONE\ntwo   Three".into()], 5, fnv);
        assert_eq!(plain, folded);
        assert_eq!(plain.len(), 1);
    }

    #[test]
    fn a_short_text_is_one_shingle_and_an_empty_one_none() {
        assert_eq!(shingles(&["just three words".into()], 5, fnv).len(), 1);
        assert_eq!(shingles(&["a b c d e f g".into()], 5, fnv).len(), 3);
        assert!(shingles(&[" \t\n".into(), String::new()], 5, fnv).is_empty());
    }

    #[test]
    fn a_near_copy_is_flagged_and_a_distinct_case_is_not() {
        let text = "the quick brown fox jumps over the lazy dog again and again";
        let members = [case(1, text)];
        let compared = [
            case(2, &text.to_uppercase()),
            case(3, "an entirely different case about tide tables"),
        ];
        let (comparisons, flags) =
            near_copies(&members, &compared, SHINGLE_SIZE, THRESHOLD_PER_MILLE, fnv).unwrap();
        assert_eq!(comparisons, 2);
        assert_eq!(flags.len(), 1);
        assert_eq!((flags[0].member_case, flags[0].other_case), (1, 2));
        assert_eq!(flags[0].score(), 1.0);
    }

    #[test]
    fn the_threshold_is_inclusive() {
        // Nine tokens give five shingles, eight give four, and all four are shared: 4 / 5 = 800 per mille exactly.
        let members = [case(1, "a b c d e f g h i")];
        let compared = [case(2, "a b c d e f g h")];
        let (_, flags) = near_copies(&members, &compared, 5, 800, fnv).unwrap();
        assert_eq!((flags[0].intersection, flags[0].union), (4, 5));
        assert!(
            near_copies(&members, &compared, 5, 801, fnv)
                .unwrap()
                .1
                .is_empty()
        );
    }

    #[test]
    fn a_shingle_size_or_threshold_out_of_range_is_refused() {
        let members = [case(1, "a b c")];
        assert_eq!(
            near_copies(&members, &members, 0, 800, fnv),
            Err(CutAuditRefusal::ShingleSizeOutOfRange {
                given: 0,
                max: SHINGLE_SIZE_MAX
            })
        );
        assert_eq!(
            near_copies(&members, &members, SHINGLE_SIZE_MAX + 1, 800, fnv),
            Err(CutAuditRefusal::ShingleSizeOutOfRange {
                given: SHINGLE_SIZE_MAX + 1,
                max: SHINGLE_SIZE_MAX
            })
        );
        assert_eq!(
            near_copies(&members, &members, 5, 1001, fnv),
            Err(CutAuditRefusal::ThresholdAboveWhole { given: 1001 })
        );
    }

    #[test]
    fn more_pairs_than_the_ceiling_are_refused_before_any_is_scored() {
        let members: Vec<_> = (0..1001).map(|k| case(k, "a b")).collect();
        let compared: Vec<_> = (0..1000).map(|k| case(k, "c d")).collect();
        assert_eq!(
            near_copies(&members, &compared, 5, 800, fnv),
            Err(CutAuditRefusal::TooManyComparisons {
                members: 1001,
                compared: 1000,
                max: COMPARISONS_MAX
            })
        );
        // Cases without text do not count toward the ceiling (FIX 10144): 2001 members, one with text.
        let mut silent: Vec<_> = (0..2000).map(|k| (k, vec![String::new()])).collect();
        silent.push(case(2000, "a b"));
        assert_eq!(
            near_copies(&silent, &compared, 5, 800, fnv).unwrap().0,
            1000
        );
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
                cases.iter().filter(|(_, t)| !shingles(t, 5, fnv).is_empty()).map(|(k, t)| (*k, shingles(t, 5, fnv))).collect::<Vec<_>>()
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

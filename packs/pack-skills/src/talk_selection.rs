// PORTED FROM crates/oneiron/src/skill_convert/selection.rs @ fc850abbb26 (lines 23-65, 197-271)
// PORTED FROM crates/oneiron/src/skill_convert/provenance.rs @ fc850abbb26 (lines 36-60, 82-96)
// PORTED FROM crates/oneiron/src/skill_convert/types.rs @ fc850abbb26 (lines 14-22)
//! A skill made from talk: what a selection must be, the near skills the refiner is shown, the set of messages a
//! made skill cites, and its version named by its content.

use std::cmp::Reverse;
use std::collections::BTreeSet;

/// Today's number of `skills.from_talk.neighbours`: the near skills a refine brief is shown.
pub const NEIGHBOURS_DEFAULT: usize = 8;
/// Today's number of `skills.from_talk.scan_limit`: the skills the neighbour search reads before it stops.
pub const SCAN_LIMIT_DEFAULT: usize = 1024;
/// Today's number of `skills.from_talk.hint_max_bytes`: the largest hint a caller hands the refiner.
pub const HINT_MAX_BYTES_DEFAULT: usize = 4096;
/// The largest reason a refiner gives for a new skill or an edit: a reason, not a report.
pub const RATIONALE_MAX_BYTES: usize = 1024;
/// The shortest word that takes part in neighbour matching: one- and two-letter words match everything and so rank
/// nothing.
const TOKEN_MIN_CHARS: usize = 3;
/// The prefix of a version made from talk, and the hex characters of the content hash it carries.
const TALK_VERSION_PREFIX: &str = "convert-";
const TALK_VERSION_HASH_HEX: usize = 16;

/// Why a selection is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionFault {
    /// No message was selected.
    NoMessage,
    /// A message was selected twice.
    MessageTwice,
    /// The hint is blank or longer than `skills.from_talk.hint_max_bytes`.
    HintBlankOrLong,
}

/// Checks a selection before anything is read: at least one message, each at most once, and a hint, when there is
/// one, that is not blank and fits the bound. Every selected message is kept, however many (FIX 8166).
pub fn check_selection<K: Ord>(messages: &[K], hint: Option<&str>, hint_max_bytes: usize) -> Result<(), SelectionFault> {
    if messages.is_empty() {
        return Err(SelectionFault::NoMessage);
    }
    let mut selected = BTreeSet::new();
    if !messages.iter().all(|message| selected.insert(message)) {
        return Err(SelectionFault::MessageTwice);
    }
    match hint {
        Some(hint) if !text_fits(hint, hint_max_bytes) => Err(SelectionFault::HintBlankOrLong),
        _ => Ok(()),
    }
}

/// Whether a text handed to or by the refiner (a hint, a reason) is not blank and at most `max_bytes` long.
pub fn text_fits(text: &str, max_bytes: usize) -> bool {
    !text.trim().is_empty() && text.len() <= max_bytes
}

/// One skill the neighbour search may show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NeighbourCandidate<'a, K> {
    pub key: K,
    pub name: &'a str,
    pub description: &'a str,
    /// A version another replaced: frozen history, against which a proposal could never be admitted.
    pub replaced: bool,
}

/// The keys of the nearest skills by the words of name and description they share with the selected words and the
/// hint, nearest first, at most `neighbours`. The search reads at most `scan_limit` candidates. A tie goes to the
/// lower key, so two vaults hand their refiners the same list. No shared word, no neighbour.
pub fn nearest_skills<'a, K: Ord>(
    said: &[&str],
    hint: Option<&str>,
    candidates: impl IntoIterator<Item = NeighbourCandidate<'a, K>>,
    scan_limit: usize,
    neighbours: usize,
) -> Vec<K> {
    let mut query = BTreeSet::new();
    for text in said.iter().copied().chain(hint) {
        collect_words(text, &mut query);
    }
    if query.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(usize, K)> = Vec::new();
    for candidate in candidates.into_iter().take(scan_limit) {
        if candidate.replaced {
            continue;
        }
        let mut words = BTreeSet::new();
        collect_words(candidate.name, &mut words);
        collect_words(candidate.description, &mut words);
        let score = query.intersection(&words).count();
        if score > 0 {
            scored.push((score, candidate.key));
        }
    }
    scored.sort_by(|left, right| (Reverse(left.0), &left.1).cmp(&(Reverse(right.0), &right.1)));
    scored.truncate(neighbours);
    scored.into_iter().map(|(_, key)| key).collect()
}

fn collect_words(text: &str, out: &mut BTreeSet<String>) {
    for word in text.split(|character: char| !character.is_alphanumeric()) {
        if word.chars().count() >= TOKEN_MIN_CHARS {
            out.insert(word.to_lowercase());
        }
    }
}

/// The messages a made skill cites, each once, in the order first read: the citation is a set, and "was this source
/// deleted" cannot be answered twice for one source.
pub fn cited_sources<K: Ord + Clone>(sources: &[K]) -> Vec<K> {
    let mut seen = BTreeSet::new();
    sources.iter().filter(|source| seen.insert(*source)).cloned().collect()
}

/// The version of a skill made from talk names its content: `convert-` and the first 16 hex characters of its
/// content hash. Two contents give two versions with no counter to read.
pub fn talk_version(content_hash_hex: &str) -> String {
    let cut = content_hash_hex.len().min(TALK_VERSION_HASH_HEX);
    format!("{TALK_VERSION_PREFIX}{}", content_hash_hex.get(..cut).unwrap_or(content_hash_hex))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(key: u32, name: &'static str, description: &'static str) -> NeighbourCandidate<'static, u32> {
        NeighbourCandidate { key, name, description, replaced: false }
    }

    #[test]
    fn a_selection_needs_one_message_each_once_and_a_fitting_hint() {
        assert_eq!(check_selection::<u32>(&[], None, 4096), Err(SelectionFault::NoMessage));
        assert_eq!(check_selection(&[1, 2, 1], None, 4096), Err(SelectionFault::MessageTwice));
        assert_eq!(check_selection(&[1], Some("  "), 4096), Err(SelectionFault::HintBlankOrLong));
        assert_eq!(check_selection(&[1], Some("abcde"), 4), Err(SelectionFault::HintBlankOrLong));
        assert_eq!(check_selection(&[1], Some("abcd"), 4), Ok(()));
        let many: Vec<u32> = (0..100_000).collect();
        assert_eq!(check_selection(&many, None, 4096), Ok(()));
    }

    /// Nearest first by shared words; ties by key; replaced versions and short words take no part.
    #[test]
    fn neighbours_rank_by_shared_words_then_by_key() {
        let candidates = vec![
            candidate(5, "deploy-dashboards", "Deploy the dashboards to staging"),
            candidate(3, "deploy-docs", "Publish docs"),
            candidate(4, "staging-deploy", "Deploy to staging"),
            NeighbourCandidate { replaced: true, ..candidate(1, "deploy-dashboards-staging", "deploy staging") },
            candidate(2, "an", "of to is"),
        ];
        let said = ["How do we deploy the DASHBOARDS to staging?"];
        assert_eq!(nearest_skills(&said, None, candidates.clone(), 1024, 8), [5, 4, 3]);
        assert_eq!(nearest_skills(&said, None, candidates.clone(), 1024, 2), [5, 4]);
        // The scan stops at its limit, a replaced version counting as read.
        assert_eq!(nearest_skills(&said, None, candidates.clone(), 2, 8), [5, 3]);
        assert!(nearest_skills(&["to is an"], None, candidates.clone(), 1024, 8).is_empty());
        assert_eq!(nearest_skills(&[], Some("publish"), candidates, 1024, 8), [3]);
    }

    #[test]
    fn a_skill_cites_each_message_once_in_order() {
        assert_eq!(cited_sources(&[3, 1, 3, 2, 1]), [3, 1, 2]);
    }

    #[test]
    fn the_version_names_the_content() {
        assert_eq!(talk_version("0123456789abcdef0123456789abcdef"), "convert-0123456789abcdef");
        assert_eq!(talk_version("abc"), "convert-abc");
    }
}

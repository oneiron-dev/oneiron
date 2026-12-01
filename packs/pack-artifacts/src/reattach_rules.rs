// PORTED FROM crates/oneiron/src/anchored_annotation/recovery.rs @ fc850abbb26
//! The rules of offering a detached thread a place again and of reattaching it there. Old lines 554-606
//! (`annotation_reattach_offers`) and 664-755 (`reattach_annotation_thread`), with the count of offered places of
//! `crates/oneiron/src/anchored_annotation/setting_keys.rs` lines 1-71 (the Setting `artifacts.carry.offers`).
//!
//! A detached thread keeps the words its spot held. When the same words stand again, each exact place is offered
//! ("Reattach here?"), up to the Setting's count; nothing moves until a person picks one, and a thread is reattached
//! only where the words read exactly as it kept them. Whatever the count, nothing is reattached on a guess.

/// The places one offer has always listed (the old `DEFAULT_MAX_OFFERS`): the default of `artifacts.carry.offers`.
pub const DEFAULT_MAX_OFFERS: u32 = 16;

/// The fewest places an offer lists, and the strictest value of `artifacts.carry.offers` (lower is tighter: a search
/// withholds every place past the count).
pub const FEWEST_OFFERS: u32 = 1;

/// Why a value is not a count of offered places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfferCountRefused {
    /// "a reattach offer lists at least 1 place".
    BelowOne,
    /// More than the old count's type holds (`u32`).
    AboveCeiling { ceiling: u32 },
}

/// A value set for `artifacts.carry.offers`, checked as the old key checked it.
pub fn check_offer_count(value: i64) -> Result<u32, OfferCountRefused> {
    if value < i64::from(FEWEST_OFFERS) {
        return Err(OfferCountRefused::BelowOne);
    }
    u32::try_from(value).map_err(|_| OfferCountRefused::AboveCeiling { ceiling: u32::MAX })
}

/// How many places one offer lists, from the value the Setting reads: a value that does not read as a count reads as
/// the strictest, one place.
pub fn offers_listed(value: Option<i64>) -> usize {
    let count = value.and_then(|value| check_offer_count(value).ok()).unwrap_or(FEWEST_OFFERS);
    usize::try_from(count).unwrap_or(usize::MAX)
}

/// The places one search offers: the first `listed` of the places where the words stand, in the order the kind found
/// them; every place past the count is withheld. The search reads no further than it offers. A refusal of the kind's
/// search is the caller's error, never an empty list of offers (FIX 10587).
pub fn take_offers<P>(places: impl IntoIterator<Item = P>, listed: usize) -> Vec<P> {
    places.into_iter().take(listed).collect()
}

/// Whether a search for offers runs at all: only when one detached thread kept its words.
pub fn any_words_kept<'a>(kept_words: impl IntoIterator<Item = Option<&'a str>>) -> bool {
    kept_words.into_iter().any(|words| words.is_some())
}

/// Why a reattach at a picked place was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReattachRefused {
    /// "only an unattached comment with a snapshot reattaches".
    NotDetachedWithWords,
    /// "the words at that place are not the comment's words": they differ, they cannot be read there, or the reader
    /// may not see them at one of the two places.
    WordsDiffer,
}

/// What a reattach at a picked place is judged on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReattachAsked<'a> {
    /// Whether the thread is detached now.
    pub detached: bool,
    /// The words the thread kept of its spot, if it kept them.
    pub kept_words: Option<&'a str>,
    /// The words at the picked place, if they read there.
    pub words_at_place: Option<&'a str>,
    /// Whether the reader sees the words both at the thread's old spot and at the picked place (a reader who sees a
    /// masked text compares only what is shown to them).
    pub shown_at_both: bool,
}

/// A reattach lands only on a detached thread that kept its words, and only where the words read exactly as kept.
///
/// The old order: the picked version is checked first (`version_numbering::check_named_version`), then this. A
/// refusal of the kind's read at the place (a bound on its resources) is the caller's error, never `None` in
/// `words_at_place` here: it is no mismatch of words (FIX 10587).
pub fn check_reattach(asked: &ReattachAsked<'_>) -> Result<(), ReattachRefused> {
    let Some(kept) = asked.kept_words.filter(|_| asked.detached) else {
        return Err(ReattachRefused::NotDetachedWithWords);
    };
    if !asked.shown_at_both || asked.words_at_place != Some(kept) {
        return Err(ReattachRefused::WordsDiffer);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_offer_count_is_at_least_one_and_defaults_to_sixteen() {
        assert_eq!(check_offer_count(0), Err(OfferCountRefused::BelowOne));
        assert_eq!(check_offer_count(-3), Err(OfferCountRefused::BelowOne));
        assert_eq!(check_offer_count(1), Ok(1));
        assert_eq!(check_offer_count(i64::from(DEFAULT_MAX_OFFERS)), Ok(16));
        assert_eq!(check_offer_count(i64::from(u32::MAX) + 1), Err(OfferCountRefused::AboveCeiling { ceiling: u32::MAX }));
    }

    #[test]
    fn an_offer_count_that_does_not_read_lists_one_place() {
        assert_eq!(offers_listed(None), 1);
        assert_eq!(offers_listed(Some(0)), 1);
        assert_eq!(offers_listed(Some(16)), 16);
    }

    #[test]
    fn every_place_past_the_count_is_withheld() {
        assert_eq!(take_offers(1..=40, 16), (1..=16).collect::<Vec<_>>());
        assert_eq!(take_offers(1..=3, 16), vec![1, 2, 3]);
        // The search reads no further than it offers.
        let mut read = 0;
        let offered = take_offers((0..).inspect(|_| read += 1), 2);
        assert_eq!((offered, read), (vec![0, 1], 2));
    }

    #[test]
    fn no_search_runs_when_no_detached_thread_kept_its_words() {
        assert!(!any_words_kept([None, None]));
        assert!(any_words_kept([None, Some("the words")]));
    }

    #[test]
    fn a_reattach_lands_only_where_the_kept_words_read_exactly() {
        let asked = ReattachAsked { detached: true, kept_words: Some("the words"), words_at_place: Some("the words"), shown_at_both: true };
        assert_eq!(check_reattach(&asked), Ok(()));
        let other = ReattachAsked { words_at_place: Some("the word"), ..asked };
        assert_eq!(check_reattach(&other), Err(ReattachRefused::WordsDiffer));
        let unread = ReattachAsked { words_at_place: None, ..asked };
        assert_eq!(check_reattach(&unread), Err(ReattachRefused::WordsDiffer));
        let masked = ReattachAsked { shown_at_both: false, ..asked };
        assert_eq!(check_reattach(&masked), Err(ReattachRefused::WordsDiffer));
    }

    #[test]
    fn only_a_detached_thread_that_kept_its_words_reattaches() {
        let attached = ReattachAsked { detached: false, kept_words: Some("w"), words_at_place: Some("w"), shown_at_both: true };
        assert_eq!(check_reattach(&attached), Err(ReattachRefused::NotDetachedWithWords));
        let no_words = ReattachAsked { detached: true, kept_words: None, ..attached };
        assert_eq!(check_reattach(&no_words), Err(ReattachRefused::NotDetachedWithWords));
    }
}

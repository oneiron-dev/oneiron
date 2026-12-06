// PORTED FROM crates/oneiron/src/note/brief_view.rs @ fc850abbb26
//! A brief drawn for its reader (NOTE-I5, NOTE-I6): each citation is resolved at the moment of
//! reading. A citation whose claim or claim's document the reader may not see is shown hidden, and
//! a hidden one reveals neither the claim's state nor whether its evidence moved (FIX 1609, FIX
//! 18270). A seen one is stale when its claim is no longer active or its source document moved
//! since the citation was made, and drifted when its anchor no longer maps onto the text.
//! The view that decides what the reader sees, the anchor's mapping and the renderer are the
//! core's and `document-editing`'s: their answers are the arguments here.

/// What the reader's view gave for one cited claim, read now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CitedClaimNow {
    /// The claim is in force (not superseded, retracted or otherwise out of force).
    pub active: bool,
    /// How sure the least sure cited claim is, as read now ([`lowest_sureness`]); none where it cannot be read.
    pub confidence: Option<f32>,
    /// The claim's source document is at another version than when the citation was made.
    pub source_moved: bool,
    /// The citation's anchor still maps onto a span of the text.
    pub anchor_mapped: bool,
}

/// One citation as the brief shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CitationShown {
    pub hidden: bool,
    pub stale: bool,
    pub drifted: bool,
    /// How sure the claim is; none for a hidden citation.
    pub confidence: Option<f32>,
}

/// Resolves one citation: `None` when the reader's view withholds the claim or its document.
pub fn citation_shown(seen: Option<CitedClaimNow>) -> CitationShown {
    match seen {
        None => CitationShown { hidden: true, stale: false, drifted: false, confidence: None },
        Some(now) => CitationShown { hidden: false, stale: now.source_moved || !now.active, drifted: !now.anchor_mapped, confidence: now.confidence },
    }
}

/// How sure a citation is: the LOWEST sureness of its cited claims, each as read at this moment. No value where
/// any cited claim gives none (or none is cited): a number is never made up for a claim that states none.
pub fn lowest_sureness(claims: impl IntoIterator<Item = Option<f32>>) -> Option<f32> {
    claims.into_iter().try_fold(None, |lowest: Option<f32>, sure| sure.filter(|sure| sure.is_finite()).map(|sure| Some(lowest.map_or(sure, |lowest| lowest.min(sure))))).flatten()
}

/// The rule of the hook `notes.cited_span` (NOTE-I6, `crates/oneiron/src/note/operations.rs` 685-739): an edit
/// that replaces the characters `edit` crosses a cited passage when the two half-open spans share a character, and
/// an insert (an empty span) when it lands strictly inside one. A crossed passage is not rewritten in silence: the
/// change goes to a claim proposal and the text stays.
// NAMES[document-editing]: the hook itself is not declared. A hook is handed the view and no door of Memory's, so
// it cannot place the cursors of an edit's anchor and of a citation in one read of the document.
pub fn edit_crosses_cited_span(edit: (u32, u32), cited: (u32, u32)) -> bool {
    let (from, to) = (edit.0.min(edit.1), edit.0.max(edit.1));
    if from == to { cited.0 < from && from < cited.1 } else { from < cited.1 && cited.0 < to }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_crosses_a_cited_passage_only_where_they_share_a_character() {
        let cited = (10, 20);
        for (edit, crosses) in [((0, 10), false), ((0, 11), true), ((12, 15), true), ((19, 30), true), ((20, 30), false), ((5, 25), true), ((10, 10), false), ((15, 15), true), ((20, 20), false)] {
            assert_eq!(edit_crosses_cited_span(edit, cited), crosses, "{edit:?}");
        }
    }

    #[test]
    fn fix_18270_a_hidden_citation_reveals_nothing_and_a_superseded_claim_is_stale() {
        let hidden = citation_shown(None);
        assert_eq!(hidden, CitationShown { hidden: true, stale: false, drifted: false, confidence: None });
        let live = CitedClaimNow { active: true, confidence: Some(0.75), source_moved: false, anchor_mapped: true };
        assert_eq!(citation_shown(Some(live)), CitationShown { hidden: false, stale: false, drifted: false, confidence: Some(0.75) });
        assert!(citation_shown(Some(CitedClaimNow { active: false, ..live })).stale, "a superseded claim");
        assert!(citation_shown(Some(CitedClaimNow { source_moved: true, ..live })).stale, "its source moved");
        assert!(citation_shown(Some(CitedClaimNow { anchor_mapped: false, ..live })).drifted);
    }

    #[test]
    fn a_citation_of_two_claims_of_unlike_sureness_shows_the_lower_one_and_no_value_where_one_claim_states_none() {
        assert_eq!(lowest_sureness([Some(0.9), Some(0.4)]), Some(0.4));
        assert_eq!(lowest_sureness([Some(0.4), Some(0.9)]), Some(0.4), "the order of the claims does not matter");
        assert_eq!(lowest_sureness([Some(0.9), None]), None, "a claim that states no sureness: no value, not the other claim's");
        assert_eq!(lowest_sureness([Some(0.9), Some(f32::NAN)]), None, "a sureness that is no number is none");
        assert_eq!(lowest_sureness([]), None);
        let shown = citation_shown(Some(CitedClaimNow { active: true, confidence: lowest_sureness([Some(0.9), Some(0.4)]), source_moved: false, anchor_mapped: true }));
        assert_eq!(shown.confidence, Some(0.4));
        assert_eq!(citation_shown(Some(CitedClaimNow { active: true, confidence: None, source_moved: false, anchor_mapped: true })).confidence, None, "never a made-up number");
    }
}

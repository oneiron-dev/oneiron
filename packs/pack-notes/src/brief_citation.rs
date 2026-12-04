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
    pub confidence: f32,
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
        Some(now) => CitationShown { hidden: false, stale: now.source_moved || !now.active, drifted: !now.anchor_mapped, confidence: Some(now.confidence) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_18270_a_hidden_citation_reveals_nothing_and_a_superseded_claim_is_stale() {
        let hidden = citation_shown(None);
        assert_eq!(hidden, CitationShown { hidden: true, stale: false, drifted: false, confidence: None });
        let live = CitedClaimNow { active: true, confidence: 0.75, source_moved: false, anchor_mapped: true };
        assert_eq!(citation_shown(Some(live)), CitationShown { hidden: false, stale: false, drifted: false, confidence: Some(0.75) });
        assert!(citation_shown(Some(CitedClaimNow { active: false, ..live })).stale, "a superseded claim");
        assert!(citation_shown(Some(CitedClaimNow { source_moved: true, ..live })).stale, "its source moved");
        assert!(citation_shown(Some(CitedClaimNow { anchor_mapped: false, ..live })).drifted);
    }
}

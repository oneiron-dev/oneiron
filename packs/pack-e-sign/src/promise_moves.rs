// PORTED FROM crates/oneiron/src/blob_artifact/esign/commitments.rs @ fc850abbb26
//! What an event of a request does to the promises its draft names: a draft's promises do not count; the first
//! draft makes them, a completion opens them, and a decline, a void or an expiry releases them. A redraft keeps the
//! first draft's promises. The promises themselves are the `commitments` pack's, moved through its verbs.
use crate::request_forms::EsignEvent;

/// The move of the promises an event owes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromiseMove {
    /// The first draft: each promise is made, not yet counting.
    Make,
    /// The request completed with a sealed copy that verified: each promise not yet counting opens.
    Open,
    /// The request was declined, voided or expired: each promise not yet counting is released.
    Release,
}

/// The move `event`, at `sequence` of its chain, owes the promises; `None` for every other event. A rejected seal
/// moves nothing: the decline before it released them.
pub fn promise_move(event: &EsignEvent, sequence: u64) -> Option<PromiseMove> {
    match event {
        EsignEvent::Drafted { .. } if sequence == 0 => Some(PromiseMove::Make),
        EsignEvent::Sealed {
            rejected: false, ..
        } => Some(PromiseMove::Open),
        EsignEvent::Declined { .. } | EsignEvent::Voided { .. } | EsignEvent::Expired { .. } => {
            Some(PromiseMove::Release)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn promises_open_at_completion_and_are_released_at_an_end() {
        let sealed = |rejected| EsignEvent::Sealed {
            rejected,
            item_sha256: vec![],
            item_profiles: vec![],
        };
        assert_eq!(promise_move(&sealed(false), 5), Some(PromiseMove::Open));
        assert_eq!(promise_move(&sealed(true), 5), None);
        assert_eq!(
            promise_move(
                &EsignEvent::Voided {
                    reason: "withdrawn".into()
                },
                2
            ),
            Some(PromiseMove::Release)
        );
        assert_eq!(
            promise_move(&EsignEvent::Expired { recipient: None }, 2),
            Some(PromiseMove::Release)
        );
        assert_eq!(promise_move(&EsignEvent::Frozen, 1), None);
    }
}

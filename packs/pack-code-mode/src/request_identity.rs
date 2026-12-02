// PORTED FROM crates/oneiron/src/code_run/replay/request_identity.rs @ fc850abbb26
//! A call's request kept by its identity apart from its words (FIX 6534). The journal keeps no word of a request:
//! only its identity, the digest of the verb's name and the request's bytes, and the verb's name, a text-free fact.
//! A stored identity meets a call made again by identity alone: a hit answers with the stored answer, and every
//! other request drifts. It is never a wildcard, so no live effect runs in a stored call's place.

use core_pack_api::base::{Id, Purpose};

/// The purpose of a call's request identity. The spine declares it once with the pack's other purposes.
pub const CALL_REQUEST: Purpose = Purpose::new("codemode.call_request");

/// How a stored request meets the one a call makes now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestMatch {
    /// The same request: the stored answer stands for it.
    Hit,
    /// Another request: a replay stops with `codemode.diverged`.
    Drift,
}

impl RequestMatch {
    pub fn is_hit(self) -> bool {
        self == RequestMatch::Hit
    }
}

/// The identity of the request `args` a call of `verb` makes: the same verb and the same bytes give the same
/// identity on every machine; the parts are framed, so a verb's name and its bytes never run into each other.
pub fn request_identity(verb: &str, args: &[u8]) -> Id {
    Id::of(CALL_REQUEST, &[verb.as_bytes(), args])
}

/// How the request whose identity a journal entry keeps meets the request `offered` makes now: a hit only for the
/// same identity, drift for every other.
pub fn request_meets(stored: &Id, offered: &Id) -> RequestMatch {
    if stored == offered { RequestMatch::Hit } else { RequestMatch::Drift }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn erased_words_meet_the_same_call_by_identity_alone_fix_6534() {
        let stored = request_identity("notes.read", b"{\"id\":7}");
        assert!(request_meets(&stored, &request_identity("notes.read", b"{\"id\":7}")).is_hit());
        assert_eq!(request_meets(&stored, &request_identity("notes.read", b"{\"id\":8}")), RequestMatch::Drift);
        assert_eq!(request_meets(&stored, &request_identity("notes.write", b"{\"id\":7}")), RequestMatch::Drift);
    }

    proptest! {
        // No wildcard: two different requests never meet, whatever their bytes (FIX 6534).
        #[test]
        fn a_stored_identity_is_never_a_wildcard(verb in "[a-z.]{1,12}", a in proptest::collection::vec(any::<u8>(), 0..32), b in proptest::collection::vec(any::<u8>(), 0..32)) {
            let met = request_meets(&request_identity(&verb, &a), &request_identity(&verb, &b)).is_hit();
            prop_assert_eq!(met, a == b);
        }

        // The framing keeps the verb and the bytes apart: moving a byte across the border is another request.
        #[test]
        fn verb_and_bytes_do_not_run_into_each_other(verb in "[a-z]{2,8}", tail in proptest::collection::vec(any::<u8>(), 0..8)) {
            let (head, last) = verb.split_at(verb.len() - 1);
            let mut moved = last.as_bytes().to_vec();
            moved.extend_from_slice(&tail);
            prop_assert_ne!(request_identity(&verb, &tail), request_identity(head, &moved));
        }
    }
}

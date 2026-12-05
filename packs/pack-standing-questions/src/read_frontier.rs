// PORTED FROM crates/oneiron/src/llm/decision/questions/standing.rs @ fc850abbb26
//! The frontier of what an answer was read from: one fingerprint over every source in the order read, the unit
//! first (`standing.rs` lines 459-541, `StandingFrontier`; the refresh's own frontier of `refresh.rs` lines 434-449 is
//! the same rule over the unit alone). A unit whose frontier is unchanged is not asked again; a changed one is. The
//! hash is the core's fingerprint, framed by it, not a hasher of this pack's.

use core_pack_api::base::{Id, Purpose};
use core_pack_api::rows::memory::EntityId;

/// What a read frontier is the fingerprint of.
pub const READ_FRONTIER: Purpose = Purpose::new("standq.read_frontier");

/// One source as it was read: its id, the bytes of its row as the asker was served them, and its document's position
/// when it has a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceRead<'a> {
    pub id: EntityId,
    pub content: &'a [u8],
    pub document_position: Option<&'a [u8]>,
}

/// The frontier of `sources`, in the order given: the unit first, then each source in the order it was visited. Each
/// source adds its id, its content and its document's position, a missing position told apart from an empty one.
pub fn read_frontier(sources: &[SourceRead<'_>]) -> Id {
    let ids: Vec<[u8; 33]> = sources.iter().map(|source| source.id.0.to_stored()).collect();
    let mut parts: Vec<&[u8]> = Vec::with_capacity(sources.len() * 4);
    for (source, id) in sources.iter().zip(&ids) {
        parts.push(id);
        parts.push(source.content);
        match source.document_position {
            Some(position) => {
                parts.push(&[1]);
                parts.push(position);
            }
            None => {
                parts.push(&[0]);
                parts.push(&[]);
            }
        }
    }
    Id::of(READ_FRONTIER, &parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn read<'a>(at: u8, content: &'a [u8], document_position: Option<&'static [u8]>) -> SourceRead<'a> {
        SourceRead { id: EntityId::of(&[&[at]]), content, document_position }
    }

    #[test]
    fn a_changed_source_changes_the_frontier_and_an_unchanged_one_does_not() {
        let then = read_frontier(&[read(1, b"unit", None), read(2, b"neighbour", Some(b"p1"))]);
        assert_eq!(then, read_frontier(&[read(1, b"unit", None), read(2, b"neighbour", Some(b"p1"))]));
        assert_ne!(then, read_frontier(&[read(1, b"unit!", None), read(2, b"neighbour", Some(b"p1"))]));
        assert_ne!(then, read_frontier(&[read(1, b"unit", None), read(2, b"neighbour", Some(b"p2"))]));
        assert_ne!(then, read_frontier(&[read(1, b"unit", None)]));
    }

    #[test]
    fn the_order_read_and_a_missing_document_position_count() {
        let unit_first = read_frontier(&[read(1, b"a", None), read(2, b"b", None)]);
        assert_ne!(unit_first, read_frontier(&[read(2, b"b", None), read(1, b"a", None)]));
        assert_ne!(read_frontier(&[read(1, b"a", None)]), read_frontier(&[read(1, b"a", Some(b""))]));
    }

    proptest! {
        #[test]
        fn content_split_differently_never_meets(left in proptest::collection::vec(any::<u8>(), 0..16), right in proptest::collection::vec(any::<u8>(), 1..16)) {
            let joined: Vec<u8> = left.iter().chain(&right).copied().collect();
            let split = read_frontier(&[read(1, &left, Some(&[])), read(2, &right, None)]);
            let whole = read_frontier(&[read(1, &joined, Some(&[])), read(2, &[], None)]);
            prop_assert_ne!(split, whole);
        }
    }
}

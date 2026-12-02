// PORTED FROM crates/oneiron/src/anchored_annotation/recovery.rs @ fc850abbb26
//! Which block of a newer version a block of an older version became: the pairing a thread's carry rests on.
//! Old lines 131-155 (the index of producer ids), 215-261 and 328-371 (the two doors around the pairing, without the
//! span's remap, which is the kind's) and 374-441 (`pair_paragraph`, `pair_by_text`).
//!
//! A block keeps its pairing when it survives the edit: one whose producer id (a Word paragraph id, an HTML element
//! id) both versions carry follows that id, through a move and an edit at once. Otherwise unchanged blocks pair by
//! position around the changed stretch, and inside it a block pairs by position when the count held, else by its
//! exact unique text. A deleted block pairs with nothing, and its thread is detached. Nothing is paired by a guess:
//! two candidates are none.

use std::collections::HashMap;

/// One block of a version, as the kind reads it: a paragraph, a visible HTML block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// The block's address in its version (the locator names it).
    pub id: String,
    /// The id the producer wrote into the file, when it wrote one.
    pub producer_id: Option<String>,
    /// The block's text.
    pub text: String,
}

/// How a producer's id is trusted: the two doors of the old code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProducerIds {
    /// A Word document's door: ids a producer regenerates on save fall back to the text.
    FallBackToText,
    /// The HTML door: an id pairs only when it is unique on both sides; a renamed or doubled id is no pairing, and
    /// text never pins it again. The block paired with must also be the only one with its address.
    Strict,
}

/// The most blocks one version may hand the pairing: a ceiling that keeps the process alive, not a policy.
pub const BLOCKS_CEILING: usize = 1 << 20;

/// Why a pairing was not computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairingRefused {
    /// A version handed more blocks than [`BLOCKS_CEILING`].
    BlocksCeilingPassed { ceiling: usize },
}

/// One version's blocks by producer id.
struct ProducerIndex<'a> {
    ids: HashMap<&'a str, Vec<usize>>,
}

impl<'a> ProducerIndex<'a> {
    fn of(blocks: &'a [Block]) -> Self {
        let mut ids: HashMap<&'a str, Vec<usize>> = HashMap::new();
        for (at, block) in blocks.iter().enumerate() {
            if let Some(id) = block.producer_id.as_deref() {
                ids.entry(id).or_default().push(at);
            }
        }
        Self { ids }
    }

    /// The block that alone carries `id`.
    fn only(&self, id: &str) -> Option<usize> {
        match self.ids.get(id).map(Vec::as_slice) {
            Some([at]) => Some(*at),
            _ => None,
        }
    }

    fn count(&self, id: &str) -> usize {
        self.ids.get(id).map_or(0, Vec::len)
    }
}

/// The index in `after` of the block that the block addressed `block_id` in `before` became, or `None` when it
/// was deleted or cannot be told without a guess (the thread is then detached).
pub fn pair_block(
    before: &[Block],
    after: &[Block],
    block_id: &str,
    producer_ids: ProducerIds,
) -> Result<Option<usize>, PairingRefused> {
    pair_block_under(before, after, block_id, producer_ids, BLOCKS_CEILING)
}

fn pair_block_under(
    before: &[Block],
    after: &[Block],
    block_id: &str,
    producer_ids: ProducerIds,
    ceiling: usize,
) -> Result<Option<usize>, PairingRefused> {
    if before.len() > ceiling || after.len() > ceiling {
        return Err(PairingRefused::BlocksCeilingPassed { ceiling });
    }
    let Some(index) = before.iter().position(|block| block.id == block_id) else {
        return Ok(None);
    };
    let (before_ids, after_ids) = (ProducerIndex::of(before), ProducerIndex::of(after));
    // A producer that mints new ids on save leaves none to follow.
    let shares_ids = before_ids.ids.keys().any(|id| after_ids.ids.contains_key(id));
    let strict = producer_ids == ProducerIds::Strict;
    let Some(paired) = pair_at(before, after, &before_ids, &after_ids, index, shares_ids, strict) else {
        return Ok(None);
    };
    if strict && after.iter().filter(|block| block.id == after[paired].id).count() != 1 {
        return Ok(None);
    }
    Ok(Some(paired))
}

fn pair_at(
    before: &[Block],
    after: &[Block],
    before_ids: &ProducerIndex<'_>,
    after_ids: &ProducerIndex<'_>,
    index: usize,
    shares_ids: bool,
    strict: bool,
) -> Option<usize> {
    // An explicit producer id pairs only on a unique exact match on both sides. The strict door drops a renamed
    // or doubled id and never lets text pin it again; the other keeps its prior pairing, where regenerated ids
    // fall back to the text decision.
    if let Some(id) = before[index].producer_id.as_deref() {
        if strict {
            before_ids.only(id)?;
            return after_ids.only(id);
        }
        if shares_ids && before_ids.only(id).is_some() {
            match after_ids.count(id) {
                0 => return None,
                1 => return after_ids.only(id),
                _ => {}
            }
        }
    }
    let found = pair_by_text(before, after, index)?;
    // The text never pairs it with a block another block's id follows.
    let claimed = shares_ids
        && after[found]
            .producer_id
            .as_deref()
            .and_then(|other| before_ids.only(other))
            .is_some_and(|owner| owner != index);
    (!claimed).then_some(found)
}

fn pair_by_text(before: &[Block], after: &[Block], index: usize) -> Option<usize> {
    let shared = before.len().min(after.len());
    let prefix = before.iter().zip(after).take_while(|(a, b)| a.text == b.text).count();
    let suffix = before
        .iter()
        .rev()
        .zip(after.iter().rev())
        .take(shared - prefix)
        .take_while(|(a, b)| a.text == b.text)
        .count();
    let (before_end, after_end) = (before.len() - suffix, after.len() - suffix);
    if index < prefix {
        return Some(index);
    }
    if index >= before_end {
        return Some(index - before_end + after_end);
    }
    if before_end - prefix == after_end - prefix {
        return Some(index);
    }
    let text = &before[index].text;
    let mut same = (prefix..after_end).filter(|&at| after[at].text == *text);
    let found = same.next()?;
    same.next().is_none().then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(id: &str, producer_id: Option<&str>, text: &str) -> Block {
        Block { id: id.into(), producer_id: producer_id.map(Into::into), text: text.into() }
    }

    fn plain(texts: &[&str]) -> Vec<Block> {
        texts.iter().enumerate().map(|(at, text)| block(&format!("p{at}"), None, text)).collect()
    }

    #[test]
    fn an_unchanged_block_before_the_edit_keeps_its_place() {
        let before = plain(&["a", "b", "c"]);
        let after = plain(&["a", "b", "c", "d"]);
        assert_eq!(pair_block(&before, &after, "p1", ProducerIds::FallBackToText), Ok(Some(1)));
    }

    #[test]
    fn a_block_after_an_inserted_one_moves_with_the_suffix() {
        let before = plain(&["a", "b", "c"]);
        let after = plain(&["a", "new", "b", "c"]);
        assert_eq!(pair_block(&before, &after, "p2", ProducerIds::FallBackToText), Ok(Some(3)));
    }

    #[test]
    fn an_edited_block_pairs_by_position_when_the_count_held() {
        let before = plain(&["a", "b", "c"]);
        let after = plain(&["a", "b edited", "c"]);
        assert_eq!(pair_block(&before, &after, "p1", ProducerIds::FallBackToText), Ok(Some(1)));
    }

    #[test]
    fn inside_a_changed_stretch_only_a_unique_exact_text_pairs() {
        let before = plain(&["a", "x", "b", "y", "z"]);
        let after = plain(&["a", "new", "b", "new", "b", "other", "z"]);
        // "b" stands twice in the changed stretch: two candidates are none, not a guess.
        assert_eq!(pair_block(&before, &after, "p2", ProducerIds::FallBackToText), Ok(None));
        let after = plain(&["a", "new", "b", "other", "more", "z"]);
        assert_eq!(pair_block(&before, &after, "p2", ProducerIds::FallBackToText), Ok(Some(2)));
    }

    #[test]
    fn a_deleted_block_pairs_with_nothing() {
        let before = plain(&["a", "gone", "b", "c"]);
        let after = plain(&["a", "b", "c"]);
        assert_eq!(pair_block(&before, &after, "p1", ProducerIds::FallBackToText), Ok(None));
        assert_eq!(pair_block(&before, &after, "missing", ProducerIds::FallBackToText), Ok(None));
    }

    #[test]
    fn a_shared_producer_id_follows_a_move_and_an_edit_at_once() {
        let before = vec![block("a", Some("1"), "one"), block("b", Some("2"), "two"), block("c", Some("3"), "three")];
        let after = vec![block("c", Some("3"), "three"), block("a", Some("1"), "one"), block("b", Some("2"), "two, edited")];
        assert_eq!(pair_block(&before, &after, "b", ProducerIds::FallBackToText), Ok(Some(2)));
    }

    #[test]
    fn a_shared_producer_id_gone_from_the_newer_version_detaches() {
        let before = vec![block("a", Some("1"), "one"), block("b", Some("2"), "two")];
        let after = vec![block("a", Some("1"), "one"), block("b", Some("9"), "two")];
        assert_eq!(pair_block(&before, &after, "b", ProducerIds::FallBackToText), Ok(None));
    }

    #[test]
    fn text_never_pairs_with_a_block_another_blocks_id_follows() {
        let before = vec![block("a", Some("1"), "one"), block("b", None, "two")];
        let after = vec![block("a", Some("1"), "two")];
        // By the text alone "b" would pair with the block that "a"'s id follows: it pairs with none.
        assert_eq!(pair_by_text(&before, &after, 1), Some(0));
        assert_eq!(pair_block(&before, &after, "b", ProducerIds::FallBackToText), Ok(None));
    }

    #[test]
    fn regenerated_producer_ids_fall_back_to_the_text() {
        let before = vec![block("a", Some("1"), "one"), block("b", Some("2"), "two")];
        let after = vec![block("a", Some("7"), "one"), block("b", Some("8"), "two")];
        assert_eq!(pair_block(&before, &after, "b", ProducerIds::FallBackToText), Ok(Some(1)));
    }

    #[test]
    fn the_strict_door_drops_a_renamed_or_doubled_id_and_text_never_pins_it() {
        let before = vec![block("a", Some("a"), "one"), block("b", Some("b"), "two")];
        let renamed = vec![block("a", Some("a"), "one"), block("c", Some("c"), "two")];
        assert_eq!(pair_block(&before, &renamed, "b", ProducerIds::Strict), Ok(None));
        let doubled = vec![block("b", Some("b"), "one"), block("b", Some("b"), "two")];
        assert_eq!(pair_block(&before, &doubled, "b", ProducerIds::Strict), Ok(None));
        let kept = vec![block("b", Some("b"), "two, edited"), block("a", Some("a"), "one")];
        assert_eq!(pair_block(&before, &kept, "b", ProducerIds::Strict), Ok(Some(0)));
    }

    #[test]
    fn the_strict_door_pairs_only_a_block_whose_address_is_unique() {
        let before = plain(&["a", "b"]);
        let after = vec![block("p0", None, "a"), block("p0", None, "b")];
        assert_eq!(pair_block(&before, &after, "p1", ProducerIds::Strict), Ok(None));
    }

    #[test]
    fn more_blocks_than_the_ceiling_are_refused_naming_it() {
        let three = plain(&["a", "b", "c"]);
        assert_eq!(
            pair_block_under(&three, &three, "p0", ProducerIds::FallBackToText, 2),
            Err(PairingRefused::BlocksCeilingPassed { ceiling: 2 })
        );
        assert_eq!(pair_block_under(&three, &three, "p0", ProducerIds::FallBackToText, 3), Ok(Some(0)));
    }
}

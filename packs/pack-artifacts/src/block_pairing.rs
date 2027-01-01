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

pub use forms_artifacts::Block;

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

/// Occurrence of a producer id within one version: eliminates per-block `Vec` heap allocations.
#[derive(Clone, Copy)]
enum Occurrence {
    One(usize),
    Many,
}

/// One version's blocks by producer id.
pub(crate) struct ProducerIndex<'a> {
    ids: HashMap<&'a str, Occurrence>,
}

impl<'a> ProducerIndex<'a> {
    pub(crate) fn of(blocks: &'a [Block]) -> Self {
        let mut ids: HashMap<&'a str, Occurrence> = HashMap::new();
        for (at, block) in blocks.iter().enumerate() {
            if let Some(id) = block.producer_id.as_deref() {
                ids.entry(id)
                    .and_modify(|occ| *occ = Occurrence::Many)
                    .or_insert(Occurrence::One(at));
            }
        }
        Self { ids }
    }

    /// The block that alone carries `id`.
    fn only(&self, id: &str) -> Option<usize> {
        match self.ids.get(id) {
            Some(Occurrence::One(at)) => Some(*at),
            _ => None,
        }
    }

    fn count(&self, id: &str) -> usize {
        match self.ids.get(id) {
            None => 0,
            Some(Occurrence::One(_)) => 1,
            Some(Occurrence::Many) => 2,
        }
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

use crate::forms::{AnchoredQuote, CarryDisposition, CarryStage, RevisionManifest, TextSpan};
use core_pack_api::base::fingerprint::Id;

/// Half-open spans count Unicode scalar values. Capture the context now: no
/// later placement is allowed to become the source of a new quotation.
pub(crate) fn capture(
    revision: &RevisionManifest,
    thread: Id,
    block_id: &str,
    span: TextSpan,
) -> Option<AnchoredQuote> {
    let block = revision.blocks.iter().find(|b| b.id == block_id)?;
    if span.start >= span.end || span.end > block.text.chars().count() as u64 {
        return None;
    }
    let mut chars = block.text.chars();
    let prefix = chars.by_ref().take(span.start as usize).collect();
    let quote = chars
        .by_ref()
        .take((span.end - span.start) as usize)
        .collect();
    Some(AnchoredQuote {
        thread,
        original_revision: revision.version,
        producer: revision.producer,
        block_id: block.id.clone(),
        producer_id: block.producer_id.clone(),
        span,
        prefix,
        quote,
        suffix: chars.collect(),
    })
}

/// Consider overlapping occurrences too. A repeated quotation needs exactly
/// one full context match; its old offset alone cannot break the tie.
fn locate<'a>(
    quote: &AnchoredQuote,
    blocks: impl Iterator<Item = &'a Block>,
    stage: CarryStage,
) -> CarryDisposition {
    let mut only = None;
    let mut contextual = None;
    let mut multiple = false;
    let first_step = quote.quote.chars().next().map(char::len_utf8);
    for block in blocks {
        if let Some(step) = first_step {
            let text = block.text.as_str();
            let mut search_from = 0usize;
            let mut counted_byte = 0usize;
            let mut counted_chars = 0u64;
            while let Some(rel) = text[search_from..].find(&quote.quote) {
                let byte = search_from + rel;
                counted_chars += text[counted_byte..byte].chars().count() as u64;
                counted_byte = byte;
                let rest = &text[byte + quote.quote.len()..];
                let hit = (block, counted_chars);
                multiple |= only.replace(hit).is_some();
                if text[..byte].ends_with(&quote.prefix)
                    && rest.starts_with(&quote.suffix)
                    && contextual.replace(hit).is_some()
                {
                    return CarryDisposition::Ambiguous;
                }
                search_from = byte + step;
            }
        } else {
            for (start, (byte, _)) in block.text.char_indices().enumerate() {
                let Some(rest) = block.text[byte..].strip_prefix(&quote.quote) else {
                    continue;
                };
                let hit = (block, start as u64);
                multiple |= only.replace(hit).is_some();
                if block.text[..byte].ends_with(&quote.prefix)
                    && rest.starts_with(&quote.suffix)
                    && contextual.replace(hit).is_some()
                {
                    return CarryDisposition::Ambiguous;
                }
            }
        }
    }
    let Some((block, start)) = (if multiple { contextual } else { only }) else {
        return if multiple {
            CarryDisposition::Ambiguous
        } else {
            CarryDisposition::Detached
        };
    };
    let span = TextSpan {
        start,
        end: start + (quote.span.end - quote.span.start),
    };
    let stage = if stage == CarryStage::Kept && span != quote.span {
        CarryStage::Moved
    } else {
        stage
    };
    CarryDisposition::Placed {
        stage,
        block_id: block.id.clone(),
        span,
    }
}

/// Pre-indexed target revision for amortized O(1) quote placement across an entire `carry_report`.
pub(crate) struct QuotePlacer<'a> {
    target: &'a RevisionManifest,
    after_by_id: HashMap<&'a str, (usize, usize)>,
    after_producers: ProducerIndex<'a>,
    replacements: HashMap<(u64, &'a str), &'a str>,
}

/// Pre-indexed source revision paired against one `QuotePlacer`.
pub(crate) struct SourceIndex<'a> {
    before_by_id: HashMap<&'a str, usize>,
    before_producers: ProducerIndex<'a>,
    shares_ids: bool,
}

impl<'a> SourceIndex<'a> {
    pub(crate) fn new(original: &'a RevisionManifest, placer: &QuotePlacer<'_>) -> Self {
        let mut before_by_id = HashMap::with_capacity(original.blocks.len());
        for (at, block) in original.blocks.iter().enumerate() {
            before_by_id.entry(block.id.as_str()).or_insert(at);
        }
        let before_producers = ProducerIndex::of(&original.blocks);
        let shares_ids = before_producers
            .ids
            .keys()
            .any(|id| placer.after_producers.ids.contains_key(id));
        Self {
            before_by_id,
            before_producers,
            shares_ids,
        }
    }
}

impl<'a> QuotePlacer<'a> {
    pub(crate) fn new(target: &'a RevisionManifest) -> Self {
        let mut after_by_id: HashMap<&'a str, (usize, usize)> =
            HashMap::with_capacity(target.blocks.len());
        for (at, block) in target.blocks.iter().enumerate() {
            after_by_id
                .entry(block.id.as_str())
                .and_modify(|(_, count)| *count += 1)
                .or_insert((at, 1));
        }
        let after_producers = ProducerIndex::of(&target.blocks);
        let mut replacements = HashMap::with_capacity(target.replacements.len());
        for hint in &target.replacements {
            replacements
                .entry((hint.original_revision, hint.original_block.as_str()))
                .or_insert(hint.target_block.as_str());
        }
        Self {
            target,
            after_by_id,
            after_producers,
            replacements,
        }
    }

    pub(crate) fn place(
        &self,
        original: &RevisionManifest,
        source: &SourceIndex<'_>,
        quote: &AnchoredQuote,
    ) -> Result<CarryDisposition, PairingRefused> {
        let before = &original.blocks;
        let after = &self.target.blocks;
        if let Some(&target_block) = self
            .replacements
            .get(&(quote.original_revision, quote.block_id.as_str()))
        {
            if let Some(&(at, count)) = self.after_by_id.get(target_block)
                && count == 1
            {
                return Ok(locate(
                    quote,
                    std::iter::once(&after[at]),
                    CarryStage::Replaced,
                ));
            }
            let named = after.iter().filter(|b| b.id == target_block);
            return Ok(locate(quote, named, CarryStage::Replaced));
        }
        if before.len() > BLOCKS_CEILING || after.len() > BLOCKS_CEILING {
            return Err(PairingRefused::BlocksCeilingPassed {
                ceiling: BLOCKS_CEILING,
            });
        }
        // A positional pairing isn't proof when ids have been recycled. Trust a
        // surviving address or a unique producer id, and still require exact words.
        let trusted = if quote.producer_id.is_some() {
            source
                .before_by_id
                .get(quote.block_id.as_str())
                .and_then(|&index| {
                    let paired = pair_at(
                        before,
                        after,
                        &source.before_producers,
                        &self.after_producers,
                        index,
                        source.shares_ids,
                        true,
                    )?;
                    let unique = self
                        .after_by_id
                        .get(after[paired].id.as_str())
                        .is_some_and(|&(_, count)| count == 1);
                    unique.then_some(paired)
                })
        } else {
            self.after_by_id
                .get(quote.block_id.as_str())
                .map(|&(at, _)| at)
        };
        if let Some(i) = trusted {
            let stage = if before
                .get(i)
                .is_some_and(|b| b.id == after[i].id && b.id == quote.block_id)
            {
                CarryStage::Kept
            } else {
                CarryStage::Moved
            };
            let here = locate(quote, std::iter::once(&after[i]), stage);
            if here != CarryDisposition::Detached {
                return Ok(here);
            }
        }
        Ok(locate(quote, after.iter(), CarryStage::ExactQuote))
    }
}

#[allow(dead_code)]
pub(crate) fn place_quote(
    original: &RevisionManifest,
    target: &RevisionManifest,
    quote: &AnchoredQuote,
) -> Result<CarryDisposition, PairingRefused> {
    let placer = QuotePlacer::new(target);
    let source = SourceIndex::new(original, &placer);
    placer.place(original, &source, quote)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(id: &str, producer_id: Option<&str>, text: &str) -> Block {
        Block { id: id.into(), producer_id: producer_id.map(Into::into), text: text.into() }
    }

    #[test]
    fn text_never_pairs_with_a_block_another_blocks_id_follows() {
        let before = vec![block("a", Some("1"), "one"), block("b", None, "two")];
        let after = vec![block("a", Some("1"), "two")];
        // By the text alone "b" would pair with the block that "a"'s id follows: it pairs with none.
        assert_eq!(pair_by_text(&before, &after, 1), Some(0));
        assert_eq!(pair_block(&before, &after, "b", ProducerIds::FallBackToText), Ok(None));
    }
}

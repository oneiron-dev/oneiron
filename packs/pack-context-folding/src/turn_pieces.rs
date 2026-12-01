// PORTED FROM crates/oneiron/src/compaction/conversation/pieces.rs @ fc850abbb26
//! A first turn past the writer's input room, read in pieces. A window holds whole turns, so a turn whose text alone
//! does not fit the writer's input would head every later window and its log would never fold again. Such a turn
//! flies alone: its text is cut into byte ranges that each fit the writer beside a marker naming them, each piece is
//! summarised by a pass of its own, and the turn's entry is the piece summaries, each under the byte range it covers.
//! No summary claims bytes it was not given and none of the turn is cut away. When a piece pass does not end
//! accepted, or the entry does not fit, the entry falls back to the turn's head that fits, with a marker naming the
//! cut. Each piece is sized on the writer's room beside its own reply (its summary's ceiling), the entry on the room
//! beside the turn's reply.
//!
//! Pure: the measure of a rendered request (`RequestTokens`) and the token count of a text (`count_tokens`) are
//! handed in by the caller, who owns the tokenizer and the request's rendering.

use std::ops::Range;

/// The most bytes a piece search reads past its start per token of room: no token of the tokenizer runs longer, so
/// the search never tokenizes more of a long turn than one piece can hold.
pub const BYTES_PER_TOKEN_BOUND: usize = 32;

/// The most pieces one turn is read in. A ceiling that keeps the process alive (the reading of an entry checks each
/// marker against the whole entry); a turn that would need more has no plan.
pub const MAX_TURN_PIECES: usize = 4096;

/// The rendered input tokens of one request over the turn with `content` as its text, beside `pins` and a reply of
/// `reply` tokens, on its costliest try.
pub type RequestTokens<'a> = &'a dyn Fn(&str, &[String], u64) -> u64;

/// How a turn past the writer's input room is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnPieces {
    /// Byte ranges of the turn's text, in order, covering all of it.
    pub ranges: Vec<Range<usize>>,
    /// The token ceiling of each piece's summary: every piece summary under its marker, with the pins, fits the entry.
    pub piece_budget: u64,
    /// The end of the head the entry falls back to: the longest prefix that fits beside its cut marker and the pins.
    pub head_end: usize,
    /// The tokens of the turn's whole text, as its cut marker names them.
    pub total_tokens: u64,
    /// The writer's input room beside the entry's reply: the entry and the head it falls back to each fit it.
    pub room: u64,
}

/// A byte range of a turn's text that one piece summary covers, as a receipt keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TurnPiece {
    pub start: u64,
    pub end: u64,
}

/// How a turn read in pieces stands in its entry: the piece summaries under their ranges, or its head and the cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnEntry {
    Pieces { content: String, pieces: Vec<TurnPiece> },
    Head { content: String, end: u64 },
}

/// The plan for `text`, a turn whose text alone does not fit `room` beside a reply of `budget`, with the whole turn's
/// `pins`; the writer holds `piece_room(ceiling)` beside a reply of `ceiling`. Each piece summary's ceiling is the
/// largest from the check's `floor` to `budget` at which every piece, sized on the room beside that ceiling, leaves
/// its summary room in the entry. `None` when no plan fits: no ceiling from `floor` up leaves a piece room beside its
/// marker and every summary room in one entry, or no head fits beside its cut marker and the pins.
#[expect(clippy::too_many_arguments, reason = "the sizes, the pins and the caller's measures are plain values, as the old code had them")]
pub fn plan_turn_pieces(
    text: &str,
    pins: &[String],
    budget: u64,
    room: u64,
    floor: u64,
    piece_room: impl Fn(u64) -> Option<u64>,
    measure: RequestTokens<'_>,
    count_tokens: impl Fn(&str) -> u64,
) -> Option<TurnPieces> {
    let pieces_at = |ceiling: u64| {
        let ranges = cut(text, ceiling, piece_room(ceiling)?, measure)?;
        let pieces = u64::try_from(ranges.len()).ok()?;
        let overhead = measure(&unwritten_entry(text.len(), &ranges), pins, budget);
        // A tenth is kept back for each summary's escapes inside the entry.
        let share = (room.checked_sub(overhead)? / 10 * 9).checked_div(pieces)?;
        (ceiling <= share).then_some(ranges)
    };
    let (piece_budget, ranges) = largest_ceiling(floor, budget, pieces_at)?;
    let reach = usize::try_from(room).ok()?.saturating_mul(BYTES_PER_TOKEN_BOUND);
    let total_tokens = count_tokens(text);
    let head_end = longest_fit(text, 0, reach.min(text.len()), |end| {
        measure(&head_text(text, end, total_tokens, total_tokens), pins, budget) <= room
    })?;
    Some(TurnPieces { ranges, piece_budget, head_end, total_tokens, room })
}

impl TurnPieces {
    /// Whether `pins` fit this plan beside a reply of `budget`: the entry with every piece summary at its ceiling, and
    /// the head it falls back to, each beside them.
    pub fn fits(&self, text: &str, pins: &[String], budget: u64, measure: RequestTokens<'_>) -> bool {
        let pieces = u64::try_from(self.ranges.len()).unwrap_or(u64::MAX);
        let entry = measure(&unwritten_entry(text.len(), &self.ranges), pins, budget)
            .saturating_add(self.piece_budget.saturating_mul(pieces));
        let head = measure(&head_text(text, self.head_end, self.total_tokens, self.total_tokens), pins, budget);
        entry <= self.room && head <= self.room
    }

    /// The text one piece pass is sent: the marker naming its bytes, then those bytes.
    pub fn piece_texts<'t>(&'t self, text: &'t str) -> impl Iterator<Item = String> + 't {
        self.ranges.iter().map(move |range| piece_text(text, range))
    }

    /// The turn's entry from the summaries of the piece passes that ended accepted, in order. The piece summaries
    /// stand only when every piece's pass ended accepted, the entry fits the plan's room beside `pins` and a reply of
    /// `budget`, and `worn_parts_stand` (every home part a piece pass wore still reads at the revision its words were
    /// read at: an erased or edited part's words never ride the entry); otherwise the entry is the turn's head and the
    /// cut.
    #[expect(clippy::too_many_arguments, reason = "the sizes, the pins and the caller's measures are plain values, as the old code had them")]
    pub fn entry(
        &self,
        text: &str,
        accepted: &[String],
        pins: &[String],
        budget: u64,
        worn_parts_stand: bool,
        measure: RequestTokens<'_>,
        count_tokens: impl Fn(&str) -> u64,
    ) -> TurnEntry {
        if accepted.len() == self.ranges.len() && worn_parts_stand {
            let mut content = entry_header(text.len(), self.ranges.len());
            for (range, summary) in self.ranges.iter().zip(accepted) {
                content.push_str(&piece_marker(range, text.len()));
                content.push_str(summary);
            }
            if measure(&content, pins, budget) <= self.room {
                let pieces = self.ranges.iter().map(|r| TurnPiece { start: r.start as u64, end: r.end as u64 });
                return TurnEntry::Pieces { content, pieces: pieces.collect() };
            }
        }
        let head_tokens = count_tokens(&text[..self.head_end]);
        TurnEntry::Head {
            content: head_text(text, self.head_end, self.total_tokens, head_tokens),
            end: self.head_end as u64,
        }
    }
}

/// The piece summaries `entry`, a turn's entry over a text of `total` bytes, carries under `pieces`, in order: each
/// from its piece's marker to the next marker, the last to the entry's end. A summary's length is never read, so a
/// handle put in a summary of the kept entry leaves every boundary as written. `None` unless the pieces cover
/// `0..total` in order, `entry` opens with their header, and each marker stands in `entry` exactly once, in order: a
/// summary that spells out a marker reads unreadable, never cut elsewhere.
pub fn entry_piece_summaries<'a>(entry: &'a str, total: usize, pieces: &[TurnPiece]) -> Option<Vec<&'a str>> {
    if pieces.len() > MAX_TURN_PIECES {
        return None;
    }
    let mut covered = 0;
    let mut markers = Vec::with_capacity(pieces.len());
    for piece in pieces {
        let range = usize::try_from(piece.start).ok()?..usize::try_from(piece.end).ok()?;
        if range.start != covered || range.end <= range.start {
            return None;
        }
        covered = range.end;
        markers.push(piece_marker(&range, total));
    }
    if covered != total || markers.iter().any(|marker| entry.matches(marker.as_str()).count() != 1) {
        return None;
    }
    let mut rest = entry.strip_prefix(entry_header(total, pieces.len()).as_str())?;
    let mut summaries = Vec::with_capacity(markers.len());
    for (at, marker) in markers.iter().enumerate() {
        rest = rest.strip_prefix(marker.as_str())?;
        let end = match markers.get(at + 1) {
            Some(next) => rest.find(next.as_str())?,
            None => rest.len(),
        };
        let (summary, after) = rest.split_at(end);
        summaries.push(summary);
        rest = after;
    }
    Some(summaries)
}

/// `text` cut in order into byte ranges that each fit `piece_room` beside its marker and a reply of `ceiling`; `None`
/// when the room holds no byte past a range's start beside its marker, or the turn needs more than
/// `MAX_TURN_PIECES`.
fn cut(text: &str, ceiling: u64, piece_room: u64, measure: RequestTokens<'_>) -> Option<Vec<Range<usize>>> {
    let reach = usize::try_from(piece_room).ok()?.saturating_mul(BYTES_PER_TOKEN_BOUND);
    let mut ranges = Vec::new();
    let mut start = 0;
    while start < text.len() {
        if ranges.len() == MAX_TURN_PIECES {
            return None;
        }
        let limit = start.saturating_add(reach).min(text.len());
        let end = longest_fit(text, start, limit, |end| {
            measure(&piece_text(text, &(start..end)), &[], ceiling) <= piece_room
        })?;
        ranges.push(start..end);
        start = end;
    }
    Some(ranges)
}

/// The largest ceiling from `floor` to `budget` at which `pieces_at` cuts a plan, with its ranges. A lower ceiling
/// leaves each piece more room, so no more pieces and no larger an entry: the ceilings that cut one run from `floor`
/// up to the largest, which a search over halves finds. `budget` is tried first, as it fits whenever the writer's room
/// is ample.
fn largest_ceiling(
    floor: u64,
    budget: u64,
    pieces_at: impl Fn(u64) -> Option<Vec<Range<usize>>>,
) -> Option<(u64, Vec<Range<usize>>)> {
    if floor > budget {
        return None;
    }
    if let Some(ranges) = pieces_at(budget) {
        return Some((budget, ranges));
    }
    // `best` cuts a plan, `over` does not.
    let mut best = (floor, pieces_at(floor)?);
    let mut over = budget;
    while over - best.0 > 1 {
        let mid = best.0 + (over - best.0) / 2;
        match pieces_at(mid) {
            Some(ranges) => best = (mid, ranges),
            None => over = mid,
        }
    }
    Some(best)
}

/// The entry with every piece summary still empty: its header and markers alone.
fn unwritten_entry(total: usize, ranges: &[Range<usize>]) -> String {
    let mut entry = entry_header(total, ranges.len());
    for range in ranges {
        entry.push_str(&piece_marker(range, total));
    }
    entry
}

/// One piece's text: the marker naming its bytes, then those bytes.
pub fn piece_text(text: &str, range: &Range<usize>) -> String {
    format!(
        "[bytes {}..{} of {} of this turn's text; summarise only these bytes]\n{}",
        range.start,
        range.end,
        text.len(),
        &text[range.clone()]
    )
}

/// The first line of a turn's entry: the length of the turn's text and how many pieces read it.
fn entry_header(total: usize, pieces: usize) -> String {
    format!("[this turn's text is {total} bytes, read in {pieces} pieces; each summary below covers exactly the bytes it names]")
}

/// The marker a piece summary follows in its turn's entry.
fn piece_marker(range: &Range<usize>, total: usize) -> String {
    format!("\n[bytes {}..{} of {total}] ", range.start, range.end)
}

/// The turn's head through `end`, then the marker naming the cut: the kept and the total bytes and tokens.
fn head_text(text: &str, end: usize, total_tokens: u64, head_tokens: u64) -> String {
    format!(
        "{}\n[cut: this turn's text is {} bytes (about {total_tokens} tokens); only bytes 0..{end} (about \
         {head_tokens} tokens) were given]",
        &text[..end],
        text.len()
    )
}

/// The largest end in `start..=limit`, on a char boundary, whose prefix `fits`, backed off to just past the last
/// whitespace of its second half when it ends inside the text, so a piece ends between words. `None` when no end past
/// `start` fits.
pub fn longest_fit(text: &str, start: usize, limit: usize, fits: impl Fn(usize) -> bool) -> Option<usize> {
    let limit = floor_boundary(text, limit);
    if limit <= start {
        return None;
    }
    let end = if fits(limit) {
        limit
    } else {
        // `held` fits (or is `start`), `over` does not.
        let (mut held, mut over) = (start, limit);
        while over - held > 1 {
            let mut mid = floor_boundary(text, held + (over - held) / 2);
            if mid <= held {
                match (held + 1..over).find(|at| text.is_char_boundary(*at)) {
                    Some(next) => mid = next,
                    None => break,
                }
            }
            if fits(mid) {
                held = mid;
            } else {
                over = mid;
            }
        }
        held
    };
    if end <= start {
        return None;
    }
    if end == text.len() {
        return Some(end);
    }
    let half = floor_boundary(text, start + (end - start) / 2);
    Some(
        text[half..end]
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map_or(end, |(at, c)| half + at + c.len_utf8()),
    )
}

/// The char boundary at or before `at`.
fn floor_boundary(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One token per four bytes, rounded up: a stand-in tokenizer with a known bound.
    fn tokens(text: &str) -> u64 {
        (text.len() as u64).div_ceil(4)
    }

    fn measure(content: &str, pins: &[String], reply: u64) -> u64 {
        tokens(content) + pins.iter().map(|pin| tokens(pin)).sum::<u64>() + reply
    }

    fn long_turn() -> String {
        (0..400).map(|i| format!("word{i} ")).collect()
    }

    #[test]
    fn pieces_cover_the_whole_turn_in_order_and_each_fits_its_room() {
        let text = long_turn();
        let plan = plan_turn_pieces(&text, &[], 60, 400, 16, |_| Some(150), &measure, tokens).expect("a plan");
        assert!(plan.ranges.len() > 1, "a turn past the room is read in more than one piece");
        let mut covered = 0;
        for range in &plan.ranges {
            assert_eq!(range.start, covered);
            assert!(measure(&piece_text(&text, range), &[], plan.piece_budget) <= 150);
            covered = range.end;
        }
        assert_eq!(covered, text.len());
        assert!(plan.fits(&text, &[], 60, &measure));
    }

    #[test]
    fn a_piece_ends_between_words() {
        let text = long_turn();
        let plan = plan_turn_pieces(&text, &[], 60, 400, 16, |_| Some(150), &measure, tokens).expect("a plan");
        for range in &plan.ranges[..plan.ranges.len() - 1] {
            assert!(text[..range.end].ends_with(' '), "piece {range:?} ends inside a word");
        }
    }

    #[test]
    fn the_entry_reads_back_each_summary_under_its_range() {
        let text = long_turn();
        let plan = plan_turn_pieces(&text, &[], 60, 400, 16, |_| Some(150), &measure, tokens).expect("a plan");
        let summaries: Vec<String> = (0..plan.ranges.len()).map(|i| format!("summary {i}")).collect();
        let TurnEntry::Pieces { content, pieces } = plan.entry(&text, &summaries, &[], 60, true, &measure, tokens)
        else {
            panic!("all pieces accepted and the entry fits: the pieces stand");
        };
        let read = entry_piece_summaries(&content, text.len(), &pieces).expect("readable");
        assert_eq!(read, summaries.iter().map(String::as_str).collect::<Vec<_>>());
    }

    #[test]
    fn a_summary_that_spells_out_a_marker_reads_unreadable() {
        let text = long_turn();
        let plan = plan_turn_pieces(&text, &[], 60, 400, 16, |_| Some(150), &measure, tokens).expect("a plan");
        let mut summaries: Vec<String> = (0..plan.ranges.len()).map(|i| format!("s{i}")).collect();
        summaries[0] = piece_marker(&plan.ranges[1], text.len());
        let TurnEntry::Pieces { content, pieces } = plan.entry(&text, &summaries, &[], 60, true, &measure, tokens)
        else {
            panic!("the pieces stand");
        };
        assert_eq!(entry_piece_summaries(&content, text.len(), &pieces), None);
    }

    #[test]
    fn a_failed_piece_or_a_worn_part_gone_falls_back_to_the_head_and_the_cut() {
        let text = long_turn();
        let plan = plan_turn_pieces(&text, &[], 60, 400, 16, |_| Some(150), &measure, tokens).expect("a plan");
        let short = vec!["only one".to_owned()];
        let TurnEntry::Head { content, end } = plan.entry(&text, &short, &[], 60, true, &measure, tokens) else {
            panic!("a piece that did not end accepted gives the head");
        };
        assert_eq!(end as usize, plan.head_end);
        assert!(content.starts_with(&text[..plan.head_end]) && content.contains("[cut: this turn's text is"));
        let all: Vec<String> = (0..plan.ranges.len()).map(|i| format!("s{i}")).collect();
        assert!(matches!(plan.entry(&text, &all, &[], 60, false, &measure, tokens), TurnEntry::Head { .. }));
    }

    #[test]
    fn pieces_that_leave_a_gap_or_miss_the_end_read_unreadable() {
        let entry = format!("{}{}a{}b", entry_header(10, 2), piece_marker(&(0..4), 10), piece_marker(&(5..10), 10));
        let gap = [TurnPiece { start: 0, end: 4 }, TurnPiece { start: 5, end: 10 }];
        assert_eq!(entry_piece_summaries(&entry, 10, &gap), None);
        let short = [TurnPiece { start: 0, end: 4 }];
        assert_eq!(entry_piece_summaries(&entry, 10, &short), None);
    }

    #[test]
    fn no_plan_when_the_floor_is_over_the_budget_or_no_byte_fits() {
        let text = long_turn();
        assert_eq!(plan_turn_pieces(&text, &[], 10, 400, 16, |_| Some(150), &measure, tokens), None);
        assert_eq!(plan_turn_pieces(&text, &[], 60, 400, 16, |_| Some(10), &measure, tokens), None);
    }

    #[test]
    fn the_ceiling_is_the_largest_that_cuts_a_plan() {
        let cuts = |ceiling: u64| (ceiling <= 37).then(|| std::iter::once(0..1).collect::<Vec<_>>());
        assert_eq!(largest_ceiling(16, 100, cuts).map(|(c, _)| c), Some(37));
        assert_eq!(largest_ceiling(16, 30, cuts).map(|(c, _)| c), Some(30));
        assert_eq!(largest_ceiling(40, 100, cuts), None);
    }

    #[test]
    fn longest_fit_stays_on_a_char_boundary() {
        let text = "ééééé ééééé";
        let end = longest_fit(text, 0, 7, |end| end <= 7).expect("fits");
        assert!(text.is_char_boundary(end));
        assert_eq!(longest_fit(text, 0, 0, |_| true), None);
    }
}

// PORTED FROM crates/oneiron/src/context_board/scratchpad.rs @ fc850abbb26
//! The lines of a pad (a `notes.note` of the kind `scratchpad`): the header each stored line
//! carries, the board's layout of the newest lines whole and older ones folded, the review text a
//! sealed pad shows the Dreamer, the one re-ask text, and the recall rule. Also ported from
//! `crates/oneiron/src/context_board/scratchpad/line_format.rs`.
//!
//! A line is stored as `[<header>] <text>`; the header is one of six fixed names. Text after the
//! header is never read as a mark; a line with no known header reads as unmarked and unpinned,
//! whole. The four counts the old file held as constants are Settings now
//! (`notes.pad.newest_whole`, `notes.pad.folded_shown`, `notes.pad.fold_words`,
//! `notes.pad.recall_lines`): they are arguments here, each under a ceiling.
// CHOICE[NOTE-1] the scratchpad is a note of this pack and a section of the board, no second store.

use std::ops::Range;

/// The highest value any of the four pad counts may take, whatever the Setting holds.
pub const PAD_COUNT_CEILING: usize = 1024;
/// The longest recall query, in bytes (the old line bound, kept for the query).
pub const RECALL_QUERY_MAX_BYTES: usize = 4096;

/// A line's mark: after the seal a `Keep` line is always offered for extraction, a `Scratch` line
/// never, an unmarked line is the Dreamer's call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadMark {
    Keep,
    Scratch,
}

/// Every header, brackets excluded, with the mark and pin it stands for. Nothing else is a header.
const HEADERS: [(&str, Option<PadMark>, bool); 6] = [
    ("-", None, false),
    ("keep", Some(PadMark::Keep), false),
    ("scratch", Some(PadMark::Scratch), false),
    ("pin", None, true),
    ("pin keep", Some(PadMark::Keep), true),
    ("pin scratch", Some(PadMark::Scratch), true),
];

/// One stored line, read back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadLine<'a> {
    pub mark: Option<PadMark>,
    pub pin: bool,
    pub text: &'a str,
}

/// Why a line or a recall is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadRefusal {
    /// The line holds nothing once control characters are spaces and the ends are trimmed.
    LineEmpty,
    /// The query has no word, or is longer than [`RECALL_QUERY_MAX_BYTES`].
    QueryUnusable,
}

/// Reads one stored line's header back.
pub fn parse_pad_line(line: &str) -> PadLine<'_> {
    line.strip_prefix('[')
        .and_then(|rest| rest.split_once("] "))
        .and_then(|(head, text)| HEADERS.iter().find(|(name, _, _)| *name == head).map(|&(_, mark, pin)| PadLine { mark, pin, text }))
        .unwrap_or(PadLine { mark: None, pin: false, text: line })
}

/// The stored form of a new line, ending in a line break: every control character and line or
/// paragraph separator becomes a space, the ends are trimmed, and the header is stamped.
pub fn format_pad_line(text: &str, mark: Option<PadMark>, pin: bool) -> Result<String, PadRefusal> {
    let one_line: String = text.chars().map(|c| if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') { ' ' } else { c }).collect();
    let text = one_line.trim();
    if text.is_empty() {
        return Err(PadRefusal::LineEmpty);
    }
    let &(head, _, _) = HEADERS
        .iter()
        .find(|&&(_, m, p)| m == mark && p == pin)
        .expect("HEADERS covers every mark and pin combination");
    Ok(format!("[{head}] {text}\n"))
}

/// The non-blank lines of a pad's text, read back, oldest first.
pub fn pad_lines(markdown: &str) -> impl Iterator<Item = PadLine<'_>> {
    markdown.lines().filter(|line| !line.trim().is_empty()).map(parse_pad_line)
}

/// The counts the board's layout reads from the pad's Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadBoardCounts {
    /// `notes.pad.newest_whole`: the newest unpinned lines shown whole (default 8).
    pub newest_whole: usize,
    /// `notes.pad.folded_shown`: older lines shown as titles; the rest are counted (default 16).
    pub folded_shown: usize,
    /// `notes.pad.fold_words`: the words a folded line's title keeps (default 6).
    pub fold_words: usize,
}

impl Default for PadBoardCounts {
    fn default() -> Self {
        Self { newest_whole: 8, folded_shown: 16, fold_words: 6 }
    }
}

/// An older line, folded to its first words; `title` ends in `…` when words were left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoldedPadLine {
    pub mark: Option<PadMark>,
    pub title: String,
}

/// The pad as the board shows it. `pinned` is every pinned line whole: it stands in the section's
/// floor, beside the readers' line, and is never shed (FIX 8146).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PadBoardLayout<'a> {
    pub line_count: usize,
    pub pinned: Vec<PadLine<'a>>,
    /// Unpinned lines older than the folded ones: counted, not shown (`older: +N`).
    pub older_hidden: usize,
    pub folded: Vec<FoldedPadLine>,
    pub whole: Vec<PadLine<'a>>,
}

/// Lays a pad out for the board: every pinned line whole; of the unpinned, the newest whole, the
/// ones before them folded to their first words, and the rest counted.
pub fn pad_board_layout(markdown: &str, counts: PadBoardCounts) -> PadBoardLayout<'_> {
    let newest_whole = counts.newest_whole.min(PAD_COUNT_CEILING);
    let folded_shown = counts.folded_shown.min(PAD_COUNT_CEILING);
    let fold_words = counts.fold_words.min(PAD_COUNT_CEILING);
    let lines: Vec<PadLine<'_>> = pad_lines(markdown).collect();
    let (pinned, unpinned): (Vec<_>, Vec<_>) = lines.iter().copied().partition(|line| line.pin);
    let newest = unpinned.len().saturating_sub(newest_whole);
    let hidden = newest.saturating_sub(folded_shown);
    PadBoardLayout {
        line_count: lines.len(),
        pinned,
        older_hidden: hidden,
        folded: unpinned[hidden..newest].iter().map(|line| FoldedPadLine { mark: line.mark, title: fold_title(line.text, fold_words) }).collect(),
        whole: unpinned[newest..].to_vec(),
    }
}

fn fold_title(text: &str, fold_words: usize) -> String {
    let mut words = text.split_whitespace();
    let mut title = words.by_ref().take(fold_words).collect::<Vec<_>>().join(" ");
    if words.next().is_some() {
        title.push('…');
    }
    title
}

/// A sealed pad's text as the Dreamer's review reads it: every `scratch` line blanked to spaces,
/// so it never reaches the model and every byte offset still indexes the stored text; with it,
/// the byte range of each `keep` line's text (after its header) that holds any text.
pub fn pad_review_text(markdown: &str) -> (String, Vec<Range<usize>>) {
    let mut text = String::with_capacity(markdown.len());
    let mut keep = Vec::new();
    let mut at = 0;
    for line in markdown.split_inclusive('\n') {
        let body = line.strip_suffix('\n').unwrap_or(line);
        let parsed = parse_pad_line(body);
        if parsed.mark == Some(PadMark::Scratch) {
            text.extend(std::iter::repeat_n(' ', body.len()));
            text.push_str(&line[body.len()..]);
        } else {
            if parsed.mark == Some(PadMark::Keep) && !parsed.text.trim().is_empty() {
                keep.push(at + body.len() - parsed.text.len()..at + body.len());
            }
            text.push_str(line);
        }
        at += line.len();
    }
    (text, keep)
}

/// A sealed pad's text as the review's one re-ask reads it (FIX 2240): only the lines that hold a
/// whole `missed` range stay; every other line is blanked to spaces, so every byte offset still
/// indexes the stored text. One pass over the lines and one over the sorted ranges.
pub fn pad_reask_text(markdown: &str, missed: &[Range<usize>]) -> String {
    let mut ranges: Vec<&Range<usize>> = missed.iter().collect();
    ranges.sort_unstable_by_key(|range| range.start);
    let mut next = 0;
    let mut text = String::with_capacity(markdown.len());
    let mut at = 0;
    for line in markdown.split_inclusive('\n') {
        let body = line.strip_suffix('\n').unwrap_or(line);
        let end = at + body.len();
        while next < ranges.len() && ranges[next].start < at {
            next += 1;
        }
        let mut held = false;
        let mut look = next;
        while look < ranges.len() && ranges[look].start <= end {
            held |= ranges[look].end <= end;
            look += 1;
        }
        if held {
            text.push_str(line);
        } else {
            text.extend(std::iter::repeat_n(' ', body.len()));
            text.push_str(&line[body.len()..]);
        }
        at += line.len();
    }
    text
}

/// One line a recall matched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PadRecallLine {
    /// The line's place among the pad's non-blank lines, from 0 for the oldest.
    pub index: usize,
    pub mark: Option<PadMark>,
    pub pin: bool,
    pub text: String,
}

/// What a recall over one pad found: how many lines matched, and the newest `recall_lines` of
/// them, newest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PadRecall {
    pub matched: usize,
    pub lines: Vec<PadRecallLine>,
}

/// The words a recall query asks for: case-folded, each once.
pub fn recall_words(query: &str) -> Vec<String> {
    let mut words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    words.sort();
    words.dedup();
    words
}

/// Searches the whole pad, folded lines included, for the lines that hold every word of `query`,
/// case-folded. `recall_lines` is `notes.pad.recall_lines` (default 16), under the ceiling.
pub fn pad_recall(markdown: &str, query: &str, recall_lines: usize) -> Result<PadRecall, PadRefusal> {
    let words = recall_words(query);
    if words.is_empty() || query.len() > RECALL_QUERY_MAX_BYTES {
        return Err(PadRefusal::QueryUnusable);
    }
    let matching: Vec<(usize, PadLine<'_>)> = pad_lines(markdown).enumerate().filter(|(_, line)| recall_matches(line.text, &words)).collect();
    let lines = matching
        .iter()
        .rev()
        .take(recall_lines.min(PAD_COUNT_CEILING))
        .map(|(index, line)| PadRecallLine { index: *index, mark: line.mark, pin: line.pin, text: line.text.to_owned() })
        .collect();
    Ok(PadRecall { matched: matching.len(), lines })
}

/// Whether a line answers a recall: its text holds every query word, case-folded. The one match
/// rule, so a later ruling (ranked, any word) changes it here.
pub fn recall_matches(text: &str, words: &[String]) -> bool {
    let text = text.to_lowercase();
    words.iter().all(|word| text.contains(word.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_header_reads_back_and_an_unknown_one_reads_whole() {
        for &(name, mark, pin) in &HEADERS {
            let line = format!("[{name}] the text");
            assert_eq!(parse_pad_line(&line), PadLine { mark, pin, text: "the text" });
            assert_eq!(format_pad_line(" the\ttext\u{2028}", mark, pin).unwrap(), format!("[{name}] the text\n"));
        }
        assert_eq!(parse_pad_line("[keepx] a"), PadLine { mark: None, pin: false, text: "[keepx] a" });
        assert_eq!(parse_pad_line("[-] [keep] a").text, "[keep] a", "text after the header is never a mark");
        assert_eq!(format_pad_line(" \n\t ", None, false), Err(PadRefusal::LineEmpty));
    }

    #[test]
    fn fix_8146_every_pinned_line_is_whole_and_older_lines_fold() {
        let mut pad = String::from("[pin] the plan\n");
        for n in 0..30 {
            pad.push_str(&format_pad_line(&format!("line {n} one two three four five six"), None, false).unwrap());
        }
        let layout = pad_board_layout(&pad, PadBoardCounts::default());
        assert_eq!(layout.line_count, 31);
        assert_eq!(layout.pinned, vec![PadLine { mark: None, pin: true, text: "the plan" }]);
        assert_eq!(layout.whole.len(), 8);
        assert_eq!(layout.whole[7].text, "line 29 one two three four five six");
        assert_eq!(layout.folded.len(), 16);
        assert_eq!(layout.folded[0].title, "line 6 one two three four…");
        assert_eq!(layout.older_hidden, 6);
    }

    #[test]
    fn fix_2240_review_blanks_scratch_and_reask_keeps_only_missed_lines() {
        let pad = "[keep] alpha\n[scratch] secret plan\n[-] beta\n";
        let (text, keep) = pad_review_text(pad);
        assert_eq!(text.len(), pad.len(), "every byte offset still indexes the stored text");
        assert!(!text.contains("secret"));
        assert_eq!(keep, vec![7..12]);
        assert_eq!(&pad[keep[0].clone()], "alpha");
        let beta = pad.find("beta").unwrap();
        let reask = pad_reask_text(pad, &[beta..beta + 4]);
        assert_eq!(reask.len(), pad.len());
        assert!(reask.contains("[-] beta") && !reask.contains("alpha"));
        assert_eq!(pad_reask_text(pad, &[0..pad.len()]).trim(), "", "a range across lines holds no line");
    }

    #[test]
    fn recall_answers_the_newest_matches_first_and_counts_the_rest() {
        let mut pad = String::new();
        for n in 0..20 {
            pad.push_str(&format_pad_line(&format!("Deploy step {n}"), Some(PadMark::Keep), n == 3).unwrap());
        }
        let found = pad_recall(&pad, "STEP deploy step", 16).unwrap();
        assert_eq!(found.matched, 20);
        assert_eq!(found.lines.len(), 16);
        assert_eq!(found.lines[0].index, 19);
        assert_eq!(pad_recall(&pad, "  ", 16), Err(PadRefusal::QueryUnusable));
        assert_eq!(pad_recall(&pad, &"a ".repeat(3000), 16), Err(PadRefusal::QueryUnusable));
    }

    proptest::proptest! {
        #[test]
        fn review_and_reask_keep_every_offset(lines in proptest::collection::vec(("(-|keep|scratch|pin keep)", "[a-z é]{0,12}"), 0..12)) {
            let pad: String = lines.iter().map(|(head, text)| format!("[{head}] {text}\n")).collect();
            let (text, keep) = pad_review_text(&pad);
            proptest::prop_assert_eq!(text.len(), pad.len());
            for range in &keep {
                proptest::prop_assert_eq!(&text[range.clone()], &pad[range.clone()]);
            }
            proptest::prop_assert_eq!(pad_reask_text(&pad, &keep).len(), pad.len());
        }
    }
}

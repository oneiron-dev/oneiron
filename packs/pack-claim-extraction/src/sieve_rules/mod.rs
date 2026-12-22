// PORTED FROM crates/oneiron/src/dreamer_wake/sieve/rules.rs @ fc850abbb26
//! The sieve's rules: the date and name spans of one chunk of text, as byte ranges, each with the rule class that
//! sets its confidence. With `RuleClass` from `crates/oneiron-wake-contract/src/dreamer_wake/sieve/rules.rs` and
//! `DATE_PATTERNS` from `crates/oneiron-records/src/dreamer_wake/sieve/rules.rs`.
//!
//! Rules flag; they do not judge. A span a rule is unsure of keeps its place with a lower confidence. Text inside
//! code (a fenced block or an inline code span) is not prose and is never read for names or dates. An inline code
//! span runs from a backtick to the next on its line within `inline_code_bytes` ([`SieveBounds`]); a backtick with none in reach is
//! plain text.
//!
//! A long text is read one segment at a time, so one pass's work stays within its bound. Every span a rule flags
//! is short: a run of space inside a date holds at most 8 characters, a temporal phrase longer than
//! `phrase_bytes` is no date (the phrase reader reads at most that a step, and reads past a longer phrase whole,
//! as the query reader reads it), and a run of capitalized words or of katakana longer than `name_bytes` is no
//! name. So a segment's window sees whole every span that starts in the segment, and each rule reads on in the
//! next segment from where it stood: a text reads the same, span for span, in one segment or many.

use core_pack_api::temporal::{OpenPhrase, temporal_phrase_steps};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::sieve_words::{
    CodeRange, Opening, capitalized_runs, code_ranges, in_sentence_at, katakana_runs, words,
};

/// Which rule flagged a span. Each class has its own confidence on the sieve's policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleClass {
    /// A calendar date with its numbers: `2026-10-12`, `Oct 12`, `10月12日`.
    AbsoluteDate,
    /// A time relative to the turn that the phrase reader resolves: `last week`, `3 days ago`, `明日`.
    RelativeDate,
    /// A time the rules cannot pin: `last several weeks`, a bare weekday, a slash pair such as `3/4`.
    VagueDate,
    /// A run of capitalized words inside a sentence, or of two or more words.
    Name,
    /// One capitalized word opening a sentence: as often a plain word.
    InitialName,
    /// A katakana run: a foreign name or a loanword.
    KatakanaName,
}

impl RuleClass {
    #[must_use]
    pub const fn is_date(self) -> bool {
        matches!(
            self,
            Self::AbsoluteDate | Self::RelativeDate | Self::VagueDate
        )
    }
}

/// One flagged span: byte offsets into the chunk's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleSpan {
    pub start: usize,
    pub end: usize,
    pub class: RuleClass,
}

/// How many date patterns the rules hold.
pub const DATE_PATTERNS: usize = 9;
/// The longest text one date pattern matches, with every space and digit at its widest in UTF-8.
const LONGEST_DATE_BYTES: usize = 128;

/// The rules' byte bounds: Settings under `extract.screen.` (the pack brief, section 9, reconciler R1), handed in.
/// Part of the rules: other values are another rules version, and a [`Carry`] left under one is read on under the
/// same. The window, the most text one segment's rules read, is `segment_bytes + segment_reach`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SieveBounds {
    /// Where a segment of a longer text may end at the latest.
    pub segment_bytes: usize,
    /// How far past `segment_bytes` a segment's rules read, so its end falls outside every span they see across it.
    pub segment_reach: usize,
    /// The longest inline code span, backticks included: inside the reach, so a window always sees whether a
    /// backtick before its cut opens one.
    pub inline_code_bytes: usize,
    /// The longest temporal phrase, and the most text one step of the phrase reader reads, for the same reason.
    pub phrase_bytes: usize,
    /// The longest name: a longer run of capitalized words or of katakana is running text, not a name.
    pub name_bytes: usize,
}

impl SieveBounds {
    /// Today's values, the old file's constants.
    pub const TODAY: Self = Self {
        segment_bytes: 4096,
        segment_reach: 512,
        inline_code_bytes: 256,
        phrase_bytes: 256,
        name_bytes: 256,
    };

    /// The most text one segment's rules read.
    #[must_use]
    pub const fn window(self) -> usize {
        self.segment_bytes + self.segment_reach
    }

    /// Refuses, by the bound's name, values under which a window would not see whole every span that starts in
    /// its segment, or a carry's offsets would not fit.
    pub fn check(self) -> Result<Self, SieveRefusal> {
        let refuse = |bound| Err(SieveRefusal::BoundOutOfRange { bound });
        if self.segment_bytes < 8 {
            return refuse("segment_bytes");
        }
        if self.segment_reach < LONGEST_DATE_BYTES
            || self.segment_bytes.saturating_add(self.segment_reach) > usize::from(u16::MAX)
        {
            return refuse("segment_reach");
        }
        for (bound, value) in [
            ("inline_code_bytes", self.inline_code_bytes),
            ("phrase_bytes", self.phrase_bytes),
            ("name_bytes", self.name_bytes),
        ] {
            if value == 0 || value > self.segment_reach {
                return refuse(bound);
            }
        }
        Ok(self)
    }
}

/// What the text before a segment leaves its reading, so the segment reads on as one reading of the whole text
/// would: whether it starts inside a sentence, inside a fenced code block (and inside the line that closes it),
/// inside an inline code span, on a line that holds only space so far, and inside a word, a run of capitalized
/// words or a katakana run a cut split; where each date pattern, the phrase reader and the dates kept read on
/// from, in bytes into it; and the phrase the phrase reader is inside. The spine stores it between passes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Carry {
    pub in_sentence: bool,
    pub in_fence: bool,
    pub closing_fence: bool,
    pub in_code: bool,
    pub blank_line: bool,
    pub in_word: bool,
    pub in_name: bool,
    pub in_kana: bool,
    /// Where each date pattern's last match before the segment ends.
    pub dates: [u16; DATE_PATTERNS],
    /// Where the phrase reader's last step before it ends.
    pub phrase: u16,
    /// The phrase that step leaves open: one longer than a step.
    pub open: OpenPhrase,
    /// Where the last date kept before it ends: no span starts before.
    pub held: u16,
}

/// Why the rules refused, each by its own name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SieveRefusal {
    /// The segment's start is past the text or inside a character.
    SegmentStartOutOfText,
    /// A byte bound of [`SieveBounds`] breaks the rules' reach: the field's name.
    BoundOutOfRange { bound: &'static str },
}

/// One segment's reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    /// Where the segment ends, and the next starts.
    pub end: usize,
    /// Its spans, as offsets into the whole text.
    pub spans: Vec<RuleSpan>,
    /// What it leaves the next segment.
    pub carry: Carry,
    /// The bytes its rules read.
    pub read: usize,
}

/// The rules' reading of one window, in offsets into it: its spans; its code; its words, runs of capitalized words
/// and katakana runs, names or not; each date pattern's matches, the phrase reader's steps and the dates kept; and
/// every extent a rule considered, inline code span and fence line, which a cut does best not to split.
struct Seen {
    spans: Vec<RuleSpan>,
    code: Vec<CodeRange>,
    /// Fence lines, each with whether it closes a block.
    fences: Vec<(usize, usize, bool)>,
    words: Vec<(usize, usize)>,
    names: Vec<(usize, usize)>,
    kana: Vec<(usize, usize)>,
    /// Each match with its pattern's index.
    matches: Vec<(usize, usize, usize)>,
    steps: Vec<(usize, usize)>,
    /// Each step's start and the phrase it leaves open.
    opens: Vec<(usize, OpenPhrase)>,
    kept: Vec<(usize, usize)>,
    cover: Vec<(usize, usize)>,
}

/// What the date rules scan in a window: each pattern's matches, with the pattern's index, and the phrase reader's
/// steps, each with its class if it is a phrase and the phrase it leaves open.
struct Scan {
    matches: Vec<(usize, RuleSpan)>,
    steps: Vec<(usize, usize, Option<RuleClass>, OpenPhrase)>,
}

const MONTHS: &str = "jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|june?|july?|aug(?:ust)?|sep(?:t(?:ember)?)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?";

/// The compiled date patterns. The caller builds them once and reads as many segments as it likes with them.
pub struct Rules {
    dates: [(Regex, RuleClass); DATE_PATTERNS],
    bounds: SieveBounds,
}

impl Default for Rules {
    fn default() -> Self {
        Self::new(SieveBounds::TODAY).expect("today's bounds hold")
    }
}

impl Rules {
    /// Compiles the nine fixed date patterns under checked `bounds`. `regex` matches in time linear in the text: no
    /// pattern runs long.
    pub fn new(bounds: SieveBounds) -> Result<Self, SieveRefusal> {
        let bounds = bounds.check()?;
        let digit = "[0-9０-９]";
        let patterns = [
            (r"\b\d{4}[-/.]\d{1,2}[-/.]\d{1,2}\b".to_owned(), RuleClass::AbsoluteDate),
            (
                format!(r"(?i)\b(?:{MONTHS})\.?\s{{1,8}}\d{{1,2}}(?:st|nd|rd|th)?\b(?:,?\s{{1,8}}\d{{4}}\b)?"),
                RuleClass::AbsoluteDate,
            ),
            (
                format!(
                    r"(?i)\b\d{{1,2}}(?:st|nd|rd|th)?\s{{1,8}}(?:of\s{{1,8}})?(?:{MONTHS})\b\.?(?:,?\s{{1,8}}\d{{4}}\b)?"
                ),
                RuleClass::AbsoluteDate,
            ),
            (
                r"(?i)\b(?:january|february|march|april|june|july|august|september|october|november|december)\s{1,8}\d{4}\b".to_owned(),
                RuleClass::AbsoluteDate,
            ),
            (
                format!("(?:{digit}{{2,4}}年)?{digit}{{1,2}}月(?:{digit}{{1,2}}日)?|{digit}{{4}}年"),
                RuleClass::AbsoluteDate,
            ),
            (
                "明後日|一昨日|今日|明日|昨日|今週|来週|先週|今月|来月|先月|今年|来年|去年|昨年|今朝|今夜|今晩".to_owned(),
                RuleClass::RelativeDate,
            ),
            ("[月火水木金土日]曜日?".to_owned(), RuleClass::VagueDate),
            (r"(?i)\b(?:mon|tues|wednes|thurs|fri|satur|sun)day\b".to_owned(), RuleClass::VagueDate),
            (r"\b\d{1,2}/\d{1,2}(?:/\d{2,4})?\b".to_owned(), RuleClass::VagueDate),
        ];
        let dates = patterns.map(|(pattern, class)| {
            (
                Regex::new(&pattern).expect("a fixed pattern compiles"),
                class,
            )
        });
        Ok(Self { dates, bounds })
    }

    /// The segment of `text` from `at` (a character boundary), read with what the text before it leaves. A rest
    /// that fits in the bounds' window is one segment. A longer one is read to the window and ends in the second
    /// half of `segment_bytes`, after a line break, else a sentence end, else a space, else any character: where
    /// no word, no extent its rules considered, no inline code span and no fence line runs across, else where none
    /// shorter than half a segment does, else at `segment_bytes`. The segment keeps every span that starts before
    /// its end, whole, since no span is longer than the window reads past it, and its carry tells the next segment
    /// where each rule stood. Its work is bounded by the window, whatever the text's length.
    pub fn segment(&self, text: &str, at: usize, carry: Carry) -> Result<Segment, SieveRefusal> {
        if !text.is_char_boundary(at) {
            return Err(SieveRefusal::SegmentStartOutOfText);
        }
        let rest = &text[at..];
        let end = if rest.len() <= self.bounds.window() {
            text.len()
        } else {
            at + floor_boundary(rest, self.bounds.window())
        };
        let line_start = at == 0 || text.as_bytes().get(at - 1) == Some(&b'\n') || carry.blank_line;
        let seen = self.read(text, (at, end), carry, line_start);
        let shift = |spans: Vec<RuleSpan>, cut: usize| -> Vec<RuleSpan> {
            spans
                .into_iter()
                .filter(|span| span.start < cut)
                .map(|span| RuleSpan {
                    start: at + span.start,
                    end: at + span.end,
                    ..span
                })
                .collect()
        };
        if end == text.len() {
            return Ok(Segment {
                end,
                spans: shift(seen.spans, end - at),
                carry: Carry::default(),
                read: end - at,
            });
        }
        let window = &text[at..end];
        let short: Vec<(usize, usize)> = seen
            .cover
            .iter()
            .copied()
            .filter(|&(start, end)| end - start < self.bounds.segment_bytes / 2)
            .collect();
        let segment_bytes = self.bounds.segment_bytes;
        let cut = cut_in(window, &merged(seen.cover), segment_bytes)
            .or_else(|| cut_in(window, &merged(short), segment_bytes))
            .unwrap_or_else(|| floor_boundary(window, segment_bytes));
        let inside = |fenced: bool| {
            seen.code
                .iter()
                .any(|range| range.fenced == fenced && range.start < cut && cut < range.end)
        };
        let closing_fence = seen
            .fences
            .iter()
            .any(|&(start, end, closes)| closes && start < cut && cut < end);
        let splits = |extents: &[(usize, usize)]| {
            extents.iter().any(|&(start, end)| start < cut && cut < end)
        };
        let before = &window[..cut];
        let blank = |line: &str| line.chars().all(char::is_whitespace);
        let blank_line = before
            .rfind('\n')
            .map_or(line_start && blank(before), |newline| {
                blank(&before[newline + 1..])
            });
        let dates = std::array::from_fn(|pattern| {
            past(
                seen.matches
                    .iter()
                    .filter(|&&(of, ..)| of == pattern)
                    .map(|&(_, start, end)| (start, end)),
                cut,
            )
        });
        Ok(Segment {
            end: at + cut,
            carry: Carry {
                in_sentence: in_sentence_at(before, carry.in_sentence),
                in_fence: inside(true),
                closing_fence,
                in_code: inside(false),
                blank_line,
                in_word: splits(&seen.words),
                in_name: splits(&seen.names),
                in_kana: splits(&seen.kana),
                dates,
                phrase: past(seen.steps.iter().copied(), cut),
                open: seen
                    .opens
                    .iter()
                    .take_while(|&&(start, _)| start < cut)
                    .last()
                    .map_or(carry.open, |&(_, open)| open),
                held: past(seen.kept.iter().copied(), cut),
            },
            spans: shift(seen.spans, cut),
            read: window.len(),
        })
    }

    /// The rules' reading of `text[from..to]` from the state `carry` leaves it: every date and name span, in text
    /// order, none overlapping and none inside code, and what a cut does best not to split. A run a cut split goes
    /// on from the text before, the rest of one too long to be a name, and the rest of a word a cut split opens no
    /// run. Each list is filtered against the next in one ordered sweep, so a flood of spans costs its length, not
    /// its square.
    fn read(&self, text: &str, (from, to): (usize, usize), carry: Carry, line_start: bool) -> Seen {
        let window = &text[from..to];
        let (code, fences) = code_ranges(window, carry, line_start, self.bounds.inline_code_bytes);
        let Scan { matches, steps } = self.scan(text, (from, to), carry);
        let mut dates: Vec<RuleSpan> = matches
            .iter()
            .map(|&(_, span)| span)
            .chain(steps.iter().filter_map(|&(start, end, class, _)| {
                class.map(|class| RuleSpan { start, end, class })
            }))
            .collect();
        dates.sort_by_key(|span| (span.start, std::cmp::Reverse(span.end)));
        let parsed = words(window, carry.in_sentence);
        let opening = if carry.in_name {
            Opening::Continues
        } else if carry.in_word {
            Opening::Rest
        } else {
            Opening::Fresh
        };
        let runs = capitalized_runs(window, &parsed, opening);
        let kana = katakana_runs(window);
        let mut names: Vec<RuleSpan> = runs
            .iter()
            .skip(usize::from(carry.in_name))
            .chain(kana.iter().filter(|run| !carry.in_kana || run.start > 0))
            .filter(|name| name.end - name.start <= self.bounds.name_bytes)
            .copied()
            .collect();
        names.sort_by_key(|span| (span.start, span.end));
        let extents = |spans: &[RuleSpan]| -> Vec<(usize, usize)> {
            spans.iter().map(|span| (span.start, span.end)).collect()
        };
        let (runs, kana) = (extents(&runs), extents(&kana));
        let words: Vec<(usize, usize)> = parsed.iter().map(|word| (word.start, word.end)).collect();
        let matches: Vec<(usize, usize, usize)> = matches
            .iter()
            .map(|&(pattern, span)| (pattern, span.start, span.end))
            .collect();
        let opens = steps
            .iter()
            .map(|&(start, .., open)| (start, open))
            .collect();
        let steps: Vec<(usize, usize)> =
            steps.iter().map(|&(start, end, ..)| (start, end)).collect();
        let cover = matches
            .iter()
            .map(|&(_, start, end)| (start, end))
            .chain(steps.iter().copied())
            .chain(runs.iter().copied())
            .chain(kana.iter().copied())
            .chain(words.iter().copied())
            .chain(
                code.iter()
                    .filter(|range| !range.fenced)
                    .map(|range| (range.start, range.end)),
            )
            .chain(fences.iter().map(|&(start, end, _)| (start, end)))
            .collect();
        let blocks: Vec<(usize, usize)> =
            code.iter().map(|range| (range.start, range.end)).collect();
        let held = usize::from(carry.held);
        let mut spans = longest_first(&mut clear_of(dates, &blocks), held);
        let kept = extents(&spans);
        // A date the segment before kept runs into this one: no span here overlaps it.
        let taken: Vec<(usize, usize)> = (held > 0)
            .then_some((0, held))
            .into_iter()
            .chain(kept.iter().copied())
            .collect();
        spans.extend(clear_of(clear_of(names, &blocks), &taken));
        spans.sort_by_key(|span| (span.start, span.end));
        Seen {
            spans,
            code,
            fences,
            words,
            names: runs,
            kana,
            matches,
            steps,
            opens,
            kept,
            cover,
        }
    }

    /// Each date pattern's matches in `text[from..to]`, with the pattern's index, and the phrase reader's steps,
    /// each with its class if it is a phrase, in offsets into the window. Each reads on from where `carry` says it
    /// stood. A pattern reads its word edges in the text itself. The phrase reader reads the two characters before
    /// `from` too, so the rest of a word or a number is no token (whether the one before is part of one turns on
    /// the one before it), and starts at the first token past where it stood, inside the phrase it left open.
    fn scan(&self, text: &str, (from, to): (usize, usize), carry: Carry) -> Scan {
        let hay = &text[..to];
        let mut matches = Vec::new();
        for (index, (pattern, class)) in self.dates.iter().enumerate() {
            let mut at = (from + usize::from(carry.dates[index])).min(to);
            while let Some(found) = pattern.find_at(hay, at) {
                if found.end() == found.start() {
                    break;
                }
                matches.push((
                    index,
                    RuleSpan {
                        start: found.start() - from,
                        end: found.end() - from,
                        class: *class,
                    },
                ));
                at = found.end();
            }
        }
        let context = text[..from]
            .char_indices()
            .rev()
            .nth(1)
            .map_or(from, |(at, _)| from - at);
        let steps = temporal_phrase_steps(
            &text[from - context..to],
            context + usize::from(carry.phrase),
            self.bounds.phrase_bytes,
            carry.open,
            to == text.len(),
        )
        .expect("a window is under the phrase reader's ceiling")
        .into_iter()
        .map(|step| {
            let class = step.phrase.map(|resolved| {
                if resolved {
                    RuleClass::RelativeDate
                } else {
                    RuleClass::VagueDate
                }
            });
            (step.start - context, step.end - context, class, step.open)
        })
        .collect();
        Scan { matches, steps }
    }
}

/// The last character boundary of `text` at or before `at`, past its first character.
fn floor_boundary(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    if at == 0 {
        text.chars().next().map_or(0, char::len_utf8)
    } else {
        at
    }
}

/// `extents` sorted, with every overlapping pair joined: a cut may fall where two of them only touch.
fn merged(mut extents: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    extents.sort_unstable();
    let mut joined: Vec<(usize, usize)> = Vec::with_capacity(extents.len());
    for (start, end) in extents {
        match joined.last_mut() {
            Some(last) if start < last.1 => last.1 = last.1.max(end),
            _ => joined.push((start, end)),
        }
    }
    joined
}

/// Where a segment of `window` may end: the last point in the second half of `segment_bytes` after a line break,
/// else a sentence end, else a space, else any character, inside none of `cover` (sorted, disjoint).
fn cut_in(window: &str, cover: &[(usize, usize)], segment_bytes: usize) -> Option<usize> {
    let limit = floor_boundary(window, segment_bytes);
    let clear = |cut: usize| {
        let next = cover.partition_point(|&(_, end)| end <= cut);
        cover.get(next).is_none_or(|&(start, _)| cut <= start)
    };
    let points = || {
        window[..limit]
            .char_indices()
            .rev()
            .map(|(index, ch)| (index, ch, index + ch.len_utf8()))
            .take_while(|&(_, _, cut)| cut > segment_bytes / 2)
    };
    let ends: [&dyn Fn(usize, char) -> bool; 4] = [
        &|_, ch| ch == '\n',
        &|index, ch| ends_sentence(window, index, ch),
        &|_, ch| ch.is_whitespace(),
        &|_, _| true,
    ];
    ends.into_iter().find_map(|ends| {
        points()
            .find(|&(index, ch, cut)| ends(index, ch) && clear(cut))
            .map(|(_, _, cut)| cut)
    })
}

/// Whether the character at `index` of `text` ends a sentence: a CJK full stop, or `.`, `!` or `?` before a space.
fn ends_sentence(text: &str, index: usize, ch: char) -> bool {
    matches!(ch, '。' | '！' | '？')
        || (matches!(ch, '.' | '!' | '?') && text[index + 1..].starts_with(char::is_whitespace))
}

/// Keeps, of overlapping spans, the one that starts first and then the longest, none starting before `held`.
fn longest_first(spans: &mut [RuleSpan], held: usize) -> Vec<RuleSpan> {
    spans.sort_by_key(|span| (span.start, std::cmp::Reverse(span.end)));
    let mut end = held;
    let mut kept: Vec<RuleSpan> = Vec::with_capacity(spans.len());
    for span in &*spans {
        if end <= span.start {
            kept.push(*span);
            end = span.end;
        }
    }
    kept
}

/// How far past `cut` the extent of `extents` that runs across it reaches; 0 for none.
fn past(extents: impl IntoIterator<Item = (usize, usize)>, cut: usize) -> u16 {
    extents
        .into_iter()
        .filter(|&(start, end)| start < cut && cut < end)
        .map(|(_, end)| u16::try_from(end - cut).unwrap_or(u16::MAX))
        .max()
        .unwrap_or(0)
}

/// The spans, sorted by start, that overlap none of `blocks` (sorted and disjoint), in one pass over both.
fn clear_of(spans: Vec<RuleSpan>, blocks: &[(usize, usize)]) -> Vec<RuleSpan> {
    let mut next = 0;
    spans
        .into_iter()
        .filter(|span| {
            while blocks.get(next).is_some_and(|&(_, end)| end <= span.start) {
                next += 1;
            }
            blocks.get(next).is_none_or(|&(start, _)| span.end <= start)
        })
        .collect()
}

#[cfg(test)]
mod tests;

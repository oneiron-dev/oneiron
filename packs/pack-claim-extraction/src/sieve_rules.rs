// PORTED FROM crates/oneiron/src/dreamer_wake/sieve/rules.rs @ fc850abbb26
//! The sieve's rules: the date and name spans of one chunk of text, as byte ranges, each with the rule class that
//! sets its confidence. With `RuleClass` from `crates/oneiron-wake-contract/src/dreamer_wake/sieve/rules.rs` and
//! `DATE_PATTERNS` from `crates/oneiron-records/src/dreamer_wake/sieve/rules.rs`.
//!
//! Rules flag; they do not judge. A span a rule is unsure of keeps its place with a lower confidence. Text inside
//! code (a fenced block or an inline code span) is not prose and is never read for names or dates. An inline code
//! span runs from a backtick to the next on its line within [`INLINE_CODE_BYTES`]; a backtick with none in reach is
//! plain text.
//!
//! A long text is read one segment at a time, so one pass's work stays within its bound. Every span a rule flags
//! is short: a run of space inside a date holds at most 8 characters, a temporal phrase longer than
//! [`PHRASE_BYTES`] is no date (the phrase reader reads at most that a step, and reads past a longer phrase whole,
//! as the query reader reads it), and a run of capitalized words or of katakana longer than [`NAME_BYTES`] is no
//! name. So a segment's window sees whole every span that starts in the segment, and each rule reads on in the
//! next segment from where it stood: a text reads the same, span for span, in one segment or many.

use serde::{Deserialize, Serialize};

use crate::temporal::OpenPhrase;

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
/// Where a segment of a longer text may end at the latest. Part of the rules: a later value is a later rules
/// version.
pub const SEGMENT_BYTES: usize = 4096;
/// How far past [`SEGMENT_BYTES`] a segment's rules read, so its end falls outside every span they see across it.
pub const SEGMENT_REACH: usize = 512;
/// The most text one segment's rules read.
pub const SEGMENT_WINDOW: usize = SEGMENT_BYTES + SEGMENT_REACH;
/// The longest inline code span, backticks included: well inside [`SEGMENT_REACH`], so a window always sees
/// whether a backtick before its cut opens one.
pub const INLINE_CODE_BYTES: usize = 256;
/// The longest temporal phrase, and the most text one step of the phrase reader reads, for the same reason.
const PHRASE_BYTES: usize = 256;
/// The longest name: a longer run of capitalized words or of katakana is running text, not a name.
const NAME_BYTES: usize = 256;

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

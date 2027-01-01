// PORTED FROM crates/oneiron-contracts/src/temporal.rs @ fc850abbb26
//! Temporal phrase grammar shared by whole-text and bounded reads.

use std::borrow::Cow;
use std::cell::Cell;
use std::ops::Range;

use super::{
    TEMPORAL_MAX_COUNT, TEMPORAL_MAX_PHRASES, TemporalExpression, TemporalRefusal, TemporalUnit,
    WeekdayRelation,
};

pub(crate) enum Reading {
    Skip,
    /// A vague time is still a phrase, even without a resolvable expression.
    Phrase(Option<TemporalExpression>),
}

pub(crate) fn read_phrases<T>(
    words: &[Cow<'_, str>],
    mut report: impl FnMut(Range<usize>, Option<TemporalExpression>) -> T,
) -> Result<Vec<T>, TemporalRefusal> {
    let tokens = Tokens::new(words);
    let mut phrases = Vec::new();
    let mut start = 0;
    while start < words.len() {
        let (end, reading) = tokens.scan(start);
        if let Reading::Phrase(expression) = reading {
            if phrases.len() == TEMPORAL_MAX_PHRASES {
                return Err(TemporalRefusal::TooManyPhrases);
            }
            phrases.push(report(start..end, expression));
        }
        start = end;
    }
    Ok(phrases)
}

impl Tokens<'_> {
    /// Returns the next token to read, even for a count without a time. Restarting inside
    /// `half a year` would make it read as `a year`.
    pub(crate) fn scan(&self, index: usize) -> (usize, Reading) {
        let one = |expression| (index + 1, Reading::Phrase(Some(expression)));
        match self.get(index) {
            Some("recent") => one(TemporalExpression::Recent),
            Some("yesterday") => one(TemporalExpression::Yesterday),
            Some("today" | "tonight") => one(TemporalExpression::Calendar {
                unit: TemporalUnit::Day,
                offset: 0,
            }),
            Some("tomorrow") => one(TemporalExpression::Calendar {
                unit: TemporalUnit::Day,
                offset: 1,
            }),
            Some(anchor @ ("last" | "past" | "this" | "next")) => {
                match anchored_hint(self, index, anchor) {
                    Some((end, expression)) => (end, Reading::Phrase(expression)),
                    None => (index + 1, Reading::Skip),
                }
            }
            _ => ago_hint(self, index),
        }
    }
}

/// `last|past|this|next` followed by a unit, a weekday, or a count of units.
fn anchored_hint(
    tokens: &Tokens<'_>,
    index: usize,
    anchor: &str,
) -> Option<(usize, Option<TemporalExpression>)> {
    let next = tokens.get(index + 1)?;
    let two = |expression| Some((index + 2, Some(expression)));
    match (anchor, next) {
        ("last", "night") => return two(TemporalExpression::Yesterday),
        ("this", "morning" | "afternoon" | "evening") => {
            return two(TemporalExpression::Calendar {
                unit: TemporalUnit::Day,
                offset: 0,
            });
        }
        ("last", "week") => return two(TemporalExpression::LastWeek),
        ("last", "month") => return two(TemporalExpression::LastMonth),
        ("last", "year") => return two(TemporalExpression::LastYear),
        _ => {}
    }
    if anchor != "past"
        && let Some(weekday) = weekday_index(next)
    {
        let relation = match anchor {
            "last" => WeekdayRelation::Last,
            "this" => WeekdayRelation::This,
            _ => WeekdayRelation::Next,
        };
        return two(TemporalExpression::Weekday { weekday, relation });
    }
    if let Some(unit) = TemporalUnit::from_token(next) {
        // `last minute`, `last second` and `this second` are idioms far more often than times.
        if matches!(
            (anchor, unit),
            ("last", TemporalUnit::Minute | TemporalUnit::Second) | ("this", TemporalUnit::Second)
        ) {
            return None;
        }
        let rolling = |ahead| TemporalExpression::Rolling {
            unit,
            count: 1,
            ahead,
        };
        let calendar = |offset| TemporalExpression::Calendar { unit, offset };
        return two(match anchor {
            "past" => rolling(false),
            "last" if unit.below_day() => rolling(false),
            "next" if unit.below_day() => rolling(true),
            "this" => calendar(0),
            "last" => calendar(-1),
            _ => calendar(1),
        });
    }
    let (quantity, after) = quantity_at(tokens, index + 1)?;
    let unit = TemporalUnit::from_token(tokens.get(after)?)?;
    let expression = match (anchor, quantity) {
        ("this", _) | (_, Quantity::Vague) => None,
        (_, Quantity::Count(count)) => Some(TemporalExpression::Rolling {
            unit,
            count,
            ahead: anchor == "next",
        }),
    };
    Some((after + 1, expression))
}

/// `<count> <unit> ago`.
fn ago_hint(tokens: &Tokens<'_>, index: usize) -> (usize, Reading) {
    let Some((quantity, after)) = quantity_at(tokens, index) else {
        return (index + 1, Reading::Skip);
    };
    let Some(unit) = tokens.get(after).and_then(TemporalUnit::from_token) else {
        return (after, Reading::Skip);
    };
    if tokens.get(after + 1) != Some("ago") {
        return (after, Reading::Skip);
    }
    let expression = match quantity {
        Quantity::Vague => None,
        // Under a day, `2 hours ago` means the span since then.
        Quantity::Count(count) if unit.below_day() => Some(TemporalExpression::Rolling {
            unit,
            count,
            ahead: false,
        }),
        Quantity::Count(count) => Some(TemporalExpression::Calendar {
            unit,
            offset: -(count as i32),
        }),
    };
    (after + 2, Reading::Phrase(expression))
}

#[derive(Debug, Clone, Copy)]
enum Quantity {
    Count(u32),
    /// `several`, `many`, `half`: a count the reader will not guess.
    Vague,
}

/// A count at `tokens[index]` and the index after it, past a trailing `of` (`couple of`). Digits, number words
/// (`twenty four`), `a`/`an`, `couple`, `few` and `dozen` resolve; `several`, `many` and `half` are vague.
fn quantity_at(tokens: &Tokens<'_>, index: usize) -> Option<(Quantity, usize)> {
    let mut index = index;
    let token = tokens.get(index)?;
    if is_numeral(token) {
        // A fraction is a count the reader will not round.
        if token.contains('.') {
            return Some((Quantity::Vague, skip_of(tokens, index + 1)));
        }
        let count = token
            .bytes()
            .filter(u8::is_ascii_digit)
            .fold(0, |n, digit| {
                (n * 10 + u32::from(digit - b'0')).min(TEMPORAL_MAX_COUNT)
            });
        return Some((Quantity::Count(count), skip_of(tokens, index + 1)));
    }
    if matches!(token, "a" | "an") {
        match tokens.get(index + 1) {
            Some("couple" | "few" | "dozen" | "half") => index += 1,
            _ => return Some((Quantity::Count(1), index + 1)),
        }
    }
    let quantity = match tokens.get(index)? {
        "couple" => Quantity::Count(2),
        "few" => Quantity::Count(3),
        "dozen" => Quantity::Count(12),
        "several" | "many" => Quantity::Vague,
        // `half a year`, `half of an hour`: the article belongs to the count.
        "half" => {
            let after = skip_of(tokens, index + 1);
            let after = match tokens.get(after) {
                Some("a" | "an") => after + 1,
                _ => after,
            };
            return Some((Quantity::Vague, after));
        }
        _ => {
            let (count, after) = number_words_at(tokens, index)?;
            return Some((Quantity::Count(count), skip_of(tokens, after)));
        }
    };
    Some((quantity, skip_of(tokens, index + 1)))
}

fn skip_of(tokens: &Tokens<'_>, index: usize) -> usize {
    if tokens.get(index) == Some("of") {
        index + 1
    } else {
        index
    }
}

/// Spelled-out numbers, added word by word (`twenty four` is 24), with `hundred` and `thousand` multiplying what
/// came before and `and` joining them (`one hundred and two`). The total clamps at [`TEMPORAL_MAX_COUNT`].
fn number_words_at(tokens: &Tokens<'_>, index: usize) -> Option<(u32, usize)> {
    let mut total: u64 = 0;
    let mut current: u64 = 0;
    let mut end = index;
    while let Some(token) = tokens.get(end) {
        match (number_word(token), token) {
            (Some(value), _) => current += u64::from(value),
            (None, "hundred") if end > index => current *= 100,
            (None, "and")
                if end > index
                    && tokens
                        .get(end + 1)
                        .is_some_and(|next| number_word(next).is_some()) => {}
            (None, "thousand") if end > index => {
                total += current * 1_000;
                current = 0;
            }
            _ => break,
        }
        end += 1;
        if total + current > u64::from(TEMPORAL_MAX_COUNT) {
            total = u64::from(TEMPORAL_MAX_COUNT);
            current = 0;
        }
    }
    (end > index).then_some(((total + current) as u32, end))
}

pub(crate) fn number_word(token: &str) -> Option<u32> {
    const WORDS: [(&str, u32); 28] = [
        ("zero", 0),
        ("one", 1),
        ("two", 2),
        ("three", 3),
        ("four", 4),
        ("five", 5),
        ("six", 6),
        ("seven", 7),
        ("eight", 8),
        ("nine", 9),
        ("ten", 10),
        ("eleven", 11),
        ("twelve", 12),
        ("thirteen", 13),
        ("fourteen", 14),
        ("fifteen", 15),
        ("sixteen", 16),
        ("seventeen", 17),
        ("eighteen", 18),
        ("nineteen", 19),
        ("twenty", 20),
        ("thirty", 30),
        ("forty", 40),
        ("fifty", 50),
        ("sixty", 60),
        ("seventy", 70),
        ("eighty", 80),
        ("ninety", 90),
    ];
    WORDS
        .iter()
        .find(|(word, _)| *word == token)
        .map(|&(_, value)| value)
}

fn weekday_index(token: &str) -> Option<u8> {
    const DAYS: [&str; 7] = [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ];
    DAYS.iter()
        .position(|day| *day == token)
        .map(|day| day as u8)
}

/// The tokens the grammar reads: the words an open phrase holds, then the text's. It keeps how far the grammar
/// looked, so a reader holding only some of the text's tokens knows when the rest would count.
pub(crate) struct Tokens<'a> {
    held: &'a [&'a str],
    words: &'a [Cow<'a, str>],
    looked: Cell<usize>,
}

impl<'a> Tokens<'a> {
    pub(crate) fn new(words: &'a [Cow<'a, str>]) -> Self {
        Self::after(&[], words)
    }

    pub(crate) fn after(held: &'a [&'a str], words: &'a [Cow<'a, str>]) -> Self {
        Self {
            held,
            words,
            looked: Cell::new(0),
        }
    }

    fn get(&self, index: usize) -> Option<&'a str> {
        self.looked.set(self.looked.get().max(index + 1));
        match index.checked_sub(self.held.len()) {
            None => self.held.get(index).copied(),
            Some(at) => self.words.get(at).map(Cow::as_ref),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.held.len() + self.words.len()
    }

    /// How many tokens from the first the grammar looked at.
    pub(crate) fn looked(&self) -> usize {
        self.looked.get()
    }

    pub(crate) fn words(&self) -> impl Iterator<Item = &'a str> {
        self.held
            .iter()
            .copied()
            .chain(self.words.iter().map(Cow::as_ref))
    }
}

/// A count in digits: `3`, `1,000`, `.5`.
pub(crate) fn is_numeral(token: &str) -> bool {
    token.starts_with(|ch: char| ch.is_ascii_digit() || ch == '.')
        && token.bytes().any(|byte| byte.is_ascii_digit())
        && token
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b',' || byte == b'.')
}

/// Lowercased ASCII alphanumeric runs, each with its byte range in `value`. A `.` or `,` between two digits, or a
/// `.` opening a number, stays in it (`0.5`, `.5`, `1,000`), so a decimal never splits into a different count.
/// One pass over the characters, looking one back and one ahead.
pub(crate) fn temporal_tokens(value: &str) -> (Vec<Cow<'_, str>>, Vec<(usize, usize)>) {
    let mut ranges = Vec::new();
    let mut start = None;
    let mut before: Option<char> = None;
    let mut chars = value.char_indices().peekable();
    while let Some((at, ch)) = chars.next() {
        let next_is_digit = chars.peek().is_some_and(|(_, next)| next.is_ascii_digit());
        let in_number = matches!(ch, '.' | ',')
            && next_is_digit
            && (before.is_some_and(|before| before.is_ascii_digit())
                || (ch == '.' && !before.is_some_and(char::is_alphanumeric)));
        if ch.is_ascii_alphanumeric() || in_number {
            start.get_or_insert(at);
        } else if let Some(first) = start.take() {
            ranges.push((first, at));
        }
        before = Some(ch);
    }
    if let Some(first) = start {
        ranges.push((first, value.len()));
    }
    let tokens = ranges
        .iter()
        .map(|&(first, end)| {
            let word = &value[first..end];
            if word.bytes().any(|byte| byte.is_ascii_uppercase()) {
                Cow::Owned(word.to_ascii_lowercase())
            } else {
                Cow::Borrowed(word)
            }
        })
        .collect();
    (tokens, ranges)
}

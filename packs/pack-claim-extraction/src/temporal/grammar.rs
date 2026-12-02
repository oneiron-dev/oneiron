// PORTED FROM crates/oneiron-contracts/src/temporal.rs @ fc850abbb26
//! The phrase grammar: tokens, anchors, counts. Lines 323 to 654 and 850 to 861 of the old file.

use std::cell::Cell;

use super::{TEMPORAL_MAX_COUNT, TemporalExpression, TemporalUnit, WeekdayRelation};

/// The temporal phrase starting at `tokens[index]`: where it ends (exclusive) and its expression, `None` when it
/// reads as a time but cannot resolve.
pub(crate) fn hint_at(
    tokens: &Tokens<'_>,
    index: usize,
) -> Option<(usize, Option<TemporalExpression>)> {
    let one = |expression| Some((index + 1, Some(expression)));
    match tokens.get(index)? {
        "recent" => one(TemporalExpression::Recent),
        "yesterday" => one(TemporalExpression::Yesterday),
        "today" | "tonight" => one(TemporalExpression::Calendar {
            unit: TemporalUnit::Day,
            offset: 0,
        }),
        "tomorrow" => one(TemporalExpression::Calendar {
            unit: TemporalUnit::Day,
            offset: 1,
        }),
        "last" | "past" | "this" | "next" => anchored_hint(tokens, index),
        _ => ago_hint(tokens, index),
    }
}

/// `last|past|this|next` followed by a unit, a weekday, or a count of units.
fn anchored_hint(tokens: &Tokens<'_>, index: usize) -> Option<(usize, Option<TemporalExpression>)> {
    let anchor = tokens.get(index)?;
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
fn ago_hint(tokens: &Tokens<'_>, index: usize) -> Option<(usize, Option<TemporalExpression>)> {
    let (quantity, after) = quantity_at(tokens, index)?;
    let unit = TemporalUnit::from_token(tokens.get(after)?)?;
    if tokens.get(after + 1) != Some("ago") {
        return None;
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
            offset: -i32::try_from(count).unwrap_or(i32::MAX),
        }),
    };
    Some((after + 2, expression))
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Quantity {
    Count(u32),
    /// `several`, `many`, `half`: a count the reader will not guess.
    Vague,
}

/// A count at `tokens[index]` and the index after it, past a trailing `of` (`couple of`). Digits, number words
/// (`twenty four`), `a`/`an`, `couple`, `few` and `dozen` resolve; `several`, `many` and `half` are vague.
pub(crate) fn quantity_at(tokens: &Tokens<'_>, index: usize) -> Option<(Quantity, usize)> {
    let mut index = index;
    let token = tokens.get(index)?;
    if is_numeral(token) {
        // A fraction is a count the reader will not round.
        if token.contains('.') {
            return Some((Quantity::Vague, skip_of(tokens, index + 1)));
        }
        let count = token
            .replace(',', "")
            .parse::<u32>()
            .map_or(TEMPORAL_MAX_COUNT, |count| count.min(TEMPORAL_MAX_COUNT));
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
    (end > index).then(|| {
        (
            (total + current).min(u64::from(TEMPORAL_MAX_COUNT)) as u32,
            end,
        )
    })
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
    held: &'a [String],
    words: &'a [String],
    looked: Cell<usize>,
}

impl<'a> Tokens<'a> {
    pub(crate) fn new(words: &'a [String]) -> Self {
        Self::after(&[], words)
    }

    pub(crate) fn after(held: &'a [String], words: &'a [String]) -> Self {
        Self {
            held,
            words,
            looked: Cell::new(0),
        }
    }

    pub(crate) fn get(&self, index: usize) -> Option<&'a str> {
        self.looked.set(self.looked.get().max(index + 1));
        match index.checked_sub(self.held.len()) {
            None => self.held.get(index),
            Some(at) => self.words.get(at),
        }
        .map(String::as_str)
    }

    pub(crate) fn len(&self) -> usize {
        self.held.len() + self.words.len()
    }

    /// How many tokens from the first the grammar looked at.
    pub(crate) fn looked(&self) -> usize {
        self.looked.get()
    }

    pub(crate) fn words(&self) -> Vec<&'a str> {
        self.held
            .iter()
            .chain(self.words)
            .map(String::as_str)
            .collect()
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
pub(crate) fn temporal_tokens(value: &str) -> (Vec<String>, Vec<(usize, usize)>) {
    let mut tokens = Vec::new();
    let mut ranges = Vec::new();
    let mut current = String::new();
    let mut start = 0;
    let mut before: Option<char> = None;
    let mut chars = value.char_indices().peekable();
    while let Some((at, ch)) = chars.next() {
        let next_is_digit = chars.peek().is_some_and(|(_, next)| next.is_ascii_digit());
        let in_number = matches!(ch, '.' | ',')
            && next_is_digit
            && (before.is_some_and(|before| before.is_ascii_digit())
                || (ch == '.' && !before.is_some_and(char::is_alphanumeric)));
        if ch.is_ascii_alphanumeric() || in_number {
            if current.is_empty() {
                start = at;
            }
            current.push(ch.to_ascii_lowercase());
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
            ranges.push((start, at));
        }
        before = Some(ch);
    }
    if !current.is_empty() {
        tokens.push(current);
        ranges.push((start, value.len()));
    }
    (tokens, ranges)
}

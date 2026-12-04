// PORTED FROM crates/oneiron-contracts/src/temporal.rs @ fc850abbb26
//! The temporal phrase reader: reads `last 2 weeks`, `3 days ago`, `next monday` in a query or in running text and
//! resolves each phrase to an inclusive Unix-second range. One copy in the workspace (O-064): a pack reaches it
//! through `core-pack-api`, which re-exports this crate; it reads text and the values handed in, and reaches nothing
//! else (no clock, no file, no row).
//!
//! No clock: the reference moment, the reader's zone and the first day of its week come in as a
//! [`TemporalReference`]. With [`TemporalReference::utc`] every range is the old reader's (UTC, weeks from Monday).

mod calendar;
mod grammar;
mod steps;
#[cfg(test)]
mod edge_tests;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

pub use steps::{
    OpenPhrase, TemporalPhraseSpan, TemporalPhraseStep, temporal_phrase_spans,
    temporal_phrase_steps,
};

use grammar::{Tokens, hint_at, quantity_at, temporal_tokens};

/// Inclusive Unix-second interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeRange {
    pub start: u64,
    pub end: u64,
}

pub(crate) const SECONDS_PER_DAY: u64 = 86_400;
const RECENT_DAYS: u64 = 7;
/// Largest count a quantity phrase resolves to; larger numbers clamp here.
pub(crate) const TEMPORAL_MAX_COUNT: u32 = 10_000;
/// Latest reference moment phrases resolve against: 9999-12-31T23:59:59Z. Past it, nothing resolves.
pub const TEMPORAL_MAX_REFERENCE_SECS: u64 = 253_402_300_799;
/// Largest distance of a zone from UTC, either way: 18 hours.
pub const TEMPORAL_MAX_UTC_OFFSET_SECS: i32 = 18 * 3_600;
/// Most bytes of one standalone phrase ([`TemporalExpression::parse`]).
pub const TEMPORAL_MAX_PHRASE_BYTES: usize = 256;
/// Most bytes of a query or a running text the reader takes. Every loop of the reader runs over the tokens of the
/// text once (a constant number of times), so this ceiling bounds each of them.
pub const TEMPORAL_MAX_TEXT_BYTES: usize = 1 << 20;
/// Most phrases one whole-text reading reports ([`temporal_hints_from_query`], [`temporal_phrase_spans`]). A text
/// that holds more is read in parts with [`temporal_phrase_steps`], whose output the text's ceiling bounds (at most
/// one step a token).
pub const TEMPORAL_MAX_PHRASES: usize = 4_096;

/// The values a phrase resolves against, handed in by the caller: the reader keeps no clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemporalReference {
    /// The reference moment, Unix seconds.
    pub now: u64,
    /// Seconds the reader's zone is ahead of UTC (east positive); a day, a week, a month start at its midnight.
    pub utc_offset_secs: i32,
    /// First day of the reader's week, 0 = Monday ... 6 = Sunday (`this week`, `this monday`).
    pub week_start: u8,
}

impl TemporalReference {
    /// The old reader's reference: UTC, weeks from Monday.
    #[must_use]
    pub const fn utc(now: u64) -> Self {
        Self {
            now,
            utc_offset_secs: 0,
            week_start: 0,
        }
    }

    fn check_zone(self) -> Result<Self, TemporalRefusal> {
        if self.utc_offset_secs.unsigned_abs() > TEMPORAL_MAX_UTC_OFFSET_SECS.unsigned_abs() {
            return Err(TemporalRefusal::ZoneOutOfRange);
        }
        if self.week_start > 6 {
            return Err(TemporalRefusal::WeekStartOutOfRange);
        }
        Ok(self)
    }
}

/// A unit a temporal phrase counts in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TemporalUnit {
    Second,
    Minute,
    Hour,
    Day,
    /// Seven days from the reader's first day of the week.
    Week,
    /// Saturday and Sunday of a week counted from Monday.
    Weekend,
    Month,
    Quarter,
    Year,
}

impl TemporalUnit {
    pub(crate) fn from_token(token: &str) -> Option<Self> {
        Some(match token {
            "second" | "seconds" => Self::Second,
            "minute" | "minutes" => Self::Minute,
            "hour" | "hours" => Self::Hour,
            "day" | "days" => Self::Day,
            "week" | "weeks" => Self::Week,
            "weekend" | "weekends" => Self::Weekend,
            "month" | "months" => Self::Month,
            "quarter" | "quarters" => Self::Quarter,
            "year" | "years" => Self::Year,
            _ => return None,
        })
    }

    pub(crate) const fn below_day(self) -> bool {
        matches!(self, Self::Second | Self::Minute | Self::Hour)
    }

    /// Nominal length of a rolling window step. Months, quarters and years count 30, 91 and 365 days.
    const fn seconds(self) -> u64 {
        match self {
            Self::Second => 1,
            Self::Minute => 60,
            Self::Hour => 3_600,
            Self::Day => SECONDS_PER_DAY,
            Self::Week | Self::Weekend => 7 * SECONDS_PER_DAY,
            Self::Month => 30 * SECONDS_PER_DAY,
            Self::Quarter => 91 * SECONDS_PER_DAY,
            Self::Year => 365 * SECONDS_PER_DAY,
        }
    }
}

/// Which weekday a `last|this|next <weekday>` phrase names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WeekdayRelation {
    /// The latest such day before the reference day.
    Last,
    /// That day of the reference week.
    This,
    /// The first such day after the reference day.
    Next,
}

/// One temporal phrase the reader resolves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TemporalExpression {
    /// The 7 days up to the reference moment.
    Recent,
    /// The day before the reference day (`yesterday`, `last night`).
    Yesterday,
    /// The 7 days before the reference day.
    LastWeek,
    /// The calendar month before the reference month.
    LastMonth,
    /// The calendar year before the reference year.
    LastYear,
    /// The calendar `unit` holding the reference moment, moved by `offset` units: `today` is day 0, `tomorrow`
    /// day +1, `next quarter` quarter +1, `3 days ago` day -3.
    Calendar { unit: TemporalUnit, offset: i32 },
    /// A weekday, 0 = Monday.
    Weekday {
        weekday: u8,
        relation: WeekdayRelation,
    },
    /// `count` units ending at the reference moment (`last 2 weeks`), or starting there when `ahead`.
    Rolling {
        unit: TemporalUnit,
        count: u32,
        ahead: bool,
    },
}

/// Why the reader refused, each by its own name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemporalRefusal {
    /// The phrase holds no word.
    Empty,
    /// The text is not exactly one phrase the reader resolves (its words, lowercased).
    Unsupported { expression: String },
    /// The reference moment is past [`TEMPORAL_MAX_REFERENCE_SECS`].
    ReferenceOutOfRange,
    /// The zone is more than [`TEMPORAL_MAX_UTC_OFFSET_SECS`] from UTC.
    ZoneOutOfRange,
    /// The first day of the week is not 0 to 6.
    WeekStartOutOfRange,
    /// A standalone phrase over [`TEMPORAL_MAX_PHRASE_BYTES`].
    PhraseTooLong,
    /// A query or running text over [`TEMPORAL_MAX_TEXT_BYTES`].
    TextTooLong,
    /// A query or running text holding more than [`TEMPORAL_MAX_PHRASES`] phrases: read it in parts with
    /// [`temporal_phrase_steps`].
    TooManyPhrases,
    /// The phrase names a calendar range wholly before 1970-01-01T00:00Z, which a Unix-second range cannot hold
    /// (`60 years ago` read in 2024).
    BeforeEpoch,
}

impl TemporalExpression {
    /// Parses a standalone phrase: exactly one phrase [`temporal_hints_from_query`] would resolve, nothing else.
    pub fn parse(expression: &str) -> Result<Self, TemporalRefusal> {
        if expression.len() > TEMPORAL_MAX_PHRASE_BYTES {
            return Err(TemporalRefusal::PhraseTooLong);
        }
        let tokens = temporal_tokens(expression).0;
        if tokens.is_empty() {
            return Err(TemporalRefusal::Empty);
        }
        match hint_at(&Tokens::new(&tokens), 0) {
            Some((end, Some(expression))) if end == tokens.len() => Ok(expression),
            _ => Err(TemporalRefusal::Unsupported {
                expression: tokens.join(" "),
            }),
        }
    }

    /// Resolves this expression to an inclusive range against `reference`. A moment past
    /// [`TEMPORAL_MAX_REFERENCE_SECS`] is refused, never converted (F30).
    pub fn resolve(self, reference: TemporalReference) -> Result<TimeRange, TemporalRefusal> {
        let reference = reference.check_zone()?;
        if reference.now > TEMPORAL_MAX_REFERENCE_SECS {
            return Err(TemporalRefusal::ReferenceOutOfRange);
        }
        // `parse` never makes a weekday past Sunday; one a caller builds by hand is no day, not that day modulo 7.
        if let Self::Weekday { weekday, .. } = self
            && weekday > 6
        {
            return Err(TemporalRefusal::Unsupported {
                expression: format!("weekday {weekday}"),
            });
        }
        calendar::resolve(self, reference).ok_or(TemporalRefusal::BeforeEpoch)
    }

    /// Whether this expression points after `now`, given its resolved `range`.
    fn looks_ahead(self, range: TimeRange, now: u64) -> bool {
        matches!(self, Self::Rolling { ahead: true, .. }) || range.start > now
    }
}

/// Parses a standalone phrase and resolves it against `reference`.
pub fn parse_temporal_expression(
    expression: &str,
    reference: TemporalReference,
) -> Result<TimeRange, TemporalRefusal> {
    TemporalExpression::parse(expression)?.resolve(reference)
}

/// What a reading did with one temporal phrase of a query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TemporalHintStatus {
    /// Its range is part of the query's window.
    Used,
    /// The phrase reads as a time the reader cannot resolve (`last several weeks`).
    Unresolved,
    /// It names a time after the reference moment: memories are dated when recorded, so a window there would drop
    /// the turns that planned it.
    Future,
}

/// One temporal phrase read from a query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemporalHintReport {
    /// The phrase, lowercased with punctuation dropped (`last 2 weeks`).
    pub phrase: String,
    pub status: TemporalHintStatus,
    pub start: Option<u64>,
    pub end: Option<u64>,
}

/// A query's temporal phrases and the window they ask for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryTemporalHints {
    /// Every temporal phrase, in reading order.
    pub hints: Vec<TemporalHintReport>,
    /// The span covering every used phrase, or `None` when none was used.
    pub range: Option<TimeRange>,
}

/// Reads every temporal phrase of a query and resolves it against `reference`.
///
/// A phrase the reader cannot resolve, or one that points after the moment, is reported and left out of the window.
/// Two or more used phrases widen the window to cover them all. A moment past [`TEMPORAL_MAX_REFERENCE_SECS`]
/// resolves nothing; one wholly before 1970 is unresolved. Refuses a query over [`TEMPORAL_MAX_TEXT_BYTES`] or with
/// more than [`TEMPORAL_MAX_PHRASES`] phrases, and a zone or first day out of range.
pub fn temporal_hints_from_query(
    query: &str,
    reference: TemporalReference,
) -> Result<QueryTemporalHints, TemporalRefusal> {
    if query.len() > TEMPORAL_MAX_TEXT_BYTES {
        return Err(TemporalRefusal::TextTooLong);
    }
    let reference = reference.check_zone()?;
    let tokens = temporal_tokens(query).0;
    let words = Tokens::new(&tokens);
    let mut out = QueryTemporalHints::default();
    let mut index = 0;
    while index < tokens.len() {
        let Some((end, expression)) = hint_at(&words, index) else {
            // Never restart inside a count that read as no time: `half a year` must not become `a year`.
            index = quantity_at(&words, index).map_or(index + 1, |(_, after)| after.max(index + 1));
            continue;
        };
        let resolved = expression
            .and_then(|expression| Some((expression, expression.resolve(reference).ok()?)));
        let status = match resolved {
            None => TemporalHintStatus::Unresolved,
            Some((expression, range)) if expression.looks_ahead(range, reference.now) => {
                TemporalHintStatus::Future
            }
            Some((_, range)) => {
                out.range = Some(match out.range {
                    Some(window) => TimeRange {
                        start: window.start.min(range.start),
                        end: window.end.max(range.end),
                    },
                    None => range,
                });
                TemporalHintStatus::Used
            }
        };
        if out.hints.len() == TEMPORAL_MAX_PHRASES {
            return Err(TemporalRefusal::TooManyPhrases);
        }
        out.hints.push(TemporalHintReport {
            phrase: tokens[index..end].join(" "),
            status,
            start: resolved.map(|(_, range)| range.start),
            end: resolved.map(|(_, range)| range.end),
        });
        index = end;
    }
    Ok(out)
}

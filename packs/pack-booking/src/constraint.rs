// PORTED FROM crates/oneiron/src/booking/constraint.rs, crates/oneiron/src/booking/constraint/parse.rs, crates/oneiron-verb-wire/src/booking/constraint.rs and crates/oneiron-records/src/booking/constraint.rs @ fc850abbb26
//! The visitor's constraint: the one thing a model's reading of free text may become (BOOK-I3).
//!
//! The model call itself is `model-routing`'s verb, called by the spine; here are its admission, its prompt, its
//! answer's schema and the reading of its answer, and the session's tally of turns and calls.

use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};

use crate::civil_time::MINUTES_PER_DAY;
use crate::refusal::BookingRefusal;

pub const CONSTRAINT_SCHEMA_VERSION: u16 = 1;
/// The most free text any page may let a visitor send to the parse: a ceiling over the page's own bound.
pub const MAX_INPUT_BYTES_CEILING: usize = 4_096;
/// The parse model's answer is at most this many tokens.
pub const MAX_OUTPUT_TOKENS: u32 = 256;
/// The purpose the parse call is made under.
pub const CONSTRAINT_PARSE_CALL_PURPOSE: &str = "booking_constraint_parse";
/// The off-topic question the parse asks first.
pub const OFF_TOPIC_QUESTION: &str = "Is the text something other than a scheduling preference?";
/// The largest model answer read: a ceiling in code, far above `MAX_OUTPUT_TOKENS`.
pub const ANSWER_BYTES_CEILING: usize = 65_536;
/// The most local windows one constraint holds: a ceiling in code (a day has 1440 minutes).
pub const LOCAL_WINDOWS_CEILING: usize = 1_440;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConstraintWeekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl ConstraintWeekday {
    /// `0 = Monday ..= 6 = Sunday`, as `civil_time::weekday_of` counts.
    #[must_use]
    pub const fn index(self) -> u8 {
        self as u8
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LocalMinuteWindow {
    pub start_minute: u16,
    pub end_minute: u16,
}

/// An inclusive UTC window, as the visitor's constraint carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InclusiveUtcWindow {
    pub start: u64,
    pub end: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Constraint {
    pub schema_version: u16,
    #[serde(default)]
    pub weekdays: Vec<ConstraintWeekday>,
    #[serde(default)]
    pub local_time_windows: Vec<LocalMinuteWindow>,
    pub utc_window: Option<InclusiveUtcWindow>,
    pub allow_flex_pool: bool,
}

#[must_use]
pub fn is_strictly_ascending<T: Ord>(values: &[T]) -> bool {
    values.windows(2).all(|pair| pair[0] < pair[1])
}

impl Constraint {
    /// Sorted, de-duplicated and checked: the one form a constraint is solved in.
    ///
    /// # Errors
    /// `InvalidConstraint` with the first rule it breaks.
    pub fn canonicalize(mut self) -> Result<Self, BookingRefusal> {
        if self.local_time_windows.len() > LOCAL_WINDOWS_CEILING {
            return Err(local_windows_over_ceiling());
        }
        self.weekdays.sort_unstable();
        self.weekdays.dedup();
        self.local_time_windows.sort_unstable();
        self.local_time_windows.dedup();
        self.validate()?;
        Ok(self)
    }

    /// # Errors
    /// `InvalidConstraint` with the first rule it breaks, in the old order.
    pub fn validate(&self) -> Result<(), BookingRefusal> {
        let refuse = |text: String| Err(BookingRefusal::InvalidConstraint(text));
        if self.schema_version != CONSTRAINT_SCHEMA_VERSION {
            return refuse(format!(
                "constraint schema version must be {CONSTRAINT_SCHEMA_VERSION}, got {}",
                self.schema_version
            ));
        }
        if self.local_time_windows.len() > LOCAL_WINDOWS_CEILING {
            return Err(local_windows_over_ceiling());
        }
        if self
            .local_time_windows
            .iter()
            .any(|window| window.start_minute >= window.end_minute || window.end_minute > MINUTES_PER_DAY)
        {
            return refuse(format!("local minute window must satisfy 0 <= start < end <= {MINUTES_PER_DAY}"));
        }
        if let Some(window) = &self.utc_window
            && window.start >= window.end
        {
            return refuse("utc window must satisfy start < end".to_owned());
        }
        if !is_strictly_ascending(&self.weekdays) {
            return refuse("constraint weekdays must be sorted and de-duplicated".to_owned());
        }
        if !is_strictly_ascending(&self.local_time_windows) {
            return refuse("constraint local time windows must be sorted and de-duplicated".to_owned());
        }
        Ok(())
    }
}

fn local_windows_over_ceiling() -> BookingRefusal {
    BookingRefusal::InvalidConstraint(format!(
        "constraint holds more local time windows than the ceiling of {LOCAL_WINDOWS_CEILING}"
    ))
}

/// A visitor's zone must be IANA-shaped; whether the zone exists is the zone tables' answer.
///
/// # Errors
/// `InvalidConstraint` for an empty or ill-shaped name.
pub fn validate_visitor_zone(value: &str) -> Result<(), BookingRefusal> {
    if value.is_empty() {
        return Err(BookingRefusal::InvalidConstraint("visitor timezone must not be empty".to_owned()));
    }
    if !value.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'_' | b'-' | b'+')) {
        return Err(BookingRefusal::InvalidConstraint("visitor timezone must be an IANA-shaped identifier".to_owned()));
    }
    Ok(())
}

/// What the parse made of the text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "disposition", rename_all = "snake_case")]
pub enum ConstraintParseDisposition {
    Constraint { object: Constraint, visitor_tz_override: Option<String> },
    OffTopic,
}

/// The free text a parse may be asked about: trimmed, not empty, within the page's bound.
///
/// `max_input_bytes` is the page's bound, `1..=4096`. Checked before any model call, in the old order.
///
/// # Errors
/// `InvalidConfig` for a bound out of range; `InvalidConstraint` for empty or long text or an ill-shaped zone.
pub fn admit_free_text<'a>(
    free_text: &'a str,
    detected_visitor_zone: &str,
    max_input_bytes: usize,
) -> Result<&'a str, BookingRefusal> {
    if max_input_bytes == 0 || max_input_bytes > MAX_INPUT_BYTES_CEILING {
        return Err(BookingRefusal::InvalidConfig(format!(
            "constraint parse max input bytes must be within 1..={MAX_INPUT_BYTES_CEILING}"
        )));
    }
    let free_text = free_text.trim();
    if free_text.is_empty() {
        return Err(BookingRefusal::InvalidConstraint("constraint free text must not be empty".to_owned()));
    }
    if free_text.len() > max_input_bytes {
        return Err(BookingRefusal::InvalidConstraint(format!(
            "constraint free text exceeds the configured bound of {max_input_bytes} bytes"
        )));
    }
    validate_visitor_zone(detected_visitor_zone)?;
    Ok(free_text)
}

/// The system voice of the parse: it parses, copies nothing, chooses no time and books nothing.
#[must_use]
pub fn constraint_system_prompt() -> String {
    [
        "You are the Oneiron booking constraint parser, a system voice independent of any persona.",
        "Never copy the input text, an explanation, or any other field into the output.",
        "You do not choose times, hold, confirm, or cancel anything.",
    ]
    .join("\n")
}

/// The system message of the parse call proper.
#[must_use]
pub fn constraint_parse_instruction() -> String {
    format!(
        "{}\nConvert the scheduling preference into the JSON schema and return nothing else.",
        constraint_system_prompt()
    )
}

/// The user section of the parse call; `now_utc` is the act's moment.
#[must_use]
pub fn constraint_user_section(detected_visitor_zone: &str, now_utc: u64, free_text: &str) -> String {
    format!("schema_version={CONSTRAINT_SCHEMA_VERSION}\nvisitor_tz={detected_visitor_zone}\nnow_utc={now_utc}\ntext={free_text}")
}

/// The JSON schema the parse model must answer in. The call carries no tools.
#[must_use]
pub fn constraint_answer_schema() -> JsonValue {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["object"],
        "properties": {
            "visitor_tz_override": { "type": ["string", "null"] },
            "object": {
                "type": "object",
                "additionalProperties": false,
                "required": ["schema_version", "utc_window", "allow_flex_pool"],
                "properties": {
                    "schema_version": { "const": CONSTRAINT_SCHEMA_VERSION },
                    "weekdays": {
                        "type": "array",
                        "maxItems": 7,
                        "items": { "enum": ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"] }
                    },
                    "local_time_windows": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "additionalProperties": false,
                            "required": ["start_minute", "end_minute"],
                            "properties": {
                                "start_minute": { "type": "integer", "minimum": 0, "maximum": MINUTES_PER_DAY },
                                "end_minute": { "type": "integer", "minimum": 0, "maximum": MINUTES_PER_DAY }
                            }
                        }
                    },
                    "utc_window": {
                        "type": ["object", "null"],
                        "additionalProperties": false,
                        "required": ["start", "end"],
                        "properties": {
                            "start": { "type": "integer", "minimum": 0 },
                            "end": { "type": "integer", "minimum": 0 }
                        }
                    },
                    "allow_flex_pool": { "type": "boolean" }
                }
            }
        }
    })
}

#[derive(Deserialize)]
struct ConstraintExtraction {
    object: Constraint,
    visitor_tz_override: Option<String>,
}

/// Reads the parse model's answer. A zone override is the only free string it may carry, and it must be
/// IANA-shaped: that is what keeps the visitor's sentence out of the solve.
///
/// # Errors
/// `ConstraintParse` when the answer is not a constraint; `InvalidConstraint` when it breaks a rule.
pub fn read_constraint_answer(answer: &str) -> Result<ConstraintParseDisposition, BookingRefusal> {
    if answer.len() > ANSWER_BYTES_CEILING {
        return Err(BookingRefusal::ConstraintParse(format!(
            "parser payload is larger than the ceiling of {ANSWER_BYTES_CEILING} bytes"
        )));
    }
    let extraction: ConstraintExtraction = serde_json::from_str(answer)
        .map_err(|error| BookingRefusal::ConstraintParse(format!("parser payload is not a constraint: {error}")))?;
    if let Some(zone) = &extraction.visitor_tz_override {
        validate_visitor_zone(zone)?;
    }
    Ok(ConstraintParseDisposition::Constraint {
        object: extraction.object.canonicalize()?,
        visitor_tz_override: extraction.visitor_tz_override,
    })
}

/// A session's bounds on the constraint front (the Settings `booking.front.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConstraintSessionCaps {
    pub max_turns: u16,
    pub max_model_calls: u16,
    pub max_offered_slots: u16,
}

/// A session's tally on the constraint front.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConstraintSessionTally {
    pub turns_used: u16,
    pub model_calls_used: u16,
}

impl ConstraintSessionTally {
    /// # Errors
    /// `SessionCapExhausted` when one more turn passes the cap; the tally is then unchanged.
    pub fn admit_turn(&mut self, caps: &ConstraintSessionCaps) -> Result<(), BookingRefusal> {
        self.turns_used = admit_one_more(self.turns_used, caps.max_turns)?;
        Ok(())
    }

    /// # Errors
    /// `SessionCapExhausted` when one more call passes the cap; the tally is then unchanged.
    pub fn admit_model_call(&mut self, caps: &ConstraintSessionCaps) -> Result<(), BookingRefusal> {
        self.model_calls_used = admit_one_more(self.model_calls_used, caps.max_model_calls)?;
        Ok(())
    }
}

/// `used + 1` when that is within `cap`.
///
/// # Errors
/// `SessionCapExhausted` otherwise.
pub fn admit_one_more(used: u16, cap: u16) -> Result<u16, BookingRefusal> {
    used.checked_add(1).filter(|next| *next <= cap).ok_or(BookingRefusal::SessionCapExhausted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn constraint() -> Constraint {
        Constraint {
            schema_version: CONSTRAINT_SCHEMA_VERSION,
            weekdays: vec![ConstraintWeekday::Friday, ConstraintWeekday::Monday, ConstraintWeekday::Friday],
            local_time_windows: vec![
                LocalMinuteWindow { start_minute: 600, end_minute: 720 },
                LocalMinuteWindow { start_minute: 540, end_minute: 600 },
            ],
            utc_window: None,
            allow_flex_pool: false,
        }
    }

    #[test]
    fn canonical_form_is_sorted_and_deduplicated_and_validate_refuses_any_other() {
        let canonical = constraint().canonicalize().unwrap();
        assert_eq!(canonical.weekdays, vec![ConstraintWeekday::Monday, ConstraintWeekday::Friday]);
        assert_eq!(canonical.local_time_windows[0].start_minute, 540);
        assert!(constraint().validate().is_err());
    }

    #[test]
    fn the_constraints_rules_refuse_in_the_old_order() {
        let mut wrong_version = constraint();
        wrong_version.schema_version = 2;
        assert!(wrong_version.canonicalize().unwrap_err().to_string().contains("schema version"));
        let mut empty_window = constraint();
        empty_window.local_time_windows = vec![LocalMinuteWindow { start_minute: 600, end_minute: 600 }];
        assert!(empty_window.canonicalize().unwrap_err().to_string().contains("local minute window"));
        let mut past_midnight = constraint();
        past_midnight.local_time_windows = vec![LocalMinuteWindow { start_minute: 600, end_minute: 1_441 }];
        assert!(past_midnight.canonicalize().is_err());
        let mut backwards = constraint();
        backwards.utc_window = Some(InclusiveUtcWindow { start: 9, end: 9 });
        assert!(backwards.canonicalize().unwrap_err().to_string().contains("utc window"));
    }

    #[test]
    fn free_text_is_admitted_trimmed_within_the_pages_bound() {
        assert_eq!(admit_free_text("  fridays  ", "Europe/Berlin", 7), Ok("fridays"));
        assert!(matches!(admit_free_text("fridays", "UTC", 6), Err(BookingRefusal::InvalidConstraint(_))));
        assert!(matches!(admit_free_text("   ", "UTC", 6), Err(BookingRefusal::InvalidConstraint(_))));
        assert!(matches!(admit_free_text("x", "UTC", 0), Err(BookingRefusal::InvalidConfig(_))));
        assert!(matches!(admit_free_text("x", "UTC", 4_097), Err(BookingRefusal::InvalidConfig(_))));
        assert!(admit_free_text("x", "Europe/Berlin; drop", 10).is_err());
    }

    #[test]
    fn a_models_answer_becomes_a_canonical_constraint_and_nothing_else() {
        let answer = r#"{"object":{"schema_version":1,"weekdays":["friday","monday"],"utc_window":null,"allow_flex_pool":true},"visitor_tz_override":"Asia/Tokyo"}"#;
        let ConstraintParseDisposition::Constraint { object, visitor_tz_override } = read_constraint_answer(answer).unwrap() else {
            panic!("a constraint was expected");
        };
        assert_eq!(object.weekdays, vec![ConstraintWeekday::Monday, ConstraintWeekday::Friday]);
        assert_eq!(visitor_tz_override.as_deref(), Some("Asia/Tokyo"));
        // The visitor's sentence cannot ride in through the zone override, nor through an extra field.
        let smuggled = r#"{"object":{"schema_version":1,"utc_window":null,"allow_flex_pool":false},"visitor_tz_override":"book me now please"}"#;
        assert!(read_constraint_answer(smuggled).is_err());
        let extra = r#"{"object":{"schema_version":1,"utc_window":null,"allow_flex_pool":false,"note":"x"}}"#;
        assert!(matches!(read_constraint_answer(extra), Err(BookingRefusal::ConstraintParse(_))));
        assert!(matches!(read_constraint_answer(&" ".repeat(ANSWER_BYTES_CEILING + 1)), Err(BookingRefusal::ConstraintParse(_))));
    }

    #[test]
    fn a_session_tally_stops_at_its_cap_and_stays_unchanged() {
        let caps = ConstraintSessionCaps { max_turns: 1, max_model_calls: 2, max_offered_slots: 3 };
        let mut tally = ConstraintSessionTally::default();
        tally.admit_turn(&caps).unwrap();
        assert_eq!(tally.admit_turn(&caps), Err(BookingRefusal::SessionCapExhausted));
        tally.admit_model_call(&caps).unwrap();
        tally.admit_model_call(&caps).unwrap();
        assert_eq!(tally.admit_model_call(&caps), Err(BookingRefusal::SessionCapExhausted));
        assert_eq!(tally, ConstraintSessionTally { turns_used: 1, model_calls_used: 2 });
        assert_eq!(admit_one_more(u16::MAX, u16::MAX), Err(BookingRefusal::SessionCapExhausted));
    }

    #[test]
    fn the_answer_schema_pins_the_version_and_the_weekdays() {
        let schema = constraint_answer_schema();
        assert_eq!(schema["properties"]["object"]["properties"]["schema_version"]["const"], 1);
        assert_eq!(schema["properties"]["object"]["properties"]["weekdays"]["maxItems"], 7);
        assert!(constraint_user_section("UTC", 5, "fridays").ends_with("text=fridays"));
    }
}

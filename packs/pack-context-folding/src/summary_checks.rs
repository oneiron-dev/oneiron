// PORTED FROM crates/oneiron/src/compaction/gate.rs @ fc850abbb26 (with crates/oneiron-store/src/compaction/gate.rs, its store half)
//! The checks a summary passes before it stands for its span (agent-runtime-v1 §d7): six, in this order: a natural
//! stop, the requested schema, a size band (smaller than its window, at least the floor, within its budget), every
//! verbatim pin, the repeat screens, and a span that is the requested one and stops at the watermark. Every check
//! fails closed and names itself, so the next try can tell the writer what failed. A summary that fails is not used.
//! Also here: the request document a writer reads and its measure on the costliest try.
//!
//! Pure: the tokenizer is handed in; the reply is the writer's whole answer.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

/// The most bytes of a writer's reply the checks read. A ceiling that keeps the process alive; a longer reply fails
/// the schema check by name.
pub const MAX_REPLY_BYTES: usize = 4 * 1024 * 1024;
/// The widest run of words the loop screen looks for, repeated back to back.
const LOOP_WIDTH_MAX: usize = 8;

/// One check, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SummaryCheck {
    /// The reply ended on a natural stop, not a truncation or a filter.
    NaturalStop,
    /// The reply is the requested schema, exactly.
    Schema,
    /// The summary is smaller than its window, within its budget and at least the floor.
    Size,
    /// Every verbatim pin occurs in the summary word for word.
    Pins,
    /// The summary clears the repeat screens.
    Degeneracy,
    /// The summary covers the requested span and nothing past the watermark.
    Coverage,
}

impl SummaryCheck {
    /// Every check, in order.
    pub const ALL: [Self; 6] = [Self::NaturalStop, Self::Schema, Self::Size, Self::Pins, Self::Degeneracy, Self::Coverage];

    /// The stable name a retry and a report carry.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NaturalStop => "natural_stop",
            Self::Schema => "schema",
            Self::Size => "size",
            Self::Pins => "pins",
            Self::Degeneracy => "degeneracy",
            Self::Coverage => "coverage",
        }
    }
}

/// The values of the checks (the Setting `fold.check`, and `fold.tries`), today's numbers as defaults.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CheckPolicy {
    /// Tries one pass makes before the log keeps its raw window.
    pub tries: u32,
    /// The fewest tokens an accepted summary carries.
    pub floor_tokens: u64,
    /// Above this share of repeated non-blank lines a summary is degenerate.
    pub max_repeated_line_share: f64,
    /// A run of words repeated back to back this many times is a loop.
    pub max_consecutive_repeats: usize,
    /// Below this share of distinct words (over at least `distinct_min_tokens` words) a summary is degenerate.
    pub min_distinct_token_share: f64,
    pub distinct_min_tokens: usize,
}

impl Default for CheckPolicy {
    fn default() -> Self {
        Self {
            tries: 3,
            floor_tokens: 16,
            max_repeated_line_share: 0.5,
            max_consecutive_repeats: 4,
            min_distinct_token_share: 0.2,
            distinct_min_tokens: 40,
        }
    }
}

/// The check a reply failed, and why, in words a log can carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckFailure {
    pub check: SummaryCheck,
    pub detail: &'static str,
}

impl std::fmt::Display for CheckFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.check.as_str(), self.detail)
    }
}

const fn fail(check: SummaryCheck, detail: &'static str) -> CheckFailure {
    CheckFailure { check, detail }
}

/// What the checks judge a reply against: the request as it was sealed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SealedSpan<'a> {
    /// The first step of the span.
    pub turn_start: u64,
    /// The last step of the window; `None` for an empty window.
    pub last_turn: Option<u64>,
    /// The watermark's step, for a log that numbers its steps.
    pub watermark_turn: Option<u64>,
    pub pins: &'a [String],
    pub summary_token_budget: u64,
    /// The tokens of the window's texts.
    pub window_tokens: u64,
}

/// The JSON schema a writer is asked to answer in. The schema check reads exactly these three keys and nothing else.
#[must_use]
pub fn reply_schema() -> Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["from", "through", "summary"],
        "properties": {
            "from": {"type": "integer", "minimum": 0},
            "through": {"type": "integer", "minimum": 0},
            "summary": {"type": "string"},
        },
    })
}

/// The six checks over `reply`, the writer's whole answer to the request `span` was sealed from, which ended on a
/// natural stop when `natural_stop`: the accepted summary, or the first check it failed.
pub fn check_summary(
    span: &SealedSpan<'_>,
    reply: &str,
    natural_stop: bool,
    policy: &CheckPolicy,
    count_tokens: impl Fn(&str) -> u64,
) -> Result<String, CheckFailure> {
    if !natural_stop {
        return Err(fail(SummaryCheck::NaturalStop, "the reply did not end on a natural stop"));
    }
    let (from, through, summary) = parse_reply(reply)?;
    let summary_tokens = count_tokens(&summary);
    if summary_tokens >= span.window_tokens {
        return Err(fail(SummaryCheck::Size, "the summary is not smaller than its window"));
    }
    if summary_tokens < policy.floor_tokens {
        return Err(fail(SummaryCheck::Size, "the summary is below the floor"));
    }
    if summary_tokens > span.summary_token_budget {
        return Err(fail(SummaryCheck::Size, "the summary exceeds its token budget"));
    }
    if span.pins.iter().any(|pin| !summary.contains(pin.as_str())) {
        return Err(fail(SummaryCheck::Pins, "a verbatim pin is missing"));
    }
    screen_degeneracy(&summary, policy)?;
    let last = span.last_turn.ok_or(fail(SummaryCheck::Coverage, "the window is empty"))?;
    if from != span.turn_start || through != last {
        return Err(fail(SummaryCheck::Coverage, "the summary's span is not the requested span"));
    }
    if span.watermark_turn.is_some_and(|watermark| last > watermark) {
        return Err(fail(SummaryCheck::Coverage, "the window runs past the watermark"));
    }
    Ok(summary)
}

/// Strict: one JSON object with exactly `from`, `through` and `summary`, a summary that is not blank.
pub fn parse_reply(reply: &str) -> Result<(u64, u64, String), CheckFailure> {
    let schema = |detail| fail(SummaryCheck::Schema, detail);
    if reply.len() > MAX_REPLY_BYTES {
        return Err(schema("the reply is past the ceiling of bytes"));
    }
    let value: Value = serde_json::from_str(reply.trim()).map_err(|_| schema("the reply is not one JSON value"))?;
    let Value::Object(map) = value else {
        return Err(schema("the reply is not a JSON object"));
    };
    if map.len() != 3 {
        return Err(schema("the reply carries keys outside the schema"));
    }
    let from = map.get("from").and_then(Value::as_u64).ok_or(schema("`from` is not an unsigned integer"))?;
    let through = map.get("through").and_then(Value::as_u64).ok_or(schema("`through` is not an unsigned integer"))?;
    let summary = map.get("summary").and_then(Value::as_str).ok_or(schema("`summary` is not a string"))?;
    if summary.trim().is_empty() {
        return Err(schema("`summary` is blank"));
    }
    Ok((from, through, summary.to_owned()))
}

/// The repeat screens: most non-blank lines repeated, a run of words repeated back to back, too few distinct words.
pub fn screen_degeneracy(summary: &str, policy: &CheckPolicy) -> Result<(), CheckFailure> {
    let degenerate = |detail| Err(fail(SummaryCheck::Degeneracy, detail));
    let lines: Vec<&str> = summary.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    if lines.len() > 1 {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for line in &lines {
            *counts.entry(line).or_default() += 1;
        }
        let repeated: usize = counts.values().filter(|count| **count > 1).sum();
        if repeated as f64 / lines.len() as f64 > policy.max_repeated_line_share {
            return degenerate("most lines repeat");
        }
    }
    let words: Vec<&str> = summary.split_whitespace().collect();
    if has_consecutive_loop(&words, policy.max_consecutive_repeats) {
        return degenerate("a run of words repeats back to back");
    }
    if words.len() >= policy.distinct_min_tokens {
        let distinct = words.iter().collect::<BTreeSet<_>>().len();
        if (distinct as f64 / words.len() as f64) < policy.min_distinct_token_share {
            return degenerate("too few distinct words");
        }
    }
    Ok(())
}

/// True when some run of 1 to 8 words occurs `repeats` times back to back. A run of `width` words repeats `repeats`
/// times from `s` exactly when `words[i] == words[i + width]` for every `i` in `s..s + (repeats - 1) * width`, so one
/// pass per width counts those agreements: linear in the words, where the old scan compared every start again.
fn has_consecutive_loop(words: &[&str], repeats: usize) -> bool {
    if repeats < 2 {
        return false;
    }
    for width in 1..=LOOP_WIDTH_MAX {
        let Some(needed) = (repeats - 1).checked_mul(width) else {
            break;
        };
        if needed.saturating_add(width) > words.len() {
            break;
        }
        let mut agreeing = 0_usize;
        for at in 0..words.len() - width {
            agreeing = if words[at] == words[at + width] { agreeing + 1 } else { 0 };
            if agreeing >= needed {
                return true;
            }
        }
    }
    false
}

/// The engine-authored first words of a failed step's console (old `engine_executor/compaction.rs`).
pub const FAILED_STEP_PREFIXES: [&str; 3] = ["Runtime error after host bridge calls: ", "Host bridge call failed: ", "Runtime output recording failed after host bridge calls: "];

/// A failed step's first console line, whole and verbatim: failures are never compacted away (old `failure_pin`).
pub fn failure_pin(content: &str) -> Option<String> {
    content.lines().find(|line| FAILED_STEP_PREFIXES.iter().any(|prefix| line.starts_with(prefix))).map(str::to_owned)
}

/// Every pin the steps hold, a step at a time, in order: a line several steps fail with is one pin, kept once (old
/// `window_pins` and `step_pins`; the agent profile's literal pins have no source in this pack yet).
pub fn window_pins<'a>(steps: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut pins: Vec<String> = Vec::new();
    for pin in steps.into_iter().filter_map(failure_pin) {
        if !pins.contains(&pin) {
            pins.push(pin);
        }
    }
    pins
}

/// How many steps of a window, from its first, the summary can pin (old `compaction_host/pending.rs` with
/// `step_pins`, and old `failure_pin`: "a pin is never shortened; a window whose pins do not fit the summary is cut
/// instead"). The pins are held to `budget`, the summary's budget the request carries (old: the driver's
/// `summary_token_budget`, one figure for the whole read span, never a share of the window up to the step). The steps
/// are taken in order; each brings its failure line once (a line several steps fail with is one pin), counted as a
/// line of the summary; when the pins' lines pass the budget they are counted whole once more, and if they still pass
/// it the window ends before that step. Never zero steps: a first step whose pin alone passes the budget is folded
/// alone (old: the pass ended "the next step's pinned lines do not fit a summary", and the run folded no more), and the
/// caller raises the summary's budget by its pins' lines.
pub fn steps_that_pin(steps: &[&str], budget: u64, count_tokens: impl Fn(&str) -> u64) -> usize {
    let (mut pins, mut pin_lines) = (Vec::<String>::new(), 0_u64);
    for (at, text) in steps.iter().enumerate() {
        let Some(pin) = failure_pin(text).filter(|pin| !pins.contains(pin)) else { continue };
        pin_lines = pin_lines.saturating_add(count_tokens(&pin) + 1);
        pins.push(pin);
        if pin_lines > budget {
            pin_lines = count_tokens(&pins.join("\n"));
        }
        if pin_lines > budget {
            return at.max(1);
        }
    }
    steps.len()
}

/// What a writer reads, as one JSON document: the span to cover (`from`, `through`), the summary's token ceiling,
/// the lines it must keep word for word, what the agent asked it to keep (`note`, or null), the check the last try
/// failed, and the window's steps (`(step, text)`). The writer's instructions explain these keys; no prose lives here.
#[must_use]
pub fn request_input(
    turn_start: u64,
    steps: &[(u64, &str)],
    pins: &[String],
    note: Option<&str>,
    summary_token_budget: u64,
    retry: Option<SummaryCheck>,
) -> Value {
    serde_json::json!({
        "from": turn_start,
        "through": steps.last().map_or(turn_start, |(step, _)| *step),
        "max_summary_tokens": summary_token_budget,
        "pins": pins,
        "note": note,
        "retry": retry.map(SummaryCheck::as_str),
        "steps": steps.iter().map(|(step, text)| step_frame(*step, text)).collect::<Vec<_>>(),
    })
}

fn step_frame(step: u64, text: &str) -> Value {
    serde_json::json!({"step": step, "text": text})
}

/// The tokens `request_input` renders on its costliest try (whichever retry it names), counted as a writer counts its
/// input. The retry's name sits between fixed keys, so the costliest is found on an empty input.
pub fn request_input_tokens(
    turn_start: u64,
    steps: &[(u64, &str)],
    pins: &[String],
    note: Option<&str>,
    summary_token_budget: u64,
    count_tokens: impl Fn(&str) -> u64,
) -> u64 {
    let render = |steps: &[(u64, &str)], pins: &[String], retry: Option<SummaryCheck>| {
        count_tokens(&request_input(turn_start, steps, pins, note, summary_token_budget, retry).to_string())
    };
    let retry = std::iter::once(None)
        .chain(SummaryCheck::ALL.into_iter().map(Some))
        .max_by_key(|retry| render(&[], &[], *retry))
        .flatten();
    render(steps, pins, retry)
}

/// The tokens one step adds to `request_input`: its JSON frame, escapes included, and the comma that joins it.
pub fn step_input_tokens(step: u64, text: &str, count_tokens: impl Fn(&str) -> u64) -> u64 {
    count_tokens(&step_frame(step, text).to_string()) + 1
}

/// The tokens one more pin adds to `request_input`: the pin as a JSON string, escapes included, and the comma.
pub fn pin_input_tokens(pin: &str, count_tokens: impl Fn(&str) -> u64) -> u64 {
    count_tokens(&Value::from(pin).to_string()) + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(text: &str) -> u64 {
        text.split_whitespace().count() as u64
    }

    fn reply(from: u64, through: u64, summary: &str) -> String {
        serde_json::json!({"from": from, "through": through, "summary": summary}).to_string()
    }

    fn prose(words: usize) -> String {
        (0..words).map(|i| format!("w{i}")).collect::<Vec<_>>().join(" ")
    }

    fn span(pins: &[String]) -> SealedSpan<'_> {
        SealedSpan {
            turn_start: 3,
            last_turn: Some(7),
            watermark_turn: Some(7),
            pins,
            summary_token_budget: 100,
            window_tokens: 500,
        }
    }

    fn check(span: &SealedSpan<'_>, reply: &str) -> Result<String, CheckFailure> {
        check_summary(span, reply, true, &CheckPolicy::default(), tokens)
    }

    #[test]
    fn a_summary_that_passes_all_six_checks_is_accepted() {
        let pins = vec!["w3 w4".to_owned()];
        assert_eq!(check(&span(&pins), &reply(3, 7, &prose(20))), Ok(prose(20)));
    }

    #[test]
    fn the_checks_fail_in_their_order_and_name_themselves() {
        let pins = vec!["absent pin".to_owned()];
        let s = span(&pins);
        let first = |r: &str, stop| check_summary(&s, r, stop, &CheckPolicy::default(), tokens).map_err(|f| f.check);
        assert_eq!(first("not json", false), Err(SummaryCheck::NaturalStop));
        assert_eq!(first("not json", true), Err(SummaryCheck::Schema));
        assert_eq!(first(&reply(0, 0, &prose(5)), true), Err(SummaryCheck::Size), "size before pins and coverage");
        assert_eq!(first(&reply(0, 0, &prose(20)), true), Err(SummaryCheck::Pins));
    }

    #[test]
    fn the_size_band_is_shorter_than_the_window_at_least_16_tokens_and_within_budget() {
        let s = span(&[]);
        let detail = |r: &str| check(&s, r).map_err(|f| f.detail);
        assert_eq!(detail(&reply(3, 7, &prose(15))), Err("the summary is below the floor"));
        assert_eq!(detail(&reply(3, 7, &prose(101))), Err("the summary exceeds its token budget"));
        let small = SealedSpan { window_tokens: 20, ..s };
        assert_eq!(check(&small, &reply(3, 7, &prose(20))).map_err(|f| f.detail), Err("the summary is not smaller than its window"));
    }

    #[test]
    fn the_reply_is_exactly_the_schema() {
        let detail = |r: &str| parse_reply(r).map_err(|f| f.detail);
        assert_eq!(detail("[1]"), Err("the reply is not a JSON object"));
        assert_eq!(detail(r#"{"from":1,"through":2,"summary":"x","extra":1}"#), Err("the reply carries keys outside the schema"));
        assert_eq!(detail(r#"{"from":-1,"through":2,"summary":"x"}"#), Err("`from` is not an unsigned integer"));
        assert_eq!(detail(r#"{"from":1,"through":2,"summary":"  "}"#), Err("`summary` is blank"));
        assert_eq!(detail(&" ".repeat(MAX_REPLY_BYTES + 1)), Err("the reply is past the ceiling of bytes"));
    }

    #[test]
    fn the_span_is_the_requested_one_and_stops_at_the_watermark() {
        let s = span(&[]);
        assert_eq!(check(&s, &reply(4, 7, &prose(20))).map_err(|f| f.check), Err(SummaryCheck::Coverage));
        let past = SealedSpan { watermark_turn: Some(6), ..s };
        assert_eq!(check(&past, &reply(3, 7, &prose(20))).map_err(|f| f.detail), Err("the window runs past the watermark"));
        let empty = SealedSpan { last_turn: None, ..s };
        assert_eq!(check(&empty, &reply(3, 7, &prose(20))).map_err(|f| f.detail), Err("the window is empty"));
    }

    #[test]
    fn the_repeat_screens_catch_repeated_lines_loops_and_few_distinct_words() {
        let policy = CheckPolicy::default();
        let detail = |s: &str| screen_degeneracy(s, &policy).map_err(|f| f.detail);
        assert_eq!(detail("same line\nsame line\nother"), Err("most lines repeat"));
        assert_eq!(detail("a b c d e f a b c d e f a b c d e f a b c d e f"), Err("a run of words repeats back to back"));
        // Ten words in a cycle of ten: no run of at most eight repeats back to back, and a tenth of the words differ.
        let few: String = (0..100).map(|i| format!("w{} ", i % 10)).collect();
        assert_eq!(detail(&few), Err("too few distinct words"));
        assert_eq!(detail(&prose(60)), Ok(()));
    }

    /// The old scan, kept here as the reference the linear one must agree with.
    fn old_loop(words: &[&str], repeats: usize) -> bool {
        if repeats < 2 {
            return false;
        }
        for width in 1..=8_usize {
            let span = width * repeats;
            if span > words.len() {
                break;
            }
            for start in 0..=words.len() - span {
                let first = &words[start..start + width];
                if (1..repeats).all(|k| &words[start + k * width..start + (k + 1) * width] == first) {
                    return true;
                }
            }
        }
        false
    }

    #[test]
    fn the_linear_loop_screen_agrees_with_the_old_scan() {
        // Every word string over a two-word alphabet up to 12 words, at every repeat count from 0 to 7.
        for len in 0..=12_u32 {
            for bits in 0..(1_u32 << len) {
                let words: Vec<&str> = (0..len).map(|i| if bits >> i & 1 == 1 { "a" } else { "b" }).collect();
                for repeats in 0..=7 {
                    assert_eq!(has_consecutive_loop(&words, repeats), old_loop(&words, repeats), "{words:?} x{repeats}");
                }
            }
        }
    }

    #[test]
    fn the_input_is_measured_on_its_costliest_try() {
        let count = |s: &str| s.len() as u64;
        let steps = [(3, "first"), (4, "second")];
        let costliest = request_input_tokens(3, &steps, &[], None, 10, count);
        for retry in SummaryCheck::ALL {
            assert!(count(&request_input(3, &steps, &[], None, 10, Some(retry)).to_string()) <= costliest);
        }
        assert_eq!(costliest, count(&request_input(3, &steps, &[], None, 10, Some(SummaryCheck::NaturalStop)).to_string()));
        assert_eq!(request_input(3, &steps, &[], None, 10, None)["through"], 4);
    }

    /// One byte a token, as the pack counts.
    fn bytes(text: &str) -> u64 {
        text.len() as u64
    }

    #[test]
    fn steps_that_pin_ends_the_window_before_the_step_whose_pin_passes_the_budget_and_never_at_zero_steps() {
        let long = "Host bridge call failed: the sensor answered nothing at all";
        assert_eq!(steps_that_pin(&["sowed", long, "watered"], 20, bytes), 1, "the window ends before the step whose pin passes");
        assert_eq!(steps_that_pin(&[long, "sowed", "watered"], 20, bytes), 1, "a first step whose pin alone passes is folded alone");
        assert_eq!(steps_that_pin(&["sowed", "watered"], 0, bytes), 2, "steps without a pin are never cut");
    }

    #[test]
    fn steps_that_pin_counts_a_line_several_steps_fail_with_once() {
        let pin = "Host bridge call failed: timeout";
        let budget = bytes(pin) + 1;
        assert_eq!(steps_that_pin(&[pin, "sowed", pin, pin], budget, bytes), 4, "one pin, kept once, fits");
        assert_eq!(steps_that_pin(&[pin, "Host bridge call failed: refused"], budget, bytes), 1, "a second line does not fit");
    }

    #[test]
    fn steps_that_pin_counts_the_joined_pins_whole_before_it_cuts() {
        let (one, two) = ("Host bridge call failed: one", "Host bridge call failed: two");
        let joined = bytes(&[one, two].join("\n"));
        // A line each counts one more than the joined whole: past the budget by the lines, inside it joined.
        assert_eq!(steps_that_pin(&[one, two], joined, bytes), 2, "the joined pins fit, no cut");
        assert_eq!(steps_that_pin(&[one, two], joined - 1, bytes), 1, "past the budget joined too, the window ends");
    }
}

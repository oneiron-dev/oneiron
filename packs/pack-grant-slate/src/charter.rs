// PORTED FROM crates/oneiron/src/connector_key/charter.rs @ fc850abbb26
//! The grammar of a charter and its two hashes. PORT of the old `connector_key/charter.rs`: constrained English
//! into rows, fail-closed (one line outside the grammar refuses the whole text, with its line number), the same
//! text giving the same rows and the same hashes. One stamp binds the hash of the text and the hash of the rows,
//! and the rows are in force only while both match (FIX 8753); an act is judged by the rows, never the text.
//! Gone: the hashes' own domain tags (the core's fingerprint), the currency table (Line's units), the
//! capability form `never key ...` (a mode row about one thing of one actor, G172).

use crate::forms::{CharterRow, Period, Window};
use core_pack_api::base::fingerprint::{Id, Purpose};

/// The purposes of the two hashes.
pub const TEXT_HASH: Purpose = Purpose::new("slate.charter.text");
pub const ROWS_HASH: Purpose = Purpose::new("slate.charter.rows");

/// A compile: the rows in a fixed order with no repeat, and both hashes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compiled {
    pub text_hash: Id,
    pub rows: Vec<CharterRow>,
    pub rows_hash: Id,
}

/// A line outside the grammar: its 1-based number over the text with CRLF read as LF, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub line: u32,
    pub why: &'static str,
}

fn hash_normalized(normalized: &str) -> Id {
    Id::of(TEXT_HASH, &[normalized.as_bytes()])
}

/// The hash of a text, CRLF read as LF.
pub fn text_hash(text: &str) -> Id {
    hash_normalized(&text.replace("\r\n", "\n"))
}

/// The hash of compiled rows.
pub fn rows_hash(rows: &[CharterRow]) -> Id {
    Id::of(ROWS_HASH, &[&postcard::to_allocvec(rows).expect("charter rows encode: plain data")])
}

/// The stamp holds: the Owner's yes bound these two hashes, and the text and rows are still those.
pub fn in_force(stamped: Option<(Id, Id)>, text: &str, rows: &[CharterRow]) -> bool {
    stamped == Some((text_hash(text), rows_hash(rows)))
}

/// Compiles a charter's text. Blank lines and lines starting with `#` are skipped.
pub fn compile(text: &str) -> Result<Compiled, Issue> {
    let normalized = text.replace("\r\n", "\n");
    let mut rows = Vec::new();
    for (index, line) in normalized.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let number = u32::try_from(index).unwrap_or(u32::MAX).saturating_add(1);
        rows.push(directive(trimmed).map_err(|why| Issue { line: number, why })?);
    }
    rows.sort();
    rows.dedup();
    Ok(Compiled { text_hash: hash_normalized(&normalized), rows_hash: rows_hash(&rows), rows })
}

const UNRECOGNIZED: &str = "unrecognized charter directive";

fn directive(line: &str) -> Result<CharterRow, &'static str> {
    let t: Vec<&str> = line.split_whitespace().collect();
    let is = |i: usize, word: &str| t[i].eq_ignore_ascii_case(word);
    match t[0].to_ascii_lowercase().as_str() {
        "never" => match t.len() {
            // `never key` alone is the capability form with its operand missing, never the verb "key".
            2 if is(1, "key") => Err("never key names one thing of one actor: a mode row, not a charter line"),
            2 => Ok(CharterRow::Never { channel: "*".into(), verb: verb(t[1])? }),
            3 if is(1, "key") => Err("never key names one thing of one actor: a mode row, not a charter line"),
            // The channel keeps its bytes whole: a never line is matched by the whole string.
            4 if is(2, "on") => Ok(CharterRow::Never { channel: never_channel(t[3])?, verb: verb(t[1])? }),
            _ => Err(UNRECOGNIZED),
        },
        "cap" if t.len() == 8 && is(1, "spend") => {
            if !is(4, "per") || !is(6, "on") {
                return Err(UNRECOGNIZED);
            }
            let amount = number(t[2], "invalid spend cap amount")?;
            let unit = spend_unit(t[3])?;
            let period = period(t[5]).ok_or("invalid calendar period")?;
            Ok(CharterRow::CapSpend { amount, unit, period, channel: cap_channel(t[7])? })
        }
        "cap" if t.len() == 7 && is(2, "sends") => {
            if !is(3, "per") || !is(5, "on") {
                return Err(UNRECOGNIZED);
            }
            let count = number(t[1], "invalid sends cap limit")?;
            Ok(CharterRow::CapSends { count, window: window(t[4])?, channel: cap_channel(t[6])? })
        }
        "rate" => {
            if t.len() != 6 || !is(2, "per") || !is(4, "on") {
                return Err(UNRECOGNIZED);
            }
            let count = number(t[1], "invalid rate limit")?;
            Ok(CharterRow::Rate { count, per_seconds: rolling(t[3])?, channel: cap_channel(t[5])? })
        }
        _ => Err(UNRECOGNIZED),
    }
}

fn verb(token: &str) -> Result<String, &'static str> {
    if token == "*" {
        return Ok("*".into());
    }
    let v = token.to_ascii_lowercase();
    let ok = !v.is_empty() && v.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if ok { Ok(v) } else { Err("invalid verb") }
}

fn never_channel(token: &str) -> Result<String, &'static str> {
    if token.trim().is_empty() { Err("invalid channel") } else { Ok(token.to_owned()) }
}

/// A cap's channel is matched by equality, so `*` would match no channel and cap nothing: refused.
fn cap_channel(token: &str) -> Result<String, &'static str> {
    let channel = token.trim().to_ascii_lowercase();
    if channel.is_empty() {
        return Err("invalid channel");
    }
    if channel == "*" {
        return Err("cap channel must not be the wildcard '*'");
    }
    Ok(channel)
}

/// A whole number from 1.
fn number(token: &str, why: &'static str) -> Result<u64, &'static str> {
    match token.parse::<u64>() {
        Ok(n) if n >= 1 => Ok(n),
        _ => Err(why),
    }
}

/// The unit of a spend cap is kept as written: Line converts (no currency table here). 1 to 16 letters or digits.
fn spend_unit(token: &str) -> Result<String, &'static str> {
    let ok = (1..=16).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_alphanumeric());
    if ok { Ok(token.to_owned()) } else { Err("invalid spend unit") }
}

fn period(token: &str) -> Option<Period> {
    match token.to_ascii_lowercase().as_str() {
        "day" => Some(Period::Day),
        "week" => Some(Period::Week),
        "month" => Some(Period::Month),
        _ => None,
    }
}

fn rolling(token: &str) -> Result<u64, &'static str> {
    token.strip_suffix(['s', 'S']).ok_or("invalid window duration").and_then(|d| number(d, "invalid window duration"))
}

fn window(token: &str) -> Result<Window, &'static str> {
    match period(token) {
        Some(p) => Ok(Window::Calendar(p)),
        None => Ok(Window::Rolling { seconds: rolling(token)? }),
    }
}

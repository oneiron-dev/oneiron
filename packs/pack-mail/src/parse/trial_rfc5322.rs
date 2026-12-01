//! The bytes of a message: rendering an outgoing one (RFC 5322) and reading a header block that
//! arrived. Bounds here are bounds of form inside the body, not limits (design C-M4).
//!
//! The trial pack's small parser, kept behind `parse/mod.rs` until the ports of the old engine's parsers
//! (`crates/oneiron/src/mail_pack/mime.rs`, `reply_mime.rs`, `gmail.rs`) take its place.

use core_pack_api::rows::scope::Moment;

/// One header line of a block that arrived, unfolded.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Headers {
    pub from: Option<String>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: Option<String>,
    pub date: Option<String>,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
}

/// What an outgoing message is rendered from: the words of one draft revision and the headers
/// the pack makes (ML-19).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing<'a> {
    pub from: &'a str,
    pub to: &'a [String],
    pub cc: &'a [String],
    pub bcc: &'a [String],
    pub subject: &'a str,
    pub body: &'a str,
    pub message_id: &'a str,
    pub in_reply_to: Option<&'a str>,
    pub references: &'a [String],
    pub at: Moment,
}

/// The form of an address the pack writes: trimmed, lower case, one `@` with something on each
/// side, no space, no control character, no angle bracket. `None` when the text is not one.
pub fn normal_address(text: &str) -> Option<String> {
    let a = text.trim().to_ascii_lowercase();
    let mut parts = a.split('@');
    let (local, domain) = (parts.next()?, parts.next()?);
    let ok = parts.next().is_none()
        && !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && a.len() <= 254
        && !a.chars().any(|c| c.is_whitespace() || c.is_control() || c == '<' || c == '>' || c == ',');
    ok.then_some(a)
}

/// Header text carries no line break or other control character: that is how a value would
/// smuggle a second header into the block.
pub fn header_text_ok(value: &str) -> bool {
    !value.chars().any(char::is_control)
}

/// Renders the RFC 5322 bytes of one outgoing message: plain text, UTF-8, 8 bit. `Bcc` is written
/// for a service that reads its envelope from the bytes and drops the header (Gmail does).
pub fn render(m: &Outgoing<'_>) -> Result<Vec<u8>, &'static str> {
    let all = [m.from, m.subject, m.message_id].into_iter().chain(m.in_reply_to);
    if !all.chain(m.to.iter().chain(m.cc).chain(m.bcc).chain(m.references).map(String::as_str)).all(header_text_ok) {
        return Err("a header carries a control character");
    }
    let mut out = String::new();
    push_header(&mut out, "From", m.from);
    for (name, list) in [("To", m.to), ("Cc", m.cc), ("Bcc", m.bcc)] {
        if !list.is_empty() {
            push_header(&mut out, name, &list.join(",\r\n "));
        }
    }
    push_header(&mut out, "Subject", &encode_word(m.subject));
    push_header(&mut out, "Date", &date_of(m.at));
    push_header(&mut out, "Message-ID", &format!("<{}>", m.message_id));
    if let Some(answered) = m.in_reply_to {
        push_header(&mut out, "In-Reply-To", &format!("<{answered}>"));
    }
    if !m.references.is_empty() {
        let refs: Vec<String> = m.references.iter().map(|r| format!("<{r}>")).collect();
        push_header(&mut out, "References", &refs.join("\r\n "));
    }
    push_header(&mut out, "MIME-Version", "1.0");
    push_header(&mut out, "Content-Type", "text/plain; charset=utf-8");
    push_header(&mut out, "Content-Transfer-Encoding", "8bit");
    out.push_str("\r\n");
    for line in m.body.lines() {
        out.push_str(line);
        out.push_str("\r\n");
    }
    Ok(out.into_bytes())
}

fn push_header(out: &mut String, name: &str, value: &str) {
    out.push_str(name);
    out.push_str(": ");
    out.push_str(value);
    out.push_str("\r\n");
}

/// RFC 2047 `B` encoded words for non-ASCII header text; ASCII passes as it is.
fn encode_word(text: &str) -> String {
    if text.is_ascii() {
        return text.to_owned();
    }
    let mut words = Vec::new();
    let mut chunk = String::new();
    for c in text.chars() {
        if chunk.len() + c.len_utf8() > 45 {
            words.push(std::mem::take(&mut chunk));
        }
        chunk.push(c);
    }
    if !chunk.is_empty() {
        words.push(chunk);
    }
    words.iter().map(|w| format!("=?UTF-8?B?{}?=", base64(w.as_bytes(), STD))).collect::<Vec<_>>().join("\r\n ")
}

/// The RFC 5322 date of a moment of the recording clock (milliseconds since 1970), in UTC.
pub fn date_of(at: Moment) -> String {
    let secs = at.0 / 1000;
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let (y, mo, d) = civil_from_days(days as i64);
    const WD: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MON: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!(
        "{}, {:02} {} {} {:02}:{:02}:{:02} +0000",
        WD[(days % 7) as usize],
        d,
        MON[(mo - 1) as usize],
        y,
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Days since 1970-01-01 to a civil date (H. Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Reads a header block: unfolds continued lines, takes the headers the pack keeps. A block that
/// is not text is `None`.
pub fn read_headers(block: &[u8]) -> Option<Headers> {
    let text = std::str::from_utf8(block).ok()?;
    let mut lines: Vec<String> = Vec::new();
    for line in text.split("\r\n").flat_map(|l| l.split('\n')) {
        if line.is_empty() {
            break;
        }
        if line.starts_with([' ', '\t']) {
            if let Some(last) = lines.last_mut() {
                last.push(' ');
                last.push_str(line.trim());
            }
        } else {
            lines.push(line.to_string());
        }
    }
    let mut h = Headers::default();
    for line in lines {
        let Some((name, value)) = line.split_once(':') else { continue };
        let value = value.trim().to_string();
        match name.trim().to_ascii_lowercase().as_str() {
            "from" => h.from = Some(value),
            "to" => h.to = split_addresses(&value),
            "cc" => h.cc = split_addresses(&value),
            "subject" => h.subject = Some(value),
            "date" => h.date = Some(value),
            "message-id" => h.message_id = ids(&value).into_iter().next(),
            "in-reply-to" => h.in_reply_to = ids(&value).into_iter().next(),
            "references" => h.references = ids(&value),
            _ => {}
        }
    }
    Some(h)
}

fn split_addresses(value: &str) -> Vec<String> {
    value.split(',').map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect()
}

/// The ids inside angle brackets, without them; a value with none is taken whole.
fn ids(value: &str) -> Vec<String> {
    let found: Vec<String> =
        value.split('<').skip(1).filter_map(|p| p.split_once('>').map(|(id, _)| id.trim().to_string())).filter(|s| !s.is_empty()).collect();
    if found.is_empty() && !value.trim().is_empty() { vec![value.trim().to_string()] } else { found }
}

pub(crate) const STD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
pub(crate) const URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Reads base64 of RFC 4648 in either alphabet, padded or not (Gmail gives a part's data in the URL
/// alphabet). `None`: a character of neither alphabet, or a length no encoding has.
pub(crate) fn unbase64(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some(u32::from(c - b'A')),
            b'a'..=b'z' => Some(u32::from(c - b'a') + 26),
            b'0'..=b'9' => Some(u32::from(c - b'0') + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    };
    let digits: Vec<u8> = text.bytes().filter(|c| !matches!(c, b'=' | b'\r' | b'\n')).collect();
    if digits.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(digits.len() * 3 / 4);
    for chunk in digits.chunks(4) {
        let mut n = 0u32;
        for (i, c) in chunk.iter().enumerate() {
            n |= value(*c)? << (18 - 6 * i);
        }
        let bytes = n.to_be_bytes();
        out.extend_from_slice(&bytes[1..chunk.len()]);
    }
    Some(out)
}

/// Base64 of RFC 4648 with the alphabet given; the standard one pads, the URL one does not.
pub(crate) fn base64(bytes: &[u8], alphabet: &[u8; 64]) -> String {
    let pad = alphabet == STD;
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(alphabet[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else if pad {
                out.push('=');
            }
        }
    }
    out
}

/// The value of the first header of this name in a header block, unfolded.
pub fn header_value(block: &[u8], name: &str) -> Option<String> {
    let text = std::str::from_utf8(block).ok()?;
    let mut found: Option<String> = None;
    for line in text.split('\n').map(|l| l.trim_end_matches('\r')) {
        if line.starts_with([' ', '\t']) {
            if let Some(value) = found.as_mut() {
                value.push(' ');
                value.push_str(line.trim());
            }
        } else if found.is_some() {
            break;
        } else if let Some((n, v)) = line.split_once(':') {
            if n.trim().eq_ignore_ascii_case(name) {
                found = Some(v.trim().to_string());
            }
        }
    }
    found
}

/// The moment of an RFC 2822 date: `[Tue, ]01 Dec 2026 13:59[:00] +0900`.
pub fn moment_of(date: &str) -> Option<Moment> {
    let text = date.split_once(',').map_or(date, |(_, rest)| rest);
    let mut parts = text.split_whitespace();
    let day: i64 = parts.next()?.parse().ok()?;
    const MON: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let month_name = parts.next()?.to_ascii_lowercase();
    let month = MON.iter().position(|m| *m == month_name)? as i64 + 1;
    let year: i64 = parts.next()?.parse().ok()?;
    let mut clock = parts.next()?.split(':');
    let (h, m): (i64, i64) = (clock.next()?.parse().ok()?, clock.next()?.parse().ok()?);
    let s: i64 = clock.next().map_or(Some(0), |s| s.parse().ok())?;
    let zone = parts.next().unwrap_or("+0000");
    let offset = match zone.as_bytes() {
        [sign @ (b'+' | b'-'), rest @ ..] if rest.len() == 4 => {
            let n: i64 = std::str::from_utf8(rest).ok()?.parse().ok()?;
            (n / 100 * 3600 + n % 100 * 60) * if *sign == b'-' { -1 } else { 1 }
        }
        _ => 0,
    };
    if !(1..=31).contains(&day) || h > 23 || m > 59 || s > 60 {
        return None;
    }
    let seconds = days_from_civil(year, month, day) * 86_400 + h * 3600 + m * 60 + s - offset;
    u64::try_from(seconds).ok().map(|s| Moment(s * 1000))
}

/// A civil date to days since 1970-01-01 (H. Hinnant's algorithm).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let yoe = year.rem_euclid(400);
    let mp = if month > 2 { month - 3 } else { month + 9 };
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * mp + 2) / 5 + day - 1 - 719_468
}

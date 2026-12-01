//! The words of a body as plain text (design 3.2: `mail.body` holds "the body as plain text"). A
//! small reader of the pack's own, because no outside crate may be added: the charsets a mail part
//! names, and the text of an HTML part. It reads; it fetches nothing, runs nothing and follows no
//! link: a script, a style and the head are dropped, a link is its words (ML-11).
//!
//! Lifted from today's engine, `crates/oneiron/src/mail_pack/rest.rs` (`HTML_IGNORED`,
//! `HTML_BLOCKS`, `tidy_text`) and `mime.rs` (`decode_charset`, whose fallback to Windows-1252 for
//! an unlabelled part that is not UTF-8 is kept). The engine reads HTML with `dom_query` and
//! charsets with `encoding_rs`; here both are the pack's own, and a charset the pack does not know
//! does not read (design 4.3, "the body does not read").

/// HTML elements whose content is not text.
const IGNORED: [&str; 6] = ["head", "script", "style", "template", "noscript", "title"];
/// HTML elements that start (and end) a line of text.
const BLOCKS: [&str; 19] = [
    "p", "div", "br", "tr", "li", "ul", "ol", "h1", "h2", "h3", "h4", "h5", "h6", "table", "blockquote", "pre", "hr", "section", "article",
];
/// HTML elements set apart from the next by a space (cells of a row).
const CELLS: [&str; 2] = ["td", "th"];

/// The bytes of a text part as text, by the `charset` its type names. `None`: a charset the pack
/// does not know. No label: UTF-8, else Windows-1252 (as today's engine reads it).
pub fn decode_charset(bytes: &[u8], charset: Option<&str>) -> Option<String> {
    let Some(label) = charset.map(|c| c.trim().trim_matches(['"', '\'']).to_ascii_lowercase()) else {
        return Some(match std::str::from_utf8(bytes) {
            Ok(text) => text.to_owned(),
            Err(_) => windows_1252(bytes),
        });
    };
    match label.as_str() {
        "utf-8" | "utf8" | "unicode-1-1-utf-8" => Some(String::from_utf8_lossy(bytes).into_owned()),
        // The Encoding Standard reads each of these labels as Windows-1252 (a superset of Latin-1 and ASCII).
        "us-ascii" | "ascii" | "iso-8859-1" | "iso8859-1" | "iso_8859-1" | "latin1" | "l1" | "cp819" | "ibm819" | "csisolatin1" | "iso-ir-100"
        | "windows-1252" | "cp1252" | "x-cp1252" => Some(windows_1252(bytes)),
        "iso-8859-15" | "iso8859-15" | "iso_8859-15" | "latin9" | "latin-9" | "l9" | "csisolatin9" => Some(latin_9(bytes)),
        _ => None,
    }
}

/// The 32 places where Windows-1252 differs from Latin-1 (0x80 to 0x9F); a place it leaves
/// undefined keeps its C1 code point, as the Encoding Standard says.
const CP1252_HIGH: [char; 32] = [
    '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}',
    '\u{0152}', '\u{008D}', '\u{017D}', '\u{008F}', '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
];

fn windows_1252(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| if (0x80..0xA0).contains(&b) { CP1252_HIGH[usize::from(b - 0x80)] } else { char::from(b) }).collect()
}

/// ISO-8859-15: Latin-1 with eight places changed (the euro sign among them).
fn latin_9(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| match b {
            0xA4 => '\u{20AC}',
            0xA6 => '\u{0160}',
            0xA8 => '\u{0161}',
            0xB4 => '\u{017D}',
            0xB8 => '\u{017E}',
            0xBC => '\u{0152}',
            0xBD => '\u{0153}',
            0xBE => '\u{0178}',
            _ => char::from(b),
        })
        .collect()
}

/// The `charset` parameter of a `Content-Type` value, without quotes.
pub fn charset_of(content_type: &str) -> Option<String> {
    content_type.split(';').skip(1).find_map(|p| {
        let (name, value) = p.split_once('=')?;
        name.trim().eq_ignore_ascii_case("charset").then(|| value.trim().trim_matches(['"', '\'']).to_string())
    })
}

/// The text of an HTML part: the words of its elements, a line for each block, the content of the
/// head, scripts and styles left out, comments and tags dropped, character references read.
pub fn html_text(html: &str) -> String {
    let mut out = String::new();
    let mut pre = 0usize;
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        push_text(&mut out, &rest[..at], pre > 0);
        rest = &rest[at..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        let Some(tag) = read_tag(rest) else {
            // A `<` that opens no tag is a word of the text.
            push_text(&mut out, "<", pre > 0);
            rest = &rest[1..];
            continue;
        };
        rest = tag.after;
        let name = tag.name.as_str();
        if !tag.closing && !tag.self_closing && IGNORED.contains(&name) {
            rest = after_closing(rest, name);
            continue;
        }
        if name == "pre" {
            pre = if tag.closing { pre.saturating_sub(1) } else { pre + 1 };
        }
        if name == "br" {
            out.push('\n');
        } else if BLOCKS.contains(&name) {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
        } else if CELLS.contains(&name) && tag.closing {
            out.push(' ');
        }
    }
    push_text(&mut out, rest, pre > 0);
    tidy_text(&out)
}

struct Tag<'a> {
    name: String,
    closing: bool,
    self_closing: bool,
    after: &'a str,
}

/// The tag at the start of `text` (which starts with `<`): its name in lower case and what follows
/// its `>`. A declaration (`<!DOCTYPE`) or an instruction (`<?`) is a tag with no name. `None`: the
/// `<` opens no tag. A tag that never ends takes the rest of the text.
fn read_tag(text: &str) -> Option<Tag<'_>> {
    let inner = &text[1..];
    let (closing, inner) = match inner.strip_prefix('/') {
        Some(after) => (true, after),
        None => (false, inner),
    };
    let first = inner.chars().next()?;
    if !(first.is_ascii_alphabetic() || (!closing && (first == '!' || first == '?'))) {
        return None;
    }
    let name: String = if first.is_ascii_alphabetic() {
        inner.chars().take_while(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase()
    } else {
        String::new()
    };
    // The end of the tag: the first `>` outside a quoted attribute value.
    let mut quote: Option<char> = None;
    for (i, c) in inner.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => {
                let self_closing = inner[..i].trim_end().ends_with('/');
                return Some(Tag { name, closing, self_closing, after: &inner[i + 1..] });
            }
            _ => {}
        }
    }
    Some(Tag { name, closing, self_closing: false, after: "" })
}

/// What follows the closing tag of `name` (its letters in any case); the rest is dropped when it
/// has none.
fn after_closing<'a>(text: &'a str, name: &str) -> &'a str {
    let close = format!("</{name}");
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find(&close) {
        let end = from + at + close.len();
        // `</style>` closes a style; `</styles>` does not.
        if lower[end..].starts_with(|c: char| c == '>' || c.is_ascii_whitespace() || c == '/') {
            return text[end..].find('>').map_or("", |gt| &text[end + gt + 1..]);
        }
        from = end;
    }
    ""
}

/// Text between tags: its character references read, and outside `<pre>` its line breaks made
/// spaces (in HTML a line starts only at a block or a `<br>`).
fn push_text(out: &mut String, text: &str, pre: bool) {
    let text = unescape(text);
    if pre {
        out.push_str(&text);
    } else {
        for c in text.chars() {
            out.push(if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c });
        }
    }
}

/// Character references: `&#n;`, `&#xh;` and the named ones mail is written with. One the reader
/// does not know stays as it is written.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest[1..].find(';').map(|e| e + 1).filter(|&e| e <= 32);
        let read = end.and_then(|e| reference(&rest[1..e]).map(|r| (r, e)));
        match read {
            Some((r, e)) => {
                out.push_str(r.as_str());
                rest = &rest[e + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn reference(name: &str) -> Option<String> {
    if let Some(number) = name.strip_prefix('#') {
        let n = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse::<u32>().ok()?,
        };
        let c = char::from_u32(n).filter(|&c| c != '\0').unwrap_or('\u{FFFD}');
        return Some(c.to_string());
    }
    let c = match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" | "ensp" | "emsp" | "thinsp" => " ",
        "shy" | "zwnj" | "zwj" => "",
        "copy" => "\u{A9}",
        "reg" => "\u{AE}",
        "trade" => "\u{2122}",
        "hellip" => "\u{2026}",
        "mdash" => "\u{2014}",
        "ndash" => "\u{2013}",
        "lsquo" => "\u{2018}",
        "rsquo" => "\u{2019}",
        "ldquo" => "\u{201C}",
        "rdquo" => "\u{201D}",
        "laquo" => "\u{AB}",
        "raquo" => "\u{BB}",
        "bull" => "\u{2022}",
        "middot" => "\u{B7}",
        "euro" => "\u{20AC}",
        "pound" => "\u{A3}",
        "yen" => "\u{A5}",
        "cent" => "\u{A2}",
        "deg" => "\u{B0}",
        "times" => "\u{D7}",
        "divide" => "\u{F7}",
        _ => return None,
    };
    Some(c.to_string())
}

/// Text with each line's runs of whitespace made one space and no more than one blank line in a
/// row (lifted from `rest.rs` `tidy_text`).
pub fn tidy_text(text: &str) -> String {
    let mut out = String::new();
    let mut blank = false;
    for line in text.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            if blank || out.is_empty() {
                continue;
            }
            blank = true;
        } else {
            blank = false;
        }
        out.push_str(&line);
        out.push('\n');
    }
    out.trim_end().to_owned()
}

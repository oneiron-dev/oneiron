//! Decoding of a page and its readable text, pure: bytes in, a page out.
//!
//! COPIED FROM old `crates/oneiron-web-fetch/src/web_fetch/render.rs` (`read_capped_body`'s ceiling,
//! `declared_charset_label`, `unquoted_parameter_value`, `decode_response_body`, `reported_charset_label`,
//! `resolve_canonical_url`, `collect_document_links`, `extract_readable_page`), with the client's parts left out:
//! the body arrives whole in the far side's answer, so the ceiling is checked on its length. The old Firecrawl
//! envelope is not carried: an outside renderer is a filler of `web.render` now.

use crate::address::{is_web_address, link_list, normalize};
use crate::forms::Rendered;
use dom_smoothie::{Config, Readability, TextMode};
use url::Url;

/// How many characters of a charset label the far side declared a word repeats.
const MAX_REPORTED_CHARSET_LABEL_CHARS: usize = 32;

/// Why a page's bytes are not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unread {
    /// More bytes than `web.fetch.max_bytes`.
    TooLarge(u64),
    /// A charset this pack cannot decode, or bytes that are not valid in the charset in force.
    NotText(String),
    /// The readability extraction failed.
    Extraction(String),
}

/// The ceiling, applied before anything else reads the bytes: at the ceiling is read, one byte over is not.
pub fn within_ceiling(body: &[u8], max_bytes: u64) -> Result<(), Unread> {
    if body.len() as u64 > max_bytes { Err(Unread::TooLarge(max_bytes)) } else { Ok(()) }
}

/// The `charset` parameter of a `Content-Type` value. Only a `;` outside a quoted string ends a parameter, and a
/// backslash in one escapes the next character: `text/html; note="x;charset=windows-1252"; charset=utf-8` has one
/// real charset, `utf-8`.
pub fn declared_charset_label(content_type: &str) -> Option<String> {
    let mut quoted = false;
    let mut escaped = false;
    content_type
        .split(move |c| match (escaped, c) {
            (true, _) => {
                escaped = false;
                false
            }
            (false, '\\') if quoted => {
                escaped = true;
                false
            }
            (false, '"') => {
                quoted = !quoted;
                false
            }
            (false, ';') => !quoted,
            _ => false,
        })
        .skip(1)
        .find_map(|parameter| {
            let (name, value) = parameter.split_once('=')?;
            name.trim().eq_ignore_ascii_case("charset").then(|| unquoted_parameter_value(value.trim()))
        })
}

/// One parameter value: a quoted string loses its quotes and its backslash escapes; any other is taken as written.
fn unquoted_parameter_value(value: &str) -> String {
    let Some(quoted) = value.strip_prefix('"') else { return value.to_string() };
    let mut out = String::new();
    let mut chars = quoted.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => out.extend(chars.next()),
            _ => out.push(c),
        }
    }
    out
}

/// The bytes as text. A byte-order mark outranks the header, a declared charset outranks the default, UTF-8 is the
/// default; a `<meta charset>` is not read. Closed: an unknown charset and a malformed sequence are refusals, never
/// replacement characters standing in for what was sent.
pub fn decode(body: &[u8], content_type: Option<&str>) -> Result<String, Unread> {
    let (encoding, bytes) = match encoding_rs::Encoding::for_bom(body) {
        Some((encoding, bom)) => (encoding, &body[bom..]),
        None => match content_type.and_then(declared_charset_label) {
            Some(label) => {
                let encoding = encoding_rs::Encoding::for_label_no_replacement(label.as_bytes())
                    .ok_or_else(|| Unread::NotText(format!("an unsupported charset: {}", label.chars().take(MAX_REPORTED_CHARSET_LABEL_CHARS).collect::<String>())))?;
                (encoding, body)
            }
            None => (encoding_rs::UTF_8, body),
        },
    };
    encoding.decode_without_bom_handling_and_without_replacement(bytes).map(std::borrow::Cow::into_owned).ok_or_else(|| Unread::NotText(format!("not valid {}", encoding.name())))
}

/// The page's own address: its canonical link resolved against where it was read, when that is a web address;
/// else where it was read.
fn canonical_address(final_address: &Url, candidate: Option<&str>) -> String {
    candidate.and_then(|raw| final_address.join(raw.trim()).ok()).map(|joined| normalize(&joined)).filter(is_web_address).map_or_else(|| final_address.to_string(), |url| url.to_string())
}

/// The one extraction: Markdown text, title, its own address and its links (read BEFORE the parse changes the
/// document; a relative link resolves against `<base href>` when there is one, else where the page was read).
pub fn extract(html: &str, final_address: &Url) -> Result<Rendered, Unread> {
    let final_address = normalize(final_address);
    let final_text = final_address.to_string();
    let config = Config { text_mode: TextMode::Markdown, ..Config::default() };
    let mut readability = Readability::new(html, Some(final_text.as_str()), Some(config)).map_err(|e| Unread::Extraction(e.to_string()))?;
    let base = readability.doc.select("base[href]").nodes().first().and_then(|node| node.attr("href")).and_then(|href| final_address.join(href.trim()).ok()).unwrap_or_else(|| final_address.clone());
    let hrefs: Vec<String> = readability.doc.select("a[href]").nodes().iter().filter_map(|node| node.attr("href").map(|h| h.to_string())).collect();
    let links = link_list(hrefs, &base);
    let article = readability.parse().map_err(|e| Unread::Extraction(e.to_string()))?;
    Ok(Rendered {
        text: article.text_content.to_string(),
        title: article.title.trim().to_string(),
        address: canonical_address(&final_address, article.url.as_deref()),
        final_address: Some(final_text),
        links,
    })
}

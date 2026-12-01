// PORTED FROM crates/oneiron/src/mail_pack/rest.rs @ fc850abbb26
//! The words of a body as plain text (design 3.2: `mail.body` holds "the body as plain text"): the charsets a mail
//! part names, and the text of an HTML part. It reads; it fetches nothing, runs nothing and follows no link: a
//! script, a style and the head are dropped, a link is its words (ML-11).
//!
//! `html_text`, `tidy_text` and the element lists are the old `rest.rs`'s, over the same HTML tree reader
//! (`dom_query`), so the tree rules and the character references are HTML's own; `decode_charset` is the old
//! `mime.rs`'s, over the same charset tables (`encoding_rs`).

use dom_query::Document;

/// HTML elements whose content is not text.
const IGNORED: [&str; 6] = ["head", "script", "style", "template", "noscript", "title"];
/// HTML elements that start a new line of text.
const BLOCKS: [&str; 18] = ["p", "div", "br", "tr", "li", "ul", "ol", "h1", "h2", "h3", "h4", "h5", "h6", "table", "blockquote", "pre", "hr", "section"];

/// Bytes as text in `charset` (any label of the Encoding Standard; a byte order mark wins over the label and is
/// dropped), else as UTF-8, else as Windows-1252.
pub fn decode_charset(bytes: &[u8], charset: Option<&str>) -> String {
    if let Some(encoding) = charset.and_then(|label| encoding_rs::Encoding::for_label(label.trim().as_bytes())) {
        return encoding.decode(bytes).0.into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned(),
    }
}

/// The visible text of an HTML body, a line per block.
pub fn html_text(html: &str) -> String {
    html_text_counted(html).0
}

/// [`html_text`], and the nodes of the tree it visited: its work, one step for a node.
pub(super) fn html_text_counted(html: &str) -> (String, usize) {
    let document = Document::from(html);
    let (mut out, mut steps) = (String::new(), 0);
    let mut pending = vec![document.root()];
    while let Some(node) = pending.pop() {
        steps += 1;
        if node.is_text() {
            out.push_str(&node.text());
            continue;
        }
        if let Some(name) = node.node_name() {
            let name = name.to_ascii_lowercase();
            if IGNORED.contains(&name.as_str()) {
                continue;
            }
            if BLOCKS.contains(&name.as_str()) && !out.ends_with('\n') {
                out.push('\n');
            }
        }
        let children = node.children_it(false).collect::<Vec<_>>();
        pending.extend(children.into_iter().rev());
    }
    (tidy_text(&out), steps)
}

/// Text with each line's runs of whitespace made one space and no more than one blank line in a row.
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A part in a charset other than UTF-8 and Latin-1 reads as its words, and a byte order mark is no word.
    #[test]
    fn a_part_reads_in_the_charset_it_names() {
        assert_eq!(decode_charset(&[0x93, 0xFA, 0x96, 0x7B], Some("Shift_JIS")), "日本");
        assert_eq!(decode_charset(&[0xEF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2], Some(" windows-1251 ")), "привет");
        assert_eq!(decode_charset(&[0xFF, 0xFE, 0x68, 0x00, 0x69, 0x00], Some("utf-16")), "hi");
        assert_eq!(decode_charset(&[0xEF, 0xBB, 0xBF, b'h', b'i'], Some("utf-8")), "hi");
        assert_eq!(decode_charset(&[0x93, b'x', 0x94], Some("no-such-charset")), "\u{201C}x\u{201D}");
    }

    /// The text is the tree's: the head ends where HTML ends it, a script shows nothing however its tag is written,
    /// and a character reference reads as HTML reads it.
    #[test]
    fn html_reads_by_the_rules_of_its_tree() {
        assert_eq!(html_text("<title>t</title><p>body</p>"), "body");
        assert_eq!(html_text("<p>a</p><script/>hidden()</script><p>b</p>"), "a\nb");
        assert_eq!(html_text("<p>&#128;5 &copy 2026 caf&eacute; &amp; &lt;b&gt;</p>"), "\u{20AC}5 \u{A9} 2026 caf\u{E9} & <b>");
        assert_eq!(html_text("<div>one</div><div>two<br>three</div><style>p{}</style>"), "one\ntwo\nthree");
    }

    /// 200,000 bytes of each hostile shape (references that never end, ignored elements without number) are read in
    /// work that is linear in the input: no more steps than bytes.
    #[test]
    fn hostile_html_is_read_in_linear_work() {
        let ampersands = "&".repeat(200_000);
        let (text, steps) = html_text_counted(&ampersands);
        assert_eq!(text, ampersands);
        assert!(steps <= ampersands.len(), "{steps}");
        let scripts = format!("<body>{}</body>", "<script>x</script>".repeat(200_000 / 18));
        let (text, steps) = html_text_counted(&scripts);
        assert_eq!(text, "");
        assert!(steps <= scripts.len(), "{steps}");
    }
}

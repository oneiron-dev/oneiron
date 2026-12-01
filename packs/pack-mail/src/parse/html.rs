// PORTED FROM crates/oneiron/src/channel_identity_provider/mail_html.rs @ fc850abbb26
//! A mail body's HTML alternative. The HTML a drafter writes is read through an HTML parser and written again from a
//! small set of elements and attributes, so the document that is approved and the document that sends are one
//! canonical text. Markup outside the set is refused, not dropped, so the drafter learns what would not send.

use std::fmt::Write as _;

use dom_query::{Document, NodeRef};

/// How large an HTML alternative may be. [`HtmlBounds::DEFAULT`] holds the old numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HtmlBounds {
    /// The longest HTML, in bytes, as drafted and as written again.
    pub bytes: usize,
    /// The deepest element nesting.
    pub depth: usize,
    /// The longest link, in bytes.
    pub href: usize,
}

impl HtmlBounds {
    pub const DEFAULT: HtmlBounds = HtmlBounds { bytes: 256 * 1024, depth: 64, href: 2_048 };
}

/// The elements a message sends.
const ELEMENTS: [&str; 26] =
    ["a", "b", "blockquote", "br", "code", "div", "em", "h1", "h2", "h3", "h4", "h5", "h6", "hr", "i", "li", "ol", "p", "pre", "s", "span", "strong", "sub", "sup", "u", "ul"];
/// The elements of them that hold no content.
const VOID: [&str; 2] = ["br", "hr"];
/// What a `<head>` may hold: none of it is sent.
const HEAD_DROPPED: [&str; 2] = ["meta", "title"];

/// One step of the walk: a node to write, at its nesting depth, or the closing tag of an element written.
enum Step<'a> {
    Open(NodeRef<'a>, usize),
    Close(String),
}

/// `html` written again as the one document a message sends: its text, and of its markup only links (`http`,
/// `https`, `mailto`), paragraphs, line breaks, rules, headings, lists, quotes, code and simple emphasis, with `dir`
/// and `lang` on any of them. Comments and a `<head>`'s `<meta>` and `<title>` are left out. Refused, with the first
/// thing that is not sent: any other element or attribute, a link of another scheme or past `bounds.href`, nesting
/// deeper than `bounds.depth`, HTML that is blank or longer than `bounds.bytes` as drafted or as written again.
pub fn sanitize_mail_html(html: &str, bounds: &HtmlBounds) -> Result<String, String> {
    if html.trim().is_empty() || html.len() > bounds.bytes {
        return Err(format!("mail html: the HTML is 1 to {} bytes", bounds.bytes));
    }
    let document = Document::from(html);
    let mut out = String::with_capacity(html.len() + 64);
    out.push_str("<!DOCTYPE html><html><body>");
    let mut pending = vec![Step::Open(document.root(), 0)];
    while let Some(step) = pending.pop() {
        let (node, depth) = match step {
            Step::Close(name) => {
                let _ = write!(out, "</{name}>");
                continue;
            }
            Step::Open(node, depth) => (node, depth),
        };
        if node.is_text() {
            escape_into(&mut out, &node.text(), false);
            continue;
        }
        if node.is_comment() || node.is_doctype() {
            continue;
        }
        let children: Vec<NodeRef<'_>> = node.children_it(false).collect();
        let Some(name) = node.node_name() else {
            if node.is_document() || node.is_fragment() {
                push_children(&mut pending, children, depth);
                continue;
            }
            return Err("mail html: the HTML holds a node that is not sent".to_owned());
        };
        let name = name.to_ascii_lowercase();
        match name.as_str() {
            // The frame the parser puts around any text: one is written around the whole, with no attribute.
            "html" | "body" => {
                if !node.attrs().is_empty() {
                    return Err(format!("mail html: <{name}> takes no attribute"));
                }
                push_children(&mut pending, children, depth);
                continue;
            }
            "head" => {
                let dropped = |child: &NodeRef<'_>| child.node_name().is_some_and(|name| HEAD_DROPPED.contains(&name.to_ascii_lowercase().as_str()));
                if !children.iter().all(|child| dropped(child) || child.is_comment() || child.is_text()) {
                    return Err("mail html: a <head> holds only <meta> and <title>".to_owned());
                }
                continue;
            }
            _ => {}
        }
        if !ELEMENTS.contains(&name.as_str()) {
            return Err(format!("mail html: <{name}> is not sent: use text, links, paragraphs, lists, quotes, code and simple emphasis"));
        }
        if depth >= bounds.depth {
            return Err(format!("mail html: the HTML nests deeper than {} elements", bounds.depth));
        }
        let _ = write!(out, "<{name}");
        for attribute in node.attrs() {
            let key = attribute.name.local.to_ascii_lowercase();
            let value: &str = &attribute.value;
            if attribute.name.prefix.is_some() || !attribute_sent(&name, &key, value, bounds) {
                return Err(format!("mail html: the attribute {key} on <{name}> is not sent: only href on <a> (http, https or mailto), dir and lang"));
            }
            let _ = write!(out, " {key}=\"");
            escape_into(&mut out, value.trim(), true);
            out.push('"');
        }
        out.push('>');
        if VOID.contains(&name.as_str()) {
            continue;
        }
        // A parser drops one line break right after `<pre>`: one is written there, so the text reads back exactly.
        if name == "pre" {
            out.push('\n');
        }
        pending.push(Step::Close(name));
        push_children(&mut pending, children, depth + 1);
    }
    out.push_str("</body></html>");
    if out.len() > bounds.bytes {
        return Err(format!("mail html: the HTML is longer than {} bytes once written again", bounds.bytes));
    }
    Ok(out)
}

/// Queues `children` to be written in document order, at `depth`.
fn push_children<'a>(pending: &mut Vec<Step<'a>>, children: Vec<NodeRef<'a>>, depth: usize) {
    pending.extend(children.into_iter().rev().map(|child| Step::Open(child, depth)));
}

/// Whether the attribute `key="value"` on `<element>` is sent.
fn attribute_sent(element: &str, key: &str, value: &str, bounds: &HtmlBounds) -> bool {
    let value = value.trim();
    match key {
        "href" => {
            let lower = value.to_ascii_lowercase();
            element == "a"
                && value.len() <= bounds.href
                && !value.chars().any(|c| c.is_control() || c.is_whitespace())
                && ["https://", "http://", "mailto:"].iter().any(|scheme| lower.starts_with(scheme) && lower.len() > scheme.len())
        }
        "dir" => matches!(value, "ltr" | "rtl" | "auto"),
        "lang" => (1..=35).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'),
        _ => false,
    }
}

/// Writes `text` escaped for HTML text, or for a quoted attribute value. A carriage return is written as a
/// reference: a parser reads a bare one as a line feed, so the document would not read back as it stands.
fn escape_into(out: &mut String, text: &str, attribute: bool) {
    for c in text.chars() {
        match c {
            '\r' => out.push_str("&#13;"),
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn sent(html: &str) -> Result<String, String> {
        sanitize_mail_html(html, &HtmlBounds::DEFAULT)
    }

    /// Only the allowlist is sent: a script, an image, a handler, a style or a link that runs code is refused, not
    /// dropped.
    #[test]
    fn markup_outside_the_allowlist_is_refused_not_dropped() {
        assert_eq!(sent("<p dir=rtl>Hi <a href=' https://example.org/?a=1&b=2 '>there</a><br>x</p>").unwrap(), "<!DOCTYPE html><html><body><p dir=\"rtl\">Hi <a href=\"https://example.org/?a=1&amp;b=2\">there</a><br>x</p></body></html>");
        for refused in ["<script>x()</script>", "<p onclick=\"x()\">a</p>", "<img src=\"https://example.org/x.png\">", "<a href=\"javascript:x()\">a</a>", "<p style=\"color:red\">a</p>", "<body class=\"x\">a</body>", "<head><link rel=\"x\"></head>a", "<a href=\"https://\">a</a>", "  "] {
            assert!(sent(refused).is_err(), "{refused}");
        }
    }

    /// The ceilings hold before and after: the bytes as drafted and as written again, the nesting, a link's length.
    #[test]
    fn the_ceilings_hold_before_and_after() {
        let nested = |depth: usize| format!("{}x{}", "<div>".repeat(depth), "</div>".repeat(depth));
        assert!(sent(&nested(64)).is_ok());
        assert!(sent(&nested(65)).is_err());
        assert!(sent(&"a".repeat(256 * 1024 + 1)).is_err());
        // Under the ceiling as drafted, over it once each `&` is written as a reference.
        assert!(sent(&"&".repeat(100_000)).is_err());
        let link = |len: usize| format!("<a href=\"https://example.org/{}\">a</a>", "p".repeat(len - 20));
        assert!(sent(&link(2_048)).is_ok());
        assert!(sent(&link(2_049)).is_err());
    }

    proptest! {
        /// Any text at all is sent as text: written again it reads back as the same text, and what is sent is its own
        /// canonical form (written again it does not change), so the approved and the sent document are one.
        #[test]
        fn any_text_is_sent_as_text_and_the_sent_form_is_canonical(text in "\\PC{0,200}", bold in any::<bool>()) {
            let mut escaped = String::new();
            escape_into(&mut escaped, &text, false);
            let html = if bold { format!("<p><b>{escaped}</b></p>") } else { format!("<pre>{escaped}</pre>") };
            let once = sent(&html).unwrap();
            prop_assert!(!once.contains("<script") || text.contains("<script"));
            prop_assert_eq!(&sent(&once).unwrap(), &once);
            let read = Document::from(once.as_str());
            prop_assert_eq!(read.select("body").text().to_string(), text);
        }
    }
}

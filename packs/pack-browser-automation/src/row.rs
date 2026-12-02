// PORTED FROM crates/oneiron-browser/src/row.rs @ fc850abbb26
//! A row: one element a program reads or acts on, and what its page shows
//! of it beyond its role and name (FIX 6851): where a link goes, a
//! heading's level, and the datetimes the element carries. An absent field
//! is no such datum; one the read could not give is named in `unavailable`,
//! never left silently absent. A secret's row carries the handle its value
//! became (FIX 8028), never the value.

//!
//! Changes against the old file: the forms derive no JSON schema; `href_recipient` is public and takes the href; a
//! row carries the quote of a control that pays (`quote`) and the id and the sender of the item it shows (`item_id`,
//! `item_from`): the three are new with this pack.

use crate::secret_fields::RowSecret;
use serde::{Deserialize, Serialize};

/// One element a program can read or act on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    /// The row's live handle: on a page, its DOM node in its document, never
    /// reused within the session; on a desktop, its locator.
    #[serde(rename = "ref")]
    pub target: String,
    /// The row's semantic locator (its role, name and named ancestors): what
    /// a replay program stores, resolved on the page as it is then.
    pub locator: String,
    pub role: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<String>,
    pub depth: u16,
    /// Where a link row goes: its whole destination, resolved against its
    /// document's base, in whatever scheme it names (http, https, mailto,
    /// tel, data, javascript, which is never run, or another). Only link
    /// rows carry one; a link with no destination carries none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub href: Option<String>,
    /// A heading row's semantic level, 1 the highest, as its engine reads
    /// it. Only heading rows carry one; `depth` stays the row's nesting
    /// among named scopes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u32>,
    /// The `datetime` attribute texts the row's element carries, as
    /// written, in document order: its own, else its nearest DOM
    /// ancestor's, and on a link or control row every one inside it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub datetimes: Vec<String>,
    /// The fields this row may hold that its read could not fill, and why:
    /// a field named here is unknown, not absent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unavailable: Vec<RowFieldGap>,
    /// The secret the row's value is (FIX 8028): its kind and the run-bound
    /// handle it became where it was found, or why it has none. `value`
    /// then shows the handle, a card's last four digits with it, never the
    /// secret; a type or expect names the handle as its `secret`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<RowSecret>,
    /// What a click of this control would charge, as the driver read it from the page FOR THIS CONTROL. Only a
    /// control that pays carries one; a quote the driver could not read is absent, and no pay press is prepared
    /// without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<RowQuote>,
    /// The id the page gives the item this row shows (a message's, a post's), as the driver read it from the
    /// element; absent where the page gives none. New with this pack: a caller proves a send by reading it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    /// Who the item is from, as the page names them (a sender's name or address); absent where it names nobody.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_from: Option<String>,
}

/// A price as a page shows it: the amount in the smallest unit of its currency, and the currency's code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowQuote {
    pub amount: u64,
    pub currency: String,
}

/// The protocol-level recipient a `mailto:`/`tel:` link row's href names
/// (FIX 12395): its scheme in lowercase with its recipient as written,
/// before any `?query` or `#fragment`. Any other href (none, `http(s)`,
/// `javascript:`, `data:`, another scheme), an empty recipient, or a
/// normalized form over 512 bytes, which no grant can name, yields none,
/// and the send reports the page origin instead.
/// The longest recipient a grant can name, in bytes (FIX 12395).
pub const HREF_RECIPIENT_BYTES: usize = 512;

pub fn href_recipient(href: &str) -> Option<String> {
    let (scheme, rest) = if href
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("mailto:"))
    {
        ("mailto:", &href[7..])
    } else if href
        .get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("tel:"))
    {
        ("tel:", &href[4..])
    } else {
        return None;
    };
    let recipient = rest.split(['?', '#']).next().unwrap_or("");
    if recipient.is_empty() {
        return None;
    }
    let audience = format!("{scheme}{recipient}");
    if audience.len() > HREF_RECIPIENT_BYTES {
        return None;
    }
    Some(audience)
}

/// A row field its read could not fill, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowFieldGap {
    pub field: RowGapField,
    pub reason: RowGapReason,
}

/// The row fields a gap can name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowGapField {
    Href,
    Level,
    Datetime,
}

/// Why a row field is unavailable: the reason set (FIX 6851).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowGapReason {
    /// The row's accessibility node names no DOM node (generated text).
    NoDomNode,
    /// The page's DOM read no longer holds the row's node: the page moved
    /// between its reads.
    StaleNode,
    /// The row's node sits in a frame the engine's DOM read does not cover.
    OutsideDomRead,
    /// The DOM read failed (past the message bound, an engine error or its
    /// time); the rest of the answer stands.
    ReadFailed,
    /// The row's destination has no whole form: a relative href with no
    /// usable base, one that does not parse, or a cut accessibility
    /// destination with no href attribute to complete it.
    Unresolvable,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_12395_a_mailto_or_tel_href_names_its_recipient() {
        assert_eq!(href_recipient("MAILTO:a@example.com?subject=x").as_deref(), Some("mailto:a@example.com"));
        assert_eq!(href_recipient("tel:+15550100#x").as_deref(), Some("tel:+15550100"));
        assert_eq!(href_recipient("mailto:?subject=x"), None, "an empty recipient");
        assert_eq!(href_recipient("https://example.com/"), None);
        assert_eq!(href_recipient("javascript:alert(1)"), None);
        let long = format!("mailto:{}@example.com", "a".repeat(HREF_RECIPIENT_BYTES));
        assert_eq!(href_recipient(&long), None, "past 512 bytes no grant can name it");
        let edge = format!("tel:{}", "1".repeat(HREF_RECIPIENT_BYTES - 4));
        assert_eq!(href_recipient(&edge).map(|a| a.len()), Some(HREF_RECIPIENT_BYTES));
    }
}

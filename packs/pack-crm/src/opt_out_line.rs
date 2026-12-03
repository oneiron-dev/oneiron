// PORTED FROM crates/oneiron/src/campaign/sender.rs, campaign/compliance/opt_out_language.rs @ fc850abbb26
//! How one campaign email carries its way out, by the campaign's send mode, and the line in the member's language.
//!
//! A one-to-one mail ends with one plain line naming the sender's address: the reader replies STOP, which the
//! reply path turns into a stop. A bulk mail carries the one-click link in its headers (RFC 8058) and no line.
//! The line is in the member's language, chosen once from the member's jurisdiction and kept with the entry, so a
//! second try builds the same bytes (FIX [CAMPAIGN-OPT-OUT-LINE-LOCALE]): Japanese, German or French, else English.

/// A language the opt-out line is written in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OptOutLanguage {
    #[default]
    English,
    Japanese,
    German,
    French,
}

impl OptOutLanguage {
    /// The stored tag: the BCP 47 primary language subtag.
    pub const fn as_tag(self) -> &'static str {
        match self {
            OptOutLanguage::English => "en",
            OptOutLanguage::Japanese => "ja",
            OptOutLanguage::German => "de",
            OptOutLanguage::French => "fr",
        }
    }

    /// The language a stored tag names; `None` for any other tag.
    pub fn parse(tag: &str) -> Option<Self> {
        match tag {
            "en" => Some(OptOutLanguage::English),
            "ja" => Some(OptOutLanguage::Japanese),
            "de" => Some(OptOutLanguage::German),
            "fr" => Some(OptOutLanguage::French),
            _ => None,
        }
    }

    /// The language of a mail to a member in `jurisdiction`, a token `compliance` normalized; English for every
    /// jurisdiction without its own, and when the member has none. // NAMES[compliance]
    pub fn for_jurisdiction(jurisdiction: Option<&str>) -> Self {
        match jurisdiction {
            Some("JP") => OptOutLanguage::Japanese,
            Some("EU/DE") => OptOutLanguage::German,
            Some("EU/FR") => OptOutLanguage::French,
            _ => OptOutLanguage::English,
        }
    }

    /// The line's words before and after the sender's address. Every line asks for a reply the reply path reads as
    /// a stop (配信停止 is a stop word), and names the address beside the statement.
    pub const fn line_parts(self) -> (&'static str, &'static str) {
        match self {
            OptOutLanguage::English => {
                ("If you would rather not hear from me again, reply STOP to ", " and I will not write to you again.")
            }
            OptOutLanguage::Japanese => {
                ("今後のご連絡が不要な場合は、", " 宛に「配信停止」とご返信ください。以後ご連絡いたしません。")
            }
            OptOutLanguage::German => (
                "Wenn Sie keine weiteren Nachrichten von mir erhalten möchten, antworten Sie mit STOP an ",
                ", dann schreibe ich Ihnen nicht mehr.",
            ),
            OptOutLanguage::French => (
                "Si vous ne souhaitez plus recevoir de messages de ma part, répondez STOP à ",
                " et je ne vous écrirai plus.",
            ),
        }
    }
}

/// How one campaign email carries its way out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EmailOptOut {
    /// A one-to-one mail: the line, in this language, in the body; no bulk header.
    BodyLine(OptOutLanguage),
    /// A bulk mail: List-Unsubscribe and List-Unsubscribe-Post for this one-click link; no line.
    ListUnsubscribe(String),
}

/// The campaign's send mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendMode {
    OneToOne,
    Bulk,
}

impl SendMode {
    /// The mode a stored word names; `None` for any other word.
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "one_to_one" => Some(SendMode::OneToOne),
            "bulk" => Some(SendMode::Bulk),
            _ => None,
        }
    }
}

/// The way out an entry's stored keys give: a bulk mode and its link together, or a one-to-one line, English when
/// no language is named. `None` for any other shape (a bulk mode with a language, a link without its mode, an
/// unknown language or mode, or English named outright, which an entry never stores): such an entry is not sendable.
pub fn email_opt_out(send_mode: Option<&str>, link: Option<&str>, language_tag: Option<&str>) -> Option<EmailOptOut> {
    match (send_mode.map(SendMode::parse), link, language_tag) {
        (None, None, None) => Some(EmailOptOut::BodyLine(OptOutLanguage::English)),
        (None, None, Some(tag)) => OptOutLanguage::parse(tag)
            .filter(|language| *language != OptOutLanguage::English)
            .map(EmailOptOut::BodyLine),
        (Some(Some(SendMode::Bulk)), Some(uri), None) => Some(EmailOptOut::ListUnsubscribe(uri.to_owned())),
        _ => None,
    }
}

/// The way out of a one-to-one mail to a receiver observed at these places (each a jurisdiction token of
/// `compliance` and the moment it was observed): the line in the language of the LATEST observation, the first
/// token among equal moments; the weight of an observation plays no part (old `K/compliance/opt_out_language.rs`
/// lines 82 to 95 through `gate/dispatch_compliance/observations.rs` `select_jurisdiction`). English where none is
/// known or the place has no language of its own.
pub fn one_to_one_opt_out<'a>(places: impl IntoIterator<Item = (&'a str, u64)>) -> EmailOptOut {
    let place = places.into_iter().min_by(|(left, at_left), (right, at_right)| at_right.cmp(at_left).then_with(|| left.cmp(right))).map(|(place, _)| place);
    EmailOptOut::BodyLine(OptOutLanguage::for_jurisdiction(place))
}

/// The body a campaign email carries. One-to-one: the step's body with its trailing white space dropped, one blank
/// line, then the line naming `sender_address`. Bulk: the step's body as filed. The same inputs give the same bytes.
pub fn email_body_with_opt_out(step_body: &str, sender_address: &str, opt_out: &EmailOptOut) -> String {
    match opt_out {
        EmailOptOut::BodyLine(language) => {
            let (head, tail) = language.line_parts();
            format!("{}\n\n{head}{sender_address}{tail}", step_body.trim_end())
        }
        EmailOptOut::ListUnsubscribe(_) => step_body.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_one_to_one_mail_ends_with_one_line_in_the_members_language() {
        let line = email_body_with_opt_out("Hello there \n\n", "me@example.com", &EmailOptOut::BodyLine(OptOutLanguage::German));
        assert_eq!(
            line,
            "Hello there\n\nWenn Sie keine weiteren Nachrichten von mir erhalten möchten, antworten Sie mit STOP an me@example.com, dann schreibe ich Ihnen nicht mehr."
        );
        let bulk = email_body_with_opt_out("Hello \n", "me@example.com", &EmailOptOut::ListUnsubscribe("https://example.com/x".into()));
        assert_eq!(bulk, "Hello \n");
        assert_eq!(OptOutLanguage::for_jurisdiction(Some("JP")), OptOutLanguage::Japanese);
        assert_eq!(OptOutLanguage::for_jurisdiction(Some("US/CA")), OptOutLanguage::English);
        assert_eq!(OptOutLanguage::for_jurisdiction(None), OptOutLanguage::English);
    }

    #[test]
    fn only_the_shapes_an_entry_stores_are_sendable() {
        assert_eq!(email_opt_out(None, None, None), Some(EmailOptOut::BodyLine(OptOutLanguage::English)));
        assert_eq!(email_opt_out(None, None, Some("fr")), Some(EmailOptOut::BodyLine(OptOutLanguage::French)));
        assert_eq!(email_opt_out(None, None, Some("en")), None, "English is never named outright");
        assert_eq!(email_opt_out(None, None, Some("xx")), None);
        assert_eq!(email_opt_out(Some("bulk"), Some("https://example.com/u"), None), Some(EmailOptOut::ListUnsubscribe("https://example.com/u".into())));
        assert_eq!(email_opt_out(Some("bulk"), None, None), None, "a bulk mail without its link is not sendable");
        assert_eq!(email_opt_out(Some("bulk"), Some("https://example.com/u"), Some("de")), None);
        assert_eq!(email_opt_out(None, Some("https://example.com/u"), None), None);
        assert_eq!(email_opt_out(Some("one_to_one"), None, None), None);
        assert_eq!(email_opt_out(Some("Bulk"), Some("https://example.com/u"), None), None);
    }

    proptest! {
        #[test]
        fn every_tag_reads_back_to_its_language(n in 0usize..4) {
            let language = [OptOutLanguage::English, OptOutLanguage::Japanese, OptOutLanguage::German, OptOutLanguage::French][n];
            prop_assert_eq!(OptOutLanguage::parse(language.as_tag()), Some(language));
        }
    }
}

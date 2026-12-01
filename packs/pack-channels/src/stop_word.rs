// PORTED FROM crates/oneiron/src/surface_event/stop_reply.rs @ fc850abbb26
//! Whether a message that came in is a stop word and nothing else. Values in, a verdict out.
//!
//! The words themselves are the Setting `channels.stop.words`; today's list is its default.

use unicode_normalization::UnicodeNormalization;

/// The reply and forward prefixes a subject may lead with, compared ignoring ASCII case.
pub const REPLY_PREFIXES: [&str; 3] = ["Re:", "Fwd:", "Fw:"];

/// True when `text` is one of `stop_words` and nothing else: NFKC-folded (full-width letters read as ASCII),
/// trimmed, compared ignoring ASCII case.
/// Old `stop_reply.rs`, `is_stop_reply`.
pub fn is_stop_word(text: &str, stop_words: &[String]) -> bool {
    let folded: String = text.nfkc().collect();
    let folded = folded.trim();
    stop_words.iter().any(|word| folded.eq_ignore_ascii_case(word))
}

/// `subject` without the reply and forward prefixes that lead it, NFKC-folded, so `Re: Fwd: STOP` reads as `STOP`.
/// Old `stop_reply.rs`, `email_subject_for_stop`.
pub fn without_reply_prefixes(subject: &str) -> String {
    let folded: String = subject.nfkc().collect();
    let mut rest = folded.trim_start();
    // Each turn cuts at least three bytes, so the loop is linear in the subject.
    while let Some(prefix) =
        REPLY_PREFIXES.iter().find(|prefix| rest.get(..prefix.len()).is_some_and(|head| head.eq_ignore_ascii_case(prefix)))
    {
        rest = rest[prefix.len()..].trim_start();
    }
    rest.to_owned()
}

/// The rest of a text that leads with a mention of one account (`<@U123> stop`): the account named and the rest.
/// `None` when no mention leads it, or the account is empty or not ASCII letters and digits. Whether the account
/// named is the one that received the message is the platform pack's to prove.
/// Old `stop_reply.rs`, the first half of `slack_bot_addressed_stop`.
pub fn after_leading_mention(text: &str) -> Option<(&str, &str)> {
    let (account, rest) = text.trim_start().strip_prefix("<@")?.split_once('>')?;
    (!account.is_empty() && account.bytes().all(|byte| byte.is_ascii_alphanumeric())).then_some((account, rest))
}

/// The whole rule for one message that came in: its own words are a stop word and nothing else, or, for a
/// message that has a subject (a mail), its subject is one after its reply prefixes are cut. The prefixes are cut
/// off a SUBJECT only: a chat message `Re: STOP` is no stop.
/// Old `stop_reply.rs`, `message_is_stop_reply` (the text and the subject rule; the provider's own evidence is the
/// platform pack's).
pub fn message_is_a_stop(text: &str, subject: Option<&str>, stop_words: &[String]) -> bool {
    is_stop_word(text, stop_words) || subject.is_some_and(|subject| is_stop_word(&without_reply_prefixes(subject), stop_words))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// The old list, `STOP_REPLY_KEYWORDS`: today's default of `channels.stop.words`.
    fn old_words() -> Vec<String> {
        ["STOP", "STOPALL", "UNSUBSCRIBE", "CANCEL", "END", "QUIT", "配信停止", "停止"].map(str::to_owned).to_vec()
    }

    /// FIX 12101: a stop word written as the whole message opts out, whatever its ASCII case, its full-width
    /// letters or the space around it; a stop word inside other words does not.
    #[test]
    fn fix_12101_a_stop_word_is_the_whole_message_folded_and_trimmed() {
        let words = old_words();
        for text in ["STOP", " stop\n", "Ｓｔｏｐ", "unsubscribe", "配信停止", "\t停止 "] {
            assert!(is_stop_word(text, &words), "{text:?}");
            assert!(message_is_a_stop(text, None, &words), "{text:?}");
        }
        for text in ["please stop", "STOP!", "", "stopp", "s t o p"] {
            assert!(!is_stop_word(text, &words), "{text:?}");
        }
        assert!(!is_stop_word("STOP", &[]), "the words are the Setting's, not built in");
    }

    /// FIX 12240: a reply's subject is a stop word after its `Re:` and `Fwd:` prefixes, of any ASCII case and
    /// in any number; a prefix alone or a stop word inside the subject is not.
    #[test]
    fn fix_12240_a_reply_subject_is_a_stop_after_its_prefixes() {
        let words = old_words();
        assert_eq!(without_reply_prefixes("Re: Fwd: STOP"), "STOP");
        assert_eq!(without_reply_prefixes("RE:fw:  FWD: stop "), "stop ");
        assert_eq!(without_reply_prefixes("Ｒｅ: STOP"), "STOP", "the fold comes before the cut");
        assert_eq!(without_reply_prefixes("Reply: STOP"), "Reply: STOP");
        assert!(message_is_a_stop("see the subject", Some("Re: Fwd: STOP"), &words));
        assert!(message_is_a_stop("", Some("re: 配信停止"), &words));
        assert!(!message_is_a_stop("", Some("Re:"), &words));
        assert!(!message_is_a_stop("", Some("Re: please STOP sending"), &words));
        // The old rule the first port widened: the prefixes are cut off a subject only. A chat message that
        // reads `Re: STOP` is no stop; the same words as a mail's subject are; a stop word as the message's own
        // words is one with or without a subject.
        assert!(!message_is_a_stop("Re: STOP", None, &words), "a chat message with a reply prefix is no stop");
        assert!(!message_is_a_stop("Re: STOP", Some("our meeting"), &words), "nor are a mail's own words with a prefix");
        assert!(message_is_a_stop("STOP", Some("our meeting"), &words));
    }

    /// A leading mention names one account of ASCII letters and digits and hands back the rest; anything else
    /// is no mention.
    #[test]
    fn a_leading_mention_names_one_plain_account() {
        assert_eq!(after_leading_mention("  <@U123> stop"), Some(("U123", " stop")));
        assert_eq!(after_leading_mention("<@> stop"), None);
        assert_eq!(after_leading_mention("<@U-1> stop"), None);
        assert_eq!(after_leading_mention("<@U123 stop"), None);
        assert_eq!(after_leading_mention("stop <@U123>"), None);
        let (_, rest) = after_leading_mention("<@BOT1> STOP").unwrap();
        assert!(is_stop_word(rest, &old_words()));
    }

    proptest! {
        /// Cutting the prefixes is idempotent and never leaves a prefix in front.
        #[test]
        fn cutting_the_prefixes_twice_cuts_nothing_more(subject in "((?i)re:|fwd:|fw:| ){0,6}[a-zA-Z: ]{0,12}") {
            let once = without_reply_prefixes(&subject);
            prop_assert_eq!(without_reply_prefixes(&once), once.clone());
            prop_assert!(!REPLY_PREFIXES.iter().any(|p| once.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p))));
        }
    }
}

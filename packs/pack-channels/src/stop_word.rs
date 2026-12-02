// PORTED FROM crates/oneiron/src/surface_event/stop_reply.rs @ fc850abbb26
//! Whether a message that came in is a stop word and nothing else. Values in, a verdict out.
//!
//! The words themselves are the Setting `channels.stop.words`; today's list is its default.

use crate::event_check::sender_key;
use crate::forms::{DeliveryState, EventIn, EventSort};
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
/// named is the one that received the message is the platform pack's to prove ([`mention_is_a_stop`]).
/// Old `stop_reply.rs`, the first half of `slack_bot_addressed_stop`.
pub fn after_leading_mention(text: &str) -> Option<(&str, &str)> {
    let (account, rest) = text.trim_start().strip_prefix("<@")?.split_once('>')?;
    (!account.is_empty() && account.bytes().all(|byte| byte.is_ascii_alphanumeric())).then_some((account, rest))
}

/// What the platform pack's `decode` PROVED about a message that leads with a mention, from the platform's own
/// delivery and never from the message's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MentionProof<'a> {
    /// The delivery was addressed to the installation that received it: a mention of it, or a direct message to
    /// it (old: an `app_mention`, or a `message` of the channel type `im`).
    pub addressed_to_the_receiver: bool,
    /// The accounts the delivery itself names as the receiving installation's own bot (old: its `authorizations`
    /// with `is_bot`, of the delivery's own team).
    pub receiving_bots: &'a [String],
}

/// `<@BOT> stop` is a stop ONLY when the account it mentions is the bot that received the message, by the
/// platform's own proof. With no proof it is no stop, and the message goes on as an ordinary one: a mention of
/// anybody else in front of a stop word opts nobody out.
/// Old `stop_reply.rs`, `slack_bot_addressed_stop`.
pub fn mention_is_a_stop(text: &str, proof: Option<&MentionProof>, stop_words: &[String]) -> bool {
    let Some((account, rest)) = after_leading_mention(text) else {
        return false;
    };
    is_stop_word(rest, stop_words) && proof.is_some_and(|proof| proof.addressed_to_the_receiver && proof.receiving_bots.iter().any(|bot| bot == account))
}

/// The whole rule for one message that came in: its own words are a stop word and nothing else; or, for a
/// message that has a subject (a mail), its subject is one after its reply prefixes are cut; or it mentions the
/// bot that received it, PROVED by the platform, and the rest is one. The prefixes are cut off a SUBJECT only: a
/// chat message `Re: STOP` is no stop.
/// Old `stop_reply.rs`, `message_is_stop_reply`.
pub fn message_is_a_stop(text: &str, subject: Option<&str>, proof: Option<&MentionProof>, stop_words: &[String]) -> bool {
    is_stop_word(text, stop_words)
        || subject.is_some_and(|subject| is_stop_word(&without_reply_prefixes(subject), stop_words))
        || mention_is_a_stop(text, proof, stop_words)
}

/// Who a stop opts out: the SENDER of the message, by the address the platform named. In a conversation of
/// several (a group, a room) that is the member who wrote it, NEVER the conversation: an event whose sender is
/// its conversation's own id names no member, and then nobody is opted out. Only a message is a stop.
/// Old `stop_reply.rs`, `stop_reply_sender` and `admit_stop_reply_opt_out`.
pub fn stop_target(event: &EventIn) -> Option<String> {
    let sender = sender_key(&event.from);
    (event.sort == EventSort::Message && !sender.is_empty() && sender != event.thread.trim()).then_some(sender)
}

/// What an exchange writes on its contact.
/// Old `comm/projector.rs`, the three of `PROJECTOR_RULES` this pack keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContactMark {
    /// The contact was last touched now.
    LastTouch,
    /// The contact's stop: written in the commit of the landing, before any wake.
    Stop,
}

/// The mark a send leaves on its contact: the last touch, and ONLY for a send the service confirmed. A send that
/// failed, waits, is held or whose outcome is not known touched nobody.
/// Old `comm/projector.rs`, the rule for `SendSucceeded`.
// WAITS[G87]: a contact's marks are Memory's and no move of the contract writes one yet.
pub fn mark_of_a_send(state: DeliveryState) -> Option<ContactMark> {
    (state == DeliveryState::Delivered).then_some(ContactMark::LastTouch)
}

/// The mark a landed message leaves on its sender: the stop for a stop, else the last touch of a reply.
/// Old `comm/projector.rs`, the rules for `InboundStop` and `InboundReply`.
pub fn mark_of_a_message(is_a_stop: bool) -> ContactMark {
    if is_a_stop { ContactMark::Stop } else { ContactMark::LastTouch }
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
            assert!(message_is_a_stop(text, None, None, &words), "{text:?}");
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
        assert!(message_is_a_stop("see the subject", Some("Re: Fwd: STOP"), None, &words));
        assert!(message_is_a_stop("", Some("re: 配信停止"), None, &words));
        assert!(!message_is_a_stop("", Some("Re:"), None, &words));
        assert!(!message_is_a_stop("", Some("Re: please STOP sending"), None, &words));
        // The old rule the first port widened: the prefixes are cut off a subject only. A chat message that
        // reads `Re: STOP` is no stop; the same words as a mail's subject are; a stop word as the message's own
        // words is one with or without a subject.
        assert!(!message_is_a_stop("Re: STOP", None, None, &words), "a chat message with a reply prefix is no stop");
        assert!(!message_is_a_stop("Re: STOP", Some("our meeting"), None, &words), "nor are a mail's own words with a prefix");
        assert!(message_is_a_stop("STOP", Some("our meeting"), None, &words));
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

    /// Old `slack_bot_addressed_stop`: a stop word after a leading mention opts out only when the platform PROVED
    /// that the account mentioned is the bot that received the message. With no proof, with a proof that names
    /// another account, or for a delivery that was not addressed to the receiver, it is an ordinary message.
    #[test]
    fn a_stop_after_a_mention_counts_only_with_the_platforms_proof_of_the_receiving_bot() {
        let words = old_words();
        let bots = ["BOT1".to_owned()];
        let proved = MentionProof { addressed_to_the_receiver: true, receiving_bots: &bots };
        assert!(mention_is_a_stop("<@BOT1> stop", Some(&proved), &words));
        assert!(message_is_a_stop(" <@BOT1> STOP ", None, Some(&proved), &words));
        assert!(!message_is_a_stop("<@BOT1> stop", None, None, &words), "no proof: the message goes on");
        assert!(!mention_is_a_stop("<@U999> stop", Some(&proved), &words), "a mention of another account");
        assert!(!mention_is_a_stop("<@BOT1> stop", Some(&MentionProof { addressed_to_the_receiver: false, ..proved }), &words));
        assert!(!mention_is_a_stop("<@BOT1> stop", Some(&MentionProof { receiving_bots: &[], ..proved }), &words));
        assert!(!mention_is_a_stop("<@BOT1> please stop", Some(&proved), &words), "the rest is the whole stop word");
    }

    /// Old `stop_reply_sender`: a stop opts out the member who wrote it, never the conversation; a message that
    /// names its conversation as its sender names no member and opts nobody out; only a message is a stop.
    #[test]
    fn a_stop_opts_out_the_member_who_wrote_it_and_never_the_conversation() {
        let event = |from: &str, sort: EventSort| EventIn {
            id: "evt-0001".to_owned(),
            thread: "group-0001".to_owned(),
            from: from.to_owned(),
            sort,
            text: "STOP".to_owned(),
            about: None,
            mark: None,
            taken_back: false,
            at: core_pack_api::rows::scope::Moment(1_000),
            reaction_id: None,
        };
        assert_eq!(stop_target(&event(" member-0001 ", EventSort::Message)), Some("member-0001".to_owned()));
        assert_eq!(stop_target(&event("group-0001", EventSort::Message)), None, "the conversation is never opted out");
        assert_eq!(stop_target(&event(" ", EventSort::Message)), None);
        assert_eq!(stop_target(&event("member-0001", EventSort::Tap)), None);
    }

    /// Old `comm/projector.rs`: the last touch is written for a send the service CONFIRMED and for no other
    /// state; a landed stop is the contact's stop, a landed reply its last touch.
    #[test]
    fn only_a_confirmed_send_touches_its_contact() {
        use DeliveryState::*;
        assert_eq!(mark_of_a_send(Delivered), Some(ContactMark::LastTouch));
        for state in [Sending, Failed, Unknown, Cancelled, Held, Suppressed] {
            assert_eq!(mark_of_a_send(state), None, "{state:?}");
        }
        assert_eq!((mark_of_a_message(true), mark_of_a_message(false)), (ContactMark::Stop, ContactMark::LastTouch));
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

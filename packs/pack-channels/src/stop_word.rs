// PORTED FROM crates/oneiron/src/surface_event/stop_reply.rs @ fc850abbb26
//! Whether a message that came in is a stop word and nothing else. Values in, a verdict out.
//!
//! The words themselves are the Setting `channels.stop.words`; today's list is its default.

/// The reply and forward prefixes a subject may lead with, compared ignoring ASCII case.
pub const REPLY_PREFIXES: [&str; 3] = ["Re:", "Fwd:", "Fw:"];

/// True when `text` is one of `stop_words` and nothing else: NFKC-folded (full-width letters read as ASCII),
/// trimmed, compared ignoring ASCII case.
/// Old `stop_reply.rs`, `is_stop_reply`.
pub fn is_stop_word(text: &str, stop_words: &[String]) -> bool {
    let _ = (text, stop_words);
    todo!("port of old surface_event/stop_reply.rs, is_stop_reply")
}

/// `subject` without the reply and forward prefixes that lead it, NFKC-folded, so `Re: Fwd: STOP` reads as `STOP`.
/// Old `stop_reply.rs`, `email_subject_for_stop`.
pub fn without_reply_prefixes(subject: &str) -> String {
    let _ = subject;
    todo!("port of old surface_event/stop_reply.rs, email_subject_for_stop")
}

/// The rest of a text that leads with a mention of one account (`<@U123> stop`): the account named and the rest.
/// `None` when no mention leads it, or the account is empty or not ASCII letters and digits. Whether the account
/// named is the one that received the message is the platform pack's to prove.
/// Old `stop_reply.rs`, the first half of `slack_bot_addressed_stop`.
pub fn after_leading_mention(text: &str) -> Option<(&str, &str)> {
    let _ = text;
    todo!("port of old surface_event/stop_reply.rs, slack_bot_addressed_stop")
}

/// The whole rule for the words of one message that came in: they are a stop word, or they are one after the reply
/// prefixes of a subject are cut.
/// Old `stop_reply.rs`, `message_is_stop_reply` (the text and the subject rule; the provider's own evidence is the
/// platform pack's).
pub fn message_is_a_stop(text: &str, stop_words: &[String]) -> bool {
    let _ = (text, stop_words);
    todo!("port of old surface_event/stop_reply.rs, message_is_stop_reply")
}

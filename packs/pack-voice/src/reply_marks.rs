// PORTED FROM crates/oneiron-server/src/voice_host/brain.rs @ fc850abbb26
//! How the call's earlier turns read for the next reply (lines 59 to 69,
//! 666 to 677, 1012 to 1021, 1150 to 1160): a cut reply is marked as
//! interrupted where the person cut in; a reply that ended without a stop
//! keeps every word it said, marked unfinished (FIX 7808); the line the
//! call opened with is heard as context, not as the agent's message.

/// How an interrupted reply's entry ends.
pub const INTERRUPTED_MARK: &str = " [interrupted: the person cut in here]";
/// How a reply that ended without a stop ends its entry (FIX 7808).
pub const INCOMPLETE_MARK: &str = " [incomplete: the answer ended before it finished]";
/// How the call's history hears the line the call opened with.
pub const ANNOUNCED: &str = "Said to the person when the call opened:";

/// How the reply's model call ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyEnd {
    /// It stopped on its own: the answer is whole.
    Stopped,
    /// It ended without a stop.
    Incomplete,
    /// It broke or was cancelled: handled elsewhere, no entry here.
    Other,
}

/// The entry of a reply the person cut: what it said, marked; `None` when
/// it said nothing.
#[must_use]
pub fn interrupted_entry(said: &str) -> Option<String> {
    (!said.is_empty()).then(|| format!("{said}{INTERRUPTED_MARK}"))
}

/// The entry of a reply that ended. Only a stop completes an answer (FIX
/// 7808): one that ended without it keeps every word, marked; a broken or
/// cancelled one makes no entry here.
#[must_use]
pub fn ended_entry(said: Option<String>, end: ReplyEnd) -> Option<String> {
    match end {
        ReplyEnd::Stopped => said,
        ReplyEnd::Incomplete => said.filter(|said| !said.is_empty()).map(|said| format!("{said}{INCOMPLETE_MARK}")),
        ReplyEnd::Other => None,
    }
}

/// The context entry for the line the call opened with.
#[must_use]
pub fn announced_entry(line: &str) -> String {
    format!("{ANNOUNCED} \"{line}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_reply_is_marked_where_the_person_cut_in() {
        assert_eq!(interrupted_entry("I was saying").as_deref(), Some("I was saying [interrupted: the person cut in here]"));
        assert_eq!(interrupted_entry(""), None);
    }

    #[test]
    fn fix_7808_only_a_stop_completes_an_answer() {
        assert_eq!(ended_entry(Some("Whole.".into()), ReplyEnd::Stopped).as_deref(), Some("Whole."));
        assert_eq!(
            ended_entry(Some("Half".into()), ReplyEnd::Incomplete).as_deref(),
            Some("Half [incomplete: the answer ended before it finished]")
        );
        assert_eq!(ended_entry(Some(String::new()), ReplyEnd::Incomplete), None);
        assert_eq!(ended_entry(Some("Broken".into()), ReplyEnd::Other), None);
        assert_eq!(announced_entry("Hello."), "Said to the person when the call opened: \"Hello.\"");
    }
}

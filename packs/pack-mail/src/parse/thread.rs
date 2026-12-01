// PORTED FROM crates/oneiron/src/mail_pack/landing.rs @ fc850abbb26
//! The thread a message lands in. The precedence is the old one, exactly: the service's thread id, else the root of
//! its RFC reply chain (the first `References` id, else `In-Reply-To`, else its own `Message-ID`), else the message
//! alone by the service's id for it. Each kind carries its own prefix, so a key of one kind never equals a key of
//! another; an empty id is no id, so two messages that name none never meet on an empty key.

/// The thread key of one message, from the service's thread id, its reply chain and the service's id for it.
pub fn thread_key(provider_thread: Option<&str>, references: &[String], in_reply_to: &[String], message_id: Option<&str>, provider_id: &str) -> String {
    if let Some(thread) = provider_thread.filter(|t| !t.is_empty()) {
        return format!("service:{thread}");
    }
    let root = references.first().or(in_reply_to.first()).map(String::as_str).or(message_id).filter(|id| !id.is_empty());
    match root {
        Some(root) => format!("rfc:{root}"),
        None => format!("message:{provider_id}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn the_service_thread_wins_then_references_then_in_reply_to_then_the_message() {
        let refs = vec!["root@x".to_owned(), "mid@x".to_owned()];
        let irt = vec!["parent@x".to_owned()];
        assert_eq!(thread_key(Some("t1"), &refs, &irt, Some("me@x"), "p1"), "service:t1");
        assert_eq!(thread_key(Some(""), &refs, &irt, Some("me@x"), "p1"), "rfc:root@x");
        assert_eq!(thread_key(None, &[], &irt, Some("me@x"), "p1"), "rfc:parent@x");
        assert_eq!(thread_key(None, &[], &[], Some("me@x"), "p1"), "rfc:me@x");
        assert_eq!(thread_key(None, &[], &[], Some(""), "p1"), "message:p1");
    }

    proptest! {
        /// Two messages with no thread id, no shared reply-chain id and distinct service ids never share a key, whatever
        /// their ids look like (an empty one included); and the key of one message is the same every time.
        #[test]
        fn distinct_messages_never_merge(a in "[a-z:@]{0,6}", b in "[a-z:@]{0,6}", pa in "[a-z0-9:]{1,6}", pb in "[a-z0-9:]{1,6}") {
            prop_assume!(pa != pb && (a != b || a.is_empty()));
            let one = thread_key(None, &[], &[], Some(&a), &pa);
            let two = thread_key(None, &[], &[], Some(&b), &pb);
            prop_assert_ne!(&one, &two);
            prop_assert_eq!(one, thread_key(None, &[], &[], Some(&a), &pa));
        }
    }
}

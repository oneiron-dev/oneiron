// PORTED FROM crates/oneiron-authority/src/channel_address.rs @ fc850abbb26
//! Address to contact: the one spelling of an address (candidate b4 of the repeated-mechanisms
//! audit). The Gate looks an address up in Memory's rows to find who is there; the row was keyed,
//! and the lookup is keyed, by [`AddressKey::of`], so two spellings of one mailbox are one contact
//! and never two. The old engine kept this rule in two places with the same text (the second:
//! `crates/oneiron/src/channel_identity_provider/shared_validate.rs`); it is brought once.

use crate::words;
use core_base::register::Refusal;
use serde::Serialize;

/// The channel whose addresses are mailboxes.
pub const MAIL_CHANNEL: &str = "email";
const MAX_MAILBOX_BYTES: usize = 254;
const MAX_LOCAL_PART_BYTES: usize = 64;
const MAX_DOMAIN_BYTES: usize = 253;

fn not_mail(why: &str) -> Refusal {
    Refusal::new(words::ADDRESS_NOT_MAIL, format!("not a mail address: {why}"))
}

/// The one spelling of a mail address `local@domain`: both halves in ASCII lower case, the
/// trailing root dot dropped. Narrower than RFC 5322 on purpose: an unquoted local part only, an
/// exact host name, no wildcard; what is outside is refused here and is no routing key later.
pub fn mail_address(raw: &str) -> Result<String, Refusal> {
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > MAX_MAILBOX_BYTES {
        return Err(not_mail("it is empty or too long"));
    }
    let Some((local, domain)) = raw.split_once('@') else { return Err(not_mail("it has no @")) };
    let local_ok = !local.is_empty()
        && local.len() <= MAX_LOCAL_PART_BYTES
        && local.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'+'));
    if !local_ok {
        return Err(not_mail("the part before the @ is empty, too long or holds a sign that is not carried"));
    }
    let domain = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    let label_ok = |label: &str| !label.is_empty() && !label.starts_with('-') && !label.ends_with('-') && label.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if domain.is_empty() || domain.len() > MAX_DOMAIN_BYTES || !domain.split('.').all(label_ok) {
        return Err(not_mail("the part after the @ is no exact host name"));
    }
    Ok(format!("{}@{domain}", local.to_ascii_lowercase()))
}

/// The key an address is stored and looked up by: the channel trimmed and in lower case, and the
/// address in the channel's one spelling. Making it twice gives the same key.
// No `Deserialize`: a key is made only by [`AddressKey::of`], so none holds a spelling that rule refuses.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct AddressKey {
    channel: String,
    address: String,
}

impl AddressKey {
    /// A mailbox is spelled by [`mail_address`], and a text that is no mailbox gives no key on the
    /// mail channel: a lookup by it finds nobody. An address of a channel whose grammar is not ours
    /// is carried trimmed and otherwise as it came.
    pub fn of(channel: &str, raw: &str) -> Result<AddressKey, Refusal> {
        let channel = channel.trim().to_ascii_lowercase();
        let address = match channel == MAIL_CHANNEL {
            true => mail_address(raw)?,
            false => raw.trim().to_owned(),
        };
        Ok(AddressKey { channel, address })
    }
    pub fn channel(&self) -> &str {
        &self.channel
    }
    pub fn address(&self) -> &str {
        &self.address
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// b4: two spellings of one mailbox are one key, on every channel name's spelling too.
    #[test]
    fn two_spellings_of_one_mailbox_are_one_address_and_what_is_no_mailbox_is_refused() {
        // Every mailbox here is a role's label at a name reserved for tests, put together from its
        // halves: the local part, and the host from its labels (no text here has the shape of a host).
        let host = |labels: [&str; 2]| labels.join(".");
        let mailbox = |local: &str, labels: [&str; 2]| format!("{local}@{}", host(labels));
        let (typed, spelled) = (["Example", "Test"], ["example", "test"]);
        let (as_typed, as_spelled) = (mailbox("Member", typed), mailbox("member", spelled));
        assert_eq!(mail_address(&format!("  {}. ", mailbox("Member+Tag", typed))).unwrap(), mailbox("member+tag", spelled));
        let key = |channel: &str, raw: &str| AddressKey::of(channel, raw).unwrap();
        assert_eq!(key(" Email ", &format!("{as_typed}.")), key("email", &as_spelled));
        let at = |before: &str, after: &str| format!("{before}{after}{}", host(spelled));
        let bad_hosts = ["a@*.", "a@-bad.", "a@two..dots."].map(|start| format!("{start}{}", spelled[1]));
        let bad = ["".to_string(), at("no-at", "."), at("a@b", "@"), at("", "@"), at("a b", "@"), at("*", "@"), "a@".to_string(), format!("a@.{}", spelled[1])];
        for bad in bad.iter().chain(&bad_hosts) {
            assert_eq!(mail_address(bad).unwrap_err().word, words::ADDRESS_NOT_MAIL, "{bad:?}");
        }
        assert!(mail_address(&mailbox(&"a".repeat(65), spelled)).is_err(), "a local part over 64 bytes");
        // The key is refused where the spelling is: no key of the mail channel holds a text that is no mailbox.
        assert_eq!(AddressKey::of("Email", "no mailbox").unwrap_err().word, words::ADDRESS_NOT_MAIL);
        // Making the key again from its own spelling changes nothing.
        let again = key("EMAIL", &as_typed);
        assert_eq!(key(again.channel(), again.address()), again);
        // Another channel's grammar is not ours: trimmed, and otherwise as it came.
        assert_eq!(key("Chat", " an id as the chat gives it ").address(), "an id as the chat gives it");
        assert_ne!(key("chat", &as_typed), key("email", &as_typed));
    }
}

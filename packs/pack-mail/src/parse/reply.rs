// PORTED FROM crates/oneiron/src/mail_pack/reply_recipients.rs @ fc850abbb26
//! Who a drafted reply goes to: the answered message's `Reply-To`, else its sender, in To; with reply-all, the
//! message's own To and Cc lists in their roles; then the drafter's own Cc. None of the account's own addresses
//! receives its reply. Every address is in the one normal form and named once, To before Cc, in the order the headers
//! name them, the first To winning over a later Cc. A reply that names no To recipient, a malformed address, a named
//! group's members or more recipients than the ceiling handed in is refused, never cut. A list's address is one
//! recipient: no group is expanded. It names addresses; it resolves no contact.

use std::collections::HashSet;

use core_pack_api::{Recipient, RecipientRole};

use super::address::{addr_spec, address_list, address_places, normal_address, AddressPlace};
use super::mime::AddressHeaders;

/// The default of the old Setting `mail_calendar.reply.max_recipients`: the ceiling a reply is held to when the
/// caller hands none in.
pub const MAX_RECIPIENTS_DEFAULT: usize = 50;

/// Why a reply's recipients are refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplyRefusal {
    /// The answered header (`From`, `Reply-To`, `To`, `Cc`) names a group with members: they are not read out of it.
    GroupNamed(&'static str),
    /// A mailbox that reads as no address, or as two.
    NotAnAddress(String),
    /// No To recipient is left but the account's own addresses.
    NoTo,
    /// More recipients than the ceiling, To and Cc together.
    OverCeiling(usize),
    /// A reply to all of a message whose To and Cc lists were never kept: the mailbox is synced again first.
    ListsNotRetained,
}

/// Whether the header whose entries are `entries` (split at its top-level commas) names a group with members: a `:`
/// outside a quoted string, comment, angle address and domain literal opens a group, its `;` closes it, and anything
/// but blanks, commas and comments between them is a member. An empty group (`undisclosed-recipients:;`) names none.
fn names_group_members(entries: &[String]) -> bool {
    let header = entries.join(",");
    let mut group: Option<bool> = None;
    for (_, character, place) in address_places(&header).0 {
        let member = match place {
            AddressPlace::Comment => false,
            AddressPlace::Quoted | AddressPlace::Angle | AddressPlace::Literal => true,
            AddressPlace::Top => match character {
                '"' | '<' | '>' | '[' | ']' => true,
                '(' | ')' | ',' => false,
                ':' if group.is_some() => true,
                ':' => {
                    group = Some(false);
                    false
                }
                ';' => {
                    if group.take() == Some(true) {
                        return true;
                    }
                    false
                }
                other => !other.is_whitespace(),
            },
        };
        if member && let Some(named) = group.as_mut() {
            *named = true;
        }
    }
    false
}

/// Whether `part` is a group that names no mailbox (`undisclosed-recipients:;`).
fn empty_group(part: &str) -> bool {
    !part.contains('@') && part.strip_suffix(';').is_some_and(|name| name.trim_end().ends_with(':'))
}

/// The recipients of a reply to the message whose address headers are `answered`, from the account whose own
/// addresses (in the normal form) are `own`: its Reply-To, else its sender, in To; with `reply_all`, its To in To and
/// its Cc in Cc; then `cc` (the drafter's, each one bare address), in Cc. Refused, never cut, past `max_recipients`:
/// the refusal comes as soon as the list passes the ceiling, before any more of the headers is read.
pub fn reply_recipients_checked(answered: &AddressHeaders, own: &[String], reply_all: bool, cc: &[String], max_recipients: usize) -> Result<Vec<Recipient>, ReplyRefusal> {
    let own: HashSet<&str> = own.iter().map(String::as_str).collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut named: Vec<Recipient> = Vec::new();
    let mut name = |role: RecipientRole, address: Option<String>, text: &str| -> Result<(), ReplyRefusal> {
        let address = address.ok_or_else(|| ReplyRefusal::NotAnAddress(text.to_owned()))?;
        if own.contains(address.as_str()) || !seen.insert(address.clone()) {
            return Ok(());
        }
        named.push(Recipient { role, address });
        // To is named before Cc: a list that starts with a Cc has no To at all, and that refusal comes first.
        match named.len() > max_recipients {
            true if named[0].role == RecipientRole::To => Err(ReplyRefusal::OverCeiling(max_recipients)),
            true => Err(ReplyRefusal::NoTo),
            false => Ok(()),
        }
    };
    let first = if answered.reply_to.is_empty() { ("From", &answered.from) } else { ("Reply-To", &answered.reply_to) };
    let reply_all_lists = [("To", RecipientRole::To, &answered.to), ("Cc", RecipientRole::Cc, &answered.cc)];
    let lists = std::iter::once((first.0, RecipientRole::To, first.1)).chain(reply_all_lists.into_iter().filter(|_| reply_all));
    for (header, role, entries) in lists {
        if names_group_members(entries) {
            return Err(ReplyRefusal::GroupNamed(header));
        }
        for part in entries.iter().flat_map(|entry| address_list(entry)).filter(|part| !empty_group(part)) {
            name(role, normal_address(&part), &part)?;
        }
    }
    for address in cc {
        name(RecipientRole::Cc, addr_spec(address), address)?;
    }
    if named.first().is_none_or(|first| first.role != RecipientRole::To) {
        return Err(ReplyRefusal::NoTo);
    }
    Ok(named)
}

/// [`reply_recipients_checked`] for a message whose To and Cc lists may never have been kept (`lists_kept` false: it
/// landed before they were retained). A reply to all of it is refused, never sent to the sender alone as if the
/// lists were empty.
pub fn reply_recipients_retained(answered: &AddressHeaders, lists_kept: bool, own: &[String], reply_all: bool, cc: &[String], max_recipients: usize) -> Result<Vec<Recipient>, ReplyRefusal> {
    if reply_all && !lists_kept {
        return Err(ReplyRefusal::ListsNotRetained);
    }
    reply_recipients_checked(answered, own, reply_all, cc, max_recipients)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn headers(from: &[&str], reply_to: &[&str], to: &[&str], cc: &[&str]) -> AddressHeaders {
        let own = |list: &[&str]| list.iter().map(|s| s.to_string()).collect();
        AddressHeaders { from: own(from), reply_to: own(reply_to), to: own(to), cc: own(cc) }
    }

    #[test]
    fn reply_to_wins_over_the_sender_and_roles_are_kept() {
        let h = headers(&["Alice <alice@example.org>"], &["List <list@example.org>"], &["me@example.org", "bob@example.org"], &["carol@example.org"]);
        let own = vec!["me@example.org".to_owned()];
        let got = reply_recipients_checked(&h, &own, true, &[], 50).unwrap();
        let roles: Vec<_> = got.iter().map(|r| (r.role, r.address.as_str())).collect();
        assert_eq!(roles, vec![(RecipientRole::To, "list@example.org"), (RecipientRole::To, "bob@example.org"), (RecipientRole::Cc, "carol@example.org")]);
    }

    #[test]
    fn a_group_with_members_is_refused_and_an_empty_group_names_none() {
        let h = headers(&["Friends: alice@example.org, bob@example.org;"], &[], &[], &[]);
        assert_eq!(reply_recipients_checked(&h, &[], false, &[], 50), Err(ReplyRefusal::GroupNamed("From")));
        let h = headers(&["alice@example.org"], &[], &["undisclosed-recipients:;"], &[]);
        assert_eq!(reply_recipients_checked(&h, &[], true, &[], 50).unwrap().len(), 1);
    }

    #[test]
    fn a_reply_only_to_oneself_is_refused() {
        let h = headers(&["Me <ME@example.org>"], &[], &[], &[]);
        assert_eq!(reply_recipients_checked(&h, &["me@example.org".to_owned()], false, &[], 50), Err(ReplyRefusal::NoTo));
    }

    /// A reply to all of a message whose lists were never kept is refused; a reply to its sender is not.
    #[test]
    fn a_reply_to_all_is_refused_when_the_lists_were_never_kept() {
        let h = headers(&["alice@example.org"], &[], &[], &[]);
        assert_eq!(reply_recipients_retained(&h, false, &[], true, &[], 50), Err(ReplyRefusal::ListsNotRetained));
        assert_eq!(reply_recipients_retained(&h, false, &[], false, &[], 50).unwrap().len(), 1);
        assert_eq!(reply_recipients_retained(&h, true, &[], true, &[], 50).unwrap().len(), 1);
    }

    /// The ceiling is checked before the work: the refusal comes at the first address past it, so what follows (here
    /// a mailbox that is no address, then 100,000 more) is never read.
    #[test]
    fn the_ceiling_refuses_before_the_rest_is_read() {
        let mut to: Vec<String> = (0..51).map(|n| format!("p{n}@example.org")).collect();
        to.push("no address at all".to_owned());
        to.extend((0..100_000).map(|n| format!("q{n}@example.org")));
        let h = AddressHeaders { from: vec!["a@example.org".into()], to, ..AddressHeaders::default() };
        assert_eq!(reply_recipients_checked(&h, &[], true, &[], 50), Err(ReplyRefusal::OverCeiling(50)));
    }

    /// The drafter's Cc is one bare address each: a display name, a comment or a list in its place is refused.
    #[test]
    fn a_drafted_cc_is_one_bare_address() {
        let h = headers(&["alice@example.org"], &[], &[], &[]);
        assert_eq!(reply_recipients_checked(&h, &[], false, &["Bob@Example.org".to_owned()], 50).unwrap()[1].address, "bob@example.org");
        let listed = "bob@example.org,carol@example.org".to_owned();
        assert_eq!(reply_recipients_checked(&h, &[], false, &[listed.clone()], 50), Err(ReplyRefusal::NotAnAddress(listed)));
    }

    proptest! {
        /// Over the ceiling the reply is refused, never cut; at or under it every address is named once.
        #[test]
        fn over_the_ceiling_is_refused_never_cut(count in 1usize..30, max in 1usize..30) {
            let to: Vec<String> = (0..count).map(|n| format!("p{n}@example.org")).collect();
            let h = AddressHeaders { from: vec!["a@example.org".into()], to: to.clone(), ..AddressHeaders::default() };
            let got = reply_recipients_checked(&h, &[], true, &to, max);
            if count + 1 > max {
                prop_assert_eq!(got, Err(ReplyRefusal::OverCeiling(max)));
            } else {
                prop_assert_eq!(got.unwrap().len(), count + 1);
            }
        }

        /// The account's own address, in any spelling, never receives its reply.
        #[test]
        fn the_accounts_own_address_is_left_out(upper in proptest::bool::ANY, name in "[A-Za-z ]{0,10}") {
            let me = if upper { "ME@Example.ORG" } else { "me@example.org" };
            let h = headers(&["alice@example.org"], &[], &[&format!("{name} <{me}>")], &[me]);
            let got = reply_recipients_checked(&h, &["me@example.org".to_owned()], true, &[], 50).unwrap();
            prop_assert!(got.iter().all(|r| r.address != "me@example.org"));
        }
    }
}

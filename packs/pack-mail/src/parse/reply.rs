// PORTED FROM crates/oneiron/src/mail_pack/reply_recipients.rs @ fc850abbb26
//! Who a drafted reply goes to: the answered message's `Reply-To`, else its sender, in To; with reply-all, the
//! message's own To and Cc lists in their roles; then the drafter's own Cc. None of the account's own addresses
//! receives its reply. Every address is in the one normal form and named once, To before Cc, in the order the headers
//! name them, the first To winning over a later Cc. A reply that names no To recipient, a malformed address, a named
//! group's members or more recipients than the ceiling handed in is refused, never cut. A list's address is one
//! recipient: no group is expanded. It names addresses; it resolves no contact.

use core_pack_api::{Recipient, RecipientRole};

use super::address::{address_list, address_places, normal_address, AddressPlace};
use super::mime::AddressHeaders;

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

/// The bare address of one mailbox (`Name <a@b>` or `a@b`, either with comments): the one angle address outside its
/// quoted strings and comments, else the mailbox with its comments left out. `None`: two angle addresses, or one left
/// open.
fn mailbox_address(part: &str) -> Option<String> {
    let (places, open) = address_places(part);
    if open {
        return None;
    }
    let angles = places.iter().filter(|(_, c, place)| *c == '<' && *place == AddressPlace::Top).count();
    let keep = |c: char, place: AddressPlace| match (angles, place) {
        (0, AddressPlace::Comment) => false,
        (0, AddressPlace::Top) => !matches!(c, '(' | ')'),
        (0, _) => true,
        (_, place) => place == AddressPlace::Angle,
    };
    (angles <= 1).then(|| places.iter().filter(|(_, c, place)| keep(*c, *place)).map(|(_, c, _)| *c).collect::<String>().trim().to_owned())
}

/// Whether `part` is a group that names no mailbox (`undisclosed-recipients:;`).
fn empty_group(part: &str) -> bool {
    !part.contains('@') && part.strip_suffix(';').is_some_and(|name| name.trim_end().ends_with(':'))
}

/// The recipients of a reply to the message whose address headers are `answered`, from the account whose own
/// addresses (in the normal form) are `own`: its Reply-To, else its sender, in To; with `reply_all`, its To in To and
/// its Cc in Cc; then `cc`, in Cc. Refused, never cut, past `max_recipients`.
pub fn reply_recipients_checked(answered: &AddressHeaders, own: &[String], reply_all: bool, cc: &[String], max_recipients: usize) -> Result<Vec<Recipient>, ReplyRefusal> {
    let mut named: Vec<Recipient> = Vec::new();
    let mut name = |role: RecipientRole, text: &str| -> Result<(), ReplyRefusal> {
        let address = normal_address(text).ok_or_else(|| ReplyRefusal::NotAnAddress(text.to_owned()))?;
        if !own.contains(&address) && !named.iter().any(|r| r.address == address) {
            named.push(Recipient { role, address });
        }
        Ok(())
    };
    let first = if answered.reply_to.is_empty() { ("From", &answered.from) } else { ("Reply-To", &answered.reply_to) };
    let reply_all_lists = [("To", RecipientRole::To, &answered.to), ("Cc", RecipientRole::Cc, &answered.cc)];
    let lists = std::iter::once((first.0, RecipientRole::To, first.1)).chain(reply_all_lists.into_iter().filter(|_| reply_all));
    for (header, role, entries) in lists {
        if names_group_members(entries) {
            return Err(ReplyRefusal::GroupNamed(header));
        }
        for part in entries.iter().flat_map(|entry| address_list(entry)).filter(|part| !empty_group(part)) {
            let address = mailbox_address(&part).ok_or_else(|| ReplyRefusal::NotAnAddress(part.clone()))?;
            name(role, &address)?;
        }
    }
    for address in cc {
        name(RecipientRole::Cc, address.trim())?;
    }
    if named.first().is_none_or(|first| first.role != RecipientRole::To) {
        return Err(ReplyRefusal::NoTo);
    }
    if named.len() > max_recipients {
        return Err(ReplyRefusal::OverCeiling(max_recipients));
    }
    Ok(named)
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

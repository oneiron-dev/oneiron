// PORTED FROM crates/oneiron/src/mail_pack/gmail.rs @ fc850abbb26
//! RFC 5322 address headers: where each character of a value stands, the mailboxes of an address list, a display
//! name written so it never reads as a boundary, and the ONE form of an e-mail address the pack writes and compares
//! (mechanism b4 of the old engine's repeated mechanisms: four rules in two crates become this one).

/// Where one character of an RFC 5322 address header value stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressPlace {
    /// Outside every quoted string, comment, angle address and domain literal. The delimiters that open and close
    /// one stand here too.
    Top,
    /// Inside a quoted string (`"Name, Jr."`).
    Quoted,
    /// Inside a comment (`(work)`), nested ones included.
    Comment,
    /// Inside an angle address (`<a@b>`), a quoted local part included.
    Angle,
    /// Inside a domain literal (`[192.0.2.1]`).
    Literal,
}

/// Each character of `value` with its byte offset and its [`AddressPlace`]; and whether a quoted string, comment,
/// angle address or domain literal is still open at its end. A `\` escape inside a quoted string, comment or domain
/// literal takes the next character with it, so an escaped delimiter closes nothing.
pub fn address_places(value: &str) -> (Vec<(usize, char, AddressPlace)>, bool) {
    let mut places = Vec::with_capacity(value.len());
    let (mut comment, mut quoted, mut angled, mut literal, mut escaped) = (0_usize, false, false, false, false);
    for (at, character) in value.char_indices() {
        let place = if comment > 0 {
            if escaped {
                escaped = false;
            } else {
                match character {
                    '\\' => escaped = true,
                    '(' => comment += 1,
                    ')' => comment -= 1,
                    _ => {}
                }
            }
            if comment > 0 || character != ')' { AddressPlace::Comment } else { AddressPlace::Top }
        } else if angled {
            if escaped {
                escaped = false;
            } else if quoted {
                match character {
                    '\\' => escaped = true,
                    '"' => quoted = false,
                    _ => {}
                }
            } else {
                match character {
                    '"' => quoted = true,
                    '>' => angled = false,
                    _ => {}
                }
            }
            if angled { AddressPlace::Angle } else { AddressPlace::Top }
        } else if quoted || literal {
            let (inside, close) = if quoted { (AddressPlace::Quoted, '"') } else { (AddressPlace::Literal, ']') };
            if escaped {
                escaped = false;
                inside
            } else if character == '\\' {
                escaped = true;
                inside
            } else if character == close {
                (quoted, literal) = (false, false);
                AddressPlace::Top
            } else {
                inside
            }
        } else {
            match character {
                '(' => comment = 1,
                '"' => quoted = true,
                '<' => angled = true,
                '[' => literal = true,
                _ => {}
            }
            AddressPlace::Top
        };
        places.push((at, character, place));
    }
    (places, comment > 0 || quoted || angled || literal)
}

/// The mailboxes of an address-list value, split at its top-level commas: a comma inside a quoted string, a comment,
/// an angle address or a domain literal never splits a mailbox. Empty pieces are dropped.
pub fn address_list(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut push = |text: &str| {
        if !text.trim().is_empty() {
            out.push(text.trim().to_owned());
        }
    };
    for (at, character, place) in address_places(value).0 {
        if character == ',' && place == AddressPlace::Top {
            push(&value[start..at]);
            start = at + 1;
        }
    }
    push(&value[start..]);
    out
}

/// `name` as an RFC 5322 display name: as it is when it is plain words (atom characters and spaces), else a quoted
/// string with each `\` and `"` escaped and each control character written as a space, so a comma, colon or angle
/// bracket in it never reads as a list, group or address boundary.
pub fn display_name(name: &str) -> String {
    if name.chars().all(|c| c.is_alphanumeric() || c == ' ' || "!#$%&'*+-/=?^_`{|}~".contains(c)) {
        return name.to_owned();
    }
    let mut quoted = String::with_capacity(name.len() + 2);
    quoted.push('"');
    for character in name.chars() {
        match character {
            '\\' | '"' => {
                quoted.push('\\');
                quoted.push(character);
            }
            control if control.is_control() => quoted.push(' '),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

/// The bare address of one mailbox (`Name <a@b>` or `a@b`, either with comments): the one angle address outside its
/// quoted strings and comments, else the mailbox with its comments left out. A `<` in a comment or in a quoted
/// display name is never read as the address. `None`: two angle addresses, or a quoted string, comment, angle
/// address or domain literal left open.
pub fn mailbox_address(mailbox: &str) -> Option<String> {
    let (places, open) = address_places(mailbox);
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

/// ONE valid addr-spec, by the rules of the old validator (old
/// `crates/oneiron/src/channel_identity_provider/shared_validate.rs`, `split_email_address` and `normalize_domain`),
/// in the one form the pack writes and compares. At most 254 bytes. The local part: 1 to 64 bytes of ASCII letters,
/// digits, `-`, `.`, `_` and `+` (so no wildcard, quote, comment, group or list reads as an address). The domain: a
/// final dot dropped, at most 253 bytes, labels of ASCII letters, digits and `-` that neither start nor end with
/// `-`; one label is a domain. Both sides are written in ASCII lower case, as the old validator wrote them: two
/// spellings that differ only in case are one mailbox to the pack. `None`: the text is no such address.
pub fn addr_spec(text: &str) -> Option<String> {
    let address = text.trim();
    let (local, domain) = address.split_once('@')?;
    let domain = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    let label = |label: &str| !label.is_empty() && !label.starts_with('-') && !label.ends_with('-') && label.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    let ok = address.len() <= 254
        && (1..=64).contains(&local.len())
        && local.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'+'))
        && domain.len() <= 253
        && domain.split('.').all(label);
    ok.then(|| format!("{}@{domain}", local.to_ascii_lowercase()))
}

/// THE form of an e-mail address the pack writes and compares, read from one mailbox as mail names it: its bare
/// address ([`mailbox_address`]: the angle address, or the text without its comments) as [`addr_spec`] writes it.
/// `None`: the text names no address, or more than one.
pub fn normal_address(text: &str) -> Option<String> {
    addr_spec(&mailbox_address(text)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_comma_inside_a_quoted_name_a_comment_or_an_angle_never_splits_a_mailbox() {
        let list = address_list(r#""Doe, Jane" <jane@example.org>, (work, home) bob@example.org, <"a,b"@example.org>"#);
        assert_eq!(list.len(), 3, "{list:?}");
        assert_eq!(normal_address(&list[0]).as_deref(), Some("jane@example.org"));
    }

    #[test]
    fn two_spellings_of_one_address_are_one_address() {
        assert_eq!(normal_address("  Jane <Jane@Example.ORG> ").as_deref(), Some("jane@example.org"));
        assert_eq!(normal_address("jane@example.org").as_deref(), Some("jane@example.org"));
        assert_eq!(normal_address("alice@example.org (note)").as_deref(), Some("alice@example.org"));
        assert_eq!(normal_address(r#""x <evil@example.org>" <real@example.org>"#).as_deref(), Some("real@example.org"));
        assert_eq!(normal_address("not an address"), None);
    }

    /// The old validator's rules: the local part's length and characters, the domain's labels, one label or a final
    /// dot allowed; and nothing but one bare address is an addr-spec.
    #[test]
    fn an_addr_spec_keeps_the_old_validators_rules() {
        assert_eq!(addr_spec(&format!("{}@example.org", "a".repeat(64))).map(|a| a.len()), Some(76));
        assert_eq!(addr_spec(&format!("{}@example.org", "a".repeat(65))), None);
        for refused in ["a*b@example.org", "\"a b\"@example.org", "a(b)@example.org", "a@-bad.example.org", "a@bad-.example.org", "a@exa_mple.org", "a@example..org", "a@.example.org", "@example.org", "a@", "a@b@example.org", "Jane <jane@example.org>", "jane@example.org (note)", "a@example.org,b@example.org", "Friends:a@example.org;"] {
            assert_eq!(addr_spec(refused), None, "{refused}");
        }
        assert_eq!(addr_spec("a@localhost").as_deref(), Some("a@localhost"));
        assert_eq!(addr_spec(" Jane.Doe+tag@Example.ORG. ").as_deref(), Some("jane.doe+tag@example.org"));
    }

    proptest! {
        /// A display name of any characters, written by `display_name`, reads back as exactly one mailbox whose address
        /// is the one written after it: no comma, colon or bracket in a name splits a list or names another address.
        #[test]
        fn any_display_name_stays_one_mailbox(name in "\\PC{0,40}") {
            let written = format!("{} <real@example.org>, other@example.org", display_name(&name));
            let list = address_list(&written);
            prop_assert_eq!(list.len(), 2, "{:?}", list);
            let first = normal_address(&list[0]);
            prop_assert_eq!(first.as_deref(), Some("real@example.org"));
        }

        /// The normal form is a fixed point: normalising it again gives it back.
        #[test]
        fn the_normal_form_is_its_own_normal_form(local in "[A-Za-z0-9._+-]{1,20}", domain in "[A-Za-z0-9]([A-Za-z0-9-]{0,10}[A-Za-z0-9])?\\.example\\.org") {
            let written = format!(" {local}@{domain} ");
            let once = normal_address(&written).unwrap();
            prop_assert_eq!(normal_address(&once), Some(once.clone()));
        }
    }
}

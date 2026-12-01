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

/// The one angle address of a mailbox: the `<...>` outside quoted strings and comments, without its brackets.
/// `None`: the mailbox has none, more than one, or one left open.
pub fn angle_address(mailbox: &str) -> Option<&str> {
    let (places, unclosed) = address_places(mailbox);
    let mut opens = places.iter().filter(|(_, c, place)| *c == '<' && *place == AddressPlace::Top);
    let (Some(&(open, _, _)), None, false) = (opens.next(), opens.next(), unclosed) else {
        return None;
    };
    let close = places.iter().find(|(at, c, place)| *at > open && *c == '>' && *place == AddressPlace::Top)?.0;
    Some(&mailbox[open + 1..close])
}

/// THE form of an e-mail address the pack writes and compares: the angle address of a `Name <address>` mailbox (or
/// the text itself), trimmed, lower case (ASCII), one `@` with something on each side and a dot inside the domain, no
/// space, control character, angle bracket or comma, at most 254 bytes. `None`: the text is no address.
pub fn normal_address(text: &str) -> Option<String> {
    let a = angle_address(text).unwrap_or(text).trim().to_ascii_lowercase();
    let (local, domain) = a.split_once('@')?;
    let ok = !local.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && a.len() <= 254
        && !a.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | ','));
    ok.then_some(a)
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
        assert_eq!(normal_address("  Jane <Jane@Example.ORG> "), normal_address("jane@example.org"));
        assert_eq!(normal_address(r#""x <evil@example.org>" <real@example.org>"#).as_deref(), Some("real@example.org"));
        assert_eq!(normal_address("not an address"), None);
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
        fn the_normal_form_is_its_own_normal_form(local in "[A-Za-z0-9._+-]{1,20}", domain in "[A-Za-z0-9-]{1,12}\\.[A-Za-z]{2,6}") {
            let written = format!(" {local}@{domain} ");
            let once = normal_address(&written).unwrap();
            prop_assert_eq!(normal_address(&once), Some(once.clone()));
        }
    }
}

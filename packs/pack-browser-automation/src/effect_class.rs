// PORTED FROM crates/oneiron-browser/src/session.rs:132-158,318-341; src/session/press.rs:138-166; src/programs.rs:109-128 @ fc850abbb26
//! The class of an effect, read from the page: the words of a control's name give its class, and a send on a page of
//! payment is a payment. Values in, values out; the Gate applies the mode of the verb's class (#8908).

/// The effect classes a control can fall in. A press verb answers one of them.
pub const EFFECT_SEND: &str = "browser.send";
pub const EFFECT_PAY: &str = "browser.pay";
pub const EFFECT_ACCOUNT: &str = "browser.account";
pub const EFFECT_PUBLISH: &str = "browser.publish";
pub const EFFECT_DESTRUCTIVE: &str = "browser.destructive";
pub const EFFECT_CLASSES: &[&str] = &[EFFECT_SEND, EFFECT_PAY, EFFECT_ACCOUNT, EFFECT_PUBLISH, EFFECT_DESTRUCTIVE];

/// The class a click's receipt names when its target names none: a point on no row, or a row with no name. No Grant
/// names it.
pub const EFFECT_UNKNOWN: &str = "browser.unknown";

use crate::page_origin::{AddressTooLong, parse_address};

/// The longest control name this module reads, in bytes. A name comes from the page; the outline clips it to 200
/// characters before it reaches here, so the ceiling only stops a caller that skipped the outline.
pub const CONTROL_NAME_BYTES_CEILING: usize = 64 * 1024;

/// A name or an address past its ceiling: it is not read, and no class is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlTextTooLong {
    Name { bytes: usize, ceiling: usize },
    Address(AddressTooLong),
}

impl From<AddressTooLong> for ControlTextTooLong {
    fn from(too_long: AddressTooLong) -> Self {
        Self::Address(too_long)
    }
}

/// Words in a control's name that mark its effect class, in the order they are tried: the first phrase found wins,
/// so a payment word outranks a send word in the same name ("Confirm and pay" is a payment).
const EFFECT_PHRASES: &[(&str, &[&str])] = &[
    (EFFECT_PAY, &["pay"]),
    (EFFECT_PAY, &["buy"]),
    (EFFECT_PAY, &["purchase"]),
    (EFFECT_PAY, &["order"]),
    (EFFECT_PAY, &["checkout"]),
    (EFFECT_PAY, &["donate"]),
    (EFFECT_PAY, &["subscribe"]),
    (EFFECT_PAY, &["transfer"]),
    (EFFECT_ACCOUNT, &["sign", "in"]),
    (EFFECT_ACCOUNT, &["log", "in"]),
    (EFFECT_ACCOUNT, &["login"]),
    (EFFECT_ACCOUNT, &["sign", "up"]),
    (EFFECT_ACCOUNT, &["register"]),
    (EFFECT_PUBLISH, &["publish"]),
    (EFFECT_PUBLISH, &["post"]),
    (EFFECT_DESTRUCTIVE, &["delete"]),
    (EFFECT_DESTRUCTIVE, &["remove"]),
    (EFFECT_SEND, &["send"]),
    (EFFECT_SEND, &["submit"]),
    (EFFECT_SEND, &["invite"]),
    (EFFECT_SEND, &["connect"]),
    (EFFECT_SEND, &["accept"]),
    (EFFECT_SEND, &["confirm"]),
    (EFFECT_SEND, &["book"]),
    (EFFECT_SEND, &["reserve"]),
];

/// Words of an address's path that mark a payment step, matched as whole words. The old code kept this list beside
/// the payment words of [`EFFECT_PHRASES`]; the brief makes them one place, so the path words are listed here only.
const PAYMENT_PAGE_WORDS: &[&str] = &["checkout", "payment", "pay", "billing", "purchase"];

fn within_ceiling(name: &str) -> Result<&str, ControlTextTooLong> {
    if name.len() > CONTROL_NAME_BYTES_CEILING {
        return Err(ControlTextTooLong::Name { bytes: name.len(), ceiling: CONTROL_NAME_BYTES_CEILING });
    }
    Ok(name)
}

/// The effect class a control's name marks, when it marks one: the name is split into words at every character that
/// is no letter or digit, lowered, and the first phrase of [`EFFECT_PHRASES`] found as consecutive words gives the
/// class. "Pay" marks a payment; "Paypal" and "repay" do not.
pub fn effect_class(name: &str) -> Result<Option<&'static str>, ControlTextTooLong> {
    let words: Vec<String> = within_ceiling(name)?
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    Ok(EFFECT_PHRASES.iter().find_map(|(class, phrase)| {
        words
            .windows(phrase.len())
            .any(|w| w.iter().zip(*phrase).all(|(a, b)| a == b))
            .then_some(*class)
    }))
}

/// Whether the page at `address` is a payment step: a whole word of its path, split at every character that is no
/// letter or digit, is one of [`PAYMENT_PAGE_WORDS`]. `/pay/confirm` and `/checkout-step` are; `/paypal-docs` and
/// `/repayment-faq` are not. An address that does not parse is no payment step.
pub fn is_payment_page(address: &str) -> Result<bool, AddressTooLong> {
    let Some(url) = parse_address(address)? else {
        return Ok(false);
    };
    Ok(url
        .path()
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| PAYMENT_PAGE_WORDS.iter().any(|pay| word.eq_ignore_ascii_case(pay))))
}

/// The class a control named `name` marks on the page at `address` (FIX 8009): a send on a payment step is a
/// payment, which only a person's press runs; any other class as its name marks it.
pub fn effect_class_on(name: &str, address: Option<&str>) -> Result<Option<&'static str>, ControlTextTooLong> {
    let Some(class) = effect_class(name)? else {
        return Ok(None);
    };
    let paying = class == EFFECT_SEND && address.map(is_payment_page).transpose()?.unwrap_or(false);
    Ok(Some(if paying { EFFECT_PAY } else { class }))
}

/// The class a click's receipt names: its target's, or [`EFFECT_UNKNOWN`] for a target with no row
/// (`target_name: None`) or a row whose name is blank.
#[must_use]
pub fn receipt_class(class: Option<&'static str>, target_name: Option<&str>) -> Option<&'static str> {
    class.or_else(|| target_name.is_none_or(|name| name.trim().is_empty()).then_some(EFFECT_UNKNOWN))
}

/// Whether a class is pressed only by a person whatever a Grant's mode says: a payment.
#[must_use]
pub fn is_person_only_class(class: &str) -> bool {
    class == EFFECT_PAY
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class(name: &str) -> Option<&'static str> {
        effect_class(name).expect("within the ceiling")
    }

    #[test]
    fn a_control_name_gives_its_class_by_whole_words() {
        assert_eq!(class("Pay now"), Some(EFFECT_PAY));
        assert_eq!(class("Sign in"), Some(EFFECT_ACCOUNT));
        assert_eq!(class("sign-up"), Some(EFFECT_ACCOUNT));
        assert_eq!(class("Publish post"), Some(EFFECT_PUBLISH));
        assert_eq!(class("Delete row"), Some(EFFECT_DESTRUCTIVE));
        assert_eq!(class("SEND"), Some(EFFECT_SEND));
        assert_eq!(class("Paypal docs"), None);
        assert_eq!(class("Repay info"), None);
        assert_eq!(class("Signin"), None);
        assert_eq!(class("Next"), None);
    }

    #[test]
    fn a_payment_word_outranks_a_send_word_in_one_name() {
        assert_eq!(class("Confirm and pay"), Some(EFFECT_PAY));
        assert_eq!(class("Submit order"), Some(EFFECT_PAY));
    }

    #[test]
    fn a_payment_page_is_read_from_whole_words_of_the_path() {
        let page = |a: &str| is_payment_page(a).expect("within the ceiling");
        assert!(page("https://shop.example.com/pay/confirm"));
        assert!(page("https://shop.example.com/checkout-step"));
        assert!(page("https://shop.example.com/Billing"));
        assert!(!page("https://shop.example.com/paypal-docs"));
        assert!(!page("https://shop.example.com/repayment-faq"));
        assert!(!page("https://shop.example.com/a?step=pay"));
        assert!(!page("not an address"));
    }

    #[test]
    fn fix_8009_a_send_on_a_payment_page_is_a_payment() {
        let on = |n: &str, a: Option<&str>| effect_class_on(n, a).expect("within the ceiling");
        assert_eq!(on("Confirm", Some("https://shop.example.com/checkout")), Some(EFFECT_PAY));
        assert_eq!(on("Confirm", Some("https://shop.example.com/cart")), Some(EFFECT_SEND));
        assert_eq!(on("Confirm", None), Some(EFFECT_SEND));
        assert_eq!(on("Delete", Some("https://shop.example.com/checkout")), Some(EFFECT_DESTRUCTIVE));
        assert_eq!(on("Next", Some("https://shop.example.com/checkout")), None);
        assert!(is_person_only_class(EFFECT_PAY));
        assert!(!is_person_only_class(EFFECT_SEND));
    }

    #[test]
    fn a_target_with_no_row_or_a_blank_name_is_unknown() {
        assert_eq!(receipt_class(None, None), Some(EFFECT_UNKNOWN));
        assert_eq!(receipt_class(None, Some("  ")), Some(EFFECT_UNKNOWN));
        assert_eq!(receipt_class(None, Some("Next")), None);
        assert_eq!(receipt_class(Some(EFFECT_SEND), None), Some(EFFECT_SEND));
    }

    #[test]
    fn a_name_or_address_past_the_ceiling_is_refused_by_name() {
        let long = "a ".repeat(CONTROL_NAME_BYTES_CEILING);
        let too_long = ControlTextTooLong::Name { bytes: long.len(), ceiling: CONTROL_NAME_BYTES_CEILING };
        assert_eq!(effect_class(&long), Err(too_long));
        let address = format!("https://example.com/{}", "a".repeat(crate::page_origin::ADDRESS_BYTES_CEILING));
        assert!(is_payment_page(&address).is_err());
        assert!(matches!(effect_class_on("Send", Some(&address)), Err(ControlTextTooLong::Address(_))));
        assert_eq!(effect_class_on("Next", Some(&address)), Ok(None), "an unclassed name reads no address");
    }
}

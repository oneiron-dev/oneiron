// PORTED FROM crates/oneiron/src/booking/personal_link.rs lines 30 to 100 and 136 to 160 @ fc850abbb26
//! Who a personal link is for: the recipient's name as stored. The address is checked and normalised by the one
//! mail-address rule of the engine (the map's b4), not again here; the token, its digest and its row are the core's
//! and the spine's.

use crate::refusal::BookingRefusal;

/// Today's value of `booking.link.name_max_chars`.
pub const DEFAULT_LINK_NAME_MAX_CHARS: usize = 120;

/// The recipient's name as stored: trimmed, 1 to `max_chars` characters (the Setting `booking.link.name_max_chars`),
/// no control character.
///
/// # Errors
/// `InvalidConstraint` naming the bound.
pub fn link_recipient_name(name: &str, max_chars: usize) -> Result<String, BookingRefusal> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > max_chars || name.chars().any(char::is_control) {
        return Err(BookingRefusal::InvalidConstraint(format!(
            "a personal link names its recipient in 1..={max_chars} characters"
        )));
    }
    Ok(name.to_owned())
}

/// Why a personal link ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PersonalLinkEndReason {
    /// Its recipient answered "not you?".
    NotRecipient,
    /// Its minter or an owner revoked it.
    Revoked,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recipient_name_is_trimmed_bounded_by_its_setting_and_has_no_control_character() {
        assert_eq!(link_recipient_name("  Ada  ", DEFAULT_LINK_NAME_MAX_CHARS), Ok("Ada".to_owned()));
        assert!(link_recipient_name("   ", DEFAULT_LINK_NAME_MAX_CHARS).is_err());
        assert!(link_recipient_name("Ada\u{7}", DEFAULT_LINK_NAME_MAX_CHARS).is_err());
        assert_eq!(link_recipient_name("ééé", 3), Ok("ééé".to_owned()));
        assert!(link_recipient_name("éééé", 3).unwrap_err().to_string().contains("1..=3"));
    }
}

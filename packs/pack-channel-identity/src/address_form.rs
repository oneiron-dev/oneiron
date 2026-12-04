// PORTED FROM crates/oneiron-authority/src/channel_address.rs @ fc850abbb26
//! The normal form of an address, and the one key every "who holds this address" question compares.
//!
//! Two spellings of one mailbox must be one key, or one address gets two holders. The platform is trimmed and
//! lower-cased; on the `email` platform an address that parses as a mailbox is lower-cased in both parts; any
//! other address (a handle, a number, a mailbox that does not parse) is only trimmed. [`AddressKey::of`] is the
//! only way to make a key, so a key that is not in normal form cannot be spelled.

/// The platform whose addresses are mailboxes.
pub const EMAIL_PLATFORM: &str = "email";
/// The longest mailbox (RFC 5321 4.5.3.1.3, a path less its brackets).
pub const MAX_MAILBOX_BYTES: usize = 254;
/// The longest local part (RFC 5321 4.5.3.1.1).
pub const MAX_LOCAL_PART_BYTES: usize = 64;
/// The longest domain (RFC 1035 2.3.4, less the final dot).
pub const MAX_DOMAIN_BYTES: usize = 253;
/// The longest platform name a stored address row carries (the old record's form).
pub const MAX_PLATFORM_BYTES: usize = 64;
/// The longest address or handle a stored address row carries (the old record's form).
pub const MAX_ADDRESS_BYTES: usize = 512;

/// Why an address does not read as a mailbox, or a row's names are out of form. One word each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressRefusal {
    Empty,
    MailboxTooLong,
    Wildcard,
    NoAt,
    NotOneLocalPartAndDomain,
    LocalPartTooLong,
    LocalPartCharacters,
    DomainEmpty,
    DomainTooLong,
    DomainNotExact,
    DomainDotAtEnd,
    DomainCharacters,
    DomainLabel,
    PlatformOutOfForm,
    AddressOutOfForm,
}

impl AddressRefusal {
    /// The word the refusal is told by.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Empty => "identity.mailbox_empty",
            Self::MailboxTooLong => "identity.mailbox_over_254_bytes",
            Self::Wildcard => "identity.mailbox_wildcard",
            Self::NoAt => "identity.mailbox_no_at",
            Self::NotOneLocalPartAndDomain => "identity.mailbox_not_one_local_part_and_domain",
            Self::LocalPartTooLong => "identity.mailbox_local_part_over_64_bytes",
            Self::LocalPartCharacters => "identity.mailbox_local_part_characters",
            Self::DomainEmpty => "identity.domain_empty",
            Self::DomainTooLong => "identity.domain_over_253_bytes",
            Self::DomainNotExact => "identity.domain_not_exact",
            Self::DomainDotAtEnd => "identity.domain_dot_at_end",
            Self::DomainCharacters => "identity.domain_characters",
            Self::DomainLabel => "identity.domain_label",
            Self::PlatformOutOfForm => "identity.platform_empty_or_over_64_bytes",
            Self::AddressOutOfForm => "identity.address_empty_or_over_512_bytes",
        }
    }
}

/// A mailbox in normal form: both parts lower-case.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mailbox {
    pub local_part: String,
    pub domain: String,
}

impl Mailbox {
    /// `local@domain`.
    #[must_use]
    pub fn to_addr_spec(&self) -> String {
        format!("{}@{}", self.local_part, self.domain)
    }
}

/// Reads one plain `local@domain` mailbox, in the old order of refusals.
///
/// # Errors
/// The first [`AddressRefusal`] the text meets.
pub fn parse_mailbox(raw: &str) -> Result<Mailbox, AddressRefusal> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(AddressRefusal::Empty);
    }
    if raw.len() > MAX_MAILBOX_BYTES {
        return Err(AddressRefusal::MailboxTooLong);
    }
    if raw.contains('*') {
        return Err(AddressRefusal::Wildcard);
    }
    let (local, domain) = raw.split_once('@').ok_or(AddressRefusal::NoAt)?;
    if local.is_empty() || local.contains('@') || domain.contains('@') {
        return Err(AddressRefusal::NotOneLocalPartAndDomain);
    }
    if local.len() > MAX_LOCAL_PART_BYTES {
        return Err(AddressRefusal::LocalPartTooLong);
    }
    if !local
        .bytes()
        .all(|byte| matches!(byte, b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'+'))
    {
        return Err(AddressRefusal::LocalPartCharacters);
    }
    Ok(Mailbox { local_part: local.to_ascii_lowercase(), domain: normalize_mail_domain(domain)? })
}

/// One exact mail domain in normal form: trimmed, its final dots dropped, lower-case.
///
/// # Errors
/// The first [`AddressRefusal`] the domain meets.
pub fn normalize_mail_domain(domain: &str) -> Result<String, AddressRefusal> {
    let domain = domain.trim().trim_end_matches('.');
    if domain.is_empty() {
        return Err(AddressRefusal::DomainEmpty);
    }
    if domain.len() > MAX_DOMAIN_BYTES {
        return Err(AddressRefusal::DomainTooLong);
    }
    let domain = domain.to_ascii_lowercase();
    if domain.contains('@') || domain.contains('*') || domain.contains("..") {
        return Err(AddressRefusal::DomainNotExact);
    }
    if domain.starts_with('.') || domain.ends_with('.') {
        return Err(AddressRefusal::DomainDotAtEnd);
    }
    if !domain.bytes().all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.')) {
        return Err(AddressRefusal::DomainCharacters);
    }
    if domain.split('.').any(|label| label.is_empty() || label.starts_with('-') || label.ends_with('-')) {
        return Err(AddressRefusal::DomainLabel);
    }
    Ok(domain)
}

/// The normal form of a platform's name: trimmed, lower-case.
#[must_use]
pub fn normalize_platform(raw: &str) -> String {
    raw.trim().to_ascii_lowercase()
}

/// The normal form of an address on `platform`: a mailbox on `email` when it reads as one, else trimmed.
#[must_use]
pub fn normalize_address(platform: &str, raw: &str) -> String {
    if normalize_platform(platform) == EMAIL_PLATFORM
        && let Ok(mailbox) = parse_mailbox(raw)
    {
        return mailbox.to_addr_spec();
    }
    raw.trim().to_owned()
}

/// The form check of a stored address row's two names (the old record's `validate`).
///
/// # Errors
/// [`AddressRefusal::PlatformOutOfForm`] or [`AddressRefusal::AddressOutOfForm`] for an empty or over-long name.
pub fn check_row_names(platform: &str, address: &str) -> Result<(), AddressRefusal> {
    if platform.is_empty() || platform.len() > MAX_PLATFORM_BYTES {
        return Err(AddressRefusal::PlatformOutOfForm);
    }
    if address.is_empty() || address.len() > MAX_ADDRESS_BYTES {
        return Err(AddressRefusal::AddressOutOfForm);
    }
    Ok(())
}

/// The one key of an address: its platform and address, both in normal form.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub struct AddressKey {
    platform: String,
    address: String,
}

impl AddressKey {
    /// The key of `address` on `platform`: the only way in, and it normalizes.
    #[must_use]
    pub fn of(platform: &str, address: &str) -> Self {
        let platform = normalize_platform(platform);
        let address = normalize_address(&platform, address);
        Self { platform, address }
    }

    #[must_use]
    pub fn platform(&self) -> &str {
        &self.platform
    }

    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_spellings_of_one_mailbox_are_one_key() {
        assert_eq!(AddressKey::of(" Email ", " Ada.B+x@Example.COM. "), AddressKey::of("email", "ada.b+x@example.com"));
        assert_eq!(AddressKey::of("email", "Ada@Example.com").address(), "ada@example.com");
    }

    #[test]
    fn a_handle_on_another_platform_is_only_trimmed() {
        assert_eq!(AddressKey::of("Chat", "  @Ada ").address(), "@Ada");
        // A mailbox that does not parse on `email` is kept as written, trimmed.
        assert_eq!(normalize_address("email", " not a mailbox "), "not a mailbox");
    }

    #[test]
    fn each_refusal_of_a_mailbox_in_the_old_order() {
        let long_local = format!("{}@example.com", "a".repeat(65));
        let long = format!("{}@{}.com", "a".repeat(60), "b".repeat(200));
        let cases: [(&str, AddressRefusal); 9] = [
            ("  ", AddressRefusal::Empty),
            (&long, AddressRefusal::MailboxTooLong),
            ("*@example.com", AddressRefusal::Wildcard),
            ("example.com", AddressRefusal::NoAt),
            ("@example.com", AddressRefusal::NotOneLocalPartAndDomain),
            ("a@b@example.com", AddressRefusal::NotOneLocalPartAndDomain),
            (&long_local, AddressRefusal::LocalPartTooLong),
            ("a b@example.com", AddressRefusal::LocalPartCharacters),
            ("a@exa_mple.com", AddressRefusal::DomainCharacters),
        ];
        for (raw, refusal) in cases {
            assert_eq!(parse_mailbox(raw), Err(refusal), "{raw}");
        }
    }

    #[test]
    fn each_refusal_of_a_domain() {
        assert_eq!(normalize_mail_domain(" ... "), Err(AddressRefusal::DomainEmpty));
        assert_eq!(normalize_mail_domain(&"a".repeat(254)), Err(AddressRefusal::DomainTooLong));
        assert_eq!(normalize_mail_domain("a..b"), Err(AddressRefusal::DomainNotExact));
        assert_eq!(normalize_mail_domain(".a.b"), Err(AddressRefusal::DomainDotAtEnd));
        assert_eq!(normalize_mail_domain("a.-b"), Err(AddressRefusal::DomainLabel));
        assert_eq!(normalize_mail_domain("Example.COM.."), Ok("example.com".to_owned()));
    }

    #[test]
    fn a_row_names_its_platform_and_address_within_their_form() {
        assert_eq!(check_row_names("", "a"), Err(AddressRefusal::PlatformOutOfForm));
        assert_eq!(check_row_names(&"p".repeat(65), "a"), Err(AddressRefusal::PlatformOutOfForm));
        assert_eq!(check_row_names("email", &"a".repeat(513)), Err(AddressRefusal::AddressOutOfForm));
        assert_eq!(check_row_names("email", &"a".repeat(512)), Ok(()));
    }
}

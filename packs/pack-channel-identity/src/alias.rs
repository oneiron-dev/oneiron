// PORTED FROM crates/oneiron/src/channel_identity/alias.rs @ fc850abbb26
//! Alias addresses: an alias is routing data onto one address. Mail to `scheduling@` lands on the address that
//! holds the alias, and that address still sends as itself.
//!
//! An alias is kept in the normal form of its address's platform. An address a holder holds is never an alias;
//! an alias that exactly one live address claims routes to it, and routing never ranks two claimants. Adding and
//! removing one is a row the spine writes, so history stays.

use crate::address_form::{AddressKey, AddressRefusal, EMAIL_PLATFORM, parse_mailbox};

/// One live alias, as the spine read it: the address that holds it, and the alias's key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AliasSeen<I> {
    pub address: I,
    pub key: AddressKey,
}

/// Why an alias cannot be added.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AliasRefusal {
    Empty,
    /// On the `email` platform an alias must read as a mailbox.
    NotAMailbox(AddressRefusal),
    /// The alias is the address's own.
    OwnAddress,
    /// A holder holds the address (a live, retiring or held-back address of its own).
    AddressHeld,
    /// Another address holds this alias.
    AliasOfAnother,
}

impl AliasRefusal {
    /// The word the refusal is told by.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Empty => "identity.alias_empty",
            Self::NotAMailbox(refusal) => refusal.word(),
            Self::OwnAddress => "identity.alias_is_its_own_address",
            Self::AddressHeld => "identity.address_held",
            Self::AliasOfAnother => "identity.address_is_an_alias",
        }
    }
}

/// What adding an alias does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AliasAdd {
    /// Write a new alias row with this key.
    New(AddressKey),
    /// The address already holds it: nothing is written.
    AlreadyHeld,
}

/// Whether `address` (whose own key is `own`) may add `alias`. `key_held` is the spine's reading of the holders
/// at the alias's key (an occupant, a retiring predecessor or an erased address still inside its hold:
/// [`crate::assignment::holds_key`]); `aliases` are the live aliases of the vault.
///
/// # Errors
/// An [`AliasRefusal`], in the old order.
pub fn check_alias_add<I: PartialEq>(
    address: &I,
    own: &AddressKey,
    alias: &str,
    key_held: bool,
    aliases: &[AliasSeen<I>],
) -> Result<AliasAdd, AliasRefusal> {
    let key = AddressKey::of(own.platform(), alias);
    if key.address().is_empty() {
        return Err(AliasRefusal::Empty);
    }
    if key.platform() == EMAIL_PLATFORM {
        parse_mailbox(key.address()).map_err(AliasRefusal::NotAMailbox)?;
    }
    if key == *own {
        return Err(AliasRefusal::OwnAddress);
    }
    if key_held {
        return Err(AliasRefusal::AddressHeld);
    }
    if let Some(held) = aliases.iter().find(|held| held.key == key) {
        return if held.address == *address { Ok(AliasAdd::AlreadyHeld) } else { Err(AliasRefusal::AliasOfAnother) };
    }
    Ok(AliasAdd::New(key))
}

/// The one address a live alias at `key` routes to: none when no address claims it, or when two do.
#[must_use]
pub fn alias_route<I: Copy + PartialEq>(aliases: &[AliasSeen<I>], key: &AddressKey) -> Option<I> {
    let mut holder = None;
    for alias in aliases.iter().filter(|alias| alias.key == *key) {
        match holder {
            None => holder = Some(alias.address),
            Some(held) if held == alias.address => {}
            Some(_) => return None,
        }
    }
    holder
}

/// Whether an address other than `address` holds a live alias at `key`, so the address is not free for
/// `address` to take as its own ([`crate::assignment::check_claim`]'s `alias_of_another`).
#[must_use]
pub fn alias_held_by_another<I: PartialEq>(aliases: &[AliasSeen<I>], key: &AddressKey, address: &I) -> bool {
    aliases.iter().any(|alias| alias.key == *key && alias.address != *address)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(address: u8, alias: &str) -> AliasSeen<u8> {
        AliasSeen { address, key: AddressKey::of("email", alias) }
    }

    #[test]
    fn an_alias_routes_to_exactly_one_live_address() {
        let key = AddressKey::of("email", "Scheduling@Example.com");
        assert_eq!(alias_route(&[seen(1, "scheduling@example.com")], &key), Some(1));
        assert_eq!(alias_route(&[seen(1, "scheduling@example.com"), seen(1, "SCHEDULING@example.com")], &key), Some(1));
        assert_eq!(alias_route(&[seen(1, "scheduling@example.com"), seen(2, "scheduling@example.com")], &key), None);
        assert_eq!(alias_route::<u8>(&[], &key), None);
        assert!(alias_held_by_another(&[seen(1, "scheduling@example.com")], &key, &2));
        assert!(!alias_held_by_another(&[seen(1, "scheduling@example.com")], &key, &1));
    }

    #[test]
    fn an_alias_is_added_once_and_never_over_a_held_address() {
        let own = AddressKey::of("email", "agent@example.com");
        let new = check_alias_add(&1, &own, " Desk@Example.com ", false, &[]);
        assert_eq!(new, Ok(AliasAdd::New(AddressKey::of("email", "desk@example.com"))));
        let aliases = [seen(1, "desk@example.com")];
        assert_eq!(check_alias_add(&1, &own, "desk@example.com", false, &aliases), Ok(AliasAdd::AlreadyHeld));
        assert_eq!(check_alias_add(&2, &own, "desk@example.com", false, &aliases), Err(AliasRefusal::AliasOfAnother));
        assert_eq!(check_alias_add(&1, &own, "desk@example.com", true, &aliases), Err(AliasRefusal::AddressHeld));
        assert_eq!(check_alias_add(&1, &own, "AGENT@example.com", false, &[]), Err(AliasRefusal::OwnAddress));
        assert_eq!(check_alias_add(&1, &own, "  ", false, &[]), Err(AliasRefusal::Empty));
        assert_eq!(
            check_alias_add(&1, &own, "no-at-sign", false, &[]),
            Err(AliasRefusal::NotAMailbox(AddressRefusal::NoAt))
        );
        // On another platform an alias is a handle, kept as written.
        let handle = AddressKey::of("chat", "@agent");
        assert_eq!(check_alias_add(&1, &handle, "@Desk", false, &[]), Ok(AliasAdd::New(AddressKey::of("chat", "@Desk"))));
    }
}

//! The two labels on everything made at a provider. They are this port's own: nothing else of the vault writes them,
//! so a sweep of these packs never takes up what another one made.

use core_pack_api::base::fingerprint::{Id, Purpose};

/// The key of the label that says which vault, and which account row of it, a resource belongs to.
pub const VAULT: &str = "oneiron-vault";
/// The key of the label that says which create made it.
pub const LEASE: &str = "oneiron-lease";

const VAULT_TAG: Purpose = Purpose::new("compute.label.vault.v1");
/// The longest value every provider takes as a label and as a name.
const MAX: usize = 63;

/// The vault's tag: made from the secretless `scope` of the vault and the account, so a provider that sees two
/// accounts cannot tell that one vault holds both.
pub fn vault_tag(scope: &Id, account: &Id) -> String {
    tag(
        'v',
        &Id::of(VAULT_TAG, &[&scope.to_stored(), &account.to_stored()]),
    )
}

/// The label of one create, and the name of what it makes. The whole id stands in it.
pub fn key_label(create_key: &Id) -> String {
    tag('l', create_key)
}

/// A letter, then the hash: 62 characters would cut it, so it is written in base 32 (52 characters).
fn tag(first: char, id: &Id) -> String {
    const DIGITS: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    let mut out = String::from(first);
    let (mut held, mut bits) = (0u32, 0u32);
    for byte in id.as_bytes() {
        held = (held << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(DIGITS[(held >> bits) as usize & 31]));
        }
        held &= (1 << bits) - 1;
    }
    if bits > 0 {
        out.push(char::from(DIGITS[(held << (5 - bits)) as usize & 31]));
    }
    out
}

/// The text as a label value: lowercase letters, digits and `-`, a letter first, no `-` last, at most 63 characters.
/// For people to read; two texts may give one value, so nothing is ever found by it.
pub fn plain(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().map(|c| c.to_ascii_lowercase()) {
        let c = if c.is_ascii_lowercase() || c.is_ascii_digit() {
            c
        } else {
            '-'
        };
        if (out.is_empty() && !c.is_ascii_lowercase()) || (c == '-' && out.ends_with('-')) {
            continue;
        }
        if out.len() == MAX {
            break;
        }
        out.push(c);
    }
    out.truncate(out.trim_end_matches('-').len());
    if out.is_empty() { "x".to_owned() } else { out }
}

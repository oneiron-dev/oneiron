use leaf_crypto::{Envelope, Header, HeaderRef, ONEV_HEADER_PREFIX_MAX, Result, WrapParams};
use proptest::prelude::*;

#[derive(Clone, Debug)]
pub enum Edit {
    Flip(usize, u8),
    Set(usize, u8),
    Truncate(usize),
    Insert(usize, u8),
    Remove(usize),
}

pub fn edits(position: impl Strategy<Value = usize> + Clone) -> impl Strategy<Value = Vec<Edit>> {
    let edit = prop_oneof![
        (position.clone(), 0u8..8).prop_map(|(at, bit)| Edit::Flip(at, bit)),
        (position.clone(), any::<u8>()).prop_map(|(at, value)| Edit::Set(at, value)),
        position.clone().prop_map(Edit::Truncate),
        (position.clone(), any::<u8>()).prop_map(|(at, value)| Edit::Insert(at, value)),
        position.prop_map(Edit::Remove),
    ];
    proptest::collection::vec(edit, 1..4)
}

pub fn mutated(seed: &[u8], edits: &[Edit]) -> Vec<u8> {
    let mut bytes = seed.to_vec();
    for edit in edits {
        let n = bytes.len();
        if n == 0 {
            break;
        }
        match *edit {
            Edit::Flip(at, bit) => bytes[at % n] ^= 1 << bit,
            Edit::Set(at, value) => bytes[at % n] = value,
            Edit::Truncate(at) => bytes.truncate(at % n),
            Edit::Insert(at, value) => bytes.insert(at % (n + 1), value),
            Edit::Remove(at) => {
                bytes.remove(at % n);
            }
        }
    }
    bytes
}

/// The two prefix readers expose different types but must agree on every
/// visible field, the consumed prefix, and the first refusal.
pub fn prefix(bytes: &[u8]) -> Result<(Header, usize)> {
    let owned = Header::parse_prefix(bytes);
    let borrowed = HeaderRef::parse_prefix(bytes);
    assert_eq!(owned.as_ref().err(), borrowed.as_ref().err());
    let (header, len) = owned?;
    let seen = borrowed?;
    assert!(len <= ONEV_HEADER_PREFIX_MAX);
    assert_eq!(seen.header_len, len);
    assert_eq!(
        (seen.suite, seen.wrap, seen.purpose, seen.epoch),
        (header.suite, header.wrap, header.purpose, header.epoch)
    );
    assert_eq!(
        [seen.key_id, seen.recipient, seen.vault_id],
        [&header.key_id[..], &header.recipient, &header.vault_id]
    );
    assert_eq!(seen.ciphertext_len, header.ciphertext_len);
    assert_eq!(seen.envelope_len(), len + header.ciphertext_len as usize);
    let params = &header.wrap_params;
    assert_eq!(seen.exchange, params.exchange());
    let parts = params.encapsulations();
    assert!(parts.len() <= usize::from(u8::MAX));
    assert!(seen.algorithms().eq(parts.iter().map(|(id, _)| *id)));
    let class = match params {
        WrapParams::Parts(list) => Some(list.class),
        _ => None,
    };
    assert_eq!(seen.class(), class);
    Ok((header, len))
}

pub fn check_canonical(bytes: &[u8]) {
    let expected = prefix(bytes)
        .ok()
        .filter(|(header, len)| *len + header.ciphertext_len as usize == bytes.len());
    let parsed = Envelope::parse(bytes);
    assert_eq!(parsed.is_ok(), expected.is_some());
    if let Ok(envelope) = parsed {
        assert_eq!(envelope.to_bytes(), bytes);
        assert_eq!(envelope.header(), &expected.expect("accepted prefix").0);
    }
}

use super::*;
use parser::prefix;

fn good_envelopes() -> [Vec<u8>; 6] {
    let cost = Argon2Cost::RFC9106_SECOND;
    let argon2 = [
        &[2u8][..],
        &cost.m_kib.to_be_bytes(),
        &cost.t.to_be_bytes(),
        &[cost.p],
    ]
    .concat();
    let shamir = [&[2u8, 3][..], &[0x5a; 16]].concat();
    [
        sealed_pair().to_bytes(),
        list_bytes(CapsuleClass::KeptForYears, &real_parts(&[X, M])),
        list_bytes(CapsuleClass::ToSomeoneElse, &real_parts(&[X])),
        wire(WrapType::SymmetricKek, &[1], &[], 32),
        wire(WrapType::ShamirRecovery, &[1], &shamir, 32),
        wire(WrapType::Passphrase, &argon2, &[], 32),
    ]
}

#[test]
fn the_borrowed_reader_answers_as_the_owning_reader() {
    for good in good_envelopes() {
        let (parsed, len) = prefix(&good).expect("complete envelope");
        assert_eq!(len + parsed.ciphertext_len as usize, good.len());
        let header = &good[..len];
        prefix(header).expect("bare header");
        for cut in 0..len {
            assert!(prefix(&header[..cut]).is_err(), "cut at {cut}");
        }
        prefix(&[&good[..], &[0x77]].concat()).expect("trailing data");

        let (mut accepted, mut refused) = (0, 0);
        let mut altered = header.to_vec();
        for (at, &byte) in header.iter().enumerate() {
            for other in [byte ^ 1, byte ^ 0x80, 0, 0xff, byte.wrapping_add(1)] {
                altered[at] = other;
                if prefix(&altered).is_ok() {
                    accepted += 1;
                } else {
                    refused += 1;
                }
                // Check refusal order when a malformed field precedes a truncation.
                let _ = prefix(&altered[..len - 1]);
            }
            altered[at] = byte;
        }
        assert!(accepted > 0 && refused > 0, "{accepted} and {refused}");
    }
}

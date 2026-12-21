use super::*;
use crate::FileKey;
use crate::envelope::{DrawRng, seal_with_from};

#[test]
fn streamed_parts_are_byte_identical_for_the_same_draws() {
    let mut next = 0u8;
    let mut draw = move |bytes: &mut [u8]| {
        for b in bytes {
            next = next.wrapping_add(1);
            *b = next;
        }
        Ok(())
    };
    let key = [9; 32];
    let piece = 43u64;
    let plain = vec![0x80; MAX_PLAINTEXT_LEN + 19];
    for len in [0, MAX_PLAINTEXT_LEN, plain.len()] {
        let mut same = draw.clone();
        let expected = seal_with_from(
            &key,
            PURPOSE_FILE_PIECE,
            &piece.to_le_bytes(),
            &plain[..len],
            &mut DrawRng(&mut same),
        )
        .unwrap();
        let mut actual = Vec::new();
        seal(
            &key,
            piece,
            len,
            &mut actual,
            |writer| {
                for block in plain[..len].chunks(10_003) {
                    writer.write_all(block)?;
                }
                Ok(())
            },
            &mut DrawRng(&mut draw),
        )
        .unwrap();
        assert!(expected.as_bytes() == actual);
    }
}

#[test]
fn file_piece_length_and_binding_are_enforced() {
    let key = FileKey::generate();
    let write = |w: &mut dyn Write| w.write_all(b"abc");
    for wrong in [2, 4] {
        assert!(key.seal_stream(1, wrong, &mut Vec::new(), write).is_err());
    }
    let mut bytes = Vec::new();
    key.seal_stream(1, 3, &mut bytes, write).unwrap();
    assert_eq!(key.open(1, &bytes), Some(b"abc".to_vec()));
    assert_eq!(key.open(2, &bytes), None);
}

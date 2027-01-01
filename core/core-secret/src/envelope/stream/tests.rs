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

/// What the stream gives, or `None` where a read of it fails.
fn read_back(key: &FileKey, piece: u64, sealed: &[u8]) -> Option<Vec<u8>> {
    let mut plain = Vec::new();
    let mut stream = key.open_stream(piece, sealed.len(), sealed);
    std::io::Read::read_to_end(&mut stream, &mut plain).ok()?;
    Some(plain)
}

#[test]
fn a_piece_opened_in_parts_is_the_piece_opened_whole() {
    let key = FileKey::generate();
    let plain: Vec<u8> = (0..2 * MAX_PLAINTEXT_LEN + 19).map(|n| (n % 251) as u8).collect();
    for len in [0, 1, MAX_PLAINTEXT_LEN - 1, MAX_PLAINTEXT_LEN, MAX_PLAINTEXT_LEN + 1, plain.len()] {
        let sealed = key.seal(7, &plain[..len]);
        assert!(key.open(7, &sealed).unwrap() == plain[..len], "{len} bytes");
        assert!(read_back(&key, 7, &sealed).unwrap() == plain[..len], "{len} bytes");
        assert!(read_back(&key, 8, &sealed).is_none(), "another piece's number");
        assert!(read_back(&FileKey::generate(), 7, &sealed).is_none(), "another key");
    }
}

/// Every byte of a small piece changed or left out, and parts dropped, repeated or moved: the stream refuses what the
/// whole open refuses.
#[test]
fn a_changed_piece_fails_in_the_stream_as_it_does_whole() {
    let key = FileKey::generate();
    let small = key.seal(7, b"a small piece");
    for at in 0..small.len() {
        let mut changed = small.clone();
        changed[at] ^= 1;
        assert_eq!(key.open(7, &changed), None);
        assert_eq!(read_back(&key, 7, &changed), None, "byte {at} changed");
        assert_eq!(read_back(&key, 7, &small[..at]), None, "cut at {at}");
    }
    assert_eq!(read_back(&key, 7, &[&small[..], &[0]].concat()), None);

    let plain = vec![5; 2 * MAX_PLAINTEXT_LEN + 3];
    let long = key.seal(7, &plain);
    assert!(key.open(7, &long).unwrap() == plain);
    let head = 1 + SEAL_ID_LEN;
    let frame = 4 + u32::from_le_bytes(long[head..head + 4].try_into().unwrap()) as usize;
    let (first, second, last) = (&long[head..head + frame], &long[head + frame..head + 2 * frame], &long[head + 2 * frame..]);
    for parts in [vec![first, second], vec![second, first, last], vec![first, first, last], vec![first, last], vec![first, second, last, last]] {
        let moved = [&[&long[..head]], &parts[..]].concat().concat();
        assert_eq!(key.open(7, &moved), None);
        assert_eq!(read_back(&key, 7, &moved), None);
    }
}

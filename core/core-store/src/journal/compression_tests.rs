//! The two forms under a seal, apart from any file.

use super::compression::{COMPRESSED, MIN_COMPRESS_BYTES, compress_into, stored_form, to_seal};
use core_rows::form::FORM_V1;
use proofs_harness::proptest::{self, prelude::*};
use std::borrow::Cow;
use std::io::{self, Write};

#[test]
fn to_seal_skips_zstd_below_min_compress_floor_and_compresses_above() {
    let mut plain = [0; MIN_COMPRESS_BYTES];
    plain[0] = FORM_V1;
    let tiny = &plain[..MIN_COMPRESS_BYTES - 1];
    let Cow::Borrowed(bytes) = to_seal(tiny, true) else {
        panic!("a record below the floor must borrow its stored form");
    };
    assert!(std::ptr::eq(bytes, tiny));
    assert_eq!(bytes[0], FORM_V1);

    let sealed = to_seal(&plain, true);
    assert_eq!(sealed[0], COMPRESSED);
    assert_eq!(stored_form(sealed.into_owned()).unwrap(), plain);
}

/// A stored form: its version, then runs of repeated and of random bytes.
fn stored() -> impl Strategy<Value = Vec<u8>> {
    let run = prop_oneof![
        proptest::collection::vec(any::<u8>(), 0..300),
        (any::<u8>(), 0..3000usize).prop_map(|(byte, len)| vec![byte; len]),
    ];
    proptest::collection::vec(run, 0..6).prop_map(|runs| [vec![FORM_V1], runs.concat()].concat())
}

/// `plain` written in parts of `part` bytes, as an image is.
fn in_parts(plain: &[u8], part: usize) -> impl Fn(&mut dyn Write) -> io::Result<()> {
    move |out| {
        plain
            .chunks(part)
            .try_for_each(|bytes| out.write_all(bytes))
    }
}

proptest! {
    /// Whatever is sealed reads back as the stored form it was made from, and is never longer.
    #[test]
    fn what_is_sealed_reads_back_and_is_never_longer(plain in stored()) {
        prop_assert_eq!(to_seal(&plain, false), Cow::Borrowed(&plain[..]));
        let sealed = to_seal(&plain, true);
        prop_assert!(sealed.len() <= plain.len());
        let form = if sealed.len() < plain.len() { COMPRESSED } else { FORM_V1 };
        prop_assert_eq!(sealed[0], form);
        prop_assert_eq!(stored_form(sealed.into_owned()), Some(plain));
    }

    /// No bytes make the reader panic or give another length than the frame names.
    #[test]
    fn no_bytes_make_the_reader_panic(
        plain in stored(),
        changes in proptest::collection::vec((any::<proptest::sample::Index>(), any::<u8>()), 1..8),
        noise in proptest::collection::vec(any::<u8>(), 0..200),
    ) {
        let _ = stored_form([vec![COMPRESSED], noise].concat());
        let mut whole = Vec::new();
        compress_into(&mut whole, plain.len(), in_parts(&plain, 64)).unwrap();
        for (at, byte) in changes {
            let at = 1 + at.index(whole.len() - 1);
            whole[at] = byte;
        }
        let named = zstd::zstd_safe::get_frame_content_size(&whole[1..]).ok();
        if let Some(read) = stored_form(whole) {
            prop_assert_eq!(named, Some(Some(read.len() as u64)));
        }
    }
}

/// The length is the frame's own word: one that no memory holds is refused, and the process lives.
#[test]
fn a_frame_that_names_a_length_no_memory_holds_is_refused() {
    for named in [1u64 << 40, 1 << 62, i64::MAX as u64, u64::MAX - 2, u64::MAX] {
        let mut frame = vec![COMPRESSED, 0x28, 0xb5, 0x2f, 0xfd, 0xe0];
        frame.extend_from_slice(&named.to_le_bytes());
        assert_eq!(stored_form(frame), None, "{named} bytes");
    }
}

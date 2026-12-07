//! The declaration's own tests (the pure rules carry theirs in their modules).

use crate::*;
use core_pack::validate;
use core_pack_api::{CompiledBody, Declaration};

/// The declaration validates, its pin is stable and the body's, and its bytes read back.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_its_bytes_read_back() {
    let decl = declaration();
    validate(&decl).expect("the artifacts pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()));
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    for word in words::ALL.iter().chain(receipts::ALL) {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

/// Why a restore keeps the exact address (`restored_anchor`) and does not ask the diff: carried forward over a
/// partial delete the span shrinks, and carried back over the same edit it does not grow to the whole line again.
#[test]
fn a_span_shrunk_by_a_partial_delete_is_not_given_back_whole_by_the_diff_alone() {
    use crate::anchor_text::CharSpan;
    use crate::anchor_text::text::{carry_text_span, text_span};
    let (whole_line, cut_line) = ("alpha\nthe heron stands in the reeds\nomega\n", "alpha\nthe heron stands\nomega\n");
    let whole = CharSpan { start: 6, end: 35 };
    assert_eq!(text_span(whole_line.as_bytes(), whole).as_deref(), Some("the heron stands in the reeds"));
    let shrunk = carry_text_span(whole_line.as_bytes(), cut_line.as_bytes(), whole).expect("within the ceiling").expect("carried");
    assert_eq!(text_span(cut_line.as_bytes(), shrunk).as_deref(), Some("the heron stands"));
    let back = carry_text_span(cut_line.as_bytes(), whole_line.as_bytes(), shrunk).expect("within the ceiling");
    assert_ne!(back, Some(whole), "text inserted right at a span's end stays outside it");
}

mod properties {
    use crate::body::files::stretch;
    use crate::body::threads::ThreadRow;
    use crate::body::{decode, encode};
    use crate::forms::{Anchor, ThreadStatus, VersionAsked};
    use crate::{file_key, tables, version_key, words};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use proptest::prelude::*;

    const TEST: Purpose = Purpose::new("artifacts.tests");

    proptest! {
        /// A stretch never reaches past the end of the bytes, and only a start past the end is refused.
        #[test]
        fn a_stretch_ends_inside_the_bytes(total in 0u64..1 << 40, from in 0u64..1 << 41, len in proptest::option::of(0u64..u64::MAX)) {
            match stretch(total, from, len) {
                Ok(range) => {
                    prop_assert!(from <= total && range.from == from && range.from + range.len <= total);
                    prop_assert_eq!(range.len, len.map_or(total - from, |len| len.min(total - from)));
                }
                Err(refusal) => prop_assert!(from > total && refusal.word == words::FORM_REFUSED),
            }
        }

        /// The keys of a file's versions sort as their numbers do, under the file's own key: the scan that reads
        /// them ascending, and the erase that takes them with their file, both lean on it.
        #[test]
        fn version_keys_sort_as_their_numbers_under_the_files_key(a in any::<u64>(), b in any::<u64>(), name in "[a-z]{1,8}") {
            let file = Id::of(TEST, &[name.as_bytes()]);
            let (key_a, key_b) = (version_key(file, a), version_key(file, b));
            prop_assert_eq!(a.cmp(&b), key_a.key.cmp(&key_b.key));
            prop_assert!(key_a.table == tables::VERSION && key_a.key.starts_with(&[file_key(file).key.as_slice(), b"/"].concat()));
        }

        /// A form is read in exactly its bytes: one byte after it and it does not read.
        #[test]
        fn a_form_followed_by_a_byte_is_refused(version in any::<u64>(), tail in any::<u8>(), name in "[a-z]{1,8}") {
            let asked = VersionAsked { artifact: file_key(Id::of(TEST, &[name.as_bytes()])), version };
            let mut bytes = encode(&asked);
            prop_assert_eq!(decode::<VersionAsked>(&bytes, "the form").ok(), Some(asked));
            bytes.push(tail);
            prop_assert_eq!(decode::<VersionAsked>(&bytes, "the form").map_err(|refusal| refusal.word).err(), Some(words::UNREADABLE));
        }

        /// However often a thread is carried, it keeps at most one prior address per version it was carried to.
        #[test]
        fn a_thread_keeps_one_prior_address_per_version(carries in proptest::collection::vec(1u64..6, 0..40)) {
            let mut thread = ThreadRow { version: 1, anchor: Anchor::Attached, locator: vec![1], locator_version: 1, status: ThreadStatus::Open, task: None, detached_text: None, offers: Vec::new(), priors: Vec::new() };
            for to in carries {
                thread = thread.attached_at(to, vec![to as u8], true);
                let mut at: Vec<u64> = thread.priors.iter().map(|prior| prior.at).collect();
                at.sort_unstable();
                at.dedup();
                prop_assert_eq!(at.len(), thread.priors.len());
                prop_assert!(thread.priors.len() <= 5 && thread.version == to && thread.locator_version == to);
            }
        }
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 818b48880fd285851b0b7559847be099ec06c2d37849ca77db74ac5850bd6d39");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

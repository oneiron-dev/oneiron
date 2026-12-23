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

mod properties {


    use crate::body::{decode, encode};
    use crate::forms::{VersionAsked};
    use crate::{file_key, words};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use proptest::prelude::*;

    const TEST: Purpose = Purpose::new("artifacts.tests");

    proptest! {
        /// A form is read in exactly its bytes: one byte after it and it does not read.
        #[test]
        fn a_form_followed_by_a_byte_is_refused(version in any::<u64>(), tail in any::<u8>(), name in "[a-z]{1,8}") {
            let asked = VersionAsked { artifact: file_key(Id::of(TEST, &[name.as_bytes()])), version };
            let mut bytes = encode(&asked);
            prop_assert_eq!(decode::<VersionAsked>(&bytes, "the form").ok(), Some(asked));
            bytes.push(tail);
            prop_assert_eq!(decode::<VersionAsked>(&bytes, "the form").map_err(|refusal| refusal.word).err(), Some(words::UNREADABLE));
        }
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.3.0 21e3f019d7534fb9801343fe1b6f636af043bfa4ccd3687b88fb823077ba4f18");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

//! The pack's files on a bench: they are public and in the owner's voice.

use crate::{PACK_FILE, skills};

/// Every file is our own words: no link and no address, so no source is credited and no one is named by one.
#[test]
fn no_file_of_the_pack_holds_a_link_or_an_address() {
    let files = std::iter::once((PACK_FILE.0, PACK_FILE.1)).chain(skills::ALL.iter().map(|(_, path, bytes)| (*path, *bytes)));
    for (path, bytes) in files {
        let text = std::str::from_utf8(bytes).expect("UTF-8").to_lowercase();
        for sign in ["http:", "https:", "www.", "@"] {
            assert!(!text.contains(sign), "{path} holds {sign:?}");
        }
    }
}

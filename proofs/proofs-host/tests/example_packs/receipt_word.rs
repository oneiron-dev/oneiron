//! The word a done act's receipt ends in, through the Gate: the door of `Answer::ends_in` in the `library` pack.

use super::home;
use super::library::{BareArgs, SHELVED, verbs};
use super::memory_from_a_body::vault;
use core_pack_api::base::register::Name;
use proofs_host::{done, refused_with_receipt};

fn shelf(key: &str) -> BareArgs {
    BareArgs { key: key.as_bytes().to_vec(), note: "a shelf".into() }
}

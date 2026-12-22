//! Needs BOOK-N3 and MR-12 through the real Gate: a resumed act is handed the outcome of an inner verb call it
//! started before its hold (`CoreCalls::inner_outcome`), before it does anything else.

use super::*;

fn tag_stands(vault: &mut Vault, tag: &str) -> bool {
    stands(vault, &RowKey::new(TAG, tag.as_bytes().to_vec()))
}

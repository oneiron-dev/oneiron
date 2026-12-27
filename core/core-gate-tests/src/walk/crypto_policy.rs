//! The encryption policy registered in a vault (the encryption switch's join lines C1 and C10): the key
//! `vault.crypto_policy` with Secret's supplied order and check in the Gate's tables, and the rooting's fact in the
//! fold. The policy is not read at a seal or an open yet (join lines C2 to C7): these doors hold the key alone.

use core_secret::policy::{Policy, Span};

/// The next revision after `before` that changes nothing: every class reads its written list at the new epoch too.
pub(crate) fn next_revision(before: &Policy) -> Policy {
    let mut after = Policy { revision: before.revision + 1, closes: None, ..before.clone() };
    for class in &mut after.classes {
        match class.read.iter_mut().find(|span| span.list == class.written && span.to == before.revision) {
            Some(span) => span.to = after.revision,
            None => class.read.push(Span { list: class.written.clone(), from: after.revision, to: after.revision }),
        }
    }
    after
}

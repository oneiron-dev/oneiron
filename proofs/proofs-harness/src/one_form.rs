//! H7 One form: two different values never share a form; one value has one form; one pinned example per form
//! (design chapter 7, "Four ways to make a name"; CF-2, CF-3, 1.18).
//!
//! The form of a value is the core's canonical bytes (`core_base::fingerprint::canonical_bytes`). A form joins
//! by giving its golden bytes, and reads them back.

use crate::{Fault, Held, claim, hold};
use core_pack_api::base::fingerprint::canonical_bytes;
use proptest::arbitrary::any;
use proptest::sample::Index;
use proptest::strategy::Strategy;
use serde::Serialize;
use std::fmt::Debug;

const H7: &str = "H7 one form";

// TRIAL[seam-h7-forms]: a form joins by its row in the Register of forms (purpose, version, exact or sound only, one pinned example), which no seam crate holds yet; until then by this trait.
/// A value with one byte form.
pub trait Form: Sized + Clone + PartialEq + Debug + Serialize {
    /// Exact: one value has one form, as two parties need who must reach the same name without talking.
    /// `false` for a form that is sound only: two different values still never share a form.
    const EXACT: bool = true;
    /// The value's form. A form that is not the core's canonical bytes says here how it is written.
    fn form(&self) -> Vec<u8> {
        canonical_bytes(self).expect("a joined form has canonical bytes")
    }
    /// Reads a form back, with the reader the engine uses. `None` for bytes that are no form of this type.
    fn read(bytes: &[u8]) -> Option<Self>;
    /// One pinned example and its golden bytes. Every build must reproduce them: a change of the bytes is a
    /// new version beside the old one, and an id made under the old version stays valid.
    fn pinned() -> (Self, Vec<u8>);
}

/// The pinned example gives its golden bytes and reads back from them; two different values have different
/// forms; a form reads back as its value. For an exact form also: equal values have equal forms, and no second
/// spelling of a value is read (bytes that are taken are exactly the form of what they read as).
pub fn holds<T: Form>(values: impl Strategy<Value = T> + Clone) -> Held {
    let (example, golden) = T::pinned();
    let form = example.form();
    if form != golden || T::read(&golden).as_ref() != Some(&example) {
        let what = format!(
            "the pinned example does not give its golden bytes, or they do not read back as it\nexample: {example:?}\nits form:     {form:02x?}\ngolden bytes: {golden:02x?}"
        );
        return Err(Fault { harness: H7, what });
    }
    hold(H7, (values.clone(), values, any::<Index>(), any::<u8>()), |(a, b, at, byte)| {
        let form = a.form();
        claim(a == b || form != b.form(), "two different values share a form")?;
        claim(T::read(&form) == Some(a.clone()), "a form does not read back as its value")?;
        if !T::EXACT {
            return Ok(());
        }
        claim(a != b || form == b.form(), "one value has two forms")?;
        // Bytes near the form: one more byte, a cut, or one byte changed.
        let mut near = form.clone();
        match byte % 3 {
            0 => near.push(byte),
            1 => near.truncate(at.index(form.len().max(1))),
            _ if near.is_empty() => {}
            _ => near[at.index(form.len())] ^= byte | 1,
        }
        claim(T::read(&near).is_none_or(|read| read.form() == near), "bytes that are not a value's form were read as that value")
    })
}

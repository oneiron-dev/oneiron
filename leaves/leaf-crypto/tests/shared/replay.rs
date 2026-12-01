//! The one draw the test binaries replay fixed bytes with.

use leaf_crypto::{Error, Result};

/// A draw that hands out `bytes` in order and fails when they run out.
pub fn replay(bytes: &[u8]) -> impl FnMut(&mut [u8]) -> Result<()> + '_ {
    let mut rest = bytes;
    move |buf| {
        let (head, tail) = rest.split_at_checked(buf.len()).ok_or(Error::Rng)?;
        buf.copy_from_slice(head);
        rest = tail;
        Ok(())
    }
}

//! Deterministic test draws for both catalogue callbacks and rand_core callers.

use leaf_crypto::{Error, Result};
use rand_core::{TryCryptoRng, TryRng, UnwrapErr, utils::next_word_via_fill};

pub struct TestRng<F>(pub F);

impl<F: FnMut(&mut [u8]) -> Result<()>> TryRng for TestRng<F> {
    type Error = Error;

    fn try_next_u32(&mut self) -> Result<u32> {
        next_word_via_fill(self)
    }

    fn try_next_u64(&mut self) -> Result<u64> {
        next_word_via_fill(self)
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<()> {
        (self.0)(dst)
    }
}

impl<F: FnMut(&mut [u8]) -> Result<()>> TryCryptoRng for TestRng<F> {}

pub fn replay(mut bytes: &[u8]) -> impl FnMut(&mut [u8]) -> Result<()> + '_ {
    move |dst| {
        dst.copy_from_slice(bytes.split_off(..dst.len()).ok_or(Error::Rng)?);
        Ok(())
    }
}

pub fn slice_rng(bytes: &[u8]) -> impl rand_core::CryptoRng + '_ {
    UnwrapErr(TestRng(replay(bytes)))
}

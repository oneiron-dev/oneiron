//! The one guard of the crate's stack wipes. A wipe written after a call runs on a
//! return only; on this guard it also runs when a draw, a provider or a cipher
//! below it unwinds.

/// Wipes the stack below the frame that holds it when that frame ends, by a return
/// or by an unwind through it. The field is the wipe, `zeroize::zeroize_stack::<N>`
/// for the `N` bytes measured for the work; that work is called out of line from
/// the frame that holds the guard, so its frames lie where the wipe reaches. Best
/// effort, as every stack wipe: register copies and spills in the holding frame are
/// not reached.
pub(crate) struct WipeBelowOnDrop(pub(crate) fn());

impl Drop for WipeBelowOnDrop {
    fn drop(&mut self) {
        (self.0)();
    }
}

/// A generator for the unwind tests of the guard's holders: its first draw is one
/// fixed pattern, of which it leaves a copy in a frame of its own, 10 KB down (deeper
/// than the panic's own frames write), as a generator's block buffer may; its second
/// draw panics.
#[cfg(all(
    test,
    any(target_arch = "x86_64", target_arch = "aarch64"),
    any(target_os = "linux", target_os = "macos")
))]
pub(crate) mod fixture {
    #[derive(Default)]
    pub(crate) struct PanicsInItsSecondDraw(bool);

    /// The first 32 bytes of the first draw: what the generator leaves on the stack.
    pub(crate) fn first_draw() -> [u8; 32] {
        core::array::from_fn(|i| (i * 37 + 5) as u8)
    }

    #[inline(never)]
    fn leave_a_copy_deep(drawn: &[u8]) {
        let mut above = [0u8; 10 * 1024];
        std::hint::black_box(&mut above);
        leave_a_copy(drawn);
    }

    #[inline(never)]
    fn leave_a_copy(drawn: &[u8]) {
        let mut scratch = [0u8; 32];
        scratch.copy_from_slice(drawn);
        std::hint::black_box(&scratch);
    }

    impl rand_core::TryRng for PanicsInItsSecondDraw {
        type Error = core::convert::Infallible;

        fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
            let mut bytes = [0u8; 4];
            self.try_fill_bytes(&mut bytes)?;
            Ok(u32::from_le_bytes(bytes))
        }

        fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
            let mut bytes = [0u8; 8];
            self.try_fill_bytes(&mut bytes)?;
            Ok(u64::from_le_bytes(bytes))
        }

        fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Self::Error> {
            assert!(
                !std::mem::replace(&mut self.0, true),
                "the second draw unwinds"
            );
            let drawn = first_draw();
            dst.iter_mut().zip(drawn).for_each(|(to, from)| *to = from);
            leave_a_copy_deep(&drawn);
            Ok(())
        }
    }

    impl rand_core::TryCryptoRng for PanicsInItsSecondDraw {}
}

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

// Leave a copy 10 KiB below a draw, deeper than the panic's own frames.
#[cfg(all(
    test,
    any(target_arch = "x86_64", target_arch = "aarch64"),
    any(target_os = "linux", target_os = "macos")
))]
pub(crate) mod fixture {
    pub(crate) fn first_draw() -> [u8; 32] {
        core::array::from_fn(|i| (i * 37 + 5) as u8)
    }

    #[inline(never)]
    pub(crate) fn leave_a_copy_deep(drawn: &[u8]) {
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

    pub(crate) fn panic_on_second_draw() -> impl rand_core::TryCryptoRng {
        let mut drawn = false;
        crate::replay::TestRng(move |dst: &mut [u8]| {
            assert!(!drawn, "the second draw unwinds");
            drawn = true;
            let bytes = first_draw();
            dst.iter_mut().zip(bytes).for_each(|(to, from)| *to = from);
            leave_a_copy_deep(&bytes);
            Ok(())
        })
    }
}

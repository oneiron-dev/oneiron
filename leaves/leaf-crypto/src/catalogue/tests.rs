use crate::error::Result;
use crate::stack_probe;

/// A draw of one fixed pattern, so the test knows the drawn bytes.
fn pattern(buf: &mut [u8]) -> Result<()> {
    for (i, byte) in buf.iter_mut().enumerate() {
        *byte = (i * 31 + 7) as u8;
    }
    Ok(())
}

// HQC-5 draws its message, then its salt. Unwinding through the second draw
// must still wipe the first.
#[test]
fn a_draw_that_panics_in_a_rows_second_draw_leaves_no_draw_on_the_stack() {
    use crate::stack_wipe::fixture::{first_draw, panic_on_second_draw};
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let row = super::algorithm(super::AlgorithmId::HQC_5).expect("row");
    let keys = row.generate_key(&mut pattern).expect("key");
    let mut rng = panic_on_second_draw();
    let after = stack_probe::run(row.wipe.bytes + 64 * 1024, &mut || {
        let mut draw = super::draw_from(&mut rng);
        let sealing = || row.encapsulate(&keys.public_key, &mut draw).map(drop);
        assert!(
            catch_unwind(AssertUnwindSafe(sealing)).is_err(),
            "the draw unwinds"
        );
    });
    let left = after.depth_of(&first_draw());
    assert!(left.is_none(), "the first draw is left {left:?} bytes down");
}

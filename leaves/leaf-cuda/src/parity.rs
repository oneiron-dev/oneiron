//! The parity step of the proof on a card: one form's launch on one shape, judged against the reference on the rows
//! that form stored itself. Before the launch the loss buffer is filled with NaN, so a row the launch leaves alone (no
//! store, a store elsewhere, an early exit) reads NaN and fails, whatever the form before it or the card's memory left
//! there. [`launch_on_nan`] is that step and the one way to a [`Parity`]. The program of
//! `components/cuda-kernels/proof/on_a_card.sh` takes it for each form on each shape; a test takes it with rows on
//! the host for the buffer and a stand-in for the launch.

use crate::driver::Buffer;
use crate::refusal::Refusal;

/// Where a launch stores the loss of each row: a buffer on the card, or rows on the host that stand in for one.
pub trait LossRows {
    /// Copies `rows` in. `rows` has the buffer's length; rows of another length are refused.
    fn write(&mut self, rows: &[f32]) -> Result<(), Refusal>;

    /// Copies the rows out.
    fn read(&self) -> Result<Vec<f32>, Refusal>;
}

impl LossRows for Buffer<f32> {
    fn write(&mut self, rows: &[f32]) -> Result<(), Refusal> {
        Buffer::write(self, rows)
    }

    fn read(&self) -> Result<Vec<f32>, Refusal> {
        Buffer::read(self)
    }
}

impl LossRows for [f32] {
    fn write(&mut self, rows: &[f32]) -> Result<(), Refusal> {
        if rows.len() != self.len() {
            return Err(Refusal::Size {
                why: "a host slice of another length than the buffer",
            });
        }
        self.copy_from_slice(rows);
        Ok(())
    }

    fn read(&self) -> Result<Vec<f32>, Refusal> {
        Ok(self.to_vec())
    }
}

/// One form's parity on one shape: the rows it stored, against the reference. Only [`launch_on_nan`] makes one.
#[derive(Debug, Clone, Copy)]
pub struct Parity {
    worst: f32,
    held: bool,
}

impl Parity {
    /// The largest absolute difference of a row from the reference: NaN when a row is no number.
    pub fn worst(&self) -> f32 {
        self.worst
    }

    /// Whether every row is within the tolerance.
    pub fn held(&self) -> bool {
        self.held
    }

    /// The word the proof prints: `ok` or `FAILED`.
    pub fn verdict(&self) -> &'static str {
        if self.held { "ok" } else { "FAILED" }
    }
}

/// Fills `loss` with NaN, hands it to `launch`, then reads it back and compares each row with its row of
/// `reference`. `loss` holds one row per row of the reference: one of another length is refused when it is filled.
pub fn launch_on_nan<L: LossRows + ?Sized>(
    loss: &mut L,
    reference: &[f32],
    tolerance: f32,
    launch: impl FnOnce(&mut L) -> Result<(), Refusal>,
) -> Result<Parity, Refusal> {
    loss.write(&vec![f32::NAN; reference.len()])?;
    launch(loss)?;
    let worst = loss
        .read()?
        .iter()
        .zip(reference)
        .map(|(got, expected)| (got - expected).abs())
        .fold(0.0f32, |worst, diff| {
            if diff > worst || diff.is_nan() {
                diff
            } else {
                worst
            }
        });
    // A difference that is no number stays the worst and is a failure: it is not below the tolerance.
    Ok(Parity {
        worst,
        held: worst <= tolerance,
    })
}

//! A run of steps on whatever takes the list: a card or the CPU reference.

use crate::plan::{Launch, Moment, Plan};

/// Why a run stopped, in plain words.
pub type Fault = Box<dyn std::error::Error>;

/// What runs the list: it holds the list's buffers and takes its launches in order.
pub trait Stepper {
    /// Asks for one launch. On a card it returns when the launch is asked, not when it is done.
    fn launch(&mut self, launch: &Launch, moment: &Moment) -> Result<(), Fault>;
    /// Fills a buffer of f32 from the host. `values` has the buffer's length.
    fn write_floats(&mut self, buffer: usize, values: &[f32]) -> Result<(), Fault>;
    /// Fills a buffer of u32 from the host. `values` has the buffer's length.
    fn write_words(&mut self, buffer: usize, values: &[u32]) -> Result<(), Fault>;
    /// Copies a buffer of f32 to the host, after everything asked before is done.
    fn read_floats(&mut self, buffer: usize) -> Result<Vec<f32>, Fault>;
    /// Waits until everything asked is done.
    fn wait(&mut self) -> Result<(), Fault>;
}

/// One whole step: every launch of the list, in order.
pub fn step(on: &mut impl Stepper, plan: &Plan, moment: &Moment) -> Result<(), Fault> {
    for launch in &plan.launches {
        on.launch(launch, moment)?;
    }
    Ok(())
}

/// The forward pass and the loss alone on the moment's batch: nothing is updated.
pub fn forward(on: &mut impl Stepper, plan: &Plan, moment: &Moment) -> Result<(), Fault> {
    for launch in &plan.launches[..plan.forward] {
        on.launch(launch, moment)?;
    }
    Ok(())
}

/// The mean loss of the batch the last forward pass read, summed in fp64 on the host.
pub fn loss(on: &mut impl Stepper, plan: &Plan) -> Result<f64, Fault> {
    let rows = on.read_floats(plan.loss)?;
    Ok(rows.iter().map(|row| f64::from(*row)).sum::<f64>() / rows.len() as f64)
}

//! The profile of the step on a card: for each kernel the list launches, its launches a step and its share of the
//! step's time, by the card's own clock (CUDA events, through `leaf_cuda::Marks`). It says where a step's time
//! goes and judges nothing. `proof/on_a_card.sh profile` runs it with the card held alone, and states there how
//! its lines are read.

use std::time::Instant;

use crate::kernels::Kernel;
use crate::on_card::OnCard;
use crate::plan::{Moment, Plan};
use crate::run::{self, Fault, Stepper};

/// The spans of a profile, each of as many steps on batches of its own: warm, with no mark, marked.
pub const SPANS: usize = 3;

/// One line of a profile: one kernel the step launches.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub kernel: Kernel,
    /// Its launches in one step.
    pub launches: usize,
    /// What those launches take of one step, in milliseconds.
    pub milliseconds: f64,
    /// That as a share of the step's time, the time of all the step's launches: 0 to 1.
    pub share: f64,
}

impl Line {
    /// The line as the profile prints it.
    pub fn said(&self) -> String {
        format!(
            "profile {} launches a step {} share of the step's time {:.2} % ({:.4} ms a step, {:.2} us a launch)",
            self.kernel.name(),
            self.launches,
            self.share * 100.0,
            self.milliseconds,
            self.milliseconds * 1e3 / self.launches as f64
        )
    }
}

/// The lines of a profile, the largest share first: one for each kernel the list launches. `taken` is the time, in
/// milliseconds, of each launch of the list in the list's order, summed over `steps` steps.
pub fn lines(plan: &Plan, taken: &[f64], steps: usize) -> Vec<Line> {
    assert_eq!(taken.len(), plan.launches.len(), "a time for each launch");
    let whole: f64 = taken.iter().sum();
    let mut lines: Vec<Line> = plan
        .kernels()
        .into_iter()
        .map(|kernel| {
            let its = || {
                let launches = plan.launches.iter().zip(taken);
                launches.filter(move |(launch, _)| launch.kernel == kernel)
            };
            let time: f64 = its().map(|(_, time)| time).sum();
            Line {
                kernel,
                launches: its().count(),
                milliseconds: time / steps as f64,
                share: time / whole,
            }
        })
        .collect();
    // Kernels of one share stay in the order of their first launch.
    lines.sort_by(|left, right| right.share.total_cmp(&left.share));
    lines
}

/// What a profile measured on a card.
#[derive(Debug, Clone, PartialEq)]
pub struct Measured {
    /// The steps of each span.
    pub steps: usize,
    /// The card's own time of each launch of the list, in milliseconds, summed over the marked steps.
    pub launches: Vec<f64>,
    /// The host's clock over the marked steps, each taken alone, in seconds and summed: when a step's last launch
    /// was asked, and when the card was done with the step.
    pub marked_asked: f64,
    pub marked_done: f64,
    /// The host's clock over as many steps with no mark, back to back as a run takes them, in seconds: when the
    /// last launch was asked, and when the card was done.
    pub plain_asked: f64,
    pub plain_done: f64,
}

/// The three spans of a profile, `steps` steps each, on the batches `moment` gives the steps from 0: warm (not
/// timed), with no mark (the host's clock), marked (the card's clock, [`OnCard::marked`]).
pub fn measure(
    on: &mut OnCard<'_>,
    plan: &Plan,
    moment: impl Fn(usize) -> Moment,
    steps: usize,
) -> Result<Measured, Fault> {
    for step in 0..steps {
        run::step(on, plan, &moment(step))?;
    }
    on.wait()?;
    let started = Instant::now();
    for step in steps..2 * steps {
        run::step(on, plan, &moment(step))?;
    }
    let plain_asked = started.elapsed().as_secs_f64();
    on.wait()?;
    let mut measured = Measured {
        steps,
        launches: vec![0.0; plan.launches.len()],
        marked_asked: 0.0,
        marked_done: 0.0,
        plain_asked,
        plain_done: started.elapsed().as_secs_f64(),
    };
    for step in 2 * steps..SPANS * steps {
        let one = on.marked(plan, &moment(step))?;
        for (sum, launch) in measured.launches.iter_mut().zip(&one.launches) {
            *sum += f64::from(*launch);
        }
        measured.marked_asked += one.asked;
        measured.marked_done += one.done;
    }
    Ok(measured)
}

impl Measured {
    /// The two lines of the step: its time by the card's clock with the marks, and by the host's clock without.
    pub fn said(&self, plan: &Plan) -> [String; 2] {
        let a_step = |sum: f64| sum / self.steps as f64;
        [
            format!(
                "profile step: {} launches a step of {} kernels, {:.4} ms a step by the card's \
                 clock (CUDA events: one before the step and one after every launch, {} steps, \
                 each alone); the host had asked such a step after {:.4} ms and saw the card done \
                 after {:.4} ms",
                plan.launches.len(),
                plan.kernels().len(),
                a_step(self.launches.iter().sum()),
                self.steps,
                a_step(self.marked_asked * 1e3),
                a_step(self.marked_done * 1e3)
            ),
            format!(
                "profile step with no mark: {:.4} ms a step by the host's clock ({} steps back \
                 to back, as a run takes them); the host had asked them after {:.4} ms a step",
                a_step(self.plain_done * 1e3),
                self.steps,
                a_step(self.plain_asked * 1e3)
            ),
        ]
    }
}

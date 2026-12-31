//! The step on the CPU reference: the same list of launches, each run by its kernel's plain reference on buffers
//! that lie on the host. For proofs only; never timed.

use crate::kernels::Kind;
use crate::plan::{Fixed, Launch, Moment, Plan, Span};
use crate::reference::{self, Taken};
use crate::run::{Fault, Stepper};

/// The buffers of a list, on the host.
#[derive(Debug, Clone, PartialEq)]
pub struct Memory {
    pub floats: Vec<Vec<f32>>,
    pub words: Vec<Vec<u32>>,
}

impl Memory {
    /// Every buffer of the list, zeroed.
    pub fn of(plan: &Plan) -> Memory {
        Memory {
            floats: plan.floats.iter().map(|len| vec![0.0; *len]).collect(),
            words: plan.words.iter().map(|len| vec![0; *len]).collect(),
        }
    }

    pub fn floats_of(&self, span: Span) -> &[f32] {
        &self.floats[span.buffer][span.first..span.first + span.len]
    }

    pub fn words_of(&self, span: Span) -> &[u32] {
        &self.words[span.buffer][span.first..span.first + span.len]
    }

    /// The arguments of a launch at one step, taken from the buffers. What the kernel only stores is handed over
    /// poisoned (NaN, or the largest word), so that an element its reference leaves alone shows.
    pub fn taken(&self, launch: &Launch, moment: &Moment) -> Vec<Taken> {
        launch
            .arguments
            .iter()
            .zip(launch.kernel.parameters())
            .map(|(argument, kind)| match (argument.at(moment), kind) {
                (Fixed::Floats(span), Kind::FloatsOut(_)) => {
                    Taken::Floats(vec![f32::NAN; span.len])
                }
                (Fixed::Floats(span), _) => Taken::Floats(self.floats_of(span).to_vec()),
                (Fixed::NoFloats, _) => Taken::Floats(Vec::new()),
                (Fixed::Words(span), Kind::WordsOut) => Taken::Words(vec![u32::MAX; span.len]),
                (Fixed::Words(span), _) => Taken::Words(self.words_of(span).to_vec()),
                (Fixed::U32(number), _) => Taken::U32(number),
                (Fixed::F32(number), _) => Taken::F32(number),
            })
            .collect()
    }

    /// Runs one launch on the reference and stores what its kernel stores.
    pub fn run(&mut self, launch: &Launch, moment: &Moment) -> Result<(), String> {
        let mut taken = self.taken(launch, moment);
        reference::launch(launch.kernel, &mut taken)?;
        for ((argument, kind), taken) in launch
            .arguments
            .iter()
            .zip(launch.kernel.parameters())
            .zip(taken)
        {
            match (argument.at(moment), kind, taken) {
                (
                    Fixed::Floats(span),
                    Kind::FloatsOut(_) | Kind::FloatsUpdated,
                    Taken::Floats(stored),
                ) => {
                    self.floats[span.buffer][span.first..span.first + span.len]
                        .copy_from_slice(&stored);
                }
                (Fixed::Words(span), Kind::WordsOut, Taken::Words(stored)) => {
                    self.words[span.buffer][span.first..span.first + span.len]
                        .copy_from_slice(&stored);
                }
                _ => {}
            }
        }
        Ok(())
    }
}

impl Stepper for Memory {
    fn launch(&mut self, launch: &Launch, moment: &Moment) -> Result<(), Fault> {
        Ok(self.run(launch, moment)?)
    }

    fn write_floats(&mut self, buffer: usize, values: &[f32]) -> Result<(), Fault> {
        if self.floats[buffer].len() != values.len() {
            return Err("values of another length than their buffer".into());
        }
        self.floats[buffer].copy_from_slice(values);
        Ok(())
    }

    fn write_words(&mut self, buffer: usize, values: &[u32]) -> Result<(), Fault> {
        if self.words[buffer].len() != values.len() {
            return Err("words of another length than their buffer".into());
        }
        self.words[buffer].copy_from_slice(values);
        Ok(())
    }

    fn read_floats(&mut self, buffer: usize) -> Result<Vec<f32>, Fault> {
        Ok(self.floats[buffer].clone())
    }

    fn wait(&mut self) -> Result<(), Fault> {
        Ok(())
    }
}

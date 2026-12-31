//! Planted inputs: the same numbers on every run, for the proofs. The card proof plants every input of every launch
//! of a list and holds what each kept kernel stores against what its CPU reference stores of the same inputs.

use crate::kernels::{Kernel, Kind};
use crate::plan::{Fixed, Launch, Moment, Plan};
use crate::reference::Taken;

/// The planted numbers lie in [-AMPLITUDE, AMPLITUDE]: the card proof's tolerances are stated for this bound.
pub const AMPLITUDE: f32 = 0.25;
/// The optimizer's second moment is planted in [SECOND_FLOOR, AMPLITUDE]: it is a mean of squares, and the step
/// divides by its root.
pub const SECOND_FLOOR: f32 = 0.01;

/// A stream of planted numbers that follows from its seed alone.
pub struct Stream(u64);

impl Stream {
    pub fn new(seed: u64) -> Stream {
        Stream(seed)
    }

    /// The next 24 bits.
    pub fn bits(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 40) as u32
    }

    /// The next number in [0, 1).
    pub fn unit(&mut self) -> f32 {
        self.bits() as f32 / 16_777_216.0
    }

    /// `count` numbers in [low, high].
    pub fn floats(&mut self, count: usize, low: f32, high: f32) -> Vec<f32> {
        (0..count)
            .map(|_| low + (high - low) * self.unit())
            .collect()
    }

    /// `count` whole numbers under `under`.
    pub fn words(&mut self, count: usize, under: usize) -> Vec<u32> {
        (0..count)
            .map(|_| self.bits() % under.max(1) as u32)
            .collect()
    }

    /// The next standard normal number (Box and Muller's).
    pub fn normal(&mut self) -> f32 {
        let (one, two) = (f64::from(self.unit()), f64::from(self.unit()));
        ((-2.0 * (1.0 - one).ln()).sqrt() * (2.0 * std::f64::consts::PI * two).cos()) as f32
    }
}

/// One planted launch: the kernel, a name for the sizes it runs on, and its arguments on the host. What the kernel
/// only stores is poisoned (NaN, or the largest word).
#[derive(Debug, Clone, PartialEq)]
pub struct Case {
    pub kernel: Kernel,
    pub shape: String,
    pub threads: usize,
    pub arguments: Vec<Taken>,
}

/// One case for each launch of the list that differs from the others in its kernel or its sizes: every input
/// planted, the numbers of the launch as the moment fixes them.
pub fn cases(plan: &Plan, moment: &Moment, tag: &str) -> Vec<Case> {
    let mut cases: Vec<Case> = Vec::new();
    for (index, launch) in plan.launches.iter().enumerate() {
        let case = case(plan, launch, moment, tag, index as u64);
        if !cases
            .iter()
            .any(|known| known.kernel == case.kernel && known.shape == case.shape)
        {
            cases.push(case);
        }
    }
    cases
}

fn case(plan: &Plan, launch: &Launch, moment: &Moment, tag: &str, seed: u64) -> Case {
    let sizes = &plan.sizes;
    let fixed: Vec<Fixed> = launch
        .arguments
        .iter()
        .map(|argument| argument.at(moment))
        .collect();
    let mut stream = Stream::new(0x5eed_0000 + seed);
    let mut shape = String::from(tag);
    let mut arguments = Vec::new();
    for (place, (fixed, kind)) in fixed.iter().zip(launch.kernel.parameters()).enumerate() {
        let taken = match (*fixed, kind) {
            (Fixed::Floats(span), Kind::FloatsOut(_)) => Taken::Floats(vec![f32::NAN; span.len]),
            (Fixed::Floats(span), Kind::FloatsUpdated)
                if launch.kernel == Kernel::AdamwStep && place == 3 =>
            {
                Taken::Floats(stream.floats(span.len, SECOND_FLOOR, AMPLITUDE))
            }
            (Fixed::Floats(span), _) => {
                Taken::Floats(stream.floats(span.len, -AMPLITUDE, AMPLITUDE))
            }
            (Fixed::NoFloats, _) => Taken::Floats(Vec::new()),
            (Fixed::Words(span), Kind::WordsOut) => Taken::Words(vec![u32::MAX; span.len]),
            // The words a kernel reads: tokens under the vocabulary, or window starts that leave a whole window
            // and its next token in the tokens.
            (Fixed::Words(span), _) => {
                let under = match (launch.kernel, place) {
                    (Kernel::TakeWindows, 1) => plan.words[plan.tokens] - sizes.context,
                    _ => sizes.vocabulary,
                };
                Taken::Words(stream.words(span.len, under))
            }
            (Fixed::U32(number), _) => Taken::U32(number),
            (Fixed::F32(number), _) => Taken::F32(number),
        };
        match &taken {
            Taken::Floats(values) => shape.push_str(&format!(".{}", values.len())),
            Taken::Words(values) => shape.push_str(&format!(".{}", values.len())),
            Taken::U32(number) if launch.kernel != Kernel::DropoutForward => {
                shape.push_str(&format!(".{number}"));
            }
            _ => {}
        }
        arguments.push(taken);
    }
    Case {
        kernel: launch.kernel,
        shape,
        threads: launch.threads,
        arguments,
    }
}

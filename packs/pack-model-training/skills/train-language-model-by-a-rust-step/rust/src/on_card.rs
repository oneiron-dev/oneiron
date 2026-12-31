//! The step on a card: the kept built kernels, loaded through the tree's one host crate for CUDA, and the list's
//! launches asked on one stream. No compiler runs here: a module is bytes read from a file, and the driver turns
//! PTX text into machine code when it loads it, which is before any timed span.

use std::path::Path;
use std::time::Instant;

use leaf_cuda::{Arch, Arg, Buffer, Card, Function, Loaded, Module, Shape, Stream, parity};

use crate::kernels::{Direction, Kernel, Kind, Remade};
use crate::plan::{Fixed, Launch, Moment, Plan};
use crate::planted::Case;
use crate::reference::{self, Taken};
use crate::run::{Fault, Stepper};

/// The threads of one block of every launch. A launch asks for as many blocks as hold its threads.
pub const BLOCK: u32 = 128;

/// The shape of a launch of that many threads: blocks of [`BLOCK`] threads in a row. It asks for no shared memory:
/// no kernel of the step takes any, and a remade form that holds a tile in it declares it in its own module.
pub fn shape_of(threads: usize) -> Shape {
    Shape {
        grid: [threads.div_ceil(BLOCK as usize).max(1) as u32, 1, 1],
        block: [BLOCK, 1, 1],
        shared_bytes: 0,
    }
}

/// How one module was loaded.
#[derive(Debug, Clone, PartialEq)]
pub struct Load {
    pub kernel: Kernel,
    /// The remade form that was loaded in the kernel's place, when one was.
    pub remade: Option<Remade>,
    /// PTX text (the driver compiles it at load) or a cubin.
    pub text: bool,
    pub seconds: f64,
}

/// The kept built module of every kernel, loaded on a card.
pub struct Modules {
    loaded: Vec<Loaded>,
    pub loads: Vec<Load>,
}

impl Modules {
    /// Loads `<folder>/<kernel>.rust.sm_89.ptx` for every kernel, and says how long each load took. A kernel that
    /// has a form among `remade` is loaded from that form's kept file in the place of its own.
    pub fn load(card: &Card, folder: &Path, remade: &[Remade]) -> Result<Modules, Fault> {
        let (mut loaded, mut loads) = (Vec::new(), Vec::new());
        for kernel in Kernel::ALL {
            let form = remade.iter().copied().find(|form| form.kernel() == kernel);
            let path = folder.join(form.map_or_else(|| kernel.kept_file(), Remade::kept_file));
            let bytes = std::fs::read(&path).map_err(|why| format!("{}: {why}", path.display()))?;
            let module = Module::new(&bytes, Arch::SM_89)
                .map_err(|why| format!("{}: {why}", path.display()))?;
            let started = Instant::now();
            let module_on_card = card
                .load(&module)
                .map_err(|why| format!("{}: {why}", path.display()))?;
            loads.push(Load {
                kernel,
                remade: form,
                text: module.is_text(),
                seconds: started.elapsed().as_secs_f64(),
            });
            loaded.push(module_on_card);
        }
        Ok(Modules { loaded, loads })
    }

    /// The entry of every kernel, in the order of [`Kernel::ALL`]. A kernel whose entry does not take the
    /// parameters the list hands it is refused here, before any launch.
    pub fn functions(&self) -> Result<Vec<Function<'_>>, Fault> {
        let mut functions = Vec::new();
        for (kernel, loaded) in Kernel::ALL.into_iter().zip(&self.loaded) {
            let function = loaded.function(kernel.name())?;
            let sizes: Vec<usize> = kernel
                .declared()
                .iter()
                .map(|declared| if *declared == ".u64" { 8 } else { 4 })
                .collect();
            if function.parameter_sizes() != sizes {
                return Err(format!(
                    "the kept {} takes parameters of {:?} bytes, the step hands it {:?}",
                    kernel.name(),
                    function.parameter_sizes(),
                    sizes
                )
                .into());
            }
            functions.push(function);
        }
        Ok(functions)
    }
}

/// What one marked step took ([`OnCard::marked`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Marked {
    /// The card's own time of each launch of the list, in milliseconds: from the mark before the launch to the
    /// mark after it. The card stamps a mark when it has done all the stream was asked before it, so the times of
    /// a step's launches add up to the card's time for the step, and a launch's time holds the kernel's work and,
    /// when the host asked for the launch later than the card was free, the card's wait for it.
    pub launches: Vec<f32>,
    /// The host's clock from before the step's first mark, in seconds: when the step's last launch and mark were
    /// asked, and when the card was done.
    pub asked: f64,
    pub done: f64,
}

/// The list's buffers on a card, and the stream its launches are asked on.
pub struct OnCard<'m> {
    functions: Vec<Function<'m>>,
    stream: Stream,
    floats: Vec<Buffer<f32>>,
    words: Vec<Buffer<u32>>,
}

impl<'m> OnCard<'m> {
    pub fn new(card: &Card, modules: &'m Modules, plan: &Plan) -> Result<OnCard<'m>, Fault> {
        let mut on = OnCard {
            functions: modules.functions()?,
            stream: card.stream()?,
            floats: Vec::new(),
            words: Vec::new(),
        };
        for len in &plan.floats {
            on.floats.push(card.buffer_of(&vec![0.0f32; *len])?);
        }
        for len in &plan.words {
            on.words.push(card.buffer_of(&vec![0u32; *len])?);
        }
        Ok(on)
    }

    /// One step ALONE, for the profile: the stream done before it, a mark of the card's own clock (a CUDA event,
    /// `leaf_cuda::Marks`) before its first launch and one after every launch, all on the list's one stream.
    pub fn marked(&self, plan: &Plan, moment: &Moment) -> Result<Marked, Fault> {
        self.stream.wait()?;
        let mut marks = self.stream.marks(plan.launches.len() + 1)?;
        let started = Instant::now();
        marks.set()?;
        for launch in &plan.launches {
            self.ask(launch, moment)?;
            marks.set()?;
        }
        let asked = started.elapsed().as_secs_f64();
        self.stream.wait()?;
        let done = started.elapsed().as_secs_f64();
        Ok(Marked {
            launches: marks.apart()?,
            asked,
            done,
        })
    }

    /// Asks for one launch of the list on the stream.
    fn ask(&self, launch: &Launch, moment: &Moment) -> Result<(), Fault> {
        let mut arguments: Vec<Arg<'_>> = Vec::with_capacity(2 * launch.arguments.len());
        for argument in &launch.arguments {
            match argument.at(moment) {
                Fixed::Floats(span) => {
                    arguments.extend(self.floats[span.buffer].part(span.first, span.len)?);
                }
                // An empty slice: no element of a buffer that stands.
                Fixed::NoFloats => arguments.extend(self.floats[0].part(0, 0)?),
                Fixed::Words(span) => {
                    arguments.extend(self.words[span.buffer].part(span.first, span.len)?);
                }
                Fixed::U32(number) => arguments.push(Arg::u32(number)),
                Fixed::F32(number) => arguments.push(Arg::f32(number)),
            }
        }
        let function = &self.functions[launch.kernel as usize];
        function.launch(&self.stream, shape_of(launch.threads), &arguments)?;
        Ok(())
    }
}

impl Stepper for OnCard<'_> {
    fn launch(&mut self, launch: &Launch, moment: &Moment) -> Result<(), Fault> {
        self.ask(launch, moment)
    }

    fn write_floats(&mut self, buffer: usize, values: &[f32]) -> Result<(), Fault> {
        Ok(self.floats[buffer].write(values)?)
    }

    fn write_words(&mut self, buffer: usize, values: &[u32]) -> Result<(), Fault> {
        Ok(self.words[buffer].write(values)?)
    }

    fn read_floats(&mut self, buffer: usize) -> Result<Vec<f32>, Fault> {
        Ok(self.floats[buffer].read()?)
    }

    fn wait(&mut self) -> Result<(), Fault> {
        Ok(self.stream.wait()?)
    }
}

/// One output of one planted launch, held against the CPU reference.
#[derive(Debug, Clone, PartialEq)]
pub struct Judged {
    pub kernel: Kernel,
    pub direction: Direction,
    pub shape: String,
    /// The largest absolute difference from the reference (for words: how many differ). NaN when an element the
    /// kernel should have stored is no number.
    pub worst: f32,
    pub held: bool,
}

/// One argument of a planted launch on the card.
enum Held {
    Floats(Buffer<f32>),
    Words(Buffer<u32>),
    Number(Arg<'static>),
}

/// The launch of a planted case, with `judged` (a buffer taken out of its place in `held`) in the place `at`.
fn launch_case(
    function: &Function<'_>,
    stream: &Stream,
    case: &Case,
    held: &[Option<Held>],
    at: usize,
    judged: &Buffer<f32>,
    empty: &Buffer<f32>,
) -> Result<(), leaf_cuda::Refusal> {
    let mut arguments: Vec<Arg<'_>> = Vec::new();
    for (place, (slot, taken)) in held.iter().zip(&case.arguments).enumerate() {
        match (slot, taken) {
            _ if place == at => arguments.extend(judged.slice()),
            (Some(Held::Floats(buffer)), _) => arguments.extend(buffer.slice()),
            (Some(Held::Words(buffer)), _) => arguments.extend(buffer.slice()),
            (Some(Held::Number(number)), _) => arguments.push(*number),
            (None, _) => arguments.extend(empty.part(0, 0)?),
        }
    }
    function.launch(stream, shape_of(case.threads), &arguments)?;
    stream.wait()
}

/// Holds one kept kernel against its CPU reference on one planted case. Every slice the kernel only stores is
/// filled with NaN before the launch (`leaf_cuda::parity::launch_on_nan`, one launch for each such slice), so an
/// element the launch leaves alone fails. A slice the kernel updates in place holds its planted numbers before the
/// launch and is read back after it; a slice of words is filled with the largest word and must come back equal.
pub fn judge(
    card: &Card,
    stream: &Stream,
    function: &Function<'_>,
    case: &Case,
    tolerance: impl Fn(Direction) -> Result<f32, Fault>,
) -> Result<Vec<Judged>, Fault> {
    let mut expected = case.arguments.clone();
    reference::launch(case.kernel, &mut expected)?;
    let empty = card.buffer_of(&[0.0f32])?;
    let mut held: Vec<Option<Held>> = Vec::new();
    for taken in &case.arguments {
        held.push(match taken {
            Taken::Floats(values) if values.is_empty() => None,
            Taken::Floats(values) => Some(Held::Floats(card.buffer_of(values)?)),
            Taken::Words(values) => Some(Held::Words(card.buffer_of(values)?)),
            Taken::U32(number) => Some(Held::Number(Arg::u32(*number))),
            Taken::F32(number) => Some(Held::Number(Arg::f32(*number))),
        });
    }
    let mut judged = Vec::new();
    let mut told = |direction: Direction, worst: f32, within: bool| {
        judged.push(Judged {
            kernel: case.kernel,
            direction,
            shape: case.shape.clone(),
            worst,
            held: within,
        });
    };
    for (place, kind) in case.kernel.parameters().iter().enumerate() {
        match (kind, &expected[place]) {
            (Kind::FloatsOut(direction), Taken::Floats(reference)) => {
                let Some(Held::Floats(mut buffer)) = held[place].take() else {
                    return Err("an output that is no buffer of f32".into());
                };
                let found = parity::launch_on_nan(
                    &mut buffer,
                    reference,
                    tolerance(*direction)?,
                    |buffer| launch_case(function, stream, case, &held, place, buffer, &empty),
                )?;
                told(*direction, found.worst(), found.held());
                held[place] = Some(Held::Floats(buffer));
            }
            (Kind::WordsOut, Taken::Words(reference)) => {
                if let Some(Held::Words(buffer)) = &mut held[place] {
                    buffer.write(&vec![u32::MAX; reference.len()])?;
                }
                launch_case(function, stream, case, &held, usize::MAX, &empty, &empty)?;
                let Some(Held::Words(buffer)) = &held[place] else {
                    return Err("an output that is no buffer of u32".into());
                };
                let differ = buffer
                    .read()?
                    .iter()
                    .zip(reference)
                    .filter(|(got, expected)| got != expected)
                    .count();
                told(Direction::Forward, differ as f32, differ == 0);
            }
            _ => {}
        }
    }
    // What the kernel updates in place: one launch from the planted numbers, then each such slice read back.
    let updated: Vec<usize> = (0..case.arguments.len())
        .filter(|place| case.kernel.parameters()[*place] == Kind::FloatsUpdated)
        .collect();
    if !updated.is_empty() {
        for place in 0..case.arguments.len() {
            if let (Some(Held::Floats(buffer)), Taken::Floats(planted)) =
                (&mut held[place], &case.arguments[place])
            {
                buffer.write(planted)?;
            }
        }
        launch_case(function, stream, case, &held, usize::MAX, &empty, &empty)?;
        let limit = tolerance(Direction::Forward)?;
        let mut worst = 0.0f32;
        for place in updated {
            let (Some(Held::Floats(buffer)), Taken::Floats(reference)) =
                (&held[place], &expected[place])
            else {
                return Err("an updated slice that is no buffer of f32".into());
            };
            for (got, expected) in buffer.read()?.iter().zip(reference) {
                let apart = (got - expected).abs();
                if apart > worst || apart.is_nan() {
                    worst = apart;
                }
            }
        }
        told(Direction::Forward, worst, worst <= limit);
    }
    Ok(judged)
}

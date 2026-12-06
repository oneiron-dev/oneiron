//! The fence inside the program: this pack's OWN interpreter of its own guest format ([`GuestProgram`]), the plan's
//! "Now" part. It is NOT the old Wasm or JavaScript fence (`AR/wasmtime_runtime/mod.rs`, `AR/quickjs.rs`): those, and
//! the small machine and the container, are the strong fences of the host's process join (J5). The rules it keeps of
//! the old fence inside the program (`AR/wasmtime_boundary.rs`): only the imports a guest names are linked, and the
//! load refuses a guest that asks another; there is no file, network, clock, random number or environment import
//! (the guest reaches nothing but its imports); a fresh guest for each START; a step is bounded by fuel (the
//! runner's) and the guest's bytes by a memory budget. A step that runs out of fuel stops between two ops, never
//! inside an import, and ENDS the guest: there is no safe point to resume from (old FIX 7703 kept the step), so an
//! import answered before it stays answered once and the guest runs no further.
//!
//! FAIL CLOSED in this build: the host hands this fence the guest bytes and the input only. The START's origin and
//! the Owner's keys that must refuse foreign code here (`sandbox.foreign.fence`, `sandbox.unproven_fence`, the
//! payment key) never reach it (needs SBX-N2, SBX-N3), so [`InProgram`]'s load as a fence refuses EVERY guest with
//! `sandbox.fence_not_admitted_here`: no guest runs in the engine's process on a default that must refuse it. The
//! interpreter itself stands, proved by this crate's unit and property tests, for the day the core hands it those.

#![allow(dead_code, reason = "the interpreter's own load is reached by this crate's tests only, until SBX-N2 and SBX-N3")]

use crate::forms::{GuestProgram, MAX_FRAME_BYTES, Op};
use crate::words;
use core_pack_api::base::register::Name;
use core_pack_api::runner::{GuestStep, ImportAnswer, InProgramFence, InProgramGuest};

/// The memory budget of one guest by default: the old `ComponentBudget.memory_bytes` (64 MiB).
pub const DEFAULT_MEMORY_BYTES: u64 = 64 * 1024 * 1024;

/// The interpreter. It holds no guest and no state: each load makes a fresh guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InProgram {
    memory_bytes: u64,
}

impl Default for InProgram {
    fn default() -> InProgram {
        InProgram { memory_bytes: DEFAULT_MEMORY_BYTES }
    }
}

impl InProgram {
    /// An interpreter whose guests hold at most `memory_bytes` bytes on their stack.
    pub fn with_memory_bytes(memory_bytes: u64) -> InProgram {
        InProgram { memory_bytes }
    }
}

/// The fuel of putting `len` bytes on the stack: one unit per KiB begun.
fn fuel_of_bytes(len: usize) -> u64 {
    (len as u64).div_ceil(1024)
}

/// Spends `cost` units; false (and nothing spent) when fewer are left.
fn spend(fuel: &mut u64, cost: u64) -> bool {
    if *fuel < cost {
        *fuel = 0;
        return false;
    }
    *fuel -= cost;
    true
}

impl InProgramFence for InProgram {
    /// Refuses every guest, reading nothing of it and spending no fuel: see the module's FAIL CLOSED.
    fn load(&self, _code: &[u8], _input: &[u8], _fuel: &mut u64) -> Result<Box<dyn InProgramGuest>, Name> {
        Err(words::FENCE_NOT_ADMITTED_HERE)
    }
}

impl InProgram {
    /// The interpreter's own load, which no host reaches: the program read and linked ([`GuestProgram::read`]), one
    /// unit of fuel per op and per KiB of code.
    pub(crate) fn load_guest(&self, code: &[u8], input: &[u8], fuel: &mut u64) -> Result<Box<dyn InProgramGuest>, Name> {
        let program = GuestProgram::read(code)?;
        let cost = (program.ops.len() as u64).saturating_add(fuel_of_bytes(code.len()));
        if !spend(fuel, cost) {
            // The load is part of the first step: no fuel left for it ends the guest before it runs an op.
            return Err(words::FUEL_SPENT_AT_LOAD);
        }
        if input.len() as u64 > self.memory_bytes {
            return Err(words::MEMORY_BUDGET_SPENT);
        }
        Ok(Box::new(Guest { ops: program.ops, input: input.to_vec(), next: 0, stack: Vec::new(), held: input.len() as u64, memory_bytes: self.memory_bytes, state: State::Running }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Running,
    WaitingOnImport,
    Ended,
}

struct Guest {
    ops: Vec<Op>,
    input: Vec<u8>,
    /// The next op to run.
    next: usize,
    stack: Vec<Vec<u8>>,
    /// The guest's data: its input, held once, and the bytes on its stack (its code is bounded by the program's bound).
    held: u64,
    memory_bytes: u64,
    state: State,
}

impl Guest {
    fn end(&mut self, step: GuestStep) -> GuestStep {
        self.state = State::Ended;
        self.stack.clear();
        self.held = 0;
        step
    }

    fn trap(&mut self, word: Name) -> GuestStep {
        self.end(GuestStep::Trapped { word })
    }

    fn put(&mut self, bytes: Vec<u8>) -> Result<(), Name> {
        let held = self.held.saturating_add(bytes.len() as u64);
        if held > self.memory_bytes {
            return Err(words::MEMORY_BUDGET_SPENT);
        }
        self.held = held;
        self.stack.push(bytes);
        Ok(())
    }

    fn take(&mut self) -> Result<Vec<u8>, Name> {
        let bytes = self.stack.pop().ok_or(words::STACK_EMPTY)?;
        self.held -= bytes.len() as u64;
        Ok(bytes)
    }

    /// Runs one op. `Ok(None)`: go on; `Ok(Some(step))`: the step ends there.
    fn run_op(&mut self, fuel: &mut u64) -> Result<Option<GuestStep>, Name> {
        // The fuel is checked on the op in place: an op past the fuel is never copied (a `Bytes` can be as large as
        // the program's bound).
        let Some(op) = self.ops.get(self.next) else { return Err(words::ENDED_WITHOUT_OUTPUT) };
        let cost = 1 + match op {
            Op::Input => fuel_of_bytes(self.input.len()),
            Op::Bytes(bytes) => fuel_of_bytes(bytes.len()),
            Op::Concat => self.stack.iter().rev().take(2).map(|bytes| fuel_of_bytes(bytes.len())).sum(),
            Op::Import(_) | Op::Done => 0,
        };
        if !spend(fuel, cost) {
            // Out of fuel between two ops: the op did not run and is the next one.
            return Ok(Some(GuestStep::OutOfFuel));
        }
        // The memory budget too is checked before the copy (`put` checks it again for every value it keeps).
        let grows = match op {
            Op::Input => self.input.len(),
            Op::Bytes(bytes) => bytes.len(),
            Op::Concat | Op::Import(_) | Op::Done => 0,
        };
        if self.held.saturating_add(grows as u64) > self.memory_bytes {
            return Err(words::MEMORY_BUDGET_SPENT);
        }
        let op = op.clone();
        self.next += 1;
        match op {
            Op::Input => self.put(self.input.clone())?,
            Op::Bytes(bytes) => self.put(bytes)?,
            Op::Concat => {
                let b = self.take()?;
                let mut a = self.take()?;
                a.extend_from_slice(&b);
                self.put(a)?;
            }
            Op::Import(import) => {
                let args = self.take()?;
                if args.len() > MAX_FRAME_BYTES {
                    return Err(words::FRAME_TOO_LARGE);
                }
                self.state = State::WaitingOnImport;
                return Ok(Some(GuestStep::Import { import, args }));
            }
            Op::Done => {
                let output = self.take()?;
                if output.len() > MAX_FRAME_BYTES {
                    return Err(words::FRAME_TOO_LARGE);
                }
                return Ok(Some(self.end(GuestStep::Done { output })));
            }
        }
        Ok(None)
    }
}

impl InProgramGuest for Guest {
    fn step(&mut self, answer: Option<ImportAnswer>, fuel: &mut u64) -> GuestStep {
        match (self.state, answer) {
            (State::Ended, _) => return GuestStep::Trapped { word: words::GUEST_ENDED },
            (State::Running, None) => {}
            (State::WaitingOnImport, Some(ImportAnswer::Answered { output })) => {
                self.state = State::Running;
                if let Err(word) = self.put(output) {
                    return self.trap(word);
                }
            }
            // A refused import, or one done whose answer is not at hand: the guest has no branch, it ends with the
            // caller's word (never an empty output in its place).
            (State::WaitingOnImport, Some(ImportAnswer::Refused { word } | ImportAnswer::DoneNotAtHand { word })) => return self.trap(word),
            (State::Running, Some(_)) | (State::WaitingOnImport, None) => return self.trap(words::ANSWER_NOT_ASKED),
        }
        loop {
            match self.run_op(fuel) {
                Ok(None) => continue,
                Ok(Some(GuestStep::OutOfFuel)) => return self.end(GuestStep::OutOfFuel),
                Ok(Some(step)) => return step,
                Err(word) => return self.trap(word),
            }
        }
    }
}

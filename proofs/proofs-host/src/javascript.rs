//! Code Mode's JavaScript in this process: the base host's QuickJS fence (`host_node::fenced_js::QuickJs`) over the
//! core's forms, each step of a guest bounded by the fuel a test names ([`fence`], [`crate::Build::with_javascript`]).
//! The runner a [`crate::Vault`] opens with bounds a step by 100,000 units, too few for QuickJS to start; a guest of
//! this fence takes the test's own bound at its load and at every step, so a program that never ends is stopped at it
//! (`GuestStep::OutOfFuel`) and the run it is in ends without an answer.

use core_pack_api::base::register::Name;
use core_pack_api::runner::{GuestStep, ImportAnswer, InProgramFence, InProgramGuest, TrapText};
use host_node::fenced_js::QuickJs;
use host_node::forms::Forms;
use std::sync::Arc;

/// The fence, each step of a guest of it bounded by `fuel` units.
pub fn fence(fuel: u64) -> Arc<dyn InProgramFence> {
    let core = core_gate::tables::core_decl().expect("the core's declaration of this build");
    let forms = Arc::new(Forms::of(&core, &[], &[]));
    let shown = forms.clone();
    let quickjs = QuickJs::fence(
        forms,
        Arc::new(move |verb, bytes| shown.model_output(verb, bytes)),
    );
    // The first load builds the interpreter: here, and not in the time the vault gives a step.
    quickjs
        .load(b"", b"", &mut 0)
        .expect("this build's JavaScript fence loads");
    Arc::new(Bounded { quickjs, fuel })
}

/// Start a Code Mode guest with an act's clock and seed, as the Gate does at START.
pub fn guest(code: &str) -> Box<dyn InProgramGuest> {
    use core_pack_api::runner::{RunValues, with_run_values};

    let mut fuel = core_machine::CODE_GUEST_BUDGET_DEFAULT as u64;
    let js = fence(fuel);
    let values = RunValues {
        unix_ms: 0,
        seed: [1; 32],
    };
    with_run_values(values, || js.load(code.as_bytes(), b"", &mut fuel)).unwrap()
}

struct Bounded {
    quickjs: Arc<dyn InProgramFence>,
    fuel: u64,
}

struct Guest {
    guest: Box<dyn InProgramGuest>,
    fuel: u64,
}

impl InProgramFence for Bounded {
    fn load(
        &self,
        code: &[u8],
        input: &[u8],
        _: &mut u64,
    ) -> Result<Box<dyn InProgramGuest>, Name> {
        let mut fuel = self.fuel;
        let guest = self.quickjs.load(code, input, &mut fuel)?;
        Ok(Box::new(Guest {
            guest,
            fuel: self.fuel,
        }))
    }
}

impl InProgramGuest for Guest {
    fn step(&mut self, answer: Option<ImportAnswer>, _: &mut u64) -> GuestStep {
        let mut fuel = self.fuel;
        self.guest.step(answer, &mut fuel)
    }

    fn trap_text(&mut self) -> Option<TrapText> {
        self.guest.trap_text()
    }
}

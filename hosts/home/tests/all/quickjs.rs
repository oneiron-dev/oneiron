use core_pack_api::base::register::Name;
use core_pack_api::runner::{GuestStep, ImportAnswer, InProgramFence, InProgramGuest, TrapText};
use host_node::fenced_js::QuickJs;
use host_node::forms::Forms;
use std::sync::Arc;

// The test host's per-step allowance is smaller than the interpreter startup cost.
// These fixtures exercise real guest calls. The budget tests use the normal runner.
struct Fence(Arc<dyn InProgramFence>);
struct Guest(Box<dyn InProgramGuest>);

impl InProgramFence for Fence {
    fn load(
        &self,
        code: &[u8],
        input: &[u8],
        fuel: &mut u64,
    ) -> Result<Box<dyn InProgramGuest>, Name> {
        Ok(Box::new(Guest(self.0.load(code, input, fuel)?)))
    }
}

impl InProgramGuest for Guest {
    fn step(&mut self, answer: Option<ImportAnswer>, _: &mut u64) -> GuestStep {
        let mut fuel = u64::MAX;
        self.0.step(answer, &mut fuel)
    }

    fn trap_text(&mut self) -> Option<TrapText> {
        self.0.trap_text()
    }
}

pub fn fence(forms: Forms) -> Arc<dyn InProgramFence> {
    let forms = Arc::new(forms);
    let shown = forms.clone();
    let fence = QuickJs::fence(
        forms,
        Arc::new(move |verb, bytes| shown.model_output(verb, bytes)),
    );
    fence.load(b"", b"", &mut 0).unwrap();
    Arc::new(Fence(fence))
}

//! The program `oneiron` as it stood for the Dreamer before it paged a long pass (dreamer 0.4.0): the same packs linked,
//! the Dreamer's declaration the one of that build (tools/m2/dreamer_before_pages.declaration.hex) and its body compiled
//! under that pin. It is the check's OLD program (tools/m2/pack_upgrade.sh): it makes the check's own vault and installs
//! the Dreamer there under its old declaration; the head's `oneiron` then opens that vault, as an upgrade in place does.
//! Built as an example, never shipped.

#[path = "../src/linked.rs"]
mod linked;

use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, FarAnswer, HookOutcome, HookPoint, LookUpVerdict, Pin, TestRun};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use host_node::program::Linked;
use std::sync::Arc;

const BEFORE: &str = include_str!("../../../tools/m2/dreamer_before_pages.declaration.hex");

/// The Dreamer's body of this build, answering to the old pin.
struct Before {
    pin: Pin,
    body: pack_dreamer::Dreamer,
}

impl CompiledBody for Before {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        self.body.call(name, cx, view, input, core)
    }
    fn hook(&self, hook: &Name, cx: &ActContext, view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        self.body.hook(hook, cx, view, point)
    }
    fn test_run(&self) -> TestRun {
        self.body.test_run()
    }
    fn read_look_up(&self, operation: &Name, answer: &FarAnswer) -> LookUpVerdict {
        self.body.read_look_up(operation, answer)
    }
    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        self.body.reads_input(verb, input)
    }
}

fn before() -> Linked {
    let hex: Vec<u8> = BEFORE.bytes().filter(u8::is_ascii_hexdigit).collect();
    let bytes: Vec<u8> = hex.chunks(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).expect("hex"), 16).expect("hex")).collect();
    let old = Declaration::decode(&bytes).expect("the old declaration of the Dreamer reads");
    let mut l = linked::linked();
    let i = l.compiled.iter().position(|d| d.name == old.name).expect("this program links the Dreamer");
    let new_pin = l.compiled[i].pin();
    let j = l.bodies.iter().position(|b| b.pin() == new_pin).expect("this program links the Dreamer's body");
    l.bodies[j] = Arc::new(Before { pin: old.pin(), body: pack_dreamer::body() });
    l.compiled[i] = old;
    l
}

fn main() -> std::process::ExitCode {
    host_node::program::main("oneiron", before)
}

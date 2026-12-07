//! The program `oneiron` of this tree with ONE change: talk's declaration carries one more receipt word
//! (`talk.whole_or_not`), so its bytes and its hash differ from the declaration this tree's `oneiron` links; its version is
//! the linked one (`raised` false: the case of hole-room-read-flat and thread-read-flat, a declaration changed under an
//! unraised version) or its patch plus one (`raised` true). Talk's own body serves it, answering to the changed pin. The
//! check's programs (tools/m2/hole_upgrade_whole_or_not.sh): examples oneiron_talk_unraised and oneiron_talk_raised.
//! Built as examples, never shipped.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, FarAnswer, HookOutcome, HookPoint, LookUpVerdict, Pin, TestRun, Version};
use host_node::program::Linked;
use std::sync::Arc;

/// The receipt word the changed declaration adds: under talk's own name, said by nothing.
pub const ADDED_WORD: Name = Name::new("talk.whole_or_not");

/// Talk's body of this build, answering to the changed pin.
struct Changed {
    pin: Pin,
    body: pack_talk::TalkBody,
}

impl CompiledBody for Changed {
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

/// The packs of `linked`, talk's declaration changed as the module says.
pub fn changed(mut l: Linked, raised: bool) -> Linked {
    let i = l.compiled.iter().position(|d| d.name.as_str() == "talk").expect("this program links talk");
    let was = l.compiled[i].pin();
    let mut d = l.compiled[i].clone();
    d.words.receipt_words.push(ADDED_WORD);
    if raised {
        d.version = Version::new(d.version.major, d.version.minor, d.version.patch + 1);
    }
    let j = l.bodies.iter().position(|b| b.pin() == was).expect("this program links talk's body");
    l.bodies[j] = Arc::new(Changed { pin: d.pin(), body: pack_talk::body() });
    l.compiled[i] = d;
    l
}

//! The upgrade fixtures change talk's pin with an unused receipt word. Only a patch bump
//! lets a standing vault accept the change (tools/m2/hole_upgrade_whole_or_not.sh).

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, FarAnswer, HookOutcome, HookPoint, LookUpVerdict, Pin, TestRun, Version};
use host_node::program::Linked;
use std::sync::Arc;

pub const ADDED_WORD: Name = Name::new("talk.whole_or_not");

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

pub fn changed(mut linked: Linked, raised: bool) -> Linked {
    let talk = linked.compiled.iter_mut()
        .find(|d| d.name.as_str() == "talk")
        .expect("this program links talk");
    let was = talk.pin();
    talk.words.receipt_words.push(ADDED_WORD);
    if raised {
        let version = &talk.version;
        talk.version = Version::new(version.major, version.minor, version.patch + 1);
    }
    let body = linked.bodies.iter_mut()
        .find(|b| b.pin() == was)
        .expect("this program links talk's body");
    *body = Arc::new(Changed { pin: talk.pin(), body: pack_talk::body() });
    linked
}

//! The compiled body of the sandbox pack: one read verb. It starts no guest and writes nothing; the Gate serves the
//! runner port with the host's interpreters (J1).

use crate::fence_choice::{CodeOrigin, Fence, FencesHere, ForeignFenceFloor, choose_fence, foreign_code_reaches_the_engine};
use crate::forms::{self, FenceFor, FenceHere, FencesAnswer, FencesAsked, Origin};
use crate::{PACK, declaration, fences, keys, labels, values, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::View;
use core_pack_api::runner;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};

/// What a guest of this core can run behind. No native fence for guests stands in the core before J5 (a host's
/// fence name under `host.fence.` is refused), so no strong fence is here on any machine: foreign code under the
/// default floor gets `sandbox.no_fence_here`.
pub(crate) const FENCES_OF_THIS_CORE: FencesHere = FencesHere { kvm_device: false, microvm_installed: false, container: false };

/// Whether the in-program fence is proved: its readiness probe (`interpreter_pin`) needs the engine to run and is not
/// run in this build, so it is NOT proved (fails closed: the run is labelled, or refused under `refuse`).
const IN_PROGRAM_PROVED: bool = false;

pub struct SandboxBody {
    declaration: Declaration,
    pin: Pin,
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> SandboxBody {
    SandboxBody::default()
}

impl Default for SandboxBody {
    fn default() -> SandboxBody {
        let declaration = declaration();
        SandboxBody { pin: declaration.pin(), declaration }
    }
}

impl SandboxBody {
    /// A Setting in force: the value the Gate handed in, else the key's default.
    fn setting(&self, cx: &ActContext, key: &Name) -> Value {
        let declared = || self.declaration.keys.iter().find(|k| &k.name == key).map(|k| k.default.clone());
        cx.settings.get(key).cloned().or_else(declared).expect("a key the body reads is a key the pack declares")
    }

    /// A Name-valued Setting as text; any other value reads as `strictest`.
    fn name_setting(&self, cx: &ActContext, key: &Name, strictest: &'static str) -> String {
        match self.setting(cx, key) {
            Value::Name(name) => name.as_str().to_owned(),
            _ => strictest.to_owned(),
        }
    }

    fn fences(&self, cx: &ActContext, input: &[u8]) -> Result<Answer, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| v.name == verbs::FENCES).expect("the pack declares its verb");
        let frame = read_input(decl, &cx.place, input)?;
        let asked: FencesAsked = forms::read(&frame.args).ok_or_else(|| Refusal::new(words::INPUT_UNREADABLE, "the arguments of sandbox.fences do not read as its input form"))?;
        let here = vec![FenceHere { fence: runner::FENCE_IN_PROGRAM, proved: IN_PROGRAM_PROVED }];
        let for_origin = self.fence_for(cx, asked.origin);
        Ok(Answer { output: forms::encode(&FencesAnswer { here, for_origin }), ..Answer::default() })
    }

    /// The fence's decision for a guest of `origin` under this pack's Settings: the in-program fence, or no fence
    /// where the Owner set `none`, each labelled; any other branch refuses: there is no silent weaker fence. It is a
    /// judgement only: the in-program fence of this build admits no guest (`sandbox.fence_not_admitted_here`, SBX-N2).
    fn fence_for(&self, cx: &ActContext, origin: Origin) -> FenceFor {
        let floor = ForeignFenceFloor::from_name(&self.name_setting(cx, &keys::FOREIGN_FENCE, values::MICROVM));
        let code = match origin {
            Origin::Own => CodeOrigin::Own,
            Origin::Foreign => CodeOrigin::Foreign,
        };
        let refused = |word: Name, key: Name| FenceFor::Refused { word, key };
        let fence = match choose_fence(code, floor, FENCES_OF_THIS_CORE) {
            Ok(Fence::InProgram) => Fence::InProgram,
            // The Owner's `none`: no fence, said so (the host's own check; nothing in this pack starts it).
            Ok(Fence::None) => Fence::None,
            // A strong fence cannot be chosen on this core (none is here): refused rather than run behind another.
            Ok(Fence::MicroVm | Fence::Container) | Err(_) => return refused(words::NO_FENCE_HERE, keys::FOREIGN_FENCE),
        };
        // No fence is no proved fence: `sandbox.unproven_fence` and the payment key rule hold for it as well.
        let proved = fence == Fence::InProgram && IN_PROGRAM_PROVED;
        let unproven = self.name_setting(cx, &keys::UNPROVEN_FENCE, values::REFUSE);
        if !proved && unproven != values::RUN_LABELLED {
            return refused(words::UNPROVEN_FENCE_REFUSED, keys::UNPROVEN_FENCE);
        }
        let mut run_labels = Vec::new();
        if !proved {
            run_labels.push(labels::FENCE_UNPROVEN);
        }
        if foreign_code_reaches_the_engine(code, fence) {
            run_labels.push(labels::FOREIGN_CODE_REACHES_THE_ENGINE);
        }
        let network = match origin {
            Origin::Own => values::NONE,
            Origin::Foreign => match self.name_setting(cx, &keys::NETWORK, values::NONE).as_str() {
                values::RELAY => values::RELAY,
                values::DIRECT => values::DIRECT,
                _ => values::NONE,
            },
        };
        let payment_keys_lent = proved || matches!(self.setting(cx, &keys::UNPROVEN_FENCE_PAYMENT_KEYS), Value::Bool(true));
        let fence = if fence == Fence::None { fences::NONE } else { runner::FENCE_IN_PROGRAM };
        FenceFor::Runs { fence, labels: run_labels, network: Name::parse(network).expect("a value name"), payment_keys_lent }
    }
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the {PACK} pack has no verb, job or hook {name}"))
}

impl CompiledBody for SandboxBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &verbs::FENCES { self.fences(cx, input) } else { Err(no_such_entry(name)) }
    }

    /// The pack declares no hook.
    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

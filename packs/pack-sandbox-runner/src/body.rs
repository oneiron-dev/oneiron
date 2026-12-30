//! The compiled body of the sandbox pack: one read verb. It starts no guest and writes nothing; the Gate serves the
//! runner port with the host's interpreters (J1).

use crate::fence_choice::{CodeOrigin, Fence, FencesHere, ForeignFenceFloor, choose_fence, foreign_code_reaches_the_engine};
use crate::forms::{self, FenceFor, FenceHere, FencesAnswer, FencesAsked, Origin};
use crate::interpreter_pin::ReadinessProof;
use crate::{PACK, declaration, fences, keys, labels, values, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::View;
use core_pack_api::runner;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};

/// The machine with no strong fence used by the original floor test.
#[cfg(test)]
pub(crate) const FENCES_OF_THIS_CORE: FencesHere = FencesHere {
    kvm_device: false,
    microvm_installed: false,
    container: false,
};

/// Host-supplied fence capability probe for [`SandboxBody`]: which strong fences this machine can
/// start and whether [`crate::InProgram`] passed its readiness probe.
///
/// [`Default`] fails closed (no strong fence and unproved in-program fence).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct HostFenceProbe {
    fences_here: FencesHere,
    readiness: Option<ReadinessProof>,
}

impl HostFenceProbe {
    /// Builds a capability probe from detected strong fences and an optional [`ReadinessProof`].
    #[must_use]
    pub const fn new(fences_here: FencesHere, readiness: Option<ReadinessProof>) -> HostFenceProbe {
        HostFenceProbe { fences_here, readiness }
    }

    #[must_use]
    pub const fn fences_here(&self) -> FencesHere {
        self.fences_here
    }

    #[must_use]
    pub const fn in_program_proved(&self) -> bool {
        self.readiness.is_some()
    }
}

pub struct SandboxBody {
    declaration: Declaration,
    pin: Pin,
    probe: HostFenceProbe,
}

/// The compiled body a host adds beside [`declaration`], failing closed with no host probe.
pub fn body() -> SandboxBody {
    SandboxBody::default()
}

/// The compiled body wired with a real host fence capability probe and readiness proof.
pub fn body_with_probe(probe: HostFenceProbe) -> SandboxBody {
    SandboxBody::with_probe(probe)
}

impl Default for SandboxBody {
    fn default() -> SandboxBody {
        SandboxBody::with_probe(HostFenceProbe::default())
    }
}

impl SandboxBody {
    /// Constructs a [`SandboxBody`] using `probe` for [`verbs::FENCES`] capability reporting.
    pub fn with_probe(probe: HostFenceProbe) -> SandboxBody {
        let declaration = declaration();
        SandboxBody { pin: declaration.pin(), declaration, probe }
    }

    /// The host capability probe wired into this body.
    #[must_use]
    pub const fn probe(&self) -> HostFenceProbe {
        self.probe
    }
}

impl SandboxBody {
    /// A Setting in force: the value the Gate handed in, else the key's default.
    fn setting(&self, cx: &ActContext, key: &Name) -> Value {
        let declared = || self.declaration.keys.iter().find(|k| &k.name == key).map(|k| k.default.clone());
        cx.settings.get(key).cloned().or_else(declared).expect("a key the body reads is a key the pack declares")
    }

    fn fences(&self, cx: &ActContext, input: &[u8]) -> Result<Answer, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| v.name == verbs::FENCES).expect("the pack declares its verb");
        let frame = read_input(decl, &cx.place, input)?;
        let asked: FencesAsked = forms::read(&frame.args).ok_or_else(|| Refusal::new(words::INPUT_UNREADABLE, "the arguments of sandbox.fences do not read as its input form"))?;
        let mut here = Vec::new();
        let strong = self.probe.fences_here();
        if strong.kvm_device && strong.microvm_installed {
            here.push(FenceHere { fence: fences::MICROVM, proved: false });
        }
        if strong.container {
            here.push(FenceHere { fence: fences::CONTAINER, proved: false });
        }
        here.push(FenceHere {
            fence: runner::FENCE_IN_PROGRAM,
            proved: self.probe.in_program_proved(),
        });
        let for_origin = self.fence_for(cx, asked.origin);
        Ok(Answer { output: forms::encode(&FencesAnswer { here, for_origin }), ..Answer::default() })
    }

    /// The fence's decision for a guest of `origin` under this pack's Settings and the host's
    /// probed capabilities (`self.probe`). Emits `labels::FENCE_UNPROVEN` only when `!proved`,
    /// and never silently falls back to a weaker fence.
    fn fence_for(&self, cx: &ActContext, origin: Origin) -> FenceFor {
        let floor = match self.setting(cx, &keys::FOREIGN_FENCE) {
            Value::Name(name) => ForeignFenceFloor::from_name(name.as_str()),
            _ => ForeignFenceFloor::MicroVm,
        };
        let code = match origin {
            Origin::Own => CodeOrigin::Own,
            Origin::Foreign => CodeOrigin::Foreign,
        };
        let refused = |word: Name, key: Name| FenceFor::Refused { word, key };
        let strong = self.probe.fences_here();
        let fence = match choose_fence(code, floor, strong) {
            Ok(chosen) => chosen,
            Err(_) => return refused(words::NO_FENCE_HERE, keys::FOREIGN_FENCE),
        };
        // Only the in-program fence executes a live readiness probe today; microVM, container, and
        // `none` stay unproved so `sandbox.unproven_fence` and payment-key gating fail closed.
        let proved = match fence {
            Fence::InProgram => self.probe.in_program_proved(),
            Fence::MicroVm | Fence::Container | Fence::None => false,
        };
        run_policy(
            code,
            fence,
            proved,
            Some(&self.setting(cx, &keys::UNPROVEN_FENCE)),
            Some(&self.setting(cx, &keys::UNPROVEN_FENCE_PAYMENT_KEYS)),
            Some(&self.setting(cx, &keys::NETWORK)),
        )
    }
}

/// Apply the same policy to the fence reported by `sandbox.fences` and the fence at START.
/// The interpreter itself lends no keys. A caller can only lend one behind an unproved
/// fence if the Owner explicitly permits it.
pub(crate) fn run_policy(
    origin: CodeOrigin,
    fence: Fence,
    proved: bool,
    unproven: Option<&Value>,
    payment_keys: Option<&Value>,
    network: Option<&Value>,
) -> FenceFor {
    let labelled = matches!(unproven, Some(Value::Name(n)) if n.as_str() == values::RUN_LABELLED);
    if !proved && !labelled {
        return FenceFor::Refused {
            word: words::UNPROVEN_FENCE_REFUSED,
            key: keys::UNPROVEN_FENCE,
        };
    }
    let mut labels = Vec::new();
    if !proved {
        labels.push(labels::FENCE_UNPROVEN);
    }
    if foreign_code_reaches_the_engine(origin, fence) {
        labels.push(labels::FOREIGN_CODE_REACHES_THE_ENGINE);
    }
    let network = match (origin, network) {
        (CodeOrigin::Foreign, Some(Value::Name(name)))
            if matches!(name.as_str(), values::DIRECT | values::RELAY) => name.clone(),
        _ => Name::new(values::NONE),
    };
    let fence = match fence {
        Fence::MicroVm => fences::MICROVM,
        Fence::Container => fences::CONTAINER,
        Fence::InProgram => runner::FENCE_IN_PROGRAM,
        Fence::None => fences::NONE,
    };
    FenceFor::Runs {
        fence,
        labels,
        network,
        payment_keys_lent: proved || matches!(payment_keys, Some(Value::Bool(true))),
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

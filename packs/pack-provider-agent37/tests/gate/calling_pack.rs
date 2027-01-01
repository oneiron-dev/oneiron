//! The pack `compute` as the entries of this provider need it: it offers the port as the scheduler declares it, calls each
//! operation for the Owner, and keeps every word a filler tells it. The scheduler's own bodies are proved in its crate.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, GrantAsked,
    HookOutcome, HookPoint, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, Undo,
    VerbDecl, Version, read_input,
};
use forms_compute::names::{PACK_COMPUTE, RENT, form, op, provider};
use forms_compute::rent::{Ack, UpTold};
use forms_compute::{V1, encode, read_whole};
use std::sync::{Arc, Mutex};

/// The port by which the other pack sends a request of its own, and the verb that does.
const API: Name = Name::new("another.api");
const SEND: Name = Name::new("another.api.send");
pub const SENDS: Name = Name::new("another.sends");

/// The words the scheduler was told.
#[derive(Default)]
pub struct Heard {
    pub ups: Vec<UpTold>,
}

#[derive(Clone)]
pub struct CallingBody {
    pub declaration: Declaration,
    pub heard: Arc<Mutex<Heard>>,
}

/// The verb of `pack` that calls an operation of the port.
pub fn caller(pack: &Name, operation: &Name) -> Name {
    let last = operation.as_str().rsplit('.').next().unwrap();
    Name::parse(&format!("{pack}.call.{last}")).unwrap()
}

impl CallingBody {
    /// The scheduler's stand-in.
    pub fn compute() -> CallingBody {
        let mut d = calling(PACK_COMPUTE);
        let told = |operation: Name, input: Name| {
            let (pack, effect) = (PACK_COMPUTE, rows(&PACK_COMPUTE));
            let verb = caller(&pack, &operation);
            VerbDecl::write(
                verb,
                input,
                form::ACK,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[effect],
            )
            .filling(RENT, operation)
        };
        let hears = [told(op::UP_TOLD, form::UP_TOLD)];
        let powers = hears.iter().map(|verb| verb.name.clone()).collect();
        d.grant_asked = GrantAsked { powers };
        d.verbs.extend(hears);
        d.ports_offered = pack_compute_scheduler::declaration().ports_offered;
        d.ports_filled = vec![RENT];
        CallingBody {
            declaration: d,
            heard: Arc::default(),
        }
    }

    /// Another pack, which calls the port though it is not its own, and sends whatever the provider's own table lets out.
    pub fn another() -> CallingBody {
        let another = Name::new("another");
        let mut declaration = calling(another.clone());
        let (frame, far) = (
            Name::new("another.form.frame"),
            Name::new("another.form.far"),
        );
        let out = PortOperation::new(SEND, Reach::EffectOutside, frame.clone(), far.clone());
        declaration.ports_offered = vec![PortDecl::new(API, frame.clone(), far).with(out)];
        declaration.requests = pack_provider_agent37::declaration().requests;
        let (input, output) = (frame, Name::new("another.form.nothing"));
        let (undo, effect) = (Undo::Unstated, rows(&another));
        let verb = VerbDecl::write(SENDS, input, output, REVERSIBLE_WORK, undo, &[effect]);
        declaration.verbs.push(verb.calling(API, SEND));
        CallingBody {
            declaration,
            heard: Arc::default(),
        }
    }
}

fn rows(pack: &Name) -> Name {
    Name::parse(&format!("{pack}.call_rows")).unwrap()
}

fn calling(pack: Name) -> Declaration {
    let mut d = Declaration::new(pack.clone(), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: rows(&pack),
        guarded: false,
    }];
    let read = |operation: Name, input, output| {
        VerbDecl::read(caller(&pack, &operation), input, output).calling(RENT, operation)
    };
    let write = |operation: Name, input, output| {
        let verb = caller(&pack, &operation);
        VerbDecl::write(
            verb,
            input,
            output,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[rows(&pack)],
        )
        .calling(RENT, operation)
    };
    d.verbs = vec![
        read(op::QUOTE, form::QUOTE_ASK, form::QUOTE_REPLY),
        write(op::UP, form::UP, form::RENT_STATE),
        write(op::DOWN, form::DOWN, form::RENT_STATE),
        read(op::LOOK_UP, form::LOOK_UP, form::LOOKUP_REPLY),
        read(op::METER, form::METER_ASK, form::METER_PAGE),
    ];
    d
}

impl CompiledBody for CallingBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self
            .declaration
            .verbs
            .iter()
            .find(|verb| &verb.name == name)
            .unwrap();
        let args = read_input(verb, &cx.place, input)?.args;
        if let Some(filled) = &verb.fills {
            // What the scheduler checks of every word: it is a provider's, in that provider's own act.
            assert_eq!(core.calling_pack(), Some(provider::AGENT37));
            assert!(cx.is_own_act_of(&provider::AGENT37));
            let mut heard = self.heard.lock().unwrap();
            assert_eq!(filled.operation, op::UP_TOLD);
            heard.ups.push(read_whole(&args).unwrap());
            let output = encode(&Ack {
                v: V1,
                recorded: true,
            });
            return Ok(Answer {
                output,
                ..Answer::default()
            });
        }
        if name == &SENDS {
            let call = PortCall::new(API, SEND);
            core.call_port(&call, &args, None).journalled()?;
            return Ok(Answer {
                output: encode(&()),
                ..Answer::default()
            });
        }
        let call =
            PortCall::new(RENT, verb.ports[0].operation.clone()).filled_by(provider::AGENT37);
        match core.call_port(&call, &args, None) {
            PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
            other => Ok(Answer {
                output: other.answered()?,
                ..Answer::default()
            }),
        }
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

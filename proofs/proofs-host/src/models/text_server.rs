//! A small pack that serves one model of words on this machine: it fills `model.slot`, and there is no worker behind
//! it. A `Generate` call waits until the test gives its answer, whole, and the test reads each request as it came.
//!
//! ```text
//! static SERVER: LazyLock<TextServer> = LazyLock::new(TextServer::default);
//! linked::linked().pack(text_server::declaration(), SERVER.clone(), |_| ())
//! ```

use super::encode;
use crate::decode;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use forms_model_call::{CallKind, Failure, FailureClass, Finish, Part, SlotAnswer, Terminal};
use forms_model_slot::{ModelHere, SlotDescribed, SlotRequest};
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// The pack, which a provider's row names as its filler, and the one model it holds, by an offer's `wire_model`.
pub const PACK: Name = Name::new("text-server");
pub const MODEL: &str = "alpha";
const DESCRIBE: Name = Name::new("text-server.describe");
const SERVE: Name = Name::new("text-server.serve");
const ANSWERS: Name = Name::new("text-server.answers");
/// The port it fills.
const SLOT: Name = Name::new("model.slot");

/// The longest a call waits for its answer.
const PATIENCE: Duration = Duration::from_secs(60);

/// A clone is the same server.
#[derive(Clone, Default)]
pub struct TextServer(Arc<(Mutex<Talk>, Condvar)>);

#[derive(Default)]
struct Talk {
    /// What was asked and nobody heard yet, and what is said and nobody asked for yet.
    asked: VecDeque<SlotRequest>,
    said: VecDeque<String>,
    /// Nobody says anything any more.
    silent: bool,
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: ANSWERS,
        guarded: false,
    }];
    let nothing = Name::new("model.form.nothing");
    let described = Name::new("model.form.slot_described");
    let request = Name::new("model.form.slot_request");
    let answer = Name::new("model.form.slot_answer");
    let undo = Undo::Unstated;
    let mut serve = VerbDecl::write(SERVE, request, answer, REVERSIBLE_WORK, undo, &[ANSWERS])
        .filling(SLOT, Name::new("model.slot.serve"));
    serve.answer_not_kept = true;
    d.verbs = vec![
        VerbDecl::read(DESCRIBE, nothing, described)
            .filling(SLOT, Name::new("model.slot.describe")),
        serve,
    ];
    d.ports_filled = vec![SLOT];
    d.grant_asked.powers = [DESCRIBE, SERVE].into_iter().collect();
    d
}

impl TextServer {
    /// From here on the server is one that nobody asked anything yet.
    pub fn begins(&self) {
        *self.talk() = Talk::default();
    }

    /// From here on no call waits for an answer.
    pub fn falls_silent(&self) {
        self.talk().silent = true;
        self.0.1.notify_all();
    }

    /// The next request, once it came.
    pub fn heard(&self) -> Option<SlotRequest> {
        self.talk().asked.pop_front()
    }

    /// The answer of the next call that has none.
    pub fn says(&self, words: &str) {
        self.talk().said.push_back(words.to_owned());
        self.0.1.notify_all();
    }

    fn talk(&self) -> MutexGuard<'_, Talk> {
        self.0.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn served(&self, request: SlotRequest) -> SlotAnswer {
        let mut talk = self.talk();
        talk.asked.push_back(request);
        let (mut talk, _) = self
            .0
            .1
            .wait_timeout_while(talk, PATIENCE, |talk| talk.said.is_empty() && !talk.silent)
            .unwrap_or_else(PoisonError::into_inner);
        let Some(text) = talk.said.pop_front() else {
            return SlotAnswer::Failed(Failure::of(FailureClass::InvalidRequest));
        };
        SlotAnswer::Served {
            parts: vec![Part::Text {
                text,
                signature: None,
            }],
            terminal: Terminal {
                finish: Finish::Stop,
                usage: None,
                model_answered: None,
                partial: None,
            },
        }
    }
}

impl CompiledBody for TextServer {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(
        &self,
        verb: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let output = if *verb == DESCRIBE {
            encode(&SlotDescribed {
                models: vec![ModelHere {
                    model: MODEL.to_owned(),
                    ready: true,
                    kinds: vec![CallKind::Generate],
                }],
                serve_keeps_no_answer: true,
            })
        } else {
            let frame: ActInput = decode(input);
            encode(&self.served(decode(&frame.args)))
        };
        Ok(Answer {
            output,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

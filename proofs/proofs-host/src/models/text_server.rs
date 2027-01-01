//! A small pack that serves one model of words on this machine: it fills `model.slot`, and there is no worker behind
//! it. A `Generate` call waits until the test gives its answer, whole, and the test reads each request as it came.
//!
//! ```text
//! static SERVER: LazyLock<TextServer> = LazyLock::new(TextServer::default);
//! linked::linked().pack(text_server::declaration(), SERVER.clone(), |_| ())
//! ```

use super::slot::Slot;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
};
use forms_model_call::{CallKind, Part};
use forms_model_slot::SlotRequest;
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// The pack, which a provider's row names as its filler, and the one model it holds, by an offer's `wire_model`.
pub const PACK: Name = Name::new("text-server");
pub const MODEL: &str = "alpha";
const SLOT: Slot = Slot {
    pack: PACK,
    describe: Name::new("text-server.describe"),
    serve: Name::new("text-server.serve"),
    answers: Name::new("text-server.answers"),
    kind: CallKind::Generate,
    answer_not_kept: true,
};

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
    SLOT.declaration()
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

    fn served(&self, request: SlotRequest) -> Option<Vec<Part>> {
        let mut talk = self.talk();
        talk.asked.push_back(request);
        let (mut talk, _) = self
            .0
            .1
            .wait_timeout_while(talk, PATIENCE, |talk| talk.said.is_empty() && !talk.silent)
            .unwrap_or_else(PoisonError::into_inner);
        let text = talk.said.pop_front()?;
        Some(vec![Part::Text {
            text,
            signature: None,
        }])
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
        Ok(SLOT.answer(
            verb,
            input,
            || vec![MODEL.to_owned()],
            |request| self.served(request),
        ))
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

//! Observing changes only where a fresh generation may show its pieces. Both calls
//! consume the same challenge and go through the ordinary proof and judgement.

use super::{CallAnswer, CallReq, Host};
use core_gate::live::{self, Receiver};

impl Host {
    /// Like `call`, with a private drain if this dispatch opens a generation wait.
    pub fn call_observing(&mut self, req: CallReq) -> (CallAnswer, Option<Receiver>) {
        self.dispatch(req, true)
    }

    pub(super) fn dispatch(
        &mut self,
        req: CallReq,
        observe: bool,
    ) -> (CallAnswer, Option<Receiver>) {
        let times = self.clock.now();
        let asked = self.asked.remove(&req.call).unwrap_or(times);
        let verb = req.verb.clone();
        self.speakers_now();
        let (answer, receiver) = if observe {
            live::call_observing(&mut self.gate, req, asked, times)
        } else {
            (self.gate.call_asked_at(req, asked, times), None)
        };
        self.vault_ids.refresh(&self.gate);
        self.meet_paired(&verb, &answer);
        self.follow_embedder_if_secret_changed(&verb, &answer);
        (answer, receiver)
    }
}

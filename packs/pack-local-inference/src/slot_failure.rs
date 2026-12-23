// REWRITE (brief section 6, sentence 2; model-routing's names part 1, "for a filler that ports an old transport");
// the DROP's invariant of crates/oneiron-driver/src/supervisor/inference_worker.rs ("a call during a start waits or
// is answered not ready")
//! THE FAILOVER LINE. When this machine cannot serve a call, the entry ANSWERS a failure of the closed list, never
//! refuses: a word of this pack as a refusal would end the call `model.not_confirmed` and no next offer would be
//! tried. Every reason that leaves nothing done (not ready, no memory, a hash that does not match, a route that is
//! not this machine, a model not present) hands on to the next offer: `NotSent`, or `RouteRefused` for a route that
//! is not this machine's. A kind of call the model cannot take ends the call: `Unsupported`. The detail is the
//! pack's word, never a part of the request.

use crate::forms::slot::{CallKind, Failure, FailureClass, ModelHere, SlotAnswer, SlotRequest};
use crate::this_machine::serves_route;
use crate::words;

/// Why a call is not served here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unserved {
    /// The process is starting or not started, or the model is not loaded yet.
    NotReady,
    /// No room on the machine for the model the call needs.
    NoMemory,
    /// The model's files did not match their pins: nothing is loaded.
    HashMismatch,
    /// The route is not this machine's (a host is named, another codec, a login).
    NotThisMachine,
    /// The model is not one of this machine's.
    NotHere,
    /// The model does not take this kind of call.
    KindNotTaken,
    /// A device worker's stream skipped or repeated a `seq`.
    SeqBroken,
    /// A device worker's stream gave an op out of its order, or one that is not of the wire.
    OpOutOfPlace,
    /// A device worker's frame does not read, or is not of the call it was asked.
    FrameNotRead,
    /// A device worker said the call is done and gave no `message.content`.
    DoneWithoutMessage,
    /// The device worker ended the call without an answer, or was gone before its end.
    WorkerFailed,
    /// The time the caller gave, or the worker's for one step, was spent before the answer was whole.
    TimeSpent,
}

/// The detail of a failure for a route that is not this machine's (a detail, not a declared word: nothing refuses).
pub const NOT_THIS_MACHINE: &str = "local.not_this_machine";
/// The detail of a failure for a kind of call the model does not take.
pub const KIND_NOT_TAKEN: &str = "local.kind_not_taken";
/// The details of a call a device worker began and did not answer.
pub const STREAM_SEQ: &str = "local.stream_seq";
pub const STREAM_OP: &str = "local.stream_op";
pub const STREAM_FRAME: &str = "local.stream_frame";
pub const DONE_WITHOUT_MESSAGE: &str = "local.done_without_message";
pub const WORKER_FAILED: &str = "local.worker_failed";
pub const DEADLINE: &str = "local.deadline";

/// The answer for a call not served: one failure of the closed list.
pub fn unserved_answer(why: Unserved) -> SlotAnswer {
    let (class, detail) = match why {
        Unserved::NotReady | Unserved::NotHere => {
            (FailureClass::NotSent, words::NOT_READY.as_str().to_string())
        }
        Unserved::NoMemory => (FailureClass::NotSent, words::NO_MEMORY.as_str().to_string()),
        Unserved::HashMismatch => (
            FailureClass::NotSent,
            words::HASH_MISMATCH.as_str().to_string(),
        ),
        Unserved::NotThisMachine => (FailureClass::RouteRefused, NOT_THIS_MACHINE.to_string()),
        Unserved::KindNotTaken => (FailureClass::Unsupported, KIND_NOT_TAKEN.to_string()),
        Unserved::SeqBroken => (FailureClass::ServerError, STREAM_SEQ.to_string()),
        Unserved::OpOutOfPlace => (FailureClass::ServerError, STREAM_OP.to_string()),
        Unserved::FrameNotRead => (FailureClass::ServerError, STREAM_FRAME.to_string()),
        Unserved::DoneWithoutMessage => {
            (FailureClass::ServerError, DONE_WITHOUT_MESSAGE.to_string())
        }
        Unserved::WorkerFailed => (FailureClass::ServerError, WORKER_FAILED.to_string()),
        Unserved::TimeSpent => (FailureClass::Timeout, DEADLINE.to_string()),
    };
    SlotAnswer::Failed(Failure {
        class,
        retry_after_secs: None,
        resets_at: Vec::new(),
        spent: None,
        detail,
    })
}

/// Whether this machine may serve the request now: the route is this machine's, the model is described here,
/// ready, and takes the kind of call. In the order a person would ask it.
pub fn may_serve(request: &SlotRequest, here: &[ModelHere]) -> Result<(), Unserved> {
    if !serves_route(&request.route) {
        return Err(Unserved::NotThisMachine);
    }
    let Some(line) = here.iter().find(|line| line.model == request.model) else {
        return Err(Unserved::NotHere);
    };
    if !line.ready {
        return Err(Unserved::NotReady);
    }
    if !line.kinds.contains(&request.kind) {
        return Err(Unserved::KindNotTaken);
    }
    Ok(())
}

/// The kinds of call a local model may serve (the brief's section 1); `Image` is not among them.
pub const KINDS_SERVED_LOCALLY: [CallKind; 7] = [
    CallKind::Embed,
    CallKind::Tag,
    CallKind::Generate,
    CallKind::Score,
    CallKind::Rerank,
    CallKind::Transcribe,
    CallKind::Speak,
];

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::forms::slot::{ModelLimits, Route};
    use crate::leans_on::CODEC_LOCAL;
    use proptest::prelude::*;

    pub(crate) fn request(kind: CallKind, model: &str, host: Option<&str>) -> SlotRequest {
        SlotRequest {
            kind,
            model: model.into(),
            route: Route {
                provider: "this-machine".into(),
                codec: CODEC_LOCAL.into(),
                host: host.map(str::to_string),
                base_path: String::new(),
                login: None,
            },
            messages: Vec::new(),
            tools: Vec::new(),
            params: Default::default(),
            provider_options: Default::default(),
            schema: None,
            deadline: None,
            limits: ModelLimits::default(),
            voice: None,
            raw_controls: Vec::new(),
        }
    }

    fn here(ready: bool) -> Vec<ModelHere> {
        vec![ModelHere {
            model: "example-embed".into(),
            ready,
            kinds: vec![CallKind::Embed],
        }]
    }

    #[test]
    fn each_reason_in_its_order() {
        assert_eq!(
            may_serve(
                &request(CallKind::Embed, "example-embed", Some("127.0.0.1")),
                &here(true)
            ),
            Err(Unserved::NotThisMachine)
        );
        assert_eq!(
            may_serve(&request(CallKind::Embed, "other", None), &here(true)),
            Err(Unserved::NotHere)
        );
        assert_eq!(
            may_serve(
                &request(CallKind::Generate, "example-embed", None),
                &here(true)
            ),
            Err(Unserved::KindNotTaken)
        );
        assert_eq!(
            may_serve(
                &request(CallKind::Embed, "example-embed", None),
                &here(true)
            ),
            Ok(())
        );
    }

    proptest! {
        /// Every reason that leaves nothing done hands on to the next offer; only a kind the model cannot take ends
        /// the call; none is `CutAfterSend` (nothing was sent). The detail is one of the pack's words.
        #[test]
        fn nothing_done_hands_on(index in 0usize..6) {
            let reasons = [Unserved::NotReady, Unserved::NoMemory, Unserved::HashMismatch, Unserved::NotThisMachine, Unserved::NotHere, Unserved::KindNotTaken];
            let SlotAnswer::Failed(failure) = unserved_answer(reasons[index]) else { panic!("a failure") };
            let hands_on = matches!(failure.class, FailureClass::NotSent | FailureClass::RouteRefused);
            prop_assert_eq!(hands_on, reasons[index] != Unserved::KindNotTaken);
            prop_assert!(failure.detail.starts_with("local.") && failure.detail.len() <= 200);
        }
    }
}

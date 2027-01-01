// REWRITE (brief section 6, sentence 2; model-routing's names part 1, "for a filler that ports an old transport");
// the DROP's invariant of crates/oneiron-driver/src/supervisor/inference_worker.rs ("a call during a start waits or
// is answered not ready")
//! Local failures are slot answers. A pack-level refusal would end the walk
//! as `model.not_confirmed` and prevent the next eligible offer being tried.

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

fn failed(class: FailureClass, detail: impl Into<String>) -> SlotAnswer {
    SlotAnswer::Failed(Failure { detail: detail.into(), ..Failure::of(class) })
}

pub(crate) fn wrong_request(detail: &str) -> SlotAnswer {
    failed(FailureClass::InvalidRequest, detail)
}

pub fn unserved_answer(why: Unserved) -> SlotAnswer {
    use FailureClass::{NotSent, RouteRefused, ServerError, Timeout, Unsupported};
    match why {
        Unserved::NotReady | Unserved::NotHere => failed(NotSent, words::NOT_READY),
        Unserved::NoMemory => failed(NotSent, words::NO_MEMORY),
        Unserved::HashMismatch => failed(NotSent, words::HASH_MISMATCH),
        Unserved::NotThisMachine => failed(RouteRefused, NOT_THIS_MACHINE),
        Unserved::KindNotTaken => failed(Unsupported, KIND_NOT_TAKEN),
        Unserved::SeqBroken => failed(ServerError, STREAM_SEQ),
        Unserved::OpOutOfPlace => failed(ServerError, STREAM_OP),
        Unserved::FrameNotRead => failed(ServerError, STREAM_FRAME),
        Unserved::DoneWithoutMessage => failed(ServerError, DONE_WITHOUT_MESSAGE),
        Unserved::WorkerFailed => failed(ServerError, WORKER_FAILED),
        Unserved::TimeSpent => failed(Timeout, DEADLINE),
    }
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
mod tests {
    use super::*;
    use crate::forms::slot::SlotRequestOnRoute;
    use crate::organ_entry::{hash_mismatch_answer, missing_model_answer, not_ready_answer, serve_admits};
    use crate::test_slot::request;
    use crate::tests::failed;
    use FailureClass::{InvalidRequest, NotSent, RouteRefused, Unsupported};

    #[test]
    fn admission_decides_both_ordinary_and_routed_calls_before_sending() {
        let embed = CallKind::Embed;
        let mut here = [ModelHere { model: "m".into(), ready: true, kinds: vec![embed] }];
        let ok = request(embed, "m", "this-machine", "local");
        let mut remote = ok.clone();
        remote.route.host = Some("127.0.0.1".into());

        for (req, ready, reason, expected) in [
            (remote, true, Unserved::NotThisMachine, failed(RouteRefused, "local.not_this_machine")),
            (
                SlotRequest { model: "other".into(), ..ok.clone() },
                true,
                Unserved::NotHere,
                failed(NotSent, "local.not_ready"),
            ),
            (ok.clone(), false, Unserved::NotReady, failed(NotSent, "local.not_ready")),
            (
                SlotRequest { kind: CallKind::Generate, ..ok.clone() },
                true,
                Unserved::KindNotTaken,
                failed(Unsupported, "local.kind_not_taken"),
            ),
        ] {
            here[0].ready = ready;
            assert_eq!(may_serve(&req, &here), Err(reason));
            let plain = postcard::to_allocvec(&req).unwrap();
            let named = SlotRequestOnRoute { request: req, route_name: "model.route.x".into() };
            for bytes in [plain, postcard::to_allocvec(&named).unwrap()] {
                assert_eq!(serve_admits(&bytes, &here).unwrap_err(), expected);
            }
        }
        assert_eq!(serve_admits(&postcard::to_allocvec(&ok).unwrap(), &here), Ok(ok));
        assert_eq!(serve_admits(b"\xff\xff", &here), Err(failed(InvalidRequest, "local.request_unreadable")));
    }

    #[test]
    fn a_local_failure_hands_on_with_a_declared_word() {
        let declared = crate::declaration().words.error_words;
        for (answer, detail) in [
            (not_ready_answer(), "local.not_ready"),
            (missing_model_answer(), "local.not_ready"),
            (hash_mismatch_answer(), "local.hash_mismatch"),
            (unserved_answer(Unserved::NoMemory), "local.no_memory"),
        ] {
            assert_eq!(answer, failed(NotSent, detail));
            assert!(declared.iter().any(|word| word.as_str() == detail));
        }
    }
}

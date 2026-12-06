// DROP (invariant kept) of crates/oneiron-server/src/oneironer/endpoint.rs (lines 9-11, 154-170: a loopback host
// was read as on-device), crates/oneiron-driver/src/supervisor/inference_worker.rs and
// crates/oneiron-server/src/models/worker_host/process.rs (the supervisor: "ready" after the start's probe);
// PORT of crates/oneiron-server/src/models/worker_host/launch_manifest.rs (the epoch an answer is tied to)
//! THE PROCESS LINE. "This machine" is true only of the process the organ host started: a route serves here only
//! when its offer's provider has NO host and speaks the codec `local`. A host of any spelling, a loopback address
//! among them (`localhost`, `127.0.0.1`, `[::1]`), is a provider served by a wire and is NOT this machine: the old
//! endpoint read a loopback server as on-device, and that is the reading this drops. A model is ready here only
//! when its weights are present and the organ's process is started; describe says so line by line, and a call
//! during a start is answered `local.not_ready` (`slot_failure`). An answer is tied to the epoch of the process
//! that gave it: an answer of another epoch is no answer of this process.
//! NEEDS[G32]: the organ host says whether the process is started and its epoch; nothing here can learn it.

use crate::forms::WeightsState;
use crate::forms::slot::{CallKind, ModelHere, Route, SlotDescribed};
use crate::leans_on::CODEC_LOCAL;

/// The organ's process as the organ host reports it (NEEDS[G32]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrganProcess {
    /// Not started on this machine (`local.on` false, or not yet).
    NotStarted,
    /// Starting: its probe has not answered.
    Starting,
    /// Started and probed; `epoch` counts the starts the organ host made.
    Ready { epoch: u64 },
}

/// Whether a call on this route is one this machine serves.
pub fn serves_route(route: &Route) -> bool {
    route.host.is_none() && route.codec == CODEC_LOCAL && route.login.is_none()
}

/// One line of describe for one pin of this machine: ready only when present and the process is ready.
pub fn model_here(model: &str, state: &WeightsState, process: OrganProcess, kinds: Vec<CallKind>) -> ModelHere {
    let ready = *state == WeightsState::Present && matches!(process, OrganProcess::Ready { .. });
    ModelHere { model: model.to_string(), ready, kinds }
}

/// Describe's answer: one line per model, in model order, and the Gate keeps no answer of `serve` (it is declared
/// so). A call names a model, not a revision, so a model is described ready only when ONE pin of it stands here: two
/// pins of one model (which a want refuses: `PinRefusal::ModelPinnedOtherwise`) make one line that is never ready,
/// and no call is served by a revision it was not admitted for.
pub fn described(lines: Vec<ModelHere>) -> SlotDescribed {
    let mut by_model: std::collections::BTreeMap<String, ModelHere> = std::collections::BTreeMap::new();
    for line in lines {
        let first = !by_model.contains_key(&line.model);
        let merged = by_model.entry(line.model.clone()).or_insert_with(|| ModelHere { model: line.model.clone(), ready: true, kinds: Vec::new() });
        merged.ready = first && line.ready;
        merged.kinds.extend(line.kinds);
        merged.kinds.sort();
        merged.kinds.dedup();
    }
    SlotDescribed { models: by_model.into_values().collect(), serve_keeps_no_answer: true }
}

/// Whether an answer given under `answered_in` is this process's: the same epoch of a ready process.
pub fn answer_is_this_process(process: OrganProcess, answered_in: u64) -> bool {
    matches!(process, OrganProcess::Ready { epoch } if epoch == answered_in)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn two_pins_of_one_model_are_never_described_ready() {
        let lines = described(vec![
            model_here("m", &WeightsState::Wanted, OrganProcess::Ready { epoch: 1 }, vec![CallKind::Embed]),
            model_here("m", &WeightsState::Present, OrganProcess::Ready { epoch: 1 }, vec![CallKind::Embed]),
        ]);
        assert_eq!(lines.models.len(), 1);
        assert!(!lines.models[0].ready, "a call is never served by a revision it was not admitted for");
        let ready_first = described(vec![
            model_here("m", &WeightsState::Present, OrganProcess::Ready { epoch: 1 }, vec![CallKind::Embed]),
            model_here("m", &WeightsState::Present, OrganProcess::Ready { epoch: 1 }, vec![CallKind::Embed]),
        ]);
        assert!(!ready_first.models[0].ready, "two ready pins of one model are not one model ready");
    }

    fn route(host: Option<&str>) -> Route {
        Route { provider: "this-machine".into(), codec: CODEC_LOCAL.into(), host: host.map(str::to_string), base_path: String::new(), login: None }
    }

    #[test]
    fn a_server_on_loopback_is_not_taken_as_this_machine() {
        assert!(serves_route(&route(None)));
        for host in ["localhost", "127.0.0.1", "127.8.9.10", "[::1]", "::1", "0.0.0.0", "example.org"] {
            assert!(!serves_route(&route(Some(host))), "{host}");
        }
        let mut other_codec = route(None);
        other_codec.codec = "openai.chat".into();
        assert!(!serves_route(&other_codec));
    }

    #[test]
    fn ready_only_when_present_and_the_process_is_ready() {
        let present = WeightsState::Present;
        assert!(model_here("m", &present, OrganProcess::Ready { epoch: 1 }, vec![]).ready);
        assert!(!model_here("m", &present, OrganProcess::Starting, vec![]).ready);
        assert!(!model_here("m", &present, OrganProcess::NotStarted, vec![]).ready);
        assert!(!model_here("m", &WeightsState::Wanted, OrganProcess::Ready { epoch: 1 }, vec![]).ready);
        assert!(described(vec![]).serve_keeps_no_answer);
        let two_pins = described(vec![
            model_here("m", &WeightsState::Wanted, OrganProcess::Ready { epoch: 1 }, vec![CallKind::Embed]),
            model_here("m", &present, OrganProcess::Ready { epoch: 1 }, vec![CallKind::Rerank]),
        ]);
        assert_eq!(two_pins.models, vec![ModelHere { model: "m".into(), ready: false, kinds: vec![CallKind::Embed, CallKind::Rerank] }]);
    }

    proptest! {
        /// No host, whatever its spelling, is this machine.
        #[test]
        fn no_host_is_this_machine(host in "\\PC{0,40}") {
            prop_assert!(!serves_route(&route(Some(&host))));
        }

        /// After the process was ended and started again, an answer of the old epoch is not this process's.
        #[test]
        fn an_answer_of_an_ended_process_is_not_this_processs(epoch in 0u64..1000, ended in 0u64..1000) {
            prop_assume!(ended != epoch);
            let ready = OrganProcess::Ready { epoch };
            prop_assert!(!answer_is_this_process(ready, ended));
            prop_assert!(answer_is_this_process(ready, epoch));
            prop_assert!(!answer_is_this_process(OrganProcess::Starting, epoch));
        }
    }
}

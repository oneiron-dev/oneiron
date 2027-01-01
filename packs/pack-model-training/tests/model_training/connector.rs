//! Test service for the train.compute port. A lost acknowledgement can follow a paid start.

use crate::base::pin_of;
use crate::harness::bytes;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome,
    HookPoint, Pin, Undo, VerbDecl, Version,
};
use pack_model_training::forms::{ComputeAsk, ComputeFetch, ComputeKey, ComputeState, Measure, ProbeOutcome};
use pack_model_training::ports;
use pack_model_training::timeline::{
    DataTimeline, ExecutedPhase, MixturePin, ParentCheckpoint, PhaseOutcome, PlannedPhase, TrainingBoundary,
};
use std::sync::{Arc, Mutex};

pub const PACK: Name = Name::new("trainshop");
const TRAIN: Name = Name::new("trainshop.train");
const POLL: Name = Name::new("trainshop.poll");
const FETCH: Name = Name::new("trainshop.fetch");
const RUNS: Name = Name::new("trainshop.runs");

pub const FILES: [(&str, &[u8]); 2] =
    [("model.safetensors", b"weights of a small model"), ("tokenizer.json", br#"{"vocab":[]}"#)];

#[derive(Clone, Copy)]
pub enum Reply {
    Normal,
    LostAcknowledgement,
    Unsettled,
    MissingReason,
    Measured(&'static str),
}

pub type Requests = Arc<Mutex<Vec<ComputeAsk>>>;

pub struct Connector {
    pin: Pin,
    reply: Reply,
    pub trains: Requests,
}

pub fn connector(reply: Reply) -> (Declaration, Connector) {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: RUNS, guarded: false }];
    d.verbs = vec![
        VerbDecl::write(
            TRAIN,
            Name::new("train.form.compute_ask"),
            Name::new("train.form.compute_state"),
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[RUNS],
        )
        .filling(ports::COMPUTE, ports::COMPUTE_TRAIN),
        VerbDecl::read(POLL, Name::new("train.form.compute_key"), Name::new("train.form.compute_state"))
            .filling(ports::COMPUTE, ports::COMPUTE_POLL),
        VerbDecl::read(FETCH, Name::new("train.form.compute_fetch"), Name::new("train.form.compute_bytes"))
            .filling(ports::COMPUTE, ports::COMPUTE_FETCH),
    ];
    d.ports_filled = vec![ports::COMPUTE];
    d.grant_asked.powers = [TRAIN, POLL, FETCH].into_iter().collect();
    d.words.error_words = vec![Name::new("trainshop.unreadable")];
    let service = Connector { pin: d.pin(), reply, trains: Requests::default() };
    (d, service)
}

pub fn timeline(text: &str) -> DataTimeline {
    let at = |step| TrainingBoundary { step, tokens: 100 * step };
    let mixture = MixturePin { definition: [1; 32], weights: [(text.to_string(), 1.0)].into() };
    let planned = PlannedPhase { from: at(0), mixture: mixture.clone() };
    let first = ExecutedPhase {
        from: at(0),
        to: at(10),
        mixture: mixture.clone(),
        parent: None,
        outcome: PhaseOutcome::Completed,
    };
    let failed = ExecutedPhase {
        from: at(10),
        to: at(20),
        outcome: PhaseOutcome::Failed,
        ..first.clone()
    };
    let restart = ExecutedPhase {
        from: at(15),
        to: at(25),
        mixture,
        parent: Some(ParentCheckpoint { step: 10, hash: [2; 32], reason: text.into() }),
        outcome: PhaseOutcome::Completed,
    };
    DataTimeline { planned: vec![planned], executed: vec![first, failed, restart] }
}

impl CompiledBody for Connector {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let error = |why| Refusal::new(Name::new("trainshop.unreadable"), why);
        let unreadable = |_| error("the request does not read");
        let input = postcard::from_bytes::<ActInput>(input).map_err(unreadable)?.args;
        let mut trains = self.trains.lock().unwrap();
        let output = if name == &TRAIN {
            trains.push(postcard::from_bytes(&input).map_err(unreadable)?);
            if matches!(self.reply, Reply::LostAcknowledgement | Reply::Unsettled) {
                return Err(error("the line dropped after the service took the run"));
            }
            bytes(&ComputeState::Running)
        } else if name == &FETCH {
            let ask: ComputeFetch = postcard::from_bytes(&input).map_err(unreadable)?;
            if !trains.iter().any(|sent| sent.key == ask.key) {
                return Err(error("no run of this service has that key"));
            }
            let (_, file) =
                FILES.into_iter().find(|(file, _)| *file == ask.name).expect("requested a declared output");
            let from = ask.from as usize;
            file[from..(from + ask.len as usize).min(file.len())].to_vec()
        } else {
            assert_eq!(*name, POLL);
            let ComputeKey { key, spec } = postcard::from_bytes(&input).map_err(unreadable)?;
            let state = match trains.iter().find(|sent| sent.key == key) {
                None => ComputeState::NotKnown,
                Some(_) if matches!(self.reply, Reply::Unsettled) => ComputeState::CannotTell,
                Some(sent) => {
                    assert_eq!(spec, sent.spec, "the poll uses the accepted spec");
                    let mut measures = vec![Measure { name: "loss".into(), value: 0.25 }];
                    let timeline = match self.reply {
                        Reply::MissingReason => {
                            let mut phases = timeline("notes.note");
                            phases.planned.clear();
                            phases.executed.last_mut().unwrap().parent.as_mut().unwrap().reason.clear();
                            Some(phases)
                        }
                        Reply::Measured(label) => {
                            measures.push(Measure { name: label.into(), value: 0.5 });
                            Some(timeline(label))
                        }
                        _ => None,
                    };
                    let probe = ProbeOutcome {
                        probe: "probe-1".into(),
                        training_argmax: 3,
                        export_argmax: 3,
                        max_logit_difference: 0.001,
                    };
                    let files = FILES.into_iter().map(|(file, content)| pin_of(file, content)).collect();
                    ComputeState::Ended { files, measures, timeline, key, spec, probes: vec![probe] }
                }
            };
            bytes(&state)
        };
        Ok(Answer { output, ..Answer::default() })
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

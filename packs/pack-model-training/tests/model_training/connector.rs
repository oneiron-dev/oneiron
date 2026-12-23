//! A stand-in connector pack that fills `train.compute` for a made-up training service: no such service is designed
//! (the brief's section 8), so its answers follow the port's own forms. It starts nothing and keeps no row: it
//! answers `Ended` with the files it holds, and their bytes stretch by stretch. A test chooses whether the pin it
//! declares for one file is that file's true hash.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{BlobHash, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_model_training::forms::{ComputeAsk, ComputeFetch, ComputeKey, ComputeState, FilePin, Measure, ProbeOutcome};
use pack_model_training::ports;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use pack_model_training::timeline::{DataTimeline, ExecutedPhase, MixturePin, ParentCheckpoint, PhaseOutcome, TrainingBoundary};

pub const PACK: Name = Name::new("trainshop");
const TRAIN: Name = Name::new("trainshop.train");
const POLL: Name = Name::new("trainshop.poll");
const FETCH: Name = Name::new("trainshop.fetch");
const RUNS: Name = Name::new("trainshop.runs");

/// The files the made-up service returns.
pub fn files() -> Vec<(String, Vec<u8>)> {
    vec![("model.safetensors".into(), b"weights of a small model".to_vec()), ("tokenizer.json".into(), b"{\"vocab\":[]}".to_vec())]
}

/// What the made-up service does wrong, one switch each; the default answers truly.
#[derive(Clone, Default)]
pub struct Faults {
    /// The pin of `tokenizer.json` names a hash its bytes do not have.
    pub one_wrong_hash: bool,
    /// The run's timeline restarts from an earlier checkpoint and names no reason.
    pub broken_timeline: bool,
    /// The train call answers `CannotTell` (the service may hold the run).
    pub cannot_tell_on_train: bool,
    /// A fetch answers one byte more than the stretch asked.
    pub reply_past_stretch: bool,
    /// The pin of `model.safetensors` names the largest length there is.
    pub length_past_ceiling: bool,
    /// A poll answers that the service ended the run without a result.
    pub failed_on_poll: bool,
    /// The train call answers that the service failed the run (it may have taken it, and billed it, first).
    pub failed_on_train: bool,
    /// The service's probe report says one probe's argmax flipped between the checkpoint and its export.
    pub flipped_probe: bool,
    /// The service's probe report adds a probe the pack never pinned.
    pub invented_probe: bool,
    /// The service returns, beside the recipe's files, one file the recipe does not write.
    pub extra_file: bool,
    /// The service answers `Ended` for another spec than the one asked about.
    pub other_spec: bool,
    /// The end's manifest names `tokenizer.json` twice.
    pub duplicate_file: bool,
    /// A fetch answers one byte, whatever stretch it was asked for.
    pub one_byte_stretches: bool,
    /// The train call reaches the service, which takes the run, and then its act is refused: as a stop between the
    /// service taking the run and the caller's commit.
    pub refused_after_train: bool,
    /// A poll answers `CannotTell` (the service may hold the run and cannot say).
    pub cannot_tell_on_poll: bool,
}

pub struct Connector {
    declaration: Declaration,
    faults: Faults,
    /// How many train calls reached the service.
    pub trains: Arc<AtomicU32>,
    /// How many fetches reached the service.
    pub fetches: Arc<AtomicU32>,
    /// The keys the service was asked to train: a poll or a fetch of another key is not this service's run.
    keys: Arc<std::sync::Mutex<std::collections::BTreeSet<core_pack_api::base::fingerprint::Id>>>,
}

pub fn connector(faults: Faults) -> (Declaration, Connector) {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: RUNS, guarded: false }];
    d.verbs = vec![
        VerbDecl::write(TRAIN, Name::new("train.form.compute_ask"), Name::new("train.form.compute_state"), classes::REVERSIBLE_WORK, Undo::Unstated, &[RUNS]).filling(ports::COMPUTE, ports::COMPUTE_TRAIN),
        VerbDecl::read(POLL, Name::new("train.form.compute_key"), Name::new("train.form.compute_state")).filling(ports::COMPUTE, ports::COMPUTE_POLL),
        VerbDecl::read(FETCH, Name::new("train.form.compute_fetch"), Name::new("train.form.compute_bytes")).filling(ports::COMPUTE, ports::COMPUTE_FETCH),
    ];
    d.ports_filled = vec![ports::COMPUTE];
    d.grant_asked.powers = [TRAIN, POLL, FETCH].into_iter().collect();
    d.words.error_words = vec![Name::new("trainshop.unreadable")];
    (d.clone(), Connector { declaration: d, faults, trains: Arc::default(), fetches: Arc::default(), keys: Arc::default() })
}

impl CompiledBody for Connector {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(Name::new("trainshop.unreadable"), "the request does not read");
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        let not_ours = || Refusal::new(Name::new("trainshop.unreadable"), "no run of this service has that key");
        let output = if name == &FETCH {
            let ask: ComputeFetch = postcard::from_bytes(&request).map_err(|_| unreadable())?;
            self.fetches.fetch_add(1, Ordering::SeqCst);
            if !self.keys.lock().expect("the keys").contains(&ask.key) {
                return Err(not_ours());
            }
            let bytes = files().into_iter().find(|(n, _)| n == &ask.name).map(|(_, b)| b).unwrap_or_default();
            let from = (ask.from as usize).min(bytes.len());
            let to = (from + ask.len as usize).min(bytes.len());
            let to = if self.faults.one_byte_stretches { to.min(from + 1) } else { to };
            let mut stretch = bytes[from..to].to_vec();
            if self.faults.reply_past_stretch {
                stretch.extend(std::iter::repeat_n(b'x', ask.len as usize + 1 - stretch.len()));
            }
            stretch
        } else {
            let pins = files()
                .into_iter()
                .map(|(name, bytes)| {
                    let hash = if self.faults.one_wrong_hash && name == "tokenizer.json" { BlobHash::of(b"other bytes") } else { BlobHash::of(&bytes) };
                    let length = if self.faults.length_past_ceiling && name == "model.safetensors" { u64::MAX } else { bytes.len() as u64 };
                    FilePin { name, bytes: length, hash }
                })
                .collect();
            let timeline = self.faults.broken_timeline.then(|| {
                let mixture = MixturePin { definition: [1; 32], weights: [("notes.note".to_string(), 1.0)].into() };
                let first = ExecutedPhase { from: TrainingBoundary::START, to: TrainingBoundary { step: 10, tokens: 1_000 }, mixture: mixture.clone(), parent: None, outcome: PhaseOutcome::Failed };
                let parent = Some(ParentCheckpoint { step: 5, hash: [2; 32], reason: String::new() });
                let again = ExecutedPhase { from: TrainingBoundary { step: 5, tokens: 500 }, to: TrainingBoundary { step: 20, tokens: 2_000 }, mixture, parent, outcome: PhaseOutcome::Completed };
                DataTimeline { planned: Vec::new(), executed: vec![first, again] }
            });
            if name == &TRAIN {
                // The service reads the training part, the base and the recipe: never a held-out part.
                let ask: ComputeAsk = postcard::from_bytes(&request).map_err(|_| unreadable())?;
                self.keys.lock().expect("the keys").insert(ask.key);
                self.trains.fetch_add(1, Ordering::SeqCst);
                if self.faults.refused_after_train {
                    return Err(Refusal::new(Name::new("trainshop.unreadable"), "the line dropped after the service took the run"));
                }
            }
            let state = if name == &POLL && self.faults.failed_on_poll {
                ComputeState::Failed { word: Name::new("trainshop.out_of_memory") }
            } else if name == &TRAIN && self.faults.failed_on_train {
                ComputeState::Failed { word: Name::new("trainshop.out_of_memory") }
            } else if name == &TRAIN && self.faults.cannot_tell_on_train {
                ComputeState::CannotTell
            } else if name == &POLL && self.faults.cannot_tell_on_poll {
                ComputeState::CannotTell
            } else if name == &TRAIN {
                ComputeState::Running
            } else {
                // A poll names the run's key and spec; the service answers for the run it was asked about.
                let asked: ComputeKey = postcard::from_bytes(&request).map_err(|_| unreadable())?;
                if !self.keys.lock().expect("the keys").contains(&asked.key) {
                    return Ok(Answer { output: postcard::to_allocvec(&ComputeState::NotKnown).expect("a state encodes"), ..Answer::default() });
                }
                let mut pins: Vec<FilePin> = pins;
                if self.faults.duplicate_file {
                    pins.push(pins[1].clone());
                }
                if self.faults.extra_file {
                    // Its pin matches what a fetch of it answers (no bytes): only its name is wrong.
                    pins.push(FilePin { name: "notes.txt".into(), bytes: 0, hash: BlobHash::of(b"") });
                }
                let spec = if self.faults.other_spec { core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("trainshop.spec"), &[b"another"]) } else { asked.spec };
                let mut probes = vec![ProbeOutcome { probe: "probe-1".into(), training_argmax: 3, export_argmax: if self.faults.flipped_probe { 4 } else { 3 }, max_logit_difference: 0.001 }];
                if self.faults.invented_probe {
                    probes.push(ProbeOutcome { probe: "probe-of-its-own".into(), training_argmax: 1, export_argmax: 1, max_logit_difference: 0.0 });
                }
                ComputeState::Ended { files: pins, measures: vec![Measure { name: "loss".into(), value: 0.25 }], timeline, key: asked.key, spec, probes }
            };
            postcard::to_allocvec(&state).expect("a state encodes")
        };
        Ok(Answer { output, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

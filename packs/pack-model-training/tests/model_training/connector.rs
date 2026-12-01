//! A stand-in connector pack that fills `train.compute` for a made-up training service: no such service is designed
//! (the brief's section 8), so its answers follow the port's own forms. It starts nothing and keeps no row: it
//! answers `Ended` with the files it holds, and their bytes stretch by stretch. A test chooses whether the pin it
//! declares for one file is that file's true hash.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{BlobHash, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_model_training::forms::{ComputeFetch, ComputeState, FilePin, Measure};
use pack_model_training::ports;

pub const PACK: Name = Name::new("trainshop");
const TRAIN: Name = Name::new("trainshop.train");
const POLL: Name = Name::new("trainshop.poll");
const FETCH: Name = Name::new("trainshop.fetch");
const RUNS: Name = Name::new("trainshop.runs");

/// The files the made-up service returns.
pub fn files() -> Vec<(String, Vec<u8>)> {
    vec![("model.safetensors".into(), b"weights of a small model".to_vec()), ("tokenizer.json".into(), b"{\"vocab\":[]}".to_vec())]
}

pub struct Connector {
    declaration: Declaration,
    /// True: the pin of `tokenizer.json` names a hash its bytes do not have.
    one_wrong_hash: bool,
}

pub fn connector(one_wrong_hash: bool) -> (Declaration, Connector) {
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
    (d.clone(), Connector { declaration: d, one_wrong_hash })
}

impl CompiledBody for Connector {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(Name::new("trainshop.unreadable"), "the request does not read");
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        let output = if name == &FETCH {
            let ask: ComputeFetch = postcard::from_bytes(&request).map_err(|_| unreadable())?;
            let bytes = files().into_iter().find(|(n, _)| n == &ask.name).map(|(_, b)| b).unwrap_or_default();
            let from = (ask.from as usize).min(bytes.len());
            let to = (from + ask.len as usize).min(bytes.len());
            bytes[from..to].to_vec()
        } else {
            let pins = files()
                .into_iter()
                .map(|(name, bytes)| {
                    let hash = if self.one_wrong_hash && name == "tokenizer.json" { BlobHash::of(b"other bytes") } else { BlobHash::of(&bytes) };
                    FilePin { name, bytes: bytes.len() as u64, hash }
                })
                .collect();
            let state = if name == &TRAIN { ComputeState::Running } else { ComputeState::Ended { files: pins, measures: vec![Measure { name: "loss".into(), value: 0.25 }] } };
            postcard::to_allocvec(&state).expect("a state encodes")
        };
        Ok(Answer { output, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

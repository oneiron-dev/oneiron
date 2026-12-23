//! A small pack that fills gpu-jobs' port `gpu.scope` for the scope `train.scope.trainer`: one machine with one
//! device, which keeps what it was asked to launch in rows of its own. A test ends a workload with the outputs the
//! trainer wrote by a verb of this pack: the machine's side of the port, which no order can reach. (Shaped after the
//! stand-in in gpu-jobs' own tests, its forms read from gpu-jobs' names page and crate.)

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{Batch, BlobHash, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use pack_gpu_jobs::forms::{
    DeviceFacts, End, REQUIRE_DEFAULT, RunningHere, ScopeFacts, ScopeKey, ScopeLaunch, ScopeOutput,
    ScopeOutputAsk, ScopeState, names as form,
};
use pack_gpu_jobs::{ports, scope_bounds, words};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const FILLER: &str = "trainer-scope";
const RUN: Name = Name::new("trainer-scope.run");
const ROWS: Name = Name::new("trainer-scope.rows");
const UNREADABLE: Name = Name::new("trainer-scope.unreadable");
/// A test's verb: the workload of a key ends with these outputs.
pub const FINISH: Name = Name::new("trainer-scope.finish");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Run {
    state: ScopeState,
    outputs: Vec<(String, Vec<u8>)>,
}

/// The input of `finish`: the attempt's key and the files the trainer wrote.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finish {
    pub key: Id,
    pub outputs: Vec<(String, Vec<u8>)>,
}

fn entry(last: &str) -> Name {
    Name::parse(&format!("{FILLER}.{last}")).expect("a name under the pack's own")
}

pub fn filler() -> (Declaration, TrainerScope) {
    let mut d = Declaration::new(Name::new(FILLER), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(RUN, RUN, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: ROWS,
        guarded: false,
    }];
    let read = |last: &str, operation: Name, request: Name, answer: Name| {
        VerbDecl::read(entry(last), request, answer).filling(ports::SCOPE, operation)
    };
    let write = |name: Name, input: Name| {
        VerbDecl::write(
            name,
            input,
            form::SCOPE_STATE,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[ROWS],
        )
    };
    d.verbs = vec![
        read(
            "describe",
            ports::SCOPE_DESCRIBE,
            form::NOTHING,
            form::SCOPE_FACTS,
        ),
        write(entry("launch"), form::SCOPE_LAUNCH).filling(ports::SCOPE, ports::SCOPE_LAUNCH),
        write(entry("stop"), form::SCOPE_KEY).filling(ports::SCOPE, ports::SCOPE_STOP),
        write(entry("forget"), form::SCOPE_KEY).filling(ports::SCOPE, ports::SCOPE_FORGET),
        write(entry("signal"), form::SCOPE_SIGNAL).filling(ports::SCOPE, ports::SCOPE_SIGNAL),
        read(
            "look_up",
            ports::SCOPE_LOOK_UP,
            form::SCOPE_KEY,
            form::SCOPE_STATE,
        ),
        read(
            "output",
            ports::SCOPE_OUTPUT,
            form::SCOPE_OUTPUT_ASK,
            form::SCOPE_OUTPUT_BYTES,
        ),
        write(FINISH, form::SCOPE_KEY),
    ];
    d.ports_filled = vec![ports::SCOPE];
    d.grant_asked.powers = [
        "describe", "launch", "stop", "forget", "signal", "look_up", "output",
    ]
    .into_iter()
    .map(entry)
    .collect();
    d.words.error_words = vec![UNREADABLE];
    (d.clone(), TrainerScope(d))
}

pub struct TrainerScope(Declaration);

fn read<T: DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    let unreadable = || Refusal::new(UNREADABLE, "the request does not read as the port's form");
    postcard::from_bytes(
        &postcard::from_bytes::<ActInput>(input)
            .map_err(|_| unreadable())?
            .args,
    )
    .map_err(|_| unreadable())
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn run(view: &dyn View, key: Id) -> Option<Run> {
    view.get(&RowKey::by_id(RUN, key))
        .and_then(|row| row.read())
}

fn put(cx: &ActContext, view: &dyn View, key: Id, run: &Run) -> Answer {
    let place = view
        .get(&RowKey::by_id(RUN, key))
        .map_or(cx.place, |row| row.place);
    Answer {
        output: encode(&run.state),
        batch: Batch::new().put(Draft::of(RowKey::by_id(RUN, key), RUN, place, run)),
        ..Answer::default()
    }
}

impl CompiledBody for TrainerScope {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let offered: Vec<Name> = REQUIRE_DEFAULT
            .iter()
            .chain(scope_bounds::MINIMUM_CONTRACT)
            .cloned()
            .collect();
        if name == &entry("describe") {
            let runs: Vec<(Id, Run)> = view
                .scan(&RUN, &[])
                .into_iter()
                .filter_map(|(key, row)| Some((Id::from_stored(&key)?, row.read()?)))
                .collect();
            let running: Vec<RunningHere> = runs
                .iter()
                .filter_map(|(key, run)| {
                    matches!(run.state, ScopeState::Running { .. }).then_some(RunningHere {
                        key: *key,
                        cutoff_at: None,
                    })
                })
                .collect();
            let ended: Vec<Id> = runs
                .iter()
                .filter(|(_, run)| matches!(run.state, ScopeState::Ended { .. }))
                .map(|(key, _)| *key)
                .collect();
            let device = DeviceFacts {
                id: "gpu0".into(),
                kind: Name::new("gpu"),
                memory_mib: 24_000,
                features: Vec::new(),
                held_by: running.first().map(|run| run.key),
                busy_until: None,
            };
            let machine = Id::of(Purpose::new("trainer-scope.machine"), &[b"the one machine"]);
            let facts = ScopeFacts {
                machine,
                scopes: vec![Name::new("train.scope.trainer")],
                bounds: offered,
                tools: Vec::new(),
                warm: Vec::new(),
                devices: vec![device],
                threads_total: 16,
                threads_free: 16,
                memory_total_mib: 64_000,
                memory_free_mib: 64_000,
                disk_free_mib: 100_000,
                running,
                ended,
                ready: true,
                drained_since: None,
            };
            return Ok(Answer {
                output: encode(&facts),
                ..Answer::default()
            });
        }
        if name == &entry("launch") {
            let ask: ScopeLaunch = read(input)?;
            let run = run(view, ask.key).unwrap_or(Run {
                state: ScopeState::Running {
                    cutoff_at: ask.cutoff_at,
                },
                outputs: Vec::new(),
            });
            return Ok(put(cx, view, ask.key, &run));
        }
        if name == &entry("output") {
            let ask: ScopeOutputAsk = read(input)?;
            let bytes = run(view, ask.key)
                .and_then(|run| run.outputs.into_iter().find(|(name, _)| name == &ask.name))
                .map(|(_, bytes)| bytes)
                .unwrap_or_default();
            return Ok(Answer {
                output: bytes
                    .get(ask.from as usize..(ask.from + ask.len) as usize)
                    .unwrap_or_default()
                    .to_vec(),
                ..Answer::default()
            });
        }
        if name == &FINISH {
            let done: Finish = read(input)?;
            let outputs = done
                .outputs
                .iter()
                .map(|(name, bytes)| ScopeOutput {
                    name: name.clone(),
                    hash: BlobHash::of(bytes),
                    bytes: bytes.len() as u64,
                })
                .collect();
            let end = End {
                cause: words::EXITED,
                occupied_ms: 1_000,
                exit: Some(0),
                checkpoint: None,
            };
            return Ok(put(
                cx,
                view,
                done.key,
                &Run {
                    state: ScopeState::Ended { end, outputs },
                    outputs: done.outputs,
                },
            ));
        }
        if name == &entry("signal") {
            return Ok(Answer {
                output: encode(&ScopeState::NotKnown),
                ..Answer::default()
            });
        }
        let ScopeKey { key } = read(input)?;
        let state = run(view, key);
        if name == &entry("look_up") {
            return Ok(Answer {
                output: encode(&state.map_or(ScopeState::NotKnown, |run| run.state)),
                ..Answer::default()
            });
        }
        let Some(before) = state else {
            return Ok(Answer {
                output: encode(&ScopeState::NotKnown),
                ..Answer::default()
            });
        };
        if name == &entry("forget") {
            return Ok(put(
                cx,
                view,
                key,
                &Run {
                    outputs: Vec::new(),
                    ..before
                },
            ));
        }
        let end = End {
            cause: words::STOPPED,
            occupied_ms: 0,
            exit: None,
            checkpoint: None,
        };
        Ok(put(
            cx,
            view,
            key,
            &Run {
                state: ScopeState::Ended {
                    end,
                    outputs: Vec::new(),
                },
                ..before
            },
        ))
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

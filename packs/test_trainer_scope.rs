#![cfg(test)]
//! One GPU behind the real gpu.scope port. Only the test's FINISH verb supplies trainer output.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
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
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub const FILLER: &str = "trainer-scope";
pub const FINISH: Name = Name::new("trainer-scope.finish");
const RUN: Name = Name::new("trainer-scope.run");
const ROWS: Name = Name::new("trainer-scope.rows");
const UNREADABLE: Name = Name::new("trainer-scope.unreadable");

#[derive(Serialize, Deserialize)]
struct Run {
    state: ScopeState,
    outputs: Vec<(String, Vec<u8>)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finish {
    pub key: Id,
    pub outputs: Vec<(String, Vec<u8>)>,
}

pub struct TrainerScope {
    scope: Name,
    pin: Pin,
}

fn entry(last: &str) -> Name {
    Name::parse(&format!("{FILLER}.{last}")).unwrap()
}

pub fn filler(scope: Name) -> (Declaration, TrainerScope) {
    let mut d = Declaration::new(Name::new(FILLER), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds.push(KindDecl::new(RUN, RUN, Shape::Table));
    d.effects.push(EffectDecl {
        name: ROWS,
        guarded: false,
    });
    let read = |verb, operation, input, output| {
        VerbDecl::read(entry(verb), input, output).filling(ports::SCOPE, operation)
    };
    let write = |name, input| {
        VerbDecl::write(
            name,
            input,
            form::SCOPE_STATE,
            REVERSIBLE_WORK,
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
    ];
    d.ports_filled.push(ports::SCOPE);
    d.grant_asked
        .powers
        .extend(d.verbs.iter().map(|v| v.name.clone()));
    d.verbs.push(write(FINISH, form::SCOPE_KEY));
    d.words.error_words.push(UNREADABLE);
    let pin = d.pin();
    (d, TrainerScope { scope, pin })
}

fn read<T: DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes::<ActInput>(input)
        .and_then(|frame| postcard::from_bytes(&frame.args))
        .map_err(|_| Refusal::new(UNREADABLE, "the request does not read as the port's form"))
}

fn answer(value: &impl Serialize) -> Answer {
    Answer {
        output: postcard::to_allocvec(value).unwrap(),
        ..Answer::default()
    }
}

fn facts(scope: &Name, view: &dyn View) -> ScopeFacts {
    let mut running = Vec::new();
    let mut ended = Vec::new();
    for (key, row) in view.scan(&RUN, &[]) {
        let key = Id::from_stored(&key).expect("attempt id");
        match row.read::<Run>().unwrap().state {
            ScopeState::Running { .. } => running.push(RunningHere {
                key,
                cutoff_at: None,
            }),
            ScopeState::Ended { .. } => ended.push(key),
            _ => {}
        }
    }
    let device = DeviceFacts {
        id: "gpu0".into(),
        kind: Name::new("gpu"),
        memory_mib: 24_000,
        features: vec![],
        held_by: running.first().map(|r| r.key),
        busy_until: None,
    };
    ScopeFacts {
        machine: Id::of(Purpose::new("trainer-scope.machine"), &[b"the one machine"]),
        scopes: vec![scope.clone()],
        bounds: REQUIRE_DEFAULT
            .iter()
            .chain(scope_bounds::MINIMUM_CONTRACT)
            .cloned()
            .collect(),
        tools: vec![],
        warm: vec![],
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
    }
}

fn ended(outputs: Vec<(String, Vec<u8>)>, exit: Option<i32>) -> Run {
    let (cause, occupied_ms) = match exit {
        Some(_) => (words::EXITED, 1_000),
        None => (words::STOPPED, 0),
    };
    let end = End {
        cause,
        occupied_ms,
        exit,
        checkpoint: None,
    };
    let files = outputs
        .iter()
        .map(|(name, b)| ScopeOutput {
            name: name.clone(),
            hash: BlobHash::of(b),
            bytes: b.len() as u64,
        })
        .collect();
    Run {
        state: ScopeState::Ended {
            end,
            outputs: files,
        },
        outputs,
    }
}

impl CompiledBody for TrainerScope {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let run = |key| {
            view.get(&RowKey::by_id(RUN, key))
                .and_then(|r| r.read::<Run>())
        };
        let put = |key, run: Run| {
            let key = RowKey::by_id(RUN, key);
            let place = view.get(&key).map_or(cx.place, |row| row.place);
            let row = Draft::of(key, RUN, place, &run);
            Answer {
                batch: Batch::new().put(row),
                ..answer(&run.state)
            }
        };
        if name == &entry("describe") {
            return Ok(answer(&facts(&self.scope, view)));
        }
        if name == &entry("signal") {
            return Ok(answer(&ScopeState::NotKnown));
        }
        if name == &FINISH {
            let Finish { key, outputs } = read(input)?;
            return Ok(put(key, ended(outputs, Some(0))));
        }
        if name == &entry("launch") {
            let ScopeLaunch { key, cutoff_at, .. } = read(input)?;
            let next = run(key).unwrap_or(Run {
                state: ScopeState::Running { cutoff_at },
                outputs: vec![],
            });
            return Ok(put(key, next));
        }
        if name == &entry("output") {
            let ScopeOutputAsk {
                key,
                name,
                from,
                len,
            } = read(input)?;
            let output = run(key)
                .and_then(|r| r.outputs.into_iter().find(|(n, _)| n == &name))
                .and_then(|(_, b)| {
                    b.get(from as usize..(from + len) as usize)
                        .map(<[u8]>::to_vec)
                })
                .unwrap_or_default();
            return Ok(Answer {
                output,
                ..Answer::default()
            });
        }
        let ScopeKey { key } = read(input)?;
        let Some(mut record) = run(key) else {
            return Ok(answer(&ScopeState::NotKnown));
        };
        if name == &entry("look_up") {
            return Ok(answer(&record.state));
        }
        if name == &entry("forget") {
            record.outputs.clear();
        } else {
            assert_eq!(name, &entry("stop"));
            record = ended(vec![], None);
        }
        Ok(put(key, record))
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

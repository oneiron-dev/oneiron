//! A scripted guest at the code-mode boundary. Imports, grants and held calls
//! still pass through the Gate.

use super::{LIST, PUT};
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use core_pack_api::runner::{GuestStep, ImportAnswer, InProgramFence, InProgramGuest, TrapText};
use forms_dispatch::{Cause, WakeArgs};
use pack_code_mode::forms::GuestInput;
use proofs_host::models::{encode, id};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum Script {
    Count,
    Wake,
    Flaky,
    Read,
    Poll,
    CheckList,
    CheckDispatch,
    Write,
}

#[derive(Deserialize)]
pub struct Run {
    pub at: u64,
    pub value: Option<String>,
}

#[derive(Default)]
pub struct Runner(pub Mutex<Vec<Run>>);

struct Guest {
    script: Script,
    number: usize,
    prior: Option<String>,
    trap: Option<String>,
    pending: Option<Name>,
}

impl InProgramFence for Runner {
    fn load(
        &self,
        code: &[u8],
        input: &[u8],
        _: &mut u64,
    ) -> Result<Box<dyn InProgramGuest>, Name> {
        let input: GuestInput = proofs_host::decode(input);
        let run: Run = serde_json::from_slice(&input.input).unwrap();
        let prior = run.value.clone();
        let mut runs = self.0.lock().unwrap();
        runs.push(run);
        Ok(Box::new(Guest {
            script: serde_json::from_slice(code).unwrap(),
            number: runs.len(),
            prior,
            trap: None,
            pending: None,
        }))
    }
}

fn done(value: String, wake: Option<String>) -> GuestStep {
    let output = match wake {
        Some(words) => json!({"action":"wake", "value":value, "words":words}),
        None => json!({"action":"nothing", "value":value}),
    };
    GuestStep::Done {
        output: serde_json::to_vec(&output).unwrap(),
    }
}

impl InProgramGuest for Guest {
    fn step(&mut self, answer: Option<ImportAnswer>, _: &mut u64) -> GuestStep {
        use Script::*;
        if let Some(answer) = answer {
            let import = self.pending.take().expect("answered import");
            return match answer {
                ImportAnswer::Answered { output } => {
                    let notes: Vec<String> = proofs_host::decode(&output);
                    let joined = notes.join(",");
                    match self.script {
                        Read => done(joined.clone(), Some(format!("saw: {joined}"))),
                        Poll => done(format!("saw: {joined}"), None),
                        _ => panic!("unexpectedly allowed {:?}", self.script),
                    }
                }
                ImportAnswer::Refused { word }
                    if matches!(self.script, CheckList | CheckDispatch) =>
                {
                    done(format!("{import}:refused:{word}"), None)
                }
                ImportAnswer::Refused { word } | ImportAnswer::DoneNotAtHand { word } => {
                    self.trap = Some(format!("{import} refused: {word}"));
                    GuestStep::Trapped { word }
                }
            };
        }
        let (import, args) = match self.script {
            Count | Wake => {
                let n = self
                    .prior
                    .as_deref()
                    .map_or(0, |s| s.parse::<usize>().unwrap())
                    + 1;
                let wake = matches!(self.script, Wake) || n >= 4;
                return done(n.to_string(), wake.then(|| format!("reached {n}")));
            }
            Flaky if self.number == 3 => return done("ok-3".into(), None),
            Flaky => {
                self.trap = Some(format!("upstream error at try {}", self.number));
                return GuestStep::Trapped {
                    word: Name::new("watch.boom"),
                };
            }
            CheckDispatch => {
                let kind = Name::new("timers.occurrence");
                let args = WakeArgs {
                    agent: id("agent"),
                    cause: Cause {
                        row: RowKey::new(kind.clone(), vec![1]),
                        kind,
                    },
                    line: None,
                    class: None,
                    job: None,
                    from: None,
                    facet_id: None,
                };
                (Name::new("dispatch.wake"), encode(&args))
            }
            Write => (PUT, encode(&"from watch")),
            Read | Poll | CheckList => (LIST, encode(&())),
        };
        self.pending = Some(import.clone());
        GuestStep::Import { import, args }
    }

    fn trap_text(&mut self) -> Option<TrapText> {
        self.trap.take().map(|s| TrapText::new(&s))
    }
}

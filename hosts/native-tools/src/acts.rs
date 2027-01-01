//! A builder program runs in the vault while its harness waits outside. Each act
//! replays completed calls from the same initial state until it reaches an untold
//! call. Only the final result carries state into the next act.

use super::{
    Assignment, CallerPort, Id, Moment, Name, NativeToolRunner, Place, Refusal, ToolAction, Work,
    problem,
};
use pack_code_mode::forms::{encode, read};
use pack_program::builder::{Act, Asked, Change, Done, Next, Stood, Told, Words};
use pack_program::forms::{ProcessAnswer, RunArgs, RunSeen};
use serde::{Deserialize, Serialize};
use std::vec::IntoIter;

// Borrow while encoding the runner. A replay owns the decoded state.
#[derive(Serialize, Deserialize)]
struct Laid<A = Assignment, W = Work> {
    turn: Id,
    ask: u32,
    assignment: A,
    work: W,
}

// The harness receives refusal details. The program sees only the refusal word.
#[derive(Default, Serialize, Deserialize)]
struct Left {
    work: Work,
    refused: Vec<Refusal>,
}

fn resume(stood: Option<Stood>, turn: Id, ask: u32) -> Result<Option<Left>, Refusal> {
    stood
        .filter(|state| (state.turn, state.ask) == (turn, ask))
        .map(|state| read(&state.work).ok_or_else(|| problem("The work does not read")))
        .transpose()
}

impl NativeToolRunner {
    /// This runner as the acts of the program that answers the `ask`-th ask of `turn` are served from it.
    pub fn lay(&self, turn: Id, ask: u32) -> Vec<u8> {
        encode(&Laid {
            turn,
            ask,
            assignment: &self.assignment,
            work: &self.work,
        })
    }

    /// Takes the work over from where the acts of that program left it, when it made any: `stood` is what the vault
    /// keeps of the builder's acts. The refusals its next ask is told the reasons of, each one once.
    pub fn take_over(
        &mut self,
        turn: Id,
        ask: u32,
        stood: Option<Stood>,
    ) -> Result<Vec<Refusal>, Refusal> {
        let Some(left) = resume(stood, turn, ask)? else {
            return Ok(Vec::new());
        };
        self.work = left.work;
        Ok(left.refused)
    }

    fn act(&mut self, port: &mut dyn CallerPort, act: Act) -> Result<Done, Refusal> {
        if self.work.ended.is_some() {
            return Err(problem("The turn is ended: nothing is done after that"));
        }
        let (said, commit) = match act {
            Act::Claim => {
                self.step(port, ToolAction::Claim)?;
                ("the task is yours", None)
            }
            Act::Plan(Words { text }) => {
                self.step(port, ToolAction::Plan { text })?;
                ("the plan is kept", None)
            }
            Act::Edit(Change { before, after }) => {
                // The program verb has two strings. An empty match is never a text edit, so it can
                // carry a structured change without reinterpreting any valid replacement.
                let action = if before.is_empty() {
                    match Self::parse_action(&after)? {
                        action @ (ToolAction::DeleteFile { .. } | ToolAction::EditBatch { .. }) => {
                            action
                        }
                        _ => return Err(problem("Expected delete_file or edit_batch")),
                    }
                } else {
                    ToolAction::Edit {
                        path: None,
                        before,
                        after,
                    }
                };
                let edited = self.step(port, action)?;
                ("the edit is committed", edited.commit)
            }
            Act::Check => {
                let head = self.start_check(port)?;
                ("the check runs: the next ask tells its result", Some(head))
            }
            Act::HandIn(Words { text }) => {
                let handed = self.step(port, ToolAction::HandIn { text })?;
                ("the commit is handed in", handed.commit)
            }
            Act::End(Words { text }) => {
                self.end(port, text)?;
                ("the turn ends with this program", None)
            }
        };
        Ok(Done {
            said: said.into(),
            commit,
        })
    }
}

/// What an act does next, as `pack_program::builder` asks it: `laid` is what [`NativeToolRunner::lay`] gave. `None`: one
/// of the two does not read.
pub fn next(laid: &[u8], asked: &[u8]) -> Option<Vec<u8>> {
    let laid: Laid = read(laid)?;
    let asked: Asked = read(asked)?;
    let (turn, ask) = (laid.turn, laid.ask);
    let mut left = resume(asked.stood, turn, ask).ok()?.unwrap_or(Left {
        work: laid.work,
        refused: Vec::new(),
    });
    let mut runner = NativeToolRunner {
        assignment: laid.assignment,
        work: left.work,
    };
    let mut calls = Calls {
        builder: asked.builder,
        told: asked.told.into_iter(),
        next: None,
    };
    let end = runner.act(&mut calls, asked.act);
    if let Some(next) = calls.next {
        return Some(encode(&next));
    }
    if let Err(refusal) = &end
        && !left.refused.contains(refusal)
    {
        left.refused.push(refusal.clone());
    }
    left.work = runner.work;
    let stood = Stood {
        turn,
        ask,
        work: encode(&left),
    };
    Some(encode(&Next::Over { stood, end }))
}

/// The calls of one act: what the first of them came to is told again, and the one after them is the next to make.
struct Calls {
    builder: Id,
    told: IntoIter<Told>,
    next: Option<Next>,
}

impl Calls {
    /// Every step ends at its first refusal, so this ends the act here: its call is not made yet.
    fn ask(&mut self, next: Next) -> Refusal {
        self.next.get_or_insert(next);
        problem("The call is not made yet")
    }
}

impl CallerPort for Calls {
    fn call_verb(&mut self, verb: Name, place: Place, args: Vec<u8>) -> Result<Vec<u8>, Refusal> {
        self.told
            .next()
            .unwrap_or_else(|| Err(self.ask(Next::Call { place, verb, args })))
    }

    /// Nothing is waited for inside an act.
    fn now(&self) -> Moment {
        Moment(0)
    }

    fn is_direct(&self) -> bool {
        true
    }

    fn replaying_run(&self) -> bool {
        !self.told.as_slice().is_empty()
    }

    fn run_now(
        &mut self,
        request: &RunArgs,
        ready: &dyn Fn() -> Result<(), Refusal>,
    ) -> Option<Result<RunSeen, Refusal>> {
        let Some(told) = self.told.next() else {
            // Asked before the run alone: once it ran, the worktree stands at another commit.
            return Some(ready().and_then(|()| Err(self.ask(Next::Run(request.clone())))));
        };
        Some(told.and_then(|answer| {
            let ended: ProcessAnswer = serde_json::from_slice(&answer)
                .map_err(|_| problem("What the run came to does not read"))?;
            Ok(pack_program::run_seen(request.clone(), self.builder, ended))
        }))
    }
}

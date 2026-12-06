//! The body: keep the run and ask the host, keep what became of it, read it.

use crate::forms::{Differs, ProcessAnswer, ProcessRequest, RunArgs, RunRow, RunSeen, Started, State};
use crate::{HOST, METHOD, PATH, PORT, PORT_RUN, RUN_ROW, SENT_ROW, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, FarAnswer, HookOutcome, HookPoint, OutcomeTold, OutsideOutcome, Pin, PortCall, RequestFrame};

pub struct ProgramBody;

/// The fewest last lines the host is asked to keep.
const KEEP: usize = 20;

fn args<T: serde::de::DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    let bad = |what: &str| Refusal::new(words::INPUT_UNREADABLE, what.to_string());
    let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad("the input is no frame"))?;
    postcard::from_bytes(&frame.args).map_err(|_| bad("the arguments are not the verb's form"))
}

fn out<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn run_key(work: &str) -> RowKey {
    RowKey::new(RUN_ROW, work.as_bytes().to_vec())
}

/// The lines of a text that say something, without the blanks at their ends.
fn lines_of(text: &str) -> Vec<&str> {
    text.lines().map(str::trim_end).filter(|line| !line.is_empty()).collect()
}

/// The output held against the expected output: the expected lines must be the last lines printed. None: it passed.
pub fn held_against(expect: &str, printed: &[String]) -> Option<Differs> {
    let expected = lines_of(expect);
    let printed: Vec<&str> = printed.iter().map(|line| line.trim_end()).filter(|line| !line.is_empty()).collect();
    let skip = printed.len().saturating_sub(expected.len());
    let missing = expected.len() - (printed.len() - skip);
    for (i, want) in expected.iter().enumerate() {
        let got = if i < missing { "" } else { printed[skip + i - missing] };
        if got != *want {
            return Some(Differs { line: i as u32 + 1, expected: (*want).to_string(), printed: got.to_string() });
        }
    }
    None
}

impl ProgramBody {
    fn run(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let asked: RunArgs = args(input)?;
        if view.get(&run_key(&asked.work)).is_some() {
            return Err(Refusal::new(words::WORK_KEPT, format!("a run is already kept under the work id {}", asked.work)));
        }
        let keep = lines_of(&asked.expect).len().max(KEEP) as u32;
        let request = ProcessRequest { worktree: asked.worktree.clone(), command: asked.command.clone(), env: asked.env.clone(), keep };
        let frame = RequestFrame { host: HOST.into(), method: METHOD.into(), path: PATH.into(), body: serde_json::to_vec(&request).expect("plain data"), ..RequestFrame::default() };
        core.call_port(&PortCall::new(PORT, PORT_RUN), &frame.encode(), None).journalled()?;
        let started = Started { work: asked.work.clone(), state: State::Running };
        let work = asked.work.clone();
        let row = RunRow { asked, who: cx.actor.id, machine: None, state: State::Running, exit: None, millis: 0, last_lines: Vec::new(), last_error_lines: Vec::new(), not_started: None };
        let batch = Batch::new()
            .put(Draft::of(run_key(&work), RUN_ROW, cx.place, &row))
            .put(Draft::of(RowKey::new(SENT_ROW, cx.act.to_stored().to_vec()), SENT_ROW, cx.place, &work));
        Ok(Answer { batch, output: out(&started), ..Answer::default() })
    }

    /// The work a told outcome belongs to: by the act it was sent under, else the one run that is still running.
    fn work_of(view: &dyn View, told: &OutcomeTold) -> Option<String> {
        if let Some(work) = view.get(&RowKey::new(SENT_ROW, told.act.to_stored().to_vec())).and_then(|row| row.read::<String>()) {
            return Some(work);
        }
        let mut running = view.scan(&RUN_ROW, b"").into_iter().filter_map(|(_, row)| row.read::<RunRow>()).filter(|run| run.state == State::Running);
        match (running.next(), running.next()) {
            (Some(run), None) => Some(run.asked.work),
            _ => None,
        }
    }

    fn outcome(&self, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let told: OutcomeTold = args(input)?;
        let Some(work) = Self::work_of(view, &told) else { return Ok(Answer::default()) };
        let Some(kept) = view.get(&run_key(&work)) else { return Ok(Answer::default()) };
        let Some(mut run) = kept.read::<RunRow>() else { return Ok(Answer::default()) };
        run.machine = Some(kept.stamp.machine);
        match told.outcome {
            OutsideOutcome::Sent { answer } => match FarAnswer::read(&answer).and_then(|far| serde_json::from_slice::<ProcessAnswer>(&far.body).ok()) {
                Some(ended) => {
                    run.state = State::Ended;
                    run.exit = ended.exit;
                    run.millis = ended.millis;
                    run.last_lines = ended.out;
                    run.last_error_lines = ended.err;
                }
                None => run.state = State::Cut,
            },
            // The host could not start it (no such folder): it did not run.
            OutsideOutcome::Failed { word } if word.as_str() == "gate.send_failed" => {
                run.state = State::Ended;
                run.not_started = Some(word.as_str().to_string());
            }
            // The host stopped while the program ran: nobody saw its end.
            OutsideOutcome::Failed { .. } | OutsideOutcome::NotConfirmed => run.state = State::Cut,
        }
        Ok(Answer { batch: Batch::new().put(Draft::of(run_key(&work), RUN_ROW, kept.place, &run)), output: out(&()), ..Answer::default() })
    }

    fn read(&self, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let work: String = args(input)?;
        let kept = view.get(&run_key(&work)).ok_or_else(|| Refusal::new(words::NO_SUCH_RUN, format!("no run is kept under the work id {work}")))?;
        let run: RunRow = kept.read().ok_or_else(|| Refusal::new(words::NO_SUCH_RUN, "the kept run does not read"))?;
        let differs = if run.state == State::Ended { held_against(&run.asked.expect, &run.last_lines) } else { None };
        let reads = match (run.state, &differs) {
            (State::Running, _) => "running",
            (State::Cut, _) => "cut",
            (State::Ended, None) if run.not_started.is_none() => "done command passed",
            (State::Ended, _) => "did not print what it should",
        };
        let seen = RunSeen {
            work,
            who: run.who,
            machine: run.machine.or(Some(kept.stamp.machine)),
            worktree: run.asked.worktree,
            command: run.asked.command,
            expect: run.asked.expect,
            state: run.state,
            exit: run.exit,
            seconds: run.millis / 1000,
            millis: run.millis,
            last_lines: run.last_lines,
            last_error_lines: run.last_error_lines,
            reads: reads.to_string(),
            differs,
            not_started: run.not_started,
        };
        Ok(Answer { output: out(&seen), ..Answer::default() })
    }
}

impl CompiledBody for ProgramBody {
    fn pin(&self) -> Pin {
        crate::declaration().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        match name {
            _ if name == &verbs::RUN => self.run(cx, view, input, core),
            _ if name == &verbs::READ => self.read(view, input),
            _ if name == &verbs::OUTCOME => self.outcome(view, input),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, "not a verb of program")),
        }
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::held_against;

    fn printed(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| (*line).to_string()).collect()
    }

    #[test]
    fn the_expected_lines_are_the_last_lines_printed_or_the_first_line_that_differs_is_named() {
        assert_eq!(held_against("7 of 7 green\n", &printed(&["building", "7 of 7 green", ""])), None);
        let differs = held_against("7 of 7 green", &printed(&["building", "6 of 7 green"])).expect("it differs");
        assert_eq!((differs.line, differs.expected.as_str(), differs.printed.as_str()), (1, "7 of 7 green", "6 of 7 green"));
        let short = held_against("a\nb", &printed(&["b"])).expect("a line is missing");
        assert_eq!((short.line, short.expected.as_str(), short.printed.as_str()), (1, "a", ""));
    }
}

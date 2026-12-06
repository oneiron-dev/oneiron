//! The body: keep the run and ask the host, keep what became of it, read it.

use crate::forms::{Differs, HandInArgs, LandArgs, LandState, LandingSeen, ProcessAnswer, ProcessRequest, RunArgs, RunRow, RunSeen, Started, State};
use crate::{HOST, LAND_SCRIPT, LAND_SENT_ROW, LANDING_ROW, METHOD, PATH, PORT, PORT_RUN, RUN_ROW, SENT_ROW, verbs, words};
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

fn landing_key(work: &str) -> RowKey {
    RowKey::new(LANDING_ROW, work.as_bytes().to_vec())
}

fn reads_of(state: LandState) -> &'static str {
    match state {
        LandState::HandedIn => "handed-in",
        LandState::Landing => "landing",
        LandState::Landed => "landed",
        LandState::Stopped => "stopped by the scan",
        LandState::HandedBack => "handed back",
        LandState::Failed => "failed",
        LandState::Cut => "cut",
    }
}

/// What the landing program's last `LAND ...` line says, kept on the row.
pub fn landing_told(landing: &mut LandingSeen, ended: &ProcessAnswer) {
    let told = ended.out.iter().rev().find_map(|line| line.trim_end().strip_prefix("LAND "));
    let Some(told) = told else {
        landing.state = LandState::Failed;
        landing.why = Some(format!("the landing program printed no LAND line (exit {:?}): {}", ended.exit, ended.err.last().cloned().unwrap_or_default()));
        return;
    };
    let (word, rest) = told.split_once(' ').unwrap_or((told, ""));
    let (head, tail) = match rest.split_once(" | ") {
        Some((head, tail)) => (head.trim(), tail.trim()),
        None => (rest.trim_end_matches(" |").trim(), ""),
    };
    let list = |text: &str, sep: &str| text.split(sep).map(str::trim).filter(|item| !item.is_empty()).map(str::to_string).collect::<Vec<_>>();
    match word {
        "landed" => {
            landing.state = LandState::Landed;
            landing.commit = Some(head.to_string());
            landing.scan = Some(tail.to_string());
        }
        "stopped" => {
            landing.state = LandState::Stopped;
            landing.hits = list(tail, ", ");
            landing.scan = Some(format!("ran before the push: {head} hit(s): {tail}; nothing was pushed"));
        }
        "handed-back" => {
            landing.state = LandState::HandedBack;
            landing.why = Some(head.to_string());
            landing.files = list(tail, " ");
        }
        _ => {
            landing.state = LandState::Failed;
            landing.why = Some(rest.to_string());
        }
    }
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

    fn hand_in(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let asked: HandInArgs = args(input)?;
        let _ = view;
        let landing = LandingSeen {
            work: asked.work.clone(),
            repo: asked.repo,
            branch: asked.branch,
            head: asked.head,
            handed_in_by: cx.actor.id,
            state: LandState::HandedIn,
            reads: reads_of(LandState::HandedIn).to_string(),
            target: None,
            remote: None,
            landed_by: None,
            machine: None,
            commit: None,
            scan: None,
            hits: Vec::new(),
            files: Vec::new(),
            why: None,
        };
        let batch = Batch::new().put(Draft::of(landing_key(&asked.work), LANDING_ROW, cx.place, &landing));
        Ok(Answer { batch, output: out(&landing), ..Answer::default() })
    }

    fn land(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let asked: LandArgs = args(input)?;
        let not_in = || Refusal::new(words::NOT_HANDED_IN, format!("nothing is handed in under the work id {}", asked.work));
        let kept = view.get(&landing_key(&asked.work)).ok_or_else(not_in)?;
        let mut landing: LandingSeen = kept.read().ok_or_else(not_in)?;
        let env = vec![
            ("LAND_WORK".to_string(), landing.work.clone()),
            ("LAND_BRANCH".to_string(), landing.branch.clone()),
            ("LAND_HEAD".to_string(), landing.head.clone()),
            ("LAND_TARGET".to_string(), asked.target.clone()),
            ("LAND_REMOTE".to_string(), asked.remote.clone()),
            ("LAND_PRIVATE".to_string(), asked.private.clone()),
        ];
        let request = ProcessRequest { worktree: landing.repo.clone(), command: LAND_SCRIPT.to_string(), env, keep: KEEP as u32 };
        let frame = RequestFrame { host: HOST.into(), method: METHOD.into(), path: PATH.into(), body: serde_json::to_vec(&request).expect("plain data"), ..RequestFrame::default() };
        core.call_port(&PortCall::new(PORT, PORT_RUN), &frame.encode(), None).journalled()?;
        landing.state = LandState::Landing;
        landing.reads = reads_of(LandState::Landing).to_string();
        landing.target = Some(asked.target);
        landing.remote = Some(asked.remote);
        landing.landed_by = Some(cx.actor.id);
        landing.commit = None;
        landing.scan = None;
        landing.hits.clear();
        landing.files.clear();
        landing.why = None;
        let batch = Batch::new()
            .put(Draft::of(landing_key(&landing.work), LANDING_ROW, cx.place, &landing))
            .put(Draft::of(RowKey::new(LAND_SENT_ROW, cx.act.to_stored().to_vec()), LAND_SENT_ROW, cx.place, &landing.work));
        Ok(Answer { batch, output: out(&landing), ..Answer::default() })
    }

    /// The landing a told outcome belongs to: by the act it was sent under, else the one landing in flight when no
    /// run is running.
    fn landing_of(view: &dyn View, told: &OutcomeTold) -> Option<String> {
        if let Some(work) = view.get(&RowKey::new(LAND_SENT_ROW, told.act.to_stored().to_vec())).and_then(|row| row.read::<String>()) {
            return Some(work);
        }
        if view.get(&RowKey::new(SENT_ROW, told.act.to_stored().to_vec())).is_some() {
            return None;
        }
        if view.scan(&RUN_ROW, b"").into_iter().filter_map(|(_, row)| row.read::<RunRow>()).any(|run| run.state == State::Running) {
            return None;
        }
        let mut landing = view.scan(&LANDING_ROW, b"").into_iter().filter_map(|(_, row)| row.read::<LandingSeen>()).filter(|landing| landing.state == LandState::Landing);
        match (landing.next(), landing.next()) {
            (Some(landing), None) => Some(landing.work),
            _ => None,
        }
    }

    fn land_outcome(&self, view: &dyn View, work: &str, told: OutcomeTold) -> Result<Answer, Refusal> {
        let Some(kept) = view.get(&landing_key(work)) else { return Ok(Answer::default()) };
        let Some(mut landing) = kept.read::<LandingSeen>() else { return Ok(Answer::default()) };
        landing.machine = Some(kept.stamp.machine);
        match told.outcome {
            OutsideOutcome::Sent { answer } => match FarAnswer::read(&answer).and_then(|far| serde_json::from_slice::<ProcessAnswer>(&far.body).ok()) {
                Some(ended) => landing_told(&mut landing, &ended),
                None => landing.state = LandState::Cut,
            },
            OutsideOutcome::Failed { word } if word.as_str() == "gate.send_failed" => {
                landing.state = LandState::Failed;
                landing.why = Some(format!("the landing program was not started in {}: {}", landing.repo, word.as_str()));
            }
            OutsideOutcome::Failed { .. } | OutsideOutcome::NotConfirmed => landing.state = LandState::Cut,
        }
        landing.reads = reads_of(landing.state).to_string();
        Ok(Answer { batch: Batch::new().put(Draft::of(landing_key(work), LANDING_ROW, kept.place, &landing)), output: out(&()), ..Answer::default() })
    }

    fn landing(&self, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let work: String = args(input)?;
        let not_in = || Refusal::new(words::NOT_HANDED_IN, format!("nothing is handed in under the work id {work}"));
        let kept = view.get(&landing_key(&work)).ok_or_else(not_in)?;
        let mut landing: LandingSeen = kept.read().ok_or_else(not_in)?;
        landing.machine = landing.machine.or(Some(kept.stamp.machine));
        landing.reads = reads_of(landing.state).to_string();
        Ok(Answer { output: out(&landing), ..Answer::default() })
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
        if let Some(work) = Self::landing_of(view, &told) {
            return self.land_outcome(view, &work, told);
        }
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
            _ if name == &verbs::HAND_IN => self.hand_in(cx, view, input),
            _ if name == &verbs::LAND => self.land(cx, view, input, core),
            _ if name == &verbs::LANDING => self.landing(view, input),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, "not a verb of program")),
        }
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::{held_against, landing_told};
    use crate::forms::{LandState, LandingSeen, ProcessAnswer};
    use core_pack_api::base::fingerprint::{Id, Purpose};

    fn told(line: &str) -> LandingSeen {
        let mut landing = LandingSeen {
            work: "row-a".into(), repo: "/r".into(), branch: "row/a".into(), head: "abc".into(), handed_in_by: Id::of(Purpose::new("test.person"), &[b"a"]),
            state: LandState::Landing, reads: "landing".into(), target: None, remote: None, landed_by: None, machine: None,
            commit: None, scan: None, hits: Vec::new(), files: Vec::new(), why: None,
        };
        landing_told(&mut landing, &ProcessAnswer { exit: Some(0), millis: 1, out: vec!["noise".into(), line.into()], err: Vec::new() });
        landing
    }

    #[test]
    fn the_landing_line_is_kept_on_the_row() {
        let landed = told("LAND landed 0123abcd | ran before the push: text scan, 0 hits");
        assert_eq!((landed.state, landed.commit.as_deref(), landed.scan.as_deref()), (LandState::Landed, Some("0123abcd"), Some("ran before the push: text scan, 0 hits")));
        let stopped = told("LAND stopped 1 | secret.txt (a key shape)");
        assert_eq!((stopped.state, stopped.hits.clone()), (LandState::Stopped, vec!["secret.txt (a key shape)".to_string()]));
        let back = told("LAND handed-back the merge with main at e4174e0 conflicts | README src/a.rs");
        assert_eq!((back.state, back.files.clone()), (LandState::HandedBack, vec!["README".to_string(), "src/a.rs".to_string()]));
        let moved = told("LAND handed-back the branch row/a is not in the repository |");
        assert_eq!((moved.state, moved.files.len()), (LandState::HandedBack, 0));
        assert_eq!(told("nothing").state, LandState::Failed);
    }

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

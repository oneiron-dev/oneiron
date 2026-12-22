//! The body: keep the run and ask the host, keep what became of it, read it.

use crate::forms::{
    Differs, HandInArgs, LandArgs, LandSent, LandState, LandingAfter, LandingBefore,
    LandingReceipt, LandingSeen, ProcessAnswer, ProcessRequest, ReceiptBefore, ReceiptFenced,
    ReceiptRow, RestoreLandingArgs, RunArgs, RunRow, RunSeen, Started, State, TaskBriefed,
    TaskHead, TaskRef,
};
use crate::{
    AFTER_FAILED, BUILD_RED, GRADE_RED, GUARD_RED, HOST, LAND_SCRIPT, LAND_SENT_ROW, LANDING_ROW,
    METHOD, PATH, PORT, PORT_LAND, PORT_RUN, RECEIPT_ROW, REQUIRED_UNMET, RUN_ROW, SCAN_HIT,
    SENT_ROW, keys, tasks, verbs, words,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::Row;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, FarAnswer, HookOutcome, HookPoint,
    InnerCall, OutcomeTold, OutsideOutcome, Pin, PortCall, RequestFrame,
};

mod run_fact;
#[cfg(test)]
mod run_fact_tests;

pub struct ProgramBody;

/// The fewest last lines the host is asked to keep.
const KEEP: usize = 20;

/// Used both by the local workspace build and by its outside proof.
pub(crate) const BUILD_FLAGS: &str = "build --workspace --all-targets --manifest-path";

fn raw_args(input: &[u8]) -> Result<Vec<u8>, Refusal> {
    let frame: ActInput = postcard::from_bytes(input)
        .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the input is no frame"))?;
    Ok(frame.args)
}

fn args<T: serde::de::DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    let bad = |what: &str| Refusal::new(words::INPUT_UNREADABLE, what.to_string());
    postcard::from_bytes(&raw_args(input)?)
        .map_err(|_| bad("the arguments are not the verb's form"))
}

pub(crate) fn out<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn run_key(work: &str) -> RowKey {
    RowKey::new(RUN_ROW, work.as_bytes().to_vec())
}

pub(crate) fn landing_key(work: &str) -> RowKey {
    match ProgramBody::task_named(work) {
        Some(task) => RowKey::new(LANDING_ROW, task.to_hex().into_bytes()),
        None => RowKey::new(LANDING_ROW, work.as_bytes().to_vec()),
    }
}

/// The receipts of a work id share this prefix: the work id and a zero byte.
fn receipts_of(work: &str) -> Vec<u8> {
    let mut prefix = work.as_bytes().to_vec();
    prefix.push(0);
    prefix
}

/// A receipt's key: its work id's prefix, its number, and the act it was asked under (two runs asked in one moment
/// may draw one number; neither is written over the other).
fn receipt_key(work: &str, number: u32, act: &[u8]) -> RowKey {
    let mut key = receipts_of(work);
    key.extend_from_slice(&number.to_be_bytes());
    key.extend_from_slice(act);
    RowKey::new(RECEIPT_ROW, key)
}

/// Every receipt under a work id, the first first, each with its row's key.
fn receipts(view: &dyn View, work: &str) -> Vec<(RowKey, Row, ReceiptRow)> {
    view.scan(&RECEIPT_ROW, &receipts_of(work))
        .into_iter()
        .filter_map(|(key, row)| {
            receipt_of_row(&row).map(|receipt| (RowKey::new(RECEIPT_ROW, key), row, receipt))
        })
        .collect()
}

/// A receipt row, as it is kept now or as it was kept before runs were fenced (no fence).
fn receipt_of_row(row: &Row) -> Option<ReceiptRow> {
    row.read::<ReceiptRow>()
        .or_else(|| row.read::<ReceiptFenced>().map(ReceiptRow::from))
        .or_else(|| row.read::<ReceiptBefore>().map(ReceiptRow::from))
}

/// A landing row, as it is kept now or as it was kept before receipts.
pub(crate) fn landing_of_row(row: &Row) -> Option<LandingSeen> {
    row.read::<LandingSeen>()
        .or_else(|| row.read::<LandingAfter>().map(LandingSeen::from))
        .or_else(|| row.read::<LandingReceipt>().map(LandingSeen::from))
        .or_else(|| row.read::<LandingBefore>().map(LandingSeen::from))
}

/// How a run reads, and the first line that differs. PASSED is exit 0 WITH the expected lines printed last.
fn verdict(run: &RunRow) -> (String, Option<Differs>) {
    let differs = if run.state == State::Ended && run.not_started.is_none() {
        held_against(&run.asked.expect, &run.last_lines)
    } else {
        None
    };
    let reads = match (run.state, run.exit) {
        (State::Running, _) => "running".to_string(),
        (State::Cut, _) => "cut".to_string(),
        (State::Ended, _) if run.not_started.is_some() => "not started".to_string(),
        (State::Ended, Some(0)) if differs.is_none() => "done command passed".to_string(),
        (State::Ended, Some(0)) => "did not print what it should".to_string(),
        (State::Ended, Some(code)) => format!("exited {code}"),
        (State::Ended, None) => "ended by a signal".to_string(),
    };
    (reads, differs)
}

fn passed(run: &RunRow) -> bool {
    verdict(run).0 == "done command passed"
}

/// What `program.read` answers for a run: kept as a receipt (`receipt`), or before receipts (`None`).
fn seen(work: String, run: RunRow, kept: &Row, receipt: Option<&ReceiptRow>) -> RunSeen {
    let (reads, differs) = verdict(&run);
    let printed = run.state == State::Ended && run.not_started.is_none() && differs.is_none();
    let passed = reads == "done command passed";
    let tree = receipt.and_then(|r| r.tree.clone());
    let last = run
        .last_lines
        .iter()
        .rev()
        .chain(run.last_error_lines.iter().rev())
        .find(|l| !l.trim().is_empty())
        .cloned();
    let fence = receipt.and_then(|r| r.fence.clone());
    let admitted = receipt.and_then(|r| r.admitted.clone());
    RunSeen {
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
        reads,
        differs,
        not_started: run.not_started,
        receipt: receipt.map(|r| r.receipt.clone()),
        number: receipt.map_or(1, |r| r.number),
        commit: tree.as_ref().map(|t| t.commit.clone()),
        changed: tree.is_some_and(|t| t.changed),
        printed,
        passed,
        fence,
        admitted,
        last,
    }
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
    let told = ended
        .out
        .iter()
        .rev()
        .find_map(|line| line.trim_end().strip_prefix("LAND "));
    let Some(told) = told else {
        landing.state = LandState::Failed;
        landing.why = Some(format!(
            "the landing program printed no LAND line (exit {:?}): {}",
            ended.exit,
            ended.err.last().cloned().unwrap_or_default()
        ));
        return;
    };
    let (word, rest) = told.split_once(' ').unwrap_or((told, ""));
    let (head, tail) = match rest.split_once(" | ") {
        Some((head, tail)) => (head.trim(), tail.trim()),
        None => (rest.trim_end_matches(" |").trim(), ""),
    };
    let list = |text: &str, sep: &str| {
        text.split(sep)
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    match word {
        // the record before the push, then the after and the grade the Owner set, then what of them failed (each part
        // a line of its own, a " | " between two; an older landing program said the first part alone)
        "landed" => {
            let mut parts = tail.trim_end_matches('|').split(" | ").map(str::trim);
            let mut part = || {
                parts
                    .next()
                    .filter(|part| !part.is_empty())
                    .map(str::to_string)
            };
            landing.state = LandState::Landed;
            landing.commit = Some(head.to_string());
            landing.scan = Some(part().unwrap_or_default());
            landing.after = part();
            landing.grade = part();
            landing.why = part()
                .filter(|named| named.starts_with(AFTER_FAILED) || named.starts_with(GRADE_RED));
        }
        "stopped" => {
            landing.state = LandState::Stopped;
            landing.hits = list(tail, ", ");
            landing.scan = Some(format!(
                "ran before the push: {head} hit(s): {tail}; nothing was pushed"
            ));
        }
        // THE OWNER'S SCAN HIT: refused by name, nothing published, the row stays handed in; the hits are files and
        // lines, never the text
        "scan-hit" => {
            landing.state = LandState::HandedIn;
            landing.hits = list(tail, ", ");
            let named = if landing.hits.is_empty() {
                "; it named no file and line of the merged tree".to_string()
            } else {
                format!("; at {}", landing.hits.join(", "))
            };
            landing.why = Some(format!("{SCAN_HIT}: {head}{named}"));
            landing.scan = Some(
                "ran before the push: the scan the Owner set hit; nothing was pushed".to_string(),
            );
        }
        // THE DECLARED LIST IS NOT ANSWERED (row lane-land-only-on-matching-proof): each step by its name and why it
        // does not stand; nothing published, the row stays handed in until fresh evidence from outside is there
        "held" => {
            landing.state = LandState::HandedIn;
            landing.why = Some(format!(
                "{REQUIRED_UNMET}: {}; nothing was pushed",
                rest.trim()
            ));
        }
        "handed-back" => {
            landing.state = LandState::HandedBack;
            landing.why = Some(head.to_string());
            landing.files = list(tail, "\t");
        }
        // THE MERGED TREE DOES NOT BUILD, OR THE OWNER'S GUARD IS RED ON IT (TEAM3-07): refused by name, nothing
        // published, the row handed back with the compiler's or the guard's own lines
        "build-red" | "guard-red" => {
            landing.state = LandState::HandedBack;
            let name = if word == "build-red" {
                BUILD_RED
            } else {
                GUARD_RED
            };
            let lines = list(tail, "\t");
            let named = if lines.is_empty() {
                String::new()
            } else {
                format!("; its lines: {}", lines.join("; "))
            };
            landing.why = Some(format!("{name}: {head}{named}"));
        }
        _ => {
            landing.state = LandState::Failed;
            landing.why = Some(rest.to_string());
        }
    }
}

/// Environment pairs as shell words, `'NAME=value'` each, a space between two: what land.sh hands `env` before the done
/// command it runs on the merged tree (a quote inside a pair is closed, escaped and opened again).
pub fn shell_pairs(env: &[(String, String)]) -> String {
    env.iter()
        .map(|(name, value)| format!("'{}'", format!("{name}={value}").replace('\'', "'\\''")))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The lines of a text that say something, without the blanks at their ends.
fn lines_of(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
        .collect()
}

/// THE REQUIRED TEST of a task (TEAM4-06): the command its brief's `done_means` names first, and the expected output
/// it names second.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Required {
    command: String,
    expect: String,
}

impl Required {
    fn command(text: &str) -> Option<&str> {
        let command = text.trim();
        (!command.is_empty()).then_some(command)
    }

    /// The required test a brief's `done_means` names; none when it names no command.
    fn of(done_means: &[String]) -> Option<Required> {
        let command = Self::command(done_means.first()?)?;
        Some(Required {
            command: command.to_string(),
            expect: done_means.get(1).cloned().unwrap_or_default(),
        })
    }

    /// A run is of the required test: the same command (spaces around it aside), and an expected output that is the
    /// brief's or ends with the brief's lines (a run that passed printed them last, so it held the brief's too; the
    /// brief's empty output asks for no line).
    fn is_run_of(&self, run: &RunRow) -> bool {
        Self::command(&run.asked.command) == Some(self.command.as_str())
            && lines_of(&run.asked.expect).ends_with(&lines_of(&self.expect))
    }
}

/// The output held against the expected output: the expected lines must be the last lines printed. None: it passed.
pub fn held_against(expect: &str, printed: &[String]) -> Option<Differs> {
    let expected = lines_of(expect);
    let printed: Vec<&str> = printed
        .iter()
        .map(|line| line.trim_end())
        .filter(|line| !line.is_empty())
        .collect();
    let skip = printed.len().saturating_sub(expected.len());
    let missing = expected.len() - (printed.len() - skip);
    for (i, want) in expected.iter().enumerate() {
        let got = if i < missing {
            ""
        } else {
            printed[skip + i - missing]
        };
        if got != *want {
            return Some(Differs {
                line: i as u32 + 1,
                expected: (*want).to_string(),
                printed: got.to_string(),
            });
        }
    }
    None
}

impl ProgramBody {
    /// The Owner's own act by his own hand: his program runs as the host's user; any other runs confined (row
    /// seat-sandbox: a seat's program reaches neither the vault's folders nor the host's units).
    fn owners_own(cx: &ActContext, core: &dyn CoreCalls) -> Result<bool, Refusal> {
        Ok(cx.actor_is_owner(&core.owners()?) && !core.called_by_a_body())
    }

    fn run(
        &self,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let asked: RunArgs = args(input)?;
        // Each run is its own receipt: the next number under the work id (a run kept before receipts counts as one).
        let before = u32::from(view.get(&run_key(&asked.work)).is_some());
        let number = receipts(view, &asked.work)
            .last()
            .map_or(before, |(_, _, r)| r.number)
            + 1;
        let keep = lines_of(&asked.expect).len().max(KEEP) as u32;
        let owners = Self::owners_own(cx, core)?;
        // A seat's run goes behind the fence, through the host's sandbox runner (row program-run-fenced); the Owner's
        // own runs as the host's user, as he runs his programs.
        // What the fence admits beyond itself is the Owner's Setting at the act's place (row
        // fence-carries-real-done-command), never the seat's: a seat cannot set it (it is RISKY) nor ask for more here.
        let admit = if owners {
            String::new()
        } else {
            Self::command_set(cx, &keys::RUN_ADMIT)
        };
        let request = ProcessRequest {
            worktree: asked.worktree.clone(),
            command: asked.command.clone(),
            env: asked.env.clone(),
            keep,
            tree: true,
            owners,
            fenced: !owners,
            admit,
            actor: cx.actor.id.to_hex(),
        };
        let frame = RequestFrame {
            host: HOST.into(),
            method: METHOD.into(),
            path: PATH.into(),
            body: serde_json::to_vec(&request).expect("plain data"),
            ..RequestFrame::default()
        };
        core.call_port(&PortCall::new(PORT, PORT_RUN), &frame.encode(), None)
            .journalled()?;
        let started = Started {
            work: asked.work.clone(),
            state: State::Running,
        };
        let work = asked.work.clone();
        let row = RunRow {
            asked,
            who: cx.actor.id,
            machine: None,
            state: State::Running,
            exit: None,
            millis: 0,
            last_lines: Vec::new(),
            last_error_lines: Vec::new(),
            not_started: None,
        };
        let receipt = ReceiptRow {
            receipt: cx.act.to_hex(),
            number,
            run: row,
            tree: None,
            fence: None,
            admitted: None,
        };
        let batch = Batch::new()
            .put(Draft::of(
                receipt_key(&work, number, &cx.act.to_stored()),
                RECEIPT_ROW,
                cx.place,
                &receipt,
            ))
            .put(Draft::of(
                RowKey::new(SENT_ROW, cx.act.to_stored().to_vec()),
                SENT_ROW,
                cx.place,
                &work,
            ));
        run_fact::start(core, &receipt);
        Ok(Answer {
            batch,
            output: out(&started),
            ..Answer::default()
        })
    }

    /// The task a work id names: its id's full hex text (66 characters, either case). Any other work id is plain work.
    pub(crate) fn task_named(work: &str) -> Option<Id> {
        core_pack_api::base::hex::decode_any_case::<33>(work.trim())
            .and_then(|stored| Id::from_stored(&stored))
    }

    /// The head of `tasks.get`'s answer for the task a work id names, read inside the caller's
    /// act. None: not a task's id, no task of it visible here, or no `tasks` in this vault.
    fn task_head(core: &dyn CoreCalls, work: &str) -> Result<Option<TaskHead>, Refusal> {
        let Some(task) = Self::task_named(work) else {
            return Ok(None);
        };
        let unread = |why: String| {
            Refusal::new(
                words::CLAIM_UNREAD,
                format!("the claim of the task {work} was not read: {why}; nothing was handed in"),
            )
        };
        let frame = ActInput {
            args: out(&TaskRef { task }),
            ..ActInput::default()
        };
        let seen: TaskHead = match core.call_verb(&tasks::GET, &frame.encode()) {
            InnerCall::Done(bytes) => postcard::from_bytes(&bytes)
                .map_err(|_| unread("the answer of tasks.get does not read".to_string()))?,
            InnerCall::Refused(refusal)
                if [
                    tasks::NO_SUCH_TASK,
                    tasks::NO_SUCH_VERB,
                    tasks::PACK_NOT_INSTALLED,
                ]
                .contains(&refusal.word) =>
            {
                return Ok(None);
            }
            InnerCall::Refused(refusal) => {
                return Err(unread(format!(
                    "tasks.get was refused, {}: {}",
                    refusal.word, refusal.why
                )));
            }
            InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => {
                return Err(unread("tasks.get gave no answer at hand".to_string()));
            }
        };
        if seen.task != task {
            return Err(unread("tasks.get answered for another task".into()));
        }
        Ok(Some(seen))
    }

    /// TEAM-21, THE CLAIM: a work id that names a task is handed in by the person who holds the task's open try (the
    /// claim its `tasks.take` made), or by the Owner's own act; else [`words::NOT_THE_HOLDER`], naming the holder or
    /// that nobody holds it. The Owner's own act is not asked. The claim is read through `tasks.get` inside the
    /// caller's act, so the caller sees what it may see and no more. A work id that names no task (not a task's id, no
    /// task of it that the caller sees here, or no `tasks` in this vault) is plain work and passes.
    /// THE TRY (TEAM3-02): what passes is answered with the holder's open try as that read saw it (none: plain work or
    /// the Owner's own act), and the hand-in carries it to its landing, which closes that try and no other.
    /// THE PROOF: a task's hand-in that passes returns its open-try claim for the acceptance
    /// record ([`crate::hand_ins`]). The Owner's act is read too, never refused by it.
    fn accepted_from(seen: TaskHead) -> Option<crate::hand_ins::AcceptedTask> {
        if (5..=7).contains(&seen.state) {
            return None;
        }
        Some(crate::hand_ins::AcceptedTask {
            task: seen.task,
            holder: seen.holder?,
            attempt: seen.attempt?,
        })
    }

    fn claim_checked(
        cx: &ActContext,
        core: &dyn CoreCalls,
        work: &str,
    ) -> Result<(Option<crate::hand_ins::AcceptedTask>, Option<Id>, bool), Refusal> {
        if Self::task_named(work).is_none() {
            return Ok((None, None, false));
        }
        let seen = match Self::task_head(core, work) {
            Ok(Some(seen)) => seen,
            Ok(None) => return Ok((None, None, false)),
            Err(refusal) => {
                if core.owner_access().is_open() {
                    return Ok((None, None, true));
                }
                return Err(refusal);
            }
        };
        if !(5..=7).contains(&seen.state) && seen.holder == Some(cx.actor.id) {
            let attempt = seen.attempt.ok_or_else(|| {
                Refusal::new(
                    words::CLAIM_UNREAD,
                    format!("the open try of the task {work} was not read; nothing was handed in"),
                )
            })?;
            let accepted = crate::hand_ins::AcceptedTask {
                task: seen.task,
                holder: cx.actor.id,
                attempt,
            };
            return Ok((Some(accepted), Some(attempt), false));
        }
        let nested = core.called_by_a_body();
        if !nested && core.owner_access().is_open() {
            return Ok((Self::accepted_from(seen), None, true));
        }
        // A CLOSED TASK (row m3-table-close-is-closed-in-the-vault): a task that ended (done, failed, cancelled: the
        // states 5 to 7 of `tasks`' TaskState) is handed in by nobody, its holder's try set aside by the close.
        let refusal = if (5..=7).contains(&seen.state) {
            let state = ["done", "failed", "cancelled"][seen.state as usize - 5];
            Refusal::new(
                words::NOT_THE_HOLDER,
                format!(
                    "the task {work} is closed (it reads as {state}): nobody holds it to hand in; nothing was handed in"
                ),
            )
        } else {
            Refusal::new(
                words::NOT_THE_HOLDER,
                match seen.holder {
                    Some(holder) => format!(
                        "the task {work} is held by {}: only its holder hands it in; nothing was handed in",
                        holder.to_hex()
                    ),
                    None => format!(
                        "nobody holds the task {work}: take it first (tasks.take), then hand it in; nothing was handed in"
                    ),
                },
            )
        };
        if nested {
            Err(refusal)
        } else {
            Err(core.deny_opening(refusal))
        }
    }

    fn hand_in(
        &self,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let raw = raw_args(input)?;
        let bad = || Refusal::new(words::INPUT_UNREADABLE, "invalid hand-in request");
        let (asked, tail) = postcard::take_from_bytes::<HandInArgs>(&raw).map_err(|_| bad())?;
        let (claim, attempt, owners_open, delta) = match tail {
            [] => {
                crate::hand_ins::check_slot(view, cx.place, &asked.work)?;
                let (claim, attempt, owners) = Self::claim_checked(cx, core, &asked.work)?;
                (claim, attempt, owners, None)
            }
            [1, guard @ ..] => {
                let Ok((expected, [])) = postcard::take_from_bytes(guard) else {
                    return Err(bad());
                };
                let (claim, delta) =
                    crate::hand_ins::compare(cx, view, core, &asked.work, expected)?;
                let attempt = claim.attempt;
                (Some(claim), Some(attempt), false, Some(delta))
            }
            _ => return Err(bad()),
        };
        // A hand-in again replaces the last one; what it lands on is judged by program.land, against the receipts. A
        // landing of the one it replaced that is still in flight ends on its own record, not on this one (TEAM3-01).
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
            receipt: None,
            after: None,
            grade: None,
            attempt,
        };
        // The builder's route goes with the hand-in, and a hand-in again reads with no reading yet (M3 piece 7).
        let reading = crate::reading::handed_in(&asked.work, asked.route);
        let make_batch = || {
            Batch::new()
                .put(Draft::of(
                    landing_key(&asked.work),
                    LANDING_ROW,
                    cx.place,
                    &landing,
                ))
                .put(Draft::of(
                    crate::reading::reading_key(&asked.work),
                    crate::READING_ROW,
                    cx.place,
                    &reading,
                ))
        };
        let plain = claim.is_none();
        match crate::hand_ins::accept(
            cx,
            view,
            claim,
            delta,
            owners_open,
            landing.clone(),
            make_batch(),
        ) {
            Ok(answer) => Ok(answer),
            Err(refusal) if plain && !owners_open && refusal.word == words::NOT_THE_HOLDER => {
                if core.called_by_a_body() {
                    Err(refusal)
                } else if core.owner_access().is_open() {
                    let retry_batch = make_batch();
                    crate::hand_ins::accept(cx, view, None, None, true, landing, retry_batch)
                } else {
                    Err(core.deny_opening(refusal))
                }
            }
            Err(refusal) => Err(refusal),
        }
    }

    /// The landing kept under a work id, as it reads now; none when nothing is handed in.
    fn handed(view: &dyn View, work: &str) -> Option<LandingSeen> {
        view.get(&landing_key(work))
            .and_then(|kept| landing_of_row(&kept))
    }

    fn second_reading(
        &self,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let asked: crate::forms::ReadingArgs = args(input)?;
        let handed = Self::handed(view, &asked.work);
        crate::reading::second_reading(cx, view, core, asked, handed)
    }

    fn reading(&self, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let work: String = args(input)?;
        let handed = Self::handed(view, &work);
        crate::reading::read(view, work, handed)
    }

    fn land(
        &self,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let asked: LandArgs = args(input)?;
        crate::hand_ins::check_slot(view, cx.place, &asked.work)?;
        let not_in = || {
            Refusal::new(
                words::NOT_HANDED_IN,
                format!("nothing is handed in under the work id {}", asked.work),
            )
        };
        let slot_key = landing_key(&asked.work);
        let kept = view.get(&slot_key).ok_or_else(not_in)?;
        let mut landing = landing_of_row(&kept).ok_or_else(not_in)?;
        // The same landing asked again (as after a lost reply): the hand-in stands landed onto that target and remote,
        // so the landed commit stands and is answered again; or it is still in flight onto them, and it is answered as
        // it reads (TEAM2-08: a second program behind the first found the branch on the target and handed it back over
        // the landed record). Nothing is merged or pushed a second time. A new hand-in reads handed-in again and lands
        // anew.
        if Self::landed_already(&landing, &asked) || Self::in_flight_already(&landing, &asked) {
            landing.machine = landing.machine.or(Some(kept.stamp.machine));
            landing.reads = reads_of(landing.state).to_string();
            return Ok(Answer {
                output: out(&landing),
                ..Answer::default()
            });
        }
        let owners = Self::owners_own(cx, core)?;
        // THE REQUIRED TEST (TEAM4-06): a pass of the handed-in head counts only when it is the test the task's brief
        // requires now; a work id that names no task, or a brief that names no command, takes any pass as before
        let required = Self::required_test(core, &landing.work)?;
        let taken = Self::passed_receipt(view, &landing, core, required.as_ref())?;
        let receipt = taken.receipt.clone();
        let sent_accepted = crate::hand_ins::slot_accepted(view, &kept, &landing.work);
        // THE DECLARED LIST (row lane-land-only-on-matching-proof): what this place requires of a landing; one that
        // does not read is refused before anything starts
        let set = |key: &Name| Self::command_set(cx, key);
        let list = set(&keys::LAND_REQUIRED);
        let declared = crate::ahead::Rule::of(&list, cx.place, kept.place)?;
        // THE MERGED TREE (TEAM2-12): the done command of the receipt taken, its expected output and its environment
        // pairs go with the landing, which runs that command on the merged tree before each push (land.sh)
        let mut env = vec![
            ("LAND_WORK".to_string(), landing.work.clone()),
            ("LAND_BRANCH".to_string(), landing.branch.clone()),
            ("LAND_HEAD".to_string(), landing.head.clone()),
            ("LAND_TARGET".to_string(), asked.target.clone()),
            ("LAND_REMOTE".to_string(), asked.remote.clone()),
            ("LAND_PRIVATE".to_string(), asked.private.clone()),
            ("LAND_BUILD_FLAGS".to_string(), BUILD_FLAGS.to_string()),
            ("LAND_CHECK".to_string(), taken.run.asked.command.clone()),
            ("LAND_EXPECT".to_string(), taken.run.asked.expect.clone()),
            (
                "LAND_CHECK_ENV".to_string(),
                shell_pairs(&taken.run.asked.env),
            ),
            // THE FENCE (row program-run-fenced): the done command runs on the merged tree behind the fence its receipt
            // names, through the host's sandbox runner; empty: the Owner's own receipt, run as his own program
            (
                "LAND_FENCE".to_string(),
                taken.fence.clone().unwrap_or_default(),
            ),
            // and with the set the Owner admitted for that run (row fence-carries-real-done-command); empty: none
            (
                "LAND_ADMIT".to_string(),
                taken.admitted.clone().unwrap_or_default(),
            ),
            // THE OWNER'S SCAN: the command he set (program.land.scan), run on the merged tree before each push; empty:
            // none set, and the landed record says so
            (
                "LAND_SCAN_CMD".to_string(),
                Self::command_set(cx, &keys::LAND_SCAN),
            ),
            // THE BUILD AND THE GUARD OF THE MERGED TREE (TEAM3-07): the guard he set (program.land.guard), run on the
            // merged tree after its workspace build, before each push; empty: none set
            (
                "LAND_GUARD_CMD".to_string(),
                Self::command_set(cx, &keys::LAND_GUARD),
            ),
            // THE STEPS AFTER THE PUBLISH: the after and the grade he set (program.land.after, program.land.grade), each
            // run with the published commit once the merge is pushed; empty: none set, and the landed record says so
            (
                "LAND_AFTER_CMD".to_string(),
                Self::command_set(cx, &keys::LAND_AFTER),
            ),
            (
                "LAND_GRADE_CMD".to_string(),
                Self::command_set(cx, &keys::LAND_GRADE),
            ),
            // THE TRY IT CARRIES (TEAM3-02): the one the step after the landing closes, and no other; empty: none
            (
                "LAND_ATTEMPT".to_string(),
                landing
                    .attempt
                    .map(|attempt| attempt.to_hex())
                    .unwrap_or_default(),
            ),
        ];
        if let Some(rule) = &declared {
            let proof = sent_accepted
                .and_then(|id| crate::hand_ins::accepted(view, cx.place, &landing.work, id));
            env.extend(rule.pairs(&landing, proof.as_ref(), &asked, &taken, set));
        } else {
            // No client at dispatch. The landing must still confirm the policy in its turn.
            env.push((
                "LAND_PLACE".into(),
                serde_json::to_string(&cx.place).expect("plain data"),
            ));
            env.push(("LAND_POLICY".into(), list));
        }
        let request = ProcessRequest {
            worktree: landing.repo.clone(),
            command: LAND_SCRIPT.to_string(),
            env,
            keep: KEEP as u32,
            tree: false,
            owners,
            fenced: false,
            admit: String::new(),
            actor: cx.actor.id.to_hex(),
        };
        let frame = RequestFrame {
            host: HOST.into(),
            method: METHOD.into(),
            path: PATH.into(),
            body: serde_json::to_vec(&request).expect("plain data"),
            ..RequestFrame::default()
        };
        core.call_port(&PortCall::new(PORT, PORT_LAND), &frame.encode(), None)
            .journalled()?;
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
        landing.receipt = Some(receipt);
        landing.after = None;
        landing.grade = None;
        // the landing as sent goes with the act (TEAM3-01): its outcome is that hand-in's, whatever was handed in since
        let sent = LandSent {
            work: landing.work.clone(),
            landing: landing.clone(),
        };
        let sent_record = crate::hand_ins::sent_record(sent, sent_accepted);
        let batch = Batch::new()
            .put(Draft::of(slot_key, LANDING_ROW, cx.place, &landing))
            .put(Draft::of(
                RowKey::new(LAND_SENT_ROW, cx.act.to_stored().to_vec()),
                LAND_SENT_ROW,
                cx.place,
                &sent_record,
            ));
        let batch =
            crate::hand_ins::sync_slot_meta(view, batch, cx.place, &landing.work, sent_accepted);
        Ok(Answer {
            batch,
            output: out(&landing),
            ..Answer::default()
        })
    }

    /// A command the Owner set for the landing (the Setting in force at the act: program.land.scan, .after or .grade);
    /// empty: none.
    fn command_set(cx: &ActContext, key: &Name) -> String {
        match cx.settings.get(key) {
            Some(Value::Text(command)) => command.trim().to_string(),
            _ => String::new(),
        }
    }

    /// TEAM2-05, A RESTORE KEEPS A LANDING: the row's copy carried a landing (its branch and landed commit) of a row not
    /// finished yet; it is kept under the row's work id here and reads `landed`, landed by the caller's act (the
    /// restore). Nothing is merged or pushed. A landing that stands landed at that commit from that branch is answered
    /// as it stands and nothing is written.
    fn restore_landing(
        &self,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
    ) -> Result<Answer, Refusal> {
        let asked: RestoreLandingArgs = args(input)?;
        crate::hand_ins::check_slot(view, cx.place, &asked.work)?;
        if asked.work.trim().is_empty() || asked.commit.trim().is_empty() {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                "a restored landing names its work id and its landed commit",
            ));
        }
        if let Some(kept) = view.get(&landing_key(&asked.work)) {
            if let Some(mut landing) =
                landing_of_row(&kept).filter(|landing| Self::restored_already(landing, &asked))
            {
                landing.machine = landing.machine.or(Some(kept.stamp.machine));
                landing.reads = reads_of(landing.state).to_string();
                return Ok(Answer {
                    output: out(&landing),
                    ..Answer::default()
                });
            }
        }
        let landing = Self::restored(asked, cx.actor.id);
        let batch = Batch::new().put(Draft::of(
            landing_key(&landing.work),
            LANDING_ROW,
            cx.place,
            &landing,
        ));
        let batch = crate::hand_ins::sync_slot_meta(view, batch, cx.place, &landing.work, None);
        Ok(Answer {
            batch,
            output: out(&landing),
            ..Answer::default()
        })
    }

    /// The landing a restore keeps: landed at the copy's commit from its branch, by `by`.
    fn restored(asked: RestoreLandingArgs, by: Id) -> LandingSeen {
        LandingSeen {
            work: asked.work,
            repo: String::new(),
            branch: asked.branch,
            head: String::new(),
            handed_in_by: by,
            state: LandState::Landed,
            reads: reads_of(LandState::Landed).to_string(),
            target: None,
            remote: None,
            landed_by: Some(by),
            machine: None,
            commit: Some(asked.commit.trim().to_string()),
            scan: None,
            hits: Vec::new(),
            files: Vec::new(),
            why: Some("kept from the table's copy at its restore: the row landed before it; nothing was merged or pushed here".to_string()),
            receipt: None,
            after: None,
            grade: None,
            attempt: None,
        }
    }

    /// The kept landing stands landed at the commit, from the branch, that a restore asks to keep.
    fn restored_already(landing: &LandingSeen, asked: &RestoreLandingArgs) -> bool {
        landing.state == LandState::Landed
            && landing.commit.as_deref() == Some(asked.commit.trim())
            && landing.branch == asked.branch
    }

    /// The kept landing already stands landed, with its commit, onto the target and the remote asked now.
    fn landed_already(landing: &LandingSeen, asked: &LandArgs) -> bool {
        landing.state == LandState::Landed
            && landing
                .commit
                .as_deref()
                .is_some_and(|commit| !commit.is_empty())
            && landing.target.as_deref() == Some(asked.target.as_str())
            && landing.remote.as_deref() == Some(asked.remote.as_str())
    }

    /// The kept landing is in flight onto the target and the remote asked now: its program runs and tells its outcome.
    fn in_flight_already(landing: &LandingSeen, asked: &LandArgs) -> bool {
        landing.state == LandState::Landing
            && landing.target.as_deref() == Some(asked.target.as_str())
            && landing.remote.as_deref() == Some(asked.remote.as_str())
    }

    /// THE REQUIRED TEST (TEAM4-06) of the task a work id names: its brief's `done_means`, the command first and the
    /// expected output second (none: empty), read through `tasks.get` inside the lander's act. None: the work id names
    /// no task (not a task's id, no task of it the lander sees here, or no `tasks` in this vault), or the brief names
    /// no command; the landing then takes any passed run of the head, as before. A `tasks.get` that answers otherwise
    /// is refused [`words::REQUIRED_TEST_UNREAD`]: the landing does not guess.
    fn required_test(core: &dyn CoreCalls, work: &str) -> Result<Option<Required>, Refusal> {
        let Some(task) = Self::task_named(work) else {
            return Ok(None);
        };
        let unread = |why: String| {
            Refusal::new(
                words::REQUIRED_TEST_UNREAD,
                format!(
                    "the required test of the task {work} was not read: {why}; nothing was merged or pushed"
                ),
            )
        };
        let frame = ActInput {
            args: out(&TaskRef { task }),
            ..ActInput::default()
        };
        let seen: TaskBriefed = match core.call_verb(&tasks::GET, &frame.encode()) {
            InnerCall::Done(bytes) => postcard::from_bytes(&bytes)
                .map_err(|_| unread("the answer of tasks.get does not read".to_string()))?,
            InnerCall::Refused(refusal)
                if [
                    tasks::NO_SUCH_TASK,
                    tasks::NO_SUCH_VERB,
                    tasks::PACK_NOT_INSTALLED,
                ]
                .contains(&refusal.word) =>
            {
                return Ok(None);
            }
            InnerCall::Refused(refusal) => {
                return Err(unread(format!(
                    "tasks.get was refused, {}: {}",
                    refusal.word, refusal.why
                )));
            }
            InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => {
                return Err(unread("tasks.get gave no answer at hand".to_string()));
            }
        };
        Ok(seen.brief.and_then(|brief| Required::of(&brief.done_means)))
    }

    fn receipts_for_landing(view: &dyn View, work: &str) -> Vec<(RowKey, Row, ReceiptRow)> {
        let mut all = receipts(view, work);
        if let Some(canonical) = Self::task_named(work).map(|task| task.to_hex()) {
            if canonical != work {
                all.extend(receipts(view, &canonical));
                all.sort_by_key(|(_, row, receipt)| (row.stamp.when, receipt.number));
            }
        }
        all
    }

    /// The receipt a landing takes: the newest passed run (exit 0 with the expected output) under the row's work id
    /// whose tree was exactly the handed-in head, of the task's required test when its brief names one (TEAM4-06), and
    /// that ran behind a fence (row program-run-fenced). None is refused by name, saying what the runs of that head
    /// were; passed runs of that head that are all of another command or expectation are refused
    /// [`words::NOT_THE_REQUIRED_TEST`], naming the required test and what each ran; a passed run of it that names no
    /// fence (the Owner's own, or one kept before runs were fenced: it is kept, not deleted) is refused
    /// [`words::RUN_NOT_FENCED`]: the seat runs again. The Owner's own landing takes his own run's receipt as before.
    fn passed_receipt(
        view: &dyn View,
        landing: &LandingSeen,
        core: &dyn CoreCalls,
        required: Option<&Required>,
    ) -> Result<ReceiptRow, Refusal> {
        let head = landing.head.trim().to_ascii_lowercase();
        let all = Self::receipts_for_landing(view, &landing.work);
        let of_head: Vec<&ReceiptRow> = all
            .iter()
            .map(|(_, _, r)| r)
            .filter(|r| r.tree.as_ref().is_some_and(|t| t.commit == head))
            .collect();
        let passing: Vec<&&ReceiptRow> = of_head
            .iter()
            .filter(|r| !r.tree.as_ref().is_some_and(|t| t.changed) && passed(&r.run))
            .collect();
        let of_test: Vec<&&&ReceiptRow> = passing
            .iter()
            .filter(|r| required.is_none_or(|test| test.is_run_of(&r.run)))
            .collect();
        if let Some(newest) = of_test.last() {
            if newest.fence.is_some() {
                return Ok((***newest).clone());
            }
            let nested = core.called_by_a_body();
            if !nested && core.owner_access().is_open() {
                return Ok((***newest).clone());
            }
            if let Some(fenced) = of_test.iter().rev().find(|r| r.fence.is_some()) {
                return Ok((***fenced).clone());
            }
            let refusal = Refusal::new(
                words::RUN_NOT_FENCED,
                format!(
                    "the passed run {} of the handed-in head {} under the work id {} names no fence: it ran outside the sandbox runner; run the done command again (program.run runs it behind host.fence.linux_landlock_run), then land; nothing was merged or pushed",
                    newest.number, landing.head, landing.work
                ),
            );
            return if nested {
                Err(refusal)
            } else {
                Err(core.deny_opening(refusal))
            };
        }
        if let (Some(test), true, false) = (required, of_test.is_empty(), passing.is_empty()) {
            let ran: Vec<String> = passing
                .iter()
                .map(|r| {
                    format!(
                        "run {} ran {:?} expecting {:?}",
                        r.number, r.run.asked.command, r.run.asked.expect
                    )
                })
                .collect();
            return Err(Refusal::new(
                words::NOT_THE_REQUIRED_TEST,
                format!(
                    "no passed run of the handed-in head {} under the work id {} is of the task's required test, {:?} expecting {:?} (its brief's done_means): {}; run the required test (program.run with that command and expected output), then land; nothing was merged or pushed",
                    landing.head,
                    landing.work,
                    test.command,
                    test.expect,
                    ran.join(", ")
                ),
            ));
        }
        let refuse = |why: String| {
            Err(Refusal::new(
                words::NO_PASSED_RUN,
                format!(
                    "no passed run of the handed-in head {} under the work id {}: {why}; nothing was merged or pushed",
                    landing.head, landing.work
                ),
            ))
        };
        if of_head.is_empty() {
            let ran: Vec<String> = all
                .iter()
                .map(|(_, _, r)| {
                    format!(
                        "run {} at {}",
                        r.number,
                        r.tree
                            .as_ref()
                            .map_or("no commit read", |t| t.commit.as_str())
                    )
                })
                .collect();
            return refuse(if ran.is_empty() {
                "no run is kept under it".to_string()
            } else {
                format!("no run started on that commit ({})", ran.join(", "))
            });
        }
        let said: Vec<String> = of_head
            .iter()
            .map(|r| {
                if r.tree.as_ref().is_some_and(|t| t.changed) {
                    format!("run {} had changes beside the commit", r.number)
                } else {
                    format!("run {} {}", r.number, verdict(&r.run).0)
                }
            })
            .collect();
        refuse(said.join(", "))
    }

    /// The landing a told outcome belongs to: by the act it was sent under, else the one landing in flight when no
    /// run is running.
    fn landing_of(view: &dyn View, told: &OutcomeTold) -> Option<String> {
        if let Some(work) = view
            .get(&RowKey::new(LAND_SENT_ROW, told.act.to_stored().to_vec()))
            .and_then(|row| row.read::<String>())
        {
            return Some(work);
        }
        if view
            .get(&RowKey::new(SENT_ROW, told.act.to_stored().to_vec()))
            .is_some()
        {
            return None;
        }
        if Self::running(view).next().is_some() {
            return None;
        }
        let mut landing = view
            .scan(&LANDING_ROW, b"")
            .into_iter()
            .filter(|(key, _)| !crate::hand_ins::is_slot_meta_key(key))
            .filter_map(|(_, row)| landing_of_row(&row))
            .filter(|landing| landing.state == LandState::Landing);
        match (landing.next(), landing.next()) {
            (Some(landing), None) => Some(landing.work),
            _ => None,
        }
    }

    /// The kept landing is still the hand-in a landing was sent for, in flight: the same head, receipt and try, onto
    /// the same target and remote.
    fn still_sent(landing: &LandingSeen, sent: &LandingSeen) -> bool {
        landing.state == LandState::Landing
            && landing.head == sent.head
            && landing.receipt == sent.receipt
            && landing.attempt == sent.attempt
            && landing.target == sent.target
            && landing.remote == sent.remote
    }

    /// TEAM3-01, AN OUTCOME ENDS THE HAND-IN IT WAS SENT FOR: the landing kept under the work id is written only while it
    /// is still that hand-in in flight. A hand-in that replaced it (or a later landing of it) stands as it reads, its
    /// own landing still to come; the outcome is kept with the landing as sent, under its act. A landing sent before
    /// the sent row kept it ends on the work id's landing, as before.
    fn land_outcome(
        &self,
        view: &dyn View,
        work: &str,
        told: OutcomeTold,
    ) -> Result<Answer, Refusal> {
        let sent_key = RowKey::new(LAND_SENT_ROW, told.act.to_stored().to_vec());
        let sent = view.get(&sent_key).and_then(|row| {
            crate::hand_ins::read_sent_record(&row).map(|(sent, accepted)| (row, sent, accepted))
        });
        let slot_key = landing_key(work);
        let Some(kept) = view.get(&slot_key) else {
            return Ok(Answer::default());
        };
        let Some(mut landing) = landing_of_row(&kept) else {
            return Ok(Answer::default());
        };
        // The same head, receipt and try can all recur. Only the landing written with
        // this send can take its outcome.
        let sent_accepted = match sent {
            Some((row, mut sent, accepted))
                if row.stamp != kept.stamp || !Self::still_sent(&landing, &sent.landing) =>
            {
                sent.landing.machine = Some(row.stamp.machine);
                Self::told_on(&mut sent.landing, told.outcome);
                let record = crate::hand_ins::sent_record(sent, accepted);
                return Ok(Answer {
                    batch: Batch::new().put(Draft::of(sent_key, LAND_SENT_ROW, row.place, &record)),
                    output: out(&()),
                    ..Answer::default()
                });
            }
            Some((_, _, accepted)) => accepted,
            None => crate::hand_ins::slot_accepted(view, &kept, work),
        };
        landing.machine = Some(kept.stamp.machine);
        Self::told_on(&mut landing, told.outcome);
        let batch = Batch::new().put(Draft::of(slot_key, LANDING_ROW, kept.place, &landing));
        let batch = crate::hand_ins::sync_slot_meta(view, batch, kept.place, work, sent_accepted);
        Ok(Answer {
            batch,
            output: out(&()),
            ..Answer::default()
        })
    }

    /// What a landing program's outcome makes of the landing it was sent for.
    fn told_on(landing: &mut LandingSeen, outcome: OutsideOutcome) {
        match outcome {
            OutsideOutcome::Sent { answer } => match FarAnswer::read(&answer)
                .and_then(|far| serde_json::from_slice::<ProcessAnswer>(&far.body).ok())
            {
                Some(ended) => landing_told(landing, &ended),
                None => {
                    landing.state = LandState::Cut;
                    landing.why = Some("cut: the landing program's answer could not be read; land it again (what it published stands and is found)".to_string());
                }
            },
            OutsideOutcome::Failed { word } if word.as_str() == "gate.send_failed" => {
                landing.state = LandState::Failed;
                landing.why = Some(format!(
                    "the landing program was not started in {}: {}",
                    landing.repo,
                    word.as_str()
                ));
            }
            // A CUT SAYS WHY (row m3-landing-survives-restart): its host stopped while it ran and it was not finished
            // after the start; the next landing finds what it published and keeps its place in the turn
            OutsideOutcome::Failed { word } => {
                landing.state = LandState::Cut;
                landing.why = Some(format!(
                    "cut: the landing ended without its answer ({}), as when its host stops while it runs; land it again (what it published stands and is found)",
                    word.as_str()
                ));
            }
            OutsideOutcome::NotConfirmed => {
                landing.state = LandState::Cut;
                landing.why = Some("cut: its host stopped while the landing ran and its end was not confirmed; land it again (what it published stands and is found)".to_string());
            }
        }
        landing.reads = reads_of(landing.state).to_string();
    }

    fn landing(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let work: String = args(input)?;
        let not_in = || {
            Refusal::new(
                words::NOT_HANDED_IN,
                format!("nothing is handed in under the work id {work}"),
            )
        };
        let kept = view.get(&landing_key(&work)).ok_or_else(not_in)?;
        let mut landing = landing_of_row(&kept).ok_or_else(not_in)?;
        landing.machine = landing.machine.or(Some(kept.stamp.machine));
        landing.reads = reads_of(landing.state).to_string();
        let mut output = out(&landing);
        // Discover requests on each read in the turn, not when the landing is queued. This
        // extension belongs only to the read, never to the stored landing or the sent record.
        if landing.state == LandState::Landing && kept.place == cx.place {
            let list = Self::command_set(cx, &keys::LAND_REQUIRED);
            if let Ok(Some(_)) = crate::ahead::Rule::of(&list, cx.place, kept.place) {
                output.extend(out(&crate::ahead::Requests {
                    requests: crate::review::ahead_of(view, cx.place, &landing.work),
                }));
            }
        }
        Ok(Answer {
            output,
            ..Answer::default()
        })
    }

    /// The runs still running, as the key of the row each is kept in: its receipt, or a run kept before receipts.
    fn running(view: &dyn View) -> impl Iterator<Item = RowKey> {
        let before = view
            .scan(&RUN_ROW, b"")
            .into_iter()
            .filter_map(|(_, row)| row.read::<RunRow>())
            .filter(|run| run.state == State::Running)
            .map(|run| run_key(&run.asked.work));
        let receipts = view
            .scan(&RECEIPT_ROW, b"")
            .into_iter()
            .filter(|(_, row)| receipt_of_row(row).is_some_and(|r| r.run.state == State::Running))
            .map(|(key, _)| RowKey::new(RECEIPT_ROW, key));
        before.chain(receipts).collect::<Vec<_>>().into_iter()
    }

    /// The row of the run a told outcome belongs to: the receipt of the act it was sent under (or the run kept before
    /// receipts under that act's work), else the one run that is still running.
    fn run_of(view: &dyn View, told: &OutcomeTold) -> Option<RowKey> {
        if let Some(work) = view
            .get(&RowKey::new(SENT_ROW, told.act.to_stored().to_vec()))
            .and_then(|row| row.read::<String>())
        {
            let act = told.act.to_hex();
            if let Some((key, _, _)) = receipts(view, &work)
                .into_iter()
                .find(|(_, _, r)| r.receipt == act)
            {
                return Some(key);
            }
            return Some(run_key(&work));
        }
        let mut running = Self::running(view);
        match (running.next(), running.next()) {
            (Some(key), None) => Some(key),
            _ => None,
        }
    }

    fn outcome(
        &self,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let told: OutcomeTold = args(input)?;
        if let Some(work) = Self::landing_of(view, &told) {
            return self.land_outcome(view, &work, told);
        }
        let Some(key) = Self::run_of(view, &told) else {
            return Ok(Answer::default());
        };
        let Some(kept) = view.get(&key) else {
            return Ok(Answer::default());
        };
        let mut receipt = if key.table == RECEIPT_ROW {
            receipt_of_row(&kept)
        } else {
            None
        };
        let Some(mut run) = receipt
            .as_ref()
            .map(|r| r.run.clone())
            .or_else(|| kept.read::<RunRow>())
        else {
            return Ok(Answer::default());
        };
        run.machine = Some(kept.stamp.machine);
        let mut tree = None;
        let mut fence = None;
        let mut admitted = None;
        match told.outcome {
            OutsideOutcome::Sent { answer } => match FarAnswer::read(&answer)
                .and_then(|far| serde_json::from_slice::<ProcessAnswer>(&far.body).ok())
            {
                Some(ended) => {
                    run.state = State::Ended;
                    run.exit = ended.exit;
                    run.millis = ended.millis;
                    run.last_lines = ended.out;
                    run.last_error_lines = ended.err;
                    // the fence refused it (not proved on that machine): it did not run, and says so by name
                    run.not_started = ended.refused;
                    tree = ended.tree;
                    fence = ended.fence;
                    admitted = ended.admitted.filter(|a| !a.trim().is_empty());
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
        let batch = match receipt.as_mut() {
            Some(r) => {
                run_fact::finish(core, r, &run, tree.as_ref());
                r.run = run;
                r.tree = tree;
                r.fence = fence;
                r.admitted = admitted;
                Batch::new().put(Draft::of(key, RECEIPT_ROW, kept.place, &*r))
            }
            None => Batch::new().put(Draft::of(key, RUN_ROW, kept.place, &run)),
        };
        Ok(Answer {
            batch,
            output: out(&()),
            ..Answer::default()
        })
    }

    fn read(&self, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let work: String = args(input)?;
        let no_run = || {
            Refusal::new(
                words::NO_SUCH_RUN,
                format!("no run is kept under the work id {work}"),
            )
        };
        let seen = match receipts(view, &work).pop() {
            Some((_, kept, receipt)) => {
                seen(work.clone(), receipt.run.clone(), &kept, Some(&receipt))
            }
            None => {
                let kept = view.get(&run_key(&work)).ok_or_else(no_run)?;
                let run: RunRow = kept.read().ok_or_else(|| {
                    Refusal::new(words::NO_SUCH_RUN, "the kept run does not read")
                })?;
                seen(work.clone(), run, &kept, None)
            }
        };
        Ok(Answer {
            output: out(&seen),
            ..Answer::default()
        })
    }

    /// Every run under a work id, each its own receipt, the first first (a run kept before receipts is the first).
    fn receipts(&self, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let work: String = args(input)?;
        let mut all = Vec::new();
        if let Some(kept) = view.get(&run_key(&work)) {
            if let Some(run) = kept.read::<RunRow>() {
                all.push(seen(work.clone(), run, &kept, None));
            }
        }
        for (_, kept, receipt) in receipts(view, &work) {
            all.push(seen(
                work.clone(),
                receipt.run.clone(),
                &kept,
                Some(&receipt),
            ));
        }
        if all.is_empty() {
            return Err(Refusal::new(
                words::NO_SUCH_RUN,
                format!("no run is kept under the work id {work}"),
            ));
        }
        Ok(Answer {
            output: out(&all),
            ..Answer::default()
        })
    }
}

impl CompiledBody for ProgramBody {
    fn pin(&self) -> Pin {
        crate::declaration().pin()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        match name {
            _ if name == &verbs::RUN => self.run(cx, view, input, core),
            _ if name == &verbs::READ => self.read(view, input),
            _ if name == &crate::files::READ => crate::files::read(cx, args(input)?, core),
            _ if name == &verbs::RECEIPTS => self.receipts(view, input),
            _ if name == &verbs::OUTCOME => self.outcome(view, input, core),
            _ if name == &verbs::HAND_IN => self.hand_in(cx, view, input, core),
            _ if name == &verbs::HAND_IN_CUT => {
                crate::hand_ins::cut_request(view, cx.place, &raw_args(input)?)
            }
            _ if name == &verbs::LAND => self.land(cx, view, input, core),
            _ if name == &verbs::LANDING => self.landing(cx, view, input),
            _ if name == &verbs::RESTORE_LANDING => self.restore_landing(cx, view, input),
            _ if name == &verbs::SECOND_READING => self.second_reading(cx, view, input, core),
            _ if name == &verbs::READING => self.reading(view, input),
            _ if name == &verbs::REVIEW => crate::review::write(cx, view, input),
            _ if name == &verbs::REVIEW_READ => crate::review::read(cx, view, input),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, "not a verb of program")),
        }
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

#[cfg(test)]
mod tests {
    use super::{ProgramBody, Required, held_against, landing_told, shell_pairs, verdict};
    use crate::forms::{LandArgs, LandState, LandingSeen, ProcessAnswer, RunArgs, RunRow, State};
    use core_pack_api::base::fingerprint::{Id, Purpose};

    fn told(line: &str) -> LandingSeen {
        let mut landing = LandingSeen {
            work: "row-a".into(),
            repo: "/r".into(),
            branch: "row/a".into(),
            head: "abc".into(),
            handed_in_by: Id::of(Purpose::new("test.person"), &[b"a"]),
            state: LandState::Landing,
            reads: "landing".into(),
            target: None,
            remote: None,
            landed_by: None,
            machine: None,
            commit: None,
            scan: None,
            hits: Vec::new(),
            files: Vec::new(),
            why: None,
            receipt: None,
            after: None,
            grade: None,
            attempt: None,
        };
        landing_told(
            &mut landing,
            &ProcessAnswer {
                exit: Some(0),
                millis: 1,
                out: vec!["noise".into(), line.into()],
                err: Vec::new(),
                tree: None,
                fence: None,
                refused: None,
                admitted: None,
            },
        );
        landing
    }

    #[test]
    fn the_landing_line_is_kept_on_the_row() {
        let landed = told("LAND landed 0123abcd | ran before the push: text scan, 0 hits");
        assert_eq!(
            (
                landed.state,
                landed.commit.as_deref(),
                landed.scan.as_deref()
            ),
            (
                LandState::Landed,
                Some("0123abcd"),
                Some("ran before the push: text scan, 0 hits")
            )
        );
        let stopped = told("LAND stopped 1 | secret.txt (a key shape)");
        assert_eq!(
            (stopped.state, stopped.hits.clone()),
            (
                LandState::Stopped,
                vec!["secret.txt (a key shape)".to_string()]
            )
        );
        let back = told(
            "LAND handed-back the merge with main at e4174e0 conflicts | README\tsrc/a.rs\tthe plan.md",
        );
        assert_eq!(
            (back.state, back.files.clone()),
            (
                LandState::HandedBack,
                vec![
                    "README".to_string(),
                    "src/a.rs".to_string(),
                    "the plan.md".to_string()
                ]
            )
        );
        let hit = told(
            "LAND scan-hit the scan exited 1 on the merged tree with main at e4174e0; nothing was pushed | notes/token.txt:3, src/a.rs:12",
        );
        assert_eq!(
            (hit.state, hit.hits.clone(), hit.commit.clone()),
            (
                LandState::HandedIn,
                vec!["notes/token.txt:3".to_string(), "src/a.rs:12".to_string()],
                None
            )
        );
        let why = hit.why.clone().unwrap_or_default();
        assert!(
            why.starts_with("land.scan_hit: the scan exited 1")
                && why.ends_with("at notes/token.txt:3, src/a.rs:12"),
            "{why}"
        );
        let unnamed = told(
            "LAND scan-hit the scan exited 2 on the merged tree with main at e4174e0; nothing was pushed |",
        );
        assert_eq!(
            (unnamed.state, unnamed.hits.len()),
            (LandState::HandedIn, 0)
        );
        assert!(
            unnamed
                .why
                .unwrap_or_default()
                .ends_with("it named no file and line of the merged tree")
        );
        let parity = told(
            "LAND landed 0123abcd | ran before the push: scan: 0 hits, 0 hits | after: ran at 0123abcd | grade: 8 of 8 |",
        );
        assert_eq!(
            (
                parity.state,
                parity.after.as_deref(),
                parity.grade.as_deref(),
                parity.why.clone()
            ),
            (
                LandState::Landed,
                Some("after: ran at 0123abcd"),
                Some("grade: 8 of 8"),
                None
            )
        );
        assert_eq!(
            parity.scan.as_deref(),
            Some("ran before the push: scan: 0 hits, 0 hits")
        );
        let red = told(
            "LAND landed 0123abcd | ran before the push: 0 hits | after: not set | grade: 7 of 8 | land.grade_red: the grade exited 1 on 0123abcd",
        );
        assert_eq!(
            (
                red.state,
                red.commit.as_deref(),
                red.after.as_deref(),
                red.grade.as_deref()
            ),
            (
                LandState::Landed,
                Some("0123abcd"),
                Some("after: not set"),
                Some("grade: 7 of 8")
            )
        );
        assert_eq!(
            red.why.as_deref(),
            Some("land.grade_red: the grade exited 1 on 0123abcd"),
            "a red grade is named and the row stays landed"
        );
        let failed = told(
            "LAND landed 0123abcd | ran before the push: 0 hits | after: broke | grade: not set | land.after_failed: the after exited 2 on 0123abcd",
        );
        assert_eq!(
            (failed.state, failed.why.as_deref()),
            (
                LandState::Landed,
                Some("land.after_failed: the after exited 2 on 0123abcd")
            )
        );
        let older = told("LAND landed 0123abcd | ran before the push: text scan, 0 hits");
        assert_eq!(
            (older.after, older.grade, older.why),
            (None, None, None),
            "an older landing program said the scan's part alone"
        );
        let red_build = told(
            "LAND build-red the merged tree with main at e4174e0 does not build (Cargo.toml: cargo build --workspace --all-targets exited 101); nothing was pushed | uses/src/lib.rs:1:35: error[E0425]: cannot find function `value` in crate `corex`",
        );
        assert_eq!(
            (red_build.state, red_build.commit.clone()),
            (LandState::HandedBack, None)
        );
        let why = red_build.why.clone().unwrap_or_default();
        assert!(why.starts_with("land.build_red: the merged tree with main at e4174e0 does not build") && why.ends_with("its lines: uses/src/lib.rs:1:35: error[E0425]: cannot find function `value` in crate `corex`"), "{why}");
        let red_guard = told(
            "LAND guard-red the guard the Owner set exited 1 on the merged tree with main at e4174e0; nothing was pushed | step 2 red: no answer\tguard: 4 of 5",
        );
        assert_eq!(red_guard.state, LandState::HandedBack);
        assert_eq!(
            red_guard.why.as_deref(),
            Some(
                "land.guard_red: the guard the Owner set exited 1 on the merged tree with main at e4174e0; nothing was pushed; its lines: step 2 red: no answer; guard: 4 of 5"
            )
        );
        let moved = told("LAND handed-back the branch row/a is not in the repository |");
        assert_eq!((moved.state, moved.files.len()), (LandState::HandedBack, 0));
        assert_eq!(told("nothing").state, LandState::Failed);
    }

    /// A landing kept with receipts and before the after and the grade still reads, with neither.
    #[test]
    fn a_landing_kept_before_the_after_and_the_grade_still_reads() {
        use crate::forms::LandingReceipt;
        let now = told("LAND landed 0123abcd | ran before the push: text scan, 0 hits");
        let kept = LandingReceipt {
            work: now.work.clone(),
            repo: now.repo.clone(),
            branch: now.branch.clone(),
            head: now.head.clone(),
            handed_in_by: now.handed_in_by,
            state: now.state,
            reads: now.reads.clone(),
            target: None,
            remote: None,
            landed_by: None,
            machine: None,
            commit: now.commit.clone(),
            scan: now.scan.clone(),
            hits: Vec::new(),
            files: Vec::new(),
            why: None,
            receipt: Some("r".into()),
        };
        let bytes = postcard::to_allocvec(&kept).expect("plain data");
        assert!(
            postcard::from_bytes::<LandingSeen>(&bytes).is_err(),
            "the older form does not read as the new one"
        );
        let read = LandingSeen::from(
            postcard::from_bytes::<LandingReceipt>(&bytes).expect("the older form reads"),
        );
        assert_eq!(
            (
                read.receipt.as_deref(),
                read.after,
                read.grade,
                read.commit.as_deref()
            ),
            (Some("r"), None, None, Some("0123abcd"))
        );
    }

    #[test]
    fn a_landing_asked_again_onto_the_same_target_and_remote_keeps_the_landed_commit() {
        let mut landed = told("LAND landed 0123abcd | ran before the push: text scan, 0 hits");
        landed.target = Some("main".into());
        landed.remote = Some("origin".into());
        let asked = |target: &str, remote: &str| LandArgs {
            work: "row-a".into(),
            target: target.into(),
            remote: remote.into(),
            private: String::new(),
        };
        assert!(ProgramBody::landed_already(
            &landed,
            &asked("main", "origin")
        ));
        assert!(
            !ProgramBody::landed_already(&landed, &asked("next", "origin")),
            "another target is a landing of its own"
        );
        assert!(
            !ProgramBody::landed_already(&landed, &asked("main", "elsewhere")),
            "another remote is a landing of its own"
        );
        let back = told("LAND handed-back the merge with main at e4174e0 conflicts | README");
        assert!(
            !ProgramBody::landed_already(&back, &asked("main", "origin")),
            "a landing handed back lands again"
        );
        let mut handed_in = landed.clone();
        handed_in.state = LandState::HandedIn;
        assert!(
            !ProgramBody::landed_already(&handed_in, &asked("main", "origin")),
            "a new hand-in lands anew"
        );
        let mut in_flight = handed_in.clone();
        in_flight.state = LandState::Landing;
        in_flight.commit = None;
        assert!(
            ProgramBody::in_flight_already(&in_flight, &asked("main", "origin")),
            "a landing in flight is not started twice"
        );
        assert!(
            !ProgramBody::in_flight_already(&in_flight, &asked("next", "origin")),
            "another target is a landing of its own"
        );
        assert!(
            !ProgramBody::in_flight_already(&in_flight, &asked("main", "elsewhere")),
            "another remote is a landing of its own"
        );
        assert!(
            !ProgramBody::in_flight_already(&landed, &asked("main", "origin"))
                && !ProgramBody::in_flight_already(&handed_in, &asked("main", "origin"))
        );
    }

    /// TEAM3-01: an outcome is written on the kept landing only while it is the hand-in that was sent, in flight; the
    /// sent row reads as its work id alone, as a sent row kept before; a landing kept before the try reads with none.
    #[test]
    fn an_outcome_ends_only_the_hand_in_it_was_sent_for() {
        use crate::forms::{LandSent, LandingAfter};
        let by = Id::of(Purpose::new("test.person"), &[b"a"]);
        let sent = LandingSeen {
            work: "row-a".into(),
            repo: "/r".into(),
            branch: "row/a".into(),
            head: "h1".into(),
            handed_in_by: by,
            state: LandState::Landing,
            reads: "landing".into(),
            target: Some("main".into()),
            remote: Some("origin".into()),
            landed_by: Some(by),
            machine: None,
            commit: None,
            scan: None,
            hits: Vec::new(),
            files: Vec::new(),
            why: None,
            receipt: Some("r1".into()),
            after: None,
            grade: None,
            attempt: Some(Id::of(Purpose::new("test.try"), &[b"1"])),
        };
        assert!(
            ProgramBody::still_sent(&sent, &sent),
            "the landing sent, still in flight, takes its outcome"
        );
        let mut replaced = sent.clone();
        (
            replaced.head,
            replaced.receipt,
            replaced.state,
            replaced.target,
            replaced.remote,
        ) = ("h2".into(), None, LandState::HandedIn, None, None);
        assert!(
            !ProgramBody::still_sent(&replaced, &sent),
            "a hand-in that replaced it does not take its outcome"
        );
        let mut sent_again = replaced.clone();
        (
            sent_again.state,
            sent_again.receipt,
            sent_again.target,
            sent_again.remote,
        ) = (
            LandState::Landing,
            Some("r2".into()),
            Some("main".into()),
            Some("origin".into()),
        );
        assert!(
            !ProgramBody::still_sent(&sent_again, &sent),
            "nor its own landing in flight"
        );
        let mut other_try = sent.clone();
        other_try.attempt = Some(Id::of(Purpose::new("test.try"), &[b"2"]));
        assert!(
            !ProgramBody::still_sent(&other_try, &sent),
            "nor the same head handed in under another try"
        );
        let body = postcard::to_allocvec(&LandSent {
            work: "row-a".into(),
            landing: sent.clone(),
        })
        .expect("plain data");
        assert_eq!(
            postcard::from_bytes::<String>(&body).expect("the work id reads"),
            "row-a"
        );
        let before = LandingAfter {
            work: sent.work.clone(),
            repo: sent.repo.clone(),
            branch: sent.branch.clone(),
            head: sent.head.clone(),
            handed_in_by: by,
            state: sent.state,
            reads: sent.reads.clone(),
            target: sent.target.clone(),
            remote: sent.remote.clone(),
            landed_by: sent.landed_by,
            machine: None,
            commit: None,
            scan: None,
            hits: Vec::new(),
            files: Vec::new(),
            why: None,
            receipt: sent.receipt.clone(),
            after: Some("after: not set".into()),
            grade: None,
        };
        let bytes = postcard::to_allocvec(&before).expect("plain data");
        assert!(
            postcard::from_bytes::<LandingSeen>(&bytes).is_err(),
            "a landing kept before the try does not read as one with a try"
        );
        let read = LandingSeen::from(
            postcard::from_bytes::<LandingAfter>(&bytes).expect("it reads in its own form"),
        );
        assert_eq!(
            (read.attempt, read.after.as_deref(), read.receipt.as_deref()),
            (None, Some("after: not set"), Some("r1"))
        );
    }

    /// TEAM2-05: a landing kept at a restore reads landed at the copy's commit from its branch; asked again it stands.
    #[test]
    fn a_restored_landing_reads_landed_at_the_copys_commit_and_branch() {
        use crate::forms::RestoreLandingArgs;
        let by = Id::of(Purpose::new("test.person"), &[b"owner"]);
        let asked = RestoreLandingArgs {
            work: "row-a".into(),
            branch: "row/a".into(),
            commit: "0123abcd".into(),
        };
        let kept = ProgramBody::restored(asked.clone(), by);
        assert_eq!(
            (
                kept.state,
                kept.reads.as_str(),
                kept.commit.as_deref(),
                kept.branch.as_str(),
                kept.landed_by
            ),
            (
                LandState::Landed,
                "landed",
                Some("0123abcd"),
                "row/a",
                Some(by)
            )
        );
        assert!(
            ProgramBody::restored_already(&kept, &asked),
            "the same restore again keeps what stands"
        );
        let other = RestoreLandingArgs {
            commit: "4567ef01".into(),
            ..asked.clone()
        };
        assert!(
            !ProgramBody::restored_already(&kept, &other),
            "another commit is kept anew"
        );
        let mut handed_in = kept.clone();
        handed_in.state = LandState::HandedIn;
        assert!(
            !ProgramBody::restored_already(&handed_in, &asked),
            "a row handed in is not a landing that stands"
        );
    }

    #[test]
    fn a_run_passes_only_at_exit_zero_with_the_expected_lines_printed_last() {
        let run = |exit: Option<i32>, out: &[&str]| RunRow {
            asked: RunArgs {
                work: "w".into(),
                worktree: "/w".into(),
                command: "c".into(),
                expect: "green".into(),
                env: Vec::new(),
            },
            who: Id::of(Purpose::new("test.person"), &[b"a"]),
            machine: None,
            state: State::Ended,
            exit,
            millis: 1,
            last_lines: printed(out),
            last_error_lines: Vec::new(),
            not_started: None,
        };
        assert_eq!(verdict(&run(Some(0), &["green"])).0, "done command passed");
        assert_eq!(verdict(&run(Some(7), &["green"])).0, "exited 7");
        assert_eq!(verdict(&run(None, &["green"])).0, "ended by a signal");
        let (reads, differs) = verdict(&run(Some(0), &["red"]));
        assert_eq!(
            (reads.as_str(), differs.map(|d| d.printed)),
            ("did not print what it should", Some("red".to_string()))
        );
    }

    /// TEAM-21: the hand-in reads the claim from `tasks.get`'s own answer; its copies of the input and of the answer's
    /// head read the pack's real forms, byte for byte, the holder among them.
    #[test]
    fn the_claim_is_read_from_the_answer_of_tasks_get_as_tasks_writes_it() {
        use crate::forms::{TaskHead, TaskRef};
        use pack_tasks::forms::{Role, TaskSeen, TaskState};
        let id = |what: &[u8]| Id::of(Purpose::new("test.task"), &[what]);
        let task = id(b"task");
        let ours = postcard::to_allocvec(&TaskRef { task }).expect("plain data");
        assert_eq!(
            ours,
            postcard::to_allocvec(&pack_tasks::forms::TaskRef { task }).expect("plain data")
        );
        for (holder, state) in [
            (Some(id(b"holder")), TaskState::Taken),
            (None, TaskState::Open),
            (Some(id(b"other")), TaskState::Blocked),
        ] {
            let seen = TaskSeen {
                task,
                line: "t21".into(),
                role: Role::Ask,
                state,
                ready: true,
                parent: Some(id(b"parent")),
                waits_on: vec![id(b"dep")],
                due: Some(core_pack_api::rows::scope::Moment(7)),
                type_ref: None,
                owner: Some(id(b"owner")),
                assignee: Some(id(b"assignee")),
                holder,
                attempt: Some(id(b"try")),
                partner: None,
                open_to_take: true,
                watch: false,
                blocked_on: vec![id(b"b")],
                fork: None,
                brief: None,
                result: None,
                ask: None,
                key: super::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, task),
                done_at: None,
            };
            let head: TaskHead =
                postcard::from_bytes(&postcard::to_allocvec(&seen).expect("plain data"))
                    .expect("the head reads");
            assert_eq!(
                (
                    head.task,
                    head.holder,
                    head.assignee,
                    head.owner,
                    head.role,
                    head.state
                ),
                (
                    task,
                    holder,
                    Some(id(b"assignee")),
                    Some(id(b"owner")),
                    Role::Ask as u32,
                    state as u32
                )
            );
            assert_eq!(
                head.attempt,
                Some(id(b"try")),
                "the hand-in reads the open try it carries (TEAM3-02)"
            );
        }
    }

    /// TEAM4-06: the landing reads the task's required test from `tasks.get`'s own answer; its copy of the answer as far
    /// as the brief reads the pack's real form, byte for byte, `done_means` among it; a brief left out reads as none.
    #[test]
    fn the_required_test_is_read_from_the_brief_of_tasks_get_as_tasks_writes_it() {
        use crate::forms::TaskBriefed;
        use pack_tasks::forms::{Brief, Role, TaskSeen, TaskState};
        let id = |what: &[u8]| Id::of(Purpose::new("test.task"), &[what]);
        let task = id(b"task");
        let done_means = vec![
            "bash tools/m2/check.sh".to_string(),
            "check: green".to_string(),
        ];
        for brief in [
            Some(Brief {
                objective: "the piece".into(),
                intent: "unblocks step 7".into(),
                limits: vec!["no more".into()],
                read_first: vec!["h".into()],
                done_means: done_means.clone(),
                ask_when: vec!["stuck".into()],
            }),
            None,
        ] {
            let seen = TaskSeen {
                task,
                line: "row".into(),
                role: Role::Task,
                state: TaskState::Taken,
                ready: true,
                parent: None,
                waits_on: vec![id(b"dep")],
                due: Some(core_pack_api::rows::scope::Moment(7)),
                type_ref: Some(id(b"type")),
                owner: Some(id(b"owner")),
                assignee: None,
                holder: Some(id(b"holder")),
                attempt: Some(id(b"try")),
                partner: Some(id(b"partner")),
                open_to_take: true,
                watch: true,
                blocked_on: vec![id(b"b")],
                fork: Some((id(b"x"), id(b"y"))),
                brief: brief.clone(),
                result: None,
                ask: None,
                key: super::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, task),
                done_at: None,
            };
            let read: TaskBriefed =
                postcard::from_bytes(&postcard::to_allocvec(&seen).expect("plain data"))
                    .expect("the answer reads to its brief");
            assert_eq!(
                (read.task, read.holder, read.attempt, read.fork),
                (
                    task,
                    Some(id(b"holder")),
                    Some(id(b"try")),
                    Some((id(b"x"), id(b"y")))
                )
            );
            assert_eq!(
                read.brief.map(|b| b.done_means),
                brief.map(|b| b.done_means)
            );
        }
    }

    /// TEAM4-06: a run counts for the landing only as a run of the required test: its command, and the brief's expected
    /// output (or one that ends with it); a brief that names no command names no required test.
    #[test]
    fn a_run_is_of_the_required_test_only_by_its_command_and_its_expected_output() {
        let means = |list: &[&str]| list.iter().map(|m| (*m).to_string()).collect::<Vec<_>>();
        assert_eq!(Required::of(&means(&[])), None);
        assert_eq!(Required::of(&means(&["  ", "green"])), None);
        let test = Required::of(&means(&[" sh test.sh ", "test: ok"])).expect("a required test");
        assert_eq!(
            (test.command.as_str(), test.expect.as_str()),
            ("sh test.sh", "test: ok")
        );
        let ran = |command: &str, expect: &str| RunRow {
            asked: RunArgs {
                work: "w".into(),
                worktree: "/w".into(),
                command: command.into(),
                expect: expect.into(),
                env: Vec::new(),
            },
            who: Id::of(Purpose::new("test.person"), &[b"a"]),
            machine: None,
            state: State::Ended,
            exit: Some(0),
            millis: 1,
            last_lines: vec![expect.into()],
            last_error_lines: Vec::new(),
            not_started: None,
        };
        assert!(test.is_run_of(&ran("sh test.sh", "test: ok")));
        assert!(
            test.is_run_of(&ran("sh test.sh  ", "3 passed\ntest: ok\n")),
            "an expectation that ends with the brief's holds it"
        );
        assert!(
            !test.is_run_of(&ran("echo test: ok", "test: ok")),
            "another command"
        );
        assert!(
            !test.is_run_of(&ran("sh test.sh", "")),
            "an expectation the brief's is not part of"
        );
        assert!(
            !test.is_run_of(&ran("sh test.sh", "test: ok\nmore")),
            "the brief's lines are not the last"
        );
        let any = Required::of(&means(&["sh test.sh"])).expect("a command alone");
        assert!(
            any.is_run_of(&ran("sh test.sh", ""))
                && any.is_run_of(&ran("sh test.sh", "test: ok, 1 passed")),
            "no expected output: any"
        );
        assert!(!any.is_run_of(&ran("true", "")));
    }

    #[test]
    fn a_work_id_names_a_task_only_by_its_full_id() {
        let task = Id::of(Purpose::new("test.task"), &[b"task"]);
        assert_eq!(super::ProgramBody::task_named(&task.to_hex()), Some(task));
        assert_eq!(
            super::ProgramBody::task_named(&task.to_hex().to_ascii_uppercase()),
            Some(task)
        );
        assert_eq!(super::ProgramBody::task_named("land-row-a-20261207"), None);
        assert_eq!(super::ProgramBody::task_named(&task.to_hex()[..64]), None);
    }

    #[test]
    fn the_environment_pairs_go_to_the_landing_as_shell_words() {
        let pairs = |list: &[(&str, &str)]| {
            list.iter()
                .map(|(n, v)| ((*n).to_string(), (*v).to_string()))
                .collect::<Vec<_>>()
        };
        assert_eq!(shell_pairs(&[]), "");
        assert_eq!(
            shell_pairs(&pairs(&[("A", "1"), ("B", "x y")])),
            "'A=1' 'B=x y'"
        );
        assert_eq!(shell_pairs(&pairs(&[("Q", "it's")])), "'Q=it'\\''s'");
    }

    fn printed(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| (*line).to_string()).collect()
    }

    #[test]
    fn the_expected_lines_are_the_last_lines_printed_or_the_first_line_that_differs_is_named() {
        assert_eq!(
            held_against(
                "7 of 7 green\n",
                &printed(&["building", "7 of 7 green", ""])
            ),
            None
        );
        let differs = held_against("7 of 7 green", &printed(&["building", "6 of 7 green"]))
            .expect("it differs");
        assert_eq!(
            (
                differs.line,
                differs.expected.as_str(),
                differs.printed.as_str()
            ),
            (1, "7 of 7 green", "6 of 7 green")
        );
        let short = held_against("a\nb", &printed(&["b"])).expect("a line is missing");
        assert_eq!(
            (short.line, short.expected.as_str(), short.printed.as_str()),
            (1, "a", "")
        );
    }
}

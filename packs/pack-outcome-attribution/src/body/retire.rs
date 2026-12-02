//! `attribution.retire.propose`: under the floor, ONE question to the Owners through `tasks.ask` (CHOICE attr-7: the
//! core has no "propose" move yet, G64). The pack holds no power to archive and archives nothing; a high estimate
//! widens nothing.

use super::read::{Seen, judgments, outcome_charging, prior};
use super::{AttributionBody, counts, done, read_of_neighbour, setting_int, writer};
use crate::declaration::{RETIRE_AFTER, RETIRE_UNDER};
use crate::forms::{RetireArgs, RetireAsked, RetireRow, TaskRef, TaskSeenHead};
use crate::labels::Charged;
use crate::reliability_estimate::{FloorDecision, floor_decision};
use crate::{keys, kinds, others, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};
use serde::{Deserialize, Serialize};

/// `tasks`' `AskArgs` with the first form of `AskSpec` (shared/names/tasks.md: an ask with no `about`).
#[derive(Serialize)]
struct AskArgs {
    task: Option<Id>,
    spec: AskSpec,
}

#[derive(Serialize)]
struct AskSpec {
    what: String,
    options: Vec<AskOption>,
    rec: Option<()>,
    who: Vec<Id>,
    need: u16,
    decide: Option<()>,
    until: Option<Moment>,
    default: DefaultBranch,
    consult: bool,
}

#[derive(Serialize)]
struct AskOption {
    id: String,
    then: String,
}

/// `tasks`' `DefaultBranch`: `Proceed`, `Hold`, `AskMe`; the ask holds when nobody answers.
#[derive(Serialize)]
enum DefaultBranch {
    #[allow(dead_code)]
    Proceed,
    Hold,
}

/// `tasks`' `Asked` begins with the ask's id.
#[derive(Deserialize)]
struct Asked {
    ask: Id,
}

/// The key of a question about one version for one executor at one type of work (old `skill_reliability/floor.rs`:
/// "Returns the EXISTING proposal while one is open: a second crossing is the same unanswered question"). `after`
/// is the answered ask the question follows (`None`: the first one), so every question's row is absent at its own
/// ask and a held `tasks.ask` can name it (the Gate refuses a named row its view does not give).
fn retire_key(args: &RetireArgs, after: Option<Id>) -> RowKey {
    let work = args.work_type.map(|work| work.to_stored().to_vec()).unwrap_or_default();
    let after = after.map(|ask| ask.to_stored().to_vec()).unwrap_or_default();
    let id = Id::of(Purpose::new("attribution.retire.id"), &[&args.skill.to_stored(), &args.executor.to_stored(), &work, &after]);
    RowKey::by_id(kinds::RETIRE, id)
}

/// `tasks`' `TaskState` read as its variant's number (shared/names/tasks.md): an ask settled, or withdrawn.
const ASK_SETTLED: u32 = 10;
const ASK_WITHDRAWN: u32 = 11;

/// What stands at one question's key.
enum Question {
    /// No row: a question may go out at this key.
    Open,
    /// An ask that is not settled, one this caller cannot read, or a row with no ask's id: one question.
    Stands,
    /// An ask `tasks.get` reads as settled or withdrawn, or one it does not give to an Owner who called through the
    /// door (an answerer of every such ask: archived or erased, gone): the next question follows it.
    Answered(Id),
}

fn question_at(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, key: &RowKey) -> Question {
    let Some(row) = view.get(key) else { return Question::Open };
    let Some(ask) = row.read_in_form::<RetireRow>().ok().and_then(|stored| stored.ask) else { return Question::Stands };
    let frame = ActInput { args: super::output(&TaskRef { task: ask }), ..ActInput::default() };
    let answered = match read_of_neighbour::<TaskSeenHead>(core, &others::TASKS_GET, frame) {
        Some(seen) => matches!(seen.state, ASK_SETTLED | ASK_WITHDRAWN),
        None => core.owners().is_ok_and(|owners| cx.actor_is_owner(&owners)) && !core.called_by_a_body(),
    };
    if answered { Question::Answered(ask) } else { Question::Stands }
}

/// The key a new question goes to, or `None` while one stands: from the first question's key, each answered ask
/// leads to the key that follows it (ask ids do not repeat, so the walk ends).
fn next_question(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: &RetireArgs) -> Option<RowKey> {
    let mut after = None;
    loop {
        let key = retire_key(args, after);
        match question_at(cx, view, core, &key) {
            Question::Open => return Some(key),
            Question::Stands => return None,
            Question::Answered(ask) => after = Some(ask),
        }
    }
}

impl AttributionBody {
    pub(super) fn retire(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let args: RetireArgs = self.args(&verbs::RETIRE_PROPOSE, cx, input)?;
        let mut estimate = prior(cx);
        let mut evidence = Vec::new();
        for Seen { key, judgment, skills } in judgments(view, cx) {
            let of_type = args.work_type.is_none_or(|work| judgment.type_id == Some(work));
            if judgment.doer == args.executor && skills.contains(&args.skill) && of_type && counts(&judgment) {
                estimate.apply_attributed(outcome_charging(&judgment, Charged::Skill));
                evidence.push(key);
            }
        }
        let runs = u32::try_from(evidence.len()).unwrap_or(u32::MAX);
        let under = setting_int(cx, &keys::RETIRE_UNDER, RETIRE_UNDER);
        let after = setting_int(cx, &keys::RETIRE_AFTER, RETIRE_AFTER);
        // One question while one stands (old `floor.rs`): a row keyed by the version, the executor, the type and the
        // answered ask it follows, that holds the ask's id only and is written from NO judgment, so an erase of a
        // judged try never closes its key (the evidence goes into the request alone). Once that ask is settled,
        // withdrawn or gone a new question goes out at the next key.
        if floor_decision(&estimate, f64::from(runs), under, after) == FloorDecision::Clear {
            return done(&RetireAsked { asked: false }, Batch::new());
        }
        let Some(standing) = next_question(cx, view, core, &args) else { return done(&RetireAsked { asked: false }, Batch::new()) };
        let ask = AskArgs {
            task: None,
            spec: AskSpec {
                what: format!("A version of a skill is under the reliability floor after {runs} outcomes: archive it? (attribution.retire.under)"),
                options: vec![
                    AskOption { id: "archive".into(), then: "a holder of skills.archive archives the version".into() },
                    AskOption { id: "keep".into(), then: "the version stays in use".into() },
                ],
                rec: None,
                who: core.owners()?,
                need: 0,
                decide: None,
                until: None,
                default: DefaultBranch::Hold,
                consult: false,
            },
        };
        // Landing 61: the ask may be held. Its call names the question's row, absent at every ask (its key follows
        // the answered ask), so a second held propose runs nothing once the first one's question stands. The
        // judgments in `evidence` and the uses that select them are not named: on this tree the Gate reads a named
        // row through the held verb's view (`tasks.ask`'s), which gives no row of this pack, and refuses it
        // `gate.named_row_not_seen` (need BIND-CALLER-VIEW, NOTES.md).
        let binds = vec![standing.clone()];
        let frame = ActInput { args: super::output(&ask), binds, ..ActInput::default() };
        let ask = match core.call_verb(&others::TASKS_ASK, &frame.encode()) {
            InnerCall::Done(bytes) => Some(
                postcard::from_bytes::<Asked>(&bytes).map_err(|_| Refusal::new(crate::words::ROW_UNREADABLE, "the answer of tasks.ask does not read"))?.ask,
            ),
            InnerCall::DoneNotAtHand(_) => None,
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            InnerCall::Refused(refusal) => return Err(refusal),
        };
        let draft = Draft::in_form(standing, kinds::RETIRE, cx.place, &RetireRow { ask })
            .map_err(|_| Refusal::new(crate::words::ROW_UNREADABLE, "a row of the pack does not encode"))?;
        let batch = core.memory().put_table_row_in_batch(view, self.kind(&kinds::RETIRE), &writer(cx, core), draft, &[], &Batch::new())?;
        done(&RetireAsked { asked: true }, batch)
    }
}

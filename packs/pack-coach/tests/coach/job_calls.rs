//! THE COACH'S JOBS IN J4'S FORM, THROUGH THE BASE HOST, AGAINST A TEST PACK IN `agent-dispatch`'S PLACE.
//!
//! `dispatch.wake` is a verb of `agent-dispatch`, which is not in this build: a small test pack offers it with the
//! published form (`WakeArgs`, spelt from agent-dispatch's names page) and answers as the page says on the one rule
//! these doors lean on: a second wake for the same agent and cause answers the first and writes no second row. The
//! jobs are the crate's own ([`with_jobs_calling`]: period, switch, lapse, power, Grant asked); only the call's
//! sources are the test's, with a LITERAL AGENT IN G30'S PLACE (no agent can be brought yet). What these doors count
//! is the core's: one occurrence, one act; a late job fires once and counts on from now; a switch off fires nothing;
//! `coach.tune` lapses when later than one period. "Wakes the Coach" is PASSED UP TO THE CALL only.

use core_gate::core_body::part_a::setting::SET;
use core_gate::types::Receipt;
use core_gate::tick::TickReport;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::decls::schedule::ArgSource;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_coach::declaration::{FILES, RECIPE_TABLE, with_jobs_calling};
use pack_coach::{CoachJob, JOBS, PACK, declaration, jobs, keys, verbs};
use proofs_host::{Build, Vault};
use serde::{Deserialize, Serialize};

const DAY_MS: u64 = 86_400_000;
const DISPATCH: Name = Name::new("dispatch");
const WAKES: Name = Name::new("dispatch.wake_seen");
/// The test's own record of every call received, by its act: the job its cause names (not a row of agent-dispatch's).
const CALLS: Name = Name::new("dispatch.call_received");
const FORM: Name = Name::new("dispatch.form.any");

/// `Cause`, `MessageClass`, `JobWake` and `WakeArgs` as agent-dispatch's names page spells them (postcard, fields in
/// this order).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Cause {
    kind: Name,
    row: RowKey,
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
enum MessageClass {
    Interrupt,
    Steer,
    FollowUp,
    Digest,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct JobWake {
    recipe: RowKey,
    wrap_at: Moment,
    planned_share: u32,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct WakeArgs {
    agent: Id,
    cause: Cause,
    line: Option<RowKey>,
    class: Option<MessageClass>,
    job: Option<JobWake>,
    from: Option<RowKey>,
}
#[derive(Serialize, Deserialize)]
struct Woken {
    wake: Id,
    class: MessageClass,
}

/// What the test pack kept of the first wake for an agent and a cause.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct WakeSeen {
    args: WakeArgs,
    occurrence: Id,
    at: Moment,
    by_the_coach: bool,
}

fn dispatch() -> Declaration {
    let mut d = Declaration::new(DISPATCH, Version::new(0, 0, 1));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(WAKES, WAKES, Shape::Table), KindDecl::new(CALLS, CALLS, Shape::Table)];
    d.effects = vec![EffectDecl { name: WAKES, guarded: false }];
    d.verbs = vec![VerbDecl::write(verbs::DISPATCH_WAKE, FORM, FORM, REVERSIBLE_WORK, Undo::Unstated, &[WAKES])];
    d
}

struct DispatchInItsPlace;

impl CompiledBody for DispatchInItsPlace {
    fn pin(&self) -> Pin {
        dispatch().pin()
    }
    fn call(&self, _: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(Name::new("dispatch.input_unreadable"), "not a WakeArgs");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| unreadable())?;
        let args: WakeArgs = postcard::from_bytes(&frame.args).map_err(|_| unreadable())?;
        let wake = Id::of(Purpose::new("dispatch.wake.id"), &[&args.agent.to_stored(), args.cause.kind.as_str().as_bytes(), args.cause.row.table.as_str().as_bytes(), &args.cause.row.key]);
        let key = RowKey::new(WAKES, wake.to_stored().to_vec());
        let call = Draft::of(RowKey::new(CALLS, cx.act.to_stored().to_vec()), CALLS, cx.place, &args.cause.kind);
        // A second wake for the same agent and cause answers the first and writes no second row (the names page).
        let batch = if view.get(&key).is_some() {
            Batch::new().put(call)
        } else {
            let seen = WakeSeen { args, occurrence: cx.act, at: cx.at, by_the_coach: cx.actor == pack_holder(&PACK) };
            Batch::new().put(call).put(Draft::of(key, WAKES, cx.place, &seen))
        };
        Ok(Answer { output: postcard::to_allocvec(&Woken { wake, class: MessageClass::FollowUp }).expect("plain data"), batch, ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The agent in G30's place: a literal no person or agent holds.
fn agent_in_g30s_place() -> Id {
    Id::of(Purpose::new("coach.tests"), &[b"an agent in G30's place"])
}

/// The test's sources for `job`: `agent`, `cause`, `line`, `class` and the head of `job` as one literal (the cause
/// names the job, the same for every occurrence: no source gives an occurrence's row, DREAM-WAKE-CAUSE), then the
/// recipe's PIN from the core (`ArgSource::FilePin`: its stored bytes are `RowKey.key`), then `wrap_at`,
/// `planned_share` and `from` as a literal.
fn sources(job: &CoachJob) -> Vec<ArgSource> {
    let cause = Cause { kind: job.name.clone(), row: RowKey::new(job.name.clone(), Vec::new()) };
    let mut head = postcard::to_allocvec(&(agent_in_g30s_place(), cause, None::<RowKey>, None::<MessageClass>)).expect("plain data");
    head.push(1); // `job: Some(..)`
    head.extend(postcard::to_allocvec(&RECIPE_TABLE).expect("a name"));
    let tail = postcard::to_allocvec(&(Moment(0), 0u32, None::<RowKey>)).expect("plain data");
    vec![ArgSource::Literal(head), ArgSource::FilePin(job.recipe.to_string()), ArgSource::Literal(tail)]
}

/// The test pack and the Coach with its jobs installed by the Owner; the report of the Coach's install.
fn vault_with_the_jobs() -> (Vault, TickReport) {
    let coach = with_jobs_calling(declaration(), sources);
    let mut vault = Vault::open(Build::default().with_declaration(coach.clone()).with_pack(dispatch(), DispatchInItsPlace));
    vault.install(&dispatch());
    let install = vault.install(&coach);
    (vault, install)
}

/// The wakes called in `n` ticks a second apart.
fn wakes_in_ticks(vault: &mut Vault, n: usize) -> (usize, Vec<Refusal>) {
    let reports = vault.tick_reports(n);
    (reports.iter().map(|t| wakes_in(&t.receipts)).sum(), reports.into_iter().flat_map(|t| t.refused).collect())
}

/// The firings of `dispatch.wake` among `receipts`, by the cause's job as the test pack keeps it: one receipt each.
fn wakes_in(receipts: &[Receipt]) -> usize {
    receipts.iter().filter(|r| r.verb == verbs::DISPATCH_WAKE).count()
}

/// The wakes the test pack kept (read from the stored rows; the vault is opened again after).
fn seen(vault: &mut Vault) -> Vec<WakeSeen> {
    let rows = vault.rows_of::<WakeSeen>(&WAKES);
    vault.reopen();
    rows
}

/// How many calls each job has made so far, by the test pack's record.
fn calls_by_job(vault: &mut Vault) -> std::collections::BTreeMap<String, usize> {
    let rows = vault.rows_of::<Name>(&CALLS);
    vault.reopen();
    rows.into_iter().fold(Default::default(), |mut by, job| {
        *by.entry(job.as_str().to_string()).or_default() += 1;
        by
    })
}

fn shipped_on() -> Vec<Name> {
    JOBS.iter().filter(|j| j.on_by_default).map(|j| j.name.clone()).collect()
}

/// Sentence 2's job half, PASSED UP TO THE CALL, AGAINST A TEST PACK IN agent-dispatch's PLACE (a literal agent in
/// G30's place): each job that ships on fires once on its period, as the pack's own act, and its call carries the
/// job's occurrence (the act's id, one per job) and the HASH OF ITS RECIPE FILE as the catalogue pins it; the four
/// that ship off fire nothing; a second tick for the same occurrence starts no second call.
#[test]
fn a_coach_job_on_its_period_fires_once_and_its_call_carries_its_occurrence_and_its_recipes_hash_against_a_test_pack_in_agent_dispatchs_place() {
    let (mut vault, install) = vault_with_the_jobs();
    let first = wakes_in(&install.receipts) + wakes_in_ticks(&mut vault, 3).0;
    assert_eq!(first, 4, "at its arming each of the four jobs that ship on is called once; the four that ship off are not");
    let mut wakes = seen(&mut vault);
    wakes.sort_by_key(|w| w.args.cause.kind.as_str().to_string());
    let mut on = shipped_on();
    on.sort_by_key(|n| n.as_str().to_string());
    assert_eq!(wakes.iter().map(|w| w.args.cause.kind.clone()).collect::<Vec<_>>(), on, "only the jobs switched on are called");
    let table = JOBS;
    for wake in &wakes {
        let job = table.iter().find(|j| j.name == wake.args.cause.kind).expect("a job of the Coach");
        let bytes = FILES.iter().find(|(path, _)| *path == job.recipe).expect("its recipe is a file").1;
        let recipe = wake.args.job.as_ref().expect("a job's wake").recipe.clone();
        assert_eq!(recipe.table, RECIPE_TABLE);
        assert_eq!(postcard::from_bytes::<ContentHash>(&postcard::to_allocvec(&recipe.key).expect("bytes")).ok(), Some(ContentHash::of(bytes)), "{} carries the pin of {}", job.name, job.recipe);
        assert!(wake.by_the_coach, "{} fires as the Coach pack's own act", job.name);
    }
    let occurrences: std::collections::BTreeSet<Id> = wakes.iter().map(|w| w.occurrence).collect();
    assert_eq!(occurrences.len(), 4, "one occurrence, one act, for each job");
    assert_eq!(wakes_in_ticks(&mut vault, 3).0, 0, "a second tick for the same occurrence calls nothing");
}

/// THE PIN OF TODAY'S CORE FOR DREAM-WAKE-CAUSE (not a sentence passed), against a test pack in agent-dispatch's
/// place: one period later each job that is on is called once more, as a new act, and its call names the same
/// cause as the first, so agent-dispatch answers it with the first wake and writes none. The day a source gives an
/// occurrence's own row, this test is the one to turn: four new wakes.
#[test]
fn dream_wake_cause_a_coach_jobs_next_occurrence_is_answered_with_its_first_wake_against_a_test_pack_in_agent_dispatchs_place() {
    let (mut vault, install) = vault_with_the_jobs();
    let first = wakes_in(&install.receipts) + wakes_in_ticks(&mut vault, 3).0;
    let firsts: Vec<Id> = seen(&mut vault).iter().map(|w| w.occurrence).collect();
    vault.machine.later(DAY_MS);
    assert_eq!((first, wakes_in_ticks(&mut vault, 3).0), (4, 4), "one period later each job that is on is called once more");
    assert_eq!(seen(&mut vault).iter().map(|w| w.occurrence).collect::<Vec<_>>(), firsts, "no new wake: the second occurrence is answered with the first (DREAM-WAKE-CAUSE)");
}

/// Sentence 3 (the core's, counted) and its "one run" UP TO THE CALL, AGAINST A TEST PACK IN agent-dispatch's PLACE:
/// after a close and a reopen three periods late, each job that is on is called ONCE, not three times, and counts on
/// from that moment; `coach.tune`, switched on by the Owner, LAPSES instead (COACH-LAPSE-CADENCE: the core reports
/// `schedule.past_its_window` and calls nothing); a job the Owner switched off is called no more (COACH-JOB-SWITCH).
#[test]
fn a_late_coach_job_fires_once_after_a_reopen_and_counts_on_from_now_tune_lapses_and_a_switch_off_fires_nothing_against_a_test_pack_in_agent_dispatchs_place() {
    let (mut vault, _) = vault_with_the_jobs();
    let _ = wakes_in_ticks(&mut vault, 3);
    for (key, on) in [(keys::TUNE_ON, true), (keys::SEATS_ON, false)] {
        let set = vault.set_signed(None, key, Value::Bool(on));
        vault.done_or_confirmed(set, &SET);
    }
    let (switched, _) = wakes_in_ticks(&mut vault, 3);
    assert_eq!(switched, 1, "tune, switched on, is armed and called at once; seats, switched off, is not called again");
    // The read closes the vault and opens it again: the close and the reopen of the sentence.
    let before = calls_by_job(&mut vault);
    vault.machine.later(3 * DAY_MS);
    let (late, refused) = wakes_in_ticks(&mut vault, 3);
    assert_eq!(late, 3, "three periods late, three calls");
    let after = calls_by_job(&mut vault);
    let new = |job: &Name| after.get(job.as_str()).copied().unwrap_or(0) - before.get(job.as_str()).copied().unwrap_or(0);
    for job in [jobs::ISSUES, jobs::IMPROVE, jobs::CASES_AUTHOR] {
        assert_eq!(new(&job), 1, "{job}, three periods late, is called ONCE");
    }
    for job in [jobs::SEATS, jobs::TUNE, jobs::AUDITS, jobs::DISTILL, jobs::JUDGMENTS] {
        assert_eq!(new(&job), 0, "{job} is not called: switched off, or lapsed");
    }
    let lapsed: Vec<&Refusal> = refused.iter().filter(|r| r.word == Name::new("schedule.past_its_window")).collect();
    assert_eq!(lapsed.len(), 1, "tune lapses once and is not called: {refused:?}");
    assert!(lapsed[0].why.contains(jobs::TUNE.as_str()), "{lapsed:?}");
    vault.machine.later(DAY_MS - 10_000);
    assert_eq!(wakes_in_ticks(&mut vault, 1).0, 0, "the period counts on from the late firing, not from the missed ones");
    vault.machine.later(20_000);
    assert_eq!(wakes_in_ticks(&mut vault, 3).0, 4, "one period after the late firing, the four jobs that are on are called again");
}

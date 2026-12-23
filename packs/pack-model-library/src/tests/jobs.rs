//! Library jobs: what holds, what an operator lets through and what comes back. The laws are judged
//! over drawn sequences of acts against a small book kept beside the pack's own rows.

use super::*;
use crate::job::{
    self, Approve, Ask, Counted, Design, End, Evidence, Jobs, Limit, Machines, Moved, Policy,
    Preset, Query, Return, Stage,
};
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::schedule::DAY_MS;
use core_pack_api::decls::setting::PlaceKind;
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Expected, Stamp, Want};
use core_pack_api::{ActInput, BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall};
use proptest::prelude::*;
use serde::Serialize;
use serde::de::DeserializeOwned;

const HOUR: u64 = 3_600_000;
const GPU: Preset = Preset::Gpu { gpus: 1 };

fn id(text: &str) -> Id {
    Id::of(Purpose::new("test.library_job"), &[text.as_bytes()])
}

fn ask(plan: &PlanRevision, ticket: Id, preset: Preset, run_ms: u64) -> Ask {
    Ask {
        ticket,
        preset,
        pin: id("pin"),
        design: Design {
            plan: plan.digest,
            entry: job::entry_digest(&plan.entries[0]),
            rule: [7; 32],
            evidence: vec![Evidence {
                role: "held-out".into(),
                digest: [8; 32],
            }],
        },
        request: id("note"),
        revision: id("the note's version"),
        machine: id("machine"),
        goal: [9; 32],
        run_ms,
        returns_to: id("return path"),
    }
}

fn no_result(ticket: Id) -> Return {
    let why = Name::new("gpu.cancelled");
    Return {
        ticket,
        end: End::Negative { why },
    }
}

fn result(ticket: Id) -> Return {
    let handle = id("published result");
    Return {
        ticket,
        end: End::Result {
            handle,
            digest: [5; 32],
        },
    }
}

// ---- The declaration ----

#[test]
fn jobs_add_settings_and_references_and_no_execution() {
    let d = declaration();
    let added = [
        (
            GPU_MS_PER_DAY,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        ),
        (ACTIVE_JOBS, Value::Int(0), CompareRule::SmallerIsStricter),
        (
            RUN_MS_PER_JOB,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        ),
        (FACTS_PER_DAY, Value::Int(0), CompareRule::SmallerIsStricter),
        (
            GPU_MACHINES,
            Value::List(vec![]),
            CompareRule::SubsetIsStricter,
        ),
    ];
    for (name, strictest, rule) in added {
        let key = d.keys.iter().find(|key| key.name == name).unwrap();
        // No figure of the pack's: absent is the default, and absent is no cap.
        assert_eq!(key.default, Value::Absent, "{name}");
        assert_eq!(key.absent, Some(AbsentEnd::Loosest), "{name}");
        assert_eq!((&key.strictest, key.rule), (&strictest, rule), "{name}");
        assert_eq!(key.places, [PlaceKind::Vault], "{name}");
        assert!(!key.set_by.is_normal(), "{name} is the Owner's to set");
    }
    // The copies' one Schedule, and the one power it is fired under: it marks a row, runs nothing.
    let schedules: Vec<_> = d.jobs.iter().map(|job| &job.name).collect();
    assert_eq!(schedules, [&VERIFY]);
    assert!(d.work.is_empty());
    assert!(d.ports_offered.is_empty() && d.ports_filled.is_empty());
    let powers: Vec<_> = d.grant_asked.powers.iter().collect();
    assert_eq!(powers, [&VERIFY]);
    assert!(d.words.role_presets.is_empty());
    assert_eq!(d.direct_only, [JOB_APPROVE]);
    for name in [JOB_REQUEST, JOB_APPROVE, JOB_RETURN] {
        let verb = d.verbs.iter().find(|verb| verb.name == name).unwrap();
        assert!(verb.is_write() && verb.ports.is_empty() && !verb.can_make_money_leave());
        assert_eq!((&verb.power, &verb.output), (&name, &job::MOVED));
    }
    let read = d.verbs.iter().find(|verb| verb.name == JOB_READ).unwrap();
    assert!(!read.is_write() && read.effects.is_empty() && read.ports.is_empty());
}

// ---- Through the Gate ----

fn planned(v: &mut Vault, at: Place) -> PlanRevision {
    let _: PutResult = v.owner(PUT, &plan(), at);
    let list: List = v.owner(READ, &Read::default(), at);
    list.plan.unwrap()
}

fn set(v: &mut Vault, key: Name, value: Value) {
    let answer = v.set(None, key, value);
    v.done_or_confirmed(answer, &Name::new("setting.set"));
}

fn jobs(v: &mut Vault, at: Place) -> Jobs {
    v.owner(JOB_READ, &Query::default(), at)
}

fn yes(v: &mut Vault, ticket: Id, at: Place) -> Approve {
    let ticket = Some(ticket);
    let read: Jobs = v.owner(JOB_READ, &Query { ticket }, at);
    let [seen] = read.jobs.as_slice() else {
        panic!("one job stands under the ticket: {read:?}")
    };
    Approve {
        ticket: seen.job.ask.ticket,
        snapshot: seen.snapshot,
    }
}

#[test]
fn a_limit_nobody_set_reads_not_set_and_adds_no_cap() {
    let mut v = installed();
    let plan = planned(&mut v, place());
    let unset = Policy {
        gpu_ms_per_day: Limit::NotSet,
        active: Limit::NotSet,
        run_ms_per_job: Limit::NotSet,
        facts_per_day: Limit::NotSet,
        gpu_machines: Machines::NotSet,
    };
    assert_eq!(jobs(&mut v, place()).policy, unset);

    // Far past any figure a house could have in mind: asked for twice, approved twice, at one time.
    let week = 7 * 24 * HOUR;
    for ticket in ["first", "second"].map(id) {
        let huge = ask(&plan, ticket, Preset::Gpu { gpus: 64 }, week);
        let held: Moved = v.owner(JOB_REQUEST, &huge, place());
        assert_eq!(held.stage, Stage::Held);
        let yes = yes(&mut v, ticket, place());
        let approved: Moved = v.owner(JOB_APPROVE, &yes, place());
        assert!(matches!(approved.stage, Stage::Approved(_)));
    }
    let read = jobs(&mut v, place());
    assert_eq!((read.counted.active, read.counted.held), (2, 0));
    assert_eq!(read.counted.day_gpu_ms, 2 * 64 * week);
    assert_eq!(read.policy, unset);

    // Zero is a value: it is a real cap.
    set(&mut v, GPU_MS_PER_DAY, Value::Int(0));
    let read = jobs(&mut v, place());
    assert_eq!(read.policy.gpu_ms_per_day, Limit::AtMost(0));
    let over = refused(v.owner_answer(JOB_REQUEST, &ask(&plan, id("third"), GPU, 1), place()));
    assert_eq!(over.word, JOB_OVER_LIMIT);
    assert!(over.why.contains(GPU_MS_PER_DAY.as_str()), "{over}");
}

#[test]
fn a_request_gives_no_leave_to_run_and_a_yes_is_for_one_job() {
    let mut v = installed();
    let plan = planned(&mut v, place());
    let lead = v.let_in("Lead", None);
    let other = v.let_in("Other", None);
    let powers = [READ, JOB_REQUEST, JOB_RETURN, JOB_READ];
    for person in [lead, other] {
        v.give(
            Holder::person(person.person),
            None,
            &powers,
            Reach::At(place()),
        );
    }
    v.never_ask_for_reversible_work();

    let ticket = id("ticket");
    let job = ask(&plan, ticket, GPU, HOUR);
    let held: Moved = v.done_by(Some(lead.key), JOB_REQUEST, &job, place());
    let yes = Approve {
        ticket,
        snapshot: held.snapshot,
    };
    // The one who asks cannot also approve, and no answer of theirs moves the job on.
    let word = refused(v.call_as(&lead.key, JOB_APPROVE, &yes, place())).word;
    assert_eq!(word.as_str(), "grant.missing_power");
    let early = v.call_as(&lead.key, JOB_RETURN, &result(ticket), place());
    assert_eq!(refused(early).word, JOB_HELD);
    assert_eq!(jobs(&mut v, place()).jobs[0].job.stage, Stage::Held);

    // The same call again is the same job; another job, or another lead, under its ticket is not.
    let again: Moved = v.done_by(Some(lead.key), JOB_REQUEST, &job, place());
    assert_eq!(again, held);
    let mut longer = job.clone();
    longer.run_ms += 1;
    for (who, taken) in [(lead, &longer), (other, &job)] {
        let answer = v.call_as(&who.key, JOB_REQUEST, taken, place());
        assert_eq!(refused(answer).word, JOB_CONFLICT);
    }
    assert_eq!(jobs(&mut v, place()).counted.held, 1);

    // A yes names the job it was given for, at the job's own place.
    let wrong = Approve {
        ticket,
        snapshot: id("another job"),
    };
    assert_eq!(
        refused(v.owner_answer(JOB_APPROVE, &wrong, place())).word,
        JOB_CONFLICT
    );
    let elsewhere = v.owner_answer(JOB_APPROVE, &yes, other_place());
    assert_eq!(refused(elsewhere).word, JOB_UNKNOWN);
    let nothing: Jobs = v.owner(JOB_READ, &Query::default(), other_place());
    assert!(nothing.jobs.is_empty());
    assert_eq!(nothing.counted, Counted::default());

    // The operator is the Owner, or whoever holds his Grant that names the approval.
    let holder = Holder::person(other.person);
    v.give(holder, None, &[JOB_APPROVE], Reach::At(place()));
    let approved: Moved = v.done_by(Some(other.key), JOB_APPROVE, &yes, place());
    let by_the_operator =
        |stage: &Stage| matches!(stage, Stage::Approved(yes) if yes.by == other.person.0);
    assert!(by_the_operator(&approved.stage), "{approved:?}");
    let twice: Moved = v.owner(JOB_APPROVE, &yes, place());
    assert_eq!(approved, twice);
    assert_eq!(jobs(&mut v, place()).counted.active, 1);

    // One end, by the one who asked. Any other end is refused, and so is any other person's.
    let theirs = v.call_as(&other.key, JOB_RETURN, &result(ticket), place());
    assert_eq!(refused(theirs).word, OWNER_REQUIRED);
    let back: Moved = v.done_by(Some(lead.key), JOB_RETURN, &result(ticket), place());
    v.reopen();
    let again: Moved = v.done_by(Some(lead.key), JOB_RETURN, &result(ticket), place());
    assert_eq!(back, again);
    let changed = v.call_as(&lead.key, JOB_RETURN, &no_result(ticket), place());
    assert_eq!(refused(changed).word, JOB_CONFLICT);
    assert_eq!(
        refused(v.owner_answer(JOB_APPROVE, &yes, place())).word,
        JOB_CONFLICT
    );
    let read = jobs(&mut v, place());
    assert_eq!(read.jobs[0].job.ask, job);
    assert_eq!((read.counted.active, read.counted.day_gpu_ms), (0, HOUR));
}

#[test]
fn an_approval_judges_the_plan_the_scope_and_the_limits_again() {
    let mut v = installed();
    let first = planned(&mut v, place());
    let job = ask(&first, id("ticket"), GPU, 4 * HOUR);
    let held: Moved = v.owner(JOB_REQUEST, &job, place());
    let yes = Approve {
        ticket: job.ticket,
        snapshot: held.snapshot,
    };

    // Each limit the Owner sets after the asking is judged at the approval, and names itself.
    let elsewhere = Value::List(vec![Value::Text(id("another machine").to_hex())]);
    let hours = |hours: u64| Value::Int((hours * HOUR) as i64);
    for (key, tight, wide) in [
        (GPU_MS_PER_DAY, hours(3), hours(4)),
        (RUN_MS_PER_JOB, hours(3), hours(4)),
        (ACTIVE_JOBS, Value::Int(0), Value::Int(1)),
        (
            GPU_MACHINES,
            elsewhere,
            Value::List(vec![Value::Text(job.machine.to_hex())]),
        ),
    ] {
        set(&mut v, key.clone(), tight);
        let over = refused(v.owner_answer(JOB_APPROVE, &yes, place()));
        assert_eq!(over.word, JOB_OVER_LIMIT);
        assert!(over.why.contains(key.as_str()), "{over}");
        set(&mut v, key, wide);
    }

    // The plan may move on; the entry under study may not have moved.
    let mut next = plan();
    next.expected = Some(first.digest);
    next.entries[0].rationale = "another reason".into();
    let edited: PutResult = v.owner(PUT, &next, place());
    let gone = refused(v.owner_answer(JOB_APPROVE, &yes, place()));
    assert_eq!(gone.word, JOB_INVALID);
    let stale = v.owner_answer(JOB_REQUEST, &ask(&first, id("late"), GPU, 1), place());
    assert_eq!(refused(stale).word, STALE_REVISION);

    let mut back = plan();
    back.expected = Some(edited.digest);
    back.entries.push(entry("another"));
    let _: PutResult = v.owner(PUT, &back, place());
    let approved: Moved = v.owner(JOB_APPROVE, &yes, place());
    assert!(matches!(approved.stage, Stage::Approved(_)));
    let read = jobs(&mut v, place());
    assert_eq!(
        read.jobs[0].job.ask.design, job.design,
        "the design is the first plan's still"
    );
}

// ---- The body over rows in memory ----

struct NoCore(Id);

impl CoreCalls for NoCore {
    fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(Refusal::new(UNREADABLE, format!("no {verb} in this test")))
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(Refusal::new(UNREADABLE, "no bytes in this test"))
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(UNREADABLE, "no bytes in this test"))
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        PortAnswer::Refused(Refusal::new(UNREADABLE, format!("no {} here", call.port)))
    }
    fn memory(&self) -> &dyn MemoryCalls {
        unreachable!("the library reaches no Memory move")
    }
    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        Ok(vec![self.0])
    }
}

struct Bench {
    rows: RawView,
    settings: SettingsInForce,
    now: Moment,
}

impl Bench {
    fn new() -> (Bench, PlanRevision) {
        let mut bench = Bench {
            rows: RawView(BTreeMap::new()),
            settings: SettingsInForce::default(),
            now: Moment(100 * DAY_MS),
        };
        let _: PutResult = bench.act(PUT, &plan()).unwrap();
        let list: List = bench.act(READ, &Read::default()).unwrap();
        (bench, list.plan.unwrap())
    }

    /// What the body answers over the rows as they are. Nothing is written.
    fn answer<T: Serialize>(&self, verb: Name, args: &T) -> Result<(Batch, Vec<u8>), Refusal> {
        let owner = id("owner");
        let cx = ActContext {
            actor: Holder::person(owner),
            for_whom: Holder::person(owner),
            place: place(),
            settings: self.settings.clone(),
            at: self.now,
            act: id("act"),
            scope: ScopeValue::nothing(owner, self.now),
        };
        let input = ActInput {
            args: postcard::to_allocvec(args).unwrap(),
            ..ActInput::default()
        };
        let input = input.encode();
        let answer = body().call(&verb, &cx, &self.rows, &input, &NoCore(owner))?;
        Ok((answer.batch, answer.output))
    }

    /// What the Store does with a batch: whole, or not at all when a row is not as it was read.
    fn commit(&mut self, batch: Batch) -> bool {
        let stands = batch.expects.iter().all(|expected| {
            let version = self.rows.get(&expected.key).map(|row| row.version());
            match expected.is {
                Expected::Absent => version.is_none(),
                Expected::Present => version.is_some(),
                Expected::Version(at) => version == Some(at),
            }
        });
        if stands {
            let stamp = Stamp {
                who: id("owner"),
                when: self.now,
                basis: id("act"),
                machine: id("home"),
            };
            for want in batch.wants {
                let Want::Put(draft) = want else {
                    panic!("a library act only puts rows: {want:?}")
                };
                let (key, row) = draft.stamped(&stamp);
                self.rows.0.insert(key, row);
            }
        }
        stands
    }

    fn act<T: Serialize, O: DeserializeOwned>(
        &mut self,
        verb: Name,
        args: &T,
    ) -> Result<O, Refusal> {
        let (batch, output) = self.answer(verb, args)?;
        assert!(self.commit(batch));
        Ok(postcard::from_bytes(&output).unwrap())
    }

    fn cap(&mut self, key: Name, most: Option<u64>) {
        let value = most.map_or(Value::Absent, |most| Value::Int(most as i64));
        self.settings.insert(key, value);
    }

    fn seen(&mut self) -> Jobs {
        self.act(JOB_READ, &Query::default()).unwrap()
    }
}

#[test]
fn two_approvals_read_from_one_moment_cannot_both_be_written() {
    let (mut bench, plan) = Bench::new();
    bench.cap(ACTIVE_JOBS, Some(1));
    let [first, second] = ["first", "second"].map(|name| {
        let ticket = id(name);
        let held: Moved = bench
            .act(JOB_REQUEST, &ask(&plan, ticket, GPU, HOUR))
            .unwrap();
        let snapshot = held.snapshot;
        Approve { ticket, snapshot }
    });
    // Each is lawful alone over the rows as they stand.
    let (one, _) = bench.answer(JOB_APPROVE, &first).unwrap();
    let (other, _) = bench.answer(JOB_APPROVE, &second).unwrap();
    assert!(bench.commit(one));
    assert!(
        !bench.commit(other),
        "the second was counted beside a row that has moved"
    );
    let over = bench.answer(JOB_APPROVE, &second).unwrap_err();
    assert_eq!(over.word, JOB_OVER_LIMIT);
    assert_eq!(bench.seen().counted.active, 1);
}

#[test]
fn a_day_ends_24_hours_after_a_job_came_back_and_not_after_its_approval() {
    let (mut bench, plan) = Bench::new();
    bench.cap(GPU_MS_PER_DAY, Some(6 * HOUR));
    let run = |bench: &mut Bench, name: &str, hours: u64| -> Result<Moved, Refusal> {
        let ticket = id(name);
        let held: Moved = bench.act(JOB_REQUEST, &ask(&plan, ticket, GPU, hours * HOUR))?;
        let snapshot = held.snapshot;
        bench.act(JOB_APPROVE, &Approve { ticket, snapshot })
    };
    run(&mut bench, "waits", 4).unwrap();
    // Two days in the queue: it may run at any moment, so its hours are still taken.
    bench.now.0 += 2 * DAY_MS;
    assert_eq!(
        run(&mut bench, "early", 4).unwrap_err().word,
        JOB_OVER_LIMIT
    );
    let _: Moved = bench.act(JOB_RETURN, &result(id("waits"))).unwrap();
    bench.now.0 += DAY_MS - 1;
    assert_eq!(
        run(&mut bench, "early", 4).unwrap_err().word,
        JOB_OVER_LIMIT
    );
    bench.now.0 += 1;
    run(&mut bench, "next day", 6).unwrap();
}

#[test]
fn a_job_says_what_it_takes_and_rests_on_digests_under_plain_roles() {
    let (mut bench, plan) = Bench::new();
    let good = ask(&plan, id("ticket"), GPU, HOUR);
    let mut bad = Vec::new();
    for preset in [Preset::Gpu { gpus: 0 }, Preset::Facts { facts: 0 }] {
        bad.push(ask(&plan, good.ticket, preset, HOUR));
    }
    bad.push(ask(&plan, good.ticket, GPU, 0));
    bad.push(ask(&plan, good.ticket, Preset::Facts { facts: 1 }, 0));
    let role = |role: &str| Evidence {
        role: role.into(),
        digest: [1; 32],
    };
    for evidence in [
        vec![],
        vec![role("")],
        vec![role("a whole sentence about the model")],
        vec![role("../held-out")],
        vec![role("data/held-out")],
        vec![role("held-out"), role("held-out")],
    ] {
        let mut job = good.clone();
        job.design.evidence = evidence;
        bad.push(job);
    }
    let mut unplanned = good.clone();
    unplanned.design.entry = id("no entry of the plan");
    bad.push(unplanned);
    for job in bad {
        let refusal = bench.answer(JOB_REQUEST, &job).unwrap_err();
        assert_eq!(refusal.word, JOB_INVALID, "{job:?}");
    }
    assert!(bench.seen().jobs.is_empty());

    // An entry without weights has facts to take and nothing to run.
    let mut paper = super::plan();
    paper.expected = Some(plan.digest);
    paper.entries[0].hub = Hub::NoWeights;
    paper.entries[0].proposed = false;
    paper.entries[0].proposal_rank = None;
    let _: PutResult = bench.act(PUT, &paper).unwrap();
    let list: List = bench.act(READ, &Read::default()).unwrap();
    let paper = list.plan.unwrap();
    let run = ask(&paper, good.ticket, GPU, HOUR);
    assert_eq!(
        bench.answer(JOB_REQUEST, &run).unwrap_err().word,
        JOB_INVALID
    );
    let facts = ask(&paper, good.ticket, Preset::Facts { facts: 1 }, HOUR);
    let held: Moved = bench.act(JOB_REQUEST, &facts).unwrap();
    assert_eq!(held.stage, Stage::Held);
}

// ---- The laws, over drawn sequences ----

#[derive(Clone, Debug)]
enum Act {
    Request {
        ticket: u8,
        gpu: bool,
        amount: u32,
        hours: u64,
    },
    Approve {
        ticket: u8,
    },
    Return {
        ticket: u8,
        found: bool,
    },
    Wait {
        hours: u64,
    },
    Cap {
        which: usize,
        most: Option<u64>,
    },
    Machine {
        allowed: Option<bool>,
    },
}

fn acts() -> impl Strategy<Value = Vec<Act>> {
    let ticket = 0u8..5;
    let act = prop_oneof![
        3 => (ticket.clone(), any::<bool>(), 1u32..4, 1u64..5)
            .prop_map(|(ticket, gpu, amount, hours)| Act::Request { ticket, gpu, amount, hours }),
        4 => ticket.clone().prop_map(|ticket| Act::Approve { ticket }),
        2 => (ticket, any::<bool>()).prop_map(|(ticket, found)| Act::Return { ticket, found }),
        // Exactly a day is drawn often: a day's limits turn on that hour.
        2 => prop_oneof![1u64..30, Just(24)].prop_map(|hours| Act::Wait { hours }),
        2 => (0usize..4, prop::option::of(0u64..9))
            .prop_map(|(which, most)| Act::Cap { which, most }),
        1 => prop::option::of(any::<bool>()).prop_map(|allowed| Act::Machine { allowed }),
    ];
    prop::collection::vec(act, 1..40)
}

/// A job as the test's own book has it.
#[derive(Clone)]
struct Noted {
    ask: Ask,
    gpu_ms: u64,
    facts: u64,
    approved: bool,
    back_at: Option<u64>,
    end: Option<End>,
}

/// The Owner's limits as the test set them: GPU time a day, active jobs, one run, facts a day.
#[derive(Default)]
struct Limits {
    caps: [Option<u64>; 4],
    machine: Option<bool>,
}

impl Limits {
    /// Whether one more job fits, said again from the row's own words and not from the pack's code.
    fn admit(&self, book: &BTreeMap<u8, Noted>, new: &Noted, now: u64, asking: bool) -> bool {
        let within = |cap: Option<u64>, amount: u64| cap.is_none_or(|most| amount <= most);
        let counts = |old: &&Noted| match (old.approved, old.back_at) {
            (true, back) => back.is_none_or(|at| now - at < DAY_MS),
            // A hold is counted while somebody asks for more, and never against an approval.
            (false, None) => asking,
            (false, Some(_)) => false,
        };
        let day = |of: fn(&Noted) -> u64| book.values().filter(counts).map(of).sum::<u64>();
        let active = book
            .values()
            .filter(|old| old.approved && old.back_at.is_none());
        let [gpu_day, active_most, run, facts_day] = self.caps;
        within(run, new.ask.run_ms)
            && (asking || within(active_most, active.count() as u64 + 1))
            && (new.gpu_ms == 0
                || self.machine != Some(false) && within(gpu_day, day(|n| n.gpu_ms) + new.gpu_ms))
            && (new.facts == 0 || within(facts_day, day(|n| n.facts) + new.facts))
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// Whatever is done in whatever order: a job is let through exactly when the limits the Owner
    /// set admit it, nothing is approved but by an approval, a retry counts once, what was asked
    /// for never changes, and an end is final.
    #[test]
    fn a_job_moves_only_as_the_limits_and_the_operator_let_it(acts in acts()) {
        let (mut bench, plan) = Bench::new();
        let ids: Vec<Id> = (0..5).map(|n| id(&format!("ticket {n}"))).collect();
        let keys = [GPU_MS_PER_DAY, ACTIVE_JOBS, RUN_MS_PER_JOB, FACTS_PER_DAY];
        let mut limits = Limits::default();
        let mut book: BTreeMap<u8, Noted> = BTreeMap::new();
        for act in acts {
            let now = bench.now.0;
            match act {
                Act::Wait { hours } => bench.now.0 += hours * HOUR,
                Act::Cap { which, most } => {
                    let unit = if which % 2 == 0 { HOUR } else { 1 };
                    let most = most.map(|most| most * unit);
                    limits.caps[which] = most;
                    bench.cap(keys[which].clone(), most);
                }
                Act::Machine { allowed } => {
                    limits.machine = allowed;
                    let named = |here: bool| id(if here { "machine" } else { "elsewhere" });
                    let list = |here| Value::List(vec![Value::Text(named(here).to_hex())]);
                    bench.settings.insert(GPU_MACHINES, allowed.map_or(Value::Absent, list));
                }
                Act::Request { ticket, gpu, amount, hours } => {
                    let preset = if gpu {
                        Preset::Gpu { gpus: amount }
                    } else {
                        Preset::Facts { facts: amount }
                    };
                    let run_ms = hours * HOUR;
                    let ask = ask(&plan, ids[ticket as usize], preset, run_ms);
                    let new = Noted {
                        gpu_ms: if gpu { run_ms * u64::from(amount) } else { 0 },
                        facts: if gpu { 0 } else { amount.into() },
                        approved: false,
                        back_at: None,
                        end: None,
                        ask,
                    };
                    let answer = bench.act::<_, Moved>(JOB_REQUEST, &new.ask);
                    match book.get(&ticket) {
                        Some(old) if old.ask == new.ask => prop_assert!(answer.is_ok()),
                        Some(_) => prop_assert_eq!(answer.unwrap_err().word, JOB_CONFLICT),
                        None if limits.admit(&book, &new, now, true) => {
                            prop_assert_eq!(answer.unwrap().stage, Stage::Held);
                            book.insert(ticket, new);
                        }
                        None => prop_assert_eq!(answer.unwrap_err().word, JOB_OVER_LIMIT),
                    }
                }
                Act::Approve { ticket } => {
                    let seen = bench.seen().jobs;
                    let seen = seen.iter().find(|j| j.job.ask.ticket == ids[ticket as usize]);
                    let yes = Approve {
                        ticket: ids[ticket as usize],
                        snapshot: seen.map_or(id("nothing"), |job| job.snapshot),
                    };
                    let answer = bench.act::<_, Moved>(JOB_APPROVE, &yes);
                    let old = book.get(&ticket).cloned();
                    match old {
                        None => prop_assert_eq!(answer.unwrap_err().word, JOB_UNKNOWN),
                        Some(old) if old.back_at.is_some() => {
                            prop_assert_eq!(answer.unwrap_err().word, JOB_CONFLICT);
                        }
                        Some(old) if old.approved => prop_assert!(answer.is_ok()),
                        Some(old) if limits.admit(&book, &old, now, false) => {
                            prop_assert!(matches!(answer.unwrap().stage, Stage::Approved(_)));
                            book.get_mut(&ticket).unwrap().approved = true;
                        }
                        Some(_) => prop_assert_eq!(answer.unwrap_err().word, JOB_OVER_LIMIT),
                    }
                }
                Act::Return { ticket, found } => {
                    let made = if found { result } else { no_result };
                    let back = made(ids[ticket as usize]);
                    let answer = bench.act::<_, Moved>(JOB_RETURN, &back);
                    match book.get_mut(&ticket) {
                        None => prop_assert_eq!(answer.unwrap_err().word, JOB_UNKNOWN),
                        Some(old) if old.back_at.is_some() && old.end.as_ref() == Some(&back.end) => {
                            prop_assert!(answer.is_ok());
                        }
                        Some(old) if old.back_at.is_some() => {
                            prop_assert_eq!(answer.unwrap_err().word, JOB_CONFLICT);
                        }
                        Some(old) if !old.approved && found => {
                            prop_assert_eq!(answer.unwrap_err().word, JOB_HELD);
                        }
                        Some(old) => {
                            prop_assert!(answer.is_ok());
                            old.back_at = Some(now);
                            old.end = Some(back.end);
                        }
                    }
                }
            }
            // The rows say what the book says, and nothing beside it.
            let seen = bench.seen();
            prop_assert_eq!(seen.jobs.len(), book.len());
            for (ticket, noted) in &book {
                let job = seen.jobs.iter().find(|j| j.job.ask.ticket == ids[*ticket as usize]);
                let job = &job.unwrap().job;
                prop_assert_eq!(&job.ask, &noted.ask);
                let stage = match &job.stage {
                    Stage::Held => (false, None, None),
                    Stage::Withdrawn { at, why, .. } => {
                        (false, Some(at.0), Some(End::Negative { why: why.clone() }))
                    }
                    Stage::Approved(_) => (true, None, None),
                    Stage::Returned { at, end, .. } => (true, Some(at.0), Some(end.clone())),
                };
                prop_assert_eq!(stage, (noted.approved, noted.back_at, noted.end.clone()));
            }
        }
    }
}

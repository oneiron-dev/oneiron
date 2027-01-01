use super::{bench::Bench, *};
use crate::job::{
    Approve, Ask, Counted, Design, End, Evidence, Jobs, Limit, Machines, Moved, Policy, Preset,
    Query, Return, Stage,
};
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::schedule::DAY_MS;
use core_pack_api::rows::scope::Moment;
use proptest::prelude::*;
use std::collections::BTreeMap;

const HOUR: u64 = 3_600_000;
const GPU: Preset = Preset::Gpu { gpus: 1 };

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

fn planned(v: &mut Vault) -> PlanRevision {
    let _: PutResult = v.owner(PUT, &plan(), place());
    let list: List = v.owner(READ, &Read::default(), place());
    list.plan.unwrap()
}

fn jobs(v: &mut Vault) -> Jobs {
    v.owner(JOB_READ, &Query::default(), place())
}

#[test]
fn a_limit_nobody_set_reads_not_set_and_adds_no_cap() {
    let mut v = installed();
    let plan = planned(&mut v);
    let unset = Policy {
        gpu_ms_per_day: Limit::NotSet,
        active: Limit::NotSet,
        run_ms_per_job: Limit::NotSet,
        facts_per_day: Limit::NotSet,
        gpu_machines: Machines::NotSet,
    };
    assert_eq!(jobs(&mut v).policy, unset);

    let week = 7 * 24 * HOUR;
    for ticket in ["first", "second"].map(id) {
        let huge = ask(&plan, ticket, Preset::Gpu { gpus: 64 }, week);
        let held: Moved = v.owner(JOB_REQUEST, &huge, place());
        assert_eq!(held.stage, Stage::Held);
        let query = Query {
            ticket: Some(ticket),
        };
        let one: Jobs = v.owner(JOB_READ, &query, place());
        assert_eq!(one.jobs.len(), 1);
        assert_eq!(one.jobs[0].snapshot, held.snapshot);
        assert_eq!(one.jobs[0].job.ask, huge);
        let yes = Approve {
            ticket,
            snapshot: held.snapshot,
        };
        let approved: Moved = v.owner(JOB_APPROVE, &yes, place());
        assert!(matches!(approved.stage, Stage::Approved(_)));
    }
    let read = jobs(&mut v);
    assert_eq!((read.counted.active, read.counted.held), (2, 0));
    assert_eq!(read.counted.day_gpu_ms, 2 * 64 * week);
    assert_eq!(read.policy, unset);

    v.put_setting(GPU_MS_PER_DAY, Value::Int(0));
    let read = jobs(&mut v);
    assert_eq!(read.policy.gpu_ms_per_day, Limit::AtMost(0));
    let over = refused(v.owner_answer(JOB_REQUEST, &ask(&plan, id("third"), GPU, 1), place()));
    assert_eq!(over.word, JOB_OVER_LIMIT);
    assert!(over.why.contains(GPU_MS_PER_DAY.as_str()), "{over}");
}

#[test]
fn a_request_gives_no_leave_to_run_and_a_yes_is_for_one_job() {
    let mut v = installed();
    let plan = planned(&mut v);
    let lead = v.let_in("Lead", None);
    let other = v.let_in("Other", None);
    let powers = [READ, JOB_REQUEST, JOB_RETURN, JOB_READ];
    for person in [lead, other] {
        let holder = Holder::person(person.person);
        v.give(holder, None, &powers, Reach::At(place()));
    }
    v.never_ask_for_reversible_work();

    let ticket = id("ticket");
    let job = ask(&plan, ticket, GPU, HOUR);
    let held: Moved = v.done_by(Some(lead.key), JOB_REQUEST, &job, place());
    let yes = Approve {
        ticket,
        snapshot: held.snapshot,
    };
    let word = refused(v.call_as(&lead.key, JOB_APPROVE, &yes, place())).word;
    assert_eq!(word.as_str(), "grant.missing_power");
    let early = v.call_as(&lead.key, JOB_RETURN, &result(ticket), place());
    assert_eq!(refused(early).word, JOB_HELD);
    assert_eq!(jobs(&mut v).jobs[0].job.stage, Stage::Held);

    let again: Moved = v.done_by(Some(lead.key), JOB_REQUEST, &job, place());
    assert_eq!(again, held);
    let mut longer = job.clone();
    longer.run_ms += 1;
    for (who, taken) in [(lead, &longer), (other, &job)] {
        let answer = v.call_as(&who.key, JOB_REQUEST, taken, place());
        assert_eq!(refused(answer).word, JOB_CONFLICT);
    }
    assert_eq!(jobs(&mut v).counted.held, 1);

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

    let holder = Holder::person(other.person);
    v.give(holder, None, &[JOB_APPROVE], Reach::At(place()));
    let approved: Moved = v.done_by(Some(other.key), JOB_APPROVE, &yes, place());
    assert!(matches!(approved.stage, Stage::Approved(a) if a.by == other.person.0));
    let twice: Moved = v.owner(JOB_APPROVE, &yes, place());
    assert_eq!(approved, twice);
    assert_eq!(jobs(&mut v).counted.active, 1);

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
    let read = jobs(&mut v);
    assert_eq!(read.jobs[0].job.ask, job);
    assert_eq!((read.counted.active, read.counted.day_gpu_ms), (0, HOUR));
}

#[test]
fn an_approval_judges_the_plan_the_scope_and_the_limits_again() {
    let mut v = installed();
    let first = planned(&mut v);
    let job = ask(&first, id("ticket"), GPU, 4 * HOUR);
    let held: Moved = v.owner(JOB_REQUEST, &job, place());
    let yes = Approve {
        ticket: job.ticket,
        snapshot: held.snapshot,
    };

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
        v.put_setting(key.clone(), tight);
        let over = refused(v.owner_answer(JOB_APPROVE, &yes, place()));
        assert_eq!(over.word, JOB_OVER_LIMIT);
        assert!(over.why.contains(key.as_str()), "{over}");
        v.put_setting(key, wide);
    }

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
    let read = jobs(&mut v);
    assert_eq!(
        read.jobs[0].job.ask.design, job.design,
        "the design is the first plan's still"
    );
}

impl Bench {
    fn cap(&mut self, key: Name, most: Option<u64>) {
        let value = most.map_or(Value::Absent, |n| Value::Int(n as i64));
        self.cx.settings.insert(key, value);
    }

    fn seen(&mut self) -> Jobs {
        self.act(JOB_READ, &Query::default()).unwrap()
    }

    fn hold(&mut self, request: &Ask) -> Result<Approve, Refusal> {
        let held: Moved = self.act(JOB_REQUEST, request)?;
        assert_eq!(held.stage, Stage::Held);
        Ok(Approve {
            ticket: request.ticket,
            snapshot: held.snapshot,
        })
    }
}

#[test]
fn approvals_pin_the_whole_vault_but_list_only_local_jobs() {
    let mut b = Bench::new();
    b.cap(ACTIVE_JOBS, Some(1));
    let first = b.publish(&plan());
    let one = b.hold(&ask(&first, id("first"), GPU, HOUR)).unwrap();
    let two = b.hold(&ask(&first, id("second"), GPU, HOUR)).unwrap();
    let a = b.answer(JOB_APPROVE, &one).unwrap();
    let c = b.answer(JOB_APPROVE, &two).unwrap();
    assert!(b.commit(a.batch));
    assert!(!b.commit(c.batch));
    assert_eq!(
        b.answer(JOB_APPROVE, &two).unwrap_err().word,
        JOB_OVER_LIMIT
    );
    assert_eq!(b.seen().counted.active, 1);

    b.cx.place = other_place();
    let second = b.publish(&plan());
    assert_eq!(b.seen().counted, Counted::default());
    let here = b.hold(&ask(&second, id("first"), GPU, HOUR)).unwrap();
    assert_eq!(
        b.answer(JOB_APPROVE, &here).unwrap_err().word,
        JOB_OVER_LIMIT
    );
}

#[test]
fn an_approval_counts_until_a_day_after_return() {
    let mut b = Bench::new();
    let plan = b.publish(&plan());
    b.cap(GPU_MS_PER_DAY, Some(6 * HOUR));
    let run = |b: &mut Bench, name: &str, hours: u64| -> Result<Moved, Refusal> {
        let approve = b.hold(&ask(&plan, id(name), GPU, hours * HOUR))?;
        b.act(JOB_APPROVE, &approve)
    };
    run(&mut b, "waits", 4).unwrap();
    b.cx.at.0 += 2 * DAY_MS;
    assert_eq!(run(&mut b, "early", 4).unwrap_err().word, JOB_OVER_LIMIT);
    b.act::<Moved>(JOB_RETURN, &result(id("waits"))).unwrap();
    b.cx.at.0 += DAY_MS - 1;
    assert_eq!(run(&mut b, "early", 4).unwrap_err().word, JOB_OVER_LIMIT);
    b.cx.at.0 += 1;
    run(&mut b, "available", 6).unwrap();
}

#[test]
fn a_job_needs_work_a_planned_entry_and_distinct_plain_roles() {
    let mut b = Bench::new();
    let first = b.publish(&plan());
    let ticket = id("ticket");
    let mut job = ask(&first, ticket, GPU, HOUR);
    let invalid = |job: &Ask| {
        assert_eq!(
            b.answer(JOB_REQUEST, job).unwrap_err().word,
            JOB_INVALID,
            "{job:?}"
        )
    };
    for (preset, time) in [
        (Preset::Gpu { gpus: 0 }, HOUR),
        (Preset::Facts { facts: 0 }, HOUR),
        (GPU, 0),
        (Preset::Facts { facts: 1 }, 0),
    ] {
        invalid(&ask(&first, ticket, preset, time));
    }
    let roles: &[&[&str]] = &[
        &[],
        &[""],
        &["a whole sentence about the model"],
        &["../held-out"],
        &["data/held-out"],
        &["held-out", "held-out"],
    ];
    for names in roles {
        job.design.evidence = names
            .iter()
            .map(|role| Evidence {
                role: role.to_string(),
                digest: [1; 32],
            })
            .collect();
        invalid(&job);
    }
    let mut job = ask(&first, ticket, GPU, HOUR);
    job.design.entry = id("unplanned");
    invalid(&job);
    assert!(b.seen().jobs.is_empty());

    let mut next = plan();
    next.expected = Some(first.digest);
    let entry = &mut next.entries[0];
    entry.hub = Hub::NoWeights;
    entry.proposed = false;
    entry.proposal_rank = None;
    let paper = b.publish(&next);
    assert_eq!(
        b.hold(&ask(&paper, ticket, GPU, HOUR)).unwrap_err().word,
        JOB_INVALID
    );
    b.hold(&ask(&paper, ticket, Preset::Facts { facts: 1 }, HOUR))
        .unwrap();
}

#[derive(Clone, Debug)]
enum Act {
    Request(Id, Preset, u64),
    Approve(Id),
    Return(Return),
    Wait(u64),
    Cap(usize, Option<u64>),
    Machine(Option<bool>),
}

fn acts() -> impl Strategy<Value = Vec<Act>> {
    let ticket = (0u8..5).prop_map(|n| id(&format!("ticket {n}")));
    let preset = prop_oneof![
        (1u32..4).prop_map(|gpus| Preset::Gpu { gpus }),
        (1u32..4).prop_map(|facts| Preset::Facts { facts }),
    ];
    let act = prop_oneof![
        3 => (ticket.clone(), preset, 1u64..5).prop_map(|(t, p, h)| Act::Request(t, p, h * HOUR)),
        4 => ticket.clone().prop_map(Act::Approve),
        2 => (ticket, any::<bool>()).prop_map(|(t, found)| {
            Act::Return(if found { result(t) } else { no_result(t) })
        }),
        2 => prop_oneof![1u64..30, Just(24)].prop_map(Act::Wait),
        2 => (0usize..4, prop::option::of(0u64..9)).prop_map(|(i, n)| Act::Cap(i, n)),
        1 => prop::option::of(any::<bool>()).prop_map(Act::Machine),
    ];
    prop::collection::vec(act, 1..40)
}

#[derive(Debug, PartialEq, Eq)]
struct History {
    ask: Ask,
    snapshot: Id,
    requested: Moment,
    approved: Option<Moment>,
    returned: Option<(Moment, End)>,
}

type Book = BTreeMap<Id, History>;

fn cost(ask: &Ask) -> (u64, u64) {
    match ask.preset {
        Preset::Gpu { gpus } => (ask.run_ms * u64::from(gpus), 0),
        Preset::Facts { facts } => (0, facts.into()),
    }
}

fn counted(book: &Book, now: Moment) -> Counted {
    let mut counts = Counted::default();
    for row in book.values() {
        let (gpu, facts) = cost(&row.ask);
        if row.approved.is_some() {
            if row.returned.is_none() {
                counts.active += 1;
            }
            if row
                .returned
                .as_ref()
                .is_none_or(|(at, _)| now.0 < at.0 + DAY_MS)
            {
                counts.day_gpu_ms += gpu;
                counts.day_facts += facts;
            }
        } else if row.returned.is_none() {
            counts.held += 1;
            counts.held_gpu_ms += gpu;
            counts.held_facts += facts;
        }
    }
    counts
}

#[derive(Default)]
struct Limits {
    caps: [Option<u64>; 4],
    machine: Option<bool>,
}

impl Limits {
    fn allows(&self, used: Counted, ask: &Ask, holding: bool) -> bool {
        let [day, active, run, quota] = self.caps;
        let within = |cap: Option<u64>, value| cap.is_none_or(|n| value <= n);
        let (gpu, facts) = cost(ask);
        let include = |held| if holding { held } else { 0 };
        within(run, ask.run_ms)
            && (holding || within(active, used.active + 1))
            && (gpu == 0
                || self.machine != Some(false)
                    && within(day, used.day_gpu_ms + include(used.held_gpu_ms) + gpu))
            && (facts == 0 || within(quota, used.day_facts + include(used.held_facts) + facts))
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]
    #[test]
    fn a_job_moves_only_as_the_limits_and_the_operator_let_it(acts in acts()) {
        let mut b = Bench::new();
        let plan = b.publish(&plan());
        let keys = [GPU_MS_PER_DAY, ACTIVE_JOBS, RUN_MS_PER_JOB, FACTS_PER_DAY];
        let mut limits = Limits::default();
        let mut book = Book::new();
        for act in acts {
            let at = b.cx.at;
            let used = counted(&book, at);
            match act {
                Act::Wait(hours) => b.cx.at.0 += hours * HOUR,
                Act::Cap(i, most) => {
                    let cap = most.map(|n| n * [HOUR, 1, HOUR, 1][i]);
                    limits.caps[i] = cap;
                    b.cap(keys[i].clone(), cap);
                }
                Act::Machine(allowed) => {
                    limits.machine = allowed;
                    let machine = |here| id(if here { "machine" } else { "elsewhere" });
                    let list = |here| Value::List(vec![Value::Text(machine(here).to_hex())]);
                    b.cx.settings.insert(GPU_MACHINES, allowed.map_or(Value::Absent, list));
                }
                Act::Request(ticket, preset, run_ms) => {
                    let ask = ask(&plan, ticket, preset, run_ms);
                    let answer = b.act::<Moved>(JOB_REQUEST, &ask);
                    match book.get(&ticket) {
                        Some(old) if old.ask == ask => prop_assert_eq!(answer.unwrap().snapshot, old.snapshot),
                        Some(_) => prop_assert_eq!(answer.unwrap_err().word, JOB_CONFLICT),
                        None if limits.allows(used, &ask, true) => {
                            let Moved { snapshot, stage } = answer.unwrap();
                            prop_assert_eq!(stage, Stage::Held);
                            book.insert(ticket, History {
                                ask, snapshot, requested: at, approved: None, returned: None,
                            });
                        }
                        None => prop_assert_eq!(answer.unwrap_err().word, JOB_OVER_LIMIT),
                    }
                }
                Act::Approve(ticket) => {
                    let entry = book.get_mut(&ticket);
                    let snapshot = entry.as_ref().map_or(id("unknown"), |e| e.snapshot);
                    let answer = b.act::<Moved>(JOB_APPROVE, &Approve { ticket, snapshot });
                    match entry {
                        None => prop_assert_eq!(answer.unwrap_err().word, JOB_UNKNOWN),
                        Some(old) if old.returned.is_some() => prop_assert_eq!(answer.unwrap_err().word, JOB_CONFLICT),
                        Some(old) if old.approved.is_some() => prop_assert!(answer.is_ok()),
                        Some(old) if limits.allows(used, &old.ask, false) => {
                            prop_assert!(matches!(answer.unwrap().stage, Stage::Approved(_)));
                            old.approved = Some(at);
                        }
                        Some(_) => prop_assert_eq!(answer.unwrap_err().word, JOB_OVER_LIMIT),
                    }
                }
                Act::Return(back) => {
                    let answer = b.act::<Moved>(JOB_RETURN, &back);
                    match book.get_mut(&back.ticket) {
                        None => prop_assert_eq!(answer.unwrap_err().word, JOB_UNKNOWN),
                        Some(old) if old.returned.is_some() => {
                            let prior = &old.returned.as_ref().unwrap().1;
                            let expected = if prior == &back.end { Ok(()) } else { Err(JOB_CONFLICT) };
                            prop_assert_eq!(answer.map(|_| ()).map_err(|e| e.word), expected);
                        }
                        Some(old) if old.approved.is_none() && matches!(back.end, End::Result{..}) => {
                            prop_assert_eq!(answer.unwrap_err().word, JOB_HELD);
                        }
                        Some(old) => {
                            prop_assert!(answer.is_ok());
                            old.returned = Some((at, back.end));
                        }
                    }
                }
            }
            let seen = b.seen();
            prop_assert_eq!(seen.counted, counted(&book, b.cx.at));
            let mut actual = Book::new();
            for row in seen.jobs {
                let (approved, returned) = match row.job.stage {
                    Stage::Held => (None, None),
                    Stage::Withdrawn { at, why, .. } => (None, Some((at, End::Negative { why }))),
                    Stage::Approved(a) => (Some(a.at), None),
                    Stage::Returned { approval, at, end, .. } => (Some(approval.at), Some((at, end))),
                };
                prop_assert_eq!(row.job.who, b.cx.actor.id);
                let item = History {
                    ask: row.job.ask, snapshot: row.snapshot, requested: row.job.at, approved, returned,
                };
                prop_assert!(actual.insert(item.ask.ticket, item).is_none());
            }
            prop_assert_eq!(&actual, &book);
        }
    }
}

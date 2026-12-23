//! The law of a booking, moved by hand: no vault, no provider, no worker, no clock.

use super::law::{Fit, Offer, Sight, Waiter, fits, share_out};
use super::*;
use crate::forms::{DeviceClaim, REQUIRE_DEFAULT, Request, Sharing, WorkloadPin};
use crate::scope_bounds::MINIMUM_CONTRACT;
use core_pack_api::InputRead;
use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::rows::store::{Draft, Row};
use proofs_host::models::{BodyAlone, Rows, call_of_a_person, stamp};
use proptest::prelude::*;
use std::collections::BTreeMap;

const MINUTE: u64 = 60_000;
const NOON: u64 = 100_000 * MINUTE;

fn id(text: &str) -> Id {
    Id::of(Purpose::new("gpu.test_card"), &[text.as_bytes()])
}

fn nth(n: u64) -> Id {
    id(&n.to_string())
}

fn rate() -> Rate {
    Rate {
        account: Account {
            provider: "prov".into(),
            name: "one".into(),
        },
        kind: Name::new("big"),
        unit: Name::new("unit"),
        quantum_ms: MINUTE,
        units: 3,
    }
}

/// Twenty minutes of work and ten of setup, to be started within two hours.
fn booking() -> Booking {
    Booking {
        booker: id("booker"),
        at: Moment(NOON),
        how: How::Direct {
            account: rate().account,
            kinds: vec![rate().kind],
        },
        work_ms: 20 * MINUTE,
        run_ms: 30 * MINUTE,
        until: Moment(NOON + 120 * MINUTE),
        waits: true,
        gpu: true,
    }
}

#[derive(Clone, Debug)]
enum Step {
    Later(u64),
    Turn(Word, Offer, Option<NotStarted>, [bool; 2]),
    Start(u64),
    /// It is held at its start: by the vault, or by what the card lacks.
    Hold(bool),
}

fn word() -> impl Strategy<Value = Word> {
    let why = prop::sample::select(vec![Missed::NotReady, Missed::NoGpu, Missed::Gone]);
    let exit = prop_oneof![
        (0i32..3).prop_map(Exit::Code),
        Just(Exit::RunnerError),
        Just(Exit::Lost),
    ];
    let stop = prop::sample::select(vec![None, Some(StopKind::Graceful), Some(StopKind::Force)]);
    let left = prop::collection::vec(Just(("part".to_owned(), 7u64)), 0..2);
    prop_oneof![
        4 => Just(Word::Look),
        1 => (0u64..3, why).prop_map(|(card, why)| Word::Missed { card: nth(card), why }),
        1 => (0u64..3).prop_map(|card| Word::Barred { card: nth(card) }),
        2 => (exit, 0u64..90 * MINUTE, stop).prop_map(|(exit, held_ms, stopped)| {
            Word::Ended { exit, held_ms, stopped }
        }),
        2 => left.prop_map(|left| Word::Returned(Files { home_bytes: 5, left })),
    ]
}

fn step() -> impl Strategy<Value = Step> {
    let never = Offer::Never(NotStarted::NoRuntime);
    let offer = prop_oneof![
        4 => (0u64..3).prop_map(|card| Offer::Card(nth(card))),
        1 => Just(Offer::Wait(Vec::new())),
        2 => Just(Offer::Ask),
        1 => Just(never),
    ];
    let mostly = prop::bool::weighted(0.9);
    let over = prop_oneof![
        18 => Just(None),
        1 => Just(Some(NotStarted::Withdrawn)),
        1 => Just(Some(NotStarted::WorkloadWithdrawn)),
    ];
    prop_oneof![
        2 => (0u64..20).prop_map(Step::Later),
        6 => (word(), offer, over, [mostly, mostly]).prop_map(|(word, offer, over, stands)| {
            Step::Turn(word, offer, over, stands)
        }),
        3 => (0u64..3).prop_map(Step::Start),
        1 => any::<bool>().prop_map(Step::Hold),
    ]
}

proptest! {
    /// Whatever words come in whatever order: a job starts at most once, from the card it is queued on, before its
    /// time is over and never after it or its workload was withdrawn. What is over stays so. A job that never started has no unit
    /// of work, and one that did has those of the time it held its card, which is not longer than it ran. A runtime
    /// is let go when nothing of the job ran there, or all of that is home.
    ///
    /// One that is held at its start, by the card or by the vault, stays on a card of its own or its lane's, and gives
    /// back one it had by its company's turn. A card that others may want it leaves to them for ten minutes.
    #[test]
    fn law_no_order_of_words_starts_a_job_twice(
        how in 0usize..3,
        steps in prop::collection::vec(step(), 1..60),
    ) {
        let booking = Booking {
            how: match how {
                0 => booking().how,
                1 => How::Named { card: nth(0) },
                _ => How::Shared { kinds: vec![rate().kind], wait_ms: None },
            },
            ..booking()
        };
        let is_its_own = matches!(booking.how, How::Direct { .. });
        let had_the_turn = matches!(booking.how, How::Shared { .. });
        let mut standing = Standing::default();
        let mut now = NOON;
        let mut started: Option<Run> = None;
        let mut over: Option<NotStarted> = None;
        for step in steps {
            let before = standing.clone();
            match step {
                Step::Later(minutes) => now += minutes * MINUTE,
                Step::Start(card) => {
                    let until = Moment(now + 60 * MINUTE);
                    let run = Run { card: nth(card), rate: rate(), at: Moment(now), until };
                    let queued = before.stage == Stage::Queued { card: run.card };
                    prop_assert_eq!(standing.start(run.clone()).is_ok(), queued);
                    if queued {
                        prop_assert!(started.replace(run).is_none(), "it had started before");
                    } else {
                        prop_assert_eq!(&standing, &before);
                    }
                }
                Step::Hold(barred) => {
                    let Stage::Queued { card } = before.stage else { continue };
                    let word = if barred { NOT_ALLOWED } else { words::BOUND_MISSING };
                    let why = vec![crate::blocker::because(word, None)];
                    if barred {
                        let sight = Sight {
                            now: Moment(now),
                            over,
                            offer: Offer::Ask,
                            card_stands: true,
                            attached: true,
                        };
                        let taken = standing.turn(&booking, &sight, Word::Barred { card });
                        prop_assert!(taken.is_ok());
                    } else {
                        standing.hold(&booking, Moment(now), why.clone());
                    }
                    prop_assert_eq!(&standing.blocked, &why);
                    let stage = if had_the_turn { &Stage::Waiting } else { &before.stage };
                    prop_assert_eq!(&standing.stage, stage);
                    if is_its_own {
                        prop_assert_eq!(&standing.missed, &before.missed);
                    } else {
                        prop_assert!(standing.rests_from(card, Moment(now)));
                        prop_assert!(!standing.rests_from(card, Moment(now + 10 * MINUTE)));
                    }
                }
                Step::Turn(word, offer, from_now_on, [card_stands, attached]) => {
                    over = over.or(from_now_on);
                    let sight = Sight {
                        now: Moment(now),
                        over,
                        offer: offer.clone(),
                        card_stands,
                        attached,
                    };
                    let fits = match (&word, &before.stage) {
                        (Word::Look, _) => true,
                        (Word::Missed { card, .. }, Stage::Queued { card: at }) => card == at,
                        (Word::Barred { card }, Stage::Queued { card: at }) => card == at,
                        (Word::Ended { .. }, Stage::Started(_)) => true,
                        (Word::Returned(_), Stage::Returning { .. }) => true,
                        _ => false,
                    };
                    let missed = matches!(word, Word::Missed { .. } | Word::Barred { .. });
                    let taken = standing.turn(&booking, &sight, word);
                    prop_assert_eq!(taken.is_ok(), fits);
                    if !fits {
                        prop_assert_eq!(&standing, &before);
                    }
                    let asked = before.stage == Stage::Waiting && offer == Offer::Ask;
                    prop_assert!(standing.asks == before.asks || (asked && over.is_none()));
                    let idle = matches!(standing.stage, Stage::Waiting | Stage::Queued { .. });
                    let late = now >= booking.until.0;
                    prop_assert!(!fits || missed || !idle || !(over.is_some() || late));
                }
            }
            if matches!(before.stage, Stage::Over { .. }) {
                prop_assert_eq!(&standing.stage, &before.stage);
            }
            let runs = matches!(standing.stage, Stage::Started(_) | Stage::Returning { .. });
            prop_assert!(!runs || started.is_some());
            match &standing.stage {
                Stage::Over { outcome: Outcome::DidNotStart(_), .. } => {
                    prop_assert_eq!(&started, &None);
                    prop_assert!((0..3).all(|card| standing.is_done_with(nth(card))));
                }
                Stage::Over { outcome: Outcome::Ran { run, held_ms, units, files, .. }, at } => {
                    prop_assert_eq!(started.as_ref(), Some(run));
                    prop_assert!(*held_ms <= at.0 - run.at.0);
                    prop_assert_eq!(*units, held_ms.div_ceil(MINUTE) * 3);
                    let home = files.as_ref().is_some_and(|files| files.left.is_empty());
                    prop_assert_eq!(standing.is_done_with(run.card), home);
                }
                _ => {
                    if let Some(card) = standing.card() {
                        prop_assert!(!standing.is_done_with(card));
                    }
                }
            }
        }
    }

    /// Every free card goes to one job that it fits, and no job gets two. A card is left only when nothing that
    /// waits fits it, and of one company no younger job passes an older one that fits the same card.
    #[test]
    fn law_a_free_card_goes_to_one_job(
        cards in 0u64..5,
        jobs in prop::collection::vec(
            (0u64..3, 0u64..50, prop::collection::vec(any::<bool>(), 5)),
            0..12,
        ),
        had in prop::collection::vec(0u64..200, 3),
    ) {
        let free: Vec<Id> = (0..cards).map(nth).collect();
        let waiter = |(n, (company, at, fits)): (usize, &(u64, u64, Vec<bool>))| {
            let fits = free.iter().zip(fits).filter(|(_, fits)| **fits);
            Waiter {
                order: id(&format!("job {n}")),
                company: nth(*company),
                at: Moment(NOON + at),
                run_ms: 30,
                fits: fits.map(|(card, _)| *card).collect(),
            }
        };
        let waiters: Vec<Waiter> = jobs.iter().enumerate().map(waiter).collect();
        let had = had.iter().zip(0u64..).map(|(ms, n)| (nth(n), *ms));
        let had: BTreeMap<Id, u64> = had.collect();
        let given = share_out(&free, &waiters, had.clone());
        let mut cards: Vec<Id> = given.values().copied().collect();
        cards.sort();
        cards.dedup();
        prop_assert_eq!(cards.len(), given.len());
        for one in &waiters {
            let Some(card) = given.get(&one.order) else {
                prop_assert!(one.fits.iter().all(|card| cards.contains(card)));
                continue;
            };
            prop_assert!(one.fits.contains(card));
            let passed = waiters.iter().filter(|other| other.company == one.company);
            for older in passed.filter(|other| (other.at, other.order) < (one.at, one.order)) {
                prop_assert!(!older.fits.contains(card) || given.contains_key(&older.order));
            }
        }
        if let Some(first) = free.first() {
            let key = |one: &&Waiter| (had[&one.company], one.at, one.order);
            let can = waiters.iter().filter(|one| one.fits.contains(first));
            let next = can.min_by_key(key).map(|one| one.order);
            let got = given.iter().find(|(_, card)| *card == first).map(|(order, _)| *order);
            prop_assert_eq!(got, next, "the first card goes by time had, then by age");
        }
    }

    /// One company's many old jobs do not keep another waiting: while both wait for the same card, neither is ahead
    /// by more than one run.
    #[test]
    fn law_many_jobs_of_one_company_do_not_starve_another(
        many in 2u64..20,
        runs in prop::collection::vec(1u64..60, 24),
    ) {
        let card = id("card");
        let job = |n: u64, company: &str, at: u64| Waiter {
            order: id(&format!("{company} {n}")),
            company: id(company),
            at: Moment(NOON + at),
            run_ms: runs[n as usize],
            fits: vec![card],
        };
        let mut waiting: Vec<Waiter> = (0..many).map(|n| job(n, "many", n)).collect();
        waiting.extend((0..3).map(|n| job(n + 20, "few", 1_000 + n)));
        let longest = waiting.iter().map(|one| one.run_ms).max().expect("jobs");
        let mut had: BTreeMap<Id, u64> = BTreeMap::new();
        loop {
            let left = |company: &str| waiting.iter().any(|one| one.company == id(company));
            if !left("many") || !left("few") {
                break;
            }
            let time = |company: &str| had.get(&id(company)).copied().unwrap_or(0);
            prop_assert!(time("many").abs_diff(time("few")) <= longest);
            let given = share_out(&[card], &waiting, had.clone());
            let next = waiting.iter().position(|one| given.contains_key(&one.order));
            let one = waiting.remove(next.expect("a job takes the card"));
            *had.entry(one.company).or_default() += one.run_ms;
        }
    }
}

/// Every runtime of its own costs units. After one that lacked something it needs, a job asks for no other. What the
/// vault's rows held it for may have cleared, and a runtime that never got ready says nothing of the next.
#[test]
fn a_job_asks_for_no_runtime_that_would_lack_the_same() {
    let booking = booking();
    let sight = |minutes: u64| Sight {
        now: Moment(NOON + minutes * MINUTE),
        over: None,
        offer: Offer::Card(nth(1)),
        card_stands: minutes < 10,
        attached: true,
    };
    let after_a_hold = |word: Option<Name>| {
        let mut standing = Standing::default();
        let looked = standing.turn(&booking, &sight(0), Word::Look);
        looked.expect("a card");
        if let Some(word) = word {
            let why = vec![crate::blocker::because(word, None)];
            standing.hold(&booking, sight(1).now, why);
        }
        let looked = standing.turn(&booking, &sight(10), Word::Look);
        looked.expect("too short");
        assert_eq!(standing.stage, Stage::Waiting);
        assert!(standing.has_missed(nth(1)));
        standing
    };
    for word in [words::BOUND_MISSING, words::NO_DEVICE, NOT_ALLOWED] {
        assert!(after_a_hold(Some(word)).is_unserved());
    }
    for word in [words::ORDER_HELD, words::WINDOW_CLOSED, NO_DATA_GRANT] {
        assert!(!after_a_hold(Some(word)).is_unserved());
    }
    let gone = after_a_hold(None);
    assert_eq!(gone.missed[0].why, Missed::Gone);
    assert!(!gone.is_unserved());
}

/// A runtime of its own that came without a GPU lacked something the job needs as well. The job is offered no other,
/// though its order waits.
#[test]
fn a_waiting_job_is_offered_no_runtime_after_one_without_a_gpu() {
    fn row<T: Serialize>(key: RowKey, place: Place, value: &T) -> (RowKey, Row) {
        let draft = Draft::in_form(key.clone(), key.table, place, value);
        draft.expect("a form of the pack").stamped(&stamp("a row"))
    }
    let (order, card) = (id("order"), id("card"));
    let (place, at) = (Place::whole_world(id("company")), Moment(NOON));
    let booking = Booking {
        waits: true,
        ..booking()
    };
    let mut standing = Standing {
        stage: Stage::Queued { card },
        asks: 1,
        ..Standing::default()
    };
    let sight = Sight {
        now: at,
        over: None,
        offer: Offer::Ask,
        card_stands: true,
        attached: true,
    };
    let why = Missed::NoGpu;
    let missed = standing.turn(&booking, &sight, Word::Missed { card, why });
    missed.expect("it was queued there");
    assert!(standing.is_unserved());

    // The runtime is still attached, and the floor reads all that from the rows.
    let rate = rate();
    let choice = pool::Choice {
        account: rate.account,
        number: 1,
        lines: vec![id("line")],
        cause: pool::Cause::Direct,
        want: want_id(order, 1),
        booker: booking.booker,
        place,
        kind: rate.kind,
        period: pool::Period {
            from: at,
            until: booking.until,
        },
        unit: rate.unit,
        quantum_ms: rate.quantum_ms,
        units: rate.units,
        run_ms: booking.run_ms,
        amount: 90,
    };
    let runtime = pool::Assignment {
        intent: pool::Intent {
            id: card,
            machine: id("machine"),
            line: id("line"),
            allowed_by: Vec::new(),
            at,
            choice,
        },
        runtime: "r1".into(),
        at,
        letting_go: false,
        ended: None,
        charged: None,
    };
    let rows = [
        row(booking_key(order), place, &booking),
        row(standing_key(order), place, &standing),
        row(
            RowKey::by_id(pool::STARTED, want_id(order, 1)),
            place,
            &card,
        ),
        row(RowKey::by_id(pool::ASSIGNMENT, card), place, &runtime),
    ];
    let body = crate::body();
    let cx = call_of_a_person(place, NOON, Default::default());
    let alone = BodyAlone::new(&body, cx, Rows(rows.into()), []);
    let call = Call {
        cx: &alone.cx,
        view: &alone.rows,
        core: &alone,
        input: InputRead {
            place,
            audience: Vec::new(),
            money: None,
            args: Vec::new(),
            recipients: Vec::new(),
        },
        own: false,
    };
    let floor = Floor::load(&call).expect("the rows read");
    let one = floor.at(order, &place).expect("it is booked");
    let sight = floor.sight(&call, &one).expect("the rows read");
    assert_eq!(sight.offer, Offer::Never(NotStarted::NoRuntime));
}

fn pin() -> WorkloadPin {
    WorkloadPin {
        spec: Vec::new(),
        scope_form: Name::new("local"),
        args: Vec::new(),
        request: Request {
            threads: 2,
            memory_mib: 1_024,
            disk_mib: 512,
            devices: vec![DeviceClaim {
                kind: Name::new("gpu"),
                count: 1,
                memory_mib: 8_192,
                features: Vec::new(),
                sharing: Sharing::Exclusive,
            }],
            tools: vec![Tool {
                name: "tool".into(),
                version: String::new(),
            }],
            whole_machine: false,
        },
        network: NETWORK_NONE,
        require: vec![Name::new("gpu.require.memory_cap")],
        outputs: Vec::new(),
        retry_safe: false,
        resumable: true,
    }
}

fn facts() -> Facts {
    let extra = [Name::new("gpu.require.memory_cap")];
    Facts {
        scope_forms: vec![Name::new("local")],
        enforces: [MINIMUM_CONTRACT, REQUIRE_DEFAULT, &extra].concat(),
        threads: 2,
        memory_mib: 1_024,
        disk_mib: 512,
        tools: vec![Tool {
            name: "tool".into(),
            version: "1".into(),
        }],
        devices: vec![DeviceFacts {
            id: "gpu0".into(),
            kind: Name::new("gpu"),
            memory_mib: 8_192,
            features: Vec::new(),
            held_by: None,
            busy_until: None,
        }],
        checkpoints: true,
    }
}

/// Each lack alone keeps the job off the card, by its own word; nothing is started under less than it needs.
#[test]
fn whatever_a_card_lacks_holds_the_job() {
    let pin = pin();
    let held = |facts: &Facts, [permitted, data_may_go, has_time]: [bool; 3]| {
        let fit = Fit {
            pin: &pin,
            request: &pin.request,
            facts,
            permitted,
            data_may_go,
            has_time,
        };
        let words = |why: Vec<Blocker>| why.into_iter().map(|blocker| blocker.word).collect();
        fits(&fit).map_err(words)
    };
    let all = [true; 3];
    assert_eq!(held(&facts(), all), Ok(vec!["gpu0".to_owned()]));
    let one = |word: Name| Err::<Vec<String>, Vec<Name>>(vec![word]);
    assert_eq!(
        held(&facts(), [false, true, true]),
        one(pool::NOT_PERMITTED)
    );
    assert_eq!(held(&facts(), [true, false, true]), one(NO_DATA_GRANT));
    assert_eq!(held(&facts(), [true, true, false]), one(NO_TIME));
    type Lack = fn(&mut Facts);
    let lacks: [(Lack, Name); 9] = [
        (|facts| facts.scope_forms.clear(), words::NO_SCOPE),
        (|facts| drop(facts.enforces.pop()), words::BOUND_MISSING),
        (|facts| facts.threads = 1, words::ABOVE_CEILING),
        (|facts| facts.memory_mib = 1, words::ABOVE_CEILING),
        (|facts| facts.disk_mib = 1, words::ABOVE_CEILING),
        (|facts| facts.tools.clear(), words::NO_TOOL),
        (|facts| facts.devices.clear(), words::NO_DEVICE),
        (
            |facts| facts.devices[0].memory_mib = 1,
            words::ABOVE_CEILING,
        ),
        (|facts| facts.checkpoints = false, NO_CHECKPOINTS),
    ];
    for (lack, word) in lacks {
        let mut less = facts();
        lack(&mut less);
        assert_eq!(held(&less, all), one(word));
    }
    // Without tree kill, the cutoff and emptiness a scope runs nothing, whatever the workload asks.
    let mut less = facts();
    less.enforces.remove(0);
    assert_eq!(held(&less, all), one(words::NO_SCOPE));
}

//! The gate of a pooled account, moved as the verbs move it: no vault, no provider, no clock.

use super::book::{Book, Open, Rules};
use super::*;
use core_pack_api::base::fingerprint::Purpose;
use proptest::prelude::*;
use std::collections::BTreeMap;

const MINUTE: u64 = 60_000;
const NOON: u64 = 100_000 * MINUTE;
const BIG: Name = Name::new("big");
const SMALL: Name = Name::new("small");

fn id(text: &str) -> Id {
    Id::of(Purpose::new("gpu.test_pool"), &[text.as_bytes()])
}

fn account(name: &str) -> Account {
    Account {
        provider: "prov".into(),
        name: name.into(),
    }
}

fn today() -> Period {
    Period {
        from: Moment(NOON - 600 * MINUTE),
        until: Moment(NOON + 6_000 * MINUTE),
    }
}

/// An account with 1,000 units left, two slots and no runtime.
fn reading(name: &str) -> Reading {
    Reading {
        account: account(name),
        at: Moment(NOON),
        period: today(),
        unit: Name::new("unit"),
        granted: 2_000,
        balance: 1_000,
        slots: 2,
        cash: Cash::Impossible,
        runtimes: Vec::new(),
        letting_go: Vec::new(),
        ended: Vec::new(),
    }
}

struct Bench {
    book: Book,
    seq: u64,
    asked: u64,
}

impl Bench {
    /// A quantum is a minute: `big` costs 3 units of it and `small` one.
    fn new(accounts: &[&str]) -> Bench {
        let permitted = accounts
            .iter()
            .map(|name| (account(name), vec![id("line")]));
        let gates = accounts
            .iter()
            .map(|name| (account(name), Gate::new(account(name))));
        let generation = Generation {
            membership: 1,
            boot: 7,
        };
        let book = Book {
            now: Moment(NOON),
            rules: Rules {
                quantum_ms: MINUTE,
                ask_gap_ms: 10 * MINUTE,
                early_gap_ms: 10 * MINUTE,
                refused_rounds: 3,
                full_ms: 360 * MINUTE,
                stale_ms: 2 * MINUTE,
                rates: BTreeMap::from([("prov/big".into(), 3), ("prov/small".into(), 1)]),
            },
            carrier: Some((id("carrier"), generation)),
            permitted: permitted.collect(),
            allowed_by: vec![id("allowlist")],
            gates: gates.collect(),
            seen: BTreeMap::new(),
            held: BTreeMap::new(),
            wants: Vec::new(),
            due: None,
            round: Round::default(),
            refusals: Vec::new(),
        };
        Bench {
            book,
            seq: 0,
            asked: 0,
        }
    }

    fn later(&mut self, minutes: u64) {
        self.book.now.0 += minutes * MINUTE;
    }

    fn want(&mut self, name: &str, kept: bool, at: Option<&str>) -> Id {
        let want = Want {
            booker: id("booker"),
            at: self.book.now,
            ask: Ask {
                kinds: vec![BIG, SMALL],
                run_ms: 60 * MINUTE,
                until: Moment(u64::MAX),
                kept,
                account: at.map(account),
            },
            dropped: false,
        };
        self.book.wants.push(Open {
            id: id(name),
            place: Place::whole_world(id("world")),
            want,
            started: None,
        });
        id(name)
    }

    fn stamp(&mut self) -> Stamp {
        self.seq += 1;
        let (machine, generation) = self.book.carrier.expect("a carrier");
        Stamp {
            machine,
            membership: generation.membership,
            boot: generation.boot,
            seq: self.seq,
            at: self.book.now,
        }
    }

    /// Reports the readings as of now, in a round the Schedule called; it answers what the pool would ask.
    fn round(&mut self, readings: &[Reading]) -> Vec<Choice> {
        let (machine, generation) = self.book.carrier.expect("a carrier");
        let round = self.book.round.taken + 1;
        self.book.due = Some(Due {
            round,
            at: self.book.now,
            machine,
            generation,
        });
        self.report(Some(round), readings).expect("a round");
        self.book.choices()
    }

    fn report(&mut self, round: Option<u64>, readings: &[Reading]) -> Result<(), Refusal> {
        let stamp = self.stamp();
        let now = self.book.now;
        let as_of_now = |reading: &Reading| Reading {
            at: now,
            ..reading.clone()
        };
        let readings = readings.iter().map(as_of_now).collect();
        self.book.report(stamp, round, readings)
    }

    /// Claims the choice and starts it, as the carrier does.
    fn start(&mut self, choice: &Choice) -> Result<Id, Refusal> {
        self.asked += 1;
        let intent = id(&format!("intent {}", self.asked));
        let machine = id("carrier");
        self.book
            .claim(intent, machine, id("line"), choice.clone())?;
        let mut wants = self.book.wants.iter_mut();
        let open = wants.find(|open| open.id == choice.want).expect("the want");
        open.started = Some(intent);
        Ok(intent)
    }

    fn told(&mut self, intent: Id, answered: Answered) -> Result<(), Refusal> {
        self.book.told(Told {
            generation: self.book.carrier.expect("a carrier").1,
            intent,
            at: self.book.now,
            answered,
        })
    }

    /// A round, its first ask, and the runtime the provider assigned.
    fn assigned(&mut self, readings: &[Reading], runtime: &str) -> Choice {
        let choice = self.round(readings).remove(0);
        let intent = self.start(&choice).expect("the ask");
        let runtime = runtime.to_owned();
        self.told(intent, Answered::Assigned { runtime })
            .expect("the word");
        choice
    }

    fn refused(&mut self, readings: &[Reading], status: u16) -> Choice {
        let choice = self.round(readings).remove(0);
        let intent = self.start(&choice).expect("the ask");
        let why = "no".to_owned();
        self.told(intent, Answered::Refused { status, why })
            .expect("the word");
        choice
    }

    fn closed(&self, name: &str) -> Vec<Closed> {
        self.book.closed(&account(name))
    }
}

/// The reading of an account whose runtime `key` ended now.
fn ended(name: &str, key: &str, at: Moment, why: Ending) -> Reading {
    let end = Ended {
        key: key.into(),
        at,
        why,
    };
    Reading {
        ended: vec![end],
        ..reading(name)
    }
}

#[test]
fn a_grant_never_lends_to_the_next() {
    let mut bench = Bench::new(&["one"]);
    bench.want("kept", true, None);
    let last = Reading {
        period: Period {
            from: Moment(0),
            until: Moment(NOON + MINUTE),
        },
        balance: 1_000_000,
        ..reading("one")
    };
    // 60 minutes of either kind do not fit in the minute that is left, whatever the balance.
    assert_eq!(bench.round(std::slice::from_ref(&last)), []);
    bench.later(1);
    assert!(
        bench.closed("one").contains(&Closed::NoReading),
        "its period is over"
    );
    let next = Reading {
        period: Period {
            from: Moment(NOON + MINUTE),
            until: Moment(NOON + 6_000 * MINUTE),
        },
        balance: 59,
        ..reading("one")
    };
    assert_eq!(
        bench.round(std::slice::from_ref(&next)),
        [],
        "59 units pay no hour"
    );
    let choices = bench.round(&[Reading {
        balance: 60,
        ..next
    }]);
    assert_eq!(
        choices[0].kind, SMALL,
        "60 units pay an hour of the small kind"
    );
    assert_eq!(
        bench.book.seen[&account("one")].len(),
        2,
        "one row a period"
    );
}

#[test]
fn a_stale_reading_and_one_from_before_a_change_start_nothing() {
    let mut bench = Bench::new(&["one"]);
    bench.want("first", true, None);
    bench.want("second", true, None);
    let choice = bench.round(&[reading("one")]).remove(0);
    bench.later(3);
    assert!(
        bench.start(&choice).is_err(),
        "three minutes is past the bound"
    );
    bench.assigned(&[reading("one")], "r1");
    bench.later(1);
    bench.report(None, &[reading("one")]).expect("a reading");
    assert!(!bench.closed("one").contains(&Closed::NoReading));
    let gate = bench.book.gates.get_mut(&account("one")).expect("a gate");
    gate.changed_at = Some(Moment(bench.book.now.0 + 1));
    assert!(bench.closed("one").contains(&Closed::NoReading));
}

#[test]
fn any_chance_of_cash_holds_every_ask() {
    for cash in [Cash::Possible, Cash::Unknown] {
        let mut bench = Bench::new(&["one"]);
        bench.want("kept", true, None);
        bench.want("direct", false, Some("one"));
        let shown = Reading {
            cash,
            ..reading("one")
        };
        assert_eq!(bench.round(&[shown]), []);
        assert_eq!(bench.closed("one"), [Closed::CashPossible]);
    }
}

#[test]
fn a_direct_ask_and_the_watch_share_one_gate() {
    let mut bench = Bench::new(&["one"]);
    bench.want("kept", true, None);
    bench.want("direct", false, None);
    let choices = bench.round(&[reading("one")]);
    assert_eq!(
        choices.iter().map(|c| c.cause).collect::<Vec<_>>(),
        [Cause::Direct, Cause::Watch]
    );
    let intent = bench.start(&choices[0]).expect("the first ask");
    for other in &choices {
        assert_eq!(bench.start(other).unwrap_err().word, NOT_OPEN);
    }
    bench.later(30);
    assert_eq!(
        bench.round(&[reading("one")]),
        [],
        "its outcome is still open"
    );
    bench.told(intent, Answered::NotTaken).expect("the look-up");
    assert!(bench.told(intent, Answered::NotTaken).is_err(), "said once");
    let next = bench.round(&[reading("one")]);
    assert_eq!(next[0].cause, Cause::Watch, "a direct want is one ask");
    bench.start(&next[0]).expect("the watch's ask");
    let gate = &bench.book.gates[&account("one")];
    assert_eq!((gate.asks, gate.asked_at), (2, Some(bench.book.now)));
}

#[test]
fn a_claim_that_was_never_started_burns_no_want_and_owes_nothing() {
    let mut bench = Bench::new(&["one"]);
    let want = bench.want("direct", false, None);
    let choice = bench.round(&[reading("one")]).remove(0);
    let claim = bench
        .book
        .claim(id("claim"), id("carrier"), id("line"), choice.clone());
    assert_eq!(claim.expect("the gate").0.choice, choice);
    let again = bench
        .book
        .claim(id("other"), id("carrier"), id("line"), choice);
    assert_eq!(again.unwrap_err().word, NOT_OPEN);
    bench
        .told(id("claim"), Answered::NotSent)
        .expect("the word");
    assert_eq!(bench.book.gates[&account("one")].owed, []);
    assert_eq!(
        bench.round(&[reading("one")]),
        [],
        "the attempt took the ten minutes"
    );
    bench.later(10);
    let next = bench.round(&[reading("one")]).remove(0);
    assert_eq!((next.want, next.number), (want, 2));
}

#[test]
fn an_account_is_asked_once_in_ten_minutes() {
    let mut bench = Bench::new(&["one", "two"]);
    bench.want("kept", true, None);
    bench.refused(&[reading("one")], 503);
    let open_at = Moment(NOON + 10 * MINUTE);
    assert_eq!(bench.closed("one"), [Closed::AskedAt { open_at }]);
    let other = bench.round(&[reading("one"), reading("two")]);
    assert!(
        other.iter().all(|c| c.account == account("two")),
        "the other account is open"
    );
    bench.later(9);
    assert_eq!(bench.round(&[reading("one")]), []);
    bench.later(1);
    let next = bench.round(&[reading("one")]);
    assert_eq!(next[0].kind, SMALL, "the kind that was refused comes last");
}

#[test]
fn the_watch_passes_an_account_that_refused_three_rounds() {
    let mut bench = Bench::new(&["one"]);
    bench.want("kept", true, None);
    for _ in 0..3 {
        bench.refused(&[reading("one")], 503);
        bench.later(10);
    }
    assert_eq!(bench.round(&[reading("one")]), []);
    assert_eq!(bench.closed("one"), [Closed::Stopped]);
    bench.want("anywhere", false, None);
    assert_eq!(
        bench.round(&[reading("one")]),
        [],
        "a want that names no account passes it too"
    );
    bench.want("there", false, Some("one"));
    let direct = bench.round(&[reading("one")]).remove(0);
    let intent = bench.start(&direct).expect("a person names the account");
    let runtime = "r1".to_owned();
    bench
        .told(intent, Answered::Assigned { runtime })
        .expect("the word");
    assert!(
        !bench.closed("one").contains(&Closed::Stopped),
        "an assignment ends the row"
    );
}

#[test]
fn full_is_no_refusal() {
    let mut bench = Bench::new(&["one"]);
    bench.want("first", true, None);
    bench.want("second", true, None);
    bench.assigned(&[reading("one")], "r1");
    bench.later(10);
    bench.refused(&[reading("one")], TOO_MANY_HELD);
    let until = Moment(NOON + 370 * MINUTE);
    assert!(bench.closed("one").contains(&Closed::Full { until }));
    assert_eq!(bench.book.gates[&account("one")].refused, []);
    bench.later(359);
    assert_eq!(bench.round(&[reading("one")]), []);
    bench.later(1);
    assert_eq!(
        bench.round(&[reading("one")]).len(),
        1,
        "full lasts six hours at most"
    );

    let mut empty = Bench::new(&["one"]);
    empty.want("kept", true, None);
    empty.refused(&[reading("one")], TOO_MANY_HELD);
    assert_eq!(
        empty.book.gates[&account("one")].refused,
        [BIG],
        "nothing is held there"
    );
}

#[test]
fn a_loss_gives_one_early_round_and_no_other_end_does() {
    use Ending::*;
    for why in [
        Lost,
        Reclaimed,
        Switched,
        Signalled,
        WorkerKilled,
        UnitsExhausted,
        Released,
        RanOut,
    ] {
        let mut bench = Bench::new(&["two", "one"]);
        bench.want("kept", true, None);
        bench.book.wants[0].want.ask.kinds = vec![SMALL, BIG];
        bench.assigned(&[reading("one")], "r1");
        bench.book.wants[0].want.ask.kinds = vec![BIG, SMALL];
        bench.later(5);
        let now = bench.book.now;
        bench
            .report(None, &[ended("one", "r1", now, why)])
            .expect("the end");
        assert_eq!(bench.book.choices(), [], "the account's own gate holds");
        bench.later(5);
        let early = bench.round(&[reading("one"), reading("two")]);
        if !why.is_a_loss() {
            assert_eq!(early, [], "{why:?}: the watch waits, at every account");
            bench.later(5);
            let next = bench.round(&[reading("one"), reading("two")]);
            assert_eq!(next[0].cause, Cause::Watch, "{why:?}: its next turn");
            continue;
        }
        let first = &early[0];
        assert_eq!(
            (first.cause, &first.account),
            (Cause::Early, &account("one"))
        );
        assert_eq!(first.kind, SMALL, "the kind that was lost comes first");
        let intent = bench.start(first).expect("the early round");
        let runtime = "r2".to_owned();
        bench
            .told(intent, Answered::Assigned { runtime })
            .expect("the word");
        bench.later(1);
        let now = bench.book.now;
        bench
            .report(None, &[ended("one", "r2", now, why)])
            .expect("the end");
        bench.later(8);
        bench.report(None, &[reading("one")]).expect("a reading");
        assert_eq!(
            bench.book.choices(),
            [],
            "nine minutes after the last early round"
        );
        bench.later(1);
        bench.report(None, &[reading("one")]).expect("a reading");
        assert_eq!(bench.book.choices()[0].cause, Cause::Early);
        bench.later(1);
        bench.report(None, &[reading("one")]).expect("a reading");
        assert_eq!(bench.book.choices(), [], "it is no longer early");
    }
}

#[test]
fn an_unconfirmed_release_is_held_and_calls_no_early_round() {
    let mut bench = Bench::new(&["one"]);
    bench.want("kept", true, None);
    bench.assigned(&[reading("one")], "r1");
    bench.later(10);
    let going = Reading {
        slots: 1,
        letting_go: vec!["r1".into()],
        ..reading("one")
    };
    bench.want("second", true, None);
    assert_eq!(bench.round(&[going]), []);
    assert_eq!(
        bench.closed("one"),
        [Closed::NoSlot],
        "it still holds its slot"
    );
    bench.later(1);
    let now = bench.book.now;
    bench
        .report(None, &[ended("one", "r1", now, Ending::Lost)])
        .expect("the end");
    let over = &bench.book.gates[&account("one")].over;
    assert!(over.len() == 1 && !over[0].early);
}

#[test]
fn a_report_binds_the_round_the_carrier_and_its_order() {
    let mut bench = Bench::new(&["one"]);
    bench.round(&[reading("one")]);
    let again = bench.book.round.taken;
    assert_eq!(
        bench.report(Some(again), &[]).unwrap_err().word,
        NO_SUCH_ROUND
    );
    bench.seq = 0;
    assert_eq!(bench.report(None, &[]).unwrap_err().word, OLD_SAMPLE);
    bench.seq = 10;
    assert_eq!(
        bench.report(None, &[reading("two")]).unwrap_err().word,
        NOT_PERMITTED
    );

    bench.want("kept", true, None);
    let choice = bench.round(&[reading("one")]).remove(0);
    let boot = Generation {
        membership: 1,
        boot: 8,
    };
    bench.book.carrier = Some((id("carrier"), boot));
    assert!(
        bench.closed("one").contains(&Closed::NoReading),
        "read before the machine's new boot"
    );
    assert!(bench.start(&choice).is_err());
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Later(u64),
    Round { cash: bool, balance: u64 },
    Report,
    Start(usize),
    Word(u8),
    End(bool),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        (0u64..12).prop_map(Step::Later),
        (prop::bool::weighted(0.1), 0u64..900)
            .prop_map(|(cash, balance)| Step::Round { cash, balance }),
        Just(Step::Report),
        (0usize..4).prop_map(Step::Start),
        (0u8..5).prop_map(Step::Word),
        any::<bool>().prop_map(Step::End),
    ]
}

/// What the pool holds of one account, summed by hand.
fn promised(book: &Book, at: &Account) -> u64 {
    let gate = &book.gates[at];
    let live = gate
        .live
        .iter()
        .map(|id| book.held[id].intent.choice.amount);
    let pending = gate.pending.iter().map(|intent| intent.choice.amount);
    live.chain(pending).sum()
}

proptest! {
    /// Whatever is asked, answered, ended and read in whatever order: an account has one open intent at most and one
    /// ask in ten minutes, a round asks once, no ask passes a chance of cash, and the units and slots of an account
    /// are never promised twice. Less than ten minutes after a runtime of a want ended, the want is asked for only if
    /// it was lost, only where it was lost, and ten minutes after any other early round.
    #[test]
    fn law_no_interleaving_passes_the_gate(steps in prop::collection::vec(step(), 1..80)) {
        let names = ["one", "two"];
        let mut bench = Bench::new(&names);
        for n in 0..3 {
            bench.want(&format!("kept {n}"), true, None);
            bench.want(&format!("direct {n}"), false, None);
        }
        let mut shown = names.map(reading);
        let mut offered: Vec<Choice> = Vec::new();
        let mut asked: BTreeMap<Account, u64> = BTreeMap::new();
        let mut early: Option<u64> = None;
        let mut over: BTreeMap<Id, (u64, bool, Account)> = BTreeMap::new();
        let mut watched = None;
        for step in steps {
            let now = bench.book.now.0;
            match step {
                Step::Later(minutes) => bench.later(minutes),
                Step::Round { cash, balance } => {
                    for one in &mut shown {
                        one.cash = if cash { Cash::Unknown } else { Cash::Impossible };
                        one.balance = balance;
                    }
                    offered.extend(bench.round(&shown));
                }
                Step::Report => {
                    bench.report(None, &shown).expect("a report");
                    offered.extend(bench.book.choices());
                }
                // Any choice that was ever offered, however old: only one that still stands may pass.
                Step::Start(back) => {
                    let Some(choice) = offered.iter().rev().nth(back).cloned() else { continue };
                    let before = bench.book.clone();
                    if bench.start(&choice).is_err() {
                        prop_assert_eq!(&bench.book.gates, &before.gates);
                        continue;
                    }
                    let at = &choice.account;
                    let last = before.newest(at).expect("a reading");
                    prop_assert!(before.gates[at].pending.is_none());
                    let rested = |then: u64| now - then >= 10 * MINUTE;
                    prop_assert!(asked.insert(at.clone(), now).is_none_or(rested));
                    prop_assert_eq!(last.reading.cash, Cash::Impossible);
                    prop_assert!(now - last.reading.at.0 <= 2 * MINUTE);
                    prop_assert!(promised(&bench.book, at) <= last.reading.balance);
                    let taken = bench.book.occupied(&bench.book.gates[at]);
                    prop_assert!(taken <= last.reading.slots as usize);
                    let ended = over.get(&choice.want).filter(|(then, ..)| !rested(*then));
                    match choice.cause {
                        Cause::Early => {
                            prop_assert!(early.replace(now).is_none_or(rested));
                            let here = matches!(ended, Some((_, true, lost)) if lost == at);
                            prop_assert!(here, "an early round is for a loss, where it was lost");
                        }
                        Cause::Watch => {
                            prop_assert_eq!(ended, None);
                            let round = before.round.open;
                            prop_assert!(round.is_some());
                            prop_assert_ne!(watched.replace(round), Some(round));
                        }
                        Cause::Direct => {}
                    }
                }
                Step::Word(word) => {
                    let open = bench.book.gates.values().find_map(|gate| gate.pending.clone());
                    let Some(intent) = open else { continue };
                    let answered = match word {
                        0 => Answered::NotTaken,
                        1 => Answered::Refused { status: 503, why: "no".into() },
                        2 => Answered::Refused { status: TOO_MANY_HELD, why: "full".into() },
                        _ => Answered::Assigned { runtime: format!("r{}", intent.choice.number) },
                    };
                    bench.told(intent.id, answered).expect("the word");
                    prop_assert!(bench.told(intent.id, Answered::NotTaken).is_err());
                }
                Step::End(lost) => {
                    let why = if lost { Ending::Lost } else { Ending::Released };
                    for one in &shown {
                        let gate = &bench.book.gates[&one.account];
                        let end = |id: &Id| Ended {
                            key: bench.book.held[id].runtime.clone(),
                            at: Moment(now),
                            why,
                        };
                        for id in &gate.live {
                            let want = bench.book.held[id].intent.choice.want;
                            over.insert(want, (now, lost, one.account.clone()));
                        }
                        let gone = Reading {
                            ended: gate.live.iter().map(end).collect(),
                            ..one.clone()
                        };
                        bench.report(None, &[gone]).expect("the ends");
                    }
                }
            }
        }
    }
}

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

    fn claim(&mut self, choice: &Choice) -> Result<Id, Refusal> {
        self.asked += 1;
        let claim = id(&format!("intent {}", self.asked));
        let (intent, _) = self
            .book
            .claim(claim, id("carrier"), id("line"), choice.clone())?;
        assert_eq!((intent.id, &intent.choice), (claim, choice));
        Ok(claim)
    }

    fn start(&mut self, choice: &Choice) -> Result<Id, Refusal> {
        let intent = self.claim(choice)?;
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

    fn answer(&mut self, answered: Answered) {
        let first = self.round(&[reading("one")]).remove(0);
        let intent = self.start(&first).expect("the ask");
        self.told(intent, answered).expect("the word");
    }

    fn end(&mut self, key: &str, why: Ending) {
        let ended = vec![Ended {
            key: key.into(),
            at: self.book.now,
            why,
        }];
        let sample = Reading {
            ended,
            ..reading("one")
        };
        self.report(None, &[sample]).expect("the end");
    }

    fn closed(&self, name: &str) -> Vec<Closed> {
        self.book.closed(&account(name))
    }
}

fn assigned(runtime: &str) -> Answered {
    Answered::Assigned {
        runtime: runtime.into(),
    }
}

#[test]
fn a_grant_never_lends_to_the_next() {
    let mut bench = Bench::new(&["one"]);
    bench.want("kept", true, None);
    let grant = |from, until, balance| Reading {
        period: Period { from, until },
        balance,
        ..reading("one")
    };
    let split = Moment(NOON + MINUTE);
    let last = grant(Moment(0), split, 1_000_000);
    assert_eq!(bench.round(&[last]), [], "a minute left cannot buy an hour");
    bench.later(1);
    assert!(bench.closed("one").contains(&Closed::NoReading));

    let next = |balance| grant(split, today().until, balance);
    assert_eq!(bench.round(&[next(59)]), []);
    assert_eq!(bench.round(&[next(60)])[0].kind, SMALL);
    assert_eq!(
        bench.book.seen[&account("one")].len(),
        2,
        "one row a period"
    );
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
    let claim = bench.claim(&choice).expect("the gate");
    assert_eq!(bench.claim(&choice).unwrap_err().word, NOT_OPEN);
    bench.told(claim, Answered::NotSent).expect("the word");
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
fn full_is_no_refusal() {
    let full = || Answered::Refused {
        status: TOO_MANY_HELD,
        why: "no".into(),
    };
    let mut bench = Bench::new(&["one"]);
    bench.want("first", true, None);
    bench.want("second", true, None);
    bench.answer(assigned("r1"));
    bench.later(10);
    bench.answer(full());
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
    empty.answer(full());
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
        bench.answer(assigned("r1"));
        bench.book.wants[0].want.ask.kinds = vec![BIG, SMALL];
        bench.later(5);
        bench.end("r1", why);
        assert_eq!(bench.book.choices(), [], "the account's own gate holds");
        bench.later(5);
        let early = bench.round(&[reading("one"), reading("two")]);
        if !matches!(why, Lost | Reclaimed) {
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
        bench.told(intent, assigned("r2")).expect("the word");
        bench.later(1);
        bench.end("r2", why);
        for (minutes, expected) in [(8, None), (1, Some(Cause::Early)), (1, None)] {
            bench.later(minutes);
            bench.report(None, &[reading("one")]).expect("a reading");
            let choices = bench.book.choices();
            assert_eq!(choices.first().map(|first| first.cause), expected);
        }
    }
}

#[test]
fn an_unconfirmed_release_is_held_and_calls_no_early_round() {
    let mut bench = Bench::new(&["one"]);
    bench.want("kept", true, None);
    bench.answer(assigned("r1"));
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
    bench.end("r1", Ending::Lost);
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

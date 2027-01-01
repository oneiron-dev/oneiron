//! The GPU pool through the base host: the Schedule calls the rounds, the enrolled machine carries them, the issuer
//! holds the units, and the provider is a recording that reaches nothing.

#[path = "../support/pool.rs"]
mod fixture;
use core_gate::meter::Stage;
use core_gate::tick::TickBudget;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_vault::log::log_place;
use fixture::{BIG, DAWN, FIRST_BOOT, MINUTE, SMALL, account, day};
use host_node::outside::pool::{Answer, Exchange, Recording};
use pack_gpu_jobs::fleet::admission::Generation;
use pack_gpu_jobs::fleet::pool::{self, *};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use std::sync::Arc;

fn id(text: &str) -> Id {
    Id::of(Purpose::new("test.fleet_pool"), &[text.as_bytes()])
}

fn grant(name: &str) -> Reading {
    fixture::grant(name, 1_000, 900)
}

fn ended(at: u64, why: Ending) -> Vec<Ended> {
    let (key, at) = ("r1".into(), Moment(at));
    vec![Ended { key, at, why }]
}

struct Home {
    vault: Vault,
    provider: Arc<Recording>,
    place: Place,
    line: Id,
    booker: LetIn,
}

impl Home {
    fn new(accounts: &[&str], signed: Option<u64>) -> Home {
        let budget = pack_budget_presets::declaration();
        let jobs = pack_gpu_jobs::declaration();
        let build = Build::default()
            .with_pack(budget.clone(), pack_budget_presets::BudgetBody::new())
            .with_pack(jobs.clone(), pack_gpu_jobs::body());
        let mut vault = Vault::open(build);
        vault.machine.at(DAWN - 30 * MINUTE);
        vault.install(&budget);
        vault.install(&jobs);
        vault.never_ask_for_reversible_work();
        let place = Place::whole_world(id("world"));
        let line = fixture::configure(&mut vault, place, accounts, &[]);
        let mut home = Home {
            booker: vault.let_in("booker", None),
            vault,
            provider: Arc::default(),
            place,
            line,
        };
        let order = accounts.iter().map(|name| account(name).text());
        let order = Value::List(order.map(Value::Text).collect());
        home.vault.put_setting(pool::REFILL_ORDER, order);
        let booker = Holder::person(home.booker.person);
        let powers = [powers::READ, READ, ASK, DROP];
        home.vault.give(booker, None, &powers, Reach::Vault);
        fixture::enrol(&mut home.vault, FIRST_BOOT);
        home.open(Some(FIRST_BOOT));
        home.vault.machine.at(DAWN);
        if let Some(today) = signed {
            fixture::sign(&mut home.vault, place, None, Some(today));
        }
        home
    }

    fn open(&mut self, carries: Option<Generation>) {
        let provider = self.provider.clone();
        let build = self.vault.build.clone();
        self.vault.build = build.opening_with(move |opening| {
            if let Some(generation) = carries {
                host_node::pool::install(opening, generation, provider.clone());
            }
        });
        self.vault.reopen();
    }

    fn ticks(&mut self, n: usize, ms: u64) {
        for _ in 0..n {
            self.vault.machine.later(ms);
            self.vault.host().tick(TickBudget::default());
        }
    }

    fn pass(&mut self, minutes: usize) {
        self.ticks(minutes, MINUTE);
    }

    fn want(&mut self, kept: bool, kinds: &[Name], at: Option<&str>) {
        let ask = Ask {
            kinds: kinds.to_vec(),
            run_ms: 60 * MINUTE,
            until: day(1).until,
            kept,
            account: at.map(account),
        };
        let asked = self.vault.call_as(&self.booker.key, ASK, &ask, self.place);
        done(asked, &ASK);
    }

    fn seen(&mut self) -> Pool {
        self.vault
            .owner(READ, &PoolAsk { history: 10 }, log_place())
    }

    fn account(&mut self, name: &str) -> AccountSeen {
        self.seen()
            .accounts
            .into_iter()
            .find(|seen| seen.account == account(name))
            .expect("the account is shown")
    }

    fn metered(&mut self, n: usize) -> (Stage, u64, u64) {
        fixture::metered(&mut self.vault, self.provider.asks()[n].key)
    }

    fn assign(&mut self) {
        self.provider.answer(assigned("r1"));
    }

    fn refuse(&mut self, status: u16) {
        let (why, at) = ("no".into(), Moment(0));
        self.provider.answer(Answer::Refused { status, why, at });
    }
}

fn assigned(runtime: &str) -> Answer {
    let (runtime, at) = (runtime.into(), Moment(0));
    Answer::Assigned { runtime, at }
}

const FREE: Option<u64> = Some(100_000);

#[test]
fn pool_snapshot_with_age() {
    let mut home = Home::new(&["one"], FREE);
    let booker = Some(home.booker.person.0);
    let by = |booker, held, used| [Booked { booker, held, used }];
    home.provider.show(grant("one"));
    home.pass(1);
    home.vault.machine.later(MINUTE);
    let one = home.account("one");
    let read = &one.grants[0];
    assert!(one.permitted && one.closed.is_empty() && !read.stale);
    assert!(read.age_ms >= MINUTE);
    assert_eq!(
        (read.granted, read.balance, one.slots),
        (1_000, 900, Some(2))
    );

    home.assign();
    home.want(false, &[BIG], None);
    home.ticks(1, 1_000);
    let since = home.vault.now();
    assert_eq!(home.metered(0), (Stage::Accepted, 180, 0));
    let one = home.account("one");
    assert_eq!(one.grants[0].bookers, by(booker, 180, 0));
    let runtime = &one.runtimes[0];
    assert_eq!((runtime.key.as_str(), runtime.booker), ("r1", booker));
    assert_eq!((runtime.seen_at, one.slots_used), (None, 1));

    // The provider shows it, and ends it after 20 minutes: 60 units of the 180 were used.
    let runtime = Runtime {
        key: "r1".into(),
        kind: BIG,
        since: Moment(since),
    };
    home.provider.show(Reading {
        runtimes: vec![runtime],
        ..grant("one")
    });
    home.pass(20);
    let one = home.account("one");
    assert!(one.runtimes[0].seen_at.is_some() && one.slots_used == 1);
    let ended = ended(since + 20 * MINUTE, Ending::Released);
    home.provider.show(Reading {
        ended,
        ..grant("one")
    });
    home.pass(1);
    assert_eq!(home.metered(0), (Stage::Settled, 180, 60));
    let one = home.account("one");
    assert_eq!(one.grants[0].bookers, by(booker, 0, 60));
    assert_eq!((one.runtimes.len(), one.slots_used), (0, 0));

    home.refuse(503);
    home.want(false, &[SMALL], None);
    home.ticks(1, 1_000);
    assert_eq!(home.metered(1), (Stage::Settled, 60, 0));
    let kinds = home.account("one").kinds.into_iter();
    let kinds = kinds.map(|kind| (kind.kind, kind.assigned, kind.refused));
    assert_eq!(kinds.collect::<Vec<_>>(), [(BIG, 1, 0), (SMALL, 0, 1)]);

    // A reading that nobody renews grows old, and starts nothing.
    home.open(None);
    home.vault.machine.later(3 * MINUTE);
    let one = home.account("one");
    assert!(one.grants[0].stale && one.closed.contains(&Closed::NoReading));

    home.open(Some(FIRST_BOOT));
    home.vault.machine.at(day(1).from.0 + MINUTE);
    home.provider.show(Reading {
        period: day(1),
        ..grant("one")
    });
    home.pass(1);
    let grants = home.account("one").grants;
    assert_eq!((grants[0].period, grants[0].bookers.len()), (day(1), 0));
    assert_eq!((grants[1].period, grants[1].stale), (day(0), true));

    let (ask, elsewhere) = (PoolAsk { history: 10 }, id("another world"));
    let elsewhere = Place::whole_world(elsewhere);
    let key = Some(home.booker.key);
    let told: Pool = home.vault.done_by(key, READ, &ask, elsewhere);
    let one = &told.accounts[0];
    assert_eq!(one.grants[1].bookers, by(None, 0, 60));
    let named = |kind: &KindSeen| kind.assignments.len() + kind.refusals.len();
    assert_eq!(one.kinds.iter().map(named).sum::<usize>(), 0);
}

#[test]
fn watch_respects_account_gate() {
    let mut home = Home::new(&["one"], None);
    home.provider.show(grant("one"));
    home.want(true, &[BIG, SMALL], None);
    home.pass(2);
    assert_eq!(home.provider.asks(), []);
    fixture::sign(&mut home.vault, home.place, None, FREE);
    home.refuse(503);
    home.pass(2);
    let asks = home.provider.asks();
    assert_eq!(asks.len(), 1);
    assert_eq!((&asks[0].kind, &asks[0].account), (&BIG, &account("one")));
    home.want(false, &[SMALL], Some("one"));
    for (minutes, asks) in [(7, 1), (4, 2), (11, 3), (12, 3)] {
        home.refuse(503);
        home.pass(minutes);
        assert_eq!(home.provider.asks().len(), asks);
    }
    assert!(home.account("one").closed.contains(&Closed::Stopped));
    assert!((0..3).all(|n| home.metered(n).0 == Stage::Settled));
}

#[test]
fn an_unknown_outcome_is_looked_up_by_its_key_and_never_asked_again() {
    let mut home = Home::new(&["one"], FREE);
    home.provider.show(grant("one"));
    home.want(true, &[BIG], None);
    home.pass(2);
    home.want(false, &[BIG], None);
    home.open(Some(FIRST_BOOT));
    home.pass(12);
    let (account, key) = (account("one"), home.provider.asks()[0].key);
    assert_eq!(home.provider.asks().len(), 1);
    let looked_up = Exchange::LookedUp { account, key };
    assert!(home.provider.exchanges().contains(&looked_up));
    assert_eq!(home.account("one").closed, [Closed::Unconfirmed]);

    home.provider.answer(assigned("r2"));
    home.provider.find(key, assigned("r1"));
    home.pass(2);
    let one = home.account("one");
    let runtimes = one.runtimes.iter().map(|runtime| runtime.key.as_str());
    assert!(one.pending.is_none() && runtimes.eq(["r1", "r2"]));
    assert_eq!(one.grants[0].bookers[0].held, 360);
    assert_ne!(home.provider.asks()[1].key, key);
}

#[test]
fn nothing_is_asked_where_cash_the_allowlist_or_the_generation_stands_against_it() {
    let mut home = Home::new(&["one"], FREE);
    home.provider.show(Reading {
        cash: Cash::Unknown,
        ..grant("one")
    });
    home.want(true, &[BIG], None);
    home.pass(3);
    assert_eq!(home.account("one").closed, [Closed::CashPossible]);
    let second_boot = Generation {
        membership: 1,
        boot: 2,
    };
    fixture::enrol(&mut home.vault, second_boot);
    home.provider.show(grant("one"));
    home.pass(3);
    assert!(home.account("one").closed.contains(&Closed::NoReading));
    fixture::allow(&mut home.vault, home.line, &[]);
    home.open(Some(second_boot));
    home.pass(3);
    assert_eq!(
        (home.provider.asks(), home.seen().accounts),
        (vec![], vec![])
    );
    fixture::allow(&mut home.vault, home.line, &["one"]);
    home.pass(2);
    assert_eq!(home.provider.asks().len(), 1);
}

#[test]
fn a_signed_window_and_a_full_account_hold_the_watch() {
    let mut home = Home::new(&["one", "two"], None);
    fixture::sign(&mut home.vault, home.place, Some("one"), Some(200));
    for name in ["one", "two"] {
        home.provider.show(grant(name));
        home.want(true, &[BIG], None);
    }
    home.assign();
    home.pass(12);
    let asked = home.provider.asks();
    assert_eq!((asked.len(), &asked[0].account), (1, &account("one")));

    let mut full = Home::new(&["one"], FREE);
    full.provider.show(grant("one"));
    for _ in 0..2 {
        full.want(true, &[BIG], None);
    }
    full.assign();
    full.refuse(pool::TOO_MANY_HELD);
    full.pass(24);
    let one = full.account("one");
    assert_eq!((full.provider.asks().len(), one.refused_rounds), (2, 0));
    assert!(matches!(one.closed[..], [Closed::Full { .. }]));
}

#[test]
fn a_lost_runtime_is_asked_for_early_and_a_released_one_waits() {
    for (why, at_once, account_then) in
        [(Ending::Reclaimed, 2, "one"), (Ending::Released, 1, "two")]
    {
        let mut home = Home::new(&["two", "one"], FREE);
        home.provider.show(grant("one"));
        home.want(true, &[SMALL, BIG], None);
        home.assign();
        home.pass(12);
        assert_eq!(home.provider.asks().len(), 1);
        let ended = ended(home.vault.now(), why);
        home.provider.show(grant("two"));
        home.provider.show(Reading {
            ended,
            ..grant("one")
        });
        home.pass(1);
        assert_eq!(home.provider.asks().len(), at_once);
        home.pass(10 * (2 - at_once));
        let again = home.provider.asks().remove(1);
        assert_eq!((again.account, again.kind), (account(account_then), SMALL));
    }
}

#[test]
fn a_runtime_that_outlived_its_hold_is_charged_the_hold_and_closes_the_account() {
    let mut home = Home::new(&["one"], FREE);
    home.provider.show(grant("one"));
    home.assign();
    home.want(false, &[BIG], None);
    home.pass(1);
    let ended = ended(home.vault.now() + 70 * MINUTE, Ending::RanOut);
    home.ticks(7, 10 * MINUTE);
    home.provider.show(Reading {
        ended,
        ..grant("one")
    });
    home.pass(1);
    assert_eq!(home.metered(0), (Stage::Settled, 180, 180));
    home.want(false, &[BIG], None);
    home.pass(12);
    assert_eq!(home.provider.asks().len(), 1);
}

#[test]
fn only_the_carrier_moves_the_gate_and_a_claim_a_crash_left_was_never_sent() {
    let mut home = Home::new(&["one"], FREE);
    home.open(None);
    home.want(true, &[BIG], None);
    home.pass(3);
    let at = Moment(home.vault.now());
    let report = pool::Report {
        stamp: fixture::stamp(&mut home.vault, FIRST_BOOT, 100),
        round: home.seen().due.map(|due| due.round),
        readings: vec![Reading { at, ..grant("one") }],
    };
    let by_the_owner = home.vault.owner_answer(pool::REPORT, &report, log_place());
    let mut old = report.clone();
    old.stamp.boot = 0;
    let by_an_old_boot = home.vault.as_the_machine(pool::REPORT, &old, log_place());
    for answer in [by_the_owner, by_an_old_boot] {
        assert_eq!(refused(answer).word, pool::NOT_THE_CARRIER);
    }
    let told = home
        .vault
        .as_the_machine(pool::REPORT, &report, log_place());
    let choice = decode::<Vec<Choice>>(&done(told, &pool::REPORT).0).remove(0);

    let (generation, line, amount) = (FIRST_BOOT, home.line, choice.amount);
    let mut claim = |line, amount| {
        let choice = Choice {
            amount,
            ..choice.clone()
        };
        let claim = Claim {
            generation,
            line,
            choice,
        };
        home.vault.as_the_machine(CLAIM, &claim, log_place())
    };
    for wrong in [claim(line, 1), claim(id("another line"), amount)] {
        assert_eq!(refused(wrong).word, pool::NOT_OPEN);
    }
    let left: Intent = decode(&done(claim(line, amount), &CLAIM).0);
    assert_eq!(refused(claim(line, amount)).word, pool::NOT_OPEN);

    home.provider.show(grant("one"));
    home.open(Some(FIRST_BOOT));
    home.pass(2);
    let one = home.account("one");
    assert_eq!((one.pending, home.provider.asks()), (None, vec![]));
    assert_eq!(one.kinds[0].refusals[0].no, No::NotSent);
    home.pass(10);
    let intent = home.provider.asks()[0].key;
    assert_ne!(intent, left.id);
    let (at, answered) = (Moment(home.vault.now()), Answered::NotSent);
    let unsent = Told {
        generation,
        intent,
        at,
        answered,
    };
    let answer = home.vault.as_the_machine(TOLD, &unsent, log_place());
    assert_eq!(refused(answer).word, pool::NO_SUCH_INTENT);
}

//! The GPU pool through the base host: the Schedule calls the rounds, the enrolled machine carries them, the issuer
//! holds the units, and the provider is a recording that reaches nothing.

use core_gate::core_body::part_b::grant::GIVE;
use core_gate::meter::Stage;
use core_gate::tick::TickBudget;
use core_gate::types::Times;
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_line::{Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_vault::log::log_place;
use host_node::outside::pool::{Answer, Ask as Asked, Exchange, Recording};
use pack_budget_presets::policy;
use pack_gpu_jobs::fleet::REPORT;
use pack_gpu_jobs::fleet::admission::Generation;
use pack_gpu_jobs::fleet::pool::{self, *};
use pack_gpu_jobs::fleet::snapshot::{Load, Sample, Stamp};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use std::collections::BTreeMap;
use std::sync::Arc;

const MINUTE: u64 = 60_000;
const DAWN: u64 = 1_000_000 * MINUTE;
const BIG: Name = Name::new("big");
const SMALL: Name = Name::new("small");
const FIRST_BOOT: Generation = Generation {
    membership: 1,
    boot: 1,
};

fn id(text: &str) -> Id {
    Id::of(Purpose::new("test.fleet_pool"), &[text.as_bytes()])
}

fn account(name: &str) -> Account {
    let (provider, name) = ("prov".into(), name.into());
    Account { provider, name }
}

fn day(n: u64) -> Period {
    let from = DAWN - 60 * MINUTE + n * 1_440 * MINUTE;
    let until = Moment(from + 1_440 * MINUTE);
    let from = Moment(from);
    Period { from, until }
}

/// The first day's grant: 900 of 1,000 units are left, two slots are free and no money can be charged.
fn grant(name: &str) -> Reading {
    Reading {
        account: account(name),
        at: Moment(0),
        period: day(0),
        unit: Name::new("unit"),
        granted: 1_000,
        balance: 900,
        slots: 2,
        cash: Cash::Impossible,
        runtimes: Vec::new(),
        letting_go: Vec::new(),
        ended: Vec::new(),
    }
}

fn ended(at: u64, why: Ending) -> Vec<Ended> {
    let (key, at) = ("r1".into(), Moment(at));
    vec![Ended { key, at, why }]
}

/// A vault whose machine is enrolled and carries the pool of its accounts: the Owner's line may pay at each, and
/// `booker` may book in `place`.
struct Home {
    vault: Vault,
    provider: Arc<Recording>,
    place: Place,
    owner: Id,
    line: Id,
    booker: LetIn,
}

impl Home {
    /// `signed`: what the pool may spend on the first day; `None` signs nothing.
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
        let (class, name) = (UnitClass::Credit, Name::new("unit"));
        let owner = vault.owner_person();
        let line = vault.open_line_with_cap(owner, Unit { class, name }, place, 1_000_000);
        let mut home = Home {
            booker: vault.let_in("booker", None),
            vault,
            provider: Arc::default(),
            place,
            owner: owner.0,
            line: line.0,
        };
        home.allow(accounts);
        let order = accounts.iter().map(|name| account(name).text());
        let order = Value::List(order.map(Value::Text).collect());
        home.vault.put_setting(pool::REFILL_ORDER, order);
        let rates = [("prov/big", 3), ("prov/small", 1)];
        let rates = rates.map(|(kind, units)| (kind.to_owned(), Value::Int(units)));
        let rates = Value::Map(BTreeMap::from(rates));
        home.vault.put_setting(pool::RATES, rates);
        let me = home.vault.this_machine();
        let powers = [REPORT, READ, ASK, pool::REPORT, CLAIM, TOLD, SETTLED];
        let maxima = BTreeMap::from([(home.line, 1_000_000)]);
        let give = Give::new(me, None, powers.into(), Reach::Vault, GrantKind::Ordinary);
        let give = Give {
            line_maxima: maxima,
            ..give
        };
        let given = home.vault.owner_answer(GIVE, &give, log_place());
        home.vault.done_or_confirmed(given, &GIVE);
        let booker = Holder::person(home.booker.person);
        let powers = [powers::READ, READ, ASK, DROP];
        home.vault.give(booker, None, &powers, Reach::Vault);
        let carrier = Value::Text(me.id.to_hex());
        home.vault.put_setting(pool::CARRIER, carrier);
        home.enrol(FIRST_BOOT);
        home.open(Some(FIRST_BOOT));
        home.vault.machine.at(DAWN);
        if let Some(today) = signed {
            home.sign(None, today);
        }
        home
    }

    /// The accounts the Owner's line may pay at.
    fn allow(&mut self, accounts: &[&str]) {
        let line = Value::List(vec![Value::Text(self.line.to_hex())]);
        let entry = |name: &&str| (account(name).text(), line.clone());
        let accounts = Value::Map(accounts.iter().map(entry).collect());
        self.vault.put_setting(pool::ACCOUNTS, accounts);
    }

    /// Opens the vault again; with a generation, as the machine that carries the pool under it.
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

    /// Lets `n` times `ms` pass; the Schedule has its turn in each.
    fn ticks(&mut self, n: usize, ms: u64) {
        for _ in 0..n {
            self.vault.machine.later(ms);
            self.vault.host().tick(TickBudget::default());
        }
    }

    fn pass(&mut self, minutes: usize) {
        self.ticks(minutes, MINUTE);
    }

    fn stamp(&mut self, Generation { membership, boot }: Generation, seq: u64) -> Stamp {
        Stamp {
            machine: self.vault.this_machine().id,
            membership,
            boot,
            seq,
            at: Moment(self.vault.now()),
        }
    }

    /// The machine reports a sample of itself and the pack's observation job publishes it.
    fn enrol(&mut self, generation: Generation) {
        let sample = Sample {
            stamp: self.stamp(generation, 1),
            load: Load {
                threads: None,
                ram: None,
                unheld_mib: None,
                load_milli: None,
                pressure: None,
                cards: Vec::new(),
                running: Vec::new(),
                strengths: Vec::new(),
            },
            probes: Vec::new(),
        };
        let told = self.vault.as_the_machine(REPORT, &sample, log_place());
        done(told, &REPORT);
        self.ticks(3, 31_000);
    }

    /// The Owner signs until the end of the second day: 100,000 units at the account (at every one), `today` on the first day.
    fn sign(&mut self, at: Option<&str>, today: u64) {
        let line = policy::LineKey {
            provider: "prov".into(),
            payer: self.owner,
            class: policy::Class::Credit,
            unit: Name::new("unit"),
        };
        let scope = policy::Scope {
            line,
            place: self.place,
            account: at.map(str::to_owned),
            person: None,
            tree: None,
            project: None,
            purpose: None,
        };
        let first_day = policy::Window {
            label: "the first day".into(),
            from: day(0).from,
            until: day(0).until,
            cap: today,
        };
        let limit = policy::Limit {
            scope,
            aliases: Vec::new(),
            owner: self.owner,
            kind: policy::Kind::Authority,
            from: Moment(0),
            until: day(1).until,
            zone: "UTC".into(),
            windows: vec![first_day],
            cap: 100_000,
            max_price: None,
            slots: None,
            permission: id("permission"),
        };
        let change = policy::Change {
            source: "pool".into(),
            place: self.place,
            revision: 1,
            replaces: None,
            words: "The pool may spend the grant".into(),
            spoken_at: Moment(self.vault.now()),
            limits: vec![limit],
        };
        let verb = pack_budget_presets::verbs::LIMITS_CHANGE;
        let signed = self.vault.owner_answer(verb.clone(), &change, self.place);
        self.vault.done_or_confirmed(signed, &verb);
    }

    /// The booker wants an hour of a runtime.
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
        let seen = self.seen().accounts.into_iter();
        let mut named = seen.filter(|seen| seen.account == account(name));
        named.next().expect("the account is shown")
    }

    /// The asks that reached the provider.
    fn asked(&self) -> Vec<Asked> {
        self.provider.asks()
    }

    /// What the issuer holds or charged under the `n`th ask's key.
    fn metered(&mut self, n: usize) -> (Stage, u64, u64) {
        let (key, now) = (self.asked()[n].key, Moment(self.vault.now()));
        let times = Times {
            recording: now,
            authority: now,
        };
        let reading = self.vault.host().gate().read_metered(key, times);
        let reading = reading.unwrap().expect("a hold");
        (reading.stage, reading.hold.amount, reading.hold.charged)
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

/// The pool is shown with the age of what was read; an ask is held for whoever booked it, charged for what it used and
/// nothing when refused; a new grant starts anew, and one with no place of the booking is told no name.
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
    let (key, kind, since_at) = ("r1".into(), BIG, Moment(since));
    let runtimes = vec![Runtime {
        key,
        kind,
        since: since_at,
    }];
    home.provider.show(Reading {
        runtimes,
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

/// Nothing is asked before the Owner signed; then one ask in ten minutes goes to an account, whoever wants it, and the
/// third refusal in a row stops the watch there.
#[test]
fn watch_respects_account_gate() {
    let mut home = Home::new(&["one"], None);
    home.provider.show(grant("one"));
    home.want(true, &[BIG, SMALL], None);
    home.pass(2);
    assert_eq!(home.asked(), []);
    home.sign(None, 100_000);
    // Minutes, and how many asks were made by then.
    for (minutes, asks) in [(2, 1), (7, 1), (4, 2), (11, 3), (12, 3)] {
        home.refuse(503);
        home.pass(minutes);
        assert_eq!(home.asked().len(), asks);
        if asks == 1 && minutes == 2 {
            assert_eq!(
                (&home.asked()[0].kind, &home.asked()[0].account),
                (&BIG, &account("one"))
            );
            home.want(false, &[SMALL], Some("one"));
        }
    }
    assert!(home.account("one").closed.contains(&Closed::Stopped));
    assert!((0..3).all(|n| home.metered(n).0 == Stage::Settled));
}

/// An ask whose outcome is unknown closes its account over a restart too, until a look-up by its key tells it.
#[test]
fn an_unknown_outcome_is_looked_up_by_its_key_and_never_asked_again() {
    let mut home = Home::new(&["one"], FREE);
    home.provider.show(grant("one"));
    home.want(true, &[BIG], None);
    home.pass(2);
    home.want(false, &[BIG], None);
    home.open(Some(FIRST_BOOT));
    home.pass(12);
    let (account, key) = (account("one"), home.asked()[0].key);
    assert_eq!(home.asked().len(), 1);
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
    assert_ne!(home.asked()[1].key, key);
}

/// Cash that could be charged, another boot of the machine and an account off the list each stop every ask.
#[test]
fn nothing_is_asked_where_cash_the_allowlist_or_the_generation_stands_against_it() {
    let mut home = Home::new(&["one"], FREE);
    let cash = Cash::Unknown;
    home.provider.show(Reading {
        cash,
        ..grant("one")
    });
    home.want(true, &[BIG], None);
    home.pass(3);
    assert_eq!(home.account("one").closed, [Closed::CashPossible]);
    let (membership, boot) = (1, 2);
    let second_boot = Generation { membership, boot };
    home.enrol(second_boot);
    home.provider.show(grant("one"));
    home.pass(3);
    assert!(home.account("one").closed.contains(&Closed::NoReading));
    home.allow(&[]);
    home.open(Some(second_boot));
    home.pass(3);
    assert_eq!((home.asked(), home.seen().accounts), (vec![], vec![]));
    home.allow(&["one"]);
    home.pass(2);
    assert_eq!(home.asked().len(), 1);
}

/// A second ask waits when the signed window of the day has no room for it, or when the account's slots are taken.
#[test]
fn a_signed_window_and_a_full_account_hold_the_watch() {
    let mut home = Home::new(&["one", "two"], None);
    home.sign(Some("one"), 200);
    for name in ["one", "two"] {
        home.provider.show(grant(name));
        home.want(true, &[BIG], None);
    }
    home.assign();
    home.pass(12);
    let asked = home.asked();
    assert_eq!((asked.len(), &asked[0].account), (1, &account("one")));

    let mut full = Home::new(&["one"], FREE);
    full.provider.show(grant("one"));
    full.want(true, &[BIG], None);
    full.want(true, &[BIG], None);
    full.assign();
    full.refuse(pool::TOO_MANY_HELD);
    full.pass(24);
    let one = full.account("one");
    assert_eq!((full.asked().len(), one.refused_rounds), (2, 0));
    assert!(matches!(one.closed[..], [Closed::Full { .. }]));
}

/// A runtime the provider took back is asked for again at once and where it was; one that was let go rests ten minutes
/// and is then asked for in the order of refill.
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
        assert_eq!(home.asked().len(), 1);
        let ended = ended(home.vault.now(), why);
        home.provider.show(grant("two"));
        home.provider.show(Reading {
            ended,
            ..grant("one")
        });
        home.pass(1);
        assert_eq!(home.asked().len(), at_once);
        home.pass(10 * (2 - at_once));
        let again = home.asked().remove(1);
        assert_eq!((again.account, again.kind), (account(account_then), SMALL));
    }
}

/// A runtime that ran longer than its hold is charged the hold, and its account stays closed until that is settled.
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
    assert_eq!(home.asked().len(), 1);
}

/// Only the machine that carries the pool, under its boot of now, may tell of a round and claim what it chose; a claim
/// that was left by a crash was never sent, and one that was started cannot be told as unsent.
#[test]
fn only_the_carrier_moves_the_gate_and_a_claim_a_crash_left_was_never_sent() {
    let mut home = Home::new(&["one"], FREE);
    home.open(None);
    home.want(true, &[BIG], None);
    home.pass(3);
    let at = Moment(home.vault.now());
    let report = pool::Report {
        stamp: home.stamp(FIRST_BOOT, 100),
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
    assert_eq!((one.pending, home.asked()), (None, vec![]));
    assert_eq!(one.kinds[0].refusals[0].no, No::NotSent);
    home.pass(10);
    let intent = home.asked()[0].key;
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

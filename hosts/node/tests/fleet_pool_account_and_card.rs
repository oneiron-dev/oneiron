//! The GPU pool through the base host: the Schedule calls the rounds, the enrolled machine carries them, the issuer
//! holds the units, and the provider is a recording that reaches nothing.

use core_checkin::{Author, Mode, ModeRow, ProofKind, Reply, Subject, Whom, classes, mode_row_id};
use core_gate::core_body::part_a::setting::{self as setting_verbs, SlotValue};
use core_gate::core_body::part_b::checkin::{
    self as checkin_verbs, AnswerArgs, ModeChange, OpenAskSeen,
};
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::core_body::part_b::line as line_verbs;
use core_gate::core_body::part_b::people::{
    self as people_verbs, EnrolKeyArgs, InvitationArgs, InviteArgs, Invited,
};
use core_gate::meter::Stage;
use core_gate::tick::TickBudget;
use core_gate::types::{CallAnswer, CallId, CallReq, Times};
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::{ActInput, CompiledBody, Declaration};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{PersonId, PersonKind, Presented};
use core_secret::{KeyHandle, Keystore};
use core_setting::SettingPlace;
use core_vault::log::log_place;
use host_node::Host;
use host_node::outside::pool::{Answer, Ask as Asked, Exchange, Recording};
use pack_budget_presets::policy;
use pack_gpu_jobs::fleet;
use pack_gpu_jobs::fleet::admission::Generation;
use pack_gpu_jobs::fleet::pool::{
    self, Account, AccountSeen, Booked, Cash, Closed, Ended, Ending, Period, Pool, PoolAsk,
    Reading, Runtime,
};
use pack_gpu_jobs::fleet::snapshot::{Load, Sample, Stamp};
use proofs_host::{Machine, decode, done, refused};
use serde::{Serialize, de::DeserializeOwned};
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

fn enc<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn account(name: &str) -> Account {
    Account {
        provider: "prov".into(),
        name: name.into(),
    }
}

fn day(n: u64) -> Period {
    let from = DAWN - 60 * MINUTE + n * 1_440 * MINUTE;
    Period {
        from: Moment(from),
        until: Moment(from + 1_440 * MINUTE),
    }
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

fn packs() -> Vec<Declaration> {
    vec![
        pack_budget_presets::declaration(),
        pack_gpu_jobs::declaration(),
    ]
}

#[derive(Clone, Copy)]
struct Seat {
    person: PersonId,
    key: KeyHandle,
}

struct Home {
    machine: Machine,
    host: Option<Host>,
    _keys: tempfile::TempDir,
    device: Keystore,
    provider: Arc<Recording>,
    place: Place,
    owner: Id,
    line: LineId,
    booker: Seat,
    calls: u64,
}

impl Home {
    /// A vault whose machine is enrolled and registered to carry the pool of `accounts`: the Owner's line may pay
    /// at each, and a person may book at `place`. No limit is signed yet.
    fn new(accounts: &[&str]) -> Home {
        let machine = Machine::new();
        machine.at(DAWN - 30 * MINUTE);
        let keys = tempfile::tempdir().expect("a folder");
        let mut device = Keystore::open(&keys.path().join("device")).expect("a keystore");
        let nobody = Seat {
            person: PersonId(id("nobody")),
            key: device.generate(),
        };
        let mut home = Home {
            machine,
            host: None,
            _keys: keys,
            device,
            provider: Arc::new(Recording::default()),
            place: Place::whole_world(id("world")),
            owner: id("nobody"),
            line: LineId(id("no line")),
            booker: nobody,
            calls: 0,
        };
        home.open(None);
        home.owner = home.host().gate().first_person().expect("the Owner").0;
        for declaration in packs() {
            let install = Name::new("pack.install");
            home.owner_frame(install, declaration.encode(), log_place());
            home.ticks(2, 100);
        }
        home.never_ask_for_reversible_work();
        home.booker = home.let_in("booker");
        home.line = home.owner(
            line_verbs::OPEN,
            &LineSpec {
                payer: home.owner,
                unit: Unit {
                    class: UnitClass::Credit,
                    name: Name::new("unit"),
                },
                place: home.place,
                issuer: None,
            },
        );
        home.set_at(
            Name::new("line.cap"),
            SettingPlace::Item(home.line.0),
            Value::Int(1_000_000),
        );
        let lines = Value::List(vec![Value::Text(home.line.0.to_hex())]);
        let entry = |name: &&str| (account(name).text(), lines.clone());
        home.set(
            pool::ACCOUNTS,
            Value::Map(accounts.iter().map(entry).collect()),
        );
        let order = accounts
            .iter()
            .map(|name| Value::Text(account(name).text()));
        home.set(pool::REFILL_ORDER, Value::List(order.collect()));
        let rates = [("prov/big", 3), ("prov/small", 1)];
        let rates = rates.map(|(kind, units)| (kind.to_owned(), Value::Int(units)));
        home.set(pool::RATES, Value::Map(BTreeMap::from(rates)));

        let me = home.host().gate().machine();
        home.give(
            Holder::machine(me),
            &[
                fleet::REPORT,
                pool::READ,
                pool::ASK,
                pool::REPORT,
                pool::CLAIM,
                pool::TOLD,
                pool::SETTLED,
            ],
            BTreeMap::from([(home.line.0, 1_000_000)]),
        );
        let booker = Holder::person(home.booker.person);
        home.give(
            booker,
            &[powers::READ, pool::READ, pool::ASK, pool::DROP],
            BTreeMap::new(),
        );
        home.set(pool::CARRIER, Value::Text(me.to_hex()));
        home.enrol(FIRST_BOOT);
        home.open(Some(FIRST_BOOT));
        home.machine.at(DAWN);
        home
    }

    fn host(&mut self) -> &mut Host {
        self.host.as_mut().expect("the host is open")
    }

    /// Opens the vault, again if it was open; with a generation, as the machine that carries the pool under it.
    fn open(&mut self, generation: Option<Generation>) {
        if let Some(host) = self.host.take() {
            host.close();
        }
        let mut opening = self.machine.opening();
        opening.compiled = packs();
        opening.bodies = vec![
            Arc::new(pack_budget_presets::BudgetBody::new()) as Arc<dyn CompiledBody + Send + Sync>,
            Arc::new(pack_gpu_jobs::body()),
        ];
        if let Some(generation) = generation {
            host_node::pool::install(&mut opening, generation, self.provider.clone());
        }
        self.host = Some(Host::open(opening).expect("the vault opens"));
    }

    fn times(&self) -> Times {
        let now = Moment(self.machine.now());
        Times {
            recording: now,
            authority: now,
        }
    }

    fn next_call(&mut self) -> CallId {
        self.calls += 1;
        CallId::of(&[b"test.fleet_pool", &self.calls.to_be_bytes()])
    }

    fn owner_answer(&mut self, verb: Name, args: Vec<u8>, place: Place) -> CallAnswer {
        let call = self.next_call();
        let frame = ActInput {
            args,
            ..ActInput::default()
        };
        self.host()
            .call_with_this_machines_key(call, verb, frame.encode(), place)
            .expect("the Owner's key")
    }

    /// The Owner's call; every ask it opens is approved.
    fn owner_frame(&mut self, verb: Name, args: Vec<u8>, place: Place) -> Option<Vec<u8>> {
        match self.owner_answer(verb.clone(), args, place) {
            CallAnswer::Done { output, .. } => return Some(output),
            CallAnswer::Held { .. } => {}
            CallAnswer::Refused { refusal, .. } => panic!("{verb}: {refusal:?}"),
        }
        let asks: Vec<OpenAskSeen> = self.owner(checkin_verbs::OPEN_ASKS, &());
        for ask in asks {
            let reply = AnswerArgs {
                ask: ask.ask,
                reply: Reply::ApproveOnce,
                proof: ProofKind::ConfirmByHand,
                effect: ask.effect,
            };
            self.owner_frame(checkin_verbs::ANSWER, enc(&reply), log_place());
        }
        self.ticks(4, 100);
        None
    }

    fn owner<T: Serialize, O: DeserializeOwned>(&mut self, verb: Name, args: &T) -> O {
        let output = self.owner_frame(verb, enc(args), log_place());
        decode(&output.expect("nothing to approve"))
    }

    fn seat<T: Serialize>(&mut self, seat: Seat, verb: Name, args: &T, place: Place) -> CallAnswer {
        let call = self.next_call();
        let challenge = self.host().challenge(call);
        let purpose = core_people::proof::PURPOSE_CALLER_PROOF;
        let presented = Presented::Key {
            key: self.device.public(&seat.key).expect("a key"),
            signature: self
                .device
                .sign(&seat.key, purpose, &challenge.message())
                .expect("a signature"),
        };
        self.call(call, verb, enc(args), presented, place)
    }

    /// A call this machine makes with its own key.
    fn as_machine<T: Serialize>(&mut self, verb: Name, args: &T) -> CallAnswer {
        let call = self.next_call();
        let times = self.times();
        let presented = self.host().gate().present_machine_key(call, times);
        self.call(
            call,
            verb,
            enc(args),
            presented.expect("a key"),
            log_place(),
        )
    }

    fn call(
        &mut self,
        call: CallId,
        verb: Name,
        args: Vec<u8>,
        presented: Presented,
        place: Place,
    ) -> CallAnswer {
        let frame = ActInput {
            args,
            ..ActInput::default()
        };
        self.host().call(CallReq {
            call,
            verb,
            input: frame.encode(),
            presented,
            for_whom: None,
            place,
        })
    }

    fn ticks(&mut self, count: usize, ms: u64) {
        for _ in 0..count {
            self.machine.later(ms);
            self.host().tick(TickBudget::default());
        }
    }

    /// Lets `minutes` pass; the Schedule has its turn in each.
    fn pass(&mut self, minutes: usize) {
        self.ticks(minutes, MINUTE);
    }

    fn never_ask_for_reversible_work(&mut self) {
        let about = Subject::Class(classes::REVERSIBLE_WORK);
        let author = Author::PolicyHolder(PersonId(self.owner));
        let row = ModeRow {
            id: mode_row_id(&about, &Reach::Vault, &Whom::Everyone, &author),
            about,
            at: Reach::Vault,
            whom: Whom::Everyone,
            mode: Mode::NeverAsk,
            author,
        };
        let change = enc(&ModeChange::Put(row));
        self.owner_frame(checkin_verbs::WRITE_MODE_ROW, change, log_place());
    }

    fn let_in(&mut self, label: &str) -> Seat {
        let invited: Invited = self.owner(
            people_verbs::INVITE,
            &InviteArgs {
                kind: PersonKind::Human,
                label: label.into(),
                lasts: 86_400_000,
                by_link: false,
                asks_account: false,
            },
        );
        let invitation = invited.invitation;
        let () = self.owner(people_verbs::ACCEPT, &InvitationArgs { invitation });
        let key = self.device.generate();
        let public = self.device.public(&key).expect("a key");
        let vault = self.host().gate().open_report().expect("a report").vault;
        let message = possession_message(vault, invited.person, public, KeyClass::Device);
        let possession = self.device.sign(&key, PURPOSE_KEY_POSSESSION, &message);
        let enrol = EnrolKeyArgs {
            person: invited.person,
            key: public,
            class: KeyClass::Device,
            possession: Some(possession.expect("a signature")),
        };
        self.owner_frame(people_verbs::ENROL_KEY, enc(&enrol), log_place());
        Seat {
            person: invited.person,
            key,
        }
    }

    fn give(&mut self, holder: Holder, powers: &[Name], line_maxima: BTreeMap<Id, u64>) {
        let powers = powers.iter().cloned().collect();
        let give = Give::new(holder, None, powers, Reach::Vault, GrantKind::Ordinary)
            .with_line_maxima(line_maxima);
        self.owner_frame(GIVE, enc(&give), log_place());
    }

    fn set_at(&mut self, key: Name, place: SettingPlace, value: Value) {
        let slot = SlotValue { key, place, value };
        self.owner_frame(setting_verbs::SET, enc(&slot), log_place());
    }

    fn set(&mut self, key: Name, value: Value) {
        self.set_at(key, SettingPlace::Vault, value);
    }

    /// The machine reports a sample of itself and the pack's observation job publishes it.
    fn enrol(&mut self, generation: Generation) {
        let machine = self.host().gate().machine();
        let sample = Sample {
            stamp: Stamp {
                machine,
                membership: generation.membership,
                boot: generation.boot,
                seq: 1,
                at: Moment(self.machine.now()),
            },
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
        let answer = self.as_machine(fleet::REPORT, &sample);
        assert!(matches!(answer, CallAnswer::Done { .. }), "{answer:?}");
        self.ticks(3, 31_000);
    }

    /// The Owner signs until the end of the second day: the pool may spend `cap` units at the account, or at every
    /// account of the provider, and `today` of them on the first day.
    fn sign_limits(&mut self, at: Option<&str>, cap: u64, today: u64) {
        let limit = policy::Limit {
            scope: policy::Scope {
                line: policy::LineKey {
                    provider: "prov".into(),
                    payer: self.owner,
                    class: policy::Class::Credit,
                    unit: Name::new("unit"),
                },
                place: self.place,
                account: at.map(str::to_owned),
                person: None,
                tree: None,
                project: None,
                purpose: None,
            },
            aliases: Vec::new(),
            owner: self.owner,
            kind: policy::Kind::Authority,
            from: Moment(0),
            until: day(1).until,
            zone: "UTC".into(),
            windows: vec![policy::Window {
                label: "the first day".into(),
                from: day(0).from,
                until: day(0).until,
                cap: today,
            }],
            cap,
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
            spoken_at: Moment(self.machine.now()),
            limits: vec![limit],
        };
        let verb = pack_budget_presets::verbs::LIMITS_CHANGE;
        self.owner_frame(verb, enc(&change), self.place);
    }

    /// The booker wants an hour of a runtime.
    fn want(&mut self, kept: bool, kinds: &[Name], at: Option<&str>) -> Id {
        let ask = pool::Ask {
            kinds: kinds.to_vec(),
            run_ms: 60 * MINUTE,
            until: day(1).until,
            kept,
            account: at.map(account),
        };
        match self.seat(self.booker, pool::ASK, &ask, self.place) {
            CallAnswer::Done { output, .. } => decode(&output),
            other => panic!("{other:?}"),
        }
    }

    /// The pool as the Owner is shown it.
    fn seen(&mut self) -> Pool {
        self.owner(pool::READ, &PoolAsk { history: 10 })
    }

    fn account(&mut self, name: &str) -> AccountSeen {
        let seen = self.seen().accounts.into_iter();
        let mut named = seen.filter(|seen| seen.account == account(name));
        named.next().expect("the account is shown")
    }

    /// What the issuer holds or charged under an ask's key.
    fn metered(&mut self, asked: &Asked) -> (Stage, u64, u64) {
        let times = self.times();
        let reading = self.host().gate().read_metered(asked.key, times);
        let reading = reading.expect("a meter").expect("a hold");
        (reading.stage, reading.hold.amount, reading.hold.charged)
    }

    fn assign(&mut self, runtime: &str) {
        self.provider.answer(Answer::Assigned {
            runtime: runtime.into(),
            at: Moment(0),
        });
    }

    fn refuse(&mut self, status: u16) {
        self.provider.answer(Answer::Refused {
            status,
            why: "no".into(),
            at: Moment(0),
        });
    }
}

fn running(key: &str, kind: Name, since: Moment) -> Runtime {
    Runtime {
        key: key.into(),
        kind,
        since,
    }
}

#[test]
fn pool_snapshot_with_age() {
    let mut home = Home::new(&["one"]);
    home.sign_limits(None, 100_000, 100_000);
    let booker = home.booker.person.0;
    home.provider.show(grant("one"));
    assert_eq!(home.account("one").grants, [], "nothing was read yet");

    home.pass(1);
    let read_at = home.account("one").grants[0].read_at;
    home.machine.later(MINUTE);
    let seen = home.seen();
    assert_eq!(seen.carrier, Some(home.host().gate().machine()));
    let one = &seen.accounts[0];
    assert!(one.permitted && one.closed.is_empty(), "{:?}", one.closed);
    assert_eq!((one.grants[0].granted, one.grants[0].balance), (1_000, 900));
    assert_eq!(one.grants[0].age_ms, seen.at.0 - read_at.0);
    assert!(one.grants[0].age_ms >= MINUTE && !one.grants[0].stale);
    assert_eq!((one.slots_used, one.slots), (0, Some(2)));

    // A person's own ask is made at once, under units the issuer holds for them.
    home.assign("r1");
    home.want(false, &[BIG], None);
    home.ticks(1, 1_000);
    let since = Moment(home.machine.now());
    let asked = home.provider.asks();
    assert_eq!(asked.len(), 1);
    assert_eq!(home.metered(&asked[0]), (Stage::Accepted, 180, 0));
    let one = home.account("one");
    let held = Booked {
        booker: Some(booker),
        held: 180,
        used: 0,
    };
    assert_eq!(one.grants[0].bookers, [held]);
    assert_eq!(
        (one.runtimes[0].key.as_str(), one.runtimes[0].booker),
        ("r1", Some(booker))
    );
    assert_eq!((one.runtimes[0].seen_at, one.slots_used), (None, 1));

    // The provider shows it, and ends it after 20 minutes: 60 units of the 180 were used.
    let mut shown = grant("one");
    shown.balance = 870;
    shown.runtimes = vec![running("r1", BIG, since)];
    home.provider.show(shown.clone());
    home.pass(20);
    let one = home.account("one");
    assert!(one.runtimes[0].seen_at.is_some());
    assert_eq!(
        one.slots_used, 1,
        "the assignment and the runtime shown are one"
    );
    shown.balance = 840;
    shown.runtimes.clear();
    shown.ended = vec![Ended {
        key: "r1".into(),
        at: Moment(since.0 + 20 * MINUTE),
        why: Ending::Released,
    }];
    home.provider.show(shown.clone());
    home.pass(1);
    assert_eq!(home.metered(&asked[0]), (Stage::Settled, 180, 60));
    let one = home.account("one");
    let used = Booked {
        booker: Some(booker),
        held: 0,
        used: 60,
    };
    assert_eq!(one.grants[0].bookers, [used]);
    assert_eq!((one.runtimes.len(), one.slots_used), (0, 0));

    // A refusal is kept by kind and costs nothing.
    home.refuse(503);
    home.want(false, &[SMALL], None);
    home.ticks(1, 1_000);
    let asked = home.provider.asks();
    assert_eq!(home.metered(&asked[1]), (Stage::Settled, 60, 0));
    let kinds = home.account("one").kinds;
    let counts = |k: &pool::KindSeen| (k.kind.clone(), k.assigned, k.refused);
    assert_eq!(
        kinds.iter().map(counts).collect::<Vec<_>>(),
        [(BIG, 1, 0), (SMALL, 0, 1)]
    );
    assert_eq!(kinds[0].assignments[0].runtime, "r1");
    assert_eq!(kinds[1].refusals[0].intent.id, asked[1].key);

    // A reading that nobody renews grows old: it is shown as stale and starts nothing.
    home.open(None);
    home.machine.later(3 * MINUTE);
    let one = home.account("one");
    assert!(one.grants[0].stale && one.grants[0].age_ms >= 3 * MINUTE);
    assert!(one.closed.contains(&Closed::NoReading));

    // The next grant is a second entry; no number of the first is in it.
    home.open(Some(FIRST_BOOT));
    home.machine.at(day(1).from.0 + MINUTE);
    home.provider.show(Reading {
        period: day(1),
        granted: 500,
        balance: 500,
        ..grant("one")
    });
    home.pass(1);
    let grants = home.account("one").grants;
    assert_eq!(
        grants.iter().map(|g| g.period).collect::<Vec<_>>(),
        [day(1), day(0)]
    );
    assert_eq!((grants[0].granted, grants[0].balance), (500, 500));
    assert_eq!(
        grants[0].bookers,
        [],
        "the first day's use is not the second's"
    );
    assert_eq!((grants[1].balance, grants[1].stale), (840, true));

    // Someone who holds no place of the booking sees that units are taken, and not whose they are.
    let elsewhere = Place::whole_world(id("another world"));
    let ask = PoolAsk { history: 10 };
    let answer = home.seat(home.booker, pool::READ, &ask, elsewhere);
    let CallAnswer::Done { output, .. } = answer else {
        panic!("{answer:?}")
    };
    let one = decode::<Pool>(&output).accounts.remove(0);
    let sum = Booked {
        booker: None,
        held: 0,
        used: 60,
    };
    assert_eq!(one.grants[1].bookers, [sum]);
    assert!(
        one.kinds
            .iter()
            .all(|k| k.assignments.is_empty() && k.refusals.is_empty())
    );
}

#[test]
fn watch_respects_account_gate() {
    let mut home = Home::new(&["one"]);
    home.provider.show(grant("one"));
    home.want(true, &[BIG, SMALL], None);
    home.pass(2);
    assert_eq!(home.provider.asks(), [], "no authority is signed");
    assert_eq!(home.account("one").asked_at, None);

    home.refuse(503);
    home.sign_limits(None, 100_000, 100_000);
    home.pass(2);
    let asked = home.provider.asks();
    assert_eq!(asked.len(), 1);
    assert_eq!((&asked[0].account, &asked[0].kind), (&account("one"), &BIG));
    let first_at = home.account("one").asked_at.expect("asked");

    // The watch and a person's own ask wait at the one gate of the account.
    home.want(false, &[SMALL], Some("one"));
    home.pass(7);
    assert_eq!(
        home.provider.asks().len(),
        1,
        "one ask in ten minutes, whoever asks"
    );
    home.refuse(503);
    home.pass(4);
    assert_eq!(home.provider.asks().len(), 2);
    let second_at = home.account("one").asked_at.expect("asked");
    assert!(second_at.0 - first_at.0 >= 10 * MINUTE);

    // The third refusal in a row stops the watch at this account.
    home.refuse(503);
    home.pass(11);
    assert_eq!(home.provider.asks().len(), 3);
    home.pass(12);
    assert_eq!(home.provider.asks().len(), 3);
    assert!(home.account("one").closed.contains(&Closed::Stopped));
    let keys: std::collections::BTreeSet<Id> =
        home.provider.asks().iter().map(|ask| ask.key).collect();
    assert_eq!(keys.len(), 3, "each ask has a key of its own");
    for asked in home.provider.asks() {
        assert_eq!(home.metered(&asked).0, Stage::Settled);
    }
}

#[test]
fn an_unknown_outcome_is_looked_up_by_its_key_and_never_asked_again() {
    let mut home = Home::new(&["one"]);
    home.sign_limits(None, 100_000, 100_000);
    home.provider.show(grant("one"));
    home.want(true, &[BIG], None);
    home.pass(2);
    let asked = home.provider.asks();
    assert_eq!(asked.len(), 1);
    assert_eq!(home.metered(&asked[0]), (Stage::Accepted, 180, 0));
    home.want(false, &[BIG], None);
    home.open(Some(FIRST_BOOT));
    home.pass(12);
    assert_eq!(
        home.provider.asks().len(),
        1,
        "an open outcome closes the account"
    );
    let looked_up = Exchange::LookedUp {
        account: account("one"),
        key: asked[0].key,
    };
    assert!(home.provider.exchanges().contains(&looked_up));
    assert_eq!(home.account("one").closed, [Closed::Unconfirmed]);

    home.assign("r2");
    home.provider.find(
        asked[0].key,
        Answer::Assigned {
            runtime: "r1".into(),
            at: Moment(0),
        },
    );
    home.pass(2);
    let one = home.account("one");
    let keys: Vec<&str> = one
        .runtimes
        .iter()
        .map(|runtime| runtime.key.as_str())
        .collect();
    assert_eq!((one.pending, keys), (None, vec!["r1", "r2"]));
    assert_eq!(one.grants[0].bookers[0].held, 360);
    let asks = home.provider.asks();
    assert_eq!(
        asks.len(),
        2,
        "the direct want had its turn once the outcome was known"
    );
    assert_ne!(asks[0].key, asks[1].key);
}

#[test]
fn nothing_is_asked_where_cash_the_allowlist_or_the_generation_stands_against_it() {
    let mut home = Home::new(&["one"]);
    home.sign_limits(None, 100_000, 100_000);
    let mut shown = grant("one");
    shown.cash = Cash::Unknown;
    home.provider.show(shown);
    home.want(true, &[BIG], None);
    home.pass(3);
    assert_eq!(home.account("one").closed, [Closed::CashPossible]);

    // The machine was enrolled again under a new boot: this host's rounds are no longer its own.
    let second_boot = Generation {
        membership: 1,
        boot: 2,
    };
    home.enrol(second_boot);
    home.provider.show(grant("one"));
    home.pass(3);
    assert_eq!(home.provider.asks(), []);
    assert!(home.account("one").closed.contains(&Closed::NoReading));

    home.set(pool::ACCOUNTS, Value::Map(BTreeMap::new()));
    home.open(Some(second_boot));
    home.pass(3);
    assert_eq!(home.provider.asks(), []);
    assert_eq!(home.seen().accounts, []);

    let lines = Value::List(vec![Value::Text(home.line.0.to_hex())]);
    let accounts = BTreeMap::from([(account("one").text(), lines)]);
    home.set(pool::ACCOUNTS, Value::Map(accounts));
    home.pass(2);
    assert_eq!(home.provider.asks().len(), 1, "all of it stands again");
}

#[test]
fn a_signed_window_and_a_full_account_hold_the_watch() {
    let mut home = Home::new(&["one", "two"]);
    // Today the account has room for one hour of the big kind; for the other one nothing is signed.
    home.sign_limits(Some("one"), 100_000, 200);
    home.provider.show(grant("one"));
    home.provider.show(grant("two"));
    home.want(true, &[BIG], None);
    home.want(true, &[BIG], None);
    home.assign("r1");
    home.pass(12);
    let asked = home.provider.asks();
    assert_eq!(asked.len(), 1, "the second ask has no room in the window");
    assert_eq!(asked[0].account, account("one"));
    assert_eq!(home.metered(&asked[0]), (Stage::Accepted, 180, 0));

    let mut full = Home::new(&["one"]);
    full.sign_limits(None, 100_000, 100_000);
    full.provider.show(grant("one"));
    full.want(true, &[BIG], None);
    full.want(true, &[BIG], None);
    full.assign("r1");
    full.refuse(pool::TOO_MANY_HELD);
    full.pass(24);
    assert_eq!(full.provider.asks().len(), 2);
    let one = full.account("one");
    assert_eq!(
        one.refused_rounds, 0,
        "412 beside a held runtime is no refusal"
    );
    assert!(
        matches!(one.closed[..], [Closed::Full { .. }]),
        "{:?}",
        one.closed
    );
}

#[test]
fn a_lost_runtime_is_asked_for_early_and_a_released_one_waits() {
    for (why, waits) in [(Ending::Reclaimed, 0), (Ending::Released, 10)] {
        let mut home = Home::new(&["two", "one"]);
        home.sign_limits(None, 100_000, 100_000);
        home.provider.show(grant("one"));
        home.want(true, &[SMALL, BIG], None);
        home.assign("r1");
        home.pass(12);
        assert_eq!(home.provider.asks().len(), 1);

        // Both accounts are open now, and the refill would begin with the other one.
        let ended_at = home.machine.now();
        let end = Ended {
            key: "r1".into(),
            at: Moment(ended_at),
            why,
        };
        home.provider.show(grant("two"));
        home.provider.show(Reading {
            ended: vec![end],
            ..grant("one")
        });
        home.pass(1);
        let rests = home.seen().wants[0].rests_until;
        assert_eq!(rests, Some(Moment(ended_at + 10 * MINUTE)));
        assert_eq!(home.provider.asks().len(), if waits == 0 { 2 } else { 1 });
        home.pass(waits);
        let again = home.provider.asks().remove(1);
        let expected = if waits == 0 { "one" } else { "two" };
        assert_eq!((again.account, again.kind), (account(expected), SMALL));
    }
}

#[test]
fn a_runtime_that_outlived_its_hold_is_charged_the_hold_and_closes_the_account() {
    let mut home = Home::new(&["one"]);
    home.sign_limits(None, 100_000, 100_000);
    home.provider.show(grant("one"));
    home.assign("r1");
    home.want(false, &[BIG], None);
    home.pass(1);
    let since = Moment(home.machine.now());
    home.ticks(7, 10 * MINUTE);
    let end = Ended {
        key: "r1".into(),
        at: Moment(since.0 + 70 * MINUTE),
        why: Ending::RanOut,
    };
    home.provider.show(Reading {
        ended: vec![end],
        ..grant("one")
    });
    home.pass(1);
    let asked = home.provider.asks();
    assert_eq!(home.metered(&asked[0]), (Stage::Settled, 180, 180));
    assert_eq!(home.account("one").grants[0].bookers[0].used, 180);
    home.want(false, &[BIG], None);
    home.pass(12);
    assert_eq!(
        home.provider.asks().len(),
        1,
        "the issuer waits for the difference to be settled"
    );
}

#[test]
fn only_the_carrier_moves_the_gate_and_a_claim_a_crash_left_was_never_sent() {
    let mut home = Home::new(&["one"]);
    home.sign_limits(None, 100_000, 100_000);
    // The program that carries the pool is away: the Schedule's round waits.
    home.open(None);
    home.want(true, &[BIG], None);
    home.pass(3);
    let due = home.seen().due.expect("a round waits");
    let now = Moment(home.machine.now());
    let report = pool::Report {
        stamp: Stamp {
            machine: home.host().gate().machine(),
            membership: 1,
            boot: 1,
            seq: 100,
            at: now,
        },
        round: Some(due.round),
        readings: vec![Reading {
            at: now,
            ..grant("one")
        }],
    };
    let owner = home.owner_answer(pool::REPORT, enc(&report), log_place());
    assert_eq!(refused(owner).word, pool::NOT_THE_CARRIER);
    let mut old = report.clone();
    old.stamp.boot = 0;
    assert_eq!(
        refused(home.as_machine(pool::REPORT, &old)).word,
        pool::NOT_THE_CARRIER
    );
    let (output, _) = done(home.as_machine(pool::REPORT, &report), &pool::REPORT);
    let choice = decode::<Vec<pool::Choice>>(&output).remove(0);

    let claim = |choice: pool::Choice, line: Id| pool::Claim {
        generation: FIRST_BOOT,
        line,
        choice,
    };
    let mut cheaper = choice.clone();
    cheaper.amount = 1;
    let line = home.line.0;
    for wrong in [
        claim(cheaper, line),
        claim(choice.clone(), id("another line")),
    ] {
        assert_eq!(
            refused(home.as_machine(pool::CLAIM, &wrong)).word,
            pool::NOT_OPEN
        );
    }
    let right = claim(choice, line);
    let (output, _) = done(home.as_machine(pool::CLAIM, &right), &pool::CLAIM);
    let left: pool::Intent = decode(&output);
    assert_eq!(
        refused(home.as_machine(pool::CLAIM, &right)).word,
        pool::NOT_OPEN
    );

    // The program ended between the claim and the start, and comes back.
    home.provider.show(grant("one"));
    home.open(Some(FIRST_BOOT));
    home.pass(2);
    let one = home.account("one");
    assert_eq!((one.pending, home.provider.asks()), (None, vec![]));
    assert_eq!(one.kinds[0].refusals[0].no, pool::No::NotSent);
    home.pass(10);
    let asked = home.provider.asks();
    assert_eq!(asked.len(), 1);
    assert_ne!(asked[0].key, left.id);
    let word = pool::Told {
        generation: FIRST_BOOT,
        intent: asked[0].key,
        at: Moment(home.machine.now()),
        answered: pool::Answered::NotSent,
    };
    let said = refused(home.as_machine(pool::TOLD, &word));
    assert_eq!(
        said.word,
        pool::NO_SUCH_INTENT,
        "what was started may have been taken"
    );
}

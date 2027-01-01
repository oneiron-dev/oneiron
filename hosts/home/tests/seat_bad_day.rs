//! One issuer’s ledger survives missing replies, a cap that fills during work, and a hard stop.
//! The unit and recipient are local stand-ins. Reservations, delivery and settlement use the live Gate.
#[path = "local_job/delivery.rs"]
mod delivery;
use crate::seat_window_support::chat;
use core_gate::core_body::part_b::line::{Group, SpendEntry, SpendPage, SpendTotal, Transition};
use core_gate::effect::{LookUp, OutsidePort, SendOutcome};
use core_gate::meter::{
    Admission, End, Mode, Quote, Reading, Reconciliation, Restriction, Scope, Stage,
};
use core_gate::types::Clock as HostClock;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Receipt, ReceiptEnd, Times, commit};
use core_line::{LineId, TABLE_COUNT};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value as Setting};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{Declaration, Version};
use delivery::JobEnd;
use host_home::linked::linked;
use host_job_unit::{Cause, Observation};
use host_node::door;
use host_node::outside::local_scope::{self, LocalScope};
use pack_budget_presets::forms::{TellRow, told_key};
use pack_budget_presets::kinds::TABLE_LIMITS;
use pack_budget_presets::policy::Entry;
use pack_budget_presets::{texts, verbs::TELL};
use pack_model_routing::forms::{Bind, PaidBy};
use pack_model_wire::Wire;
use proofs_host::program::{
    Seat, in_a_home_of_its_own, note, output, read, text, wait_for, with, word, world,
};
use proofs_host::seats::{Company, LEAD, Served, Team, Unit, id};
use proofs_host::{Opening, decode, frame, shows};
#[cfg(target_os = "linux")]
use proofs_host::{
    program::{Home, now_ms},
    seats::{at_a_door, clock::Clock, passed_on},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;
use std::os::unix::fs::PermissionsExt;
#[cfg(target_os = "linux")]
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, mpsc};

const SERVER: &str = "models.invalid";
const DESK: Name = Name::new("test.desk");
const PERIOD: Name = Name::new("billing.period");

fn billing() -> Declaration {
    let mut declared = Declaration::new(Name::new("billing"), Version::new(1, 0, 0));
    let empty = || Setting::Map(BTreeMap::new());
    let period = KeyDecl::new(PERIOD, empty(), empty(), CompareRule::NotComparable);
    declared.keys = vec![period.at(&[PlaceKind::Item]).risky()];
    declared
}

type Errand = Box<dyn FnOnce(&mut Gate, Times) + Send>;

// Run operations at the issuer on its next tick, without stopping the live door.
#[derive(Default)]
struct Desk {
    clock: Mutex<Option<Arc<dyn HostClock + Send + Sync>>>,
    errands: Mutex<Vec<Errand>>,
}

impl OutsidePort for Desk {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        let why = "no request goes to the desk".into();
        SendOutcome::Failed { why }
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
    fn observes_vault(&self) -> bool {
        true
    }
    fn reconcile_tick(&self, gate: &mut Gate) {
        for errand in std::mem::take(&mut *self.errands.lock().unwrap()) {
            let now = self.clock.lock().unwrap().as_ref().unwrap().now();
            errand(gate, now);
        }
    }
}

// Independent recipient log. Every request arrives, every answer is lost.
#[derive(Default)]
struct Provider(Mutex<Vec<Id>>);

impl OutsidePort for Provider {
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        assert!(String::from_utf8_lossy(request).contains(SERVER));
        self.0.lock().unwrap().push(act);
        SendOutcome::Unknown
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

impl Provider {
    fn heard(&self) -> Vec<Id> {
        self.0.lock().unwrap().clone()
    }
}

#[derive(Clone)]
struct Paid {
    call: CallId,
    effect: Id,
    verb: Name,
    args: Vec<u8>,
    place: Place,
    line: LineId,
    amount: u64,
    seated: bool,
    person: Id,
    provider: &'static str,
    account: &'static str,
    parents: Vec<Id>,
    period: Option<RowKey>,
}

impl Paid {
    fn seated(mut self) -> Paid {
        self.seated = true;
        self
    }

    fn request(&self, gate: &Gate, now: Times) -> CallReq {
        CallReq {
            call: self.call,
            verb: self.verb.clone(),
            input: frame(self.args.clone()),
            presented: gate.present_signing_key(self.call, now).unwrap(),
            for_whom: Some(Holder::person(self.person)),
            place: self.place,
        }
    }

    fn limits(&self, view: &dyn View, unit: &Name) -> Vec<Restriction> {
        let mut newest = BTreeMap::new();
        for (key, row) in view.scan(&TABLE_LIMITS, &[]) {
            let entry: Entry = row.read_in_form().unwrap();
            newest.insert(entry.change.source.clone(), (key, row.version(), entry));
        }
        let mut limits = Vec::new();
        for (key, version, entry) in newest.into_values() {
            let mine = entry.change.limits.iter().filter(|limit| {
                let (line, person) = (&limit.scope.line, limit.scope.person);
                line.provider == self.provider
                    && line.unit == *unit
                    && person.is_none_or(|person| person == self.person)
            });
            limits.extend(mine.map(|limit| Restriction {
                scope: limit.scope.person.map_or(Scope::Provider, Scope::Person),
                row: RowKey::new(TABLE_LIMITS, key.clone()),
                version,
                cap: limit.cap,
            }));
        }
        limits.extend(self.period.iter().map(|row| Restriction {
            scope: Scope::Provider,
            row: row.clone(),
            version: view.get(row).unwrap().version(),
            cap: self.amount,
        }));
        limits
    }

    fn quote(&self, gate: &Gate, now: Times) -> Quote {
        let view = gate.store_snapshot();
        let line = core_line::read_line(&view, &self.line).unwrap();
        let restrictions = self.limits(&view, &line.unit.name);
        assert_eq!(line.line, self.line);
        let mut quote = chat::measured(
            line,
            self.call,
            self.effect,
            self.person,
            self.amount,
            self.provider.into(),
            self.account.into(),
        );
        if self.seated {
            let until = Moment(now.authority.0 + self.amount * 1_000);
            quote.mode = Mode::Turn { until, slots: 2 };
        }
        quote.parents = self.parents.clone();
        quote.quantum_ms = 1_000;
        quote.restrictions = restrictions;
        quote
    }
}

#[derive(Clone)]
struct Funded {
    paid: Paid,
    quote: Quote,
    admission: Admission,
}

struct Day {
    company: Company,
    desk: Arc<Desk>,
    provider: Arc<Provider>,
}

impl Deref for Day {
    type Target = Company;
    fn deref(&self) -> &Company {
        &self.company
    }
}

impl Day {
    fn open() -> Day {
        let (desk, provider, unit) = (
            Arc::<Desk>::default(),
            Arc::<Provider>::default(),
            Arc::<Unit>::default(),
        );
        let scope = Arc::<OnceLock<LocalScope>>::default();
        let (at_desk, on_wire, runs, known) =
            (desk.clone(), provider.clone(), unit.clone(), scope.clone());
        let change = move |opening: &mut Opening| {
            *at_desk.clock.lock().unwrap() = Some(opening.clock.clone());
            opening.compiled.push(billing());
            let ports = &mut opening.ports.outside;
            ports.insert(DESK, at_desk.clone());
            ports.insert(Wire::Chat.provider_port(), on_wire.clone());
            if let Some(scope) = known.get() {
                local_scope::install(opening, scope.clone(), runs.clone()).unwrap();
            }
        };
        let packs = "talk notes tasks model wire_chat budget linux-scope gpu";
        let home = Served::changed(linked, packs, change);
        home.never_ask();
        let declared = json!({
            "verb": "pack.install",
            "args_raw": hex::encode(&billing().encode()),
            "place": null,
            "call": door::fresh_name(),
        });
        let install = || home.ask("call", declared.clone());
        if install()["result"]["answer"] == "held" {
            home.confirm_the_open_ask();
        }
        let installed = wait_for("the declaration", || {
            let answer = install();
            (answer["result"]["answer"] != "held").then_some(answer)
        });
        assert_eq!(installed["result"]["answer"], "done", "{installed}");

        let line = home.opens_line("ComputeSeconds", "second", 200);
        let maxima = json!({(text(&line)): 200});
        let team = home.team("pine", maxima.clone());
        let second = home.seat("rival");
        home.member(&second);
        home.enters(&team.room, &second);
        let grant = home.grant_of(&second, LEAD, maxima);

        let tick = Trigger::Every {
            period_ms: 50,
            first: None,
        };
        home.runs_jobs(&tick, &tick);
        home.offers("alpha", "Plan", true);
        home.wake_limits(1, 60);
        home.wakes("resumed");

        home.set(
            pack_model_wire::keys::CHAT_OWN_SERVER.as_str(),
            json!({"Text": SERVER}),
        );
        let server = chat::provider("own", SERVER, None);
        let model = chat::model("test/bud", "bud");
        home.owner("model.provider.put", json!(server));
        home.owner("model.model.put", json!(model));
        for (name, paid) in [("plan", PaidBy::Plan), ("free", PaidBy::Free)] {
            let offer = chat::offer(name, &model.id, &server.name, "bud", paid);
            home.owner("model.offer.put", json!(offer));
        }
        let only = |offer: &str| json!({"List": [{"Text": offer}]});
        let roles = json!({
            "build.hard": only("alpha"), "review.hard": only("alpha"),
            "plan": only("plan"), "free": only("free"),
        });
        home.set("model.roles", json!({"Map": roles}));
        home.owner("model.here.report", Value::Null);

        for (name, bytes) in [
            ("mirror/bin/worker", "#!/bin/sh\nexit 0\n"),
            ("mirror/data/in.txt", "pinned input\n"),
        ] {
            let path = home.file(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        for name in ["state", "scratch"] {
            let folder = home.file(name);
            std::fs::create_dir(&folder).unwrap();
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let rival = Team {
            lead: second,
            carrier: team.carrier.clone(),
            room: team.room.clone(),
            grant,
        };
        let mut company = Company {
            home,
            team,
            rival,
            line,
            unit,
        };

        assert!(scope.set(company.scope()).is_ok());
        company.home.reopen();
        company.carries(&company.team.room, &company.team.lead, &[]);
        Day {
            company,
            desk,
            provider,
        }
    }

    fn at_the_issuer<T: Send + 'static>(
        &self,
        errand: impl FnOnce(&mut Gate, Times) -> T + Send + 'static,
    ) -> T {
        let (tell, told) = mpsc::channel();
        let errand: Errand = Box::new(move |gate, now| tell.send(errand(gate, now)).unwrap());
        self.desk.errands.lock().unwrap().push(errand);
        self.until("the errand at the issuer", || told.try_recv().ok())
    }

    fn credit(&self, unit: &str, cap: u64) -> (Value, String) {
        let line = self.opens_line("Credit", unit, cap);
        let powers = "notes.create model.generate line.read line.spend";
        let grant = self.grant_of(&self.team.lead, powers, json!({(text(&line)): 1_000}));
        (line, grant)
    }

    fn caps(&self, line: &Value, cap: u64) {
        self.set_at("line.cap", json!({"Item": line}), json!({"Int": cap}));
    }

    fn notes(&self, label: &str, line: &Value, amount: u64) -> Paid {
        let words: pack_notes::forms::CreateArgs = read(&note("observation", label, label, &[]));
        Paid {
            call: CallId::of(&[label.as_bytes()]),
            effect: id(label),
            verb: pack_notes::verbs::CREATE,
            args: postcard::to_allocvec(&words).unwrap(),
            place: read(&self.place),
            line: read(line),
            amount,
            seated: false,
            person: read(&self.team.lead.id),
            provider: "own",
            account: "shared",
            parents: Vec::new(),
            period: None,
        }
    }

    fn asks(&self, label: &str, offer: &str, line: &Value, amount: u64) -> Paid {
        let asked = chat::chat_call(Bind::Role(offer.into()), label);
        Paid {
            verb: pack_model_routing::verbs::GENERATE,
            args: postcard::to_allocvec(&asked).unwrap(),
            ..self.notes(label, line, amount)
        }
    }

    fn reserves(&self, paid: Paid) -> Result<Funded, String> {
        self.at_the_issuer(move |gate, now| {
            let (request, quote) = (paid.request(gate, now), paid.quote(gate, now));
            let admission = gate.reserve_metered(&request, &quote, now);
            let admission = admission.map_err(|refusal| refusal.word.to_string())?;
            Ok(Funded {
                paid,
                quote,
                admission,
            })
        })
    }

    fn makes(&self, funded: &Funded) -> (CallAnswer, Moment) {
        let funded = funded.clone();
        self.at_the_issuer(move |gate, now| {
            let request = funded.paid.request(gate, now);
            let answer = gate.call_metered(request, &funded.quote, &funded.admission, now);
            (answer, now.recording)
        })
    }

    fn ends(&self, funded: &Funded, end: &End) -> Result<Receipt, String> {
        let (lease, end) = (funded.admission.lease.clone(), end.clone());
        self.at_the_issuer(move |gate, now| gate.finish_metered(&lease, &end, now))
            .map_err(|refusal| refusal.word.to_string())
    }

    fn corrects(&self, funded: &Funded, by: &Reconciliation) -> Result<Receipt, String> {
        let (lease, by) = (funded.admission.lease.clone(), by.clone());
        self.at_the_issuer(move |gate, now| gate.reconcile_metered(&lease, &by, now))
            .map_err(|refusal| refusal.word.to_string())
    }

    fn measured(&self, funded: &Funded, start: Moment, ms: u64, evidence: &str) {
        self.machine.later(ms);
        let end = End::Measured {
            evidence: id(evidence),
            start,
            empty: Moment(start.0 + ms),
        };
        self.ends(funded, &end).unwrap();
    }

    fn record(&self, effect: Id) -> Reading {
        let record = self.at_the_issuer(move |gate, now| gate.read_metered(effect, now));
        record.unwrap().expect("a metered effect")
    }

    fn loses(&self, paid: Paid) -> Funded {
        let (sent, funded) = (self.provider.heard().len(), self.reserves(paid).unwrap());
        let (answer, _) = self.makes(&funded);
        assert!(matches!(answer, CallAnswer::Held { .. }), "{answer:?}");
        self.until("the lost answer", || {
            (self.record(funded.paid.effect).stage == Stage::Unknown).then_some(())
        });
        assert_eq!(self.provider.heard().len(), sent + 1);
        funded
    }

    fn balance(&self, line: &Value) -> (u64, u64) {
        let seen = self.owner("line.read", json!({"line": line}));
        (read(&seen["held"]), read(&seen["spent"]))
    }

    fn comes_to(&self, line: &Value, balance: (u64, u64)) {
        let what = format!("{balance:?} on {line}");
        self.until(&what, || (self.balance(line) == balance).then_some(()));
    }

    fn spend(&self, reader: Option<&Seat>, line: &Value) -> (Vec<SpendEntry>, Vec<SpendTotal>) {
        let mut ask = json!({
            "line": line, "from": 0, "to": u64::MAX / 2, "under": null, "after": null, "size": 2,
        });
        let mut entries = Vec::new();
        let mut cursors = BTreeSet::new();
        loop {
            let page: SpendPage = read(&match reader {
                Some(seat) => self.by(seat, "line.spend", ask.clone()),
                None => self.owner("line.spend", ask.clone()),
            });
            assert!(page.entries.len() <= 2);
            entries.extend(page.entries);
            let Some(next) = page.next else {
                return (entries, page.totals);
            };
            assert!(cursors.insert(next), "repeated line.spend cursor");
            ask["after"] = json!(next);
        }
    }

    fn legs<'a>(&self, entries: &'a [SpendEntry], funded: &Funded) -> Vec<&'a SpendEntry> {
        let effect = funded.paid.effect;
        let mut legs: Vec<&SpendEntry> = Vec::new();
        for receipt in self.record(effect).receipts {
            let entry = entries.iter().find(|entry| entry.receipt == receipt.id);
            let counted = receipt.changed.iter().any(|key| key.table == TABLE_COUNT);
            assert!(entry.is_some() || !counted, "{receipt:?}");
            if let Some(leg) = entry {
                assert_eq!(leg.effect, effect);
                legs.push(leg);
            }
        }
        let listed = entries.iter().filter(|entry| entry.effect == effect);
        assert_eq!(listed.count(), legs.len());
        let first = (funded.admission.receipt.0, funded.admission.lease.take);
        assert!(legs.iter().all(|leg| (leg.quote, leg.take) == first));
        legs
    }

    fn reviews(&self) -> Vec<Value> {
        let asks = self.owner("checkin.open_asks", Value::Null);
        asks.as_array()
            .unwrap()
            .iter()
            .filter(|ask| ask["verb"] == "host.budget.hit")
            .cloned()
            .collect()
    }

    fn status(&self, lead: &Seat, order: &Value) -> Value {
        self.by(lead, "gpu.order.status", json!({"order": order}))
    }

    fn waits_for_room(&self, order: &Value) {
        self.until("the wait for room", || {
            (self.status(&self.team.lead, order)["reason"] == "gpu.cap_full").then_some(())
        });
        let seen = self.status(&self.team.lead, order);
        shows!(seen, {"phase": "PlacedNoAttempt", "latest": null, "reservation": null});
        assert_eq!(self.company.read(order)["attempts"], json!([]));
    }

    fn mark(&self, cap: u64, share: u8) -> Option<TellRow> {
        let line = read::<LineId>(&self.line).0.to_stored();
        let key = told_key(&line, 0, cap, share);
        self.at_the_issuer(move |gate, _| {
            let row = gate.store_snapshot().get(&key);
            row.map(|row| row.read_in_form().unwrap())
        })
    }

    fn said(&self, words: &'static str) -> usize {
        let notes = Name::new("gate.measurement");
        self.at_the_issuer(move |gate, _| {
            let rows = gate.store_snapshot().scan(&notes, &[]);
            rows.iter()
                .filter(|(_, row)| proofs_host::holds(&row.body, words.as_bytes()))
                .count()
        })
    }

    fn tells(&self) -> (usize, usize) {
        self.at_the_issuer(|gate, _| {
            let mut sent = 0;
            let mut done = 0;
            for receipt in commit::every_receipt(&gate.store_snapshot()) {
                if receipt.verb.as_str() == "gate.budget_observed"
                    && receipt
                        .changed
                        .iter()
                        .any(|key| key.table.as_str() == "run.pack_work")
                {
                    sent += 1;
                }
                if receipt.verb == TELL && receipt.end == ReceiptEnd::Applied {
                    done += 1;
                }
            }
            (sent, done)
        })
    }
}

fn bill(evidence: &str, amount: u64) -> End {
    End::Invoiced {
        evidence: id(evidence),
        amount,
    }
}

#[cfg(target_os = "linux")]
fn dies_after_its_post(home: &Home, profile: &Path) -> Value {
    let posted = OnceLock::new();
    let answer = |request: &Value| {
        if posted.get().is_some() {
            return None;
        }
        home.machine.at(now_ms().max(home.machine.now()));

        let mut reply = passed_on(&home.seats, request);
        let report = request["params"]["verb"] == "talk.turn.job_end";
        if report && reply["result"]["answer"] == "done" {
            posted.set(reply["result"]["receipt"]["id"].take()).unwrap();
            return None;
        }
        Some(reply)
    };
    at_a_door(home.machine.folder(), answer, |door| {
        // The clock starts only where its profile and the lead's own server name one door.
        let [seats, between] = [home.seats.as_path(), door].map(|door| door.to_str().unwrap());
        for file in [profile, &home.file("new/.mcp.json")] {
            let told = std::fs::read_to_string(file).unwrap();
            std::fs::write(file, told.replace(seats, between)).unwrap();
        }
        let mut clock = Clock::start(home, profile);
        clock.until("the post", || posted.get().map(|_| ()));
    });
    posted.into_inner().unwrap()
}

#[test]
fn lost_report_and_late_bill() {
    in_a_home_of_its_own(module_path!(), "lost_report_and_late_bill", |_| {
        let mut day = Day::open();
        let [lead, carrier, rival] =
            [&day.team.lead, &day.team.carrier, &day.rival.lead].map(Seat::clone);
        let room = day.team.room.clone();
        day.ample();
        let (plan, _) = day.credit("plan.seconds", 600);
        let (free, _) = day.credit("free.credit", 100);
        let cash = day.opens_line("Cash", "seat.egress.micro_usd", 1000);

        let allowed = vec![
            day.limit_on(["own", "Credit", "plan.seconds"], None, 500),
            day.limit_on(["own", "Credit", "plan.seconds"], Some(&lead), 400),
            day.limit_on(["own", "Credit", "free.credit"], None, 90),
        ];
        day.sign("credit", allowed);
        let home = day.line.clone();
        let books = |day: &Day| [&plan, &free, &home].map(|line| day.balance(line));

        let turn = day.notes("the lead's turn", &plan, 60).seated();
        let turn = day.reserves(turn).unwrap();
        let (started, start) = day.makes(&turn);
        assert!(matches!(started, CallAnswer::Done { .. }), "{started:?}");
        let running = day.record(turn.paid.effect);
        let seen = (running.stage, running.slots_used, running.cash);
        assert_eq!(seen, (Stage::Accepted, 1, Some(0)));

        day.measured(&turn, start, 4200, "the harness is over");
        let asked = day.loses(day.asks("the plan's call", "plan", &plan, 30).seated());
        let mut under = day.asks("the call under it", "free", &free, 7);
        under.parents = vec![asked.paid.effect];
        let nested = day.loses(under);
        day.unit.loses_the_next_answer();
        let (ticket, order) = day.detached(&day.team, "the build");
        let attempt = day.reach(&order, "Unconfirmed");
        assert_eq!(day.balance(&cash), (0, 0));
        assert_eq!(books(&day), [(30, 5), (7, 0), (8, 0)]);

        day.company.home.reopen();
        day.passes(3);
        assert_eq!(books(&day), [(30, 5), (7, 0), (8, 0)]);
        assert_eq!(day.unit.launches().len(), 1);
        let sent = [&asked, &nested].map(|call| {
            let record = day.record(call.paid.effect);
            assert_eq!(record.stage, Stage::Unknown);
            let [(key, _)] = record.intents[..] else {
                panic!("one intent: {:?}", record.intents)
            };
            key.sent_under()
        });
        assert_eq!(day.provider.heard(), sent);

        let billed = bill("the plan's bill", 22);
        let settled = day.ends(&asked, &billed).unwrap();
        day.ends(&nested, &bill("the free call's bill", 5)).unwrap();
        day.unit.show(attempt, Observation::Live);
        assert_eq!(day.running(&order), attempt);
        // A worker's description of its own calls is not evidence of a billable request.
        let worker_report =
            "opaque_internal_call=1\nopaque_internal_call=2\nopaque_internal_call=3\n";
        day.hands_in(attempt, &ticket, worker_report, "green");
        day.finish(attempt, 0, 1_100);
        let kept = day.result(&order);
        shows!(kept, {"result": {"state": "Done"}, "report": {"status": "Due"}});

        shows!(kept["costs"],[{"seconds":2, "cash":0,"observed":{"charge":{"line":home}}}]);
        assert_eq!(books(&day), [(0, 27), (0, 5), (0, 2)]);
        let local = day.record(attempt);
        assert_eq!((local.stage, local.hold.charged), (Stage::Settled, 2));
        assert!(matches!(local.cash, None | Some(0)));
        assert_eq!(day.balance(&cash), (0, 0));
        assert_eq!(day.provider.heard(), sent);

        let harness = "cat > ../turn-$(ls .. | grep -c '^turn-' || true)\necho 'A turn.'\n";
        let profile = day.house_profile(harness);
        let of_order = json!({"order": order});
        let post = |day: &Day| JobEnd::read(day, &order).post(day);
        #[cfg(target_os = "linux")]
        let posted = dies_after_its_post(&day, &profile);
        #[cfg(target_os = "macos")]
        let posted = {
            crate::home::house_clock_refused(&day, &day.team, &profile);
            post(&day)
        };
        assert!(posted.is_string());
        day.company.home.reopen();
        let result = |day: &Day| day.by(&lead, "gpu.result.read", of_order.clone());
        shows!(result(&day), {"report": {"status": "Due"}});
        assert_eq!(post(&day), posted);

        #[cfg(target_os = "linux")]
        {
            let profile = day.house_profile(harness);
            let mut clock = Clock::start(&day, &profile);
            clock.until("the delivery and the lead's turn", || {
                day.machine.at(now_ms().max(day.machine.now()));
                let arrived = result(&day)["report"]["status"]["Applied"]["receipt"] == posted;
                (arrived && day.file("turn-0").exists()).then_some(())
            });
            clock.stop();
            day.company.home.reopen();
            let mut clock = Clock::start(&day, &profile);
            clock.idles();
            clock.stop();
        }
        assert_eq!(day.ends(&asked, &billed).unwrap().id, settled.id);
        let other = day.ends(&asked, &bill("another bill", 21));
        assert_eq!(other.unwrap_err(), "gate.meter_conflict");
        let more = Reconciliation::Excess {
            evidence: id("the corrected bill"),
            reported: 34,
        };
        let adjusted = day.corrects(&asked, &more).unwrap();
        assert_eq!(day.corrects(&asked, &more).unwrap().id, adjusted.id);
        let held_up = day.reserves(day.notes("under the dispute", &plan, 1));
        assert_eq!(held_up.err().unwrap(), "gate.meter_no_room");
        let accepted = Reconciliation::Resolve {
            adjustment: adjusted.id,
            evidence: id("the Owner accepts it"),
        };
        day.corrects(&asked, &accepted).unwrap();
        assert_eq!(books(&day), [(0, 39), (0, 5), (0, 2)]);

        assert_eq!(day.provider.heard(), sent);
        let after = result(&day);
        assert_eq!(
            (&after["result"], &after["costs"]),
            (&kept["result"], &kept["costs"])
        );
        let turns: Vec<Value> = read(&day.turns(&room, 32)["turns"]);
        let mut of_carrier = turns.iter().filter(|t| t["row"]["author"] == carrier.id);
        let its_end = json!({"mark": "JobEnd", "addressed_to": [lead.id]});
        shows!(of_carrier.next().unwrap(), {"end": "Complete", "row": its_end});
        assert!(of_carrier.next().is_none(), "{turns:?}");
        let taken = u64::from(cfg!(target_os = "linux"));
        shows!(day.wake(&day.team), {"takes": taken});
        assert!(!day.file(&format!("turn-{taken}")).exists());

        let (entries, totals) = day.spend(None, &plan);
        let [turn, call] = [&turn, &asked].map(|funded| day.legs(&entries, funded));
        let moves: Vec<_> = call.iter().map(|leg| leg.transition.clone()).collect();
        let whole = [
            Transition::Reserved,
            Transition::Intended,
            Transition::Unknown,
            Transition::Settled,
            Transition::Adjusted,
            Transition::Resolved,
        ];
        assert_eq!(moves, whole);
        shows!(json!(call[4]), {"corrects": settled.id, "reported": 34, "charged": 12});
        assert_eq!(turn.last().unwrap().occupied_ms, Some(4_200));
        let account = Group::Account {
            provider: "own".into(),
            account: "shared".into(),
        };
        let person = Group::Person(read(&lead.id));
        for (group, left) in [
            (Group::Line, Some(561)),
            (Group::Provider("own".into()), Some(461)),
            (account, None),
            (person, Some(361)),
        ] {
            let total = totals.iter().find(|total| total.group == group).unwrap();
            let seen = (total.actual, total.exposure, total.slots, total.cash);
            assert_eq!(seen, (39, 0, 0, Some(0)), "{group:?}");
            assert_eq!(total.remaining, left, "{group:?}");
        }
        let (below, _) = day.spend(None, &free);
        let last = *day.legs(&below, &nested).last().unwrap();
        let parents = vec![asked.paid.effect];
        assert_eq!((last.charged, &last.parents), (5, &parents));

        assert_eq!(day.spend(Some(&lead), &plan).0.len(), entries.len());
        day.grant_of(&rival, "line.read line.spend", json!({}));
        assert_eq!(day.spend(Some(&rival), &plan), (vec![], vec![]));
        day.refused_each(
            &rival,
            json!([
                ["gpu.result.read", of_order, "gpu.result_denied"],
                ["gpu.order.status", of_order, "gpu.report_denied"],
                ["gpu.order.read", of_order, "gpu.no_such_order"]
            ]),
        );
    });
}

#[test]
fn funded_wrap_hold_and_resume() {
    in_a_home_of_its_own(module_path!(), "funded_wrap_hold_and_resume", |_| {
        let mut day = Day::open();
        let (lead, rival) = (day.team.lead.clone(), day.rival.lead.clone());
        let (room, line) = (day.team.room.clone(), day.line.clone());
        day.ample();
        day.cap(100);
        let desk = world();
        day.member_at(&lead, &desk);
        let pays = json!({
            "holder": lead.holder(), "role": null,
            "powers": ["notes.create"], "reach": {"At": desk},
            "kind": "Ordinary", "line_maxima": {(text(&line)): 200}, "widens": null,
        });
        day.owner_at(&desk, "grant.give", pays);
        let task = day.task(&desk, "Carry the orchard", Some(&lead), json!({}));
        let job = |label: &str, seconds: u64| {
            let ticket = day.ticket(&day.team, label, seconds * 1_000, |pin, _| {
                pin["request"]["threads"] = json!(1);
            });
            day.order_of(&day.team, &ticket)
        };

        let first = day.running(&job("the first job", 50));
        let quiet = day.until("the mark at half", || day.mark(100, 50));
        assert!(!quiet.agent_told && !quiet.payer_owed);
        let words = |day: &Day| (day.said(texts::PLAN), day.said(texts::LAND));
        assert_eq!(words(&day), (0, 0));
        day.finish(first, 0, 39_500);
        day.comes_to(&line, (0, 40));

        day.running(&job("the second job", 40));
        let plan = day.until("the mark of the plan", || day.mark(100, 80));
        assert!(plan.agent_told && !plan.payer_owed);
        assert_eq!(words(&day), (1, 0));

        let partial = note(
            "observation",
            "Half of the orchard",
            "Rows one to four are done.",
            &[],
        );
        let partial = with(&partial, json!({"source":"Observed"}));
        let partial = output(day.call_as(&lead, &desk, "notes.create", partial))["note"].take();
        day.running(&job("the third job", 15));
        let land = day.until("the mark of the landing", || day.mark(100, 95));
        assert!(land.agent_told && land.payer_owed);
        assert_eq!((words(&day), day.tells()), ((1, 1), (3, 3)));
        assert_eq!((day.balance(&line), day.reviews()), ((55, 40), vec![]));

        let local = |label: &str, amount| Paid {
            provider: "linux-scope",
            account: "worker-acct",
            ..day.notes(label, &line, amount)
        };
        let mut wrap = local("Left to do: rows five to nine.", 5);
        wrap.place = read(&desk);
        let wrap = day.reserves(wrap).unwrap();
        let asked = day.reviews();
        assert_eq!((asked.len(), day.balance(&line)), (1, (60, 40)));
        let capped = wrap.admission.receipt;
        let changed = day.at_the_issuer(move |gate, _| {
            let receipt = commit::read_receipt(&gate.store_snapshot(), &capped).unwrap();
            (receipt.end == ReceiptEnd::Applied).then_some(receipt.changed)
        });
        let named = asked[0]["named"][0]["key"].clone();
        let changed = changed.expect("the reservation was applied");
        assert!(changed.iter().any(|key| json!(key) == named), "{asked:?}");
        let (made, start) = day.makes(&wrap);
        let CallAnswer::Done { output: made, .. } = made else {
            panic!("{made:?}")
        };
        let checkpoint = json!(decode::<pack_notes::forms::Created>(&made).note);

        let held = job("the fourth job", 5);
        day.waits_for_room(&held);
        for n in 0..3 {
            let more = local(&format!("one more message {n}"), 1);
            assert_eq!(day.reserves(more).err().unwrap(), "gate.meter_no_room");
        }
        day.passes(5);

        let checks = [
            ("brief", "tasks.brief", json!({"task":task,"revision":0})),
            ("partial", "memory.read_document", partial),
            ("checkpoint", "memory.read_document", checkpoint),
        ];
        let saved = |day: &Day| {
            let order = day.company.read(&held);
            let mut state = json!({"order":order["order"],"placements":order["placements"]});
            for (name, verb, args) in &checks {
                state[*name] = output(day.call_as(&lead, &desk, verb, args.clone()));
            }
            state
        };
        let before = saved(&day);
        assert!(
            before["checkpoint"]
                .to_string()
                .contains("rows five to nine")
        );
        let nothing_more = |day: &Day| {
            assert_eq!(day.balance(&line), (60, 40));
            assert_eq!(day.turns(&room, 32)["turns"], json!([]));
            let read = day.by(&lead, "gpu.result.read", json!({"order": held}));
            shows!(read, {"result": null, "report": null, "costs": []});
            assert_eq!((words(day), day.tells()), ((1, 1), (3, 3)));
            assert_eq!(day.unit.launches().len(), 3);
        };
        nothing_more(&day);
        assert_eq!(day.reviews(), asked);

        day.company.home.reopen();
        day.waits_for_room(&held);
        assert_eq!(
            (day.reviews(), saved(&day)),
            (asked.clone(), before.clone())
        );

        day.confirm_the_open_ask();
        day.passes(5);
        day.waits_for_room(&held);
        assert_eq!(day.reviews(), Vec::<Value>::new());
        day.company.home.reopen();
        day.waits_for_room(&held);
        assert_eq!((day.reviews(), saved(&day)), (vec![], before.clone()));
        nothing_more(&day);

        for (_, verb, args) in &checks {
            let refused = day.call_as(&rival, &desk, verb, args.clone());
            assert_eq!(word(&refused), "grant.missing_power", "{verb}");
        }
        day.refused_each(
            &rival,
            json!([
                ["gpu.order.status", {"order": held}, "gpu.report_denied"],
                ["gpu.order.read", {"order": held}, "gpu.no_such_order"]
            ]),
        );

        day.measured(&wrap, start, 2500, "the wrap is over");
        assert_eq!(day.balance(&line), (55, 43));
        day.cap(120);
        day.running(&held);
        day.passes(5);
        assert_eq!(
            (day.unit.launches().len(), day.balance(&line)),
            (4, (60, 43))
        );
        assert_eq!((day.reviews(), saved(&day)), (vec![], before));
    });
}

#[test]
fn stop_without_erasing_cost() {
    in_a_home_of_its_own(module_path!(), "stop_without_erasing_cost", |_| {
        let mut day = Day::open();
        let (lead, rival) = (day.team.lead.clone(), day.rival.lead.clone());
        let line = day.line.clone();
        let signs = |day: &Day, revision: u64, replaces: Value, of_lead: u64| {
            let limits = [
                day.limit(None, 200),
                day.limit(Some(&lead), of_lead),
                day.limit(Some(&rival), 200),
            ];
            let signed = json!({
                "source": "caps", "place": day.place, "revision": revision, "replaces": replaces,
                "words": "The limits of the unit.", "spoken_at": day.machine.now(),
                "limits": limits,
            });
            day.owner("budget.limits.change", signed)["signed"]["act"].take()
        };
        let limits = signs(&day, 1, Value::Null, 8);
        let (plan, grant) = day.credit("plan.seconds", 600);
        let lost = day.loses(day.asks("the lost call", "plan", &plan, 30).seated());
        let (_, stopped) = day.detached(&day.team, "the first build");
        let attempt = day.running(&stopped);
        let (_, saved) = day.detached(&day.team, "the saved build");
        day.waits_for_room(&saved);

        day.cap(5);
        day.caps(&plan, 10);
        day.wakes("paused");
        let unit = day.unit.clone();
        let stops = day.at_the_issuer(move |_, _| unit.stops(attempt));
        assert!(stops > 0, "stopped by the next tick");
        assert_eq!((day.balance(&line), day.balance(&plan)), ((8, 0), (30, 0)));
        let barred = |day: &Day| {
            let new = day.notes(&format!("new work at {}", day.machine.now()), &plan, 1);
            day.reserves(new).err()
        };
        assert_eq!(barred(&day).unwrap(), "gate.meter_no_room");
        assert_eq!(day.reviews().len(), 2, "one for each line");
        let idle = |day: &Day| {
            day.passes(4);
            assert_eq!(day.unit.launches().len(), 1);
            assert_eq!(day.company.read(&saved)["attempts"], json!([]));
        };

        day.cap(200);
        idle(&day);
        assert_eq!(day.reach(&stopped, "Stopping"), attempt);
        shows!(day.status(&lead, &stopped), {"phase": "Stopping"});
        assert_eq!(day.balance(&line), (8, 0));
        day.ended(attempt, Cause::Stopped, None, 1_500);
        day.reach(&stopped, "Ended");
        day.comes_to(&line, (0, 2));
        idle(&day);
        day.wakes("resumed");
        idle(&day);
        day.waits_for_room(&saved);

        signs(&day, 2, limits, 10);
        let next = day.running(&saved);
        day.company.home.reopen();
        day.passes(4);
        assert_eq!(day.unit.launches().len(), 2);
        assert_eq!(day.balance(&line), (8, 2));
        let [old, new] = [attempt, next].map(|attempt| day.record(attempt).admission.lease);
        assert_ne!(old.hold, new.hold);
        day.finish(next, 0, 900);
        day.comes_to(&line, (0, 3));

        assert_eq!(barred(&day).unwrap(), "gate.meter_no_room");
        day.caps(&plan, 45);
        let mut paid = day.notes("a call that never left", &plan, 15);
        let early = day.reserves(paid.clone()).unwrap();
        let unsent = End::NotSent {
            evidence: id("it never left"),
        };
        let returned = day.ends(&early, &unsent).unwrap();
        assert_eq!(day.balance(&plan), (30, 0));
        paid.effect = id("the same call, made again");
        let later = day.reserves(paid).unwrap();
        let [first, second] = [&early, &later].map(|funded| &funded.admission.lease);
        assert_eq!((first.hold, first.take), (second.hold, 0));
        assert_eq!(second.take, 1);
        assert_eq!(day.ends(&early, &unsent).unwrap().id, returned.id);
        assert_eq!(day.balance(&plan), (45, 0));
        assert_eq!(day.record(later.paid.effect).stage, Stage::Held);
        assert_eq!(day.record(lost.paid.effect).stage, Stage::Unknown);
        assert_eq!(day.reviews().len(), 2, "no second ask in the period");
        day.take_back(&grant);
        day.ends(&lost, &bill("the late bill", 28)).unwrap();
        assert_eq!(day.balance(&plan), (15, 28));

        day.carries(&day.team.room, &rival, &[]);
        let mut spent = 3;
        let runs = |day: &Day, label: &str| {
            let (_, order) = day.detached(&day.rival, label);
            let attempt = day.running(&order);
            (order, attempt)
        };
        for (label, cause, exit, ran_ms) in [
            ("a cancelled build", Cause::Stopped, None, 2_500),
            ("a build out of time", Cause::Cutoff, None, 8_000),
            ("a failed build", Cause::Exited, Some(1), 1_100),
        ] {
            let (order, attempt) = runs(&day, label);
            if cause == Cause::Stopped {
                let cancel = json!({"order": order, "why": "gpu.cancelled", "key": null});
                day.by(&rival, "gpu.order.cancel", cancel);
                day.until("the stop", || (day.unit.stops(attempt) > 0).then_some(()));
            }
            day.ended(attempt, cause, exit, ran_ms);
            let seconds = ran_ms.div_ceil(1_000);
            spent += seconds;
            day.comes_to(&line, (0, spent));
            let cost = day.until("its cost", || {
                let seen = day.by(&rival, "gpu.result.read", json!({"order": order}));
                seen["costs"].as_array().unwrap().first().cloned()
            });
            shows!(cost, {"seconds": seconds, "cash": 0});
        }

        let (gone, attempt) = runs(&day, "a build on a lost machine");
        day.unit.show(attempt, Observation::Unknown);
        day.reach(&gone, "Unconfirmed");
        let first_try = json!({"order": gone, "n": 1});
        let early = day.owner_refused("gpu.attempt.write_off", first_try.clone());
        assert_eq!(early, "gpu.write_off_too_early");
        day.machine.later(3_600_000);
        day.owner("gpu.attempt.write_off", first_try);
        let given_up = json!({"GivenUp": {"why": "gpu.written_off"}});
        shows!(day.company.read(&gone), {"state": {"state": given_up}});
        day.passes(4);
        assert_eq!(day.balance(&line), (8, spent));
        day.ended(attempt, Cause::Exited, Some(0), 3_000);
        spent += 3;
        day.comes_to(&line, (0, spent));

        let (_, attempt) = runs(&day, "a build whose lead lost his Grant");
        day.take_back(&day.rival.grant);
        day.finish(attempt, 0, 900);
        spent += 1;
        day.comes_to(&line, (0, spent));
        day.company.home.reopen();
        day.passes(4);
        assert_eq!(
            (day.balance(&line), day.balance(&plan)),
            ((0, spent), (15, 28))
        );

        let (rent, _) = day.credit("rent.credit", 1_000);
        let mut since = day.machine.now();
        for asks in [3, 4] {
            let until = since + 60_000;
            day.machine.at(since.max(day.machine.now()));
            let period = json!({
                "from": {"Int": since}, "until": {"Int": until},
                "cap": {"Int": 5}, "provider": {"Text": "own"},
            });
            let signed = json!({"key": PERIOD, "place": {"Item": rent}, "value": {"Map": period}});
            let signed = day.owner_act(&day.place, "setting.set", signed);
            let changed: Vec<RowKey> = read(&signed["receipt"]["changed"]);
            let row = changed
                .iter()
                .find(|key| key.table.as_str() == "setting.value");
            let row = row.expect("the signed period");
            let due = |label: &str| Paid {
                period: Some(row.clone()),
                ..day.notes(&format!("{label} {since}"), &rent, 5)
            };
            day.reserves(due("the rent")).unwrap();
            assert_eq!(day.reviews().len(), asks);
            for more in ["more", "still more"] {
                let refused = day.reserves(due(more)).err().unwrap();
                assert_eq!(refused, "gate.meter_no_room");
            }
            assert_eq!(day.reviews().len(), asks);
            since = until;
        }
    });
}

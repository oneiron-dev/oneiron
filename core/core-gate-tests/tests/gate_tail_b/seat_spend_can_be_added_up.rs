//! `line.spend`: the entries of a metered line and their sums, as the Owner reads all of them and another person their
//! own, with what is left under each limit where the reader sees enough to know it. A later correction is an entry of
//! its own, and it holds the line until the Owner accepts it.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_checkin::classes::OUTBOUND_SEND;
use core_decls::setting::SlotValue;
use core_decls::setting::{CompareRule, KeyDecl, Loss, PlaceKind, Value};
use core_gate::core_body::part_a::setting::SET;
use core_gate::core_body::part_b::line::*;
use core_gate::core_body::part_b::vault::ReceiptsCursor;
use core_gate::effect::{LookUp, OutsidePort, SendOutcome};
use core_gate::meter::*;
use core_gate::{CallAnswer, CallReq, Ports, Receipt, ReceiptId};
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, LineSpec, Unit, UnitClass};
use core_machine::MachineId;
use core_pack_api::{ActInput, MoneyOut, PayerLine, PortCall, PortDecl, PortOperation, SigningAct};
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{Batch, Draft, RowKey, View};
use core_setting::SettingPlace;
use laboratory::*;
use std::sync::Arc;

const BILL: Name = Name::new("bill");
const BUY: Name = Name::new("bill.buy");
const PLAN: Name = Name::new("bill.plan");
const POLICY: Name = Name::new("bill.policy");
const WINDOW: Name = Name::new("bill.window");
const WIRE: Name = Name::new("bill.wire");
const SEND: Name = Name::new("bill.wire.send");
const UNIT: Name = Name::new("bill.seconds");
/// The period every limit of the plan is for.
const FROM: Moment = Moment(1_000);
const UNTIL: Moment = Moment(100_000);

struct Nowhere;

impl OutsidePort for Nowhere {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        SendOutcome::Unknown
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

/// [`BUY`] pays from a line, and sends what is asked under the name "unknown" to nobody who answers; [`PLAN`] keeps
/// the bytes of the policy.
fn bill() -> Pack {
    let mut d = declared(BILL, &[]);
    let mut send = PortOperation::new(SEND, core_pack_api::Reach::EffectOutside, BILL, BILL);
    send.look_up = true;
    send.safe_to_repeat = true;
    d.ports_offered = vec![PortDecl::new(WIRE, BILL, BILL).with(send)];
    let mut buy = writes(&BILL, &BUY).calling(WIRE, SEND);
    buy.access = core_pack_api::Access::Write {
        class: OUTBOUND_SEND,
        undo: core_pack_api::Undo::OneWay,
    };
    buy.losses = vec![Loss::MoneyLeaving];
    buy.money = Some(MoneyOut {
        quote: core_pack_api::Quote::Input { unit: UNIT },
        payer: PayerLine::Input,
    });
    d.verbs = vec![buy, writes(&BILL, &PLAN)];
    d.kinds = vec![table(&POLICY)];
    let (empty, rule) = (Value::Map(Default::default()), CompareRule::NotComparable);
    let window = KeyDecl::new(WINDOW, empty.clone(), empty, rule);
    d.keys = vec![window.at(&[PlaceKind::Item]).risky()];
    pack_of(d, |run| {
        let mut answer = says(&());
        let args = decode::<ActInput>(run.input).args;
        if *run.verb == PLAN {
            let row = Draft::new(item(&POLICY), POLICY, run.cx.place, args);
            answer.batch = Batch::new().put(row);
        } else if args == b"unknown" {
            let send = PortCall::new(WIRE, SEND);
            run.core.call_port(&send, &args, None).journalled()?;
        }
        Ok(answer)
    })
}

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn facet(label: &str) -> Place {
    Place {
        facet: Axis::One(id(label)),
        ..home()
    }
}

struct Desk {
    lab: Lab,
    line: LineId,
    policy: Id,
    lead: Device,
}

impl Desk {
    fn new(class: UnitClass) -> Desk {
        let ports = || Ports {
            outside: [(WIRE, Arc::new(Nowhere) as Arc<_>)].into(),
            ..Ports::default()
        };
        let mut lab = Lab::open_on(Rooting::Rooted, vec![bill()], Arc::new(ports));
        let owner = lab.owner;
        // The plan as the pack that keeps budgets writes it: one limit, one window.
        let signed = SigningAct {
            act: id("authority"),
            who: core_decls::grant::Holder::person(owner),
            at: FROM,
        };
        let (any, anyone) = (None::<&str>, None::<Id>);
        let line = ("recording", owner.0, class, UNIT);
        let scope = (line, home(), any, anyone, anyone, any, any);
        let windows = vec![("morning", FROM, UNTIL, 30u64)];
        let price = Some((1_000u64, 1u64));
        let (names, by, zone) = (Vec::<String>::new(), id("permission"), "UTC");
        let limit = (
            scope,
            names,
            owner.0,
            2u8,
            FROM,
            UNTIL,
            zone,
            windows,
            30u64,
            price,
            Some(5u32),
            by,
        );
        let change = (
            "plan",
            home(),
            3u64,
            None::<Id>,
            "policy",
            FROM,
            vec![limit],
        );
        let plan = vec![(signed, change)];
        done(lab.call_at(OWNER, PLAN, &plan, home()));
        let policy = lab.rows().get(&item(&POLICY)).unwrap().version();
        let spec = LineSpec {
            payer: owner.0,
            unit: Unit::new(class, UNIT),
            place: home(),
            issuer: Some(lab.machine()),
        };
        let line = lab.read(OWNER, OPEN, &spec);
        let lead = lab.let_in("Bob", &[]);
        lab.give_at(lead.holder(), &[BUY, SPEND], home());
        Desk {
            lab,
            line,
            policy,
            lead,
        }
    }

    fn limit(&self, scope: Scope, cap: u64) -> Restriction {
        Restriction {
            scope,
            row: item(&POLICY),
            version: self.policy,
            cap,
        }
    }

    /// An order of the Owner's for himself or for the lead, and its quote: the provider's limit 30, the account's 25.
    fn order(&mut self, action: &str, amount: u64, lead: bool) -> (CallReq, Quote) {
        let person = if lead {
            self.lead.person
        } else {
            self.lab.owner
        };
        let input = ActInput {
            payer: Some(self.line.0),
            amount: Some(amount),
            args: action.as_bytes().to_vec(),
            ..ActInput::default()
        };
        let mut req = self.lab.request(BUY, input.encode(), home());
        req.for_whom = lead.then(|| core_decls::grant::Holder::person(person));
        let line = core_line::read_line(&self.lab.rows(), &self.line).unwrap();
        let cash = line.unit.class == UnitClass::Cash;
        let hold = HoldRequest {
            line: self.line,
            amount,
            unit: line.unit,
            held_for: HeldFor::Act(req.call.0),
        };
        let job = Mode::Job {
            maximum_ms: amount * 1_000,
            slots: 5,
        };
        let quote = Quote {
            request: IssuerRequest {
                issuer: self.lab.machine(),
                generation: 1,
                hold,
            },
            effect: id(action),
            client: MachineId(id("client")),
            person: person.0,
            provider: "recording".into(),
            account: "shared".into(),
            parents: vec![id("team"), id("root")],
            mode: if cash { Mode::Measured } else { job },
            quantum_ms: 1_000,
            units: 1,
            restrictions: vec![
                self.limit(Scope::Provider, 30),
                self.limit(Scope::Account, 25),
            ],
        };
        (req, quote)
    }

    fn try_reserve(&mut self, order: &(CallReq, Quote)) -> Result<Admission, Name> {
        let t = self.lab.next();
        let mut req = order.0.clone();
        req.presented = self.lab.proof(OWNER, req.call, t);
        let reserved = self.lab.gate.reserve_metered(&req, &order.1, t);
        reserved.map_err(|refusal| refusal.word)
    }

    fn run(&mut self, order: (CallReq, Quote), lease: &Admission) -> CallAnswer {
        let (mut req, quote) = order;
        let t = self.lab.next();
        req.presented = self.lab.proof(OWNER, req.call, t);
        self.lab.gate.call_metered(req, &quote, lease, t)
    }

    fn reserve(&mut self, action: &str, amount: u64, lead: bool) -> Admission {
        let order = self.order(action, amount, lead);
        self.try_reserve(&order).unwrap()
    }

    fn start(&mut self, action: &str, amount: u64) -> Admission {
        let order = self.order(action, amount, false);
        let lease = self.try_reserve(&order).unwrap();
        done(self.run(order, &lease));
        lease
    }

    fn finish(&mut self, of: &Admission, end: &End) -> Receipt {
        let t = self.lab.next();
        self.lab.gate.finish_metered(&of.lease, end, t).unwrap()
    }

    fn reconcile(&mut self, of: &Admission, report: &Reconciliation) -> Result<Receipt, Name> {
        let t = self.lab.next();
        let written = self.lab.gate.reconcile_metered(&of.lease, report, t);
        written.map_err(|refusal| refusal.word)
    }

    fn stage(&mut self, of: &Admission) -> Stage {
        let t = self.lab.next();
        let reading = self.lab.gate.read_metered(of.lease.effect, t);
        reading.unwrap().unwrap().stage
    }

    fn ask(&self) -> SpendAsk {
        SpendAsk {
            line: self.line,
            from: FROM,
            to: UNTIL,
            under: None,
            after: None,
            size: 500,
        }
    }

    fn page(&mut self, lead: bool, ask: &SpendAsk) -> SpendPage {
        self.page_at(lead, ask, home())
    }

    fn page_at(&mut self, lead: bool, ask: &SpendAsk, place: Place) -> SpendPage {
        let who = lead.then_some(&self.lead);
        decode(&done(self.lab.call_at(who, SPEND, ask, place)).0)
    }

    fn not_read(&mut self, lead: bool, ask: &SpendAsk) -> Name {
        let who = lead.then_some(&self.lead);
        refused(self.lab.call_at(who, SPEND, ask, home())).word
    }
}

fn excess(evidence: &str, reported: u64) -> Reconciliation {
    Reconciliation::Excess {
        evidence: id(evidence),
        reported,
    }
}

fn not_sent(evidence: &str) -> End {
    End::NotSent {
        evidence: id(evidence),
    }
}

fn entry(page: &SpendPage, id: ReceiptId) -> &SpendEntry {
    page.entries.iter().find(|e| e.receipt == id).unwrap()
}

fn total<'a>(page: &'a SpendPage, group: &Group) -> &'a SpendTotal {
    page.totals.iter().find(|t| &t.group == group).unwrap()
}

fn provider() -> Group {
    Group::Provider("recording".into())
}

fn cursor(e: &SpendEntry) -> Option<ReceiptsCursor> {
    let (at, receipt) = (e.at, e.receipt);
    Some(ReceiptsCursor { at, receipt })
}

#[test]
fn scoped_totals_match_receipts() {
    let mut desk = Desk::new(UnitClass::Credit);
    let leads = desk.reserve("the lead's", 6, true);
    let owners = desk.start("the Owner's", 4);
    desk.finish(&leads, &not_sent("never left"));
    let began = Moment(desk.lab.clock);
    let measured = End::Measured {
        evidence: id("measured"),
        start: began,
        empty: Moment(began.0 + 1_200),
    };
    desk.lab.later(2_000);
    let paid = desk.finish(&owners, &measured);
    let ask = desk.ask();
    let all = desk.page(false, &ask);
    assert_eq!((all.entries.len(), entry(&all, paid.id).charged), (5, 2));
    for t in &all.totals {
        let of_group = all.entries.iter().filter(|e| match &t.group {
            Group::Line | Group::Provider(_) | Group::Account { .. } => true,
            Group::Person(person) => *person == e.person,
            Group::Job(job) => *job == e.held_for.id(),
        });
        let sums = of_group.fold((0, 0), |s, e| (s.0 + e.charged, s.1 + e.returned));
        assert_eq!(
            (t.actual, t.returned, t.exposure, t.slots),
            (sums.0, sums.1, 0, 0)
        );
    }
    // The lead reads their own, with no parents, and not what is left of a line they do not see whole.
    let own = desk.page(true, &ask);
    assert_eq!(own.entries.len(), 2);
    assert!(
        own.entries
            .iter()
            .all(|e| e.person == desk.lead.person.0 && e.parents.is_empty())
    );
    assert_eq!(
        (own.entries[1].returned, own.totals[0].remaining),
        (6, None)
    );
    let under = |grant| SpendAsk {
        under: Some(grant),
        ..desk.ask()
    };
    let [by_own, by_others] = [
        own.entries[0].under[0],
        entry(&all, owners.receipt).under[0],
    ]
    .map(under);
    assert_eq!(desk.page(true, &by_own), own);
    let filtered = desk.page(false, &by_own);
    assert_eq!(filtered.entries.len(), 2);
    assert!(filtered.totals.iter().all(|t| t.remaining.is_none()));
    assert!(desk.page(true, &by_others).entries.is_empty());

    // A cursor of an entry that is not shown is none.
    let wrong: [SpendAsk; 4] = [
        SpendAsk {
            after: cursor(entry(&all, owners.receipt)),
            ..desk.ask()
        },
        SpendAsk {
            size: 501,
            ..desk.ask()
        },
        SpendAsk {
            size: 0,
            ..desk.ask()
        },
        SpendAsk {
            from: UNTIL,
            ..desk.ask()
        },
    ];
    for ask in &wrong {
        assert_eq!(
            desk.not_read(true, ask).as_str(),
            "gate.verb_input_unreadable"
        );
    }
    let missing = SpendAsk {
        line: LineId(id("no line")),
        ..desk.ask()
    };
    assert_eq!(desk.not_read(true, &missing).as_str(), "gate.row_missing");
}

/// Page after page, each entry once in the order of time and then of its id, and each page with the whole totals.
#[test]
fn pages_order_by_time_and_id() {
    let mut desk = Desk::new(UnitClass::Credit);
    let a = desk.reserve("one", 4, false);
    desk.reserve("two", 3, true);
    desk.finish(&a, &not_sent("never left"));
    let mut ask = desk.ask();
    let all = desk.page(false, &ask);
    assert!(all.entries.is_sorted_by_key(|e| (e.at, e.receipt)));
    ask.size = 1;
    let mut seen = Vec::new();
    loop {
        let page = desk.page(false, &ask);
        assert_eq!(page.totals, all.totals);
        seen.extend(page.entries);
        ask.after = page.next;
        if ask.after.is_none() {
            break;
        }
    }
    assert_eq!(seen, all.entries);
}

/// What is left is under the cap of each limit, less what is spent and what is still held; an effect whose end nobody
/// knows holds its amount and its place.
#[test]
fn actual_exposure_slots_and_room() {
    let mut desk = Desk::new(UnitClass::Credit);
    let cap = SlotValue {
        key: core_line::KEY_CAP,
        place: core_line::cap_place(&desk.line),
        value: Value::Int(40),
    };
    desk.lab.owner(SET, &cap);
    let mut order = desk.order("unknown", 5, true);
    order.1.mode = Mode::Turn {
        until: Moment(desk.lab.clock + 5_000),
        slots: 5,
    };
    let of_lead = Scope::Person(desk.lead.person.0);
    order.1.restrictions.push(desk.limit(of_lead, 12));
    let lease = desk.try_reserve(&order).unwrap();
    done(desk.run(order, &lease));
    desk.lab.tick();
    assert_eq!(desk.stage(&lease), Stage::Unknown);
    desk.reserve("held", 3, false);
    let ask = desk.ask();
    let page = desk.page(false, &ask);
    let line = total(&page, &Group::Line);
    assert_eq!(
        (line.exposure, line.slots, line.remaining),
        (8, 2, Some(32))
    );
    assert_eq!(total(&page, &provider()).remaining, Some(22));
    let person = Group::Person(desk.lead.person.0);
    assert_eq!(total(&page, &person).remaining, Some(7));
    let e = entry(&page, lease.receipt);
    assert_eq!((e.policy, e.policy_revision), (id("authority"), 3));
    assert_eq!(
        (e.period.as_str(), &e.operation),
        ("morning", &SpendOperation::Turn(e.effect))
    );
    let own = desk.page(true, &ask);
    assert_eq!(total(&own, &Group::Line).remaining, None);
    assert_eq!(total(&own, &person).remaining, Some(7));
}

/// A person whose Grants reach two facets reads what is left of their own limit only where they see all of it.
#[test]
fn filtered_grant_and_narrow_place_clear_person_remaining() {
    let mut desk = Desk::new(UnitClass::Credit);
    let ann = desk.lab.let_in("Ann of two facets", &[]);
    let places = [facet("one"), facet("two")];
    for (powers, place) in [
        (vec![SPEND], home()),
        (vec![BUY, SPEND], places[0]),
        (vec![BUY, SPEND], places[1]),
    ] {
        let reach = Reach::At(place);
        let powers = powers.into_iter().collect();
        let mut give = Give::new(ann.holder(), None, powers, reach, GrantKind::Ordinary);
        give.line_maxima = [(desk.line.0, 20)].into();
        desk.lab
            .owner(core_gate::core_body::part_b::grant::GIVE, &give);
    }
    let person = Group::Person(ann.person.0);
    let order_at = |desk: &mut Desk, action: &str, amount, place| {
        let mut order = desk.order(action, amount, false);
        order.0.place = place;
        order.0.for_whom = Some(ann.holder());
        order.1.person = ann.person.0;
        let limit = desk.limit(Scope::Person(ann.person.0), 12);
        order.1.restrictions.push(limit);
        desk.try_reserve(&order)
    };
    let first = order_at(&mut desk, "at one", 4, places[0]).unwrap();
    let second = order_at(&mut desk, "at two", 5, places[1]).unwrap();
    let ask = desk.ask();
    let read = |desk: &mut Desk, ask: &SpendAsk, place| -> SpendPage {
        decode(&done(desk.lab.call_at(&ann, SPEND, ask, place)).0)
    };
    let whole = read(&mut desk, &ask, home());
    assert_eq!(whole.entries.len(), 2);
    assert_eq!(total(&whole, &person).remaining, Some(3));
    let [one, two] = [&first, &second].map(|a| entry(&whole, a.receipt).under[0]);
    assert_ne!(one, two);
    let by_grant = SpendAsk {
        under: Some(two),
        ..desk.ask()
    };
    for page in [
        read(&mut desk, &by_grant, home()),
        read(&mut desk, &ask, places[1]),
    ] {
        assert_eq!(page.entries.len(), 1);
        assert_eq!(total(&page, &person).remaining, None);
    }
    let over = order_at(&mut desk, "over", 4, places[1]);
    assert_eq!(over.unwrap_err().as_str(), "gate.meter_no_room");
}

/// Work done further down is in a person's own tree only where its order says so, and what is left of the tree is not
/// told to one who does not see all that was spent in it.
#[test]
fn only_an_explicit_tree_includes_a_descendant() {
    let mut desk = Desk::new(UnitClass::Credit);
    let lead = desk.lead.person.0;
    let below = |desk: &mut Desk, action: &str, amount, in_tree: bool| {
        let mut order = desk.order(action, amount, false);
        order.1.parents = vec![id("team"), lead, id("root")];
        if in_tree {
            let limit = desk.limit(Scope::Tree(lead), 9);
            order.1.restrictions.push(limit);
        }
        desk.try_reserve(&order)
    };
    let hidden = below(&mut desk, "not said", 2, false).unwrap();
    let shown = below(&mut desk, "said", 4, true).unwrap();
    let ask = desk.ask();
    let owner = desk.page(false, &ask);
    assert_eq!(owner.entries.len(), 2);
    let page = desk.page(true, &ask);
    assert_eq!(page.entries.len(), 1);
    let e = entry(&page, shown.receipt);
    assert_eq!((&e.parents, e.under.len()), (&vec![id("team"), lead], 0));
    assert!(page.totals.iter().all(|t| t.remaining.is_none()));
    let after_hidden = SpendAsk {
        after: cursor(entry(&owner, hidden.receipt)),
        ..desk.ask()
    };
    assert_eq!(
        desk.not_read(true, &after_hidden).as_str(),
        "gate.verb_input_unreadable"
    );
    let over = below(&mut desk, "over the tree", 4, true);
    assert_eq!(over.unwrap_err().as_str(), "gate.meter_no_room");
}

/// A bill that comes in above what was held: the first charge stays, the rest is an entry of its own, once, and nothing
/// more is reserved or begun until the Owner accepts it.
#[test]
fn evidence_survives_text_removal() {
    const NO_ROOM: &str = "gate.meter_no_room";
    const CONFLICT: &str = "gate.meter_conflict";
    for class in [UnitClass::Credit, UnitClass::Cash] {
        let mut desk = Desk::new(class);
        let a = desk.start("unknown", 5);
        let b = desk.start("other", 5);
        let queued = desk.order("queued", 1, false);
        let lease = desk.try_reserve(&queued).unwrap();
        desk.lab.tick();
        let report = excess("the bill", 8);
        let adjusted = desk.reconcile(&a, &report).unwrap();
        assert_eq!(
            desk.reconcile(&b, &report),
            Err(Name::new(CONFLICT)),
            "one bill, one order"
        );
        assert_eq!(
            desk.reconcile(&b, &excess("no excess", 4)),
            Err(Name::new("gate.meter_invalid_end"))
        );

        // Nor is a receipt of this vault's own a bill.
        let own = Reconciliation::Excess {
            evidence: a.receipt.0,
            reported: 8,
        };
        assert_eq!(desk.reconcile(&a, &own), Err(Name::new(CONFLICT)));

        let started = refused(desk.run(queued, &lease));
        assert_eq!(started.word.as_str(), NO_ROOM);
        let more = desk.order("more", 1, false);
        assert_eq!(desk.try_reserve(&more), Err(Name::new(NO_ROOM)));

        desk.lab = desk.lab.reopen();
        assert_eq!(desk.reconcile(&a, &report).unwrap(), adjusted, "told again");
        assert_eq!(desk.stage(&a), Stage::Settled);
        let ask = desk.ask();
        let page = desk.page(false, &ask);
        let correction = entry(&page, adjusted.id);
        let first = entry(&page, correction.corrects.unwrap());
        assert_eq!(
            (first.charged, first.reported, correction.charged),
            (5, Some(8), 3)
        );
        assert_eq!(correction.transition, Transition::Adjusted);
        assert!(page.totals[0].suspended && page.totals[0].actual == 8);
        let cash = (class == UnitClass::Cash).then_some(8);
        assert_eq!(page.totals[0].cash.filter(|c| *c > 0), cash);

        let accept = |adjustment| Reconciliation::Resolve {
            adjustment,
            evidence: id("the Owner accepts"),
        };
        assert_eq!(
            desk.reconcile(&a, &accept(a.receipt)),
            Err(Name::new(CONFLICT))
        );
        let accepted = desk.reconcile(&a, &accept(adjusted.id)).unwrap();
        assert_eq!(desk.reconcile(&a, &accept(adjusted.id)).unwrap(), accepted);
        let page = desk.page(false, &ask);
        assert_eq!(entry(&page, accepted.id).transition, Transition::Resolved);
        assert!(!page.totals[0].suspended && page.totals[0].actual == 8);
        desk.try_reserve(&more).unwrap();
    }
}

/// A window the Owner signs as a Setting of the line: a use that was corrected stays in the window it was booked in.
#[test]
fn adjusted_use_stays_in_the_issuers_signed_window() {
    let mut desk = Desk::new(UnitClass::Credit);
    let place = SettingPlace::Item(desk.line.0);
    let until = desk.lab.clock + 50_000;
    let window = [
        ("from", Value::Int(FROM.0 as i64)),
        ("until", Value::Int(until as i64)),
        ("cap", Value::Int(10)),
        ("provider", Value::Text("recording".into())),
    ];
    let window = window.map(|(name, value)| (name.to_string(), value));
    let slot = SlotValue {
        key: WINDOW,
        place,
        value: Value::Map(window.into()),
    };
    desk.lab.owner(SET, &slot);
    let row: RowKey = core_setting::value_row_key(&WINDOW, &place);
    let limit = Restriction {
        scope: Scope::Provider,
        version: desk.lab.rows().get(&row).unwrap().version(),
        row,
        cap: 10,
    };
    let order = |desk: &mut Desk, action: &str, amount| {
        let mut order = desk.order(action, amount, false);
        order.1.restrictions = vec![limit.clone()];
        desk.try_reserve(&order)
    };
    let a = order(&mut desk, "first", 4).unwrap();
    let adjusted = desk.reconcile(&a, &excess("the bill", 7)).unwrap();
    assert!(order(&mut desk, "while it waits", 1).is_err());
    let accept = Reconciliation::Resolve {
        adjustment: adjusted.id,
        evidence: id("the Owner accepts"),
    };
    desk.reconcile(&a, &accept).unwrap();
    assert!(order(&mut desk, "above the room", 4).is_err());
    order(&mut desk, "fills it", 3).unwrap();
    let ask = SpendAsk {
        to: Moment(until),
        ..desk.ask()
    };
    let page = desk.page(false, &ask);
    let of_provider = total(&page, &provider());
    assert_eq!((of_provider.actual, of_provider.exposure), (7, 3));
    assert_eq!(of_provider.remaining, Some(0));
}

//! Rental history and cooldowns through the pack's own verbs.
use crate::laboratory::{
    BOX as RENTAL, Backend, STAND_IN as PROVIDER, bytes, end as ended, facts, frame, id, named,
    order_of, passes, pin as workload_pin, rent, serving, switch,
};
use crate::seats::{Seats, denied, place};
use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, CoreCalls, PortAnswer, PortCall};
use core_secret::KeyHandle;
use pack_gpu_jobs::fleet::boxes::{
    AccountSeen, BoxPage, BoxSeen, Cooldown, DISK_REFUSAL, EVIDENCE_TAG, Evidence, HISTORY,
    HOLD_MOST_MS, HistoryAsk, Loss, Operation, OperationError, REFUSAL, RefusalSeen, Refused,
    START_OUTAGE,
};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{self as gpu, jobs, kinds, ports, verbs, words};
use pack_notes as notes;
use pack_tasks as tasks;
use proofs_host::{Build, LineId, Vault, decode, done, refused};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

const LINE_DOWN: Name = Name::new("stand-in.line_down");
const HOUR: u64 = 3_600_000;

fn inside() -> Place {
    Place {
        facet: Axis::One(id("facet")),
        ..place()
    }
}

struct Rented {
    account: Id,
    /// `Err`: the provider cannot be asked.
    state: Result<RentState, Name>,
    term: Option<Moment>,
    evidence: Evidence,
}

#[derive(Default)]
struct Outside {
    /// One account can offer a machine. Others rent boxes without serving jobs.
    serves: Option<(Id, Id)>,
    drained_since: Option<Moment>,
    launches: Vec<Id>,
    ended: BTreeMap<Id, End>,
    boxes: BTreeMap<Id, Rented>,
    silent: Option<Id>,
    downs: Vec<Id>,
    /// The accounts it sweeps, whether it can read each whole, and what it shows there that nobody rented.
    sweeps: Vec<(Id, bool, Vec<ReportedBox>)>,
}

impl Outside {
    fn seen(&mut self, key: Id) -> &mut Rented {
        self.boxes.get_mut(&key).unwrap()
    }

    fn lose(&mut self, key: Id, state: RentState, at: Moment, loss: Option<Loss>) {
        let seen = self.seen(key);
        seen.state = Ok(state);
        if let Some(loss) = loss {
            seen.evidence.operations.push(operation(at, loss, "run-2"));
        }
    }

    fn facts(&self) -> ScopeFacts {
        let running = self
            .launches
            .iter()
            .filter(|key| !self.ended.contains_key(*key));
        ScopeFacts {
            threads_total: 64,
            threads_free: 64,
            memory_total_mib: 65_536,
            memory_free_mib: 65_536,
            running: running
                .map(|&key| RunningHere {
                    key,
                    cutoff_at: None,
                })
                .collect(),
            drained_since: self.drained_since,
            ..facts(self.serves.unwrap().1)
        }
    }
    fn tell(&self, core: &dyn CoreCalls, view: &dyn View) {
        let send = |entry, at, told: Vec<u8>| {
            let port = PortCall::new(ports::RENT, entry)
                .filled_by(gpu::PACK)
                .at(at);
            let reply = core.call_port(&port, &told, None);
            assert!(matches!(reply, PortAnswer::Answered(_)), "{reply:?}");
        };
        for &key in self.boxes.keys() {
            if Some(key) == self.silent {
                continue;
            }
            let row = view.get(&RowKey::by_id(RENTAL, key)).unwrap();
            let told = UpTold {
                key,
                sent: true,
                word: String::new(),
                not_confirmed: false,
            };
            send(ports::RENT_UP_TOLD, row.place, bytes(&told));
        }
        for &(account, whole, ref strange) in &self.sweeps {
            let mut boxes = strange.clone();
            for (key, seen) in &self.boxes {
                if account == seen.account
                    && let Ok(RentState::Up { resource, .. }) = &seen.state
                {
                    boxes.push(shown(resource, *key));
                }
            }
            let report = RentReport {
                account,
                whole,
                boxes,
            };
            send(ports::RENT_REPORT, place(), bytes(&report));
        }
    }
}

fn operation(at: Moment, loss: Loss, run: &str) -> Operation {
    Operation {
        at,
        loss,
        incarnation: Some(run.into()),
    }
}

fn shown(resource: &str, key: Id) -> ReportedBox {
    ReportedBox {
        resource: resource.into(),
        key_label: key_label(key),
        status: "RUNNING".into(),
    }
}

impl Backend for Arc<Mutex<Outside>> {
    fn hand_on(&self, view: &dyn View, core: &dyn CoreCalls) {
        self.lock().unwrap().tell(core, view);
    }
    fn answer(&self, op: &str, cx: &ActContext, data: &[u8]) -> Result<Vec<u8>, Refusal> {
        let mut p = self.lock().unwrap();
        Ok(match op {
            "describe" => bytes(&p.facts()),
            "launch" => {
                p.launches.push(decode::<ScopeLaunch>(data).key);
                bytes(&ScopeState::Running { cutoff_at: None })
            }
            "look_up" => {
                let key = decode::<ScopeKey>(data).key;
                bytes(&match p.ended.get(&key) {
                    Some(end) => ScopeState::Ended {
                        end: end.clone(),
                        outputs: vec![],
                    },
                    None if p.launches.contains(&key) => ScopeState::Running { cutoff_at: None },
                    None => ScopeState::NotKnown,
                })
            }
            "quote" => {
                let ask: RentQuoteAsk = decode(data);
                bytes(&RentTerms {
                    class: ask.class,
                    region: ask.region,
                    rate: 1,
                    startup_ms: 1_000,
                    teardown_ms: 1_000,
                    rounding_ms: 1_000,
                    provider_ends_box: true,
                    quoted_at: cx.at,
                    kept_disk_rate: None,
                })
            }
            "up" => {
                let RentUp { key, account, .. } = decode(data);
                let up = RentState::Up {
                    resource: format!("box-{}", p.boxes.len()),
                    rate: 1,
                    machine: p.serves.filter(|(of, _)| *of == account).map(|(_, m)| m),
                };
                let made = Rented {
                    account,
                    state: Ok(up),
                    term: None,
                    // The resource had an earlier run, under the same name.
                    evidence: Evidence {
                        incarnation: "run-2".into(),
                        operations: vec![operation(cx.at, Loss::Preemption, "run-1")],
                    },
                };
                p.boxes.insert(key, made);
                bytes(&RentState::Asked)
            }
            "box" => {
                let seen = p.seen(decode::<RentLookUp>(data).key);
                let state = seen
                    .state
                    .as_ref()
                    .map_err(|word| Refusal::new(word.clone(), "no answer from there"))?;
                let mut reply = bytes(state);
                if let Some(ends_at) = seen.term {
                    reply.extend(bytes(&(true, 1u64, ends_at)));
                }
                reply.extend_from_slice(EVIDENCE_TAG);
                reply.extend(bytes(&seen.evidence));
                reply
            }
            "down" => {
                let key = decode::<RentDown>(data).key;
                let gone = RentState::Gone { billed_ms: Some(1) };
                p.downs.push(key);
                p.seen(key).state = Ok(gone.clone());
                bytes(&gone)
            }
            _ => panic!("unexpected call {op}"),
        })
    }
}
fn open() -> (Vault, Arc<Mutex<Outside>>, LineId, [Id; 2]) {
    let outside = Arc::new(Mutex::new(Outside::default()));
    let ops = [
        "tell", "describe", "look_up", "launch", "quote", "up", "box", "down",
    ];
    let (stand_in, body) = named(PROVIDER, outside.clone(), &ops, &[LINE_DOWN]);
    let build = Build::default()
        .with_pack(tasks::declaration(), tasks::body())
        .with_pack(notes::declaration(), notes::body())
        .with_pack(gpu::declaration(), gpu::body())
        .with_pack(stand_in.clone(), body);
    let mut v = Vault::open(build);
    v.install(&tasks::declaration());
    v.install(&notes::declaration());
    v.install(&gpu::declaration());
    v.install(&stand_in);
    v.never_ask_for_reversible_work();
    let line = rent::line(&mut v, place(), 10_000_000);
    let accounts = [id("near"), id("far")];
    rent::accounts(&mut v, &[line], &accounts);
    (v, outside, line, accounts)
}

fn pin(v: &mut Vault) -> Id {
    let workload = WorkloadPin {
        request: Request {
            threads: 1,
            ..Default::default()
        },
        outputs: vec!["result".into()],
        retry_safe: false,
        ..workload_pin("train")
    };
    let pinned: WorkloadRef = v.owner(verbs::WORKLOAD_PIN, &workload, place());
    pinned.workload
}

fn order(v: &mut Vault, workload: Id, rent_from: Option<LineId>) -> Id {
    let args = PlaceArgs {
        cutoff_ms: rent_from.map(|_| 600_000),
        rent_from: rent_from.map(|line| line.0),
        ..order_of(workload)
    };
    let placed: OrderOutcome = v.owner(verbs::ORDER_PLACE, &args, place());
    placed.order
}

fn read(v: &mut Vault, order: Id) -> OrderSeen {
    v.owner(verbs::ORDER_READ, &OrderRef { order }, place())
}

fn rent(v: &mut Vault, line: LineId, order: Id, account: Id) -> CallAnswer {
    let args = rent::first(order, account, "one", "here");
    let quote: BoxQuote = v.owner(verbs::BOX_QUOTE, &args, place());
    let frame = rent::payment(&args, line, quote.amount);
    v.owner_frame(verbs::BOX_RENT, frame, place())
}

fn rented(answer: CallAnswer) -> Id {
    let made: BoxOutcome = decode(&done(answer, &verbs::BOX_RENT).0);
    made.box_id
}

fn page(v: &mut Vault, since: Option<Moment>) -> BoxPage {
    let ask = HistoryAsk {
        since,
        offset: 0,
        limit: 100,
    };
    let page: BoxPage = v.owner(HISTORY, &ask, place());
    assert_eq!(page.next, None);
    page
}

fn account(page: &BoxPage, account: Id) -> &AccountSeen {
    let mut its = page.accounts.iter().filter(|seen| seen.account == account);
    let seen = its.next().unwrap();
    assert!(its.next().is_none() && seen.provider == PROVIDER);
    seen
}

fn box_of(page: &BoxPage, key: Id) -> &BoxSeen {
    let mut all = page.accounts.iter().flat_map(|seen| &seen.boxes);
    all.find(|seen| seen.key == key).unwrap()
}

fn losses(seen: &BoxSeen) -> Vec<Loss> {
    seen.operations.iter().map(|op| op.loss).collect()
}

fn page_keys(page: &BoxPage) -> Vec<Id> {
    let mut keys = Vec::new();
    for seen in &page.accounts {
        keys.extend(seen.boxes.iter().map(|seen| seen.key));
        keys.extend(seen.unknown.iter().map(|seen| seen.unknown));
    }
    keys
}

#[test]
fn account_page_and_loss() {
    let (mut v, outside, line, [near, far]) = open();
    let stranger = id("stranger");
    let empty = page(&mut v, None);
    assert_eq!(empty.accounts.len(), 2);
    assert!(empty.accounts.iter().all(|seen| {
        seen.enabled
            && seen.last_success.is_none()
            && seen.age_ms.is_none()
            && seen.boxes.is_empty()
    }));

    let workload = pin(&mut v);
    let ask = |v: &mut Vault, account| {
        let order = order(v, workload, Some(line));
        (rented(rent(v, line, order, account)), order)
    };
    let mine: Vec<(Id, Id)> = (0..8).map(|_| ask(&mut v, near)).collect();
    let (far_box, _) = ask(&mut v, far);
    let asking = mine[7].0;
    {
        let mut p = outside.lock().unwrap();
        p.silent = Some(asking);
        p.seen(asking).state = Ok(RentState::CannotTell);
        p.seen(mine[6].0).term = Some(Moment(v.now() + HOUR));
        // The second one carries the label of a box that is known, and is another resource: it is not that box.
        let other = ReportedBox {
            status: "STOPPED".into(),
            ..shown("another resource", mine[0].0)
        };
        let strange = vec![shown("box nobody rented", stranger), other];
        p.sweeps = vec![(near, true, strange), (far, false, vec![])];
    }
    passes(&mut v, 2);
    // History survives removing an account from the rent settings.
    outside.lock().unwrap().sweeps.pop();
    rent::accounts(&mut v, &[line], &[near]);

    let before = page(&mut v, None);
    let seen = account(&before, near);
    assert!(seen.enabled && seen.operation_error.is_none() && seen.held.is_empty());
    let whole_at = seen.last_success.unwrap();
    assert_eq!(seen.age_ms, Some(before.at.0 - whole_at.0));
    assert_eq!(seen.boxes.len(), 8);
    let strange: Vec<_> = seen.unknown.iter().map(|b| &b.row.key_label).collect();
    assert_eq!(strange, [&key_label(stranger)]);
    for seen in seen.boxes.iter().filter(|seen| seen.key != asking) {
        assert_eq!(seen.state, BoxState::Up);
        assert_eq!(seen.incarnation.as_deref(), Some("run-2"));
        assert_eq!(losses(seen), [Loss::Preemption]);
        assert_eq!(seen.operations[0].incarnation.as_deref(), Some("run-1"));
        assert_eq!(seen.swept.as_ref().unwrap().status, "RUNNING");
        assert!(seen.last_success.is_some() && seen.operation_error.is_none());
    }
    let seen = account(&before, far);
    assert!(!seen.enabled && seen.last_success.is_none() && seen.unknown.is_empty());
    let failed = seen.operation_error.clone().unwrap();
    assert_eq!((failed.loss, &failed.word), (Loss::CouldNotTell, &None));
    assert!(
        before.at.0 - failed.since.0 >= 31_000,
        "dated from the first partial sweep"
    );
    assert_eq!(seen.boxes.len(), 1);
    assert_eq!(seen.boxes[0].state, BoxState::Up);
    assert!(seen.boxes[0].last_success.is_some() && seen.boxes[0].operation_error.is_none());

    // Account status crosses facets, individual boxes do not.
    rent::accounts(&mut v, &[line], &[near, far]);
    let ask = HistoryAsk {
        limit: 100,
        ..Default::default()
    };
    let told: BoxPage = v.owner(HISTORY, &ask, inside());
    assert!(told.accounts.iter().all(|seen| seen.boxes.is_empty()));
    assert!(account(&told, near).last_success >= Some(whole_at));
    assert_eq!(account(&told, far).operation_error, Some(failed.clone()));
    rent::accounts(&mut v, &[line], &[near]);

    let last = box_of(&page(&mut v, None), mine[5].0).last_success;
    let since = Moment(v.now());
    {
        let mut p = outside.lock().unwrap();
        for (at, state, loss) in [
            (0, RentState::TakenAway, Some(Loss::Preemption)),
            (2, RentState::TakenAway, Some(Loss::OtherStop)),
            (3, RentState::NotThere, Some(Loss::Delete)),
            (4, RentState::TakenAway, Some(Loss::SelfShutdown)),
            (6, RentState::TakenAway, None),
        ] {
            p.lose(mine[at].0, state, since, loss);
        }
        p.seen(mine[5].0).state = Err(LINE_DOWN);
        p.sweeps[0].2.truncate(1);
    }
    let cancel = CancelArgs {
        order: mine[1].1,
        why: words::STOPPED,
        key: None,
    };
    let _: OrderOutcome = v.owner(verbs::ORDER_CANCEL, &cancel, place());
    passes(&mut v, 2);

    let after = page(&mut v, Some(since));
    for ((key, _), (state, loss)) in mine.iter().zip([
        (BoxState::Lost, Loss::Preemption),
        (BoxState::Gone, Loss::OurSweep),
        (BoxState::Lost, Loss::OtherStop),
        (BoxState::Lost, Loss::Delete),
        (BoxState::Lost, Loss::SelfShutdown),
        (BoxState::Up, Loss::TransportInterruption),
        (BoxState::Lost, Loss::CouldNotTell),
    ]) {
        let seen = box_of(&after, *key);
        assert_eq!((seen.state, losses(seen)), (state, vec![loss]));
        assert!(seen.operations[0].at >= since && seen.keep_until.is_none());
    }
    let quiet = box_of(&after, mine[5].0);
    assert_eq!(quiet.last_success, last);
    assert_eq!(quiet.age_ms, Some(after.at.0 - last.unwrap().0));
    let silence = OperationError {
        since: quiet.operations[0].at,
        loss: Loss::TransportInterruption,
        word: Some(LINE_DOWN),
    };
    assert_eq!(quiet.operation_error, Some(silence));
    let unknown = box_of(&after, asking);
    assert!(matches!(
        unknown.state,
        BoxState::Asked | BoxState::UpNotTold
    ));
    assert_eq!((unknown.last_success, unknown.age_ms), (None, None));
    let doubt = unknown.operation_error.as_ref().unwrap();
    assert!(doubt.loss == Loss::CouldNotTell && doubt.since < since);
    assert!(account(&after, near).last_success.unwrap() > since);
    assert_eq!(account(&after, far).operation_error, Some(failed));
    assert_eq!(box_of(&after, far_box).state, BoxState::Up);
    let all = page(&mut v, None);
    let both = [Loss::Preemption, Loss::Preemption];
    assert_eq!(losses(box_of(&all, mine[0].0)), both);

    let (mut offset, mut keys) = (Some(0), BTreeSet::new());
    while let Some(from) = offset {
        let ask = HistoryAsk {
            since: None,
            offset: from,
            limit: 3,
        };
        let part: BoxPage = v.owner(HISTORY, &ask, place());
        assert_eq!(part.accounts.len(), 2);
        let chunk = page_keys(&part);
        assert!(chunk.len() <= 3);
        for key in chunk {
            assert!(keys.insert(key), "duplicate box {key:?}");
        }
        assert!(part.next.is_none_or(|next| next > from));
        offset = part.next;
    }
    assert_eq!(keys.len(), 10);
    assert_eq!(keys, page_keys(&all).into_iter().collect::<BTreeSet<_>>());

    let elsewhere = Place::whole_world(id("another world"));
    let guest = v.let_in("Guest", None);
    let holder = Holder::person(guest.person);
    v.give(holder, None, &[HISTORY], Reach::At(elsewhere));
    let ask = HistoryAsk {
        limit: 100,
        ..Default::default()
    };
    let told: BoxPage = v.done_by(Some(guest.key), HISTORY, &ask, elsewhere);
    assert!(told.accounts.is_empty());

    for (_, order) in &mine {
        assert!(read(&mut v, *order).attempts.is_empty());
    }
    assert_eq!(outside.lock().unwrap().downs, [mine[1].0]);
    let rows = v.stored_rows();
    let of = |table: Name| rows.iter().filter(|(key, _)| key.table == table).count();
    assert_eq!(
        (of(kinds::BOX), of(kinds::ATTEMPT), of(kinds::LANE_TERM)),
        (9, 0, 1)
    );
}

/// The carrier has just the placement and refusal powers, and no seat in the room.
fn team(mut v: Vault, scope: Arc<Mutex<Outside>>) -> Seats<Arc<Mutex<Outside>>> {
    let reads = [tasks::verbs::GET, tasks::verbs::BRIEF, powers::READ];
    let at = Reach::At(place());
    v.give(pack_holder(&gpu::PACK), None, &reads, at);
    let (lead, carrier) = (v.let_in("Lead", None), v.let_in("Carrier", None));
    let mut grant =
        |who, more: &[Name]| v.grant(Holder::person(who), None, &[&reads[..], more].concat(), at);
    let grant_id = grant(
        lead.person,
        &[
            tasks::verbs::DISPATCH,
            notes::verbs::CREATE,
            verbs::WORKLOAD_PIN,
            verbs::ORDER_AUTHORIZE,
            REFUSAL,
        ],
    );
    let intake = grant(carrier.person, &[verbs::ORDER_PLACE_BOUND, REFUSAL]);
    let room = v.make_room(place(), &[lead.person]);
    Seats {
        v,
        scope,
        lead,
        carrier,
        room,
        grant: grant_id.0,
        intake,
    }
}

fn bound_order(s: &mut Seats<Arc<Mutex<Outside>>>, machine: Id) -> Id {
    let mut job = s.job_with(s.lead, s.grant, "Run on the rented machine", false, |pin| {
        pin.request.threads = 1
    });
    let ticket = &mut job.ticket;
    let now = s.v.now();
    ticket.budget = 500;
    ticket.unit = "steps".into();
    ticket.deadline = Moment(now + 10 * HOUR);
    ticket.order.cutoff_ms = Some(5 * HOUR);
    ticket.order.wait = Wait::Until(Moment(now + HOUR));
    ticket.order.limits.machines = vec![machine];
    s.authorize(s.lead, &job);
    s.redeemed(&job).0
}

fn serve(v: &mut Vault) -> PassReport {
    v.owner(jobs::LOOP_SERVE, &(), place())
}

fn placing(v: &mut Vault) -> PassReport {
    v.owner(jobs::LOOP_PLACE, &(), place())
}

fn refresh(v: &mut Vault) -> PassReport {
    serve(v);
    placing(v)
}

fn waits(v: &mut Vault, order: Id) -> Vec<(Name, Option<Moment>)> {
    let OrderState::Open { blocked, earliest } = read(v, order).state.state else {
        panic!("the order does not wait");
    };
    assert_eq!(earliest, blocked.iter().filter_map(|b| b.clears_at).min());
    blocked.into_iter().map(|b| (b.word, b.clears_at)).collect()
}

fn tell(v: &mut Vault, who: Option<KeyHandle>, told: RefusalSeen) -> CallAnswer {
    v.call(who, REFUSAL, frame(bytes(&told)), place())
}

fn heard(v: &mut Vault, carrier: Option<KeyHandle>, told: RefusalSeen) -> Cooldown {
    decode(&done(tell(v, carrier, told), &REFUSAL).0)
}

#[test]
fn cooldown_blocks_pick() {
    let (mut v, outside, line, [near, far]) = open();
    let machine = id("rented machine");
    outside.lock().unwrap().serves = Some((near, machine));
    serving(&mut v);
    serve(&mut v);
    let workload = pin(&mut v);
    let first = order(&mut v, workload, Some(line));
    let first_box = rented(rent(&mut v, line, first, near));
    passes(&mut v, 1);
    refresh(&mut v);
    serve(&mut v);
    let seen = page(&mut v, None);
    assert_eq!(box_of(&seen, first_box).machine, Some(machine));
    assert_eq!(box_of(&seen, first_box).keep_until, None);

    let mut team = team(v, outside.clone());
    let (lead, carrier) = (Some(team.lead.key), Some(team.carrier.key));
    let bound = bound_order(&mut team, machine);
    let mut v = team.v;
    let hold = Moment(v.now() + HOUR);
    let disk = RefusalSeen {
        order: bound,
        n: 1,
        refused: Refused::Disk,
        hold_until: hold,
    };
    assert_eq!(denied(tell(&mut v, carrier, disk)), words::INVALID_BINDING);
    refresh(&mut v);
    serve(&mut v);
    let next = order(&mut v, workload, None);
    assert_eq!(placing(&mut v).placed, [(next, 1, machine)]);
    let launched = outside.lock().unwrap().launches.clone();
    assert_eq!(launched.len(), 2, "the two orders before it run");

    let not_his = RefusalSeen {
        order: next,
        ..disk
    };
    let not_placed = RefusalSeen { n: 2, ..disk };
    for (who, told) in [
        (None, disk),
        (lead, disk),
        (carrier, not_his),
        (carrier, not_placed),
    ] {
        assert_eq!(denied(tell(&mut v, who, told)), words::INVALID_BINDING);
    }
    for until in [v.now(), v.now() + HOLD_MOST_MS + HOUR] {
        let told = RefusalSeen {
            hold_until: Moment(until),
            ..disk
        };
        assert_eq!(denied(tell(&mut v, carrier, told)), words::INPUT_UNREADABLE);
    }
    assert!(account(&page(&mut v, None), near).held.is_empty());

    let held = heard(&mut v, carrier, disk);
    let expected = Cooldown {
        machine,
        refused: Refused::Disk,
        account: Some((PROVIDER, near)),
        seen_at: held.seen_at,
        hold_until: hold,
    };
    assert_eq!(held, expected);
    // A refusal between placement and launch must consume no try.
    serve(&mut v);
    let attempt = read(&mut v, next).attempts[0].1.clone();
    let end = attempt.end.unwrap();
    assert!(attempt.launch_not_asked && end.exit.is_none());
    assert_eq!((end.cause, end.occupied_ms), (DISK_REFUSAL, 0));
    placing(&mut v);
    assert_eq!(waits(&mut v, next), [(DISK_REFUSAL, Some(hold))]);
    assert!(read(&mut v, next).state.tries_by_cause.is_empty());

    let sooner = RefusalSeen {
        hold_until: Moment(hold.0 - HOUR / 2),
        ..disk
    };
    assert_eq!(heard(&mut v, carrier, sooner).hold_until, hold);
    let later = Moment(hold.0 + HOUR);
    let start = RefusalSeen {
        refused: Refused::Start,
        hold_until: later,
        ..disk
    };
    heard(&mut v, carrier, start);
    let both = [(DISK_REFUSAL, Some(hold)), (START_OUTAGE, Some(later))];
    refresh(&mut v);
    assert_eq!(waits(&mut v, next), both);
    passes(&mut v, 1);
    assert_eq!(waits(&mut v, next), both);
    assert_eq!(outside.lock().unwrap().launches, launched);

    let more = order(&mut v, workload, Some(line));
    let refusal = refused(rent(&mut v, line, more, near));
    assert_eq!(refusal.word, START_OUTAGE);
    let said = format!("{refusal:?}");
    assert!(said.contains(&later.0.to_string()), "{said}");
    rented(rent(&mut v, line, more, far));
    let seen = page(&mut v, None);
    let held = account(&seen, near).held.iter();
    let held: Vec<_> = held.map(|held| (held.refused, held.hold_until)).collect();
    assert_eq!(held, [(Refused::Disk, hold), (Refused::Start, later)]);
    assert!(account(&seen, far).held.is_empty());

    let drained = Moment(v.now());
    outside.lock().unwrap().drained_since = Some(drained);
    refresh(&mut v);
    let mut with_drain = both.to_vec();
    with_drain.insert(0, (words::MACHINE_DRAINING, None));
    assert_eq!(waits(&mut v, next), with_drain);
    let seen = page(&mut v, None);
    assert_eq!(box_of(&seen, first_box).drained_since, Some(drained));
    let at = MachineRef { machine };
    let cleared = v.owner_answer(verbs::MACHINE_CLEAR_DRAIN, &at, place());
    v.done_or_confirmed(cleared, &verbs::MACHINE_CLEAR_DRAIN);
    switch(&mut v, "draining");
    switch(&mut v, "on");
    refresh(&mut v);
    assert_eq!(waits(&mut v, next), both);
    let seen = page(&mut v, None);
    assert_eq!(box_of(&seen, first_box).drained_since, None);
    assert_eq!(outside.lock().unwrap().launches, launched);

    v.machine.at(hold.0);
    refresh(&mut v);
    assert_eq!(waits(&mut v, next), [(START_OUTAGE, Some(later))]);
    v.machine.at(later.0);
    assert!(account(&page(&mut v, None), near).held.is_empty());
    let last = order(&mut v, workload, Some(line));
    let last_box = rented(rent(&mut v, line, last, near));
    let placed = refresh(&mut v).placed;
    assert!(placed.contains(&(next, 2, machine)), "{placed:?}");
    serve(&mut v);
    passes(&mut v, 1);
    refresh(&mut v);
    let key = read(&mut v, next).attempts[1].1.key;
    assert!(outside.lock().unwrap().launches.contains(&key));

    // The provider takes a box while its order runs. That is a loss of the box, and no end of the attempt.
    let since = Moment(v.now());
    let first_try = read(&mut v, first).attempts[0].1.clone();
    {
        let mut p = outside.lock().unwrap();
        p.lose(
            last_box,
            RentState::TakenAway,
            since,
            Some(Loss::Preemption),
        );
        for key in [first_try.key, launched[1]] {
            p.ended.insert(key, ended(words::EXITED, Some(0), 5_000));
        }
    }
    refresh(&mut v);
    let seen = page(&mut v, Some(since));
    assert_eq!(box_of(&seen, last_box).state, BoxState::Lost);
    assert_eq!(losses(box_of(&seen, last_box)), [Loss::Preemption]);
    let running = read(&mut v, last).attempts[0].1.clone();
    assert_eq!((running.phase, running.end), (AttemptPhase::Running, None));
    let kept = Moment(first_try.started_at.0 + 5_000 + 12 * HOUR);
    assert_eq!(box_of(&seen, first_box).keep_until, Some(kept));

    v.machine.later(HOLD_MOST_MS);
    let late = RefusalSeen {
        hold_until: Moment(v.now() + HOUR),
        ..disk
    };
    assert_eq!(denied(tell(&mut v, carrier, late)), words::INPUT_UNREADABLE);
}

//! What is known of each rented box, and why no work goes to one, read through the real pack. The only stand-in is
//! the pack that fills its two ports.
use core_gate::core_body::part_a::scope;
use core_gate::core_body::part_b::grant;
use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, pack_holder, powers};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, PortAnswer, PortCall, Undo, VerbDecl, Version,
};
use core_secret::KeyHandle;
use core_vault::log::log_place;
use pack_gpu_jobs::declaration::UNIT_OF_PAYER;
use pack_gpu_jobs::fleet::boxes::{
    AccountSeen, BoxPage, BoxSeen, Cooldown, DISK_REFUSAL, EVIDENCE_TAG, Evidence, HISTORY,
    HOLD_MOST_MS, HistoryAsk, Loss, Operation, OperationError, REFUSAL, RefusalSeen, Refused,
    START_OUTAGE,
};
use pack_gpu_jobs::forms::{names as form, *};
use pack_gpu_jobs::{self as gpu, jobs, keys, kinds, ports, scope_bounds, verbs, words};
use pack_notes as notes;
use pack_tasks::{self as tasks, forms as task};
use proofs_host::{Build, LetIn, LineId, Unit, UnitClass, Vault, decode, done, refused};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

const PROVIDER: Name = Name::new("test-box");
const EFFECT: Name = Name::new("test-box.run");
const RENTAL: Name = Name::new("test-box.rental");
const TELL: Name = Name::new("test-box.tell");
const LINE_DOWN: Name = Name::new("test-box.line_down");
const HOUR: u64 = 3_600_000;

fn id(text: &str) -> Id {
    Id::of(Purpose::new("gpu.test_box_state"), &[text.as_bytes()])
}

fn place() -> Place {
    Place {
        relationship: Axis::One(id("relationship")),
        ..Place::whole_world(id("work"))
    }
}

/// A narrower place inside `place()`.
fn inside() -> Place {
    Place {
        facet: Axis::One(id("facet")),
        ..place()
    }
}

fn elsewhere() -> Place {
    Place::whole_world(id("another world"))
}

fn bytes(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

// ---- The provider and the machine, as one pack outside

fn stand_in() -> Declaration {
    let mut d = Declaration::new(PROVIDER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_filled = vec![ports::SCOPE, ports::RENT];
    d.kinds = vec![KindDecl::new(RENTAL, RENTAL, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: EFFECT,
        guarded: false,
    }];
    d.words.error_words.extend([LINE_DOWN]);
    d.jobs = vec![
        JobDecl::new(TELL, When::Every { period_ms: 30_000 })
            .may_be_taken_again()
            .under_power(TELL),
    ];
    let read = |name: &'static str, input, output| VerbDecl::read(Name::new(name), input, output);
    let write = |name: &'static str, input, output| {
        let undo = Undo::Unstated;
        VerbDecl::write(
            Name::new(name),
            input,
            output,
            REVERSIBLE_WORK,
            undo,
            &[EFFECT],
        )
    };
    d.verbs = vec![
        write("test-box.tell", form::NOTHING, form::NOTHING)
            .calling(ports::RENT, ports::RENT_UP_TOLD)
            .calling(ports::RENT, ports::RENT_REPORT),
        read("test-box.describe", form::NOTHING, form::SCOPE_FACTS)
            .filling(ports::SCOPE, ports::SCOPE_DESCRIBE),
        read("test-box.status", form::SCOPE_KEY, form::SCOPE_STATE)
            .filling(ports::SCOPE, ports::SCOPE_LOOK_UP),
        write("test-box.launch", form::SCOPE_LAUNCH, form::SCOPE_STATE)
            .filling(ports::SCOPE, ports::SCOPE_LAUNCH),
        read("test-box.quote", form::RENT_QUOTE_ASK, form::RENT_TERMS)
            .filling(ports::RENT, ports::RENT_QUOTE),
        write("test-box.up", form::RENT_UP, form::RENT_STATE).filling(ports::RENT, ports::RENT_UP),
        read("test-box.look_up", form::RENT_LOOK_UP, form::RENT_STATE)
            .filling(ports::RENT, ports::RENT_LOOK_UP),
        write("test-box.down", form::RENT_DOWN, form::RENT_STATE)
            .filling(ports::RENT, ports::RENT_DOWN),
    ];
    d.grant_asked.powers = d.verbs.iter().map(|verb| verb.name.clone()).collect();
    d
}

/// One box as its provider has it.
struct Rented {
    account: Id,
    /// `Err`: the provider cannot be asked.
    state: Result<RentState, Name>,
    /// The end of the rental, confirmed.
    term: Option<Moment>,
    operations: Vec<Operation>,
}

#[derive(Default)]
struct Outside {
    /// The account whose boxes are the one machine that serves, and that machine.
    serves: Option<(Id, Id)>,
    drained_since: Option<Moment>,
    launches: Vec<Id>,
    ended: BTreeMap<Id, End>,
    boxes: BTreeMap<Id, Rented>,
    /// The boxes whose provider never says that their create was sent.
    silent: BTreeSet<Id>,
    downs: Vec<Id>,
    /// The accounts it sweeps, whether it can read each whole, and what it shows there that nobody rented.
    sweeps: Vec<(Id, bool, Vec<ReportedBox>)>,
}

impl Outside {
    fn seen(&mut self, key: Id) -> &mut Rented {
        self.boxes.get_mut(&key).unwrap()
    }

    /// The run a box is in now lost its machine at `at`, for a cause that the provider names.
    fn lose(&mut self, key: Id, state: RentState, at: Moment, loss: Option<Loss>) {
        let seen = self.seen(key);
        seen.state = Ok(state);
        seen.operations
            .extend(loss.map(|loss| operation(at, loss, "run-2")));
    }

    fn facts(&self) -> ScopeFacts {
        let running = self
            .launches
            .iter()
            .filter(|key| !self.ended.contains_key(*key));
        let bounds = REQUIRE_DEFAULT.iter().chain(scope_bounds::MINIMUM_CONTRACT);
        ScopeFacts {
            machine: self.serves.unwrap().1,
            scopes: vec![PROVIDER],
            bounds: bounds.cloned().collect(),
            tools: vec![],
            warm: vec![],
            devices: vec![],
            threads_total: 64,
            threads_free: 64,
            memory_total_mib: 65_536,
            memory_free_mib: 65_536,
            disk_free_mib: 100_000,
            running: running
                .map(|&key| RunningHere {
                    key,
                    cutoff_at: None,
                })
                .collect(),
            ended: vec![],
            ready: true,
            drained_since: self.drained_since,
        }
    }

    fn sweep(&self, account: Id, whole: bool, strange: &[ReportedBox]) -> RentReport {
        let its = self
            .boxes
            .iter()
            .filter(|(_, seen)| seen.account == account);
        let up = its.filter_map(|(key, seen)| match &seen.state {
            Ok(RentState::Up { resource, .. }) => Some(shown(resource, *key)),
            _ => None,
        });
        RentReport {
            account,
            whole,
            boxes: strange.iter().cloned().chain(up).collect(),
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
        for &key in self.boxes.keys().filter(|key| !self.silent.contains(*key)) {
            let row = view.get(&RowKey::by_id(RENTAL, key)).unwrap();
            let told = UpTold {
                key,
                sent: true,
                word: String::new(),
                not_confirmed: false,
            };
            send(ports::RENT_UP_TOLD, row.place, bytes(&told));
        }
        for (account, whole, strange) in &self.sweeps {
            let report = self.sweep(*account, *whole, strange);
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

struct StandIn(Arc<Mutex<Outside>>);

impl CompiledBody for StandIn {
    fn pin(&self) -> Pin {
        stand_in().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let data = decode::<ActInput>(input).args;
        let mut p = self.0.lock().unwrap();
        let mut batch = Batch::new();
        let output = match name.as_str() {
            "test-box.tell" => {
                p.tell(core, view);
                vec![]
            }
            "test-box.describe" => bytes(&p.facts()),
            "test-box.launch" => {
                p.launches.push(decode::<ScopeLaunch>(&data).key);
                bytes(&ScopeState::Running { cutoff_at: None })
            }
            "test-box.status" => {
                let key = decode::<ScopeKey>(&data).key;
                bytes(&match p.ended.get(&key) {
                    Some(end) => ScopeState::Ended {
                        end: end.clone(),
                        outputs: vec![],
                    },
                    None if p.launches.contains(&key) => ScopeState::Running { cutoff_at: None },
                    None => ScopeState::NotKnown,
                })
            }
            "test-box.quote" => {
                let ask: RentQuoteAsk = decode(&data);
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
            "test-box.up" => {
                let RentUp { key, account, .. } = decode(&data);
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
                    operations: vec![operation(cx.at, Loss::Preemption, "run-1")],
                };
                p.boxes.insert(key, made);
                let row = Draft::of(RowKey::by_id(RENTAL, key), RENTAL, cx.place, &key);
                batch = batch.put(row);
                bytes(&RentState::Asked)
            }
            "test-box.look_up" => {
                let seen = p.seen(decode::<RentLookUp>(&data).key);
                let state = seen.state.clone();
                let state = state.map_err(|word| Refusal::new(word, "no answer from there"))?;
                let term = seen.term.map(|ends_at| bytes(&(true, 1u64, ends_at)));
                let evidence = Evidence {
                    incarnation: "run-2".into(),
                    operations: seen.operations.clone(),
                };
                let tail = [EVIDENCE_TAG.to_vec(), bytes(&evidence)].concat();
                [bytes(&state), term.unwrap_or_default(), tail].concat()
            }
            "test-box.down" => {
                let key = decode::<RentDown>(&data).key;
                let gone = RentState::Gone { billed_ms: Some(1) };
                p.downs.push(key);
                p.seen(key).state = Ok(gone.clone());
                bytes(&gone)
            }
            _ => panic!("unexpected call {name}"),
        };
        Ok(Answer {
            batch,
            output,
            ..Default::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        unreachable!()
    }
}

// ---- The vault

fn open() -> (Vault, Arc<Mutex<Outside>>) {
    let outside = Arc::new(Mutex::new(Outside::default()));
    let build = Build::default()
        .with_pack(tasks::declaration(), tasks::body())
        .with_pack(notes::declaration(), notes::body())
        .with_pack(gpu::declaration(), gpu::body())
        .with_pack(stand_in(), StandIn(outside.clone()));
    let mut v = Vault::open(build);
    v.install(&tasks::declaration());
    v.install(&notes::declaration());
    v.install(&gpu::declaration());
    v.install(&stand_in());
    v.never_ask_for_reversible_work();
    (v, outside)
}

fn set(v: &mut Vault, key: Name, value: Value) {
    let answer = v.set(None, key, value);
    v.done_or_confirmed(answer, &Name::new("setting.set"));
}

fn accounts(v: &mut Vault, line: LineId, accounts: &[Id]) {
    let lines = Value::List(vec![Value::Text(line.0.to_hex())]);
    let entry = |account: &Id| (format!("{PROVIDER}/{}", account.to_hex()), lines.clone());
    let named = accounts.iter().map(entry).collect();
    set(v, keys::RENT_ACCOUNTS, Value::Map(named));
}

fn paying_line(v: &mut Vault) -> LineId {
    let payer = v.owner_person();
    let unit = Unit::new(UnitClass::Cash, UNIT_OF_PAYER);
    v.open_line_with_cap(payer, unit, place(), 10_000_000)
}

fn pin(v: &mut Vault) -> Id {
    let workload = WorkloadPin {
        spec: b"train".to_vec(),
        scope_form: PROVIDER,
        args: vec![],
        request: Request {
            threads: 1,
            ..Default::default()
        },
        network: NETWORK_NONE,
        require: vec![],
        outputs: vec!["result".into()],
        retry_safe: false,
        resumable: false,
    };
    let pinned: WorkloadRef = v.owner(verbs::WORKLOAD_PIN, &workload, place());
    pinned.workload
}

fn order(v: &mut Vault, workload: Id, rent_from: Option<LineId>) -> Id {
    let args = PlaceArgs {
        workload,
        request: None,
        cutoff_ms: rent_from.map(|_| 600_000),
        limits: Limits::default(),
        wishes: Wishes::default(),
        class: OrderClass::Normal,
        wait: Wait::Open,
        retry_on: vec![],
        rent_from: rent_from.map(|line| line.0),
        after: None,
        output_to: None,
    };
    let placed: OrderOutcome = v.owner(verbs::ORDER_PLACE, &args, place());
    placed.order
}

fn read(v: &mut Vault, order: Id) -> OrderSeen {
    v.owner(verbs::ORDER_READ, &OrderRef { order }, place())
}

/// Asks for a box for the first attempt of `order`, by the provider's own quote.
fn rent(v: &mut Vault, line: LineId, order: Id, account: Id) -> CallAnswer {
    let args = RentArgs {
        order,
        n: 1,
        provider: PROVIDER,
        account,
        class: "one".into(),
        region: "here".into(),
    };
    let quote: BoxQuote = v.owner(verbs::BOX_QUOTE, &args, place());
    let frame = ActInput {
        payer: Some(line.0),
        amount: Some(quote.amount),
        args: bytes(&args),
        ..Default::default()
    };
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

fn tick(v: &mut Vault) {
    let tick = v.tick_after(31_000);
    assert!(tick.refused.is_empty(), "{:?}", tick.refused);
}

#[test]
fn account_page_and_loss() {
    let (mut v, outside) = open();
    let line = paying_line(&mut v);
    let (near, far, stranger) = (id("near"), id("far"), id("stranger"));
    accounts(&mut v, line, &[near, far]);
    // The Owner is told of an account he names before anything is known of it.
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
        p.silent.insert(asking);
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
    tick(&mut v);
    tick(&mut v);
    // One account is read no more, and the Owner names no line for it: what stands there is shown all the same.
    outside.lock().unwrap().sweeps.pop();
    accounts(&mut v, line, &[near]);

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
        assert_eq!(
            losses(seen),
            [Loss::Preemption],
            "the end of an earlier run"
        );
        assert_eq!(seen.operations[0].incarnation.as_deref(), Some("run-1"));
        assert_eq!(seen.swept.as_ref().unwrap().status, "RUNNING");
        assert!(seen.last_success.is_some() && seen.operation_error.is_none());
    }
    let seen = account(&before, far);
    assert!(!seen.enabled && seen.last_success.is_none() && seen.unknown.is_empty());
    let failed = seen.operation_error.clone().unwrap();
    assert_eq!((failed.loss, &failed.word), (Loss::CouldNotTell, &None));
    let lasted = before.at.0 - failed.since.0;
    assert!(
        lasted >= 31_000,
        "dated from the first of two reports that were not whole"
    );
    assert_eq!(seen.boxes.len(), 1);
    assert_eq!(seen.boxes[0].state, BoxState::Up);
    assert!(seen.boxes[0].last_success.is_some() && seen.boxes[0].operation_error.is_none());

    // Its sweeps are recorded at the account's own place. The Owner is told how they went wherever he asks. A box
    // that lies outside the place he asks at is left out.
    accounts(&mut v, line, &[near, far]);
    let ask = HistoryAsk {
        limit: 100,
        ..Default::default()
    };
    let told: BoxPage = v.owner(HISTORY, &ask, inside());
    assert!(told.accounts.iter().all(|seen| seen.boxes.is_empty()));
    assert!(account(&told, near).last_success >= Some(whole_at));
    assert_eq!(account(&told, far).operation_error, Some(failed.clone()));
    accounts(&mut v, line, &[near]);

    // What became of seven boxes, each in its own way.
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
    tick(&mut v);
    tick(&mut v);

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
    // A provider that does not answer says nothing of the box: it is as it was last seen, and that is dated.
    let quiet = box_of(&after, mine[5].0);
    assert_eq!(quiet.last_success, last);
    assert_eq!(quiet.age_ms, Some(after.at.0 - last.unwrap().0));
    let silence = OperationError {
        since: quiet.operations[0].at,
        loss: Loss::TransportInterruption,
        word: Some(LINE_DOWN),
    };
    assert_eq!(quiet.operation_error, Some(silence));
    // One whose create was never told of is asked for and no more.
    let unknown = box_of(&after, asking);
    assert!(matches!(
        unknown.state,
        BoxState::Asked | BoxState::UpNotTold
    ));
    assert_eq!((unknown.last_success, unknown.age_ms), (None, None));
    let doubt = unknown.operation_error.as_ref().unwrap();
    assert!(doubt.loss == Loss::CouldNotTell && doubt.since < since);
    // The account that is read no more hides none of it, and keeps the date of its error.
    assert!(account(&after, near).last_success.unwrap() > since);
    assert_eq!(account(&after, far).operation_error, Some(failed));
    assert_eq!(box_of(&after, far_box).state, BoxState::Up);
    // Nothing older is lost: it is left out when `since` says so, and only then.
    let all = page(&mut v, None);
    let both = [Loss::Preemption, Loss::Preemption];
    assert_eq!(losses(box_of(&all, mine[0].0)), both);

    // Every page names every account, and the pages together show each box once.
    let (mut offset, mut keys) = (Some(0), Vec::new());
    while let Some(from) = offset {
        let ask = HistoryAsk {
            since: None,
            offset: from,
            limit: 3,
        };
        let part: BoxPage = v.owner(HISTORY, &ask, place());
        assert_eq!(part.accounts.len(), 2);
        let before = keys.len();
        for seen in &part.accounts {
            keys.extend(seen.boxes.iter().map(|seen| seen.key));
            keys.extend(seen.unknown.iter().map(|seen| seen.unknown));
        }
        assert!(keys.len() - before <= 3);
        offset = part.next;
    }
    assert_eq!(keys.len(), 10);
    assert_eq!(keys.into_iter().collect::<BTreeSet<_>>().len(), 10);

    // A guest of another place is told of no box and of no account.
    let guest = v.let_in("Guest", None);
    let holder = Holder::person(guest.person);
    v.give(holder, None, &[HISTORY], Reach::At(elsewhere()));
    let ask = HistoryAsk {
        limit: 100,
        ..Default::default()
    };
    let told: BoxPage = v.done_by(Some(guest.key), HISTORY, &ask, elsewhere());
    assert!(told.accounts.is_empty());

    // None of it is an exit, and a box that nobody rented is not the vault's.
    for (_, order) in &mine {
        assert!(read(&mut v, *order).attempts.is_empty());
    }
    assert_eq!(outside.lock().unwrap().downs, [mine[1].0]);
    let rows = v.stored_rows();
    let of = |table: Name| rows.iter().filter(|(key, _)| key.table == table).count();
    assert_eq!((of(kinds::BOX), of(kinds::ATTEMPT)), (9, 0));
    // The evidence stands behind the term of a rental and takes nothing from it.
    assert_eq!(of(kinds::LANE_TERM), 1);
}

// ---- A lead, the carrier his ticket assigns, and the order that is bound to it

struct Team {
    lead: LetIn,
    carrier: LetIn,
    room: Id,
    grant: Id,
}

fn team(v: &mut Vault) -> Team {
    let reads = [tasks::verbs::GET, tasks::verbs::BRIEF, powers::READ];
    v.give(pack_holder(&gpu::PACK), None, &reads, Reach::At(place()));
    let (lead, carrier) = (v.let_in("Lead", None), v.let_in("Carrier", None));
    // The lead holds the power to record a refusal as well: a power does not make him the carrier.
    let leads = [
        tasks::verbs::DISPATCH,
        notes::verbs::CREATE,
        verbs::WORKLOAD_PIN,
        verbs::ORDER_AUTHORIZE,
        REFUSAL,
    ];
    let carries = [verbs::ORDER_PLACE_BOUND, REFUSAL];
    for (who, more) in [(lead, &leads[..]), (carrier, &carries[..])] {
        let powers = [&reads[..], more].concat();
        v.give(
            Holder::person(who.person),
            None,
            &powers,
            Reach::At(place()),
        );
    }
    let shown: grant::Shown = v.owner(grant::SHOW, &(), log_place());
    let of_lead = shown.grants.into_iter().find(|(g, _)| {
        g.holder == Holder::person(lead.person) && g.powers.contains(&verbs::ORDER_AUTHORIZE)
    });
    let grant = of_lead.unwrap().0.id.0;

    let mut moved = |verb: Name, args: Vec<u8>| {
        let frame = ActInput {
            place: Some(place()),
            args,
            ..Default::default()
        };
        done(v.owner_frame(verb.clone(), frame, place()), &verb).0
    };
    let room: Id = decode(&moved(scope::MAKE_ROOM, bytes(&scope::Nothing)));
    let add = scope::RoomAdd {
        room,
        who: lead.person.0,
        history: scope::History::Full,
        role: None,
    };
    moved(scope::ADD_TO_ROOM, bytes(&add));
    Team {
        lead,
        carrier,
        room,
        grant,
    }
}

/// The task of the ticket, given to the carrier by the lead.
fn dispatched(v: &mut Vault, team: &Team) -> DispatchSeen {
    let mut create = task::CreateArgs::line("Run on the rented machine");
    create.brief.objective = "One auditable result".into();
    let task::Created { task, .. } = v.owner(tasks::verbs::CREATE, &create, place());
    let gives = task::DispatchArgs {
        gives: vec![task::AssignArgs {
            task,
            to: team.carrier.person.0,
        }],
    };
    let lead = Some(team.lead.key);
    let _: task::Dispatched = v.done_by(lead, tasks::verbs::DISPATCH, &gives, place());
    let query = DispatchQuery {
        task,
        dispatch_view: true,
    };
    let answer = v.call_as(&team.lead.key, tasks::verbs::GET, &query, place());
    let reply = done(answer, &tasks::verbs::GET).0;
    let (prefix, len) = reply.split_last_chunk::<4>().unwrap();
    let (_, tail) = prefix.split_at(prefix.len() - u32::from_le_bytes(*len) as usize);
    decode::<Option<DispatchSeen>>(tail).unwrap()
}

/// The lead's request, as the note his ticket names.
fn requested(v: &mut Vault, team: &Team, ticket: Id) -> Id {
    let text = format!("ticket:{}", ticket.to_hex());
    let args = notes::forms::CreateArgs {
        kind: "observation".into(),
        title: format!("request job: {text}"),
        text,
        tags: vec!["request".into(), "request-job".into()],
        about: vec![],
        overrides: Default::default(),
        source: Source::UserStated,
        written_from: vec![],
        origin: None,
    };
    let lead = Some(team.lead.key);
    let made: notes::forms::Created = v.done_by(lead, notes::verbs::CREATE, &args, place());
    made.note
}

/// An order for `machine` that the lead authorised and the carrier placed.
fn bound_order(v: &mut Vault, team: &Team, machine: Id) -> Id {
    let assignment = dispatched(v, team);
    let ticket = id("ticket");
    let request = requested(v, team, ticket);
    let input = file_hash(b"ledger");
    let args = ["summarise", "reader", "local-3", "total", "ledger"].map(String::from);
    let pin = WorkloadPin {
        spec: b"summarise".to_vec(),
        scope_form: PROVIDER,
        args: [args.to_vec(), vec![hex::encode(&input)]].concat(),
        request: Request {
            threads: 1,
            ..Default::default()
        },
        network: NETWORK_NONE,
        require: vec![],
        outputs: vec!["totals.txt".into()],
        retry_safe: false,
        resumable: false,
    };
    let lead = Some(team.lead.key);
    let WorkloadRef { workload } = v.done_by(lead, verbs::WORKLOAD_PIN, &pin, place());
    let now = v.now();
    let ticket = JobTicket {
        ticket,
        target: ReturnPath {
            place: place(),
            lead: team.lead.person.0,
            carrier: team.carrier.person.0,
            room: team.room,
            request,
            task: assignment.task,
            dispatch: assignment.given,
            attempt: assignment.attempt,
            grant: team.grant,
        },
        assignment,
        need: "An auditable result".into(),
        prompt: "Summarise the ledger".into(),
        difficulty: Difficulty::Easy,
        deliverable: "totals.txt".into(),
        budget: 500,
        unit: "steps".into(),
        deadline: Moment(now + 10 * HOUR),
        entry: "summarise".into(),
        inputs: vec![("ledger".into(), input)],
        model: "reader".into(),
        revision: "local-3".into(),
        rule: "total".into(),
        verdict_file: "totals.txt".into(),
        recipient: team.lead.person.0,
        order: PlaceArgs {
            workload,
            request: None,
            cutoff_ms: Some(5 * HOUR),
            limits: Limits {
                machines: vec![machine],
                ..Default::default()
            },
            wishes: Wishes::default(),
            class: OrderClass::Normal,
            wait: Wait::Until(Moment(now + HOUR)),
            retry_on: vec![],
            rent_from: None,
            after: None,
            output_to: Some(request),
        },
    };
    let _: Id = v.done_by(lead, verbs::ORDER_AUTHORIZE, &ticket, place());
    let redeem = Redemption {
        ticket: ticket.ticket,
        request,
        expected: Some(ticket),
    };
    let carrier = Some(team.carrier.key);
    let placed: OrderOutcome = v.done_by(carrier, verbs::ORDER_PLACE_BOUND, &redeem, place());
    placed.order
}

fn serve(v: &mut Vault) -> PassReport {
    v.owner(jobs::LOOP_SERVE, &(), place())
}

fn placing(v: &mut Vault) -> PassReport {
    v.owner(jobs::LOOP_PLACE, &(), place())
}

/// The machine's pass and then the placing one, which so reads what the machine says now.
fn passes(v: &mut Vault) -> PassReport {
    serve(v);
    placing(v)
}

/// Why an order waits, each reason with the moment it ends.
fn waits(v: &mut Vault, order: Id) -> Vec<(Name, Option<Moment>)> {
    let OrderState::Open { blocked, earliest } = read(v, order).state.state else {
        panic!("the order does not wait");
    };
    assert_eq!(earliest, blocked.iter().filter_map(|b| b.clears_at).min());
    blocked.into_iter().map(|b| (b.word, b.clears_at)).collect()
}

fn denied(answer: CallAnswer) -> Name {
    refused(answer).word
}

/// `who` (the Owner is `None`) says what the machine of an attempt refused.
fn tell(v: &mut Vault, who: Option<KeyHandle>, told: RefusalSeen) -> CallAnswer {
    let frame = ActInput {
        args: bytes(&told),
        ..Default::default()
    };
    v.call(who, REFUSAL, frame, place())
}

fn heard(v: &mut Vault, carrier: Option<KeyHandle>, told: RefusalSeen) -> Cooldown {
    decode(&done(tell(v, carrier, told), &REFUSAL).0)
}

#[test]
fn cooldown_blocks_pick() {
    let (mut v, outside) = open();
    let line = paying_line(&mut v);
    let (near, far, machine) = (id("near"), id("far"), id("rented machine"));
    accounts(&mut v, line, &[near, far]);
    outside.lock().unwrap().serves = Some((near, machine));
    let filler = Value::Text(PROVIDER.to_string());
    set(&mut v, keys::SCOPE_FILLED_BY, filler);
    let on = Value::Name(Name::new("on"));
    set(&mut v, keys::MACHINE_EXECUTION, on.clone());
    serve(&mut v);
    let workload = pin(&mut v);
    let first = order(&mut v, workload, Some(line));
    let first_box = rented(rent(&mut v, line, first, near));
    tick(&mut v);
    passes(&mut v);
    serve(&mut v);
    let seen = page(&mut v, None);
    assert_eq!(box_of(&seen, first_box).machine, Some(machine));
    assert_eq!(box_of(&seen, first_box).keep_until, None);

    let team = team(&mut v);
    let (lead, carrier) = (Some(team.lead.key), Some(team.carrier.key));
    let bound = bound_order(&mut v, &team, machine);
    let hold = Moment(v.now() + HOUR);
    let disk = RefusalSeen {
        order: bound,
        n: 1,
        refused: Refused::Disk,
        hold_until: hold,
    };
    // The order is his and no machine is assigned to it yet.
    assert_eq!(denied(tell(&mut v, carrier, disk)), words::INVALID_BINDING);
    passes(&mut v);
    serve(&mut v);
    let next = order(&mut v, workload, None);
    assert_eq!(placing(&mut v).placed, [(next, 1, machine)]);
    let launched = outside.lock().unwrap().launches.clone();
    assert_eq!(launched.len(), 2, "the two orders before it run");

    // Nobody but the carrier is heard, he is heard only of his own attempt, and never for good.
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
    // The order placed before the record is not started: it used nothing, spends no try, and waits for the moment.
    serve(&mut v);
    let attempt = read(&mut v, next).attempts[0].1.clone();
    let end = attempt.end.unwrap();
    assert!(attempt.launch_not_asked && end.exit.is_none());
    assert_eq!((end.cause, end.occupied_ms), (DISK_REFUSAL, 0));
    placing(&mut v);
    assert_eq!(waits(&mut v, next), [(DISK_REFUSAL, Some(hold))]);
    assert!(read(&mut v, next).state.tries_by_cause.is_empty());

    // A later word that says less ends nothing sooner, and another reason stands beside the first.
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
    passes(&mut v);
    assert_eq!(waits(&mut v, next), both);
    // The pack's own passes read it as the Owner's do.
    tick(&mut v);
    assert_eq!(waits(&mut v, next), both);
    assert_eq!(outside.lock().unwrap().launches, launched);

    // The same reasons and the same moments keep a box from being rented there, and only there.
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

    // A machine that drained itself says so beside them, with no end. The Owner's clear is for that alone.
    let drained = Moment(v.now());
    outside.lock().unwrap().drained_since = Some(drained);
    passes(&mut v);
    let mut with_drain = both.to_vec();
    with_drain.insert(0, (words::MACHINE_DRAINING, None));
    assert_eq!(waits(&mut v, next), with_drain);
    let seen = page(&mut v, None);
    assert_eq!(box_of(&seen, first_box).drained_since, Some(drained));
    let at = MachineRef { machine };
    let cleared = v.owner_answer(verbs::MACHINE_CLEAR_DRAIN, &at, place());
    v.done_or_confirmed(cleared, &verbs::MACHINE_CLEAR_DRAIN);
    let draining = Value::Name(Name::new("draining"));
    set(&mut v, keys::MACHINE_EXECUTION, draining);
    set(&mut v, keys::MACHINE_EXECUTION, on);
    passes(&mut v);
    assert_eq!(waits(&mut v, next), both);
    let seen = page(&mut v, None);
    assert_eq!(box_of(&seen, first_box).drained_since, None);
    assert_eq!(outside.lock().unwrap().launches, launched);

    // Each ends at its own moment and by nothing else.
    v.machine.at(hold.0);
    passes(&mut v);
    assert_eq!(waits(&mut v, next), [(START_OUTAGE, Some(later))]);
    v.machine.at(later.0);
    assert!(account(&page(&mut v, None), near).held.is_empty());
    let last = order(&mut v, workload, Some(line));
    let last_box = rented(rent(&mut v, line, last, near));
    let placed = passes(&mut v).placed;
    assert!(placed.contains(&(next, 2, machine)), "{placed:?}");
    serve(&mut v);
    tick(&mut v);
    passes(&mut v);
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
        // And the first order ends, with its output still to be brought home.
        let exited = End {
            cause: words::EXITED,
            occupied_ms: 5_000,
            exit: Some(0),
            checkpoint: None,
        };
        let bound_key = launched[1];
        p.ended.insert(first_try.key, exited.clone());
        p.ended.insert(bound_key, exited);
    }
    passes(&mut v);
    let seen = page(&mut v, Some(since));
    assert_eq!(box_of(&seen, last_box).state, BoxState::Lost);
    assert_eq!(losses(box_of(&seen, last_box)), [Loss::Preemption]);
    let running = read(&mut v, last).attempts[0].1.clone();
    assert_eq!((running.phase, running.end), (AttemptPhase::Running, None));
    let kept = Moment(first_try.started_at.0 + 5_000 + 12 * HOUR);
    assert_eq!(box_of(&seen, first_box).keep_until, Some(kept));

    // A carrier whose attempt is long over holds nothing.
    v.machine.later(HOLD_MOST_MS);
    let late = RefusalSeen {
        hold_until: Moment(v.now() + HOUR),
        ..disk
    };
    assert_eq!(denied(tell(&mut v, carrier, late)), words::INPUT_UNREADABLE);
}

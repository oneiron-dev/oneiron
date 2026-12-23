//! One placing pass over orders whose leads bound options, on a store in memory with the offers of two machines.

use super::super::encode;
use super::super::orders::{Binding, binding_key, workload_id_at};
use super::*;
use crate::fit::fixtures;
use crate::fleet::snapshot::{self, Disk, Load, Mount, Snapshot, State};
use crate::fleet::window::{JobOptions, OPTIONS, Start, Storage};
use crate::forms::{
    DeviceClaim, Difficulty, DispatchSeen, JobTicket, Limits, OrderClass, PlaceArgs, Request,
    ReturnPath, Sharing, Wishes, WorkloadPin,
};
use crate::{PACK, body, declaration, fleet, jobs};
use core_pack_api::base::fingerprint::{Purpose, file_hash};
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::rows::form;
use core_pack_api::rows::memory::{
    Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, WriteContext,
};
use core_pack_api::rows::scope::ScopeValue;
use core_pack_api::rows::store::{
    BlobHash, ByteRange, Change, Draft, KindDecl, Row, Stamp, View, Want,
};
use core_pack_api::{
    ActContext, ActInput, BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall,
};
use core_store::Store;
use serde::Serialize;

const MINUTE: u64 = 60_000;
const BATCH: Name = Name::new("batch");
/// By Japan's clock, on the epoch's day: the hours open at eleven there.
const TEN: u64 = 60 * MINUTE;
const ELEVEN: u64 = 120 * MINUTE;

/// A placing pass over these rows asks no port. Of Memory it asks one move: to put a row of the history of a wait.
struct Alone;
impl CoreCalls for Alone {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        unreachable!()
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        unreachable!()
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        unreachable!()
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!()
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!()
    }
    fn memory(&self) -> &dyn MemoryCalls {
        self
    }
}

impl MemoryCalls for Alone {
    fn put_table_row_in_batch(
        &self,
        _: &dyn View,
        _: &KindDecl,
        _: &WriteContext,
        row: Draft,
        _: &[RowKey],
        _: &Batch,
    ) -> Result<Batch, Refusal> {
        Ok(Batch::new().put(row))
    }
    fn put_record(
        &self,
        _: &dyn View,
        _: &KindDecl,
        _: &WriteContext,
        _: NewRecord,
    ) -> Result<(RecordId, Batch), Refusal> {
        unreachable!()
    }
    fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
        unreachable!()
    }
    fn read_row(&self, _: &dyn View, _: &RowKey) -> Option<Row> {
        unreachable!()
    }
    fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
        unreachable!()
    }
    fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
        unreachable!()
    }
}

fn id(label: &str) -> Id {
    Id::of(Purpose::new("gpu.window_test"), &[label.as_bytes()])
}

fn place() -> Place {
    Place::whole_world(id("work"))
}

fn row<T: Serialize>(key: RowKey, value: &T) -> Draft {
    Draft::in_form(key.clone(), key.table, place(), value).expect("a row of the pack")
}

/// A machine with one card, which `held` holds, seen at `at`.
fn machine(name: &str, held: bool, at: u64) -> Draft {
    let mut offer = fixtures::offer(id(name), vec![fixtures::gpu("card", 24_000)]);
    offer.seen_at = Moment(at);
    offer.facts.devices[0].held_by = held.then(|| id("somebody else's key"));
    row(RowKey::by_id(kinds::OFFER, id(name)), &offer)
}

/// The rows of one open order that takes a whole card, as its redemption left them.
struct Job {
    id: Id,
    ticket: JobTicket,
    rows: Vec<Draft>,
}

/// The mirror of the options row: its fields as they are stored.
#[derive(Serialize)]
struct Bound<'a> {
    ticket: [u8; 32],
    options: &'a JobOptions,
}

fn job(name: &str, placed_at: u64, options: Option<&JobOptions>) -> Job {
    let one_gpu = DeviceClaim {
        kind: Name::new("gpu"),
        count: 1,
        memory_mib: 0,
        features: Vec::new(),
        sharing: Sharing::Exclusive,
    };
    let pin = WorkloadPin {
        spec: name.as_bytes().to_vec(),
        request: Request {
            threads: 1,
            devices: vec![one_gpu],
            ..Request::default()
        },
        ..fixtures::pin()
    };
    let workload = workload_id_at(&place(), &pin);
    let (order, person, request) = (id(name), id("lead"), id("request"));
    let args = PlaceArgs {
        workload,
        request: None,
        cutoff_ms: Some(30 * MINUTE),
        limits: Limits::default(),
        wishes: Wishes::default(),
        class: OrderClass::Normal,
        wait: Wait::Until(Moment(24 * 60 * MINUTE)),
        retry_on: vec![],
        rent_from: None,
        after: None,
        output_to: Some(request),
    };
    let text = |text: &str| format!("{text} of {name}");
    let ticket = JobTicket {
        ticket: id(&text("ticket")),
        target: ReturnPath {
            place: place(),
            lead: person,
            carrier: id("carrier"),
            room: id("room"),
            request,
            task: id("task"),
            dispatch: id("given"),
            attempt: None,
            grant: id("grant"),
        },
        assignment: DispatchSeen {
            task: id("task"),
            place: place(),
            revision: 1,
            digest: file_hash(b"brief"),
            given: id("given"),
            by: person,
            to: id("carrier"),
            attempt: None,
            versions: vec![],
        },
        need: text("need"),
        prompt: text("prompt"),
        difficulty: Difficulty::Easy,
        deliverable: text("deliverable"),
        budget: 1,
        unit: "steps".into(),
        deadline: Moment(25 * 60 * MINUTE),
        entry: text("entry"),
        inputs: vec![],
        model: text("model"),
        revision: text("revision"),
        rule: text("rule"),
        verdict_file: text("verdict"),
        recipient: person,
        order: args.clone(),
    };
    let stored = OrderRow {
        workload,
        request: pin.request.clone(),
        cutoff_ms: args.cutoff_ms,
        limits: args.limits,
        wishes: args.wishes,
        class: args.class,
        wait: args.wait,
        retry_on: args.retry_on,
        rent_from: args.rent_from,
        after: args.after,
        output_to: args.output_to,
        network: pin.network.clone(),
        placed_at: Moment(placed_at),
    };
    let state = OrderStateRow {
        state: OrderState::Open {
            blocked: vec![],
            earliest: None,
        },
        tries_by_cause: BTreeMap::new(),
        retry_not_before: None,
    };
    let pinned = WorkloadRow {
        pin,
        withdrawn: false,
    };
    let binding = Binding {
        ticket: ticket.clone(),
        authorised_by: id("act"),
        placed: true,
    };
    let since = Moment(placed_at);
    let mut rows = vec![
        row(RowKey::by_id(kinds::WORKLOAD, workload), &pinned),
        row(RowKey::by_id(kinds::ORDER, order), &stored),
        row(part(kinds::OPEN, order, &[]), &OpenRow { since }),
        row(part(kinds::ORDER_STATE, order, &[]), &state),
        row(binding_key(order), &binding),
    ];
    if let Some(options) = options {
        rows.push(bound(order, &ticket, options));
    }
    Job {
        id: order,
        ticket,
        rows,
    }
}

fn bound(order: Id, ticket: &JobTicket, options: &JobOptions) -> Draft {
    let ticket = file_hash(&encode(ticket));
    row(part(OPTIONS, order, &[]), &Bound { ticket, options })
}

/// What one pass at `at` over `rows` does: the machine each order is placed on, and the states it writes.
struct Pass {
    placed: BTreeMap<Id, Id>,
    states: BTreeMap<Id, OrderState>,
}

fn pass(at: u64, rows: impl IntoIterator<Item = Draft>) -> Pass {
    let (store, mut write) = Store::open_in_memory();
    let stamp = Stamp {
        who: id("writer"),
        when: Moment(at),
        basis: id("before"),
        machine: id("home"),
    };
    let before = rows.into_iter().fold(Batch::new(), Batch::put);
    write
        .apply(Change::from_batch(before, &stamp))
        .expect("the rows stand");
    let mut settings: BTreeMap<Name, Value> = declaration()
        .keys
        .into_iter()
        .map(|key| (key.name, key.default))
        .collect();
    let listed = Value::List(vec![Value::Name(BATCH)]);
    settings.insert(crate::fleet::window::DEFERRED_KINDS, listed);
    let actor = pack_holder(&PACK);
    let cx = ActContext {
        actor,
        for_whom: actor,
        place: Place::whole_world(id("vault")),
        settings,
        at: Moment(at),
        act: id("pass"),
        scope: ScopeValue::nothing(actor.id, Moment(at)),
    };
    let frame = ActInput {
        args: encode(&()),
        ..ActInput::default()
    };
    let answer = body()
        .call(
            &jobs::LOOP_PLACE,
            &cx,
            &store.snapshot(),
            &frame.encode(),
            &Alone,
        )
        .expect("a pass");
    let report: PassReport = postcard::from_bytes(&answer.output).expect("the pass's report");
    let state = |want: &Want| match want {
        Want::Put(draft) if draft.key.table == kinds::ORDER_STATE => {
            let row: OrderStateRow = form::decode(&draft.body).expect("a state");
            Some((parted(&draft.key.key)?.0, row.state))
        }
        _ => None,
    };
    Pass {
        placed: report
            .placed
            .into_iter()
            .map(|(id, _, m)| (id, m))
            .collect(),
        states: answer.batch.wants.iter().filter_map(state).collect(),
    }
}

fn reasons(pass: &Pass, order: Id) -> Vec<(Name, Option<Id>)> {
    let Some(OrderState::Open { blocked, .. }) = pass.states.get(&order) else {
        panic!("the order waits: {:?}", pass.states)
    };
    let reason = |b: &Blocker| (b.word.clone(), b.machine);
    blocked.iter().map(reason).collect()
}

/// A job that waits for the hours takes no card from an order behind it, and is promised none: at the opening the
/// machines are judged by the offers of that moment.
#[test]
fn a_deferred_job_holds_no_card_and_its_machine_is_chosen_at_the_opening() {
    let options = JobOptions::of_kind(BATCH);
    let batch = job("batch", 1, Some(&options));
    let urgent = job("urgent", 2, None);
    let before = pass(
        TEN,
        [machine("near", false, TEN)]
            .into_iter()
            .chain(batch.rows.clone())
            .chain(urgent.rows),
    );
    assert_eq!(before.placed, BTreeMap::from([(urgent.id, id("near"))]));
    assert_eq!(reasons(&before, batch.id), [(words::WINDOW_CLOSED, None)]);
    for (near_held, chosen) in [(true, "far"), (false, "near")] {
        let offers = [
            machine("near", near_held, ELEVEN),
            machine("far", !near_held, ELEVEN),
        ];
        let after = pass(ELEVEN, offers.into_iter().chain(batch.rows.clone()));
        assert_eq!(after.placed, BTreeMap::from([(batch.id, id(chosen))]));
    }
}

/// The options count only with the very ticket they were bound with, and only when they read. Anything else keeps the
/// order waiting, in the hours and out of them, and never passes for an order with no options.
#[test]
fn options_that_are_not_proved_start_nothing() {
    let now = JobOptions {
        start: Start::Now,
        ..JobOptions::of_kind(BATCH)
    };
    let own = job("own", 1, Some(&now));
    let other = job("other", 1, None).ticket;
    let key = part(OPTIONS, own.id, &[]);
    let ordinary = own.rows[..own.rows.len() - 1].to_vec();
    for at in [TEN, ELEVEN] {
        let offered = |options: Option<Draft>| {
            let rows = ordinary.iter().cloned().chain(options);
            pass(at, rows.chain([machine("near", false, at)]))
        };
        for proved in [None, Some(bound(own.id, &own.ticket, &now))] {
            assert_eq!(offered(proved).placed.get(&own.id), Some(&id("near")));
        }
        for wrong in [
            bound(own.id, &other, &now),
            row(key.clone(), &"not options"),
        ] {
            let pass = offered(Some(wrong));
            assert!(pass.placed.is_empty());
            assert_eq!(reasons(&pass, own.id), [(words::INVALID_BINDING, None)]);
        }
    }
}

/// The storage a lead names is looked for in the machine's own snapshot, by its id or its role, in a lane the
/// order's place shares.
#[test]
fn a_named_storage_is_one_the_machine_itself_shows() {
    let disk = |mount: &str, role: &'static str, lane: Place| Disk {
        mount: Mount {
            id: id(mount),
            role: Name::new(role),
            volume: id("volume"),
            lane,
            floor: 0,
            booked: 0,
            quota: None,
        },
        reserve: 0,
        at: Moment(ELEVEN),
        age_ms: 0,
        state: State::Unsupported,
    };
    let head = Snapshot {
        stamp: snapshot::Stamp {
            machine: id("near"),
            membership: 1,
            boot: 1,
            seq: 1,
            at: Moment(ELEVEN),
        },
        age_ms: 0,
        stale: false,
        load: Load {
            threads: None,
            ram: None,
            unheld_mib: None,
            load_milli: None,
            pressure: None,
            cards: vec![],
            running: vec![],
            strengths: vec![],
        },
        places: vec![
            disk("ours", "scratch", place()),
            disk("theirs", "archive", Place::whole_world(id("elsewhere"))),
        ],
    };
    let shown = |storage: Storage| {
        let options = JobOptions {
            storage: Some(storage),
            ..JobOptions::of_kind(BATCH)
        };
        let job = job("needs a disk", 1, Some(&options));
        let mut rows = job.rows;
        rows.push(row(RowKey::by_id(fleet::HEAD, id("near")), &head));
        rows.extend([
            machine("near", false, ELEVEN),
            machine("far", false, ELEVEN),
        ]);
        let absent = reasons(&pass(ELEVEN, rows), job.id)
            .into_iter()
            .filter(|(word, _)| *word == words::STORAGE_ABSENT);
        let on: Vec<_> = absent.filter_map(|(_, machine)| machine).collect();
        // The machine that reported nothing shows nothing.
        assert!(on.contains(&id("far")));
        !on.contains(&id("near"))
    };
    assert!(shown(Storage::Mount(id("ours"))));
    assert!(shown(Storage::Role(Name::new("scratch"))));
    assert!(!shown(Storage::Role(Name::new("fast"))));
    assert!(!shown(Storage::Mount(id("theirs"))));
    assert!(!shown(Storage::Role(Name::new("archive"))));
}

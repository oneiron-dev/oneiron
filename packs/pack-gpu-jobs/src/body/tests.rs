//! Two acts that cross on one row, proved on a real store: the body answers a batch from a view of one moment, and
//! the store applies it over what another act committed since.

use super::orders::output_key;
use super::{Call, GpuBody, numbered, part};
use crate::forms::{AttemptPhase, AttemptRow, Decision, End, Limits, NETWORK_NONE, OpenRow, OrderClass, OrderRow, OrderState, OrderStateRow, OutputRow, PlacementRow, Request, Wait, Wishes};
use crate::{PACK, declaration, jobs, kinds, ports, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Change, Draft, RowKey, Stamp, View, Want};
use core_pack_api::{ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall, read_input};
use core_store::{Store, WriteHandle};
use serde::Serialize;
use std::collections::BTreeMap;

fn id(text: &str) -> Id {
    Id::of(Purpose::new("gpu.test_crossing"), &[text.as_bytes()])
}

/// No port answers: the pass under proof asks none (no offer, no box).
struct NoCalls;

impl CoreCalls for NoCalls {
    fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("no core in this test answers {verb}")))
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        PortAnswer::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("no core in this test answers {}", call.port)))
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "no core in this test stages bytes"))
    }
    fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "no core in this test reads bytes"))
    }
    fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
        unreachable!("the pack keeps no record of Memory")
    }
}

/// A provider whose terms were read at the first moment, and that counts the boxes it is asked for.
struct StaleProvider {
    ups: std::sync::atomic::AtomicUsize,
}

impl CoreCalls for StaleProvider {
    fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("no core in this test answers {verb}")))
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        if call.operation == ports::RENT_QUOTE {
            let terms = crate::forms::RentTerms { class: "one-card".into(), region: "region-one".into(), rate: 3, startup_ms: 60_000, teardown_ms: 30_000, rounding_ms: 1_000, provider_ends_box: true, quoted_at: Moment(0), kept_disk_rate: None };
            PortAnswer::Answered(postcard::to_allocvec(&terms).expect("plain data"))
        } else if call.operation == ports::RENT_UP {
            self.ups.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            PortAnswer::Answered(postcard::to_allocvec(&crate::forms::RentState::Asked).expect("plain data"))
        } else {
            PortAnswer::Refused(Refusal::new(words::NO_SUCH_ENTRY, format!("no port in this test answers {}", call.operation)))
        }
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "no core in this test stages bytes"))
    }
    fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "no core in this test reads bytes"))
    }
    fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
        unreachable!("the pack keeps no record of Memory")
    }
}

fn applied(write: &mut WriteHandle, batch: Batch, n: u64) -> Result<(), Refusal> {
    let stamp = Stamp { who: id("someone"), when: Moment(n), basis: id(&format!("act {n}")), machine: id("this machine") };
    write.apply(Change::from_batch(batch, &stamp)).map(|_| ())
}

/// One pass of the placing loop as the pack's own act, over `view`.
fn placing_pass(view: &dyn View, place: Place, at: u64) -> Answer {
    let actor = pack_holder(&PACK);
    let settings = declaration().keys.into_iter().map(|key| (key.name, key.default)).collect();
    let cx = ActContext { actor, for_whom: actor, place, settings, at: Moment(at), act: id(&format!("pass at {at}")), scope: ScopeValue::nothing(actor.id, Moment(at)) };
    GpuBody::new().call(&jobs::LOOP_PLACE, &cx, view, &ActInput::default().encode(), &NoCalls).expect("the pass answers")
}

/// The attempt's row has two writers, the placing loop and the serving loop. A placing pass that read the attempt
/// open on a machine whose offer is gone writes it unconfirmed; when the serving pass committed the end and the
/// output between that read and this commit, the placing pass's batch is refused whole: the end and the output
/// stand, and the pass after it reads the row again and writes no attempt.
#[test]
fn a_placing_pass_built_from_an_attempt_row_the_serving_pass_ended_meanwhile_is_refused_whole_and_the_end_and_the_output_stand() {
    let (store, mut write) = Store::open_in_memory();
    let (place, order, machine) = (Place::whole_world(id("home")), id("order"), id("machine"));
    fn row<T: Serialize>(key: RowKey, place: Place, value: &T) -> Draft {
        Draft::in_form(key.clone(), key.table, place, value).expect("a form of the pack")
    }
    let decision = Decision { options: Vec::new(), pick: String::new(), by: Name::new("gpu.decide.default"), why: String::new() };
    let attempt_key = numbered(kinds::ATTEMPT, order, 1);
    let running = AttemptRow {
        phase: AttemptPhase::Running,
        key: id("key"),
        machine,
        try_number: 1,
        cutoff_at: None,
        started_at: Moment(2),
        end: None,
        unconfirmed_since: None,
        launch_not_asked: false,
        lookup_erred_since: None,
        output_owed_since: None,
        scope_not_known: false,
    };
    let placed = Batch::new()
        .put(row(RowKey::by_id(kinds::ORDER, order), place, &OrderRow { workload: id("workload"), request: Request::default(), cutoff_ms: None, limits: Limits::default(), wishes: Wishes::default(), class: OrderClass::Normal, wait: Wait::Open, retry_on: Vec::new(), rent_from: None, after: None, output_to: None, network: NETWORK_NONE, placed_at: Moment(1) }))
        .put(row(part(kinds::OPEN, order, &[]), place, &OpenRow { since: Moment(1) }))
        .put(row(part(kinds::ORDER_STATE, order, &[]), place, &OrderStateRow { state: OrderState::Placed { n: 1 }, tries_by_cause: BTreeMap::new(), retry_not_before: None }))
        .put(row(numbered(kinds::PLACEMENT, order, 1), place, &PlacementRow { machine, devices: Vec::new(), box_id: None, hold: None, key: running.key, ranked: decision.clone(), placed: decision, at: Moment(1) }))
        .put(row(attempt_key.clone(), place, &running));
    applied(&mut write, placed, 1).expect("the rows of a placed order with a running attempt");

    // The placing pass reads here: the attempt is open, and its machine offers nothing.
    let read = store.snapshot();
    let pass = placing_pass(&read, place, 1_000_000);
    assert!(pass.batch.wants.iter().any(|want| matches!(want, Want::Put(draft) if draft.key == attempt_key)), "the pass writes the attempt unconfirmed");

    // Meanwhile the serving pass commits the end and the output.
    let ended = AttemptRow { phase: AttemptPhase::Ended, end: Some(End { cause: words::EXITED, occupied_ms: 5, exit: Some(0), checkpoint: None }), ..running };
    let output = OutputRow { hash: BlobHash::of(b"the bytes"), bytes: 9, declared: true, refused: None };
    let home = Batch::new().put(row(attempt_key.clone(), place, &ended)).put(row(output_key(order, 1, "model.bin"), place, &output));
    applied(&mut write, home, 2).expect("the serving pass's end and output");

    assert!(applied(&mut write, pass.batch, 3).is_err(), "a pass built from the row before the end is refused whole");
    let now = store.snapshot();
    assert_eq!(now.get(&attempt_key).and_then(|row| row.read_in_form::<AttemptRow>().ok()), Some(ended), "the end stands");
    assert_eq!(now.get(&output_key(order, 1, "model.bin")).and_then(|row| row.read_in_form::<OutputRow>().ok()), Some(output), "the output stands");

    // The pass after it takes the row again by itself: it reads the end, writes no attempt, and its batch lands.
    let next = placing_pass(&now, place, 1_030_000);
    assert!(!next.batch.wants.iter().any(|want| matches!(want, Want::Put(draft) if draft.key.table == kinds::ATTEMPT)));
    applied(&mut write, next.batch, 4).expect("the next pass lands");
}

/// A call of a port that names the row its request was made from is BOUND to that row, or it is not sent. With the
/// row not in the act's view the call went out unbound, silently: a held fill of it would have left on the Owner's
/// yes whatever became of the row. The core of this test answers every call that reaches it with its own word.
#[test]
fn a_port_call_that_names_a_row_the_act_is_not_shown_is_refused_and_does_not_reach_the_core() {
    let (store, _write) = Store::open_in_memory();
    let (view, place, actor) = (store.snapshot(), Place::whole_world(id("home")), pack_holder(&PACK));
    let cx = ActContext { actor, for_whom: actor, place, settings: BTreeMap::new(), at: Moment(1), act: id("an act"), scope: ScopeValue::nothing(actor.id, Moment(1)) };
    let declared = declaration();
    let entry = declared.verbs.iter().find(|verb| verb.name == jobs::LOOP_PLACE).expect("the loop's entry");
    let call = Call { cx: &cx, view: &view, core: &NoCalls, input: read_input(entry, &place, &ActInput::default().encode()).expect("an empty frame"), own: true };
    let down = PortCall::new(ports::RENT, ports::RENT_DOWN).filled_by(Name::new("a-provider"));
    let word = |answer: PortAnswer| match answer {
        PortAnswer::Refused(refusal) => refusal.word,
        other => panic!("refused: {other:?}"),
    };
    assert_eq!(word(call.call_of(&down, &[], Some(&RowKey::by_id(kinds::BOX, id("a box no row holds"))))), words::PORT_ROW_NOT_SHOWN, "the call names a row the view does not show: refused here, and the core is not called");
    assert_eq!(word(call.call_of(&down, &[], None)), words::NO_SUCH_ENTRY, "a call that names no row reaches the core");
}

// Loss guarded: money is spent whole on terms nobody re-read after they went stale.
#[test]
fn a_rent_quoted_from_stale_terms_is_refused_and_no_box_is_asked() {
    use crate::forms::RentArgs;
    use crate::{keys, verbs};
    use core_pack_api::decls::setting::Value;
    use std::sync::atomic::{AtomicUsize, Ordering};
    fn row<T: Serialize>(key: RowKey, place: Place, value: &T) -> Draft {
        Draft::in_form(key.clone(), key.table, place, value).expect("a form of the pack")
    }
    let (store, mut write) = Store::open_in_memory();
    let place = Place::whole_world(id("home"));
    let (order, line, account) = (id("order"), id("line"), id("account"));
    let placed = Batch::new()
        .put(row(RowKey::by_id(kinds::ORDER, order), place.clone(), &OrderRow { workload: id("workload"), request: Request::default(), cutoff_ms: Some(600_000), limits: Limits::default(), wishes: Wishes::default(), class: OrderClass::Normal, wait: Wait::Open, retry_on: Vec::new(), rent_from: Some(line), after: None, output_to: None, network: NETWORK_NONE, placed_at: Moment(1) }))
        .put(row(part(kinds::OPEN, order, &[]), place.clone(), &OpenRow { since: Moment(1) }));
    applied(&mut write, placed, 1).expect("an open order that may rent");
    let view = store.snapshot();
    let actor = pack_holder(&PACK);
    let mut settings: BTreeMap<Name, Value> = declaration().keys.into_iter().map(|key| (key.name, key.default)).collect();
    settings.insert(keys::QUOTE_VALID_MS, Value::Int(1_000));
    settings.insert(keys::RENT_KEEP_OUTPUT_MS, Value::Int(0));
    let entry = format!("stand-in/{}", account.to_hex());
    settings.insert(keys::RENT_ACCOUNTS, Value::Map([(entry, Value::List(vec![Value::Text(line.to_hex())]))].into()));
    let provider = StaleProvider { ups: AtomicUsize::new(0) };
    let args = RentArgs { order, n: 1, provider: Name::new("stand-in"), account, class: String::new(), region: String::new() };
    // The quote of those terms for this order: 691 whole seconds at the rate, nothing kept.
    let input = ActInput { args: postcard::to_allocvec(&args).expect("plain data"), amount: Some(3 * 691), payer: Some(line), ..ActInput::default() };
    let cx = ActContext { actor, for_whom: actor, place, settings, at: Moment(2_000_000), act: id("a rent"), scope: ScopeValue::nothing(actor.id, Moment(2_000_000)) };
    let answer = GpuBody::new().call(&verbs::BOX_RENT, &cx, &view, &input.encode(), &provider);
    let refusal = match answer {
        Err(refusal) => refusal,
        Ok(_) => panic!("terms read at 0 with a validity of 1000 refuse a rent at 2_000_000"),
    };
    assert_eq!(refusal.word, words::QUOTE_STALE, "{refusal:?}");
    assert_eq!(provider.ups.load(Ordering::SeqCst), 0, "no box was asked for");
}

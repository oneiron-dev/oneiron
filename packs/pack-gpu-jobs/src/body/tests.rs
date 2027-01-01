//! A stale placement cannot overwrite a committed end or its output. A paid call stays bound to
//! the order row it read and never reaches a provider after the quote has expired.

use super::orders::output_key;
use super::{Call, GpuBody, numbered, part};
use crate::forms::{
    AttemptPhase, AttemptRow, Decision, End, OpenRow, OrderRow, OrderState, OrderStateRow, OutputRow,
    PlacementRow, RentTerms, Request,
};
use crate::tests::{bytes, terms};
use crate::{PACK, declaration, jobs, kinds, ports, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Batch, BlobHash, Change, Draft, RowKey, Stamp, View, Want};
use core_pack_api::{
    ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, PortAnswer, PortCall, read_input,
};
use core_store::{Store, WriteHandle};
use proofs_host::models::{BodyAlone, Rows};
use serde::Serialize;
use std::collections::BTreeMap;

fn id(text: &str) -> Id {
    Id::of(Purpose::new("gpu.test_crossing"), &[text.as_bytes()])
}

fn row<T: Serialize>(key: RowKey, place: Place, value: &T) -> Draft {
    Draft::in_form(key.clone(), key.table, place, value).expect("a form of the pack")
}

fn open(place: Place, order: Id, payer: Option<Id>) -> Batch {
    let initial = OrderRow {
        workload: id("workload"),
        cutoff_ms: payer.map(|_| 600_000),
        rent_from: payer,
        placed_at: Moment(1),
        ..crate::fit::fixtures::order(Request::default())
    };
    Batch::new()
        .put(row(RowKey::by_id(kinds::ORDER, order), place, &initial))
        .put(row(part(kinds::OPEN, order, &[]), place, &OpenRow { since: Moment(1) }))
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
    let body = GpuBody::new();
    let core = BodyAlone::new(&body, cx, Rows::default(), []);
    body.call(&jobs::LOOP_PLACE, &core.cx, view, &ActInput::default().encode(), &core)
        .expect("the pass answers")
}

/// The attempt's row has two writers, the placing loop and the serving loop. A placing pass that read the attempt
/// open on a machine whose offer is gone writes it unconfirmed; when the serving pass committed the end and the
/// output between that read and this commit, the placing pass's batch is refused whole: the end and the output
/// stand, and the pass after it reads the row again and writes no attempt.
#[test]
fn a_placing_pass_built_from_an_attempt_row_the_serving_pass_ended_meanwhile_is_refused_whole_and_the_end_and_the_output_stand() {
    let (store, mut write) = Store::open_in_memory();
    let (place, order, machine) = (Place::whole_world(id("home")), id("order"), id("machine"));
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
    let placed = open(place, order, None)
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

/// An absent source row must stop the call before it reaches the core.
#[test]
fn a_port_call_that_names_a_row_the_act_is_not_shown_is_refused_and_does_not_reach_the_core() {
    let (place, actor) = (Place::whole_world(id("home")), pack_holder(&PACK));
    let cx = ActContext { actor, for_whom: actor, place, settings: BTreeMap::new(), at: Moment(1), act: id("an act"), scope: ScopeValue::nothing(actor.id, Moment(1)) };
    let declared = declaration();
    let entry = declared.verbs.iter().find(|verb| verb.name == jobs::LOOP_PLACE).expect("the loop's entry");
    let body = GpuBody::new();
    let refusal = PortAnswer::Refused(Refusal::new(words::NO_SUCH_ENTRY, "no provider"));
    let core = BodyAlone::new(&body, cx, Rows::default(), [refusal.clone()]);
    let call = Call {
        cx: &core.cx,
        view: &core.rows,
        core: &core,
        input: read_input(entry, &place, &ActInput::default().encode()).unwrap(),
        own: true,
    };
    let down = PortCall::new(ports::RENT, ports::RENT_DOWN).filled_by(Name::new("a-provider"));
    let missing = RowKey::by_id(kinds::BOX, id("a box no row holds"));
    let answer = call.call_of(&down, &[], Some(&missing));
    assert_eq!(answer.answered().unwrap_err().word, words::PORT_ROW_NOT_SHOWN);
    assert!(core.ports.borrow().is_empty());
    assert_eq!(call.call_of(&down, &[], None), refusal);
    assert_eq!(core.ports.into_inner(), [(down, vec![], None)]);
}

// Loss guarded: money is spent whole on terms nobody re-read after they went stale.
#[test]
fn a_rent_quoted_from_stale_terms_is_refused_and_no_box_is_asked() {
    use crate::forms::RentArgs;
    use crate::{keys, verbs};
    use core_pack_api::decls::setting::Value;
    let (store, mut write) = Store::open_in_memory();
    let place = Place::whole_world(id("home"));
    let (order, line, account) = (id("order"), id("line"), id("account"));
    let placed = open(place, order, Some(line));
    applied(&mut write, placed, 1).expect("an open order that may rent");
    let view = store.snapshot();
    let actor = pack_holder(&PACK);
    let mut settings: BTreeMap<Name, Value> = declaration().keys.into_iter().map(|key| (key.name, key.default)).collect();
    settings.insert(keys::QUOTE_VALID_MS, Value::Int(1_000));
    settings.insert(keys::RENT_KEEP_OUTPUT_MS, Value::Int(0));
    let entry = format!("stand-in/{}", account.to_hex());
    settings.insert(keys::RENT_ACCOUNTS, Value::Map([(entry, Value::List(vec![Value::Text(line.to_hex())]))].into()));
    let args = RentArgs { order, n: 1, provider: Name::new("stand-in"), account, class: String::new(), region: String::new() };
    // The quote of those terms for this order: 691 whole seconds at the rate, nothing kept.
    let input = ActInput { args: postcard::to_allocvec(&args).expect("plain data"), amount: Some(3 * 691), payer: Some(line), ..ActInput::default() };
    let cx = ActContext { actor, for_whom: actor, place, settings, at: Moment(2_000_000), act: id("a rent"), scope: ScopeValue::nothing(actor.id, Moment(2_000_000)) };
    let stale = RentTerms {
        class: "one-card".into(),
        region: "region-one".into(),
        quoted_at: Moment(0),
        ..terms()
    };
    let body = GpuBody::new();
    let quote = PortAnswer::Answered(bytes(&stale));
    let provider = BodyAlone::new(&body, cx, Rows::default(), [quote]);
    let rent = body.call(&verbs::BOX_RENT, &provider.cx, &view, &input.encode(), &provider);
    assert_eq!(rent.unwrap_err().word, words::QUOTE_STALE);
    let key = RowKey::by_id(kinds::ORDER, order);
    let revision = view.get(&key).unwrap().version();
    let source = BoundEnvelope::of_row(key, revision, actor.id);
    let calls = provider.ports.into_inner();
    assert_eq!(calls.len(), 1, "no box was asked for");
    let (port, _, bound) = &calls[0];
    let expected = PortCall::new(ports::RENT, ports::RENT_QUOTE).filled_by(args.provider);
    assert_eq!((port, bound), (&expected, &Some(source)));
}

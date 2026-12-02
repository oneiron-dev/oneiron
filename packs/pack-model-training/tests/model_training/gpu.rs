//! `train.start` against the REAL `gpu-jobs` pack, installed beside this one by the core's verb: the order is placed
//! under the run's own key, the same arguments again are answered that order, and every form this pack spells for a
//! verb of `gpu-jobs` reads and writes the same bytes as the crate's own.

use crate::harness::{home, notes, prepare};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use pack_model_training::forms::{RunOutcome, RunRef, RunSeen, RunState, StartArgs, gpu as ours};
use pack_model_training::{gpu as gpu_names, verbs, words};
use core_pack_api::rows::scope::Place;
use proofs_host::{Build, Vault, decode};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// A vault with the notes pack, this pack and `gpu-jobs`, each installed by the core's verb and a tick.
pub(crate) fn open_with_gpu() -> Vault {
    let build = Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body())
        .with_pack(pack_model_training::declaration(), pack_model_training::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_notes::declaration());
    vault.install(&pack_gpu_jobs::declaration());
    vault.install(&pack_model_training::declaration());
    vault
}

pub(crate) fn request() -> ours::Request {
    ours::Request { threads: 4, memory_mib: 8_000, disk_mib: 1_000, devices: Vec::new(), tools: Vec::new(), whole_machine: false }
}

/// A prepared run, started here by the Owner: its outcome.
pub(crate) fn started_here(vault: &mut Vault) -> RunOutcome {
    let rows = notes(vault, 12, "rows to train on");
    let cut = prepare(vault, rows);
    let base = crate::base::kept_base(vault);
    vault.owner(verbs::START, &StartArgs { run: cut.run, base, recipe: "lora-small".into(), request: request(), writes: crate::gpu::adapter_writes() }, home())
}

/// The orders `gpu-jobs` holds, as stored.
pub(crate) fn orders(vault: &mut Vault) -> usize {
    let n = vault.stored_rows().into_iter().filter(|(key, _)| key.table == pack_gpu_jobs::kinds::ORDER).count();
    vault.reopen();
    n
}

/// True when `value`, written with this pack's form `O`, reads with the crate's form `C` and is written back by it
/// to the same bytes: the two forms are the same bytes, field by field.
fn same_bytes<O: Serialize, C: Serialize + DeserializeOwned>(value: &O) -> bool {
    let bytes = postcard::to_allocvec(value).expect("our form encodes");
    postcard::from_bytes::<C>(&bytes).ok().and_then(|theirs| postcard::to_allocvec(&theirs).ok()) == Some(bytes)
}

fn output(answer: CallAnswer) -> Vec<u8> {
    match answer {
        CallAnswer::Done { output, .. } => output,
        other => panic!("the call is done: {other:?}"),
    }
}

/// This pack's place of a run, as `train.start` sends it, with the run's id as the caller's key.
fn our_place(workload: Id, run: Id) -> (ours::PlaceArgs, Vec<u8>) {
    let place = ours::PlaceArgs { workload, request: None, cutoff_ms: None, limits: ours::Limits::default(), wishes: ours::Wishes::default(), class: ours::OrderClass::Background, wait: ours::Wait::Open, retry_on: Vec::new(), rent_from: None, after: None, output_to: Some(run) };
    (place, run.to_stored().to_vec())
}

#[test]
fn against_the_real_gpu_jobs_a_start_places_one_order_under_the_runs_key_and_the_same_arguments_again_are_answered_that_order() {
    let mut vault = open_with_gpu();
    let started = started_here(&mut vault);
    let RunState::Ordered { order } = started.state else { panic!("a start here is ordered at gpu-jobs: {:?}", started.state) };
    assert_eq!(orders(&mut vault), 1, "one order stands");
    // The order as gpu-jobs reads it: placed for this run, of the workload the start pinned.
    let seen: pack_gpu_jobs::forms::OrderSeen = vault.owner(gpu_names::ORDER_READ, &pack_gpu_jobs::forms::OrderRef { order }, home());
    assert_eq!(seen.row.output_to, Some(started.run), "the order names the run its outputs go to");
    let workload: pack_gpu_jobs::forms::WorkloadSeen = vault.owner(pack_gpu_jobs::verbs::WORKLOAD_READ, &pack_gpu_jobs::forms::WorkloadRef { workload: seen.row.workload }, home());
    assert_eq!(workload.row.pin.scope_form.as_str(), "train.scope.trainer", "the trainer's scope runs it");
    // The SAME arguments again (the place a retry sends, byte for byte) are answered the order that stands.
    let again = output(vault.owner_answer(gpu_names::ORDER_PLACE, &our_place(seen.row.workload, started.run), home()));
    let outcome: pack_gpu_jobs::forms::OrderOutcome = decode(&again);
    assert_eq!(outcome.order, order, "the same key and arguments meet the same order");
    assert_eq!(postcard::to_allocvec(&decode::<ours::OrderOutcome>(&again)).expect("encodes"), again, "the place's answer reads in this pack's form, byte for byte");
    assert_eq!(orders(&mut vault), 1, "and no second order is placed");
    let run: RunSeen = vault.owner(verbs::READ, &RunRef { run: started.run }, home());
    assert_eq!(run.row.state, RunState::Ordered { order }, "the run keeps its one order");
}

#[test]
fn every_form_this_pack_spells_for_a_verb_of_gpu_jobs_is_the_crates_own_byte_for_byte() {
    let id = Id::of(pack_model_training::pure::PURPOSE_RUN, &[b"a run"]);
    let claim = ours::DeviceClaim { kind: Name::new("gpu"), count: 2, memory_mib: 16_000, features: vec!["bf16".into()], sharing: ours::Sharing::Shared };
    let request = ours::Request { devices: vec![claim], tools: vec![ours::Tool { name: "trainer".into(), version: "1".into() }], whole_machine: true, ..request() };
    let pin = ours::WorkloadPin { spec: b"spec".to_vec(), scope_form: Name::new("train.scope.trainer"), args: vec!["a".into()], request: request.clone(), network: Name::new("none"), require: vec![Name::new("gpu")], outputs: vec!["adapter_model.safetensors".into()], retry_safe: true, resumable: false };
    assert!(same_bytes::<_, pack_gpu_jobs::forms::WorkloadPin>(&pin), "gpu.workload.pin's input");
    assert!(same_bytes::<_, pack_gpu_jobs::forms::WorkloadRef>(&ours::WorkloadRef { workload: id }), "gpu.workload.pin's answer");
    let (place, key) = our_place(id, id);
    let place = ours::PlaceArgs { request: Some(request), cutoff_ms: Some(9), limits: ours::Limits { machines: vec![id], devices: vec!["gpu0".into()], caps: vec!["c".into()] }, wishes: ours::Wishes { machine: Some(id), warm: vec![ours::WarmInput { name: "w".into(), is_cache: true }], role: "r".into() }, retry_on: vec![Name::new("gpu.lost")], after: Some(id), ..place };
    assert!(same_bytes::<_, (pack_gpu_jobs::forms::PlaceArgs, Vec<u8>)>(&(place, key)), "gpu.order.place's input with the caller's key");
    assert!(same_bytes::<_, pack_gpu_jobs::forms::OrderOutcome>(&ours::OrderOutcome { order: id, state: ours::OrderState::GivenUp { why: words::ORDER_REFUSED } }), "gpu.order.place's and gpu.order.cancel's answer");
    assert!(same_bytes::<_, pack_gpu_jobs::forms::CancelArgs>(&ours::CancelArgs { order: id, why: Name::new("train.cancelled"), key: None }), "gpu.order.cancel's input");
    assert!(same_bytes::<_, pack_gpu_jobs::forms::CancelArgs>(&ours::CancelArgs { order: id, why: words::GIVEN_UP, key: Some(id.to_stored().to_vec()) }), "gpu.order.cancel's input by the caller's key");
    assert!(same_bytes::<_, pack_gpu_jobs::forms::CallerKey>(&id.to_stored().to_vec()), "gpu.order.by_key's input");
    assert_eq!((gpu_names::ORDER_BY_KEY, gpu_names::NO_ORDER_UNDER_KEY), (pack_gpu_jobs::verbs::ORDER_BY_KEY, pack_gpu_jobs::words::NO_ORDER_UNDER_KEY), "the read's and the word's names");
    assert!(same_bytes::<_, pack_gpu_jobs::forms::OrderRef>(&ours::OrderRef { order: id }), "gpu.order.read's input");
    let listed = vec![ours::OrderListed { order: id, class: ours::OrderClass::Background, state: ours::OrderState::Placed { n: 2 } }];
    assert!(same_bytes::<_, Vec<pack_gpu_jobs::forms::OrderListed>>(&listed), "gpu.order.list's answer");
    assert!(same_bytes::<_, pack_gpu_jobs::forms::OutputAsk>(&ours::OutputAsk { order: id, n: 1, name: Some("adapter_config.json".into()), from: 3, len: 4 }), "gpu.output.read's input");
    let row = ours::OutputRow { hash: core_pack_api::rows::store::BlobHash::of(b"x"), bytes: 1, declared: true, refused: None };
    assert!(same_bytes::<_, pack_gpu_jobs::forms::OutputsSeen>(&ours::OutputsSeen { outputs: vec![(1, "adapter_config.json".into(), row)], bytes: b"x".to_vec() }), "gpu.output.read's answer");
}

/// One act of a person's, its ask confirmed by the Owner when it is held, and the ticks that resume it: what those
/// ticks refused.
fn as_person<T: Serialize>(vault: &mut Vault, key: &core_secret::KeyHandle, verb: Name, args: &T) -> (CallAnswer, Vec<core_pack_api::base::register::Refusal>) {
    as_person_at(vault, key, verb, args, home())
}

/// The same, at `place`.
fn as_person_at<T: Serialize>(vault: &mut Vault, key: &core_secret::KeyHandle, verb: Name, args: &T, place: Place) -> (CallAnswer, Vec<core_pack_api::base::register::Refusal>) {
    let answer = vault.call_as(key, verb, args, place);
    let refused = match &answer {
        CallAnswer::Held { .. } => vault.confirm_every_open_ask().1,
        CallAnswer::Refused { refusal, .. } => vec![refusal.clone()],
        _ => Vec::new(),
    };
    (answer, refused)
}

/// A run stopped between its pin and its place: a person who holds `train.start` but not `gpu.order.place` (no
/// member's role) has the binding committed and the place refused by gpu-jobs. The vault, the person, their holder,
/// the start they sent, the workload the pin stored, and the run's place.
pub(crate) struct Stopped {
    vault: Vault,
    person: proofs_host::LetIn,
    holder: core_pack_api::decls::grant::Holder,
    start: StartArgs,
    workload: Id,
    place: Place,
}

pub(crate) fn stopped_between_the_pin_and_the_place() -> Stopped {
    stopped_at(None)
}

/// The same, with the run prepared and started at a project of that name started inside home (`None`: at home).
fn stopped_at(project: Option<&str>) -> Stopped {
    stopped_in(open_with_gpu(), project)
}

/// The same, in this vault.
fn stopped_in(mut vault: Vault, project: Option<&str>) -> Stopped {
    let place = project.map_or_else(home, |name| vault.start_project(name, home().world));
    let person = vault.let_in("a person", None);
    let holder = core_pack_api::decls::grant::Holder::person(person.person.0);
    let powers = [pack_notes::verbs::PUT, core_pack_api::decls::grant::powers::READ, verbs::PREPARE, verbs::START, verbs::PIN_DISPATCH, gpu_names::WORKLOAD_PIN];
    vault.give(holder.clone(), None, &powers, core_grant::Reach::At(home()));
    // The Owner's own row "reversible work never asks": the place is refused for the power alone, not held.
    vault.never_ask_for_reversible_work();
    let put = |i| pack_notes::forms::PutArgs { text: format!("a person's own words {i}") };
    let rows: Vec<_> = (0..12).map(|i| core_pack_api::rows::memory::record_key(core_pack_api::rows::memory::RecordId(vault.done_by::<_, pack_notes::forms::PutOutput>(Some(person.key), pack_notes::verbs::PUT, &put(i), place).note))).collect();
    let prepare = pack_model_training::forms::PrepareArgs { seat: pack_model_training::forms::Seat::Role { role: "chat".into() }, rows, held_out_permille: 300 };
    as_person_at(&mut vault, &person.key, verbs::PREPARE, &prepare, place);
    let runs: pack_model_training::forms::Runs = vault.owner(verbs::LIST, &(), place);
    let [prepared] = runs.runs.as_slice() else { panic!("one run: {:?}", runs.runs) };
    let start = StartArgs { run: prepared.run, base: crate::base::kept_base(&mut vault), recipe: "lora-small".into(), request: request(), writes: crate::gpu::adapter_writes() };
    let (_, refused) = as_person_at(&mut vault, &person.key, verbs::START, &start, place);
    assert!(refused.iter().any(|r| r.why.contains(gpu_names::ORDER_PLACE.as_str())), "the place was refused: {refused:?}");
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: prepared.run }, place);
    let RunState::Dispatching { key, workload: Some(workload) } = seen.row.state else { panic!("the binding was committed before the place: {:?}", seen.row.state) };
    assert_eq!((key, orders(&mut vault)), (prepared.run, 0), "and no order stands");
    Stopped { vault, person, holder, start, workload, place }
}

/// When the Owner has given the power, a later start places the order from the STORED workload, under the run's
/// key: one order, of that workload.
#[test]
fn a_start_stopped_between_the_pin_and_the_place_is_placed_later_from_the_stored_workload_as_one_order() {
    let Stopped { mut vault, person, holder, start, workload, .. } = stopped_between_the_pin_and_the_place();
    let prepared = RunRef { run: start.run };
    vault.give(holder, None, &[gpu_names::ORDER_PLACE], core_grant::Reach::At(home()));
    // The later start names another base and another recipe: nothing new is chosen, the stored workload is placed.
    let again = StartArgs { recipe: "another-recipe".into(), ..start };
    let (_, refused) = as_person(&mut vault, &person.key, verbs::START, &again);
    assert!(refused.is_empty(), "the later start is taken: {refused:?}");
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: prepared.run }, home());
    let RunState::Ordered { order } = seen.row.state else { panic!("the later start placed the order: {:?}", seen.row.state) };
    assert_eq!((seen.row.recipe.as_str(), orders(&mut vault)), ("lora-small", 1), "one order, of the pinned binding");
    let read: pack_gpu_jobs::forms::OrderSeen = vault.owner(gpu_names::ORDER_READ, &pack_gpu_jobs::forms::OrderRef { order }, home());
    assert_eq!(read.row.workload, workload, "placed from the stored workload");
}

/// A cancel never places (the reading's MED at the cancel): the Owner's cancel of a run another person left
/// dispatching cannot read the order under that person's key, so it is refused by its own word, places nothing and
/// the run stays dispatching; the starter's cancel reads `gpu.order.by_key`, finds none, and ends the run cancelled
/// with nothing placed.
#[test]
fn a_cancel_of_a_run_still_dispatching_places_no_order_and_only_the_starters_cancel_settles_it() {
    let Stopped { mut vault, person, holder, start, .. } = stopped_between_the_pin_and_the_place();
    let answer = vault.owner_answer(verbs::CANCEL, &RunRef { run: start.run }, home());
    assert_eq!(orders(&mut vault), 0, "the cancel placed no order");
    assert_eq!(proofs_host::refused(answer).word, words::DISPATCH_NOT_SETTLED, "refused by its own word");
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: start.run }, home());
    assert!(matches!(seen.row.state, RunState::Dispatching { .. }), "the run stays dispatching: {:?}", seen.row.state);
    vault.give(holder, None, &[verbs::CANCEL, gpu_names::ORDER_BY_KEY, gpu_names::ORDER_CANCEL], core_grant::Reach::At(home()));
    let (_, refused) = as_person(&mut vault, &person.key, verbs::CANCEL, &RunRef { run: start.run });
    assert!(refused.is_empty(), "the starter's cancel is taken: {refused:?}");
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: start.run }, home());
    assert_eq!((seen.row.state, orders(&mut vault)), (RunState::Cancelled, 0), "cancelled, nothing placed");
}

/// The powers a run's starter holds to give it up: the verb, and the read and the cancel of gpu-jobs it reaches.
fn may_give_up(vault: &mut Vault, holder: core_pack_api::decls::grant::Holder) {
    vault.give(holder, None, &[verbs::GIVE_UP, gpu_names::ORDER_BY_KEY, gpu_names::ORDER_CANCEL], core_grant::Reach::At(home()));
}

/// The rows of one kind of gpu-jobs, as stored.
fn gpu_rows(vault: &mut Vault, kind: Name) -> Vec<core_pack_api::rows::store::RowKey> {
    let keys = vault.stored_rows().into_iter().map(|(key, _)| key).filter(|key| key.table == kind).collect();
    vault.reopen();
    keys
}

/// Every run has an exit (the reading's MED at `running`), and no order runs behind a run given up (READY's MED of
/// the third mend): the run's starter gives up a run dispatching here whose order was never placed, by a one-way verb
/// that names its loss; the read by the run's key finds no order, nothing is placed and nothing cancelled, and the
/// discard takes the run whole. (The Owner's own give-up of a run another started has its own door below.)
#[test]
fn a_give_up_with_no_order_under_the_runs_key_places_nothing_and_cancels_nothing_and_the_discard_follows() {
    let decl = pack_model_training::declaration();
    let give_up = decl.verbs.iter().find(|v| v.name == verbs::GIVE_UP).expect("the verb is declared");
    assert!(matches!(&give_up.access, core_pack_api::Access::Write { undo: core_pack_api::Undo::OneWay, .. }), "one-way: {:?}", give_up.access);
    assert_eq!(give_up.losses, vec![core_pack_api::decls::setting::Loss::DataWithNoCopy], "the copy at the service is named as a loss");
    let Stopped { mut vault, person, holder, start, .. } = stopped_between_the_pin_and_the_place();
    may_give_up(&mut vault, holder);
    let (_, refused) = as_person(&mut vault, &person.key, verbs::GIVE_UP, &RunRef { run: start.run });
    assert!(refused.is_empty(), "the starter's give-up is taken: {refused:?}");
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: start.run }, home());
    assert_eq!(seen.row.state, RunState::GivenUp { why: words::GIVEN_UP }, "the run is given up");
    assert_eq!((orders(&mut vault), gpu_rows(&mut vault, pack_gpu_jobs::kinds::CANCEL).len()), (0, 0), "nothing placed, nothing cancelled");
    let answer = vault.owner_answer(verbs::DISCARD, &RunRef { run: start.run }, home());
    vault.done_or_confirmed(answer, &verbs::DISCARD);
    assert_eq!(proofs_host::refused(vault.owner_answer(verbs::READ, &RunRef { run: start.run }, home())).word, words::NO_SUCH_RUN, "and discarded");
    assert_eq!(orders(&mut vault), 0, "nothing was placed on the way");
}

/// READY's MED of the third mend: a give-up of a run still dispatching here while its order stands at gpu-jobs (the
/// place committed, the start's own write did not) cancels that order ONCE, by the run's key, and only then is the
/// run given up: no order keeps running, and no money is spent, behind a run its starter gave up.
#[test]
fn a_give_up_while_the_runs_order_stands_at_gpu_jobs_cancels_that_order_once_by_the_runs_key() {
    let Stopped { mut vault, person, holder, start, workload, .. } = stopped_between_the_pin_and_the_place();
    vault.give(holder.clone(), None, &[gpu_names::ORDER_PLACE], core_grant::Reach::At(home()));
    // The order the start would have placed, under the run's key and for its starter: it stands, the run dispatches.
    let (_, refused) = as_person(&mut vault, &person.key, gpu_names::ORDER_PLACE, &our_place(workload, start.run));
    assert!(refused.is_empty(), "the order is placed: {refused:?}");
    let stood = gpu_rows(&mut vault, pack_gpu_jobs::kinds::ORDER);
    let [order] = stood.as_slice() else { panic!("one order stands: {stood:?}") };
    let order = Id::from_stored(&order.key).expect("an order's key is its id");
    may_give_up(&mut vault, holder);
    let (_, refused) = as_person(&mut vault, &person.key, verbs::GIVE_UP, &RunRef { run: start.run });
    assert!(refused.is_empty(), "the give-up is taken: {refused:?}");
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: start.run }, home());
    assert_eq!(seen.row.state, RunState::GivenUp { why: words::GIVEN_UP }, "the run is given up");
    let read: pack_gpu_jobs::forms::OrderSeen = vault.owner(gpu_names::ORDER_READ, &pack_gpu_jobs::forms::OrderRef { order }, home());
    assert_eq!(read.state.state, pack_gpu_jobs::forms::OrderState::Cancelled, "the order is cancelled");
    assert_eq!(read.cancelled.map(|c| c.why), Some(words::GIVEN_UP), "by the give-up");
    assert_eq!((orders(&mut vault), gpu_rows(&mut vault, pack_gpu_jobs::kinds::CANCEL).len()), (1, 1), "one order, cancelled once");
}

/// The twin of the cancel's fault: gpu-jobs keeps a key's order for the one the act is for, so the Owner's start of a
/// run another person pinned would place a SECOND order under the same key. It is refused, and places nothing.
#[test]
fn another_persons_start_of_a_run_still_dispatching_places_no_second_order_under_the_runs_key() {
    let Stopped { mut vault, start, .. } = stopped_between_the_pin_and_the_place();
    let answer = vault.owner_answer(verbs::START, &start, home());
    assert_eq!(orders(&mut vault), 0, "the Owner's start placed no order of its own");
    assert_eq!(proofs_host::refused(answer).word, words::DISPATCH_NOT_SETTLED);
}

/// The reading's first HIGH: gpu-jobs keeps a keyed order at the place of the act that placed it, and a nested call
/// runs at the act's own place. A run prepared and started at a project inside home, its order standing there: the
/// starter's give-up at home is refused by its own word, cancels nothing and leaves the run dispatching; the give-up
/// at the run's own place cancels that order once, by the run's key.
#[test]
fn a_give_up_from_a_place_that_holds_the_runs_place_is_refused_and_at_the_runs_own_place_cancels_its_order_once() {
    let Stopped { mut vault, person, holder, start, workload, place } = stopped_at(Some("a project inside home"));
    vault.give(holder.clone(), None, &[gpu_names::ORDER_PLACE], core_grant::Reach::At(home()));
    let (_, refused) = as_person_at(&mut vault, &person.key, gpu_names::ORDER_PLACE, &our_place(workload, start.run), place);
    assert!(refused.is_empty(), "the order is placed at the run's place: {refused:?}");
    let stood = gpu_rows(&mut vault, pack_gpu_jobs::kinds::ORDER);
    let [order] = stood.as_slice() else { panic!("one order stands: {stood:?}") };
    let order = Id::from_stored(&order.key).expect("an order's key is its id");
    may_give_up(&mut vault, holder);
    let (_, refused) = as_person_at(&mut vault, &person.key, verbs::GIVE_UP, &RunRef { run: start.run }, home());
    assert_eq!(refused.iter().map(|r| r.word.clone()).collect::<Vec<_>>(), vec![words::DISPATCH_NOT_SETTLED], "refused at home");
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: start.run }, place);
    assert!(matches!(seen.row.state, RunState::Dispatching { .. }), "nothing given up: {:?}", seen.row.state);
    assert_eq!(gpu_rows(&mut vault, pack_gpu_jobs::kinds::CANCEL).len(), 0, "nothing cancelled");
    let (_, refused) = as_person_at(&mut vault, &person.key, verbs::GIVE_UP, &RunRef { run: start.run }, place);
    assert!(refused.is_empty(), "the give-up at the run's place is taken: {refused:?}");
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: start.run }, place);
    assert_eq!(seen.row.state, RunState::GivenUp { why: words::GIVEN_UP }, "the run is given up");
    let read: pack_gpu_jobs::forms::OrderSeen = vault.owner(gpu_names::ORDER_READ, &pack_gpu_jobs::forms::OrderRef { order }, place);
    assert_eq!((read.state.state, read.cancelled.map(|c| c.why)), (pack_gpu_jobs::forms::OrderState::Cancelled, Some(words::GIVEN_UP)), "cancelled by the give-up");
    assert_eq!((orders(&mut vault), gpu_rows(&mut vault, pack_gpu_jobs::kinds::CANCEL).len()), (1, 1), "one order, cancelled once");
}

/// The reading's MED "no run is left with no way out": the starter holds no `train.give_up` and the run's order
/// stands under the starter's key. The Owner's own give-up finds that order by gpu-jobs' list and read (its
/// `output_to` is the run), cancels it once BY ITS ID, and the run is given up.
#[test]
fn the_owners_give_up_of_a_run_another_started_finds_its_order_by_gpu_jobs_list_and_cancels_it_by_its_id() {
    let Stopped { mut vault, person, holder, start, workload, .. } = stopped_between_the_pin_and_the_place();
    vault.give(holder, None, &[gpu_names::ORDER_PLACE], core_grant::Reach::At(home()));
    let (_, refused) = as_person(&mut vault, &person.key, gpu_names::ORDER_PLACE, &our_place(workload, start.run));
    assert!(refused.is_empty(), "the order is placed under the starter's key: {refused:?}");
    let stood = gpu_rows(&mut vault, pack_gpu_jobs::kinds::ORDER);
    let [order] = stood.as_slice() else { panic!("one order stands: {stood:?}") };
    let order = Id::from_stored(&order.key).expect("an order's key is its id");
    let answer = vault.owner_answer(verbs::GIVE_UP, &RunRef { run: start.run }, home());
    vault.done_or_confirmed(answer, &verbs::GIVE_UP);
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: start.run }, home());
    assert_eq!(seen.row.state, RunState::GivenUp { why: words::GIVEN_UP }, "the run is given up");
    let read: pack_gpu_jobs::forms::OrderSeen = vault.owner(gpu_names::ORDER_READ, &pack_gpu_jobs::forms::OrderRef { order }, home());
    assert_eq!((read.state.state, read.cancelled.map(|c| c.why)), (pack_gpu_jobs::forms::OrderState::Cancelled, Some(words::GIVEN_UP)), "cancelled by the give-up");
    assert_eq!((orders(&mut vault), gpu_rows(&mut vault, pack_gpu_jobs::kinds::CANCEL).len()), (1, 1), "one order, cancelled once");
}

/// A start whose place waits on the Owner's yes (his own row "always ask" for the rows of gpu-jobs), and the
/// starter's `end` (`train.give_up` or `train.cancel`) before the yes: it finds no order under the run's key and ends
/// the run. The vault and the run.
fn a_held_place_ended_by(end: Name) -> (Vault, Id) {
    let Stopped { mut vault, person, holder, start, .. } = stopped_between_the_pin_and_the_place();
    vault.give(holder.clone(), None, &[gpu_names::ORDER_PLACE, verbs::CANCEL], core_grant::Reach::At(home()));
    may_give_up(&mut vault, holder);
    ask_for_every_gpu_row(&mut vault);
    let answer = vault.call_as(&person.key, verbs::START, &start, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the place waits on the Owner's yes: {answer:?}");
    let (_, refused) = as_person(&mut vault, &person.key, end.clone(), &RunRef { run: start.run });
    assert!(refused.is_empty(), "the {end} is taken: {refused:?}");
    (vault, start.run)
}

/// The Owner's own row "always ask" for the rows of gpu-jobs: a place or a cancel at gpu-jobs waits on his yes.
fn ask_for_every_gpu_row(vault: &mut Vault) {
    use core_checkin::{Author, Mode, ModeRow, Subject, Whom, mode_row_id};
    let (about, whom, author) = (Subject::Effect(pack_gpu_jobs::effects::ROWS), Whom::Everyone, Author::PolicyHolder(vault.owner_person()));
    let row = ModeRow { id: mode_row_id(&about, &core_grant::Reach::Vault, &whom, &author), about, at: core_grant::Reach::Vault, whom, mode: Mode::AlwaysAsk, author };
    let checkin = core_gate::core_body::part_b::checkin::WRITE_MODE_ROW;
    let written = vault.owner_answer(checkin.clone(), &core_gate::core_body::part_b::checkin::ModeChange::Put(row), core_vault::log::log_place());
    vault.done_or_confirmed(written, &checkin);
}

/// The yes of the held place, then the yes of the cancel the resumed start asks for (the same row asks for it): the
/// order the yes placed under the run's key stands cancelled with `why`, the only order, and nothing runs behind it.
fn the_yes_leaves_the_keyed_order_cancelled(vault: &mut Vault, why: Name) {
    let (_, refused) = vault.confirm_every_open_ask();
    let (_, more) = vault.confirm_every_open_ask();
    let stood = gpu_rows(vault, pack_gpu_jobs::kinds::ORDER);
    let [key] = stood.as_slice() else { panic!("the yes placed the one order under the run's key: {stood:?}") };
    let order = Id::from_stored(&key.key).expect("an order's key is its id");
    let read: pack_gpu_jobs::forms::OrderSeen = vault.owner(gpu_names::ORDER_READ, &pack_gpu_jobs::forms::OrderRef { order }, home());
    assert_eq!((read.state.state, read.cancelled.map(|c| c.why)), (pack_gpu_jobs::forms::OrderState::Cancelled, Some(why)), "no order stands behind the run: {refused:?} {more:?}");
}

/// The reading's second HIGH (Landing 61): a start whose place waits on the Owner's yes, and the starter's give-up
/// before the yes: the give-up finds no order under the run's key and ends the run. The yes then places the order
/// under that key and resumes the start, which finds the run given up and cancels the order BY THE KEY before it
/// refuses: no order stands behind the run given up.
#[test]
fn a_held_place_whose_run_is_given_up_before_the_yes_leaves_no_order_standing_behind_the_run() {
    let (mut vault, run) = a_held_place_ended_by(verbs::GIVE_UP);
    the_yes_leaves_the_keyed_order_cancelled(&mut vault, words::GIVEN_UP);
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run }, home());
    assert_eq!(seen.row.state, RunState::GivenUp { why: words::GIVEN_UP }, "the run stays given up");
}

/// The third reading's HIGH: money behind a DISCARDED run. The held place, the starter's give-up (or, the twin, their
/// cancel) before the yes, then the Owner's discard, which deletes the run's row; the yes places the order under the
/// run's key and resumes the start, which finds no row and still cancels that order by the key before it refuses:
/// nothing is billed behind no run.
#[test]
fn a_held_place_whose_run_is_given_up_or_cancelled_and_discarded_before_the_yes_leaves_no_order_behind_no_run() {
    for (end, why) in [(verbs::GIVE_UP, words::NO_SUCH_RUN), (verbs::CANCEL, words::NO_SUCH_RUN)] {
        let (mut vault, run) = a_held_place_ended_by(end.clone());
        let answer = vault.owner_answer(verbs::DISCARD, &RunRef { run }, home());
        vault.done_or_confirmed(answer, &verbs::DISCARD);
        assert_eq!(proofs_host::refused(vault.owner_answer(verbs::READ, &RunRef { run }, home())).word, words::NO_SUCH_RUN, "discarded after the {end}");
        the_yes_leaves_the_keyed_order_cancelled(&mut vault, why);
    }
}

/// The files the tests' own adapter recipe writes, by the names the trainer's scope lists at the end.
pub(crate) fn adapter_writes() -> Vec<(pack_model_training::forms::FileKind, String)> {
    use pack_model_training::forms::FileKind;
    vec![(FileKind::Weights, "adapter_model.safetensors".into()), (FileKind::AdapterConfig, "adapter_config.json".into())]
}

/// HIGH 3's half: the trainer's workload names, as the outputs gpu-jobs keeps, the files the RECIPE writes (an
/// adapter's for an adapter recipe), never the base's; an output the pin does not name is dropped there.
#[test]
fn a_local_order_of_an_adapter_recipe_names_the_adapters_files_as_its_outputs_not_the_bases() {
    let mut vault = open_with_gpu();
    let started = started_here(&mut vault);
    let RunState::Ordered { order } = started.state else { panic!("ordered: {:?}", started.state) };
    let seen: pack_gpu_jobs::forms::OrderSeen = vault.owner(gpu_names::ORDER_READ, &pack_gpu_jobs::forms::OrderRef { order }, home());
    let workload: pack_gpu_jobs::forms::WorkloadSeen = vault.owner(pack_gpu_jobs::verbs::WORKLOAD_READ, &pack_gpu_jobs::forms::WorkloadRef { workload: seen.row.workload }, home());
    assert_eq!(workload.row.pin.outputs, adapter_writes().into_iter().map(|(_, name)| name).collect::<Vec<_>>(), "the adapter's files are the outputs kept");
}

/// A vault with `gpu-jobs` served by the test's trainer scope, its machine execution on: an order is placed and its
/// attempt launched by the ticks.
fn open_with_a_trainer_scope() -> Vault {
    use crate::trainer_scope;
    let (scope, scope_body) = trainer_scope::filler();
    let build = Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body())
        .with_pack(pack_model_training::declaration(), pack_model_training::body())
        .with_pack(scope.clone(), scope_body);
    let mut vault = Vault::open(build);
    for d in [pack_notes::declaration(), pack_gpu_jobs::declaration(), pack_model_training::declaration(), scope] {
        vault.install(&d);
    }
    let set = |vault: &mut Vault, key: Name, value: core_pack_api::decls::setting::Value| {
        let answer = vault.set(None, key, value);
        vault.done_or_confirmed(answer, &core_gate::core_body::part_a::setting::SET);
    };
    set(&mut vault, pack_gpu_jobs::keys::SCOPE_FILLED_BY, core_pack_api::decls::setting::Value::Text(trainer_scope::FILLER.into()));
    set(&mut vault, pack_gpu_jobs::keys::MACHINE_EXECUTION, core_pack_api::decls::setting::Value::Name(Name::new("on")));
    vault
}

/// The reading's LOW at the give-up: an order under the run's key that is DONE is a finished, paid result. The
/// starter's give-up does not throw it away: the run becomes `Ordered` by it, nothing is cancelled, and the take
/// brings the result home.
#[test]
fn a_give_up_that_finds_the_runs_order_done_makes_the_run_ordered_and_the_take_brings_the_result_home() {
    use crate::trainer_scope::{FINISH, Finish};
    let Stopped { mut vault, person, holder, start, workload, .. } = stopped_in(open_with_a_trainer_scope(), None);
    vault.give(holder.clone(), None, &[gpu_names::ORDER_PLACE], core_grant::Reach::At(home()));
    let (_, refused) = as_person(&mut vault, &person.key, gpu_names::ORDER_PLACE, &our_place(workload, start.run));
    assert!(refused.is_empty(), "the order is placed: {refused:?}");
    let stood = gpu_rows(&mut vault, pack_gpu_jobs::kinds::ORDER);
    let [order] = stood.as_slice() else { panic!("one order stands: {stood:?}") };
    let order = Id::from_stored(&order.key).expect("an order's key is its id");
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    let seen: pack_gpu_jobs::forms::OrderSeen = vault.owner(gpu_names::ORDER_READ, &pack_gpu_jobs::forms::OrderRef { order }, home());
    let [(1, placement)] = seen.placements.as_slice() else { panic!("one placement: {seen:?}") };
    let files: Vec<(String, Vec<u8>)> = vec![("adapter_model.safetensors".into(), b"an adapter's weights".to_vec()), ("adapter_config.json".into(), b"{\"r\":8}".to_vec())];
    proofs_host::done(vault.owner_answer(FINISH, &Finish { key: placement.key, outputs: files }, core_vault::log::log_place()), &FINISH);
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    let read: pack_gpu_jobs::forms::OrderSeen = vault.owner(gpu_names::ORDER_READ, &pack_gpu_jobs::forms::OrderRef { order }, home());
    assert_eq!(read.state.state, pack_gpu_jobs::forms::OrderState::Done, "the order is done");
    may_give_up(&mut vault, holder);
    let (_, refused) = as_person(&mut vault, &person.key, verbs::GIVE_UP, &RunRef { run: start.run });
    assert!(refused.is_empty(), "the give-up is taken: {refused:?}");
    let run: RunSeen = vault.owner(verbs::READ, &RunRef { run: start.run }, home());
    assert_eq!(run.row.state, RunState::Ordered { order }, "the run is ordered by its done order, not given up");
    assert_eq!(gpu_rows(&mut vault, pack_gpu_jobs::kinds::CANCEL).len(), 0, "nothing cancelled");
    let taken: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run: start.run }, home());
    assert_eq!(taken.state, RunState::KeptUnproved, "the finished result comes home");
}

/// The reading's LOW at this file: the rule the give-up carries from `train.cancel`. While an attempt of the run's
/// order is open, gpu-jobs only records the stop: the run stays dispatching, with one CANCEL row. Once the attempt has
/// ended, a later give-up ends the run.
#[test]
fn a_give_up_while_an_attempt_of_the_runs_order_is_open_records_the_stop_and_a_later_give_up_ends_the_run() {
    use crate::trainer_scope::{FINISH, Finish};
    let Stopped { mut vault, person, holder, start, workload, .. } = stopped_in(open_with_a_trainer_scope(), None);
    vault.give(holder.clone(), None, &[gpu_names::ORDER_PLACE], core_grant::Reach::At(home()));
    let (_, refused) = as_person(&mut vault, &person.key, gpu_names::ORDER_PLACE, &our_place(workload, start.run));
    assert!(refused.is_empty(), "the order is placed: {refused:?}");
    let stood = gpu_rows(&mut vault, pack_gpu_jobs::kinds::ORDER);
    let [order] = stood.as_slice() else { panic!("one order stands: {stood:?}") };
    let order = Id::from_stored(&order.key).expect("an order's key is its id");
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    let seen: pack_gpu_jobs::forms::OrderSeen = vault.owner(gpu_names::ORDER_READ, &pack_gpu_jobs::forms::OrderRef { order }, home());
    let [(1, placement)] = seen.placements.as_slice() else { panic!("one placement: {seen:?}") };
    assert_eq!(seen.attempts.len(), 1, "an attempt is open: {seen:?}");
    may_give_up(&mut vault, holder);
    let (_, refused) = as_person(&mut vault, &person.key, verbs::GIVE_UP, &RunRef { run: start.run });
    assert!(refused.is_empty(), "the give-up is taken: {refused:?}");
    let run: RunSeen = vault.owner(verbs::READ, &RunRef { run: start.run }, home());
    assert!(matches!(run.row.state, RunState::Dispatching { .. }), "the run stays dispatching while the attempt is open: {:?}", run.row.state);
    assert_eq!(gpu_rows(&mut vault, pack_gpu_jobs::kinds::CANCEL).len(), 1, "the stop is recorded once");
    let finished = vault.owner_answer(FINISH, &Finish { key: placement.key, outputs: Vec::new() }, core_vault::log::log_place());
    proofs_host::done(finished, &FINISH);
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    let (_, refused) = as_person(&mut vault, &person.key, verbs::GIVE_UP, &RunRef { run: start.run });
    assert!(refused.is_empty(), "the later give-up is taken: {refused:?}");
    let run: RunSeen = vault.owner(verbs::READ, &RunRef { run: start.run }, home());
    assert_eq!(run.row.state, RunState::GivenUp { why: words::GIVEN_UP }, "the later give-up ends the run");
    let read: pack_gpu_jobs::forms::OrderSeen = vault.owner(gpu_names::ORDER_READ, &pack_gpu_jobs::forms::OrderRef { order }, home());
    assert_ne!(read.state.state, pack_gpu_jobs::forms::OrderState::Done, "no finished result was taken for the run given up: {:?}", read.state);
    assert_eq!(gpu_rows(&mut vault, pack_gpu_jobs::kinds::CANCEL).len(), 1, "still one CANCEL row");
}

/// HIGH 3's other half, through a full serve: an adapter recipe's order is placed, launched on the trainer's scope,
/// ended with the adapter's files, and taken: those files are kept beside the run, each checked against its hash.
#[test]
fn an_adapter_recipes_order_served_to_its_end_comes_home_with_the_adapters_files_kept() {
    use crate::trainer_scope::{FINISH, Finish};
    let mut vault = open_with_a_trainer_scope();
    let started = started_here(&mut vault);
    let RunState::Ordered { order } = started.state else { panic!("ordered: {:?}", started.state) };
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    let seen: pack_gpu_jobs::forms::OrderSeen = vault.owner(gpu_names::ORDER_READ, &pack_gpu_jobs::forms::OrderRef { order }, home());
    let [(1, placement)] = seen.placements.as_slice() else { panic!("one placement: {:?}", seen) };
    let files: Vec<(String, Vec<u8>)> = vec![("adapter_model.safetensors".into(), b"an adapter's weights".to_vec()), ("adapter_config.json".into(), b"{\"r\":8}".to_vec())];
    let finished = vault.owner_answer(FINISH, &Finish { key: placement.key, outputs: files.clone() }, core_vault::log::log_place());
    proofs_host::done(finished, &FINISH);
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    let taken: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run: started.run }, home());
    assert_eq!(taken.state, RunState::KeptUnproved, "every file matched and is kept (the probe replay is not built)");
    let mut kept: Vec<String> = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == pack_model_training::kinds::RESULT).filter_map(|(_, row)| row.read_in_form::<pack_model_training::forms::FilePin>().ok()).map(|pin| pin.name).collect();
    kept.sort();
    assert_eq!(kept, vec!["adapter_config.json".to_string(), "adapter_model.safetensors".to_string()], "the adapter's files are kept beside the run");
}

/// The third reading's first MED: gpu-jobs keeps an order's `output_to` as its placer wrote it. A member places an
/// order of their OWN workload whose `output_to` is the run, beside the run's own order: the Owner's give-up cancels
/// the run's own order (of its pinned workload) and neither cancels the member's nor takes it for the run's.
#[test]
fn the_owners_give_up_cancels_the_order_of_the_runs_pinned_workload_and_not_another_that_names_the_run() {
    let Stopped { mut vault, person, holder, start, workload, .. } = stopped_between_the_pin_and_the_place();
    vault.give(holder, None, &[gpu_names::ORDER_PLACE], core_grant::Reach::At(home()));
    let pin = ours::WorkloadPin { spec: b"a member's own work".to_vec(), scope_form: Name::new("train.scope.trainer"), args: Vec::new(), request: request(), network: Name::new("none"), require: Vec::new(), outputs: Vec::new(), retry_safe: true, resumable: false };
    let theirs: ours::WorkloadRef = vault.done_by(Some(person.key), gpu_names::WORKLOAD_PIN, &pin, home());
    assert_ne!(theirs.workload, workload, "another workload");
    let (place, _) = our_place(theirs.workload, start.run);
    let (_, refused) = as_person(&mut vault, &person.key, gpu_names::ORDER_PLACE, &(place, b"a member's own key".to_vec()));
    assert!(refused.is_empty(), "the member's order is placed: {refused:?}");
    let (_, refused) = as_person(&mut vault, &person.key, gpu_names::ORDER_PLACE, &our_place(workload, start.run));
    assert!(refused.is_empty(), "the run's order is placed: {refused:?}");
    let answer = vault.owner_answer(verbs::GIVE_UP, &RunRef { run: start.run }, home());
    vault.done_or_confirmed(answer, &verbs::GIVE_UP);
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: start.run }, home());
    assert_eq!(seen.row.state, RunState::GivenUp { why: words::GIVEN_UP }, "the run is given up, not ordered by another's order");
    let stood = gpu_rows(&mut vault, pack_gpu_jobs::kinds::ORDER);
    assert_eq!(stood.len(), 2, "two orders stand: {stood:?}");
    for key in stood {
        let order = Id::from_stored(&key.key).expect("an order's key is its id");
        let read: pack_gpu_jobs::forms::OrderSeen = vault.owner(gpu_names::ORDER_READ, &pack_gpu_jobs::forms::OrderRef { order }, home());
        let cancelled = read.state.state == pack_gpu_jobs::forms::OrderState::Cancelled;
        assert_eq!(cancelled, read.row.workload == workload, "only the run's own order is cancelled: {:?} of {:?}", read.state.state, read.row.workload);
    }
}

/// The id this pack spells for the order under a caller's key is gpu-jobs' own, byte for byte: the purpose, and the
/// id of the order a start places under the run's key at the run's place for its starter.
#[test]
fn the_id_this_pack_spells_for_the_order_under_a_runs_key_is_the_one_gpu_jobs_gives_it() {
    assert!(ours::ORDER_BY_KEY == pack_gpu_jobs::purposes::ORDER_BY_KEY, "the purpose of a keyed order's id is gpu-jobs' own");
    assert_eq!(gpu_names::NO_SUCH_ORDER, pack_gpu_jobs::words::NO_SUCH_ORDER, "the word of a read of no order");
    let mut vault = open_with_gpu();
    let outcome = started_here(&mut vault);
    let RunState::Ordered { order } = outcome.state else { panic!("the run is ordered: {:?}", outcome.state) };
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: outcome.run }, home());
    assert_eq!(ours::order_id_by_key(&home(), seen.row.started_by, &outcome.run.to_stored()), order, "the run's order is the one under its key");
}

/// The fourth reading's MED: a member's order of the run's OWN pinned workload that names the run, done, while the
/// run's own place waits on the Owner's yes, and a member's open copy beside it. The run's order is the one under
/// the starter's key alone, read by its exact id: the Owner's give-up neither takes the member's order as the run's
/// result nor cancels either, and the yes then leaves the run's own order cancelled by its key: none stands open.
#[test]
fn the_owners_give_up_of_a_held_run_takes_and_cancels_no_members_order_of_its_workload_and_the_yes_leaves_none_open() {
    use crate::trainer_scope::{FINISH, Finish};
    use pack_gpu_jobs::forms::{OrderRef, OrderSeen, OrderState};
    let Stopped { mut vault, person, holder, start, workload, .. } = stopped_in(open_with_a_trainer_scope(), None);
    vault.give(holder.clone(), None, &[gpu_names::ORDER_PLACE], core_grant::Reach::At(home()));
    may_give_up(&mut vault, holder);
    let state = |vault: &mut Vault, order| vault.owner::<_, OrderSeen>(gpu_names::ORDER_READ, &OrderRef { order }, home());
    let (place, _) = our_place(workload, start.run);
    let (_, refused) = as_person(&mut vault, &person.key, gpu_names::ORDER_PLACE, &(place.clone(), b"a member's own key".to_vec()));
    assert!(refused.is_empty(), "the member's order is placed: {refused:?}");
    let stood = gpu_rows(&mut vault, pack_gpu_jobs::kinds::ORDER);
    let [members] = stood.as_slice() else { panic!("one order stands: {stood:?}") };
    let members = Id::from_stored(&members.key).expect("an order's key is its id");
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    let seen = state(&mut vault, members);
    let [(1, placement)] = seen.placements.as_slice() else { panic!("one placement: {seen:?}") };
    let files: Vec<(String, Vec<u8>)> = vec![("adapter_model.safetensors".into(), b"a member's weights".to_vec()), ("adapter_config.json".into(), b"{\"r\":8}".to_vec())];
    proofs_host::done(vault.owner_answer(FINISH, &Finish { key: placement.key, outputs: files }, core_vault::log::log_place()), &FINISH);
    for _ in 0..3 {
        vault.tick_after(31_000);
    }
    assert_eq!(state(&mut vault, members).state.state, OrderState::Done, "the member's order of the run's workload, naming the run, is done");
    let (_, refused) = as_person(&mut vault, &person.key, gpu_names::ORDER_PLACE, &(place, b"a member's open copy".to_vec()));
    assert!(refused.is_empty(), "the member's open copy is placed: {refused:?}");
    let stood = gpu_rows(&mut vault, pack_gpu_jobs::kinds::ORDER);
    let copy = stood.iter().map(|key| Id::from_stored(&key.key).expect("an order's key is its id")).find(|order| *order != members).expect("the copy stands");
    ask_for_every_gpu_row(&mut vault);
    let answer = vault.call_as(&person.key, verbs::START, &start, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the run's own place waits on the Owner's yes: {answer:?}");
    let answer = vault.owner_answer(verbs::GIVE_UP, &RunRef { run: start.run }, home());
    assert!(matches!(answer, CallAnswer::Done { .. }), "the Owner's give-up reads the run's own order and cancels no member's order, so it asks for nothing: {answer:?}");
    let run: RunSeen = vault.owner(verbs::READ, &RunRef { run: start.run }, home());
    assert_eq!(run.row.state, RunState::GivenUp { why: words::GIVEN_UP }, "the run is given up, not ordered by a member's order");
    assert_eq!(gpu_rows(&mut vault, pack_gpu_jobs::kinds::CANCEL).len(), 0, "no member's order is cancelled");
    let (_, refused) = vault.confirm_every_open_ask();
    let (_, more) = vault.confirm_every_open_ask();
    let keyed = ours::order_id_by_key(&home(), run.row.started_by, &start.run.to_stored());
    let own = state(&mut vault, keyed);
    assert_eq!((own.state.state, own.cancelled.map(|c| c.why)), (OrderState::Cancelled, Some(words::GIVEN_UP)), "the run's own order, placed by the yes, is cancelled by its key: {refused:?} {more:?}");
    assert_eq!(state(&mut vault, members).state.state, OrderState::Done, "the member's done order stays as it is");
    assert_ne!(state(&mut vault, copy).state.state, OrderState::Cancelled, "the member's open copy is not cancelled");
}

/// The fourth reading's first LOW: `train.start` with an id that names no run, by a holder who keeps an order of
/// their own under that id's bytes at that place (gpu-jobs' keys belong to a place and a person, not to a pack):
/// the start is refused and that order, which names no run, is not cancelled, also when the Owner says yes to every
/// ask.
#[test]
fn a_start_of_an_id_with_no_run_cancels_no_order_under_its_bytes_that_names_no_run() {
    let Stopped { mut vault, person, holder, start, workload, .. } = stopped_between_the_pin_and_the_place();
    vault.give(holder, None, &[gpu_names::ORDER_PLACE], core_grant::Reach::At(home()));
    let other = Id::of(pack_gpu_jobs::purposes::BOX, &[b"another pack's own id"]);
    let (mut place, _) = our_place(workload, other);
    place.output_to = None;
    let (_, refused) = as_person(&mut vault, &person.key, gpu_names::ORDER_PLACE, &(place, other.to_stored().to_vec()));
    assert!(refused.is_empty(), "the holder's own order is placed: {refused:?}");
    // The Owner's "always ask" for gpu-jobs' rows: a cancel the start asked for waits on his yes, and he says yes.
    ask_for_every_gpu_row(&mut vault);
    let answer = vault.call_as(&person.key, verbs::START, &StartArgs { run: other, ..start }, home());
    let (_, refused) = vault.confirm_every_open_ask();
    assert!(!matches!(answer, CallAnswer::Done { .. }), "no run of that id is started: {answer:?} {refused:?}");
    let stood = gpu_rows(&mut vault, pack_gpu_jobs::kinds::ORDER);
    let [order] = stood.as_slice() else { panic!("one order stands: {stood:?}") };
    let order = Id::from_stored(&order.key).expect("an order's key is its id");
    let read: pack_gpu_jobs::forms::OrderSeen = vault.owner(gpu_names::ORDER_READ, &pack_gpu_jobs::forms::OrderRef { order }, home());
    assert_ne!(read.state.state, pack_gpu_jobs::forms::OrderState::Cancelled, "the holder's order, which names no run, is not cancelled");
    assert_eq!(gpu_rows(&mut vault, pack_gpu_jobs::kinds::CANCEL).len(), 0, "nothing is cancelled");
}

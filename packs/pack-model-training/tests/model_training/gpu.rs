//! `train.start` against the REAL `gpu-jobs` pack, installed beside this one by the core's verb: the order is placed
//! under the run's own key, the same arguments again are answered that order, and every form this pack spells for a
//! verb of `gpu-jobs` reads and writes the same bytes as the crate's own.

use crate::harness::{home};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use pack_model_training::forms::{RunRef, RunSeen, RunState, StartArgs, gpu as ours};
use pack_model_training::{gpu as gpu_names, verbs, words};
use core_pack_api::rows::scope::Place;
use proofs_host::{Build, Vault};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// A vault with the notes pack, this pack and `gpu-jobs`, each installed by the core's verb and a tick.
pub(crate) fn open_with_gpu() -> Vault {
    let build = Build::default()
        .with_pack(proofs_test_client::declaration(), proofs_test_client::body())
        .with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body())
        .with_pack(pack_model_training::declaration(), pack_model_training::body());
    let mut vault = Vault::open(build);
    vault.install(&proofs_test_client::declaration());
    vault.install(&pack_gpu_jobs::declaration());
    vault.install(&pack_model_training::declaration());
    vault
}

pub(crate) fn request() -> ours::Request {
    ours::Request { threads: 4, memory_mib: 8_000, disk_mib: 1_000, devices: Vec::new(), tools: Vec::new(), whole_machine: false }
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
    let powers = [proofs_test_client::verbs::PUT, core_pack_api::decls::grant::powers::READ, verbs::PREPARE, verbs::START, verbs::PIN_DISPATCH, gpu_names::WORKLOAD_PIN];
    vault.give(holder.clone(), None, &powers, core_grant::Reach::At(home()));
    // The Owner's own row "reversible work never asks": the place is refused for the power alone, not held.
    vault.never_ask_for_reversible_work();
    let put = |i| proofs_test_client::forms::PutArgs { text: format!("a person's own words {i}") };
    let rows: Vec<_> = (0..12).map(|i| core_pack_api::rows::memory::record_key(core_pack_api::rows::memory::RecordId(vault.done_by::<_, proofs_test_client::forms::PutOutput>(Some(person.key), proofs_test_client::verbs::PUT, &put(i), place).note))).collect();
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

/// READY's MED of the third mend: a give-up of a run still dispatching here while its order stands at gpu-jobs (the
/// place committed, the start's own write did not) cancels that order ONCE, by the run's key, and only then is the
/// run given up: no order keeps running, and no money is spent, behind a run its starter gave up. The Owner, who gives up
/// another's run, cancels the same order by its id.
#[test]
fn a_give_up_while_the_runs_order_stands_at_gpu_jobs_cancels_that_order_once_by_the_runs_key() {
    for by_the_owner in [false, true] {
        let Stopped { mut vault, person, holder, start, workload, .. } = stopped_between_the_pin_and_the_place();
        vault.give(holder.clone(), None, &[gpu_names::ORDER_PLACE], core_grant::Reach::At(home()));
        // The order the start would have placed, under the run's key and for its starter: it stands, the run dispatches.
        let (_, refused) = as_person(&mut vault, &person.key, gpu_names::ORDER_PLACE, &our_place(workload, start.run));
        assert!(refused.is_empty(), "the order is placed: {refused:?}");
        let stood = gpu_rows(&mut vault, pack_gpu_jobs::kinds::ORDER);
        let [order] = stood.as_slice() else { panic!("one order stands: {stood:?}") };
        let order = Id::from_stored(&order.key).expect("an order's key is its id");
        if by_the_owner {
            let answer = vault.owner_answer(verbs::GIVE_UP, &RunRef { run: start.run }, home());
            vault.done_or_confirmed(answer, &verbs::GIVE_UP);
        } else {
            may_give_up(&mut vault, holder);
            let (_, refused) = as_person(&mut vault, &person.key, verbs::GIVE_UP, &RunRef { run: start.run });
            assert!(refused.is_empty(), "the give-up is taken: {refused:?}");
        }
        let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: start.run }, home());
        assert_eq!(seen.row.state, RunState::GivenUp { why: words::GIVEN_UP }, "the run is given up");
        let read: pack_gpu_jobs::forms::OrderSeen = vault.owner(gpu_names::ORDER_READ, &pack_gpu_jobs::forms::OrderRef { order }, home());
        assert_eq!(read.state.state, pack_gpu_jobs::forms::OrderState::Cancelled, "the order is cancelled");
        assert_eq!(read.cancelled.map(|c| c.why), Some(words::GIVEN_UP), "by the give-up");
        assert_eq!((orders(&mut vault), gpu_rows(&mut vault, pack_gpu_jobs::kinds::CANCEL).len()), (1, 1), "one order, cancelled once");
    }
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

/// The yes of the held place (Landing 70): the start's place names the run's row in `ActInput::binds`, and that row
/// changed before the yes (the run ended, or its row was discarded), so the yes asks again or ends. NO ORDER IS PLACED,
/// and an ask left open is a place of a run that has ended: yes to it too, and nothing stands open behind the run (the
/// resumed start's cancel by the run's key, the second line of defence).
fn the_yes_places_no_order(vault: &mut Vault) {
    let (_, refused) = vault.confirm_every_open_ask();
    assert_eq!(orders(vault), 0, "the yes placed no order: {refused:?}");
    let (_, more) = vault.confirm_every_open_ask();
    for key in gpu_rows(vault, pack_gpu_jobs::kinds::ORDER) {
        let order = Id::from_stored(&key.key).expect("an order's key is its id");
        let read: pack_gpu_jobs::forms::OrderSeen = vault.owner(gpu_names::ORDER_READ, &pack_gpu_jobs::forms::OrderRef { order }, home());
        assert_eq!(read.state.state, pack_gpu_jobs::forms::OrderState::Cancelled, "no order stands behind the run: {more:?}");
    }
}

/// The third reading's HIGH: money behind a DISCARDED run. The held place, the starter's give-up (or, the twin, their
/// cancel) before the yes, then the Owner's discard, which deletes the run's row the place named: the yes places no
/// order behind no run.
#[test]
fn a_held_place_whose_run_is_given_up_or_cancelled_and_discarded_before_the_yes_places_no_order() {
    for end in [verbs::GIVE_UP, verbs::CANCEL] {
        let (mut vault, run) = a_held_place_ended_by(end.clone());
        let answer = vault.owner_answer(verbs::DISCARD, &RunRef { run }, home());
        vault.done_or_confirmed(answer, &verbs::DISCARD);
        assert_eq!(proofs_host::refused(vault.owner_answer(verbs::READ, &RunRef { run }, home())).word, words::NO_SUCH_RUN, "discarded after the {end}");
        the_yes_places_no_order(&mut vault);
    }
}

/// The files the tests' own adapter recipe writes, by the names the trainer's scope lists at the end.
pub(crate) fn adapter_writes() -> Vec<(pack_model_training::forms::FileKind, String)> {
    use pack_model_training::forms::FileKind;
    vec![(FileKind::Weights, "adapter_model.safetensors".into()), (FileKind::AdapterConfig, "adapter_config.json".into())]
}

//! Stop after the dispatch pin and before the real GPU pack can place its order.

use crate::harness::{Vault, cut_of, home, note, open, refused};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::rows::store::RowKey;
use pack_gpu_jobs::{effects, kinds};
use pack_model_training::forms::{Attempt, AttemptEnd, Controls, Evidence};
use pack_model_training::forms::{
    CheckpointPin, FileKind, Prepared, RunRef, RunSeen, RunState, StartArgs, gpu,
};
use pack_model_training::{gpu as jobs, verbs, words};
use proofs_host::LetIn;

pub fn adapter(run: Id, base: CheckpointPin) -> StartArgs {
    StartArgs {
        run,
        base,
        recipe: "lora-small".into(),
        request: gpu::Request { threads: 4, memory_mib: 8_000, disk_mib: 1_000, ..gpu::Request::default() },
        writes: vec![
            (FileKind::Weights, "adapter_model.safetensors".into()),
            (FileKind::AdapterConfig, "adapter_config.json".into()),
        ],
    }
}

pub fn placement(workload: Id, run: Id) -> (gpu::PlaceArgs, Vec<u8>) {
    let order = gpu::PlaceArgs {
        workload,
        request: None,
        cutoff_ms: None,
        limits: gpu::Limits::default(),
        wishes: gpu::Wishes::default(),
        class: gpu::OrderClass::Background,
        wait: gpu::Wait::Open,
        retry_on: Vec::new(),
        rent_from: None,
        after: None,
        output_to: Some(run),
    };
    (order, run.to_stored().to_vec())
}

fn rows(vault: &mut Vault, kind: Name) -> Vec<RowKey> {
    let keys = vault.stored_rows().into_iter().map(|(key, _)| key).filter(|key| key.table == kind).collect();
    vault.reopen();
    keys
}

/// A receipt must agree with the GPU pack about every attempt, including
/// the abandoned ones. The simulated machine charges one second per attempt.
pub fn evidence(order: &gpu::OrderSeen, ends: &[(Name, Option<i32>)]) -> Evidence {
    let request = &order.row.request;
    let controls = Controls {
        threads: request.threads,
        memory_mib: request.memory_mib,
        disk_mib: request.disk_mib,
        whole_machine: request.whole_machine,
        devices: request.devices.iter().map(|d| (d.kind.clone(), d.count, d.memory_mib)).collect(),
        cutoff_ms: order.row.cutoff_ms,
        network: order.row.network.clone(),
        retry_on: vec![],
        stop: None,
    };
    assert_eq!(order.placements.len(), ends.len());
    assert_eq!(order.attempts.len(), ends.len());
    let attempts = ends
        .iter()
        .enumerate()
        .map(|(at, (cause, exit))| {
            let n = (at + 1) as u16;
            let (index, place) = &order.placements[at];
            let (number, attempt) = &order.attempts[at];
            assert_eq!((*index, *number), (n, n));
            Attempt {
                n,
                machine: place.machine,
                devices: place.devices.clone(),
                box_id: None,
                hold: None,
                started_at: attempt.started_at,
                end: Some(AttemptEnd {
                    cause: cause.clone(),
                    exit: *exit,
                    occupied_ms: 1_000,
                    checkpoint: None,
                }),
            }
        })
        .collect();
    Evidence { controls: Some(controls), attempts, succeeded: Some(ends.len() as u16), ..Evidence::default() }
}

struct Stopped {
    vault: Vault,
    person: LetIn,
    start: StartArgs,
    workload: Id,
}

fn after_pin() -> Stopped {
    let mut vault = open();
    vault.never_ask_for_reversible_work();
    let person = vault.let_in("a starter", None);
    let holder = Holder::person(person.person);
    let powers = [
        proofs_test_client::verbs::PUT,
        powers::READ,
        verbs::PREPARE,
        verbs::START,
        verbs::PIN_DISPATCH,
        jobs::WORKLOAD_PIN,
    ];
    vault.give(holder, None, &powers, Reach::At(home()));
    let input =
        (0..12).map(|i| note(&mut vault, Some(person.key), &format!("a person's own words {i}"))).collect();
    let prepared: Prepared = vault.done_by(Some(person.key), verbs::PREPARE, &cut_of(input, 300), home());
    let run = prepared.run;
    let start = adapter(run, crate::base::kept_base(&mut vault));
    let no = refused(vault.call_as(&person.key, verbs::START, &start, home()));
    assert_eq!(no.word, words::ORDER_REFUSED);
    assert!(no.why.contains(jobs::ORDER_PLACE.as_str()), "{no:?}");
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run }, home());
    let RunState::Dispatching { key, workload: Some(workload) } = seen.row.state else {
        panic!("binding was not committed: {:?}", seen.row.state)
    };
    assert_eq!(key, run);
    assert!(rows(&mut vault, kinds::ORDER).is_empty());
    Stopped { vault, person, start, workload }
}

#[test]
fn a_give_up_while_the_runs_order_stands_at_gpu_jobs_cancels_that_order_once_by_the_runs_key() {
    assert_eq!(jobs::NO_ORDER_UNDER_KEY, pack_gpu_jobs::words::NO_ORDER_UNDER_KEY);
    for by_owner in [false, true] {
        let Stopped { mut vault, person, start, workload } = after_pin();
        let holder = Holder::person(person.person);
        let of = RunRef { run: start.run };
        vault.give(holder, None, &[jobs::ORDER_PLACE], Reach::At(home()));
        if !by_owner {
            let powers = [jobs::ORDER_BY_KEY, jobs::ORDER_CANCEL, verbs::GIVE_UP];
            vault.give(holder, None, &powers, Reach::At(home()));
        }
        let place = placement(workload, of.run);
        let lookup = |v: &mut Vault| -> Option<gpu::OrderSeen> {
            v.done_by(Some(person.key), jobs::ORDER_BY_KEY, &place.1, home())
        };
        if !by_owner {
            assert!(lookup(&mut vault).is_none());
        }
        let request = vault.call_as(&person.key, jobs::ORDER_PLACE, &place, home());
        vault.done_or_confirmed(request, &jobs::ORDER_PLACE);
        let order = gpu::order_id_by_key(&home(), person.person.0, &place.1);
        if !by_owner {
            assert_eq!(lookup(&mut vault).unwrap().order, order);
        }
        let other: Option<gpu::OrderSeen> = vault.owner(jobs::ORDER_BY_KEY, &place.1, home());
        assert!(other.is_none(), "the same key is scoped to its caller");
        let answer = if by_owner {
            vault.owner_answer(verbs::GIVE_UP, &of, home())
        } else {
            vault.call_as(&person.key, verbs::GIVE_UP, &of, home())
        };
        vault.done_or_confirmed(answer, &verbs::GIVE_UP);
        let seen: RunSeen = vault.owner(verbs::READ, &of, home());
        assert_eq!(seen.row.state, RunState::GivenUp { why: words::GIVEN_UP });
        let read: gpu::OrderSeen = vault.owner(jobs::ORDER_READ, &gpu::OrderRef { order }, home());
        assert_eq!(read.state.state, gpu::OrderState::Cancelled);
        assert_eq!(read.cancelled.unwrap().why, words::GIVEN_UP);
        assert_eq!(rows(&mut vault, kinds::ORDER).len(), 1);
        assert_eq!(rows(&mut vault, kinds::CANCEL).len(), 1);
    }
}

#[test]
fn another_persons_start_of_a_run_still_dispatching_places_no_second_order_under_the_runs_key() {
    let Stopped { mut vault, start, .. } = after_pin();
    let answer = vault.owner_answer(verbs::START, &start, home());
    assert_eq!(refused(answer).word, words::DISPATCH_NOT_SETTLED);
    assert!(rows(&mut vault, kinds::ORDER).is_empty());
}

#[test]
fn a_held_place_whose_run_is_given_up_or_cancelled_and_discarded_before_the_yes_places_no_order() {
    for end in [verbs::GIVE_UP, verbs::CANCEL] {
        let Stopped { mut vault, person, start, .. } = after_pin();
        let powers =
            [jobs::ORDER_PLACE, jobs::ORDER_BY_KEY, jobs::ORDER_CANCEL, verbs::GIVE_UP, verbs::CANCEL];
        vault.give(Holder::person(person.person), None, &powers, Reach::At(home()));
        vault.always_ask_for_effect(effects::ROWS);
        let ask = vault.call_as(&person.key, verbs::START, &start, home());
        assert!(matches!(ask, CallAnswer::Held { .. }), "{ask:?}");
        let of = RunRef { run: start.run };
        let ended = vault.call_as(&person.key, end.clone(), &of, home());
        vault.done_or_confirmed(ended, &end);
        let discard = vault.owner_answer(verbs::DISCARD, &of, home());
        vault.done_or_confirmed(discard, &verbs::DISCARD);
        assert_eq!(refused(vault.owner_answer(verbs::READ, &of, home())).word, words::NO_SUCH_RUN);
        vault.confirm_every_open_ask();
        assert!(rows(&mut vault, kinds::ORDER).is_empty());
        vault.confirm_every_open_ask();
        for key in rows(&mut vault, kinds::ORDER) {
            let order = Id::from_stored(&key.key).unwrap();
            let read: gpu::OrderSeen = vault.owner(jobs::ORDER_READ, &gpu::OrderRef { order }, home());
            assert_eq!(read.state.state, gpu::OrderState::Cancelled);
        }
    }
}

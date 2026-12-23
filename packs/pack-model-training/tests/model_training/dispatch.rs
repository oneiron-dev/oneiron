//! Nothing is sent twice (the lead's group A, line 1; old `training_pack/connector.rs` lines 231 to 269 and 303): the
//! chosen filler, the spec and the run's key are committed as the state `Dispatching` before the service is asked,
//! and every later act settles THAT binding before anything new may be chosen.

use crate::connector::{self, Faults};
use crate::harness::{home, notes, prepare};
use crate::take::{open_with_service, probes, service_writes};
use core_pack_api::base::register::Name;
use pack_model_training::forms::{RunRef, RunSeen, RunState, RunsOn, StartOutsideArgs};
use pack_model_training::verbs;
use std::sync::atomic::Ordering;

// Guards against a second train start paying for a duplicate run on the Owner's key when the service cannot tell.
#[test]
fn a_start_where_the_service_cannot_tell_whether_it_holds_the_run_settles_with_nothing_sent_again_under_its_key()
 {
    let (mut vault, trains) = open_with_service(Faults {
        refused_after_train: true,
        cannot_tell_on_poll: true,
        ..Faults::default()
    });
    let rows = notes(&mut vault, 12, "rows to train on");
    let cut = prepare(&mut vault, rows);
    let args = StartOutsideArgs {
        run: cut.run,
        base: crate::base::kept_base(&mut vault),
        recipe: "lora-small".into(),
        filler: connector::PACK,
        probes: probes(),
        writes: service_writes(),
    };
    match vault.owner_answer(verbs::START_OUTSIDE, &args, home()) {
        core_gate::types::CallAnswer::Held { held, receipt } => {
            vault.answer_the_ask_of(held);
            let receipts = vault.ticks(8);
            assert!(
                !receipts
                    .iter()
                    .any(|r| r.call == receipt.call
                        && r.end == core_gate::types::ReceiptEnd::Applied),
                "the start was stopped: {receipts:?}"
            );
        }
        core_gate::types::CallAnswer::Done { .. } => panic!("the start was stopped, not done"),
        _ => {}
    }
    assert_eq!(trains.load(Ordering::SeqCst), 1, "the service took the run");
    vault.reopen();
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: cut.run }, home());
    assert_eq!(
        (seen.row.state.clone(), seen.row.runs_on.clone()),
        (
            RunState::Dispatching {
                key: cut.run,
                workload: None
            },
            RunsOn::Outside {
                filler: connector::PACK
            }
        ),
        "the binding was committed before the service was asked"
    );
    let elsewhere = StartOutsideArgs {
        filler: Name::new("another_service"),
        recipe: "another recipe".into(),
        ..args
    };
    match vault.owner_answer(verbs::START_OUTSIDE, &elsewhere, home()) {
        core_gate::types::CallAnswer::Held { held, .. } => {
            vault.answer_the_ask_of(held);
            vault.ticks(8);
        }
        core_gate::types::CallAnswer::Done { .. } => {}
        other => panic!("the later start is done or held for the Owner's confirm: {other:?}"),
    }
    assert_eq!(
        trains.load(Ordering::SeqCst),
        1,
        "nothing was sent again under the run's key"
    );
    let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: cut.run }, home());
    assert_eq!(
        seen.row.state,
        RunState::Dispatching {
            key: cut.run,
            workload: None
        },
        "still dispatching: the service could not tell, so nothing settled it"
    );
    assert_eq!(seen.row.recipe, "lora-small", "nothing new was chosen");
}

//! The service accepted the first dispatch but cannot confirm it on polling.

use crate::connector::{self, Reply};
use crate::harness::{home, notes, prepare};
use crate::take::{open_with_service, outside};
use core_pack_api::base::register::Name;
use pack_model_training::forms::{RunRef, RunSeen, RunState, RunsOn, StartOutsideArgs};
use pack_model_training::verbs;

#[test]
fn a_start_where_the_service_cannot_tell_whether_it_holds_the_run_settles_with_nothing_sent_again_under_its_key()
 {
    let (mut vault, trains) = open_with_service(Reply::Unsettled);
    let rows = notes(&mut vault, 12, "rows to train on");
    let cut = prepare(&mut vault, rows);
    let args = outside(cut.run, &crate::base::kept_base(&mut vault));
    match vault.owner_answer(verbs::START_OUTSIDE, &args, home()) {
        core_gate::types::CallAnswer::Held { held, receipt } => {
            vault.answer_the_ask_of(held);
            let receipts = vault.ticks(8);
            assert!(
                !receipts
                    .iter()
                    .any(|r| r.call == receipt.call && r.end == core_gate::types::ReceiptEnd::Applied),
                "the start was stopped: {receipts:?}"
            );
        }
        core_gate::types::CallAnswer::Done { .. } => panic!("the start was stopped, not done"),
        _ => {}
    }
    let elsewhere = StartOutsideArgs {
        filler: Name::new("another_service"),
        recipe: "another recipe".into(),
        ..args.clone()
    };
    let mut pinned = None;
    for retry in [None, Some(&elsewhere), Some(&args)] {
        if let Some(req) = retry {
            match vault.owner_answer(verbs::START_OUTSIDE, req, home()) {
                core_gate::types::CallAnswer::Held { held, .. } => {
                    vault.answer_the_ask_of(held);
                    vault.ticks(8);
                }
                core_gate::types::CallAnswer::Done { .. } => {}
                other => panic!("retry failed {other:?}"),
            }
        }
        assert_eq!(trains.lock().unwrap().len(), 1);
        vault.reopen();
        let seen: RunSeen = vault.owner(verbs::READ, &RunRef { run: cut.run }, home());
        let row = seen.row;
        assert_eq!(row.state, RunState::Dispatching { key: cut.run, workload: None });
        assert_eq!(row.runs_on, RunsOn::Outside { filler: connector::PACK });
        assert_eq!(row.recipe, args.recipe);
        assert_eq!(row.writes, args.writes);
        assert_eq!(row.probes.as_ref(), Some(&args.probes));
        assert_eq!(row.base.as_ref(), Some(&args.base));
        let spec = row.spec.unwrap();
        assert_eq!(trains.lock().unwrap()[0].spec, spec);
        if let Some(prior) = pinned.replace(spec) {
            assert_eq!(prior, spec);
        }
    }
    assert_eq!(trains.lock().unwrap().len(), 1);
}

//! A paired node sends its own sample through the Gate. Use the real compiled body
//! in this test without adding a pack dependency to the base host.
#[path = "../../../packs/pack-gpu-jobs/src/lib.rs"]
pub mod pack_gpu_jobs;
use pack_gpu_jobs::*;

use core_grant::Reach;
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use fleet::snapshot::{Load, Mount, Probe, Sample, Stamp, State};
use fleet::{INVENTORY, OBSERVE, REPORT, Snapshot};
use host_node::forms::Forms;
use proofs_host::{Build, Vault, decode, done, refused};

fn frame(forms: &Forms, verb: Name, value: &impl serde::Serialize) -> ActInput {
    let text = serde_json::to_string(value).unwrap();
    let args = forms.args(&verb, &text, None).unwrap().unwrap();
    assert_eq!(args, postcard::to_allocvec(value).unwrap());
    ActInput {
        args,
        ..ActInput::default()
    }
}

#[test]
fn adapter_round_trip() {
    let forms = Forms::of(
        &core_gate::tables::core_decl().unwrap(),
        &[declaration()],
        &[pack_gpu_jobs::forms],
    );
    let mut home = Vault::open(Build::default().with_pack(declaration(), body()));
    home.install(&declaration());
    home.never_ask_for_reversible_work();
    let mut node = home.pair_a_second_machine();
    let machine = node.this_machine();
    home.give(machine, None, &[REPORT, INVENTORY], Reach::Vault);
    home.exchange_with(&mut node);

    let lane = Place::whole_world(machine.id);
    let sample = Sample {
        stamp: Stamp {
            machine: machine.id,
            membership: 1,
            boot: 2,
            seq: 3,
            at: Moment(node.now()),
        },
        load: Load {
            threads: None,
            ram: None,
            unheld_mib: None,
            load_milli: Some(350),
            pressure: None,
            cards: vec![],
            running: vec![],
            strengths: vec![],
        },
        probes: vec![Probe {
            mount: Mount {
                id: machine.id,
                role: Name::new("scratch"),
                volume: machine.id,
                lane,
                floor: 0,
                booked: 0,
                quota: None,
            },
            elapsed_ms: 4_000,
            result: None,
        }],
    };
    let page = (machine.id, 0u32, 1u32);
    let wrong = refused(home.owner_answer(REPORT, &sample, lane));
    assert_eq!(wrong.word, fleet::WRONG_MACHINE);
    let report = frame(&forms, REPORT, &sample);
    let (_, receipt) = done(node.owner_frame(REPORT, report, lane), &REPORT);
    assert_eq!(receipt.actor, machine);
    let before: Option<Snapshot> = node.done_by(None, INVENTORY, &page, lane);
    assert!(before.is_none());

    home.exchange_with(&mut node);
    let tick = home.tick_after(31_000);
    assert!(tick.receipts.iter().any(|r| r.verb == OBSERVE));
    let query = frame(&forms, INVENTORY, &page);
    let (output, _) = done(home.owner_frame(INVENTORY, query, lane), &INVENTORY);
    let after: Option<Snapshot> = decode(&output);
    assert_eq!(
        forms.output(&INVENTORY, &output),
        Some(serde_json::json!(after))
    );
    let head = after.expect("a published sample");
    assert_eq!(head.stamp.machine, machine.id);
    assert_eq!(head.stamp.at, sample.stamp.at);
    assert_eq!(head.load.load_milli, Some(350));
    assert!(matches!(head.places[0].state, State::Timeout));
}

//! The surface before its bodies are written: it holds nothing, sends nothing and says so.

use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::types::Times;
use core_gate::{Gate, Ports};
use core_rows::scope::{Moment, Place};
use core_secret::Keystore;
use forms_compute::names::words;
use forms_compute::{AttemptKey, Revision};
use host_compute_admission::{ScopedQuery, TerminalEvidence, admit, admit_cash, gpu_compat};
use host_compute_admission::{inspect, pump, reconcile};
use proofs_host::models::id;
use proofs_host::{Build, Vault};

/// The vault's own Gate, opened for the issuer.
fn gate_of(vault: &mut Vault) -> (Gate, Times) {
    vault.close();
    let now = Moment(vault.now());
    let times = Times {
        recording: now,
        authority: now,
    };
    let keys = Keystore::open(&vault.machine.keys()).expect("the keys");
    let args = OpenArgs::new(StoreAt::Folder(vault.machine.data()), keys, times)
        .compiled(vault.build.compiled.clone())
        .bodies(vault.build.bodies.clone())
        .ports(Ports::default())
        .start(Start::OwnersKey);
    (Gate::open_existing(args.into()).expect("the Gate"), times)
}

#[test]
fn what_is_not_built_holds_nothing_and_says_so() {
    let scheduler = pack_compute_scheduler::declaration();
    let build = Build::default().with_pack(scheduler.clone(), pack_compute_scheduler::body());
    let mut vault = Vault::open(build);
    vault.install(&scheduler);
    let (mut gate, times) = gate_of(&mut vault);
    let place = Place::whole_world(id("home"));
    let key = AttemptKey {
        place,
        order: id("an order"),
        attempt: 1,
    };
    let nobody = |_: &core_people::Challenge| panic!("nothing is proved, so nothing is called");
    let yes = Revision {
        row: core_rows::store::RowKey::by_id(forms_compute::names::kind::CASH_YES, id("a yes")),
        version: id("a version"),
    };
    let word = |refusal: core_base::register::Refusal| refusal.word;
    let credit = admit(&mut gate, &key, times, &nobody).map_err(word);
    let cash = admit_cash(&mut gate, &key, &yes, times, &nobody).map_err(word);
    assert_eq!(
        (credit, cash),
        (Err(words::NOT_BUILT), Err(words::NOT_BUILT))
    );
    let all = ScopedQuery {
        place,
        lines: Vec::new(),
    };
    assert_eq!(
        inspect(&gate, all, times).map_err(word),
        Err(words::NOT_BUILT)
    );
    let never = TerminalEvidence::NeverMade {
        evidence: id("a proof"),
    };
    let settled = reconcile(&gate, id("an effect"), &never, times).map_err(word);
    assert_eq!(settled, Err(words::NOT_BUILT));
    let report = pump(&mut gate, place, times, &nobody);
    assert!(!report.recovered.whole && report.admitted.is_empty() && report.settled.is_empty());
}

#[test]
fn a_line_both_sides_draw_on_is_found() {
    let (one, two, three) = (id("one"), id("two"), id("three"));
    let shared = gpu_compat::shared_lines(&[one, two], &[two, three]);
    assert_eq!(shared.into_iter().collect::<Vec<_>>(), [two]);
}

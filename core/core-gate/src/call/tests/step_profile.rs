//! The step profile of the core verbs that a step of the Gate's answers in the place of their body (row
//! step-profile-covers-every-verb-fix-hold). The bench is that of `bench`, on the journal in a folder: a write of a
//! vault in memory has no append and no sync to mark, so its profile is never whole.

use super::*;
use crate::core_body::part_a::memory::{OPEN_HELD, OpenHeldArgs};
use crate::core_body::part_b::checkin::OPEN_ASKS;
use crate::core_body::part_b::replica_versions::{
    SETTLE_VERSIONS, SettleVersionsArgs, VERSIONS_BESIDE, VersionsBesideArgs,
};
use core_replica::versions_beside::VersionId;
use core_rows::time::StepObserver;
use std::sync::atomic::{AtomicU64, Ordering};

/// The Owner's call of each, one that a route of `hands` leads to among them, has a whole profile, and what its step
/// read of the vault is in the body's span.
#[test]
fn a_core_verb_answered_by_a_step_of_the_gates_has_a_whole_profile() {
    let dir = tempfile::tempdir().expect("a folder");
    let key = core_secret::FileKey::generate();
    let opened = Store::open(dir.path(), key, "step profile bench");
    let (store, mut writer) = opened.expect("the journal opens");
    // Only a row whose kind lets the versions of two machines both stand is settled. No verb of the bench writes one.
    let thing = RowKey::new(OTHER_THING, b"a thing".to_vec());
    let draft = Draft::of(thing.clone(), OTHER_THING, world(), &"its words");
    apply(&mut writer, Batch::new().put(draft));
    let mut gate = bench_on((store, writer), None);
    let stands = gate.store.snapshot().get(&thing);
    let stands = stands.expect("the thing stands");
    let origin = b"its origin";
    let put = put_record_frame("a record", origin);
    done(gate.call(req("put", core_memory_put(), put, None), at(30)));

    let settle = SettleVersionsArgs {
        row: thing,
        keep: Some(VersionId::of_row(&stands)),
        let_go: Vec::new(),
    };
    let open = OpenHeldArgs {
        key: record_key(origin),
        open_kind: None,
        clear_writer_only_field: None,
        only_if_source: None,
        only_if_field_in: None,
    };
    let open = ActInput {
        place: Some(world()),
        args: encode(&open),
        ..ActInput::default()
    };
    let calls = [
        (OPEN_HELD, open.encode()),
        (VERSIONS_BESIDE, args_frame(&VersionsBesideArgs::default())),
        (SETTLE_VERSIONS, args_frame(&settle)),
        (OPEN_ASKS, args_frame(&())),
    ];
    let readings = AtomicU64::new(0);
    let clock = move || readings.fetch_add(1, Ordering::Relaxed);
    let observer = Arc::new(StepObserver::new(Arc::new(clock)));
    gate.ports.steps = Some(observer.clone());
    for (ms, (verb, input)) in (40..).zip(calls) {
        let line = observer.line_read();
        line.begin(Step::Parse);
        observer.arm(line.clone());
        done(gate.call(req(verb.as_str(), verb.clone(), input, None), at(ms)));
        line.end();
        let times = line.profile_times();
        let reads = times.map(|times| times.reads);
        assert!(reads.is_some_and(|reads| reads > 0), "{verb}: {times:?}");
    }
}

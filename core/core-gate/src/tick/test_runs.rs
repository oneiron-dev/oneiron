//! `pack.test_run` (card T13): the test run a pack's candidate is owed since its install, its
//! replacement or its upgrade. The tick runs it where the body is: ONE call of the body's test entry
//! (`core_pack_api::CompiledBody::test_run`), handed nothing of the vault. Its verdict for that one
//! hash is recorded by the body of the core's own verb `pack.record_verdict`, as this machine's act
//! for the core, in the commit that clears the mark: a passing candidate comes into force there,
//! with the first due rows of its jobs, and nobody lifts a hold by hand.

use super::{CoreCommit, PURPOSE_TICK, Pass, land, words};
use crate::core_body::part_a::pack::{RECORD_VERDICT, VerdictArgs};
use crate::types::CoreFacts;
use crate::verbs::VerbBody;
use crate::Gate;
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_decls::grant::Holder;
use core_pack_api::{ActContext, ActInput};
use core_rows::scope::ScopeValue;
use core_rows::store::Marker;

pub(super) fn test_runs_owed(gate: &mut Gate, pass: &mut Pass<'_>) {
    for marker in gate.store.markers(&core_pack::WORK_TEST_RUN) {
        match one(gate, &marker, pass) {
            Ok(true) => pass.drained(1),
            Ok(false) => {}
            Err(r) => pass.refuse(r),
        }
    }
}

/// One owed test run. `Ok(false)`: the body of the candidate's pin is not on this machine (the run is
/// owed where the body is), or the pass has no step left; the mark stays.
fn one(gate: &mut Gate, marker: &Marker, pass: &mut Pass<'_>) -> Result<bool, Refusal> {
    let read = gate.read_state(pass.times);
    let row = core_pack::read_catalogue(&read.snapshot).0.into_iter().find(|r| r.name().as_str().as_bytes() == marker.key.as_slice());
    // The pins a verdict is owed for, the hash in force first (`core_pack::pins_owed_a_test_run`): this run is the
    // first's, and the pack's one mark stays while another is owed, so an upgrade never takes the run of the code in force.
    let owed = row.map(|r| core_pack::pins_owed_a_test_run(&r)).unwrap_or_default();
    let commit = CoreCommit::new(gate, core_pack::WORK_TEST_RUN, &marker.key);
    // The first owed pin whose body this build carries: a pin whose body is elsewhere starves none behind it.
    let Some(body) = owed.iter().find_map(|p| gate.bodies.iter().find(|b| b.pin() == *p)).cloned() else {
        if !owed.is_empty() {
            return Ok(false);
        }
        // Nothing waits for a verdict (the candidate was removed, or what waits carries no code): the mark goes alone.
        pass.landed(land(gate, commit.clear(marker.clone()), pass.times)?);
        return Ok(true);
    };
    // The mark goes only when this run leaves no owed pin behind it.
    let commit = if owed.len() > 1 { commit } else { commit.clear(marker.clone()) };
    let pin = body.pin();
    let Some(VerbBody::Core(record)) = read.verbs.get(&RECORD_VERDICT).map(|v| v.body.clone()) else {
        return Err(Refusal::new(crate::words::NO_SUCH_VERB, format!("{RECORD_VERDICT} is not in the table of verbs")));
    };
    if !pass.take() {
        return Ok(false);
    }
    let run = body.test_run();
    let me = Holder::machine(gate.machine);
    let cx = ActContext {
        actor: me,
        for_whom: me,
        place: crate::open::vault_place(),
        settings: Default::default(),
        at: pass.times.recording,
        act: Id::of(PURPOSE_TICK, &[b"test run", &marker.key]),
        scope: ScopeValue::nothing(gate.machine, pass.times.authority),
    };
    let facts = CoreFacts {
        folded: &read.folded,
        tables: &read.tables,
        machine: read.machine,
        copy: read.copy,
        times: pass.times,
        signer: None,
        large_bytes_of: &|key| read.snapshot.blobs_of_row(key),
        children_in_vault: &|key, field| core_memory::children_of(&read.snapshot, key, field),
        live_held_of: &|row| core_pack::catalogue::live_held(&read.snapshot, row),
        called_by: None,
        parent_fields: &[],
        grant_basis: core_decls::grant::GrantBasis::None,
        heard_rows: None,
        person_labels_of: &|person| crate::types::person_labels_of(&read.snapshot, person),
    };
    let verdict = VerdictArgs { pack: pin.name.clone(), hash: pin.hash, passed: run.passed() };
    let input = ActInput { args: postcard::to_allocvec(&verdict).expect("a verdict encodes: plain data"), ..Default::default() }.encode();
    let answer = record(&cx, &read.snapshot, &input, &facts)?;
    pass.landed(land(gate, commit.batch(answer.batch), pass.times)?);
    if !run.passed() {
        pass.refuse(Refusal::new(words::TEST_RUN_FAILED, format!("the test run of {} failed: {}", pin.name, run.failed.join("; "))));
    }
    Ok(true)
}

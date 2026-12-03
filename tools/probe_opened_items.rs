// One line per item or field core-gate opens to core-gate-tests. Compiled against the core-gate a shipped build
// links (no feature): every line must be refused. Against the one built with `opened_for_its_tests`: none.
#![allow(unused, dead_code)]
use core_gate::Gate;
fn i01() { let _ = core_gate::call::run; }
fn i02() { let _ = core_gate::call::callers_admit; }
fn i03() { let _ = core_gate::call::resume_held; }
fn i04() { let _ = core_gate::call::run_again; }
fn i05() { use core_gate::call::invitee as m; }
fn i06() { use core_gate::call::measurement as m; }
fn i07() { use core_gate::call::nested as m; }
fn i08() { use core_gate::call::waiting as m; }
fn i09() { let _ = core_gate::call::FrozenActor::freeze; }
fn i10() { let _ = core_gate::call::FrozenActor::thaw; }
fn i11() { let _ = core_gate::call::FrozenOrigin::freeze; }
fn i12() { let _ = core_gate::call::FrozenOrigin::thaw; }
fn i13() { let _ = core_gate::call::nested::MAX_NESTED; }
fn i14() { let _ = core_gate::commit::commit_at; }
fn i15() { let _ = core_gate::commit::find_call; }
fn i16() { let _ = core_gate::open::plan_of; }
fn i17() { let _ = core_gate::open::vault_place; }
fn i18() { let _ = core_gate::effect::read_outside; }
fn i19() { let _: Option<core_gate::effect::JournalFacts> = None; }
fn i20() { let _ = core_gate::core_body::part_b::replica::hand_over_step; }
fn i21() { let _ = core_gate::tick::land; }
fn i22() { let _: Option<core_gate::tick::CoreCommit> = None; }
fn i23() { let _ = core_gate::tick::tick_with; }
fn i24() { let _ = core_gate::tick::run_steps; }
fn i25() { let _ = core_gate::tick::CORE_JOBS; }
fn i26() { let _: Option<&core_gate::tick::CoreJob> = None; }
fn i27() { use core_gate::tick::due as m; }
fn i28() { use core_gate::tick::people_jobs as m; }
fn i29() { let _ = Gate::read_state; }
fn i30() { let _ = core_gate::tick::due::worker; }
fn f01(g: &Gate) { let _ = &g.store; }
fn f02(g: &Gate) { let _ = &g.keystore; }
fn f03(g: &Gate) { let _ = &g.folded; }
fn f04(g: &Gate) { let _ = &g.tables; }
fn f05(g: &Gate) { let _ = &g.verbs; }
fn f06(g: &Gate) { let _ = &g.machine; }
fn f07(g: &Gate) { let _ = &g.copy; }
fn f08(g: &Gate) { let _ = &g.signing_key; }
fn f09(g: &Gate) { let _ = &g.nested; }

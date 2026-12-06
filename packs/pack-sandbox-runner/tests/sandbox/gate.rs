//! The sentences of the gate (brief section 6) the core passes today, and the four every pack owes, as far as they
//! reach a pack that writes no row.

use super::caller::{self, ECHO, OTHER, Ran, Run};
use super::{build_running, home, vault, vault_of};
use core_gate::CallAnswer;
use core_gate::core_body::part_a::setting as setting_verbs;
use core_grant::Reach;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::runner::{self, GuestStep, ImportAnswer, InProgramFence, InProgramGuest, RunnerStep};
use pack_sandbox_runner::forms::{FenceFor, FencesAnswer, FencesAsked, GuestProgram, Op, Origin};
use pack_sandbox_runner::{InProgram, keys, labels, verbs, words};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

fn run(vault: &mut proofs_host::Vault, program: &GuestProgram, input: &[u8], imports: Vec<Name>) -> Ran {
    let asked = Run { program: program.encode(), input: input.to_vec(), imports };
    vault.owner(caller::RUN, &asked, home())
}

fn fences(vault: &mut proofs_host::Vault, origin: Origin) -> FencesAnswer {
    vault.owner(verbs::FENCES, &FencesAsked { origin }, home())
}

fn name(text: &str) -> Value {
    Value::Name(Name::parse(text).expect("a value name"))
}

/// The guide's first of four: installed with the core's verb and a tick, nothing by hand; its verb answers the
/// Owner and a member (the role preset), and the own code's fence is the in-program one, labelled unproved (its
/// readiness probe is not run in this build: the decision fails closed to the label).
#[test]
fn the_pack_is_installed_and_used_with_no_step_by_hand() {
    let mut vault = vault();
    let owners = fences(&mut vault, Origin::Own);
    assert_eq!(owners.for_origin, FenceFor::Runs { fence: runner::FENCE_IN_PROGRAM, labels: vec![labels::FENCE_UNPROVEN], network: Name::new("none"), payment_keys_lent: false });
    let member = vault.let_in("a member", Some(home()));
    let answer = vault.call_as(&member.key, verbs::FENCES, &FencesAsked { origin: Origin::Own }, home());
    let CallAnswer::Done { .. } = answer else { panic!("a member holds sandbox.fences by the role preset: {answer:?}") };
}

/// Sentence 1, its steps (the manifest half is NOT PASSED, SBX-N1): a guest of the pack's format behind the
/// in-program fence, started through the Gate's runner port with no filler named, calls one import twice and
/// returns: two import steps (numbered 1 and 2), each answered by the caller, then done with the output built from
/// both answers.
#[test]
fn sentence_1_a_guest_behind_the_fence_inside_the_program_calls_one_import_twice_and_returns() {
    let mut vault = vault();
    let program = GuestProgram::new(vec![ECHO], vec![Op::Input, Op::Import(ECHO), Op::Import(ECHO), Op::Done]);
    let ran = run(&mut vault, &program, b"marker-wren", vec![ECHO]);
    assert_eq!(ran.asked, vec![(ECHO, b"marker-wren".to_vec(), 1), (ECHO, b"echo:marker-wren".to_vec(), 2)], "two import steps, the second asked with the first's answer");
    assert_eq!(ran.ended, RunnerStep::Done { output: b"echo:echo:marker-wren".to_vec() });
}

/// The pack's interpreter, counted: each load and each guest alive, the guests being the interpreter's own.
#[derive(Default)]
struct Counted {
    loaded: AtomicUsize,
    alive: Arc<AtomicUsize>,
}

struct CountedGuest(Box<dyn InProgramGuest>, Arc<AtomicUsize>);

impl Drop for CountedGuest {
    fn drop(&mut self) {
        self.1.fetch_sub(1, Ordering::SeqCst);
    }
}

impl InProgramGuest for CountedGuest {
    fn step(&mut self, answer: Option<ImportAnswer>, fuel: &mut u64) -> GuestStep {
        self.0.step(answer, fuel)
    }
}

impl InProgramFence for Counted {
    fn load(&self, code: &[u8], input: &[u8], fuel: &mut u64) -> Result<Box<dyn InProgramGuest>, Name> {
        let guest = InProgram::default().load(code, input, fuel)?;
        self.loaded.fetch_add(1, Ordering::SeqCst);
        self.alive.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(CountedGuest(guest, self.alive.clone())))
    }
}

/// Sentence 3, its second half (the first half, a sandboxed BODY of a pack, is NOT PASSED: a declaration names
/// `BodyForm::Compiled` only and the Gate is no caller of the runner for a body): after a close, a reopen and a
/// tick no guest lives, and the next call starts the guest again, with the same answer.
#[test]
fn sentence_3_after_a_close_a_reopen_and_a_tick_no_guest_lives_and_the_next_call_starts_the_guest_again() {
    let counted = Arc::new(Counted::default());
    let mut vault = vault_of(build_running(counted.clone()));
    let program = GuestProgram::new(vec![ECHO], vec![Op::Input, Op::Import(ECHO), Op::Done]);
    let first = run(&mut vault, &program, b"marker-ibis", vec![ECHO]);
    assert_eq!(counted.loaded.load(Ordering::SeqCst), 1);
    vault.close();
    vault.reopen();
    vault.ticks(1);
    assert_eq!(counted.alive.load(Ordering::SeqCst), 0, "no guest outlives the reopen");
    let again = run(&mut vault, &program, b"marker-ibis", vec![ECHO]);
    assert_eq!(counted.loaded.load(Ordering::SeqCst), 2, "the next call started the guest again");
    assert_eq!(again, first);
    assert_eq!(counted.alive.load(Ordering::SeqCst), 0, "no guest outlives the body that started it");
}

/// Sentence 4, the half this pack can judge (the guest's path is NOT PASSED, SBX-N2: a START carries no origin):
/// foreign code on a machine with no strong fence is refused `sandbox.no_fence_here`, naming the key, and is NOT
/// given the in-program fence; with `sandbox.foreign.fence` set to `in_program` by the Owner it is, with the taint
/// label, relayed network, and no payment key lent on an unproved fence.
#[test]
fn sentence_4_the_packs_judgement_refuses_foreign_code_with_no_strong_fence_and_admits_the_in_program_fence_only_when_the_owner_lowers_the_key() {
    let mut vault = vault();
    assert_eq!(fences(&mut vault, Origin::Foreign).for_origin, FenceFor::Refused { word: words::NO_FENCE_HERE, key: keys::FOREIGN_FENCE });
    for strong in ["microvm", "microvm_else_container", "not-a-fence"] {
        proofs_host::done(vault.set(None, keys::FOREIGN_FENCE, name(strong)), &setting_verbs::SET);
        assert_eq!(fences(&mut vault, Origin::Foreign).for_origin, FenceFor::Refused { word: words::NO_FENCE_HERE, key: keys::FOREIGN_FENCE }, "{strong}");
    }
    proofs_host::done(vault.set(None, keys::FOREIGN_FENCE, name("in_program")), &setting_verbs::SET);
    let lowered = fences(&mut vault, Origin::Foreign).for_origin;
    assert_eq!(lowered, FenceFor::Runs { fence: runner::FENCE_IN_PROGRAM, labels: vec![labels::FENCE_UNPROVEN, labels::FOREIGN_CODE_REACHES_THE_ENGINE], network: Name::new("relay"), payment_keys_lent: false });
    proofs_host::done(vault.set(None, keys::FOREIGN_FENCE, name("none")), &setting_verbs::SET);
    assert_eq!(fences(&mut vault, Origin::Foreign).for_origin, lowered, "`none` still gets the in-program fence where it stands: never no fence");
    proofs_host::done(vault.set(None, keys::NETWORK, name("not-a-network")), &setting_verbs::SET);
    proofs_host::done(vault.set(None, keys::UNPROVEN_FENCE_PAYMENT_KEYS, Value::Bool(true)), &setting_verbs::SET);
    let FenceFor::Runs { network, payment_keys_lent, .. } = fences(&mut vault, Origin::Foreign).for_origin else { panic!("it runs") };
    assert_eq!((network, payment_keys_lent), (Name::new("none"), true), "a network value that does not read is `none`; the Owner's key lends payment keys");
    for strictest in ["refuse", "not-a-rule"] {
        proofs_host::done(vault.set(None, keys::UNPROVEN_FENCE, name(strictest)), &setting_verbs::SET);
        assert_eq!(fences(&mut vault, Origin::Foreign).for_origin, FenceFor::Refused { word: words::UNPROVEN_FENCE_REFUSED, key: keys::UNPROVEN_FENCE }, "an unproved fence under `{strictest}` runs nothing");
        assert_eq!(fences(&mut vault, Origin::Own).for_origin, FenceFor::Refused { word: words::UNPROVEN_FENCE_REFUSED, key: keys::UNPROVEN_FENCE }, "own code too");
    }
}

/// Sentence 5, its second half (the first, a reader of the caller's run and the manifest, is NOT PASSED, SBX-N1):
/// an import the START does not admit is refused by the GATE (`gate.runner_import_not_named`, the word the caller
/// sees; the caller is never handed the import), and an import outside the guest's own table is refused by this
/// pack's LOAD (`sandbox.import_not_allowed`).
#[test]
fn sentence_5_an_import_not_admitted_is_refused_and_the_caller_sees_whose_word() {
    let mut vault = vault();
    let not_named = GuestProgram::new(vec![ECHO, OTHER], vec![Op::Input, Op::Import(OTHER), Op::Done]);
    let ran = run(&mut vault, &not_named, b"x", vec![ECHO]);
    assert_eq!(ran.ended, RunnerStep::Trapped { word: runner::IMPORT_NOT_NAMED });
    assert!(ran.asked.is_empty(), "the caller was never handed the import: {ran:?}");
    let refused = run(&mut vault, &not_named, b"x", vec![ECHO, OTHER]);
    assert_eq!(refused.ended, RunnerStep::Trapped { word: caller::REFUSED }, "named and refused by the caller: the guest ends with the caller's word");
    assert_eq!(refused.asked, vec![(OTHER, b"x".to_vec(), 1)]);
    let mut unlinked = not_named.clone();
    unlinked.imports = vec![ECHO];
    let ran = run(&mut vault, &unlinked, b"x", vec![ECHO, OTHER]);
    assert_eq!(ran.ended, RunnerStep::Trapped { word: words::IMPORT_NOT_ALLOWED });
    assert!(ran.asked.is_empty());
}

/// The step's fuel through the host: a guest whose work passes the runner's fuel of a step ends out of budget
/// between two ops; the caller was handed no import.
#[test]
fn a_guest_past_the_fuel_of_a_step_ends_out_of_budget_through_the_host() {
    let mut vault = vault();
    let mut ops = vec![Op::Input, Op::Input, Op::Concat];
    for _ in 0..40 {
        ops.extend([Op::Input, Op::Concat]);
    }
    ops.extend([Op::Import(ECHO), Op::Done]);
    let program = GuestProgram::new(vec![ECHO], ops);
    let ran = run(&mut vault, &program, &vec![7u8; 1024 * 1024], vec![ECHO]);
    assert!(matches!(ran.ended, RunnerStep::OutOfBudget { .. }), "{:?}", ran.ended);
    assert!(ran.asked.is_empty());
}

/// The RISKY keys: a member who holds `setting.set` at the vault changes the NORMAL key (so a refusal of a risky one
/// is the mark's, not a power she never had); each of the three risky keys is refused her
/// `setting.risky_needs_owner`; the Owner changes each.
#[test]
fn the_three_risky_keys_are_changed_by_the_owner_only() {
    let mut vault = vault();
    let mia = vault.let_in("Mia", Some(home()));
    vault.give(Holder::person(mia.person), None, &[setting_verbs::SET], Reach::Vault);
    let normal = vault.set(Some(mia.key.clone()), keys::UNPROVEN_FENCE, name("refuse"));
    assert!(matches!(normal, CallAnswer::Done { .. } | CallAnswer::Held { .. }), "her set of the normal key is applied or asked: {normal:?}");
    for (key, value) in [(keys::FOREIGN_FENCE, name("in_program")), (keys::NETWORK, name("direct")), (keys::UNPROVEN_FENCE_PAYMENT_KEYS, Value::Bool(true))] {
        let refusal = proofs_host::refused(vault.set(Some(mia.key.clone()), key.clone(), value.clone()));
        assert_eq!(refusal.word, core_setting::words::RISKY_NEEDS_OWNER, "{key}: {}", refusal.why);
        proofs_host::done(vault.set(None, key, value), &setting_verbs::SET);
    }
}

/// The guide's fourth (what stays): this pack writes no row, and a guest's run leaves its input and output in no
/// stored row and no large bytes after the act, with the pack's body switched off (scanned over EVERY stored row,
/// the scan first shown to see the guest's output where a verb whose answer is kept leaves it).
#[test]
fn a_guests_input_and_output_stay_in_no_stored_row_after_its_run_with_the_body_switched_off() {
    let program = GuestProgram::new(vec![ECHO], vec![Op::Input, Op::Bytes(b"marker-kite".to_vec()), Op::Concat, Op::Import(ECHO), Op::Done]);
    let mut control = vault();
    let asked = Run { program: program.encode(), input: b"marker-wren".to_vec(), imports: vec![ECHO] };
    let _: Ran = control.owner(caller::RUN_KEPT, &asked, home());
    assert!(!control.tables_holding(b"marker-kite").is_empty(), "the scan sees the guest's output in a kept answer");
    let mut vault = vault();
    let ran = run(&mut vault, &program, b"marker-wren", vec![ECHO]);
    assert_eq!(ran.ended, RunnerStep::Done { output: b"echo:marker-wrenmarker-kite".to_vec() }, "the markers ran through the guest");
    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_sandbox_runner::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.reopen();
    for marker in [b"marker-wren".as_slice(), b"marker-kite".as_slice()] {
        assert_eq!(vault.tables_holding(marker), Vec::<String>::new(), "a row holds {}", String::from_utf8_lossy(marker));
        assert_eq!(vault.large_bytes_holding(marker), Vec::<String>::new(), "large bytes hold {}", String::from_utf8_lossy(marker));
    }
}

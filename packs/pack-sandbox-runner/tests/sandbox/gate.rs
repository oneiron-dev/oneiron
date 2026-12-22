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
use pack_sandbox_runner::{fences, keys, labels, verbs, words};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

fn run(vault: &mut proofs_host::Vault, program: &GuestProgram, input: &[u8], imports: Vec<Name>) -> Ran {
    let asked = Run { program: program.encode(), input: input.to_vec(), imports };
    vault.owner(caller::RUN, &asked, home())
}

fn fences(vault: &mut proofs_host::Vault, origin: Origin) -> FencesAnswer {
    vault.owner(verbs::FENCES, &FencesAsked { origin }, home())
}

/// Own code's answer under the default keys: the in-program fence, labelled unproved, no network, no payment key.
fn owners_in_program() -> FenceFor {
    FenceFor::Runs { fence: runner::FENCE_IN_PROGRAM, labels: vec![labels::FENCE_UNPROVEN], network: Name::new("none"), payment_keys_lent: false }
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
    assert_eq!(owners.for_origin, owners_in_program());
    let member = vault.let_in("a member", Some(home()));
    let answer = vault.call_as(&member.key, verbs::FENCES, &FencesAsked { origin: Origin::Own }, home());
    let CallAnswer::Done { .. } = answer else { panic!("a member holds sandbox.fences by the role preset: {answer:?}") };
}

/// The fail-closed door (READING HIGH `interpreter.rs:57`): a START that skipped `sandbox.fences`, under the
/// default keys (which refuse foreign code on this machine), is refused by this pack's fence with its own word; no
/// guest step runs and the caller is handed no import.
#[test]
fn a_start_that_skipped_sandbox_fences_under_the_default_keys_is_refused_and_no_guest_step_runs() {
    let mut vault = vault();
    let program = GuestProgram::new(vec![ECHO], vec![Op::Input, Op::Import(ECHO), Op::Done]);
    let ran = run(&mut vault, &program, b"marker-wren", vec![ECHO]);
    assert_eq!(ran.ended, RunnerStep::Trapped { word: words::FENCE_NOT_ADMITTED_HERE });
    assert!(ran.asked.is_empty(), "no guest step ran: {ran:?}");
}

/// A guest kind of the TEST, not of this pack (whose fence admits no guest in this build): its code is the name of
/// the one import it asks, with its input as the arguments, and it ends with that import's answer. Counted: each
/// load, and each guest alive.
#[derive(Default)]
struct OneImport {
    loaded: AtomicUsize,
    alive: Arc<AtomicUsize>,
}

struct OneImportGuest {
    import: Name,
    args: Option<Vec<u8>>,
    alive: Arc<AtomicUsize>,
}

impl Drop for OneImportGuest {
    fn drop(&mut self) {
        self.alive.fetch_sub(1, Ordering::SeqCst);
    }
}

impl InProgramGuest for OneImportGuest {
    fn step(&mut self, answer: Option<ImportAnswer>, _fuel: &mut u64) -> GuestStep {
        match (self.args.take(), answer) {
            (Some(args), None) => GuestStep::Import { import: self.import.clone(), args },
            (None, Some(ImportAnswer::Answered { output })) => GuestStep::Done { output },
            (None, Some(ImportAnswer::Refused { word } | ImportAnswer::DoneNotAtHand { word })) => GuestStep::Trapped { word },
            _ => GuestStep::Trapped { word: words::ANSWER_NOT_ASKED },
        }
    }
}

impl InProgramFence for OneImport {
    fn load(&self, code: &[u8], input: &[u8], _fuel: &mut u64) -> Result<Box<dyn InProgramGuest>, Name> {
        let import = std::str::from_utf8(code).ok().and_then(|text| Name::parse(text).ok()).ok_or(words::GUEST_UNKNOWN)?;
        self.loaded.fetch_add(1, Ordering::SeqCst);
        self.alive.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(OneImportGuest { import, args: Some(input.to_vec()), alive: self.alive.clone() }))
    }
}

/// A run through `verb` of a guest of the test's own kind asking `import`.
fn run_one_import(vault: &mut proofs_host::Vault, verb: Name, import: &Name, input: &[u8], imports: Vec<Name>) -> Ran {
    let asked = Run { program: import.as_str().as_bytes().to_vec(), input: input.to_vec(), imports };
    vault.owner(verb, &asked, home())
}

/// Sentence 3, its second half, as far as a guest can run in this build (READING HIGH `gate.rs:100`): a guest left
/// WAITING on an import (its caller STARTed it and never resumed or dropped it) is gone once that act ends (the Gate
/// ends the guests of an act), and stays gone after a close, a reopen and a tick, before the next START; the next
/// call starts the guest again, with the same answer. The guest is the test's own
/// kind: this pack's fence admits no guest in this build, so with it the half is NOT PASSED (SBX-N2); the first
/// half, a sandboxed BODY of a pack, is NOT PASSED (a declaration names `BodyForm::Compiled` only).
#[test]
fn sentence_3_a_guest_left_waiting_on_an_import_is_gone_when_its_act_ends_and_after_a_close_a_reopen_and_a_tick() {
    let fence = Arc::new(OneImport::default());
    let mut vault = vault_of(build_running(fence.clone()));
    let waiting = run_one_import(&mut vault, caller::START_ONLY, &ECHO, b"marker-ibis", vec![ECHO]);
    assert!(matches!(waiting.ended, RunnerStep::Import { .. }), "the act ended with its guest waiting on an import: {waiting:?}");
    assert_eq!(fence.loaded.load(Ordering::SeqCst), 1);
    assert_eq!(fence.alive.load(Ordering::SeqCst), 0, "the guest left waiting did not outlive the act that started it");
    vault.close();
    vault.reopen();
    vault.ticks(1);
    assert_eq!(fence.alive.load(Ordering::SeqCst), 0, "no guest outlives the reopen");
    assert_eq!(fence.loaded.load(Ordering::SeqCst), 1, "gone before the next start");
    let again = run_one_import(&mut vault, caller::RUN, &ECHO, b"marker-ibis", vec![ECHO]);
    assert_eq!(fence.loaded.load(Ordering::SeqCst), 2, "the next call started the guest again");
    assert_eq!(again.ended, RunnerStep::Done { output: b"echo:marker-ibis".to_vec() });
    assert_eq!(fence.alive.load(Ordering::SeqCst), 0, "no guest outlives the body that started it");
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
    let none = FenceFor::Runs { fence: fences::NONE, labels: vec![labels::FENCE_UNPROVEN, labels::FOREIGN_CODE_REACHES_THE_ENGINE], network: Name::new("relay"), payment_keys_lent: false };
    assert_eq!(fences(&mut vault, Origin::Foreign).for_origin, none, "the Owner's `none` is no fence, said so and labelled: never the in-program fence in its place");
    assert_eq!(fences(&mut vault, Origin::Own).for_origin, owners_in_program(), "own code keeps the in-program fence");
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

/// Sentence 5, the part the core passes (PART: the first half, a reader of the caller's run and the manifest, is
/// NOT PASSED, SBX-N1; the refusal is the GATE's word, not this pack's: SBX-N3): an import the START does not name is
/// refused by the Gate (`gate.runner_import_not_named`) and the caller is never handed it; an import named and
/// refused by the caller ends the guest with the caller's word. The guest is the test's own kind (this pack's fence
/// admits none in this build); the pack's own link refusal (`sandbox.import_not_allowed`) is a unit test.
#[test]
fn sentence_5_part_an_import_the_start_does_not_name_is_refused_with_the_gates_word() {
    let mut vault = vault_of(build_running(Arc::new(OneImport::default())));
    let ran = run_one_import(&mut vault, caller::RUN, &OTHER, b"x", vec![ECHO]);
    assert_eq!(ran.ended, RunnerStep::Trapped { word: runner::IMPORT_NOT_NAMED });
    assert!(ran.asked.is_empty(), "the caller was never handed the import: {ran:?}");
    let refused = run_one_import(&mut vault, caller::RUN, &OTHER, b"x", vec![ECHO, OTHER]);
    assert_eq!(refused.ended, RunnerStep::Trapped { word: caller::REFUSED }, "named and refused by the caller: the guest ends with the caller's word");
    assert_eq!(refused.asked, vec![(OTHER, b"x".to_vec(), 1)]);
}

/// The RISKY keys: a member who holds `setting.set` at the vault changes the NORMAL key (so a refusal of a risky one
/// is the mark's, not a power the member never had); each of the three risky keys is refused the member
/// `setting.risky_needs_owner`; the Owner changes each.
#[test]
fn the_three_risky_keys_are_changed_by_the_owner_only() {
    let mut vault = vault();
    let member = vault.let_in("a member", Some(home()));
    vault.give(Holder::person(member.person), None, &[setting_verbs::SET], Reach::Vault);
    let normal = vault.set_signed(Some(member.key.clone()), keys::UNPROVEN_FENCE, name("refuse"));
    assert!(matches!(normal, CallAnswer::Done { .. } | CallAnswer::Held { .. }), "the member's set of the normal key is applied or asked: {normal:?}");
    for (key, value) in [(keys::FOREIGN_FENCE, name("in_program")), (keys::NETWORK, name("direct")), (keys::UNPROVEN_FENCE_PAYMENT_KEYS, Value::Bool(true))] {
        let refusal = proofs_host::refused(vault.set(Some(member.key.clone()), key.clone(), value.clone()));
        assert_eq!(refusal.word, core_setting::words::RISKY_NEEDS_OWNER, "{key}: {}", refusal.why);
        proofs_host::done(vault.set(None, key, value), &setting_verbs::SET);
    }
}

/// The guide's fourth (what stays): this pack writes no row, and a guest's run leaves its input and output in no
/// stored row and no large bytes after the act, with the pack's body switched off (scanned over EVERY stored row,
/// the scan first shown to see the guest's output where a verb whose answer is kept leaves it). The guest is the
/// test's own kind: this pack's fence admits none in this build.
#[test]
fn a_guests_input_and_output_stay_in_no_stored_row_after_its_run_with_the_body_switched_off() {
    let one_import = || vault_of(build_running(Arc::new(OneImport::default())));
    let mut control = one_import();
    let _: Ran = run_one_import(&mut control, caller::RUN_KEPT, &ECHO, b"marker-wren", vec![ECHO]);
    assert!(!control.tables_holding(b"echo:marker-wren").is_empty(), "the scan sees the guest's output in a kept answer");
    let mut vault = one_import();
    let ran = run_one_import(&mut vault, caller::RUN, &ECHO, b"marker-wren", vec![ECHO]);
    assert_eq!(ran.ended, RunnerStep::Done { output: b"echo:marker-wren".to_vec() }, "the marker ran through the guest");
    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_sandbox_runner::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.reopen();
    for marker in [b"marker-wren".as_slice()] {
        assert_eq!(vault.tables_holding(marker), Vec::<String>::new(), "a row holds {}", String::from_utf8_lossy(marker));
        assert_eq!(vault.large_bytes_holding(marker), Vec::<String>::new(), "large bytes hold {}", String::from_utf8_lossy(marker));
    }
}

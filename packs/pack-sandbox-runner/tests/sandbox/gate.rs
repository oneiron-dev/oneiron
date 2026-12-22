//! The sentences of the gate (brief section 6) the core passes today, and the four every pack owes, as far as they
//! reach a pack that writes no row.

use super::caller::{self, ECHO, Ran, Run};
use super::{build_running, home, vault, vault_of};
use core_gate::CallAnswer;
use core_gate::core_body::part_a::setting as setting_verbs;
use core_grant::Reach;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::runner::{self, GuestStep, ImportAnswer, InProgramFence, InProgramGuest, RunnerStep};
use pack_sandbox_runner::forms::{FenceFor, FencesAnswer, FencesAsked, GuestProgram, Origin};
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

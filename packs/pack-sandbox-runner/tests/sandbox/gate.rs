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
use pack_sandbox_runner::forms::{FenceFor, FencesAnswer, FencesAsked, Origin};
use pack_sandbox_runner::{fences, keys, labels, verbs, words};
use std::sync::Arc;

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
/// the one import it asks, with its input as the arguments, and it ends with that import's answer.
struct OneImport;

struct OneImportGuest {
    import: Name,
    args: Option<Vec<u8>>,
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
        Ok(Box::new(OneImportGuest { import, args: Some(input.to_vec()) }))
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
    let one_import = || vault_of(build_running(Arc::new(OneImport)));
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

#[test]
fn p29_workspace_policy_seed_authorized_override_and_unauthorized() {
    use pack_sandbox_runner::proposal_receiver::{
        LayMode, PlacementFailure, WorkspacePlacement, WorkspacePolicy,
    };
    use pack_sandbox_runner::values;
    core_pack::validate(&pack_sandbox_runner::declaration()).unwrap();
    let mut vault = vault();
    let policy = |v: &mut proofs_host::Vault| {
        let gate = v.host().gate();
        WorkspacePolicy::read(|key| gate.machine_setting_in_force(key)).unwrap()
    };
    let seed = policy(&mut vault);
    assert_eq!(seed.placement, WorkspacePlacement::SplitBuildVolume);
    assert_eq!(seed.lay_mode, LayMode::ReflinkElseDelta);
    assert_eq!(seed.headroom_min_bytes, 1 << 30);
    assert_eq!(seed.rescue_reserve_bytes, 1 << 28);
    assert_eq!(
        seed.capabilities(false, true),
        Err(PlacementFailure::SharedDevice)
    );
    let fallback = seed.capabilities(true, false).unwrap();
    assert_eq!(fallback.lay_mode, LayMode::StreamCopy);
    assert_eq!(
        fallback.fallback,
        Some(PlacementFailure::ReflinkUnavailable)
    );
    assert!(!fallback.evict_on_failed_rescue && fallback.split_disk);
    let member = vault.let_in("builder", Some(home()));
    vault.give(
        Holder::person(member.person),
        None,
        &[setting_verbs::SET],
        Reach::Vault,
    );
    let risky = [
        keys::WORKSPACE_ALLOW_DEGRADED_PLACEMENT,
        keys::WORKSPACE_EVICT_ON_FAILED_RESCUE,
    ];
    for key in risky.clone() {
        let attempt = vault.set(Some(member.key.clone()), key, Value::Bool(true));
        assert_eq!(
            proofs_host::refused(attempt).word,
            core_setting::words::RISKY_NEEDS_OWNER
        );
        let same = policy(&mut vault);
        assert_eq!(
            same.capabilities(false, true),
            Err(PlacementFailure::SharedDevice)
        );
        assert_eq!(same.capabilities(true, false).unwrap(), fallback);
    }
    for (key, value) in [
        (keys::WORKSPACE_PLACEMENT, name(values::VAULT_BESIDE_STORE)),
        (keys::WORKSPACE_LAY_MODE, name(values::OVERLAY)),
        (keys::WORKSPACE_HEADROOM_MIN_BYTES, Value::Int(1024)),
        (keys::WORKSPACE_RESCUE_RESERVE_BYTES, Value::Int(4096)),
    ]
    .into_iter()
    .chain(risky.map(|k| (k, Value::Bool(true))))
    {
        proofs_host::done(vault.set(None, key, value), &setting_verbs::SET);
    }
    let owner = policy(&mut vault);
    assert_eq!(owner.placement, WorkspacePlacement::VaultBesideStore);
    assert_eq!(
        (owner.headroom_min_bytes, owner.rescue_reserve_bytes),
        (1024, 4096)
    );
    let evidence = owner.capabilities(false, true).unwrap();
    assert_eq!(evidence.degraded, Some(PlacementFailure::SharedDevice));
    assert!(evidence.reflink_supported && evidence.evict_on_failed_rescue && !evidence.split_disk);
    assert_eq!(evidence.lay_mode, LayMode::Overlay);
}


fn run_origin(
    vault: &mut proofs_host::Vault,
    program: Vec<u8>,
    input: &[u8],
    imports: Vec<Name>,
    origin: Option<runner::GuestOrigin>,
    proved: bool,
) -> caller::RanWithManifest {
    let asked = caller::RunOrigin {
        program,
        input: input.to_vec(),
        imports,
        origin,
        proved,
    };
    vault.owner(caller::RUN_ORIGIN, &asked, home())
}

fn vault_with_probe(probe: pack_sandbox_runner::HostFenceProbe) -> proofs_host::Vault {
    let build = proofs_host::Build::default()
        .with_pack(
            pack_sandbox_runner::declaration(),
            pack_sandbox_runner::body_with_probe(probe),
        )
        .with_pack(caller::declaration(), caller::body())
        .with_in_program_runner(
            runner::FENCE_IN_PROGRAM,
            Arc::new(pack_sandbox_runner::InProgram::default()),
        );
    vault_of(build)
}

#[test]
fn a_start_cannot_use_a_different_interpreters_readiness() {
    use core_pack_api::runner::{FenceLoadContext, GuestOrigin, RunnerStart};
    use pack_sandbox_runner::forms::{GuestProgram, Op};
    use pack_sandbox_runner::{InProgram, values};

    // This guest fits in four bytes, but the readiness probe does not.
    let code = GuestProgram::new(vec![], vec![Op::Input, Op::Done]).encode();
    let start = RunnerStart::new(
        core_pack_api::ContentHash::of(&code),
        vec![1],
        runner::FENCE_IN_PROGRAM,
        vec![],
    );
    let refuse = name(values::REFUSE);
    let ctx = FenceLoadContext::new(GuestOrigin::Own, &start)
        .with_unproven_fence(Some(&refuse))
        .with_in_program_proved(true);
    let interpreter = InProgram::with_memory_bytes(4);
    let mut fuel = 100;
    let (loaded, manifest) = pack_sandbox_runner::with_manifest(|| {
        interpreter.load_with_context(&ctx, &code, &start.input, &mut fuel)
    });
    assert_eq!(loaded.err(), Some(words::UNPROVEN_FENCE_REFUSED));
    assert_eq!(fuel, 100);
    assert!(manifest.is_none());
}

#[test]
fn a_load_cannot_reuse_an_admission_for_other_code_input_or_imports() {
    use core_pack_api::runner::{FenceLoadContext, GuestOrigin, RunnerStart};
    use pack_sandbox_runner::forms::{GuestProgram, Op};
    use pack_sandbox_runner::{InProgram, values};

    let code = GuestProgram::new(vec![ECHO], vec![Op::Input, Op::Import(ECHO), Op::Done]).encode();
    let start = RunnerStart::new(
        core_pack_api::ContentHash::of(&code),
        vec![1],
        runner::FENCE_IN_PROGRAM,
        vec![],
    );
    let labelled = name(values::RUN_LABELLED);
    let ctx = FenceLoadContext::new(GuestOrigin::Own, &start)
        .with_unproven_fence(Some(&labelled));
    let other = GuestProgram::new(vec![], vec![Op::Input, Op::Done]).encode();
    for (bytes, input, expected) in [
        (&other, &[1], words::FENCE_NOT_ADMITTED_HERE),
        (&code, &[2], words::FENCE_NOT_ADMITTED_HERE),
        (&code, &[1], words::IMPORT_NOT_ALLOWED),
    ] {
        let mut fuel = 100;
        let (loaded, manifest) = pack_sandbox_runner::with_manifest(|| {
            InProgram::default().load_with_context(&ctx, bytes, input, &mut fuel)
        });
        assert_eq!(loaded.err(), Some(expected));
        assert_eq!(fuel, 100);
        assert!(manifest.is_none());
    }
}

#[test]
fn in_program_fence_admits_own_code_enforces_fuel_and_refuses_foreign_under_default_floor() {
    use core_pack_api::declaration::ContentHash;
    use core_pack_api::runner::{FenceLoadContext, GuestOrigin, RunnerStart};
    use pack_sandbox_runner::forms::{GuestProgram, Op};
    use pack_sandbox_runner::{InProgram, values};

    let program = GuestProgram::new(
        vec![ECHO],
        vec![
            Op::Input,
            Op::Import(ECHO),
            Op::Bytes(b"!".to_vec()),
            Op::Concat,
            Op::Done,
        ],
    );
    let code = program.encode();
    let start = RunnerStart::new(
        ContentHash::of(&code),
        b"ping".to_vec(),
        runner::FENCE_IN_PROGRAM,
        vec![ECHO],
    );
    let interpreter = InProgram::default();

    // 1. Bare load() always fails closed without spending fuel.
    let mut bare_fuel = 1_000;
    assert_eq!(
        interpreter.load(&code, b"ping", &mut bare_fuel).err(),
        Some(words::FENCE_NOT_ADMITTED_HERE)
    );
    assert_eq!(bare_fuel, 1_000);

    // 2. load_with_context admits Own code when sandbox settings admit the fence.
    let foreign_default = name(values::MICROVM_ELSE_CONTAINER);
    let unproven_labelled = name(values::RUN_LABELLED);
    let own_ctx = FenceLoadContext::new(GuestOrigin::Own, &start)
        .with_foreign_fence(Some(&foreign_default))
        .with_unproven_fence(Some(&unproven_labelled));
    let mut own_fuel = 1_000;
    let mut guest = interpreter
        .load_with_context(&own_ctx, &code, b"ping", &mut own_fuel)
        .expect("Own code admitted under in-program fence");
    assert!(own_fuel < 1_000, "load spent fuel");
    assert_eq!(
        guest.step(None, &mut own_fuel),
        GuestStep::Import {
            import: ECHO,
            args: b"ping".to_vec()
        }
    );
    assert_eq!(
        guest.step(
            Some(ImportAnswer::Answered {
                output: b"echo:ping".to_vec()
            }),
            &mut own_fuel,
        ),
        GuestStep::Done {
            output: b"echo:ping!".to_vec()
        }
    );

    // 3. Fuel exhaustion stops cleanly at load and mid-step, ending the guest.
    let mut tiny_load = 1;
    assert_eq!(
        interpreter
            .load_with_context(&own_ctx, &code, b"ping", &mut tiny_load)
            .err(),
        Some(words::FUEL_SPENT_AT_LOAD)
    );
    assert_eq!(tiny_load, 0);

    let mut step_guest = interpreter
        .load_with_context(&own_ctx, &code, b"ping", &mut 1_000)
        .expect("loads with enough fuel");
    let mut tiny_step = 1;
    assert_eq!(step_guest.step(None, &mut tiny_step), GuestStep::OutOfFuel);
    assert_eq!(tiny_step, 0);
    assert_eq!(
        step_guest.step(None, &mut 1_000),
        GuestStep::Trapped {
            word: words::GUEST_ENDED
        }
    );

    // 4. Foreign code is strictly refused under default microvm / microvm_else_container floors.
    for floor_name in [values::MICROVM, values::MICROVM_ELSE_CONTAINER] {
        let floor_val = name(floor_name);
        let foreign_ctx = FenceLoadContext::new(GuestOrigin::Foreign, &start)
            .with_foreign_fence(Some(&floor_val))
            .with_unproven_fence(Some(&unproven_labelled))
            .with_in_program_proved(true);
        let mut f = 1_000;
        assert_eq!(
            interpreter
                .load_with_context(&foreign_ctx, &code, b"ping", &mut f)
                .err(),
            Some(words::FENCE_NOT_ADMITTED_HERE),
            "foreign must be refused under {floor_name}"
        );
        assert_eq!(f, 1_000);
    }

    // 5. Unproven policy `refuse` blocks unproved Own code until proved.
    let refuse_val = name(values::REFUSE);
    let refused_unproven_ctx = FenceLoadContext::new(GuestOrigin::Own, &start)
        .with_foreign_fence(Some(&foreign_default))
        .with_unproven_fence(Some(&refuse_val))
        .with_in_program_proved(false);
    assert_eq!(
        interpreter
            .load_with_context(&refused_unproven_ctx, &code, b"ping", &mut 1_000)
            .err(),
        Some(words::UNPROVEN_FENCE_REFUSED)
    );

    // 6. End-to-end through real Vault + Gate + BoundedRunner + InProgram.
    let mut v = vault();
    let ran_own = run_origin(
        &mut v,
        code.clone(),
        b"vault",
        vec![ECHO],
        Some(GuestOrigin::Own),
        false,
    );
    assert_eq!(
        ran_own.ended,
        RunnerStep::Done {
            output: b"echo:vault!".to_vec()
        }
    );
    assert_eq!(ran_own.asked, vec![(ECHO, b"vault".to_vec(), 1)]);

    // Foreign and omitted-origin both fail closed under default floor through Gate.
    for origin in [Some(GuestOrigin::Foreign), None] {
        let refused = run_origin(&mut v, code.clone(), b"vault", vec![ECHO], origin, true);
        assert_eq!(
            refused.ended,
            RunnerStep::Trapped {
                word: words::FENCE_NOT_ADMITTED_HERE
            }
        );
        assert!(refused.asked.is_empty());
    }

    // Owner lowering sandbox.foreign.fence = in_program admits foreign code.
    proofs_host::done(
        v.set(None, keys::FOREIGN_FENCE, name(values::IN_PROGRAM)),
        &setting_verbs::SET,
    );
    let ran_foreign = run_origin(
        &mut v,
        code,
        b"ext",
        vec![ECHO],
        Some(GuestOrigin::Foreign),
        true,
    );
    assert_eq!(
        ran_foreign.ended,
        RunnerStep::Done {
            output: b"echo:ext!".to_vec()
        }
    );
}

#[test]
fn sandbox_fences_reflects_probed_capabilities_and_omits_unproven_label_when_proved() {
    use pack_sandbox_runner::fence_choice::FencesHere;
    use pack_sandbox_runner::forms::FenceHere;
    use pack_sandbox_runner::interpreter_pin::probe_in_program_readiness;
    use pack_sandbox_runner::{HostFenceProbe, InProgram, values};

    // Fail-closed when unproved (no probe supplied).
    let mut unproved_vault = vault();
    let unproved_own = fences(&mut unproved_vault, Origin::Own);
    assert_eq!(
        unproved_own.here,
        vec![FenceHere {
            fence: runner::FENCE_IN_PROGRAM,
            proved: false
        }]
    );
    assert_eq!(unproved_own.for_origin, owners_in_program());

    // Readiness probe fails on a broken interpreter and succeeds on the healthy interpreter.
    assert!(probe_in_program_readiness(&InProgram::with_memory_bytes(4)).is_err());
    let proof = probe_in_program_readiness(&InProgram::default())
        .expect("healthy InProgram interpreter passes interpreter_pin readiness probe");

    // Probed in-program fence: proved == true, FENCE_UNPROVEN omitted, runs even under `refuse`.
    let probe = HostFenceProbe::new(FencesHere::default(), Some(proof));
    let mut proved_vault = vault_with_probe(probe);
    let proved_own = fences(&mut proved_vault, Origin::Own);
    assert_eq!(
        proved_own.here,
        vec![FenceHere {
            fence: runner::FENCE_IN_PROGRAM,
            proved: true
        }]
    );
    assert_eq!(
        proved_own.for_origin,
        FenceFor::Runs {
            fence: runner::FENCE_IN_PROGRAM,
            labels: vec![],
            network: Name::new("none"),
            payment_keys_lent: true,
        }
    );

    proofs_host::done(
        proved_vault.set(None, keys::UNPROVEN_FENCE, name(values::REFUSE)),
        &setting_verbs::SET,
    );
    assert_eq!(
        fences(&mut proved_vault, Origin::Own).for_origin,
        FenceFor::Runs {
            fence: runner::FENCE_IN_PROGRAM,
            labels: vec![],
            network: Name::new("none"),
            payment_keys_lent: true,
        },
        "proved in-program fence stays admitted even when sandbox.unproven_fence = refuse"
    );

    // Foreign still fails closed when no strong fence is present on the host.
    assert_eq!(
        fences(&mut proved_vault, Origin::Foreign).for_origin,
        FenceFor::Refused {
            word: words::NO_FENCE_HERE,
            key: keys::FOREIGN_FENCE
        }
    );

    // Lowering foreign floor keeps FOREIGN_CODE_REACHES_THE_ENGINE while omitting FENCE_UNPROVEN.
    proofs_host::done(
        proved_vault.set(None, keys::FOREIGN_FENCE, name(values::IN_PROGRAM)),
        &setting_verbs::SET,
    );
    assert_eq!(
        fences(&mut proved_vault, Origin::Foreign).for_origin,
        FenceFor::Runs {
            fence: runner::FENCE_IN_PROGRAM,
            labels: vec![labels::FOREIGN_CODE_REACHES_THE_ENGINE],
            network: Name::new("relay"),
            payment_keys_lent: true,
        }
    );

    // Strong host capabilities (KVM + microVM + container) are reported and preferred,
    // staying unproved until live microVM/container readiness probes exist.
    let strong_probe = HostFenceProbe::new(
        FencesHere {
            kvm_device: true,
            microvm_installed: true,
            container: true,
        },
        Some(proof),
    );
    let mut strong_vault = vault_with_probe(strong_probe);
    let strong_foreign = fences(&mut strong_vault, Origin::Foreign);
    assert_eq!(
        strong_foreign.here,
        vec![
            FenceHere {
                fence: fences::MICROVM,
                proved: false
            },
            FenceHere {
                fence: fences::CONTAINER,
                proved: false
            },
            FenceHere {
                fence: runner::FENCE_IN_PROGRAM,
                proved: true
            },
        ]
    );
    assert_eq!(
        strong_foreign.for_origin,
        FenceFor::Runs {
            fence: fences::MICROVM,
            labels: vec![labels::FENCE_UNPROVEN],
            network: Name::new("relay"),
            payment_keys_lent: false,
        }
    );
}

#[test]
fn microvm_and_container_presence_without_readiness_probe_stays_unproven_fail_closed() {
    use pack_sandbox_runner::fence_choice::FencesHere;
    use pack_sandbox_runner::forms::FenceHere;
    use pack_sandbox_runner::interpreter_pin::probe_in_program_readiness;
    use pack_sandbox_runner::{HostFenceProbe, InProgram, values};

    let proof = probe_in_program_readiness(&InProgram::default())
        .expect("healthy InProgram passes readiness probe");

    // Both microVM and container present on disk, with no live strong-fence readiness probe.
    let both = HostFenceProbe::new(
        FencesHere {
            kvm_device: true,
            microvm_installed: true,
            container: true,
        },
        Some(proof),
    );
    let mut vault_both = vault_with_probe(both);
    let foreign_both = fences(&mut vault_both, Origin::Foreign);
    assert_eq!(
        foreign_both.here,
        vec![
            FenceHere {
                fence: fences::MICROVM,
                proved: false,
            },
            FenceHere {
                fence: fences::CONTAINER,
                proved: false,
            },
            FenceHere {
                fence: runner::FENCE_IN_PROGRAM,
                proved: true,
            },
        ]
    );
    assert_eq!(
        foreign_both.for_origin,
        FenceFor::Runs {
            fence: fences::MICROVM,
            labels: vec![labels::FENCE_UNPROVEN],
            network: Name::new("relay"),
            payment_keys_lent: false,
        }
    );
    proofs_host::done(
        vault_both.set(None, keys::UNPROVEN_FENCE, name(values::REFUSE)),
        &setting_verbs::SET,
    );
    assert_eq!(
        fences(&mut vault_both, Origin::Foreign).for_origin,
        FenceFor::Refused {
            word: words::UNPROVEN_FENCE_REFUSED,
            key: keys::UNPROVEN_FENCE,
        }
    );
    assert_eq!(
        fences(&mut vault_both, Origin::Own).for_origin,
        FenceFor::Runs {
            fence: runner::FENCE_IN_PROGRAM,
            labels: vec![],
            network: Name::new("none"),
            payment_keys_lent: true,
        }
    );

    // Container-only presence also stays unproved and fails closed under `refuse`.
    let container_only = HostFenceProbe::new(
        FencesHere {
            kvm_device: false,
            microvm_installed: false,
            container: true,
        },
        Some(proof),
    );
    let mut vault_container = vault_with_probe(container_only);
    let foreign_container = fences(&mut vault_container, Origin::Foreign);
    assert_eq!(
        foreign_container.here,
        vec![
            FenceHere {
                fence: fences::CONTAINER,
                proved: false,
            },
            FenceHere {
                fence: runner::FENCE_IN_PROGRAM,
                proved: true,
            },
        ]
    );
    assert_eq!(
        foreign_container.for_origin,
        FenceFor::Runs {
            fence: fences::CONTAINER,
            labels: vec![labels::FENCE_UNPROVEN],
            network: Name::new("relay"),
            payment_keys_lent: false,
        }
    );
    proofs_host::done(
        vault_container.set(None, keys::UNPROVEN_FENCE, name(values::REFUSE)),
        &setting_verbs::SET,
    );
    assert_eq!(
        fences(&mut vault_container, Origin::Foreign).for_origin,
        FenceFor::Refused {
            word: words::UNPROVEN_FENCE_REFUSED,
            key: keys::UNPROVEN_FENCE,
        }
    );
}

#[test]
fn sandbox_guest_start_records_manifest_with_fence_budget_hash_and_labels() {
    use core_pack_api::declaration::ContentHash;
    use core_pack_api::runner::{FenceLoadContext, GuestOrigin, RunnerStart};
    use pack_sandbox_runner::forms::{GuestProgram, Manifest, Op};
    use pack_sandbox_runner::interpreter::DEFAULT_MEMORY_BYTES;
    use pack_sandbox_runner::interpreter_pin::probe_in_program_readiness;
    use pack_sandbox_runner::{InProgram, values};

    let program = GuestProgram::new(vec![ECHO], vec![Op::Input, Op::Import(ECHO), Op::Done]);
    let code = program.encode();
    let expected_hash = ContentHash::of(&code);
    let mut v = vault();

    // 1. Unproved Own start records manifest with fence, budget, hash, network, FENCE_UNPROVEN.
    let unproved = run_origin(
        &mut v,
        code.clone(),
        b"m1",
        vec![ECHO],
        Some(GuestOrigin::Own),
        false,
    );
    assert_eq!(
        unproved.ended,
        RunnerStep::Done {
            output: b"echo:m1".to_vec()
        }
    );
    let m1 = unproved.manifest.expect("unproved Own start records manifest");
    assert_eq!(
        m1,
        Manifest {
            fence: runner::FENCE_IN_PROGRAM,
            proved: false,
            guest: expected_hash,
            fuel: 100_000,
            memory_bytes: DEFAULT_MEMORY_BYTES,
            network: Name::new("none"),
            labels: vec![labels::FENCE_UNPROVEN],
        }
    );
    assert_eq!(Manifest::read(&m1.encode()), Some(m1));

    // 2. Proved Own start omits FENCE_UNPROVEN and sets proved=true.
    let _proof = probe_in_program_readiness(&InProgram::default()).expect("probe passes");
    let proved = run_origin(
        &mut v,
        code.clone(),
        b"m2",
        vec![ECHO],
        Some(GuestOrigin::Own),
        true,
    );
    assert_eq!(
        proved.ended,
        RunnerStep::Done {
            output: b"echo:m2".to_vec()
        }
    );
    let m2 = proved.manifest.expect("proved Own start records manifest");
    assert_eq!(
        m2,
        Manifest {
            fence: runner::FENCE_IN_PROGRAM,
            proved: true,
            guest: expected_hash,
            fuel: 100_000,
            memory_bytes: DEFAULT_MEMORY_BYTES,
            network: Name::new("none"),
            labels: vec![],
        }
    );

    // 3. Refused Foreign start under default floor records NO manifest.
    let refused = run_origin(
        &mut v,
        code.clone(),
        b"m3",
        vec![ECHO],
        Some(GuestOrigin::Foreign),
        true,
    );
    assert_eq!(
        refused.ended,
        RunnerStep::Trapped {
            word: words::FENCE_NOT_ADMITTED_HERE
        }
    );
    assert_eq!(refused.manifest, None);

    // 4. Owner-admitted Foreign start records network + taint labels (with/without FENCE_UNPROVEN).
    proofs_host::done(
        v.set(None, keys::FOREIGN_FENCE, name(values::IN_PROGRAM)),
        &setting_verbs::SET,
    );
    proofs_host::done(
        v.set(None, keys::NETWORK, name(values::DIRECT)),
        &setting_verbs::SET,
    );
    let foreign_unproved = run_origin(
        &mut v,
        code.clone(),
        b"m4",
        vec![ECHO],
        Some(GuestOrigin::Foreign),
        false,
    );
    assert_eq!(
        foreign_unproved.manifest,
        Some(Manifest {
            fence: runner::FENCE_IN_PROGRAM,
            proved: false,
            guest: expected_hash,
            fuel: 100_000,
            memory_bytes: DEFAULT_MEMORY_BYTES,
            network: Name::new("direct"),
            labels: vec![labels::FENCE_UNPROVEN, labels::FOREIGN_CODE_REACHES_THE_ENGINE],
        })
    );
    let foreign_proved = run_origin(
        &mut v,
        code.clone(),
        b"m5",
        vec![ECHO],
        Some(GuestOrigin::Foreign),
        true,
    );
    assert_eq!(
        foreign_proved.manifest,
        Some(Manifest {
            fence: runner::FENCE_IN_PROGRAM,
            proved: true,
            guest: expected_hash,
            fuel: 100_000,
            memory_bytes: DEFAULT_MEMORY_BYTES,
            network: Name::new("direct"),
            labels: vec![labels::FOREIGN_CODE_REACHES_THE_ENGINE],
        })
    );

    // 5. Custom interpreter memory and fuel budgets are reflected faithfully in the manifest.
    let custom = InProgram::with_memory_bytes(4_096);
    let start = RunnerStart::new(
        expected_hash,
        b"m6".to_vec(),
        runner::FENCE_IN_PROGRAM,
        vec![ECHO],
    );
    let ctx = FenceLoadContext::new(GuestOrigin::Own, &start).with_in_program_proved(true);
    let mut fuel = 7_500;
    let (loaded, custom_manifest) = pack_sandbox_runner::with_manifest(|| {
        custom.load_with_context(&ctx, &code, b"m6", &mut fuel)
    });
    assert!(loaded.is_ok());
    let custom_manifest = custom_manifest.expect("direct load_with_context records manifest");
    assert_eq!(custom_manifest.fuel, 7_500);
    assert_eq!(custom_manifest.memory_bytes, 4_096);
    assert_eq!(custom_manifest.guest, expected_hash);
    assert!(custom_manifest.proved);
    assert!(custom_manifest.labels.is_empty());
}

use super::caller::{self, ECHO, Ran, Run};
use super::{home, vault, vault_with};
use core_gate::CallAnswer;
use core_gate::core_body::part_a::setting as setting_verbs;
use core_grant::Reach;
use core_pack_api::base::register::Name;
use core_pack_api::declaration::ContentHash;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::runner::{
    FENCE_IN_PROGRAM, FenceLoadContext, GuestOrigin, GuestStep, ImportAnswer, InProgramFence,
    RunnerStart, RunnerStep,
};
use pack_sandbox_runner::fence_choice::FencesHere;
use pack_sandbox_runner::forms::{
    FenceFor, FenceHere, FencesAnswer, FencesAsked, GuestProgram, Manifest, Op, Origin,
};
use pack_sandbox_runner::interpreter::DEFAULT_MEMORY_BYTES;
use pack_sandbox_runner::interpreter_pin::probe_in_program_readiness;
use pack_sandbox_runner::labels::{FENCE_UNPROVEN, FOREIGN_CODE_REACHES_THE_ENGINE};
use pack_sandbox_runner::{
    HostFenceProbe, InProgram, body_with_probe, fences, keys, values, verbs, with_manifest, words,
};
use proofs_host::{Vault, done, refused};

fn fences(vault: &mut Vault, origin: Origin) -> FencesAnswer {
    vault.owner(verbs::FENCES, &FencesAsked { origin }, home())
}

fn runs(fence: Name, network: &'static str, payment_keys_lent: bool, labels: Vec<Name>) -> FenceFor {
    FenceFor::Runs { fence, labels, network: Name::new(network), payment_keys_lent }
}

const NO_FENCE: FenceFor = FenceFor::Refused { word: words::NO_FENCE_HERE, key: keys::FOREIGN_FENCE };
const UNPROVEN: FenceFor = FenceFor::Refused {
    word: words::UNPROVEN_FENCE_REFUSED, key: keys::UNPROVEN_FENCE,
};

fn name(text: &'static str) -> Value {
    Value::Name(Name::new(text))
}

fn set(vault: &mut Vault, key: Name, value: Value) {
    done(vault.set(None, key, value), &setting_verbs::SET);
}

#[test]
fn sentence_4_the_packs_judgement_refuses_foreign_code_with_no_strong_fence_and_admits_the_in_program_fence_only_when_the_owner_lowers_the_key() {
    let mut v = vault();
    assert_eq!(fences(&mut v, Origin::Foreign).for_origin, NO_FENCE);
    for floor in ["microvm", "microvm_else_container", "not-a-fence"] {
        set(&mut v, keys::FOREIGN_FENCE, name(floor));
        assert_eq!(fences(&mut v, Origin::Foreign).for_origin, NO_FENCE);
    }
    let labels = vec![FENCE_UNPROVEN, FOREIGN_CODE_REACHES_THE_ENGINE];
    for (floor, expected) in [("in_program", FENCE_IN_PROGRAM), ("none", fences::NONE)] {
        set(&mut v, keys::FOREIGN_FENCE, name(floor));
        let foreign = runs(expected, "relay", false, labels.clone());
        assert_eq!(fences(&mut v, Origin::Foreign).for_origin, foreign);
        let own = runs(FENCE_IN_PROGRAM, "none", false, vec![FENCE_UNPROVEN]);
        assert_eq!(fences(&mut v, Origin::Own).for_origin, own);
    }
    set(&mut v, keys::NETWORK, name("not-a-network"));
    set(&mut v, keys::UNPROVEN_FENCE_PAYMENT_KEYS, Value::Bool(true));
    assert_eq!(fences(&mut v, Origin::Foreign).for_origin, runs(fences::NONE, "none", true, labels));
    for rule in ["refuse", "not-a-rule"] {
        set(&mut v, keys::UNPROVEN_FENCE, name(rule));
        for origin in [Origin::Foreign, Origin::Own] {
            assert_eq!(fences(&mut v, origin).for_origin, UNPROVEN);
        }
    }
}

#[test]
fn the_three_risky_keys_are_changed_by_the_owner_only() {
    let mut v = vault();
    let member = v.let_in("a member", Some(home()));
    v.give(Holder::person(member.person), None, &[setting_verbs::SET], Reach::Vault);
    let normal = v.set_signed(Some(member.key), keys::UNPROVEN_FENCE, name("refuse"));
    assert!(matches!(normal, CallAnswer::Done { .. } | CallAnswer::Held { .. }), "{normal:?}");
    for (key, value) in [
        (keys::FOREIGN_FENCE, name("in_program")),
        (keys::NETWORK, name("direct")),
        (keys::UNPROVEN_FENCE_PAYMENT_KEYS, Value::Bool(true)),
    ] {
        let refusal = refused(v.set(Some(member.key), key.clone(), value.clone()));
        assert_eq!(refusal.word, core_setting::words::RISKY_NEEDS_OWNER, "{key}");
        set(&mut v, key, value);
    }
}

#[test]
fn a_guests_input_and_output_stay_in_no_stored_row_after_its_run_with_the_body_switched_off() {
    let ask = echo(b"marker-wren", Some(GuestOrigin::Own), false);
    let mut control = vault();
    let _: Ran = control.owner(caller::RUN_KEPT, &ask, home());
    assert!(!control.tables_holding(b"echo:marker-wren").is_empty());

    let mut v = vault();
    let ran: Ran = v.owner(caller::RUN, &ask, home());
    assert_eq!(ran.ended, RunnerStep::Done { output: b"echo:marker-wren".to_vec() });
    let off = core_pack::verbs::SWITCH_OFF;
    done(v.owner_answer(off.clone(), &pack_sandbox_runner::PACK, core_vault::log::log_place()), &off);
    v.reopen();
    assert!(v.tables_holding(b"marker-wren").is_empty());
    assert!(v.large_bytes_holding(b"marker-wren").is_empty());
}

#[test]
fn p29_workspace_policy_seed_authorized_override_and_unauthorized() {
    use pack_sandbox_runner::proposal_receiver::{
        LayMode, PlacementFailure, WorkspacePlacement, WorkspacePolicy,
    };
    core_pack::validate(&pack_sandbox_runner::declaration()).unwrap();
    let mut vault = vault();
    let policy = |v: &mut Vault| {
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
        let attempt = vault.set(Some(member.key), key, Value::Bool(true));
        assert_eq!(
            refused(attempt).word,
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
        set(&mut vault, key, value);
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

fn echo(input: &[u8], origin: Option<GuestOrigin>, proved: bool) -> Run {
    let program = GuestProgram::new(vec![ECHO], vec![Op::Input, Op::Import(ECHO), Op::Done]);
    Run { program: program.encode(), input: input.to_vec(), origin, proved }
}

#[test]
fn admission_binds_the_interpreter_code_input_and_imports() {
    let ask = echo(&[1], Some(GuestOrigin::Own), true);
    let code = &ask.program;
    let plain = GuestProgram::new(vec![], vec![Op::Input, Op::Done]).encode();
    let start = RunnerStart::new(ContentHash::of(code), vec![1], FENCE_IN_PROGRAM, vec![]);
    let labelled = name(values::RUN_LABELLED);
    let ctx = FenceLoadContext::new(GuestOrigin::Own, &start).with_unproven_fence(Some(&labelled));
    let mut fuel = 100;
    for (bytes, input, expected) in [
        (&plain, &[1], words::FENCE_NOT_ADMITTED_HERE),
        (code, &[2], words::FENCE_NOT_ADMITTED_HERE),
        (code, &[1], words::IMPORT_NOT_ALLOWED),
    ] {
        let (loaded, manifest) = with_manifest(|| {
            InProgram::default().load_with_context(&ctx, bytes, input, &mut fuel)
        });
        assert_eq!((loaded.err(), fuel, manifest), (Some(expected), 100, None));
    }

    // This program fits a four-byte interpreter but the readiness probe does not.
    let small = InProgram::with_memory_bytes(4);
    let start = RunnerStart::new(ContentHash::of(&plain), vec![1], FENCE_IN_PROGRAM, vec![]);
    let refuse = name(values::REFUSE);
    let ctx = FenceLoadContext::new(GuestOrigin::Own, &start)
        .with_unproven_fence(Some(&refuse)).with_in_program_proved(true);
    let (loaded, manifest) = with_manifest(|| small.load_with_context(&ctx, &plain, &[1], &mut fuel));
    assert_eq!((loaded.err(), fuel, manifest), (Some(words::UNPROVEN_FENCE_REFUSED), 100, None));
}

#[test]
fn in_program_fence_admits_own_code_enforces_fuel_and_refuses_foreign_under_default_floor() {
    use GuestOrigin::{Foreign, Own};
    let ops = vec![Op::Input, Op::Import(ECHO), Op::Bytes(vec![b'!']), Op::Concat, Op::Done];
    let code = GuestProgram::new(vec![ECHO], ops).encode();
    let start = RunnerStart::new(ContentHash::of(&code), b"ping".to_vec(), FENCE_IN_PROGRAM, vec![ECHO]);
    let engine = InProgram::default();
    let mut fuel = 1_000;
    assert_eq!(engine.load(&code, &start.input, &mut fuel).err(), Some(words::FENCE_NOT_ADMITTED_HERE));
    assert_eq!(fuel, 1_000);
    let labelled = name(values::RUN_LABELLED);
    let default_floor = name(values::MICROVM_ELSE_CONTAINER);
    let ctx = FenceLoadContext::new(Own, &start)
        .with_foreign_fence(Some(&default_floor)).with_unproven_fence(Some(&labelled));
    let load = |fuel: &mut u64| engine.load_with_context(&ctx, &code, &start.input, fuel);
    let mut guest = load(&mut fuel).unwrap();
    assert!(fuel < 1_000);
    assert_eq!(guest.step(None, &mut fuel), GuestStep::Import { import: ECHO, args: b"ping".to_vec() });
    let reply = ImportAnswer::Answered { output: b"echo:ping".to_vec() };
    assert_eq!(guest.step(Some(reply), &mut fuel), GuestStep::Done { output: b"echo:ping!".to_vec() });
    let mut tiny = 1;
    assert_eq!((load(&mut tiny).err(), tiny), (Some(words::FUEL_SPENT_AT_LOAD), 0));
    let mut guest = load(&mut 1_000).unwrap();
    let mut tiny = 1;
    assert_eq!((guest.step(None, &mut tiny), tiny), (GuestStep::OutOfFuel, 0));
    assert_eq!(guest.step(None, &mut fuel), GuestStep::Trapped { word: words::GUEST_ENDED });

    for (origin, floor, rule, proved, expected) in [
        (Foreign, "microvm", "run_labelled", true, words::FENCE_NOT_ADMITTED_HERE),
        (Foreign, "microvm_else_container", "run_labelled", true, words::FENCE_NOT_ADMITTED_HERE),
        (Own, "microvm_else_container", "refuse", false, words::UNPROVEN_FENCE_REFUSED),
    ] {
        let (floor, rule) = (name(floor), name(rule));
        let ctx = FenceLoadContext::new(origin, &start).with_foreign_fence(Some(&floor))
            .with_unproven_fence(Some(&rule)).with_in_program_proved(proved);
        let mut fuel = 1_000;
        let (loaded, manifest) = with_manifest(|| engine.load_with_context(&ctx, &code, &start.input, &mut fuel));
        assert_eq!((loaded.err(), fuel, manifest), (Some(expected), 1_000, None));
    }

    let mut v = vault();
    let run = |v: &mut Vault, input: &[u8], origin, proved| {
        let ask = Run { program: code.clone(), input: input.to_vec(), origin, proved };
        v.owner::<_, Ran>(caller::RUN, &ask, home())
    };
    let own = run(&mut v, b"vault", Some(Own), false);
    assert_eq!(own.ended, RunnerStep::Done { output: b"echo:vault!".to_vec() });
    assert_eq!(own.asked, [(ECHO, b"vault".to_vec(), 1)]);
    for origin in [Some(Foreign), None] {
        let denied = run(&mut v, b"vault", origin, true);
        assert_eq!(denied.ended, RunnerStep::Trapped { word: words::FENCE_NOT_ADMITTED_HERE });
        assert!(denied.asked.is_empty() && denied.manifest.is_none());
    }
    set(&mut v, keys::FOREIGN_FENCE, name(values::IN_PROGRAM));
    let foreign = run(&mut v, b"ext", Some(Foreign), true);
    assert_eq!(foreign.ended, RunnerStep::Done { output: b"echo:ext!".to_vec() });
    assert_eq!(foreign.asked, [(ECHO, b"ext".to_vec(), 1)]);
}

#[test]
fn sandbox_fences_reflects_probed_capabilities_and_omits_unproven_label_when_proved() {
    let unproved = fences(&mut vault(), Origin::Own);
    assert_eq!(unproved.here, [FenceHere { fence: FENCE_IN_PROGRAM, proved: false }]);
    assert_eq!(unproved.for_origin, runs(FENCE_IN_PROGRAM, "none", false, vec![FENCE_UNPROVEN]));
    assert!(probe_in_program_readiness(&InProgram::with_memory_bytes(4)).is_err());
    let proof = probe_in_program_readiness(&InProgram::default()).unwrap();
    let probed = |here| vault_with(body_with_probe(HostFenceProbe::new(here, Some(proof))));
    let mut v = probed(FencesHere::default());
    let local = runs(FENCE_IN_PROGRAM, "none", true, vec![]);
    let here = FenceHere { fence: FENCE_IN_PROGRAM, proved: true };
    let own = fences(&mut v, Origin::Own);
    assert_eq!(own.here, [here.clone()]);
    assert_eq!(own.for_origin, local);
    set(&mut v, keys::UNPROVEN_FENCE, name(values::REFUSE));
    assert_eq!(fences(&mut v, Origin::Own).for_origin, local);
    assert_eq!(fences(&mut v, Origin::Foreign).for_origin, NO_FENCE);
    set(&mut v, keys::FOREIGN_FENCE, name(values::IN_PROGRAM));
    let admitted = runs(FENCE_IN_PROGRAM, "relay", true, vec![FOREIGN_CODE_REACHES_THE_ENGINE]);
    assert_eq!(fences(&mut v, Origin::Foreign).for_origin, admitted);

    // A binary on disk does not prove a strong fence is ready.
    for (kvm_device, microvm_installed, container, expected) in [
        (true, true, true, vec![fences::MICROVM, fences::CONTAINER]),
        (true, true, false, vec![fences::MICROVM]),
        (false, false, true, vec![fences::CONTAINER]),
        (false, true, true, vec![fences::CONTAINER]),
        (true, false, true, vec![fences::CONTAINER]),
    ] {
        let mut host = probed(FencesHere { kvm_device, microvm_installed, container });
        let foreign = fences(&mut host, Origin::Foreign);
        let preferred = runs(expected[0].clone(), "relay", false, vec![FENCE_UNPROVEN]);
        assert_eq!(foreign.for_origin, preferred);
        let mut listed: Vec<_> = expected.into_iter().map(|fence| FenceHere { fence, proved: false }).collect();
        listed.push(here.clone());
        assert_eq!(foreign.here, listed);
        set(&mut host, keys::UNPROVEN_FENCE, name(values::REFUSE));
        assert_eq!(fences(&mut host, Origin::Foreign).for_origin, UNPROVEN);
        assert_eq!(fences(&mut host, Origin::Own).for_origin, local);
    }
}

#[test]
fn sandbox_guest_start_records_manifest_with_fence_budget_hash_and_labels() {
    use GuestOrigin::{Foreign, Own};
    let mut v = vault();
    let denied: Ran = v.owner(caller::RUN, &echo(b"m3", Some(Foreign), true), home());
    assert_eq!(denied.ended, RunnerStep::Trapped { word: words::FENCE_NOT_ADMITTED_HERE });
    assert_eq!(denied.manifest, None);
    let mut open = vault();
    set(&mut open, keys::FOREIGN_FENCE, name(values::IN_PROGRAM));
    set(&mut open, keys::NETWORK, name(values::DIRECT));
    for (input, origin, proved, network, labels) in [
        (b"m1", Own, false, "none", vec![FENCE_UNPROVEN]),
        (b"m2", Own, true, "none", vec![]),
        (b"m4", Foreign, false, "direct", vec![FENCE_UNPROVEN, FOREIGN_CODE_REACHES_THE_ENGINE]),
        (b"m5", Foreign, true, "direct", vec![FOREIGN_CODE_REACHES_THE_ENGINE]),
    ] {
        let host = if origin == Own { &mut v } else { &mut open };
        let ask = echo(input, Some(origin), proved);
        let ran: Ran = host.owner(caller::RUN, &ask, home());
        let output = [b"echo:".as_slice(), input].concat();
        assert_eq!(ran.ended, RunnerStep::Done { output });
        assert_eq!(ran.asked, [(ECHO, input.to_vec(), 1)]);
        let m = ran.manifest.unwrap();
        assert_eq!(m, Manifest {
            fence: FENCE_IN_PROGRAM, proved, guest: ContentHash::of(&ask.program), fuel: 100_000,
            memory_bytes: DEFAULT_MEMORY_BYTES, network: Name::new(network), labels,
        });
        assert_eq!(Manifest::read(&m.encode()), Some(m));
    }

    let code = echo(b"m6", Some(Own), true).program;
    let hash = ContentHash::of(&code);
    let start = RunnerStart::new(hash, b"m6".to_vec(), FENCE_IN_PROGRAM, vec![ECHO]);
    let ctx = FenceLoadContext::new(Own, &start).with_in_program_proved(true);
    let custom = InProgram::with_memory_bytes(4096);
    let (loaded, manifest) = with_manifest(|| custom.load_with_context(&ctx, &code, b"m6", &mut 7_500));
    assert!(loaded.is_ok());
    assert_eq!(manifest, Some(Manifest {
        fence: FENCE_IN_PROGRAM, proved: true, guest: hash, fuel: 7_500,
        memory_bytes: 4096, network: Name::new("none"), labels: vec![],
    }));
}

//! The pure parts, with properties: the declaration and the in-program interpreter (each refusal branch, the fuel
//! and the memory budget of a step).

use crate::forms::{self, GuestProgram, MAX_FRAME_BYTES, Op};
use crate::interpreter::InProgram;
use crate::{PACK, declaration, keys, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::SetBy;
use core_pack_api::runner::{GuestStep, ImportAnswer, InProgramFence, InProgramGuest};
use proptest::prelude::*;

const ECHO: Name = Name::new("test.import.echo");
const OTHER: Name = Name::new("test.import.other");
const PLENTY: u64 = u64::MAX;

#[test]
fn the_declaration_is_true_its_words_are_the_packs_and_exactly_the_three_keys_of_ruling_a_are_risky() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin(), "the pin is stable");
    assert!(d.words.error_words.iter().all(|word| word.is_under(&PACK)));
    assert!(d.kinds.is_empty(), "no kind: nothing can write a manifest yet (SBX-N1)");
    let risky: Vec<&Name> = d.keys.iter().filter(|key| key.set_by == SetBy::Risky).map(|key| &key.name).collect();
    assert_eq!(
        risky,
        [
            &keys::FOREIGN_FENCE,
            &keys::NETWORK,
            &keys::UNPROVEN_FENCE_PAYMENT_KEYS,
            &keys::WORKSPACE_ALLOW_DEGRADED_PLACEMENT,
            &keys::WORKSPACE_EVICT_ON_FAILED_RESCUE,
        ]
    );
    assert_eq!(d.keys.iter().map(|key| key.name.clone()).collect::<Vec<_>>(), keys::ALL.to_vec());
}

#[test]
fn sandbox_runner_form_walker_covers_every_declared_verb() {
    use core_pack_api::forms::{FormNames, Walked};

    let mut probe = FormNames::default();
    crate::forms(&mut probe);
    probe.against(&declaration()).unwrap();
    for (name, kind) in probe.0 {
        assert!(matches!(kind, Walked::Form(_)), "{name} needs a typed form");
    }
}

#[test]
fn disclaim_responsibility_setting_is_declared_off_by_default_at_vault_and_machine() {
    use core_pack_api::decls::setting::{CompareRule, PlaceKind, Value};
    let d = declaration();
    let key = d
        .keys
        .iter()
        .find(|k| k.name == keys::UNPROVEN_FENCE_DISCLAIM_RESPONSIBILITY)
        .expect("sandbox.unproven_fence.disclaim_responsibility must be declared");
    assert_eq!(key.name.as_str(), "sandbox.unproven_fence.disclaim_responsibility");
    assert_eq!(key.default, Value::Bool(false));
    assert_eq!(key.strictest, Value::Bool(true));
    assert_eq!(key.rule, CompareRule::TrueIsStricter);
    assert_eq!(key.set_by, SetBy::Normal);
    assert_eq!(key.places, vec![PlaceKind::Vault, PlaceKind::Machine]);
}

/// The fence's decision on this core: whatever the origin and the floor, `choose_fence` gives the in-program fence,
/// no fence (only foreign code under the Owner's `none`) or refuses; a strong fence is never chosen.
#[test]
fn on_this_core_a_guest_gets_the_in_program_fence_or_none_at_all() {
    use crate::fence_choice::{CodeOrigin, Fence, ForeignFenceFloor, choose_fence};
    for origin in [CodeOrigin::Own, CodeOrigin::Foreign] {
        for floor in ["microvm", "microvm_else_container", "in_program", "none", "not-a-fence"] {
            let chosen = choose_fence(origin, ForeignFenceFloor::from_name(floor), crate::body::FENCES_OF_THIS_CORE);
            let none = origin == CodeOrigin::Foreign && floor == "none";
            assert!(if none { chosen == Ok(Fence::None) } else { matches!(chosen, Ok(Fence::InProgram) | Err(_)) }, "{origin:?} {floor}: {chosen:?}");
        }
    }
}

/// The fail-closed load (READING HIGH `interpreter.rs:57`, SECOND-READING MED `body.rs:97`): the fence a host is
/// handed refuses EVERY guest, a program of its format or not, with the word naming the need, and spends no fuel,
/// until the core hands it the START's origin and the Owner's keys (SBX-N2, SBX-N3).
#[test]
fn the_in_program_fence_refuses_every_guest_until_the_core_hands_it_the_origin_and_the_keys() {
    let program = GuestProgram::new(vec![ECHO], vec![Op::Input, Op::Import(ECHO), Op::Done]);
    for code in [program.encode(), Vec::new(), vec![0xff; 8]] {
        for interpreter in [InProgram::default(), InProgram { memory_bytes: u64::MAX }] {
            let mut fuel = 1_000;
            assert_eq!(interpreter.load(&code, b"in", &mut fuel).err(), Some(words::FENCE_NOT_ADMITTED_HERE));
            assert_eq!(fuel, 1_000, "nothing of the guest was read or run");
        }
    }
}

fn load(program: &GuestProgram, input: &[u8]) -> Result<Box<dyn InProgramGuest>, Name> {
    InProgram::default().load_guest(&program.encode(), input, &mut PLENTY.clone())
}

fn trapped(word: Name) -> GuestStep {
    GuestStep::Trapped { word }
}

/// Every refusal of the load, each named: another format version, a byte after the form, an import table that
/// names one twice, an op asking an import the table does not name, a program past its bound.
#[test]
fn the_load_refuses_what_is_no_program_of_this_format_and_an_import_it_does_not_link() {
    let mut other_version = GuestProgram::new(vec![], vec![Op::Input, Op::Done]);
    other_version.format = 2;
    assert_eq!(load(&other_version, b"").err(), Some(words::GUEST_UNKNOWN));
    let mut trailing = GuestProgram::new(vec![], vec![Op::Input, Op::Done]).encode();
    trailing.push(0);
    assert_eq!(InProgram::default().load_guest(&trailing, b"", &mut PLENTY.clone()).err(), Some(words::GUEST_UNKNOWN));
    assert_eq!(load(&GuestProgram::new(vec![ECHO, ECHO], vec![Op::Done]), b"").err(), Some(words::GUEST_UNKNOWN));
    assert_eq!(load(&GuestProgram::new(vec![ECHO], vec![Op::Input, Op::Import(OTHER), Op::Done]), b"").err(), Some(words::IMPORT_NOT_ALLOWED));
    let past = vec![0u8; forms::MAX_PROGRAM_BYTES + 1];
    assert_eq!(InProgram::default().load_guest(&past, b"", &mut PLENTY.clone()).err(), Some(words::GUEST_UNKNOWN));
    let past_items = GuestProgram::new(vec![], vec![Op::Input; forms::MAX_PROGRAM_ITEMS + 1]);
    assert_eq!(load(&past_items, b"").err(), Some(words::GUEST_UNKNOWN), "a program past the ceiling of its ops");
    let at_items = GuestProgram::new(vec![], vec![Op::Input; forms::MAX_PROGRAM_ITEMS]);
    assert_eq!(GuestProgram::read(&at_items.encode()).map(|program| program.ops.len()), Ok(forms::MAX_PROGRAM_ITEMS), "at the ceiling it reads");
    let mut little = 1;
    assert_eq!(load(&GuestProgram::new(vec![], vec![Op::Input, Op::Done]), b"").map(|_| ()).err(), None);
    assert_eq!(InProgram::default().load_guest(&GuestProgram::new(vec![], vec![Op::Input, Op::Done]).encode(), b"", &mut little).err(), Some(words::FUEL_SPENT_AT_LOAD));
}

/// Every trap of a step, each named.
#[test]
fn each_trap_of_a_step_ends_the_guest_with_its_word() {
    let echo_once = || GuestProgram::new(vec![ECHO], vec![Op::Input, Op::Import(ECHO), Op::Done]);
    let fuel = &mut PLENTY.clone();
    // An answer it did not ask for, and none when it waits on one.
    assert_eq!(load(&echo_once(), b"").unwrap().step(Some(ImportAnswer::Answered { output: vec![] }), fuel), trapped(words::ANSWER_NOT_ASKED));
    let mut waiting = load(&echo_once(), b"").unwrap();
    waiting.step(None, fuel);
    assert_eq!(waiting.step(None, fuel), trapped(words::ANSWER_NOT_ASKED));
    // A refused import and one done whose answer is not at hand: the caller's word, never an empty output.
    for answer in [ImportAnswer::Refused { word: OTHER }, ImportAnswer::DoneNotAtHand { word: OTHER }] {
        let mut guest = load(&echo_once(), b"").unwrap();
        guest.step(None, fuel);
        assert_eq!(guest.step(Some(answer), fuel), trapped(OTHER));
    }
    assert_eq!(load(&GuestProgram::new(vec![], vec![Op::Concat]), b"").unwrap().step(None, fuel), trapped(words::STACK_EMPTY));
    assert_eq!(load(&GuestProgram::new(vec![], vec![Op::Input]), b"").unwrap().step(None, fuel), trapped(words::ENDED_WITHOUT_OUTPUT));
    let tight = InProgram { memory_bytes: 4 };
    let mut over = tight.load_guest(&GuestProgram::new(vec![], vec![Op::Input, Op::Input, Op::Concat, Op::Done]).encode(), b"abc", fuel).unwrap();
    assert_eq!(over.step(None, fuel), trapped(words::MEMORY_BUDGET_SPENT));
    assert_eq!(tight.load_guest(&GuestProgram::new(vec![], vec![Op::Done]).encode(), b"abcde", fuel).err(), Some(words::MEMORY_BUDGET_SPENT));
    let roomy = InProgram { memory_bytes: 4 * MAX_FRAME_BYTES as u64 };
    let big = vec![1u8; MAX_FRAME_BYTES + 1];
    let mut out = roomy.load_guest(&GuestProgram::new(vec![], vec![Op::Input, Op::Done]).encode(), &big, fuel).unwrap();
    assert_eq!(out.step(None, fuel), trapped(words::FRAME_TOO_LARGE));
    let mut args = roomy.load_guest(&GuestProgram::new(vec![ECHO], vec![Op::Input, Op::Import(ECHO)]).encode(), &big, fuel).unwrap();
    assert_eq!(args.step(None, fuel), trapped(words::FRAME_TOO_LARGE));
}

/// A step out of fuel stops between two ops, never inside an import: an import asked before it stays asked once.
#[test]
fn a_step_out_of_fuel_stops_between_two_ops_and_the_import_before_it_stays_answered() {
    let program = GuestProgram::new(vec![ECHO], vec![Op::Input, Op::Import(ECHO), Op::Input, Op::Concat, Op::Done]);
    let mut guest = load(&program, b"x").unwrap();
    assert_eq!(guest.step(None, &mut PLENTY.clone()), GuestStep::Import { import: ECHO, args: b"x".to_vec() });
    let mut fuel = 2;
    assert_eq!(guest.step(Some(ImportAnswer::Answered { output: b"y".to_vec() }), &mut fuel), GuestStep::OutOfFuel);
    assert_eq!(guest.step(None, &mut PLENTY.clone()), trapped(words::GUEST_ENDED), "a guest out of fuel is gone");
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        Just(Op::Input),
        prop::collection::vec(any::<u8>(), 0..64).prop_map(Op::Bytes),
        Just(Op::Concat),
        Just(Op::Import(ECHO)),
        Just(Op::Done),
    ]
}

proptest! {
    /// Any program and any fuel: no panic, never more fuel spent than given, never more bytes held than the budget
    /// (an op that would pass it traps), and each step ends in one of the four answers; a guest that ran out of fuel
    /// or ended steps no further.
    #[test]
    fn any_program_keeps_within_its_fuel_and_memory(ops in prop::collection::vec(op_strategy(), 0..40), input in prop::collection::vec(any::<u8>(), 0..200), fuel in 0u64..200, budget in 0u64..400) {
        let program = GuestProgram::new(vec![ECHO], ops);
        let interpreter = InProgram { memory_bytes: budget };
        let mut left = fuel;
        let Ok(mut guest) = interpreter.load_guest(&program.encode(), &input, &mut left) else { return Ok(()) };
        prop_assert!(left <= fuel);
        let mut answer = None;
        for _ in 0..50 {
            let before = left;
            match guest.step(answer.take(), &mut left) {
                GuestStep::Import { args, .. } => {
                    prop_assert!(args.len() as u64 <= budget);
                    answer = Some(ImportAnswer::Answered { output: args });
                }
                GuestStep::Done { output } => {
                    prop_assert!(output.len() as u64 <= budget);
                    prop_assert_eq!(guest.step(None, &mut left), trapped(words::GUEST_ENDED));
                    break;
                }
                GuestStep::OutOfFuel | GuestStep::Trapped { .. } => {
                    prop_assert_eq!(guest.step(None, &mut PLENTY.clone()), trapped(words::GUEST_ENDED));
                    break;
                }
            }
            prop_assert!(left <= before);
        }
    }

    /// The same program, input and answers give the same steps (a replay of the Gate's runner sees the same imports).
    #[test]
    fn a_guest_replayed_asks_the_same_imports(ops in prop::collection::vec(op_strategy(), 0..30), input in prop::collection::vec(any::<u8>(), 0..50)) {
        let program = GuestProgram::new(vec![ECHO], ops);
        let trace = |program: &GuestProgram| {
            let Ok(mut guest) = load(program, &input) else { return Vec::new() };
            let mut steps = Vec::new();
            let mut answer = None;
            for _ in 0..40 {
                let step = guest.step(answer.take(), &mut 10_000);
                if let GuestStep::Import { args, .. } = &step {
                    answer = Some(ImportAnswer::Answered { output: [b"a".as_slice(), args].concat() });
                }
                let ended = !matches!(step, GuestStep::Import { .. });
                steps.push(step);
                if ended { break; }
            }
            steps
        };
        prop_assert_eq!(trace(&program), trace(&program));
    }

    /// For every combination of origin, `sandbox.foreign.fence`, `sandbox.unproven_fence`,
    /// `sandbox.network`, and readiness proof flag:
    /// - bare `load()` always fails closed with 0 fuel spent;
    /// - `Foreign` is admitted iff `sandbox.foreign.fence == "in_program"`;
    /// - unproved runs are admitted iff `sandbox.unproven_fence == "run_labelled"`;
    /// - refused loads spend 0 fuel and record no manifest;
    /// - admitted loads record a manifest with hash, budgets, network, and taint labels.
    #[test]
    fn load_with_context_policy_fails_closed_and_matches_recorded_manifest(
        is_foreign in any::<bool>(),
        foreign_setting in prop_oneof![
            Just(None),
            Just(Some("microvm")),
            Just(Some("microvm_else_container")),
            Just(Some("in_program")),
            Just(Some("none")),
            Just(Some("bogus")),
        ],
        unproven_setting in prop_oneof![
            Just(None),
            Just(Some("refuse")),
            Just(Some("run_labelled")),
            Just(Some("bogus")),
        ],
        network_setting in prop_oneof![
            Just(None),
            Just(Some("none")),
            Just(Some("relay")),
            Just(Some("direct")),
            Just(Some("bogus")),
        ],
        proved in any::<bool>(),
    ) {
        use core_pack_api::declaration::ContentHash;
        use core_pack_api::decls::setting::Value;
        use core_pack_api::runner::{FENCE_IN_PROGRAM, FenceLoadContext, GuestOrigin, RunnerStart};

        let program = GuestProgram::new(vec![], vec![Op::Input, Op::Done]);
        let code = program.encode();
        let start = RunnerStart::new(
            ContentHash::of(&code),
            b"x".to_vec(),
            FENCE_IN_PROGRAM,
            vec![],
        );
        let origin = if is_foreign { GuestOrigin::Foreign } else { GuestOrigin::Own };
        let f_val = foreign_setting.map(|s| Value::Name(Name::parse(s).unwrap()));
        let u_val = unproven_setting.map(|s| Value::Name(Name::parse(s).unwrap()));
        let n_val = network_setting.map(|s| Value::Name(Name::parse(s).unwrap()));

        let ctx = FenceLoadContext::new(origin, &start)
            .with_foreign_fence(f_val.as_ref())
            .with_unproven_fence(u_val.as_ref())
            .with_network(n_val.as_ref())
            .with_in_program_proved(proved);

        let interpreter = InProgram::default();
        let mut bare_fuel = 1_000;
        prop_assert_eq!(
            interpreter.load(&code, b"x", &mut bare_fuel).err(),
            Some(words::FENCE_NOT_ADMITTED_HERE)
        );
        prop_assert_eq!(bare_fuel, 1_000);

        let floor_admits = !is_foreign || foreign_setting == Some("in_program");
        let unproven_admits = proved || unproven_setting == Some("run_labelled");
        let mut fuel = 1_000;
        let (loaded, manifest) = crate::with_manifest(|| {
            interpreter.load_with_context(&ctx, &code, b"x", &mut fuel)
        });
        if !floor_admits {
            prop_assert_eq!(loaded.err(), Some(words::FENCE_NOT_ADMITTED_HERE));
            prop_assert_eq!(fuel, 1_000);
            prop_assert_eq!(manifest, None);
        } else if !unproven_admits {
            prop_assert_eq!(loaded.err(), Some(words::UNPROVEN_FENCE_REFUSED));
            prop_assert_eq!(fuel, 1_000);
            prop_assert_eq!(manifest, None);
        } else {
            prop_assert!(loaded.is_ok());
            prop_assert!(fuel < 1_000);
            let m = manifest.expect("admitted start records manifest");
            prop_assert_eq!(m.fence, FENCE_IN_PROGRAM);
            prop_assert_eq!(m.proved, proved);
            prop_assert_eq!(m.guest, ContentHash::of(&code));
            prop_assert_eq!(m.fuel, 1_000);
            prop_assert_eq!(m.memory_bytes, interpreter.memory_bytes());
            prop_assert_eq!(m.labels.contains(&crate::labels::FENCE_UNPROVEN), !proved);
            prop_assert_eq!(
                m.labels.contains(&crate::labels::FOREIGN_CODE_REACHES_THE_ENGINE),
                is_foreign
            );
            let expected_net = if !is_foreign {
                "none"
            } else {
                match network_setting {
                    Some("relay") => "relay",
                    Some("direct") => "direct",
                    _ => "none",
                }
            };
            prop_assert_eq!(m.network.as_str(), expected_net);
        }
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.3.0 9712b027b7aba27f08638d8f4a58424d0e586dff64206235d1c568be7e946677");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

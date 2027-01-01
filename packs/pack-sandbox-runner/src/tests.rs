use crate::forms::{self, GuestProgram, MAX_FRAME_BYTES, Manifest, Op};
use crate::{InProgram, PACK, declaration, keys, labels, with_manifest, words};
use core_pack_api::base::register::Name;
use core_pack_api::declaration::ContentHash;
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Value};
use core_pack_api::runner::{
    FENCE_IN_PROGRAM, FenceLoadContext, GuestOrigin, GuestStep, ImportAnswer,
    InProgramFence, InProgramGuest, RunnerStart,
};
use proptest::prelude::*;

const ECHO: Name = Name::new("test.import.echo");
const OTHER: Name = Name::new("test.import.other");

#[test]
fn typed_forms_and_key_authority_match_the_declaration() {
    use core_pack_api::forms::{FormNames, Walked};
    let d = declaration();
    let mut probe = FormNames::default();
    crate::forms(&mut probe);
    probe.against(&d).unwrap();
    assert!(probe.0.iter().all(|(_, kind)| matches!(kind, Walked::Form(_))));
    assert!(d.words.error_words.iter().all(|word| word.is_under(&PACK)));
    assert!(d.kinds.is_empty());
    assert!(d.keys.iter().map(|k| &k.name).eq(keys::ALL.iter()));
    let risky = d.keys.iter().filter(|k| k.set_by == SetBy::Risky).map(|k| &k.name);
    assert!(risky.eq([
        &keys::FOREIGN_FENCE, &keys::NETWORK, &keys::UNPROVEN_FENCE_PAYMENT_KEYS,
        &keys::WORKSPACE_ALLOW_DEGRADED_PLACEMENT, &keys::WORKSPACE_EVICT_ON_FAILED_RESCUE,
    ]));
    let key = d.keys.iter().find(|k| k.name == keys::UNPROVEN_FENCE_DISCLAIM_RESPONSIBILITY).unwrap();
    assert_eq!(key.name.as_str(), "sandbox.unproven_fence.disclaim_responsibility");
    assert_eq!(key.default, Value::Bool(false));
    assert_eq!(key.strictest, Value::Bool(true));
    assert_eq!(key.rule, CompareRule::TrueIsStricter);
    assert_eq!(key.set_by, SetBy::Normal);
    assert_eq!(key.places, [PlaceKind::Vault, PlaceKind::Machine]);
}

#[test]
fn on_this_core_a_guest_gets_the_in_program_fence_or_none_at_all() {
    use crate::fence_choice::{CodeOrigin, Fence, ForeignFenceFloor, choose_fence};
    let here = crate::body().probe().fences_here();
    for origin in [CodeOrigin::Own, CodeOrigin::Foreign] {
        for floor in ["microvm", "microvm_else_container", "in_program", "none", "not-a-fence"] {
            let chosen = choose_fence(origin, ForeignFenceFloor::from_name(floor), here);
            let expected = match (origin, floor) {
                (CodeOrigin::Own, _) | (_, "in_program") => Ok(Fence::InProgram),
                (_, "none") => Ok(Fence::None),
                _ => Err("sandbox.no_fence_here"),
            };
            assert_eq!(chosen, expected, "{origin:?}, {floor}");
        }
    }
}

fn echo(ops: Vec<Op>) -> Vec<u8> {
    GuestProgram::new(vec![ECHO], ops).encode()
}

fn load(engine: InProgram, code: &[u8], input: &[u8], fuel: &mut u64) -> Result<Box<dyn InProgramGuest>, Name> {
    let start = RunnerStart::new(ContentHash::of(code), input.to_vec(), FENCE_IN_PROGRAM, vec![ECHO]);
    let labelled = Value::Name(Name::new("run_labelled"));
    let ctx = FenceLoadContext::new(GuestOrigin::Own, &start).with_unproven_fence(Some(&labelled));
    let (loaded, manifest) = with_manifest(|| engine.load_with_context(&ctx, code, input, fuel));
    assert_eq!(manifest.is_some(), loaded.is_ok());
    loaded
}

fn trapped(word: Name) -> GuestStep {
    GuestStep::Trapped { word }
}

#[test]
fn the_in_program_fence_refuses_every_guest_until_the_core_hands_it_the_origin_and_the_keys() {
    let valid = echo(vec![Op::Input, Op::Import(ECHO), Op::Done]);
    for code in [valid, vec![], vec![0xff; 8]] {
        for engine in [InProgram::default(), InProgram::with_memory_bytes(u64::MAX)] {
            let mut fuel = 1_000;
            let (loaded, manifest) = with_manifest(|| engine.load(&code, b"in", &mut fuel));
            assert_eq!((loaded.err(), fuel, manifest), (Some(words::FENCE_NOT_ADMITTED_HERE), 1_000, None));
        }
    }
}

#[test]
fn the_load_refuses_what_is_no_program_of_this_format_and_an_import_it_does_not_link() {
    let engine = InProgram::default();
    let mut program = GuestProgram::new(vec![], vec![Op::Input, Op::Done]);
    let valid = program.encode();
    assert!(load(engine, &valid, b"", &mut 10_000).is_ok());
    assert_eq!(load(engine, &valid, b"", &mut 1).err(), Some(words::FUEL_SPENT_AT_LOAD));
    program.format = 2;
    let mut trailing = valid;
    trailing.push(0);
    for malformed in [
        program.encode(), trailing, GuestProgram::new(vec![ECHO, ECHO], vec![Op::Done]).encode(),
        vec![0; forms::MAX_PROGRAM_BYTES + 1],
    ] {
        assert_eq!(load(engine, &malformed, b"", &mut 10_000).err(), Some(words::GUEST_UNKNOWN));
    }
    let stray = echo(vec![Op::Input, Op::Import(OTHER), Op::Done]);
    assert_eq!(load(engine, &stray, b"", &mut 10_000).err(), Some(words::IMPORT_NOT_ALLOWED));
    let mut ops = vec![Op::Input; forms::MAX_PROGRAM_ITEMS];
    let at = GuestProgram::new(vec![], ops.clone()).encode();
    assert_eq!(GuestProgram::read(&at).unwrap().ops.len(), forms::MAX_PROGRAM_ITEMS);
    ops.push(Op::Input);
    let over = GuestProgram::new(vec![], ops).encode();
    assert_eq!(load(engine, &over, b"", &mut 10_000).err(), Some(words::GUEST_UNKNOWN));
}

#[test]
fn each_trap_of_a_step_ends_the_guest_with_its_word() {
    let engine = InProgram::default();
    let once = echo(vec![Op::Input, Op::Import(ECHO), Op::Done]);
    let mut fuel = 10_000;
    for (waiting, answer, word) in [
        (false, Some(ImportAnswer::Answered { output: vec![] }), words::ANSWER_NOT_ASKED),
        (true, None, words::ANSWER_NOT_ASKED),
        (true, Some(ImportAnswer::Refused { word: OTHER }), OTHER),
        (true, Some(ImportAnswer::DoneNotAtHand { word: OTHER }), OTHER),
    ] {
        let mut guest = load(engine, &once, b"", &mut fuel).unwrap();
        if waiting {
            assert_eq!(guest.step(None, &mut fuel), GuestStep::Import { import: ECHO, args: vec![] });
        }
        assert_eq!(guest.step(answer, &mut fuel), trapped(word));
        assert_eq!(guest.step(None, &mut fuel), trapped(words::GUEST_ENDED));
    }
    let large = vec![1; MAX_FRAME_BYTES + 1];
    let tight = InProgram::with_memory_bytes(4);
    let roomy = InProgram::with_memory_bytes(4 * MAX_FRAME_BYTES as u64);
    for (engine, input, ops, expected) in [
        (engine, b"".as_slice(), vec![Op::Concat], words::STACK_EMPTY),
        (engine, b"", vec![Op::Input], words::ENDED_WITHOUT_OUTPUT),
        (tight, b"abc", vec![Op::Input, Op::Input, Op::Concat, Op::Done], words::MEMORY_BUDGET_SPENT),
        (roomy, &large, vec![Op::Input, Op::Done], words::FRAME_TOO_LARGE),
        (roomy, &large, vec![Op::Input, Op::Import(ECHO)], words::FRAME_TOO_LARGE),
    ] {
        let mut fuel = u64::MAX;
        let mut guest = load(engine, &echo(ops), input, &mut fuel).unwrap();
        assert_eq!(guest.step(None, &mut fuel), trapped(expected));
        assert_eq!(guest.step(None, &mut fuel), trapped(words::GUEST_ENDED));
    }
    let over = load(tight, &echo(vec![Op::Done]), b"abcde", &mut fuel);
    assert_eq!(over.err(), Some(words::MEMORY_BUDGET_SPENT));
}

#[test]
fn a_step_out_of_fuel_stops_between_two_ops_and_the_import_before_it_stays_answered() {
    let code = echo(vec![Op::Input, Op::Import(ECHO), Op::Input, Op::Concat, Op::Done]);
    let mut guest = load(InProgram::default(), &code, b"x", &mut 10_000).unwrap();
    assert_eq!(guest.step(None, &mut 100), GuestStep::Import { import: ECHO, args: b"x".to_vec() });
    let answer = ImportAnswer::Answered { output: b"y".to_vec() };
    assert_eq!(guest.step(Some(answer), &mut 2), GuestStep::OutOfFuel);
    assert_eq!(guest.step(None, &mut 100), trapped(words::GUEST_ENDED));
}

fn ops(length: usize) -> impl Strategy<Value = Vec<Op>> {
    let op = prop_oneof![
        Just(Op::Input),
        prop::collection::vec(any::<u8>(), 0..64).prop_map(Op::Bytes),
        Just(Op::Concat),
        Just(Op::Import(ECHO)),
        Just(Op::Done),
    ];
    prop::collection::vec(op, 0..length)
}

fn trace(ops: &[Op], input: &[u8], budget: u64, fuel: u64, prefix: &[u8]) -> Result<Vec<GuestStep>, Name> {
    let engine = InProgram::with_memory_bytes(budget);
    let mut left = fuel;
    let loaded = load(engine, &echo(ops.to_vec()), input, &mut left);
    assert!(left <= fuel);
    let mut guest = loaded?;
    let mut steps = vec![];
    let mut answer = None;
    for _ in 0..=ops.len() {
        let before = left;
        let step = guest.step(answer.take(), &mut left);
        assert!(left <= before);
        match &step {
            GuestStep::Import { import, args } => {
                assert_eq!(*import, ECHO);
                assert!(args.len() as u64 <= budget);
                answer = Some(ImportAnswer::Answered { output: [prefix, args].concat() });
            }
            GuestStep::Done { output } => assert!(output.len() as u64 <= budget),
            GuestStep::OutOfFuel | GuestStep::Trapped { .. } => {}
        }
        steps.push(step);
        if answer.is_none() {
            assert_eq!(guest.step(None, &mut 100), trapped(words::GUEST_ENDED));
            return Ok(steps);
        }
    }
    panic!("the guest asked more imports than there are ops");
}

proptest! {
    #[test]
    fn any_program_keeps_within_its_fuel_and_memory(
        ops in ops(40), input in prop::collection::vec(any::<u8>(), 0..200),
        fuel in 0u64..200, budget in 0u64..400,
    ) {
        if let Err(word) = trace(&ops, &input, budget, fuel, b"") {
            prop_assert!(word == words::FUEL_SPENT_AT_LOAD || word == words::MEMORY_BUDGET_SPENT);
        }
    }

    #[test]
    fn a_guest_replayed_asks_the_same_imports(
        ops in ops(30), input in prop::collection::vec(any::<u8>(), 0..50)
    ) {
        let replay = |fuel| trace(&ops, &input, InProgram::default().memory_bytes(), fuel, b"a").unwrap();
        let first = replay(10_000);
        prop_assert_eq!(&first, &replay(10_000));
        prop_assert_eq!(first, replay(u64::MAX));
    }
}

#[test]
fn load_with_context_policy_fails_closed_and_matches_recorded_manifest() {
    use GuestOrigin::{Foreign, Own};
    let code = GuestProgram::new(vec![], vec![Op::Input, Op::Done]).encode();
    let start = RunnerStart::new(ContentHash::of(&code), vec![b'x'], FENCE_IN_PROGRAM, vec![]);
    let engine = InProgram::default();
    let setting = |name: Option<&'static str>| name.map(|s| Value::Name(Name::new(s)));
    let cases = |origin, floor, unproved, network, proved| {
        let (f, u, n) = (setting(floor), setting(unproved), setting(network));
        let ctx = FenceLoadContext::new(origin, &start)
            .with_foreign_fence(f.as_ref())
            .with_unproven_fence(u.as_ref())
            .with_network(n.as_ref())
            .with_in_program_proved(proved);
        let mut fuel = 1_000;
        let (loaded, manifest) = with_manifest(|| engine.load_with_context(&ctx, &code, &start.input, &mut fuel));
        let denied = if origin == Foreign && floor != Some("in_program") {
            Some(words::FENCE_NOT_ADMITTED_HERE)
        } else if !proved && unproved != Some("run_labelled") {
            Some(words::UNPROVEN_FENCE_REFUSED)
        } else {
            None
        };
        assert_eq!(loaded.err(), denied, "{origin:?} {floor:?} {unproved:?} {network:?} {proved}");
        if denied.is_some() {
            assert_eq!((manifest, fuel), (None, 1000));
            return;
        }
        assert!(fuel < 1000);
        let m: Manifest = manifest.unwrap();
        assert_eq!(m.fence, FENCE_IN_PROGRAM);
        assert_eq!(m.proved, proved);
        assert_eq!(m.guest, start.guest);
        assert_eq!((m.fuel, m.memory_bytes), (1000, engine.memory_bytes()));
        assert_eq!(m.labels.contains(&labels::FENCE_UNPROVEN), !proved);
        assert_eq!(m.labels.contains(&labels::FOREIGN_CODE_REACHES_THE_ENGINE), origin == Foreign);
        let network = match (origin, network) {
            (Foreign, Some(net @ ("direct" | "relay"))) => net,
            _ => "none",
        };
        assert_eq!(m.network.as_str(), network);
    };
    let floors = ["microvm", "microvm_else_container", "in_program", "none", "bogus"];
    for floor in [None].into_iter().chain(floors.map(Some)) {
        for rule in [None, Some("refuse"), Some("run_labelled"), Some("bogus")] {
            for network in [None, Some("none"), Some("relay"), Some("direct"), Some("bogus")] {
                for origin in [Own, Foreign] {
                    cases(origin, floor, rule, network, false);
                    cases(origin, floor, rule, network, true);
                }
            }
        }
    }
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.4.0 f74368e55a588c7a342173371289649d4d8f1e67954c4e6e45bbaedd1f88e172");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

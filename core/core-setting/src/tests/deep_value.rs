//! A value nested past the limit is never decoded, and a slot of many acts is read with no frame for each act (the
//! read of the whole core before the fan-out, findings H3 and M31).

use super::*;

/// A stack an eighth of a thread's default size: a decode with a frame for every level of a value ends the process on
/// it at a value of 880 levels.
const SMALL_STACK: usize = 256 * 1024;
/// A smaller one for a slot of many acts, so that few acts show a read with a frame for each (the fold of one more
/// act reads the whole slot, so a test of many acts is slow).
const SMALLEST_STACK: usize = 64 * 1024;

/// Runs `work` in a thread with a stack of `bytes` and gives its answer.
fn on_a_stack_of<T: Send + 'static>(bytes: usize, work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new().stack_size(bytes).spawn(work).expect("a thread starts").join().expect("the work ends")
}

/// The bytes a signed act carries for a value that nests `levels` deep: lists of one list, around one text.
fn nested(levels: usize) -> Vec<u8> {
    let mut bytes = [4u8, 1].repeat(levels - 1);
    bytes.extend(encode_value(&text("a")));
    bytes
}

/// What the vault's slot of `PATHS` (a list) reads after the Owner's signed act that writes `bytes` there is folded.
fn read_after_the_fold_of(bytes: Vec<u8>) -> SlotRead {
    let keys = table();
    let mut part = SettingPart::new();
    let write = SlotWrite { key: PATHS, place: SettingPlace::Vault, value: Written::Set(bytes), seen: vec![] };
    fold(&mut part, &act("deep", vec![write]), &owner_proofs(), &keys).expect("the act is held");
    part.read(&vault_slot(&PATHS), &keys, &SlotRead::NoRow).expect("the key is known").0
}

/// The door: a signed act reaches every machine of the vault and is folded at every open. Before the limit, the
/// smallest value that ended the process on this stack nested 880 levels (7,252 on a thread of the default size, on
/// the builders' host); now bytes that nest past the limit are not decoded at all, and the slot reads unreadable.
#[test]
fn a_value_nested_past_the_limit_reads_unreadable_and_ends_no_process() {
    let reads = on_a_stack_of(SMALL_STACK, || [VALUE_DEPTH_LIMIT, VALUE_DEPTH_LIMIT + 1, 880, 500_000].map(|levels| read_after_the_fold_of(nested(levels))));
    assert!(matches!(reads[0], SlotRead::Value(_)), "a value at the limit is read: {:?}", reads[0]);
    assert_eq!(reads[1..], [SlotRead::Unreadable, SlotRead::Unreadable, SlotRead::Unreadable]);
}

/// The door: a default row and a value row are bytes another machine, or a restore, may have written. The promise
/// (SG-2): a row that cannot be read counts as the strictest value, and no read of it ends the process.
#[test]
fn a_stored_row_whose_value_nests_past_the_limit_reads_unreadable_and_ends_no_process() {
    let (default, in_force, folded) = on_a_stack_of(SMALL_STACK, || {
        let (store, mut w, keys) = opened();
        let vault = store_place(&SettingPlace::Vault);
        let shallow = encode_value(&text("a"));
        let deep = |body: Vec<u8>, after: usize| [&body[..body.len() - shallow.len() - after], &nested(500_000), &body[body.len() - after..]].concat();
        let default_row = Draft::of(default_row_key(&CAP), KIND_DEFAULT, vault, &DefaultRow { key: CAP, value: text("a") });
        let value = ValueRow { key: PATHS, place: SettingPlace::Vault, value: RowValue::Set(text("a")), standing: SlotStanding::Settled };
        let value_row = Draft::of(value_row_key(&PATHS, &SettingPlace::Vault), KIND_VALUE_CONTENT, vault, &value);
        let rows = Batch::new().put(Draft { body: deep(default_row.body.clone(), 0), ..default_row }).put(Draft { body: deep(value_row.body.clone(), 1), ..value_row });
        apply(&mut w, rows, "rows nested past the limit");
        let view = store.snapshot();
        let folded = SettingPart::from_rows(&view).read(&vault_slot(&PATHS), &keys, &SlotRead::NoRow).unwrap().0;
        (read_default(&view, keys.get(&CAP).unwrap()), read(&store, &keys, &PATHS, &ReadAt::vault()).value, folded)
    });
    assert_eq!(default, DefaultRead::Unreadable);
    assert_eq!(in_force, list(&[]), "the strictest value of the key");
    assert_eq!(folded, SlotRead::Unreadable);
}

/// The steps of the ladder of conflicts below (three acts each). Few: every step back from a conflict works out
/// which acts every head descends from, so a long ladder takes minutes to fold.
const STEPS: usize = 8;
/// The acts of the chain of safe moves below.
const MANY: usize = 400;
/// The acts of the chain of a key with a supplied check: fewer, since the fold of one more act judges every act of
/// the slot again, each against the acts before it (150 acts fold in about a second on the builders' host, 300 in
/// about eight). With a frame for each act, 150 was the smallest chain of the two sizes tried that ended the process.
const JUDGED: usize = 150;

/// One act of a chain on `ana`'s own row of `CAP`, signed with no live power: a safe move.
fn narrowing(n: usize) -> TestAct {
    let seen = if n == 0 { vec![] } else { vec![id(&format!("narrowing {}", n - 1))] };
    act(&format!("narrowing {n}"), vec![SlotWrite::set(CAP, SettingPlace::Person(id("ana")), &Value::Int((MANY - n) as i64), seen)])
}

/// The door: an agent narrows its own row again and again, with no power (a safe move every time), and every machine
/// folds and reads the slot. The promise: the read uses no stack for each act of the slot.
#[test]
fn a_slot_of_many_acts_that_each_saw_the_one_before_is_folded_and_read_on_a_small_stack() {
    let read = on_a_stack_of(SMALLEST_STACK, || {
        let keys = table();
        let ana = ActProofs { decider: Some(Actor::Person(id("ana"))), power_live: false, doubt: Doubt::None, kin: Kin::default() };
        let mut part = SettingPart::new();
        (0..MANY).for_each(|n| fold(&mut part, &narrowing(n), &ana, &keys).expect("the act is held"));
        part.read(&SlotId { key: CAP, place: SettingPlace::Person(id("ana")) }, &keys, &SlotRead::NoRow).unwrap()
    });
    assert_eq!(read, (SlotRead::Value(Value::Int(1)), SlotStanding::Settled), "the smallest value of the chain");
}

/// The same door for a key whose owning notion supplies a check: the Owner tightens it again and again, and every
/// act of the slot is judged after the acts it saw. The promise: the judgement uses no stack for each act either.
#[test]
fn a_slot_of_many_acts_of_a_key_with_a_supplied_check_is_judged_on_a_small_stack() {
    use super::supplied_rule::{folded, level, policy_read, policy_table};
    let read = on_a_stack_of(SMALLEST_STACK, || {
        let keys = policy_table();
        let name = |n: usize| format!("level {n}");
        let acts: Vec<_> = (0..JUDGED).map(|n| level(&name(n), 6 + n as i64, &if n == 0 { vec![] } else { vec![name(n - 1)] }.iter().map(String::as_str).collect::<Vec<_>>())).collect();
        let part = folded(&keys, &acts.iter().map(|a| (a, true)).collect::<Vec<_>>());
        policy_read(&part, &keys)
    });
    assert_eq!(read, (SlotRead::Value(Value::Int(5 + JUDGED as i64)), SlotStanding::Settled), "the last level the Owner set");
}

/// One step of a ladder on the vault's slot of `MODEL`, a key with no order: two acts of the Owner's that saw the step
/// below and give different values, and above them a proposal (no decider proved) that saw both.
fn step(part: &mut SettingPart, keys: &KeyTable, n: usize) {
    let (below, side) = (id(&format!("proposal {}", n - 1)), |s: &str| format!("{s} {n}"));
    for name in [side("left"), side("right")] {
        fold(part, &act(&name, vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text(&name), vec![below])]), &owner_proofs(), keys).expect("the act is held");
    }
    let saw_both = vec![id(&side("left")), id(&side("right"))];
    fold(part, &act(&format!("proposal {n}"), vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("proposed"), saw_both)]), &unproved(), keys).expect("the act is held");
}

/// The promise (step 3, 1.7: on a key with no order the last value every head descends from stays in force), where
/// the acts in conflict are seen by an act that gives nothing of its own: a proposal that saw two acts in conflict
/// gives the last value both descend from, also where that value is itself what such an act gives over an earlier
/// conflict: at every step of a ladder of conflicts.
#[test]
fn an_act_that_saw_two_acts_in_conflict_gives_the_last_value_both_descend_from_at_every_step_of_a_ladder() {
    let reads = {
        let keys = table();
        let mut part = SettingPart::new();
        fold(&mut part, &act("proposal 0", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("agreed"), vec![])]), &owner_proofs(), &keys).unwrap();
        let read = |part: &SettingPart| part.read(&vault_slot(&MODEL), &keys, &SlotRead::NoRow).unwrap();
        step(&mut part, &keys, 1);
        let after_one = read(&part);
        (2..=STEPS).for_each(|n| step(&mut part, &keys, n));
        (after_one, read(&part))
    };
    let agreed = (SlotRead::Value(text("agreed")), SlotStanding::Pending);
    assert_eq!(reads, (agreed.clone(), agreed));
}

/// The levels of the ladder below whose sides are read first through other heads. Few, since the fold of a ladder is
/// slow (see `STEPS`), and so on a stack smaller still: with a frame for each level the read of 24 levels ended the
/// process on it, and the read of 2 did not (60 levels fit in 64 KiB, and took half a minute to fold).
const LEVELS: usize = 24;
const STACK_OF_THE_LADDER: usize = 16 * 1024;

/// The door: any signer whose acts count in full on a key with no order, and every machine that reads the slot. The
/// promise: the read of a slot uses no stack for each level of a ladder of conflicts, also where the two acts in
/// conflict of every level were read first through heads of their own (a proposal that saw one of them alone, read
/// before the ladder's top since its id sorts first): the step back from each conflict then asks for the acts behind
/// acts that are worked out already.
#[test]
fn a_ladder_of_conflicts_whose_sides_other_heads_read_first_is_read_on_a_small_stack() {
    let keys = table();
    let mut part = SettingPart::new();
    fold(&mut part, &act("proposal 0", vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("agreed"), vec![])]), &owner_proofs(), &keys).unwrap();
    let top = id(&format!("proposal {LEVELS}"));
    for n in 1..=LEVELS {
        step(&mut part, &keys, n);
        for side in ["left", "right"] {
            // A name whose id sorts before the top's: the heads are read in the order of their ids.
            let name = (0..).map(|draw| format!("saw {side} {n} alone, draw {draw}")).find(|name| id(name) < top).expect("a draw sorts first");
            let saw_one = vec![id(&format!("{side} {n}"))];
            fold(&mut part, &act(&name, vec![SlotWrite::set(MODEL, SettingPlace::Vault, &text("proposed"), saw_one)]), &unproved(), &keys).expect("the act is held");
        }
    }
    let read = on_a_stack_of(STACK_OF_THE_LADDER, move || part.read(&vault_slot(&MODEL), &keys, &SlotRead::NoRow).unwrap());
    assert_eq!(read, (SlotRead::Value(text("agreed")), SlotStanding::Conflict), "the last value every head descends from");
}

//! A value nested past the limit is never decoded, and a slot of many acts is read with no frame for each act (the
//! read of the whole core before the fan-out, findings H3 and M31).

use super::*;

/// A stack an eighth of a thread's default size: a decode with a frame for every level of a value ends the process on
/// it at a value of 880 levels.
const SMALL_STACK: usize = 256 * 1024;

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

//! Security fix-hold proof for Finding 3 (`a-vault-is-larger-than-its-memory-fix-hold`):
//! at a truly full place, plain reads (including reads whose receipts wait), deletes, and the
//! Gate's full erase & sweep before compaction all run from the reserve and the erase completes.

use crate::laboratory::*;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::WORK_SETTLED;
use core_checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK};
use core_decls::grant::{pack_holder, powers, roles};
use core_decls::setting::{SettingPlace, SlotValue, Value};
use core_gate::call::read_measurement;
use core_gate::core_body::part_a::memory::{self, PUT_RECORD, READ_ROW};
use core_gate::kinds::{TABLE_HELD, TABLE_WAITING, WORK_INNER_DECIDED};
use core_gate::tables::keys::{COMPACTION_THRESHOLD_BYTES, ROOM_BYTES};
use core_memory::PresenceState;
use core_memory::shapes::KIND_RECORD;
use core_pack_api::{Access, Answer, HookAt, HookOutcome, InnerCall, OutcomeKind, Undo};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Op, Row, RowKey, Stamp, View, words};
use core_secret::FileKey;
use core_store::{Change, FolderFiles, Landed, Store, unpack};
use std::path::Path;
use std::sync::Arc;
use tempfile::tempdir;

const WORDS: [&str; 3] = ["brimstone", "vanderloom", "kestrelfin"];
const READER_PACK: Name = Name::new("fullread");
const GLANCE: Name = Name::new("fullread.glance");
const TEST: Purpose = Purpose::new("test.at_a_full_place_a_read_and_an_erase_complete");
const NOTE: Name = Name::new("notes.note");

fn noted_reader_pack() -> Pack {
    let mut d = declared(READER_PACK, &[GLANCE]);
    d.hooks.push(hook_decl(
        "fullread.noted",
        HookAt::Before(on_verb(GLANCE)),
        &[OutcomeKind::AddNote],
    ));
    pack_with_hooks(
        d,
        |_| Ok(says(&"glanced")),
        |_, _, _, _| Ok(vec![HookOutcome::AddNote("glanced at full place".into())]),
    )
}

fn on_disk(dir: &Path) -> u64 {
    let kept = |name: &str| name == "oneiron.journal" || name.starts_with("oneiron.pages.");
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.file_name().to_str().is_some_and(kept))
        .map(|entry| entry.metadata().unwrap().len())
        .sum()
}

/// Deterministic incompressible bytes (splitmix64).
fn random_bytes(mut seed: u64, len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    while out.len() < len {
        seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (seed ^ (seed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        let w = z ^ (z >> 31);
        out.extend_from_slice(&w.to_le_bytes());
    }
    out.truncate(len);
    out
}

fn random_text(seed: u64, len: usize) -> String {
    use std::fmt::Write;
    let mut text = String::with_capacity(len);
    for byte in random_bytes(seed, len.div_ceil(2)) {
        write!(text, "{byte:02x}").unwrap();
    }
    text.truncate(len);
    text
}

fn exercise_full_store() {
    const LIMIT: u64 = 600 * 1024;
    let key = Arc::new(FileKey::generate());
    let dir = tempdir().unwrap();
    let (store, mut writer) = Store::open(dir.path(), key.clone(), "test-build").unwrap();
    writer.keep_within_room(Some(LIMIT));

    let who = Id::of(TEST, &[b"who"]);
    let place = Place::whole_world(who);
    let key_of = |n: u64| RowKey::new(NOTE, n.to_be_bytes().to_vec());
    let change = |op| Change {
        expects: Vec::new(),
        ops: vec![op],
    };
    let put = |n, body| {
        let stamp = Stamp {
            who,
            when: Moment(n),
            basis: who,
            machine: who,
        };
        let row = Row::new(NOTE, place, stamp, body);
        change(Op::Put {
            key: key_of(n),
            row,
        })
    };
    let target = b"TARGET-ERASED-AT-FULL-PLACE-7c21";
    writer.apply(put(0, target.to_vec())).unwrap();
    writer.compact().unwrap();

    let mut next = 1;
    for size in [4_000, 500, 50, 1] {
        for _ in 0..400 {
            if let Err(refusal) = writer.apply(put(next, random_bytes(next, size))) {
                assert_eq!(refusal.word, words::NO_ROOM, "{refusal}");
                break;
            }
            next += 1;
            if size == 4_000 && next % 20 == 0 {
                writer.compact().unwrap();
            }
        }
    }
    assert_eq!(
        writer.apply(put(next, vec![1])).unwrap_err().word,
        words::NO_ROOM
    );
    for n in [10_000, 10_001] {
        let read = writer
            .apply_or_wait(put(n, b"read-receipt".to_vec()))
            .unwrap();
        assert!(matches!(read, Landed::Waiting(_)));
    }
    assert!(store.durable_seq() < store.snapshot().seq());
    assert_eq!(
        writer.apply(put(next, vec![2])).unwrap_err().word,
        words::NO_ROOM
    );

    let since = store.snapshot().seq();
    writer.apply(change(Op::Delete { key: key_of(0) })).unwrap();
    let last = put(10_002, b"read-before-compact".to_vec());
    assert!(matches!(
        writer.apply_or_wait(last).unwrap(),
        Landed::Waiting(_)
    ));
    assert!(store.durable_seq() < store.snapshot().seq());
    writer.compact_erasing(since).unwrap();
    assert_eq!(store.durable_seq(), store.snapshot().seq());
    assert!(on_disk(dir.path()) <= LIMIT);
    assert_eq!(store.snapshot().get(&key_of(0)), None);
    for n in [10_000, 10_001, 10_002] {
        assert!(
            store.snapshot().get(&key_of(n)).is_some(),
            "waiting receipt {n}"
        );
    }
    let after = unpack(&FolderFiles::new(dir.path()), &key).unwrap();
    assert_eq!(after.unopened, 0);
    assert!(after.unlisted.is_empty());
    assert!(!after.holds(target));
}

fn tiny_write_refused(lab: &mut Lab, text: &str) {
    let rec = record_input(KIND_RECORD, text, lab.clock);
    let reason = refused(lab.call_at(OWNER, PUT_RECORD, &rec, world("home")));
    assert_eq!(reason.word, words::NO_ROOM, "{reason}");
}

// No tick between measuring free space and exhausting it. A tick could start compaction.
fn fill(lab: &mut Lab, seed: u64) -> u64 {
    let room = on_disk(&lab.store_folder()) * 2 + 400 * 1024;
    let slot = SlotValue {
        key: ROOM_BYTES,
        place: SettingPlace::Machine(lab.machine().0),
        value: Value::Text(room.to_string()),
    };
    done(lab.call(OWNER, Name::new("setting.set"), &slot));
    let mut n = 0;
    let mut writes = 0;
    let mut full = false;
    for len in [8_000, 1_000, 10] {
        for _ in 0..200 {
            n += 1;
            let text = random_text(seed + n, len);
            let rec = record_input(KIND_RECORD, &text, lab.clock);
            match lab.call_at(OWNER, PUT_RECORD, &rec, world("home")) {
                core_gate::CallAnswer::Refused { refusal, .. } => {
                    assert_eq!(refusal.word, words::NO_ROOM, "{refusal}");
                    full = true;
                    break;
                }
                core_gate::CallAnswer::Done { .. } => writes += 1,
                other => panic!("unexpected answer while filling: {other:?}"),
            }
        }
    }
    assert!(writes > 0 && full, "{writes} writes");
    tiny_write_refused(lab, "x");
    room
}

fn erase(lab: &mut Lab, turn: &RowKey, room: u64) {
    let answer = lab.call_at(OWNER, memory::ERASE, turn, world("home"));
    lab.settled(answer);
    lab.rest();
    let (stage, _) = core_memory::erase_case(&lab.rows(), turn).expect("erase case");
    assert_eq!(stage, PresenceState::ErasedCompleteInVault);
    assert_eq!(
        lab.gate.durable_seq(),
        lab.gate.seq(),
        "waiting receipts drained"
    );
    assert!(on_disk(&lab.store_folder()) <= room);
    lab.assert_on_disk(&WORDS, false);
}

#[test]
fn at_a_full_place_a_read_and_an_erase_both_run_and_the_erase_completes() {
    exercise_full_store();

    let mut lab = Lab::with_packs(vec![probe(), noted_reader_pack()]);
    lab.set(COMPACTION_THRESHOLD_BYTES, Value::Int(1));
    let home = world("home");
    let turn = lab.keep(OWNER, KIND_RECORD, &WORDS.join(" "), home);
    lab.rest();
    let compacted = lab.assert_on_disk(&WORDS, true);
    assert!(compacted.generation > 0 && !compacted.listed.is_empty());
    assert_eq!(
        compacted.records, 0,
        "compaction must finish before filling"
    );

    done(lab.call_at(OWNER, READ_ROW, &turn, home));
    let room = fill(&mut lab, 1_000);
    done(lab.call_at(OWNER, READ_ROW, &turn, home));
    for tag in ["look-1", "look-2"] {
        let answer: String = lab.read_at(OWNER, GLANCE, &tag, home);
        assert_eq!(answer, "glanced");
    }
    assert!(lab.gate.durable_seq() < lab.gate.seq());
    tiny_write_refused(&mut lab, "y");
    erase(&mut lab, &turn, room);
}

const SWEEP_PACK: Name = Name::new("sweepcheck");
const SWEEP_GLANCE: Name = Name::new("sweepcheck.glance");
const SWEEP_QUOTE: Name = Name::new("sweepcheck.quote");
const SWEEP_HELD: Name = Name::new("sweepcheck.held");

fn sweep_pack() -> Pack {
    let mut d = declared(SWEEP_PACK, &[SWEEP_GLANCE]);
    for (verb, class) in [(SWEEP_QUOTE, REVERSIBLE_WORK), (SWEEP_HELD, OUTBOUND_SEND)] {
        let mut write = writes(&SWEEP_PACK, &verb);
        write.access = Access::Write {
            class,
            undo: Undo::OneWay,
        };
        d.verbs.push(write);
    }
    d.hooks.push(hook_decl(
        "sweepcheck.noted",
        HookAt::Before(on_verb(SWEEP_GLANCE)),
        &[OutcomeKind::AddNote],
    ));
    d.grant_asked.powers.extend([powers::READ, SWEEP_HELD]);
    pack_with_hooks(
        d,
        |run| {
            if run.verb == &SWEEP_HELD {
                return Ok(says(&"sent"));
            }
            let turn = run.args::<RowKey>();
            let row = run
                .view
                .get(&turn)
                .ok_or_else(|| Refusal::new(Name::new("sweepcheck.gone"), "row gone"))?;
            if run.verb == &SWEEP_GLANCE {
                return Ok(says(&row.body.len()));
            }
            let frame = plain_input(&row.body);
            match run.core.call_verb(&SWEEP_HELD, &frame.encode()) {
                InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
                InnerCall::Refused(refusal) => Err(refusal),
                other => panic!("outbound send should wait: {other:?}"),
            }
        },
        |_, _, _, _| Ok(vec![HookOutcome::AddNote("glanced at erased turn".into())]),
    )
}

#[test]
fn at_a_full_place_the_erase_sweep_drops_the_held_acts_and_the_read_rows_of_the_erased_turn() {
    let mut lab = Lab::with_packs(vec![probe(), sweep_pack()]);
    lab.set(COMPACTION_THRESHOLD_BYTES, Value::Int(1));
    lab.give(pack_holder(&SWEEP_PACK), &[powers::READ, SWEEP_HELD]);
    let bea = lab.let_in(
        "Bea",
        &[
            powers::READ,
            PUT_RECORD,
            SWEEP_GLANCE,
            SWEEP_QUOTE,
            SWEEP_HELD,
        ],
    );
    lab.give_role(bea.holder(), roles::MEMBER);
    let home = world("home");
    let turn = lab.keep(&bea, KIND_RECORD, &WORDS.join(" "), home);
    lab.rest();
    let (_, receipt) = done(lab.call_at(&bea, SWEEP_GLANCE, &turn, home));
    lab.rest();
    let measured = read_measurement(&lab.rows(), &receipt.call).expect("the read was measured");
    assert!(measured.served.contains(&turn));
    held(lab.call_at(&bea, SWEEP_QUOTE, &turn, home));
    lab.rest();

    // The pending send contains the turn. Its frozen origin links it to the read.
    let check = |lab: &Lab, retained: bool| {
        let rows = lab.rows();
        for table in [TABLE_HELD, TABLE_WAITING] {
            assert_eq!(
                rows.scan(&table, b"").len(),
                usize::from(retained),
                "{table}"
            );
        }
        assert_eq!(read_measurement(&rows, &receipt.call).is_some(), retained);
    };
    check(&lab, true);
    let room = fill(&mut lab, 2_000);
    check(&lab, true);
    erase(&mut lab, &turn, room);
    check(&lab, false);
    for marker in [WORK_SETTLED, WORK_INNER_DECIDED] {
        assert!(lab.gate.store.markers(&marker).is_empty(), "{marker:?}");
    }
}

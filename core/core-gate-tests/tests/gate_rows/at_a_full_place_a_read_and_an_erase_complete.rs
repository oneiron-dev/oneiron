//! Security fix-hold proof for Finding 3 (`a-vault-is-larger-than-its-memory-fix-hold`):
//! at a truly full place, plain reads (including reads whose receipts wait), deletes, and the
//! Gate's full erase & sweep before compaction all run from the reserve and the erase completes.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::WORK_SETTLED;
use core_checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK};
use core_decls::grant::{pack_holder, powers, roles};
use core_decls::setting::{SettingPlace, SlotValue, Value};
use core_gate::call::read_measurement;
use core_gate::core_body::part_a::memory::{self, PUT_RECORD, PutRecordInput, READ_ROW};
use core_gate::kinds::{TABLE_HELD, TABLE_WAITING, WORK_INNER_DECIDED};
use core_gate::tables::keys::{COMPACTION_THRESHOLD_BYTES, ROOM_BYTES};
use core_memory::PresenceState;
use core_memory::shapes::KIND_RECORD;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookAt, HookDecl, HookOutcome, HookPoint, InnerCall, OutcomeKind, Pin, Undo, VerbDecl,
    VerbPattern, VerbSelector, Version,
};
use core_rows::memory::Source;
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{Op, Row, RowKey, Stamp, View, words};
use core_secret::FileKey;
use core_store::{Change, FolderFiles, Landed, Store, unpack};
use laboratory::*;
use std::path::Path;
use std::sync::Arc;
use tempfile::tempdir;

const WORDS: [&str; 3] = ["brimstone", "vanderloom", "kestrelfin"];
const READER_PACK: Name = Name::new("fullread");
const GLANCE: Name = Name::new("fullread.glance");
const TEST: Purpose = Purpose::new("test.at_a_full_place_a_read_and_an_erase_complete");
const NOTE: Name = Name::new("notes.note");

fn noted_reader_pack() -> Pack {
    let mut d = Declaration::new(READER_PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let form = Name::new("fullread.form");
    d.verbs = vec![VerbDecl::read(GLANCE, form.clone(), form)];
    d.hooks = vec![HookDecl {
        name: Name::new("fullread.noted"),
        at: HookAt::Before(VerbSelector {
            verbs: vec![VerbPattern::Exact(GLANCE)],
            keys: Vec::new(),
        }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::AddNote],
    }];
    let body = Arc::new(NotedReaderBody(d.pin()));
    Pack(d, body)
}

struct NotedReaderBody(Pin);

impl CompiledBody for NotedReaderBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }
    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Ok(Answer {
            output: encode(&"glanced"),
            ..Answer::default()
        })
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::AddNote("glanced at full place".into())])
    }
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

fn put_record_input(text: String, ms: u64) -> PutRecordInput {
    PutRecordInput {
        kind: KIND_RECORD,
        text,
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: ms.to_le_bytes().to_vec(),
        occurred: None,
    }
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
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let raw = random_bytes(seed, len.div_ceil(2));
    let mut s = String::with_capacity(len);
    for b in raw {
        s.push(HEX[(b >> 4) as usize] as char);
        if s.len() < len {
            s.push(HEX[(b & 0xf) as usize] as char);
        }
    }
    s
}

#[test]
fn at_a_full_place_a_read_and_an_erase_both_run_and_the_erase_completes() {
    // -------------------------------------------------------------------------
    // Part A: Store direct — fill until even a 1-byte write gets `store.no_room`,
    // queue waiting reads, then delete and compact_erasing at the truly full place.
    // -------------------------------------------------------------------------
    {
        const STORE_ROOM: u64 = 600 * 1024;
        let key = Arc::new(FileKey::generate());
        let dir = tempdir().unwrap();
        let (store, mut w) = Store::open(dir.path(), key.clone(), "test-build").unwrap();
        w.keep_within_room(Some(STORE_ROOM));
        let who = Id::of(TEST, &[b"who"]);
        let place = Place::whole_world(who);
        let make_row = |n: u64, body: Vec<u8>| {
            Row::new(
                NOTE,
                place,
                Stamp {
                    who,
                    when: Moment(n),
                    basis: who,
                    machine: who,
                },
                body,
            )
        };
        let key_of = |n: u64| RowKey::new(NOTE, n.to_be_bytes().to_vec());

        // Write the target row to erase first, then fill with 4000-byte rows, then smaller rows
        // down to 1 byte so no ordinary room remains even for a tiny delete record.
        let target_body = b"TARGET-ERASED-AT-FULL-PLACE-7c21".to_vec();
        w.apply(Change {
            expects: Vec::new(),
            ops: vec![Op::Put {
                key: key_of(0),
                row: make_row(0, target_body.clone()),
            }],
        })
        .unwrap();
        w.compact().unwrap();

        let mut next = 1u64;
        for size in [4_000usize, 500, 50, 1] {
            for _ in 0..400 {
                let change = Change {
                    expects: Vec::new(),
                    ops: vec![Op::Put {
                        key: key_of(next),
                        row: make_row(next, random_bytes(next, size)),
                    }],
                };
                match w.apply(change) {
                    Ok(_) => {
                        next += 1;
                        if size == 4_000 && next % 20 == 0 {
                            w.compact().unwrap();
                        }
                    }
                    Err(refusal) => {
                        assert_eq!(refusal.word, words::NO_ROOM, "{refusal}");
                        break;
                    }
                }
            }
        }
        // Confirm even a 1-byte ordinary write is refused right now.
        let tiny_refusal = w
            .apply(Change {
                expects: Vec::new(),
                ops: vec![Op::Put {
                    key: key_of(next),
                    row: make_row(next, vec![1]),
                }],
            })
            .expect_err("place is truly full even for a 1-byte write");
        assert_eq!(tiny_refusal.word, words::NO_ROOM);

        // Waiting reads (as plain read receipts) succeed at the full place and wait in memory.
        for r in 0..2u64 {
            let landed = w
                .apply_or_wait(Change {
                    expects: Vec::new(),
                    ops: vec![Op::Put {
                        key: key_of(10_000 + r),
                        row: make_row(10_000 + r, b"read-receipt".to_vec()),
                    }],
                })
                .expect("waiting read receipt runs at full place");
            assert!(matches!(landed, Landed::Waiting(_)));
        }
        assert!(
            store.durable_seq() < store.snapshot().seq(),
            "reads are waiting in memory"
        );

        // Ordinary write is still refused while reads wait.
        let still_full = w
            .apply(Change {
                expects: Vec::new(),
                ops: vec![Op::Put {
                    key: key_of(next),
                    row: make_row(next, vec![2]),
                }],
            })
            .expect_err("ordinary write still refused");
        assert_eq!(still_full.word, words::NO_ROOM);

        // Delete lands from the reserve, followed by another waiting read, then `compact_erasing` drains & completes.
        let since = store.snapshot().seq();
        w.apply(Change {
            expects: Vec::new(),
            ops: vec![Op::Delete { key: key_of(0) }],
        })
        .expect("delete runs from reserve at truly full place");
        let landed = w
            .apply_or_wait(Change {
                expects: Vec::new(),
                ops: vec![Op::Put {
                    key: key_of(10_002),
                    row: make_row(10_002, b"read-before-compact".to_vec()),
                }],
            })
            .expect("waiting read before compaction runs");
        assert!(matches!(landed, Landed::Waiting(_)));
        assert!(store.durable_seq() < store.snapshot().seq());

        w.compact_erasing(since)
            .expect("compact_erasing drains waiting reads and completes at full place");
        assert_eq!(store.durable_seq(), store.snapshot().seq());
        assert!(
            on_disk(dir.path()) <= STORE_ROOM,
            "stayed within room ({} <= {STORE_ROOM})",
            on_disk(dir.path())
        );
        assert_eq!(store.snapshot().get(&key_of(0)), None);
        let after = unpack(&FolderFiles::new(dir.path()), &key).unwrap();
        assert_eq!(after.unopened, 0);
        assert!(after.unlisted.is_empty());
        assert!(!after.holds(&target_body));
    }

    // -------------------------------------------------------------------------
    // Part B: Gate full erase + sweep + plain read + waiting read receipt at a full place.
    // -------------------------------------------------------------------------
    {
        let mut lab = Lab::open(Rooting::Rooted, vec![probe(), noted_reader_pack()]);
        lab.set(COMPACTION_THRESHOLD_BYTES, Value::Int(1));
        let home = world("home");
        let turn = lab.keep(OWNER, KIND_RECORD, &WORDS.join(" "), home);
        lab.rest();

        // Own the order: confirm the set-up compaction (`store-image`) has finished, published its
        // page files, and drained the journal before measuring disk, capping room, or filling, so
        // no background compaction can end between the fill and the `store.no_room` asserts below.
        let before_fill = lab.unpacked();
        assert_eq!(
            (before_fill.unopened, &before_fill.unlisted),
            (0, &Vec::new())
        );
        assert!(
            before_fill.generation > 0
                && !before_fill.listed.is_empty()
                && before_fill.records == 0,
            "set-up compaction finished before filling (gen={}, listed={}, records={})",
            before_fill.generation,
            before_fill.listed.len(),
            before_fill.records,
        );

        // Read the turn once so the Gate records read/measurement state that the sweep cleans up before compaction.
        done(lab.call_at(OWNER, READ_ROW, &turn, home));

        // Cap `store.room_bytes` above current size + reserve so ordinary writes land until full.
        // Direct `call` (not `settled`) ensures no tick runs here to start a new compaction.
        let current = on_disk(&lab.store_folder());
        let gate_room = current * 2 + 400 * 1024;
        let slot = SlotValue {
            key: ROOM_BYTES,
            place: SettingPlace::Machine(lab.machine().0),
            value: Value::Text(gate_room.to_string()),
        };
        done(lab.call(OWNER, Name::new("setting.set"), &slot));

        // Fill ordinary writes with large then tiny records until even a tiny record gets `store.no_room`.
        let mut n = 1u64;
        let mut landed_writes = 0u64;
        let mut hit_full = false;
        for len in [8_000usize, 1_000, 10] {
            for _ in 0..200 {
                let text = random_text(1_000 + n, len);
                let rec = put_record_input(text, lab.clock + n);
                let answer = lab.call_at(OWNER, PUT_RECORD, &rec, home);
                n += 1;
                match answer {
                    core_gate::CallAnswer::Refused { refusal, .. } => {
                        assert_eq!(refusal.word, words::NO_ROOM, "{refusal}");
                        hit_full = true;
                        break;
                    }
                    core_gate::CallAnswer::Done { .. } => landed_writes += 1,
                    other => panic!("unexpected answer while filling: {other:?}"),
                }
            }
        }
        assert!(
            landed_writes > 0 && hit_full,
            "filled the Gate vault ({landed_writes} writes) to store.no_room"
        );

        // Confirm a tiny ordinary write is refused right now.
        let tiny_rec = put_record_input("x".into(), lab.clock + n + 1);
        let refusal = refused(lab.call_at(OWNER, PUT_RECORD, &tiny_rec, home));
        assert_eq!(refusal.word, words::NO_ROOM, "{refusal}");

        // Plain read (no hook) runs at the full place.
        done(lab.call_at(OWNER, READ_ROW, &turn, home));

        // Plain reads with a hook note run at the full place AND wait in memory (`seq > durable_seq`).
        done(lab.call_at(OWNER, GLANCE, &"look-1", home));
        done(lab.call_at(OWNER, GLANCE, &"look-2", home));
        assert!(
            lab.gate.durable_seq() < lab.gate.seq(),
            "noted plain reads are waiting in memory at the full place"
        );

        // Ordinary write is still refused.
        let tiny_rec2 = put_record_input("y".into(), lab.clock + n + 2);
        assert_eq!(
            refused(lab.call_at(OWNER, PUT_RECORD, &tiny_rec2, home)).word,
            words::NO_ROOM
        );

        // Erase the turn through the Gate: hold, approve, purge, sweep commits, compaction, confirmation all complete!
        let erase = lab.call_at(OWNER, memory::ERASE, &turn, home);
        lab.settled(erase);
        lab.rest();

        let (stage, _) =
            core_memory::erase_case(&lab.rows(), &turn).expect("the case of the erase");
        assert_eq!(
            stage,
            PresenceState::ErasedCompleteInVault,
            "the erase completed at the full place"
        );
        assert_eq!(
            lab.gate.durable_seq(),
            lab.gate.seq(),
            "waiting read receipts drained with the erase"
        );

        assert!(
            on_disk(&lab.store_folder()) <= gate_room,
            "Gate erase stayed within room ({} <= {gate_room})",
            on_disk(&lab.store_folder())
        );
        let after = lab.unpacked();
        assert_eq!((after.unopened, &after.unlisted), (0, &Vec::new()));
        for word in WORDS {
            assert!(
                !after.holds(word.as_bytes()),
                "{word} is in no file after the erase"
            );
        }
    }
}

const SWEEP_PACK: Name = Name::new("sweepcheck");
const SWEEP_GLANCE: Name = Name::new("sweepcheck.glance");
const SWEEP_QUOTE: Name = Name::new("sweepcheck.quote");
const SWEEP_HELD: Name = Name::new("sweepcheck.held");
const SWEEP_EFFECT: Name = Name::new("sweepcheck.effect");

fn sweep_pack() -> Pack {
    let mut d = Declaration::new(SWEEP_PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects.push(EffectDecl {
        name: SWEEP_EFFECT,
        guarded: false,
    });
    let form = Name::new("sweepcheck.form");
    d.verbs = vec![
        VerbDecl::read(SWEEP_GLANCE, form.clone(), form.clone()),
        VerbDecl::write(
            SWEEP_QUOTE,
            form.clone(),
            form.clone(),
            REVERSIBLE_WORK,
            Undo::OneWay,
            &[SWEEP_EFFECT],
        ),
        VerbDecl::write(
            SWEEP_HELD,
            form.clone(),
            form,
            OUTBOUND_SEND,
            Undo::OneWay,
            &[SWEEP_EFFECT],
        ),
    ];
    d.hooks = vec![HookDecl {
        name: Name::new("sweepcheck.noted"),
        at: HookAt::Before(VerbSelector {
            verbs: vec![VerbPattern::Exact(SWEEP_GLANCE)],
            keys: Vec::new(),
        }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::AddNote],
    }];
    d.grant_asked.powers.insert(powers::READ);
    d.grant_asked.powers.insert(SWEEP_HELD);
    let body = Arc::new(SweepBody(d.pin()));
    Pack(d, body)
}

struct SweepBody(Pin);

impl CompiledBody for SweepBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }
    fn call(
        &self,
        verb: &Name,
        _: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = decode::<ActInput>(input).args;
        if *verb == SWEEP_GLANCE {
            let key: RowKey = decode(&args);
            let row = view
                .get(&key)
                .ok_or_else(|| Refusal::new(Name::new("sweepcheck.gone"), "row gone"))?;
            return Ok(Answer {
                output: encode(&row.body.len()),
                ..Answer::default()
            });
        }
        if *verb == SWEEP_QUOTE {
            let key: RowKey = decode(&args);
            let Some(row) = view.get(&key) else {
                return Err(Refusal::new(
                    Name::new("sweepcheck.gone"),
                    "turn was erased",
                ));
            };
            let inner_frame = ActInput {
                args: encode(&row.body),
                ..ActInput::default()
            }
            .encode();
            return match core.call_verb(&SWEEP_HELD, &inner_frame) {
                InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
                InnerCall::Done(output) => Ok(Answer {
                    output,
                    ..Answer::default()
                }),
                InnerCall::Refused(refusal) => Err(refusal),
                InnerCall::DoneNotAtHand(_) => Err(Refusal::new(
                    Name::new("sweepcheck.not_at_hand"),
                    "answer not at hand",
                )),
            };
        }
        Ok(Answer {
            output: encode(&"sent"),
            ..Answer::default()
        })
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::AddNote("glanced at erased turn".into())])
    }
}

#[test]
fn at_a_full_place_the_erase_sweep_drops_the_held_acts_and_the_read_rows_of_the_erased_turn() {
    let mut lab = Lab::open(Rooting::Rooted, vec![probe(), sweep_pack()]);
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

    // 1. A read with a hook that writes while reading `&turn` leaves a `gate.measurement` row
    // naming `&turn` that the erase sweep (`drop_kept_of_rows_read`) must drop before compaction.
    let (_, glance_receipt) = done(lab.call_at(&bea, SWEEP_GLANCE, &turn, home));
    lab.rest();
    let measured_before = read_measurement(&lab.rows(), &glance_receipt.call)
        .expect("SWEEP_GLANCE wrote a measurement row");
    assert!(
        measured_before.served.contains(&turn),
        "measurement row records that SWEEP_GLANCE read the turn: {:?}",
        measured_before.served
    );

    // 2. A held act (and waiting outer act) bound to `&turn` via `FrozenOrigin::ReadRows`, whose
    // request carries the words of the turn; the erase sweep (`drop_acts_during_sweep`) must drop
    // it from reserve before compaction.
    let (held_id, _) = held(lab.call_at(&bea, SWEEP_QUOTE, &turn, home));
    lab.rest();
    assert_eq!(
        lab.rows().scan(&TABLE_HELD, &[]).len(),
        1,
        "held act bound to turn stands before filling ({held_id:?})"
    );
    assert_eq!(
        lab.rows().scan(&TABLE_WAITING, &[]).len(),
        1,
        "waiting outer act stands before filling"
    );

    // 3. Cap `store.room_bytes` and fill ordinary writes until even a tiny write gets `store.no_room`.
    let current = on_disk(&lab.store_folder());
    let gate_room = current * 2 + 400 * 1024;
    let slot = SlotValue {
        key: ROOM_BYTES,
        place: SettingPlace::Machine(lab.machine().0),
        value: Value::Text(gate_room.to_string()),
    };
    lab.owner(Name::new("setting.set"), &slot);

    let mut n = 1u64;
    let mut landed_writes = 0u64;
    let mut hit_full = false;
    for len in [8_000usize, 1_000, 10] {
        for _ in 0..200 {
            let text = random_text(2_000 + n, len);
            let rec = put_record_input(text, lab.clock + n);
            let answer = lab.call_at(OWNER, PUT_RECORD, &rec, home);
            n += 1;
            match answer {
                core_gate::CallAnswer::Refused { refusal, .. } => {
                    assert_eq!(refusal.word, words::NO_ROOM, "{refusal}");
                    hit_full = true;
                    break;
                }
                core_gate::CallAnswer::Done { .. } => landed_writes += 1,
                other => panic!("unexpected answer while filling: {other:?}"),
            }
        }
    }
    assert!(
        landed_writes > 0 && hit_full,
        "filled Gate vault ({landed_writes} writes) to store.no_room"
    );
    let tiny = put_record_input("x".into(), lab.clock + n + 1);
    assert_eq!(
        refused(lab.call_at(OWNER, PUT_RECORD, &tiny, home)).word,
        words::NO_ROOM
    );

    // Confirm held act, waiting act, and measurement row are still present right before erase.
    assert_eq!(lab.rows().scan(&TABLE_HELD, &[]).len(), 1);
    assert_eq!(lab.rows().scan(&TABLE_WAITING, &[]).len(), 1);
    assert!(read_measurement(&lab.rows(), &glance_receipt.call).is_some());

    // 4. Erase `&turn` through the Gate at the truly full place.
    let erase = lab.call_at(OWNER, memory::ERASE, &turn, home);
    lab.settled(erase);
    lab.rest();

    let (stage, _) = core_memory::erase_case(&lab.rows(), &turn).expect("erase case stands");
    assert_eq!(
        stage,
        PresenceState::ErasedCompleteInVault,
        "erase sweep completed at the full place"
    );
    assert!(
        lab.rows().scan(&TABLE_HELD, &[]).is_empty(),
        "held act bound to erased turn was dropped by erase sweep"
    );
    assert!(
        lab.rows().scan(&TABLE_WAITING, &[]).is_empty(),
        "waiting act bound to erased turn was dropped"
    );
    assert!(
        read_measurement(&lab.rows(), &glance_receipt.call).is_none(),
        "measurement row of SWEEP_GLANCE reading erased turn was dropped by erase sweep"
    );
    assert!(
        lab.gate.store.markers(&WORK_SETTLED).is_empty(),
        "withdrawn ask settled marker cleared cleanly at full place"
    );
    assert!(
        lab.gate.store.markers(&WORK_INNER_DECIDED).is_empty(),
        "inner_decided marker cleared cleanly at full place"
    );
    assert!(
        on_disk(&lab.store_folder()) <= gate_room,
        "stayed within room ({} <= {gate_room})",
        on_disk(&lab.store_folder())
    );
    let after = lab.unpacked();
    assert_eq!((after.unopened, &after.unlisted), (0, &Vec::new()));
    for word in WORDS {
        assert!(
            !after.holds(word.as_bytes()),
            "{word} is in no file after the erase sweep"
        );
    }
}

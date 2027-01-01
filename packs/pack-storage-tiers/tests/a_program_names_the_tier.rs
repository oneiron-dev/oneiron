mod common;

use common::*;
use core_gate::core_body::part_a::memory::{READ_ROW, SEARCH, SearchHit, SearchQuery, SeenRow};
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_RECORD;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::{BlobHash, Change, Op, RowKey, View};
use core_pack_api::tier_of::{Pair, Spot};
use pack_storage_tiers::forms::{PinDropped, PinOn, Rule};
use pack_storage_tiers::tiers::{COLD, COOL, Tier, Tiers, WARM, zstd};
use pack_storage_tiers::{keys, verbs, words};
use proofs_host::copies::CopySeen;
use proofs_host::large_files::{FolderSeen, StopAfter, copies, filing};
use proofs_host::texts::{SEEK, Seek, seeking};
use proofs_host::{Build, MovedByHand, Vault, decode, done, log_place, refused};
use std::collections::BTreeSet;
use std::sync::Arc;

const HOUR: u64 = 3_600_000;
const DAY: u64 = 24 * HOUR;
const OLD: u64 = 91 * DAY;
const COMMON: &str = "fenwillow";
const TWINS: u64 = 40;

fn vault_with(build: Build) -> Vault {
    let (files, body) = filing();
    let mut v = storage(build.with_pack(files.clone(), body));
    v.install(&files);
    v.never_ask_for_reversible_work();
    v
}
fn vault() -> Vault {
    vault_with(Build::default())
}

// Long repeated blocks reward larger compression windows.
fn sequence(seed: u64) -> impl Iterator<Item = u64> {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    std::iter::repeat_with(move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state >> 24
    })
}

fn film(seed: u64) -> Vec<u8> {
    let block: Vec<_> = sequence(seed)
        .take(200 * KIB as usize)
        .map(|n| n as u8)
        .collect();
    block
        .into_iter()
        .cycle()
        .take(1536 * KIB as usize)
        .collect()
}

fn tale(n: u64, kib: usize) -> String {
    let letters: String = sequence(n % TWINS + 1)
        .take(kib * KIB as usize)
        .map(|n| char::from(b'a' + (n % 26) as u8))
        .collect();
    format!("{COMMON} tale{n} {letters}")
}

fn texts(v: &mut Vault, place: Place, count: u64) -> Vec<RowKey> {
    (0..count)
        .map(|n| v.keep_record(&tale(n, 6), place))
        .collect()
}

fn round(v: &mut Vault) {
    for ms in [HOUR, HOUR, 1000] {
        v.tick_after(ms);
    }
}

fn move_all(v: &mut Vault) {
    round(v);
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
}

fn kept(v: &mut Vault, hash: &BlobHash) -> (Vec<Pair>, u64) {
    v.file_kept(hash).expect("file is kept")
}

fn text(v: &mut Vault, key: &RowKey) -> (u64, Option<Pair>) {
    v.text_kept(key).expect("text is kept")
}

fn folder(v: &mut Vault, count: usize) -> FolderSeen {
    let seen = v.folder_seen();
    assert_eq!(seen.files_of_pieces().len(), count);
    assert!(seen.staged.is_empty() && seen.nothing_left_over());
    assert_eq!(seen.unpacked.unopened, 0);
    seen
}

fn change_tier(v: &mut Vault, name: &str, pairs: Vec<Pair>) {
    let mut tiers = Tiers::shipped();
    tiers
        .list
        .iter_mut()
        .find(|t| t.name == name)
        .unwrap()
        .pairs = pairs;
    v.put_setting(keys::TIERS, tiers.to_value());
}

fn pair(level: i32, piece: u64, one_unit: bool) -> Pair {
    Pair {
        packing: zstd(level, piece, one_unit),
        spot: Spot::Folder,
    }
}

fn two_pairs() -> Vec<Pair> {
    vec![pair(3, 128 * KIB, false), pair(9, MIB, false)]
}

fn opened(v: &mut Vault, key: &RowKey, place: Place) -> Vec<u8> {
    let seen: Option<SeenRow> = v.owner(READ_ROW, key, place);
    seen.unwrap().row.body
}

fn query(words: &str, limit: u32) -> SearchQuery {
    SearchQuery {
        words: Some(words.into()),
        vector: None,
        tables: vec![],
        limit,
        inside: vec![],
    }
}

type Hits = Vec<(RowKey, u32, Vec<u8>)>;

fn found(v: &mut Vault, words: &str, limit: u32, place: Place) -> Hits {
    let hits: Vec<SearchHit> = v.owner(SEARCH, &query(words, limit), place);
    hits.into_iter()
        .map(|h| (h.key, h.score.to_bits(), h.row.body))
        .collect()
}

#[test]
fn aging_a_file_replaces_its_pieces_once_and_preserves_every_byte() {
    let mut v = vault();
    let bytes = film(1);
    let (_, hash) = v.file("film", &bytes, log_place());
    let seen = v.folder_seen();
    assert_eq!(seen.staged, [hash.to_hex()]);
    assert!(seen.files_of_pieces().is_empty());
    let mut sizes = vec![];
    let mut files = vec![];
    for (age, tier) in [(0, WARM), (OLD, COOL)] {
        v.machine.later(age);
        round(&mut v);
        assert_eq!(v.tiers_last_refused(), None);
        let (pairs, size) = kept(&mut v, &hash);
        assert_eq!(pairs, at(tier));
        let seen = folder(&mut v, 1);
        assert_eq!(seen.large_bytes(&v.machine.data()), size);
        assert!(v.open_file("film", log_place()) == bytes);
        files.push(seen.files_of_pieces());
        sizes.push(size);
    }
    assert!(sizes[1] * 2 < sizes[0]);
    assert_ne!(files[0], files[1]);
    round(&mut v);
    assert_eq!(folder(&mut v, 1).files_of_pieces(), files[1]);
}

#[test]
fn owner_tiers_and_pins_survive_reopen() {
    let mut v = vault();
    let shelf = vec![pair(12, 256 * KIB, false)];
    let files = [
        ("shelved", 2, shelf.clone()),
        ("pinned", 3, at(WARM)),
        ("left", 4, at(COOL)),
    ]
    .map(|(name, seed, pairs)| {
        let bytes = film(seed);
        let (key, hash) = v.file(name, &bytes, log_place());
        (key, hash, name, bytes, pairs)
    });
    let mut tiers = Tiers::shipped();
    tiers.list.push(Tier {
        name: "shelf".into(),
        pairs: shelf,
    });
    v.put_setting(keys::TIERS, tiers.to_value());
    for (i, tier) in [(0, "shelf"), (1, WARM)] {
        pin(
            &mut v,
            PinOn::Thing(files[i].0.clone()),
            Rule::At(tier.into()),
        );
    }
    v.machine.later(OLD);
    for reopen in [false, true] {
        if reopen {
            v.reopen();
        }
        round(&mut v);
        assert_eq!(v.tiers_last_refused(), None);
        for (_, hash, name, bytes, pairs) in &files {
            assert_eq!(&kept(&mut v, hash).0, pairs);
            if reopen {
                assert!(&v.open_file(name, log_place()) == bytes);
            }
        }
    }
    folder(&mut v, 3);
}

#[test]
fn a_failed_policy_preserves_moved_and_staged_files_until_recovery() {
    let mut v = vault();
    let (moved, staged) = (film(5), film(6));
    let (_, a) = v.file("moved", &moved, log_place());
    round(&mut v);
    assert_eq!(kept(&mut v, &a).0, at(WARM));
    let (_, b) = v.file("staged", &staged, log_place());
    let state = |v: &mut Vault| {
        let files = v.folder_seen();
        assert!(files.nothing_left_over());
        (
            kept(v, &a),
            kept(v, &b),
            files.files_of_pieces(),
            files.staged,
        )
    };
    let before = state(&mut v);
    let check = |v: &mut Vault| {
        assert!(v.open_file("moved", log_place()) == moved);
        assert!(v.open_file("staged", log_place()) == staged);
    };
    for code in ["throw new Error('no tier today');", "while (true) {}"] {
        policy(&mut v, code, log_place());
        v.machine.later(OLD);
        round(&mut v);
        assert_eq!(v.tiers_last_refused().unwrap().word, words::POLICY_FAILED);
        assert_eq!(state(&mut v), before);
        check(&mut v);
    }
    let cool = "finish(JSON.stringify(JSON.parse(input).things.map(t=>[t.n,'cool'])))";
    policy(&mut v, cool, log_place());
    round(&mut v);
    assert_eq!(v.tiers_last_refused(), None);
    for hash in [a, b] {
        assert_eq!(kept(&mut v, &hash).0, at(COOL));
    }
    check(&mut v);
}

#[test]
fn only_a_read_by_an_act_resets_the_cooling_clock() {
    let mut v = vault();
    let (opened, left) = (film(10), film(11));
    let (_, a) = v.file("opened", &opened, log_place());
    let (_, b) = v.file("left", &left, log_place());
    for (days, tiers) in [(60, [WARM, WARM]), (31, [WARM, COOL]), (60, [COOL, COOL])] {
        v.machine.later(days * DAY);
        round(&mut v);
        assert_eq!(v.tiers_last_refused(), None);
        assert_eq!([a, b].map(|hash| kept(&mut v, &hash).0), tiers.map(at));
        if tiers == [WARM, WARM] {
            assert!(v.open_file("opened", log_place()) == opened);
        }
        if days == 31 {
            v.reopen();
        }
    }
    assert!(v.open_file("opened", log_place()) == opened);
    assert!(v.open_file("left", log_place()) == left);
}

fn interrupt_after_first(v: &mut Vault, files: [BlobHash; 2], destination: Vec<Pair>) {
    let moved = |v: &mut Vault| files.map(|hash| kept(v, &hash).0 == destination);
    assert_eq!(moved(v), [false, false]);
    v.machine.later(2 * HOUR);
    for _ in 0..256 {
        v.tick_of_steps(1000, 1);
        let [a, b] = moved(v);
        if a || b {
            assert_ne!(a, b);
            return;
        }
    }
    panic!("no tick reached the mover");
}

fn album(seed: u64) -> [Vec<u8>; 2] {
    let mut bytes = [film(seed), film(seed + 1)];
    bytes.sort_by_key(|b| BlobHash::of(b));
    bytes
}

#[test]
fn a_shared_rows_remaining_files_move_after_an_interruption_or_a_late_upload() {
    for (seed, late) in [(12, false), (14, true)] {
        let mut v = vault();
        let [first, second] = album(seed);
        let (_, a) = v.file("album", &first, log_place());
        let initial = if late {
            round(&mut v);
            assert_eq!(kept(&mut v, &a).0, at(WARM));
            folder(&mut v, 1).files_of_pieces()
        } else {
            vec![]
        };
        let (_, b) = v.file("album", &second, log_place());
        assert_ne!(kept(&mut v, &b).0, at(WARM));
        if !late {
            interrupt_after_first(&mut v, [a, b], at(WARM));
        }
        round(&mut v);
        assert_eq!(v.tiers_last_refused(), None);
        for (hash, bytes) in [(a, first), (b, second)] {
            assert_eq!(kept(&mut v, &hash).0, at(WARM));
            assert!(v.file_bytes(&hash) == Some(bytes));
        }
        let files = folder(&mut v, 2).files_of_pieces();
        assert!(initial.iter().all(|f| files.contains(f)));
    }
}

// Journal step 6 publishes the new list. Before that point, the old
// metadata must survive exactly, even for a sequence of interrupted moves.
#[test]
fn a_move_into_two_copies_stopped_at_any_step_still_has_all_it_had_before_the_switch() {
    for (seed, pairs) in [(7, at(COOL)), (42, two_pairs())] {
        let mut v = vault();
        let bytes = film(seed);
        let (_, hash) = v.file("film", &bytes, log_place());
        let keys = texts(&mut v, log_place(), 3);
        round(&mut v);
        assert_eq!(kept(&mut v, &hash).0, at(WARM));
        let now = Moment(v.now());
        v.close();
        let target = copies(&pairs);
        let packings: Vec<_> = target.iter().map(|copy| copy.packing).collect();
        for step in 1..=7 {
            let (store, mut w) = v.machine.closed_store_writing();
            w.compact().unwrap();
            let before = store.large_kept(&hash).unwrap();
            let rows: Vec<_> = keys
                .iter()
                .map(|key| store.snapshot().get(key).unwrap())
                .collect();
            let old: Vec<_> = keys
                .iter()
                .map(|key| store.text_kept(key).unwrap())
                .collect();
            assert!(old.iter().all(|t| t.away.is_none()));
            assert!(w.stop_after_compaction_step(step));
            assert!(w.move_large(&hash, &target, now).is_err());
            drop((store, w));

            let restart = || {
                let (store, w) = v.machine.closed_store_writing();
                assert!(store.blob(&hash).unwrap().as_deref() == Some(bytes.as_slice()));
                let after = store.large_kept(&hash).unwrap();
                if step < 6 {
                    assert_eq!(after, before);
                } else {
                    assert_eq!(
                        after.copies.iter().map(|c| c.pair).collect::<Vec<_>>(),
                        target
                    );
                }
                (store, w)
            };
            let (store, mut w) = restart();
            assert!(w.stop_after_compaction_step(step));
            let stopped = if packings.len() == 1 {
                w.move_texts(&keys, Some(packings[0]), now)
            } else {
                w.move_texts_to(&keys, &packings, now)
            };
            assert!(stopped.is_err());
            drop((store, w));

            let (store, mut w) = restart();
            for ((key, row), prior) in keys.iter().zip(rows).zip(old) {
                assert_eq!(store.snapshot().get(key), Some(row), "step {step}");
                let kept = store.text_kept(key).unwrap();
                if step < 6 {
                    assert_eq!(kept, prior);
                } else {
                    assert_eq!(
                        kept.copies.iter().map(|c| c.pair).collect::<Vec<_>>(),
                        target
                    );
                    assert_eq!(kept.files.len(), target.len());
                    assert_eq!(kept.away.unwrap().pair, target[0]);
                }
            }
            assert_eq!(store.unread_since(0), None);
            if step >= 6 {
                w.move_large(&hash, &copies(&at(WARM)), now).unwrap();
                assert_eq!(w.move_texts(&keys, None, now).unwrap().moved, 3);
            }
            drop((store, w));
            let seen = v.machine.folder_seen();
            assert_eq!(seen.files_of_pieces().len(), 1);
            assert!(seen.staged.is_empty() && seen.nothing_left_over());
        }
        v.reopen();
        assert_eq!(kept(&mut v, &hash).0, at(WARM));
        assert!(v.open_file("film", log_place()) == bytes);
        for key in keys {
            assert_eq!(text(&mut v, &key).1, None);
        }
    }
}

// Piece A2. Capture complete bodies and hit scores before changing packing.
struct Bodies {
    keys: Vec<RowKey>,
    bytes: Vec<Vec<u8>>,
    place: Place,
}
impl Bodies {
    fn new(v: &mut Vault, place: Place, n: u64) -> Self {
        let keys = texts(v, place, n);
        let bytes = keys.iter().map(|key| opened(v, key, place)).collect();
        Self { keys, bytes, place }
    }
    fn check(&self, v: &mut Vault) {
        for (key, bytes) in self.keys.iter().zip(&self.bytes) {
            assert_eq!(&opened(v, key, self.place), bytes);
        }
    }
    fn unit(&self, v: &mut Vault) -> CopySeen {
        let unit = v.text_copies(&self.keys[0]);
        assert_eq!(unit.len(), 1);
        assert!(unit[0].pair.packing.one_unit);
        for key in &self.keys {
            assert_eq!(v.text_copies(key), unit);
        }
        unit.into_iter().next().unwrap()
    }
}

fn flush(v: &mut Vault) {
    v.memory_of(Some(1));
    v.memory_of(None);
}

#[test]
fn cooled_text_uses_less_disk_and_preserves_hits_and_scores() {
    let mut v = vault();
    let place = log_place();
    let keys: Vec<_> = (0..2 * TWINS)
        .map(|n| v.keep_record(&tale(n, 5), place))
        .collect();
    let sample = |v: &mut Vault| [COMMON, "tale7"].map(|word| found(v, word, 100, place));
    let before = sample(&mut v);
    assert_eq!((before[0].len(), before[1].len()), (keys.len(), 1));
    v.put_setting(Name::new("store.compaction_threshold_bytes"), Value::Int(1));
    v.ticks(8);
    let check = |v: &mut Vault, expected: Option<Pair>| {
        v.round_of_texts();
        assert_eq!(v.tiers_last_refused(), None);
        for key in &keys {
            let (size, pair) = text(v, key);
            assert!(size > 5 * KIB);
            assert_eq!(pair, expected);
        }
    };
    check(&mut v, None);
    v.machine.later(OLD);
    check(&mut v, Some(at(COOL)[0]));
    let cool = v.folder_seen().rows_bytes();
    flush(&mut v);
    assert_eq!(sample(&mut v), before);
    let row: Option<SeenRow> = v.owner(READ_ROW, &keys[0], place);
    pin(
        &mut v,
        PinOn::Kind(row.unwrap().row.kind),
        Rule::At(WARM.into()),
    );
    check(&mut v, None);
    assert!(cool < v.folder_seen().rows_bytes());
    flush(&mut v);
    assert_eq!(sample(&mut v), before);
}

#[test]
fn text_packing_and_small_body_threshold_survive_reopen() {
    let mut v = vault();
    let place = log_place();
    let bodies = Bodies::new(&mut v, place, 3);
    let [threshold, below] = [2, 1].map(|size| v.keep_record(&tale(size as u64 + 10, size), place));
    let bytes = text(&mut v, &threshold).0;
    v.put_setting(keys::SMALLEST_BYTES, Value::Int(bytes as i64));
    let small = |v: &mut Vault| [&threshold, &below].map(|key| opened(v, key, place));
    let before = small(&mut v);
    v.machine.later(OLD);
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    let cool = pair(9, MIB, false);
    assert_eq!(Tiers::shipped().at(&[cool], false).as_deref(), Some(COOL));
    assert_eq!(text(&mut v, &threshold), (bytes, None));
    assert_eq!(text(&mut v, &below).1, None);
    for reopen in [false, true] {
        if reopen {
            v.reopen();
        }
        for (key, body) in bodies.keys.iter().zip(&bodies.bytes) {
            assert_eq!(text(&mut v, key), (body.len() as u64, Some(cool)));
        }
        bodies.check(&mut v);
    }
    pin(&mut v, PinOn::Thing(below.clone()), Rule::At(COOL.into()));
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    assert_eq!(text(&mut v, &below).1, Some(cool));
    assert_eq!(text(&mut v, &threshold), (bytes, None));
    assert_eq!(small(&mut v), before);
}

fn pack_separately(v: &mut Vault, keys: &[RowKey]) {
    let packing = pair(9, 4 * KIB, false);
    change_tier(v, COOL, vec![packing]);
    let row: Option<SeenRow> = v.owner(READ_ROW, &keys[0], log_place());
    pin(v, PinOn::Kind(row.unwrap().row.kind), Rule::At(COOL.into()));
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    for key in keys {
        assert_eq!(text(v, key).1, Some(packing));
    }
}

fn disk_reads(v: &mut Vault, operation: impl FnOnce(&mut Vault)) -> (u64, u64) {
    flush(v);
    let (pieces, asks) = v.body_pieces_asked();
    operation(v);
    let (new_pieces, new_asks) = v.body_pieces_asked();
    (new_pieces - pieces, new_asks - asks)
}

#[test]
fn search_batches_bodies_eight_at_a_time_across_the_sixty_four_hit_boundary() {
    for (n, limits) in [(24, &[24][..]), (160, &[80, 400][..])] {
        let mut v = vault();
        let keys = texts(&mut v, log_place(), n);
        let samples: Vec<_> = limits
            .iter()
            .map(|&limit| found(&mut v, COMMON, limit, log_place()))
            .collect();
        pack_separately(&mut v, &keys);
        v.reopen();
        for (&limit, expected) in limits.iter().zip(samples) {
            assert_eq!(expected.len() as u64, n.min(limit as u64));
            let reads = disk_reads(&mut v, |v| {
                assert_eq!(found(v, COMMON, limit, log_place()), expected)
            });
            let hits = expected.len() as u64;
            assert_eq!(reads, (hits, hits.div_ceil(8)));
        }
    }
}

fn seek(limit: u32, by_vector: bool, hit_by_hit: bool) -> Seek {
    Seek {
        words: COMMON.into(),
        tables: vec![TABLE_RECORD],
        limit,
        by_vector,
        hit_by_hit,
    }
}

#[test]
fn core_and_pack_readers_prefetch_the_same_eighty_hits() {
    let (decl, body) = seeking();
    let mut v = vault_with(Build::default().with_pack(decl.clone(), body));
    v.install(&decl);
    let keys = texts(&mut v, log_place(), 80);
    pack_separately(&mut v, &keys);
    let keys: BTreeSet<_> = keys.into_iter().collect();
    v.reopen();
    for vector in [false, true] {
        for mode in [None, Some(false), Some(true)] {
            let (pieces, asks) = disk_reads(&mut v, |v| {
                let rows: Vec<RowKey> = if let Some(each) = mode {
                    v.owner(SEEK, &seek(80, vector, each), log_place())
                } else {
                    let mut q = query(COMMON, 80);
                    q.tables = vec![TABLE_RECORD];
                    q.vector = vector.then(|| vec![1.0]);
                    let hits: Vec<SearchHit> = v.owner(SEARCH, &q, log_place());
                    hits.into_iter().map(|hit| hit.key).collect()
                };
                assert_eq!(rows.len(), keys.len());
                assert_eq!(rows.into_iter().collect::<BTreeSet<_>>(), keys);
            });
            assert_eq!(pieces, 80);
            assert!(asks <= 11, "vector={vector}, each={mode:?}: {asks}");
        }
    }
}

#[test]
fn a_deadline_on_the_last_hit_leaves_the_result_whole() {
    let clock = MovedByHand::default();
    let steady = Arc::new(clock.clone());
    let (decl, body) = seeking();
    let build = Build::default()
        .with_pack(decl.clone(), body.handling(move || clock.later(1)))
        .opening_with(move |opening| opening.ports.steady = Some(steady.clone()));
    let mut v = vault_with(build);
    v.install(&decl);
    for n in 0..128 {
        v.keep_record(&format!("{COMMON} tale{n}"), log_place());
    }
    for (limit, hits, mid) in [(40, 40, 30), (0, 128, 70)] {
        let mut read = |deadline_ms| {
            let frame = ActInput {
                args: postcard::to_allocvec(&seek(limit, false, true)).unwrap(),
                deadline_ms,
                ..Default::default()
            };
            let (bytes, receipt) = done(v.owner_frame(SEEK, frame, log_place()), &SEEK);
            let rows: Vec<RowKey> = decode(&bytes);
            (rows, receipt.partial)
        };
        let (whole, partial) = read(None);
        assert!(!partial);
        assert_eq!(whole.len(), hits);
        for ms in [mid, 63, 64, 65, hits, hits + 1] {
            let (prefix, partial) = read(Some(ms as u64));
            assert_eq!(prefix, whole[..ms.min(hits)]);
            assert_eq!(partial, ms < hits, "limit={limit}, ms={ms}");
        }
    }
}
const LETS_GO_OF_THE_WORDS: &str = "const asked = JSON.parse(input); \
    const full = asked.spaces.some((space) => space.place === 'memory' && space.size > 0); \
    const words = asked.things.filter((thing) => thing.kind.startsWith('memory.index.words')); \
    finish(JSON.stringify(words.map((thing) => [thing.n, full ? 'warm' : 'hot'])));";

fn vault_of_words() -> Vault {
    let mut v = vault();
    for n in 0..300 {
        v.keep_record(&format!("marshwren lantern tale{n}"), log_place());
    }
    let on = PinOn::Kind(Name::new("memory.index.words"));
    let dropped: PinDropped = v.owner(verbs::PIN_DROP, &on, log_place());
    assert!(dropped.shipped);
    v.put_setting(keys::SMALLEST_BYTES, Value::Int(1));
    policy(&mut v, LETS_GO_OF_THE_WORDS, log_place());
    v
}
fn drop_index(v: &mut Vault) {
    v.memory_of(Some(256 * KIB));
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    assert!(!v.word_index_here());
}

fn being_made(v: &mut Vault, word: &str) {
    let error = refused(v.owner_answer(SEARCH, &query(word, 400), log_place()));
    assert_eq!(
        error.word,
        core_pack_api::rows::store::words::WORD_INDEX_BEING_MADE
    );
}

fn index_answers(v: &mut Vault, limit: u32) -> [Hits; 3] {
    let samples =
        ["marshwren", "tale123", "nightjar"].map(|word| found(v, word, limit, log_place()));
    assert_eq!(
        samples.each_ref().map(Vec::len),
        [300.min(limit as usize), 1, 0]
    );
    samples
}

#[test]
fn word_search_without_an_index_respects_the_scan_bound() {
    let mut v = vault_of_words();
    let top = index_answers(&mut v, 10);
    let all = index_answers(&mut v, 400);
    v.round_of_texts();
    assert!(v.word_index_here());
    drop_index(&mut v);
    let moves = v.word_index_moves();
    for _ in 0..3 {
        assert_eq!(index_answers(&mut v, 10), top);
        assert_eq!(index_answers(&mut v, 400), all);
        v.tick_after(1000);
    }
    v.round_of_texts();
    assert!(!v.word_index_here());
    assert_eq!(v.word_index_moves(), moves);
    assert_eq!(v.let_go_of_word_index(100), 0);
    for word in ["marshwren", "tale123", "nightjar"] {
        being_made(&mut v, word);
    }
    assert!(!v.word_index_here());
    v.let_go_of_word_index(1000);
    assert_eq!(index_answers(&mut v, 400), all);
    v.memory_of(None);
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    assert!(v.word_index_here());
    assert_eq!(index_answers(&mut v, 10), top);
    assert_eq!(index_answers(&mut v, 400), all);
}

#[test]
fn scans_and_rebuilding_include_writes_made_without_an_index() {
    let mut v = vault_of_words();
    let before = found(&mut v, "marshwren", 400, log_place());
    assert_eq!(before.len(), 300);
    drop_index(&mut v);
    let late = v.keep_record("marshwren lantern latecomer", log_place());
    for (word, count) in [("marshwren", 301), ("latecomer", 1)] {
        match v.owner_answer(SEARCH, &query(word, 400), log_place()) {
            CallAnswer::Refused { refusal, .. } => assert_eq!(
                refusal.word,
                core_pack_api::rows::store::words::WORD_INDEX_BEING_MADE
            ),
            answer => {
                let hits: Vec<SearchHit> = decode(&done(answer, &SEARCH).0);
                assert_eq!(hits.len(), count);
                assert!(hits.iter().any(|h| h.key == late));
            }
        }
    }
    assert!(!v.word_index_here());
    v.memory_of(None);
    v.round_of_texts();
    assert!(v.word_index_here());
    let after = found(&mut v, "marshwren", 400, log_place());
    assert_eq!(after.len(), 301);
    for (key, _, body) in before {
        assert!(after.iter().any(|(k, _, b)| *k == key && *b == body));
    }
    assert_eq!(found(&mut v, "latecomer", 400, log_place())[0].0, late);
}

#[test]
fn a_refused_query_rebuilds_in_memory_on_the_next_tick_even_without_the_filler() {
    enum Policy {
        DropIndex,
        NoMoves,
        Removed,
    }
    for policy in [Policy::DropIndex, Policy::NoMoves, Policy::Removed] {
        let mut v = vault_of_words();
        let empty = v.keep_record("finish(JSON.stringify([]));", log_place());
        let before = index_answers(&mut v, 400);
        drop_index(&mut v);
        assert_eq!(v.let_go_of_word_index(100), 0);
        let moves = v.word_index_moves();
        for _ in 0..8 {
            v.tick_after(1000);
        }
        v.round_of_texts();
        assert_eq!(v.tiers_last_refused(), None);
        assert!(!v.word_index_here());
        assert_eq!(v.word_index_moves(), moves);
        match policy {
            Policy::Removed => {
                v.remove_pack(&pack_storage_tiers::PACK);
            }
            Policy::NoMoves => {
                let record = Id::from_stored(&empty.key).unwrap();
                v.put_setting(keys::POLICY, Value::Text(record.to_hex()));
            }
            Policy::DropIndex => {}
        }
        v.ticks(8);
        let rounds = v.host().gate().text_rounds();
        being_made(&mut v, "marshwren");
        assert!(!v.word_index_here());
        let commit = v.host().gate().seq();
        let files = v.files_now();
        v.tick_after(1000);
        assert!(v.word_index_here());
        assert_eq!(v.host().gate().text_rounds(), rounds);
        assert_eq!(v.word_index_moves(), (moves.0, moves.1 + 1));
        assert_eq!(v.host().gate().seq(), commit);
        assert!(files == v.files_now());
        assert_eq!(index_answers(&mut v, 400), before);
    }
}

#[test]
fn a_policy_that_drops_the_word_index_rebuilds_at_most_once_per_round() {
    let mut v = vault_of_words();
    let before = index_answers(&mut v, 400);
    let (dropped, made) = v.word_index_moves();
    for i in 1..=3 {
        drop_index(&mut v);
        assert_eq!(v.word_index_moves(), (dropped + i, made + i - 1));
        assert_eq!(v.let_go_of_word_index(100), 0);
        being_made(&mut v, "marshwren");
        v.tick_after(1000);
        for _ in 0..3 {
            assert!(v.word_index_here());
            assert_eq!(v.word_index_moves(), (dropped + i, made + i));
            assert_eq!(index_answers(&mut v, 400), before);
            v.tick_after(1000);
        }
        assert!(v.word_index_here());
        assert_eq!(v.word_index_moves(), (dropped + i, made + i));
    }
}

// Piece A3. A pinned file and four records share the same placement policy.
struct Samples {
    film: RowKey,
    hash: BlobHash,
    bytes: Vec<u8>,
    rows: Bodies,
}

impl Samples {
    fn pinned(v: &mut Vault, seed: u64) -> Self {
        let bytes = film(seed);
        let (film, hash) = v.file("film", &bytes, log_place());
        let rows = Bodies::new(v, log_place(), 4);
        for key in std::iter::once(&film).chain(&rows.keys) {
            pin(v, PinOn::Thing(key.clone()), Rule::At(COOL.into()));
        }
        Self {
            film,
            hash,
            bytes,
            rows,
        }
    }

    fn check(&self, v: &mut Vault) {
        assert!(v.open_file("film", log_place()) == self.bytes);
        self.rows.check(v);
    }

    fn copies(&self, v: &mut Vault) -> [Vec<CopySeen>; 2] {
        [v.file_copies(&self.hash), v.text_copies(&self.rows.keys[0])]
    }

    fn files(&self, v: &mut Vault) -> [Vec<String>; 2] {
        self.copies(v).map(|copies| files(&copies))
    }

    fn last_use(&self, v: &mut Vault) -> [Option<Moment>; 2] {
        [v.last_use_of(&self.film), v.last_use_of(&self.rows.keys[0])]
    }
}

fn mirrored(seed: u64) -> (Vault, Samples) {
    let mut v = vault();
    let samples = Samples::pinned(&mut v, seed);
    change_tier(&mut v, COOL, two_pairs());
    move_all(&mut v);
    assert_eq!(kept(&mut v, &samples.hash).0, two_pairs());
    (v, samples)
}

fn files(copies: &[CopySeen]) -> Vec<String> {
    copies
        .iter()
        .map(|c| c.file.clone().expect("copy in folder"))
        .collect()
}

fn check_copies(copies: &[CopySeen], missing: [bool; 2]) {
    assert_eq!(
        copies.iter().map(|c| c.pair).collect::<Vec<_>>(),
        two_pairs()
    );
    assert_eq!(
        copies.iter().map(|c| c.missing).collect::<Vec<_>>(),
        missing
    );
}

#[test]
fn a_tier_of_two_pairs_keeps_two_good_copies_of_each_thing() {
    let mut v = vault();
    let s = Samples::pinned(&mut v, 41);
    move_all(&mut v);
    assert_eq!(kept(&mut v, &s.hash).0, at(COOL));
    let size = |v: &mut Vault| (kept(v, &s.hash).1, v.folder_seen().rows_bytes());
    let one = size(&mut v);
    change_tier(&mut v, COOL, two_pairs());
    move_all(&mut v);
    let copies = s.copies(&mut v);
    for set in &copies {
        check_copies(set, [false, false]);
        assert!(set.iter().all(|c| c.last_read_good > 0));
        assert_ne!(set[0].file, set[1].file);
    }
    for key in &s.rows.keys {
        assert_eq!(v.text_copies(key), copies[1]);
    }
    let names = s.files(&mut v);
    let two = size(&mut v);
    assert!(two.0 > one.0 && two.1 > one.1);
    for i in 0..2 {
        v.close();
        for pair in &names {
            v.machine.set_aside(&pair[i]);
        }
        v.reopen();
        s.check(&mut v);
        v.close();
        for pair in &names {
            v.machine.put_back(&pair[i]);
        }
        v.reopen();
    }
    assert_eq!(s.files(&mut v), names);
    folder(&mut v, 2);
}

#[test]
fn one_byte_changed_in_the_first_copy_opens_the_thing_from_the_second() {
    let (mut v, s) = mirrored(43);
    let before = found(&mut v, COMMON, 10, log_place());
    assert_eq!(before.len(), s.rows.keys.len());
    let names = s.files(&mut v);
    v.close();
    for pair in &names {
        v.machine.change_one_byte_of(&pair[0]);
    }
    v.reopen();
    s.check(&mut v);
    assert_eq!(found(&mut v, COMMON, 10, log_place()), before);
    assert_eq!(s.files(&mut v), names);
    check_copies(&v.file_copies(&s.hash), [true, false]);
    for key in &s.rows.keys {
        let copies = v.text_copies(key);
        check_copies(&copies, [true, false]);
        assert_eq!(files(&copies), names[1]);
    }
    v.close();
    let seen = v.machine.folder_seen();
    for file in names.iter().flatten() {
        assert!(seen.names.contains(file));
    }
    assert!(seen.nothing_left_over());
}

#[test]
fn a_copy_that_does_not_open_counts_as_missing_and_the_mover_writes_it_again_and_removes_nothing() {
    let (mut v, s) = mirrored(44);
    let before = found(&mut v, COMMON, 10, log_place());
    let [film, text] = s.files(&mut v);
    v.close();
    v.machine.take_away(&film[0]);
    v.machine.change_one_byte_of(&text[0]);
    v.reopen();
    s.check(&mut v);
    assert_eq!(s.files(&mut v), [film, text]);
    for set in s.copies(&mut v) {
        check_copies(&set, [true, false]);
    }
    move_all(&mut v);
    check_copies(&v.file_copies(&s.hash), [false, false]);
    for key in &s.rows.keys {
        check_copies(&v.text_copies(key), [false, false]);
    }
    s.check(&mut v);
    assert_eq!(found(&mut v, COMMON, 10, log_place()), before);
    folder(&mut v, 2);
    let names = s.files(&mut v);
    v.close();
    for pair in names {
        v.machine.set_aside(&pair[1]);
    }
    v.reopen();
    s.check(&mut v);
}

#[test]
fn each_copy_keeps_when_it_was_last_read_good_and_a_check_of_a_copy_is_no_use() {
    let mut v = vault();
    let s = Samples::pinned(&mut v, 45);
    change_tier(&mut v, COOL, two_pairs());
    let used = s.last_use(&mut v);
    v.machine.later(DAY);
    move_all(&mut v);
    let moved = s.copies(&mut v);
    for set in &moved {
        assert_eq!(set.len(), 2);
        assert!(set.iter().all(|c| c.last_read_good > 0));
    }
    assert_eq!(s.last_use(&mut v), used);
    v.machine.later(3 * DAY);
    let at = v.now();
    assert!(v.open_file("film", log_place()) == s.bytes);
    assert_eq!(
        opened(&mut v, &s.rows.keys[0], log_place()),
        s.rows.bytes[0]
    );
    let read = s.copies(&mut v);
    for (before, after) in moved.iter().zip(&read) {
        assert!(after[0].last_read_good >= at);
        assert_eq!(after[1], before[1]);
    }
    let used = s.last_use(&mut v);
    assert!(used.iter().all(|t| t.is_some_and(|m| m.0 >= at)));
    v.reopen();
    assert_eq!(s.copies(&mut v), read);
    v.tick_after(DAY);
    let checked_at = v.now();
    assert!(v.file_bytes(&s.hash).as_deref() == Some(s.bytes.as_slice()));
    let checked = v.file_copies(&s.hash);
    assert!(checked[0].last_read_good >= checked_at);
    assert_eq!(checked[1], moved[0][1]);
    assert_eq!(v.last_use_of(&s.film), used[0]);
    assert_eq!(BlobHash::of(&s.bytes), s.hash);
}

fn erase_file(v: &mut Vault, key: RowKey, hash: BlobHash, needle: &[u8]) {
    v.close();
    let (store, mut writer) = v.machine.closed_store_writing();
    let since = store.snapshot().seq();
    writer
        .apply(Change {
            expects: vec![],
            ops: vec![Op::Delete { key }],
        })
        .unwrap();
    writer.compact_erasing(since).unwrap();
    assert_eq!(store.blob(&hash).unwrap(), None);
    assert_eq!(store.large_kept(&hash), None);
    drop((store, writer));
    let disk = v.machine.folder_seen();
    assert!(disk.staged.is_empty() && disk.nothing_left_over());
    assert!(!disk.unpacked.holds(needle));
    v.reopen();
    assert_eq!(v.file_kept(&hash), None);
}

fn needle(text: &str) -> &[u8] {
    &text.as_bytes()[KIB as usize..][..64]
}

#[test]
fn an_erase_takes_every_copy() {
    for pairs in [at(COOL), two_pairs()] {
        let mut v = vault();
        let (bytes, other) = (film(8), film(9));
        let (file, hash) = v.file("film", &bytes, log_place());
        let (other_key, spare) = v.file("other", &other, log_place());
        let [a, b] = [1, 2].map(|n| tale(n, 6));
        let first = v.keep_record(&a, log_place());
        let second = v.keep_record(&b, log_place());
        let body = opened(&mut v, &second, log_place());
        change_tier(&mut v, COOL, pairs.clone());
        v.machine.later(OLD);
        move_all(&mut v);
        for h in [hash, spare] {
            assert_eq!(kept(&mut v, &h).0, pairs);
        }
        let check = |v: &mut Vault, k: &RowKey| {
            let copies = v.text_copies(k);
            assert_eq!(copies.iter().map(|c| c.pair).collect::<Vec<_>>(), pairs);
            assert!(copies.iter().all(|c| !c.missing));
        };
        check(&mut v, &first);
        check(&mut v, &second);
        let needles = [needle(&a), needle(&b), &bytes[..64], &other[..64]];
        let present = |v: &mut Vault, n| {
            let seen = folder(v, n);
            needles.map(|slice| seen.unpacked.holds(slice))
        };
        assert_eq!(present(&mut v, 2 * pairs.len()), [true; 4]);
        v.erase(&first, log_place());
        assert_eq!(v.text_kept(&first), None);
        assert!(found(&mut v, "tale1", 10, log_place()).is_empty());
        assert_eq!(present(&mut v, 2 * pairs.len()), [false, true, true, true]);
        check(&mut v, &second);
        assert_eq!(opened(&mut v, &second, log_place()), body);
        erase_file(&mut v, file, hash, &bytes[..64]);
        assert_eq!(present(&mut v, pairs.len()), [false, true, false, true]);
        assert!(v.open_file("other", log_place()) == other);
        erase_file(&mut v, other_key, spare, &other[..64]);
        assert_eq!(present(&mut v, 0), [false, true, false, false]);
        assert_eq!(opened(&mut v, &second, log_place()), body);
    }
}

#[test]
fn an_owners_change_of_a_tier_is_carried_out_in_the_background_and_no_answer_changes_meanwhile() {
    let mut v = vault();
    let s = Samples::pinned(&mut v, 47);
    let other = film(48);
    let (key, hash) = v.file("other", &other, log_place());
    pin(&mut v, PinOn::Thing(key), Rule::At(COOL.into()));
    let hashes = [s.hash, hash];
    move_all(&mut v);
    for hash in hashes {
        assert_eq!(kept(&mut v, &hash).0, at(COOL));
    }
    let query = |v: &mut Vault| [COMMON, "tale2"].map(|w| found(v, w, 10, log_place()));
    let before = query(&mut v);
    let check = |v: &mut Vault| {
        s.check(v);
        assert!(v.open_file("other", log_place()) == other);
        assert_eq!(query(v), before);
    };
    change_tier(&mut v, COOL, two_pairs());
    for hash in hashes {
        assert_eq!(kept(&mut v, &hash).0, at(COOL));
    }
    for key in &s.rows.keys {
        assert_eq!(text(&mut v, key).1, Some(at(COOL)[0]));
    }
    check(&mut v);
    interrupt_after_first(&mut v, hashes, two_pairs());
    check(&mut v);
    move_all(&mut v);
    for hash in hashes {
        assert_eq!(kept(&mut v, &hash).0, two_pairs());
    }
    for key in &s.rows.keys {
        check_copies(&v.text_copies(key), [false, false]);
    }
    check(&mut v);
    v.reopen();
    check(&mut v);
    assert!(v.folder_seen().nothing_left_over());
}

#[test]
fn taking_out_every_shipped_pin_changes_no_answer() {
    let (mut v, s) = mirrored(49);
    let state = |v: &mut Vault| {
        let hits = [COMMON, "tale1"].map(|word| found(v, word, 10, log_place()));
        let rows: Vec<_> = s.rows.keys.iter().map(|key| text(v, key)).collect();
        (kept(v, &s.hash), rows, hits)
    };
    let before = state(&mut v);
    let shipped = pack_storage_tiers::pins::shipped();
    assert!(!shipped.is_empty());
    for pin in shipped {
        let drop: PinDropped = v.owner(verbs::PIN_DROP, &pin.on, log_place());
        assert!(drop.shipped);
        assert_eq!(drop.was, pin.rule);
    }
    move_all(&mut v);
    for _ in 0..2 {
        assert_eq!(state(&mut v), before);
        s.check(&mut v);
        v.reopen();
    }
}

fn garden(v: &mut Vault) -> (Place, Id) {
    let place = v.start_project("garden", log_place().world);
    let Axis::One(project) = place.project else {
        panic!("not a project")
    };
    (place, project)
}

#[test]
fn a_project_pinned_cold_becomes_one_unit_hardest_packed_and_search_finds_its_things_as_before() {
    let mut v = vault();
    let (place, project) = garden(&mut v);
    let rows = Bodies::new(&mut v, place, 6);
    let outside = v.keep_record(&tale(9, 6), log_place());
    let bytes = film(50);
    let (_, hash) = v.file("film", &bytes, place);
    let query = |v: &mut Vault| [COMMON, "tale3"].map(|w| found(v, w, 20, place));
    let before = query(&mut v);
    assert!(before[0].len() >= rows.keys.len());
    assert_eq!(before[1].len(), 1);
    pin(&mut v, PinOn::Project(project), Rule::At(COLD.into()));
    move_all(&mut v);
    let unit = rows.unit(&mut v);
    assert_eq!(unit.pair, at(COLD)[0]);
    let levels = Tiers::shipped()
        .list
        .into_iter()
        .flat_map(|tier| tier.pairs);
    assert_eq!(
        Some(unit.pair.packing.level),
        levels.map(|p| p.packing.level).max()
    );
    assert!(v.text_copies(&outside).is_empty());
    assert_eq!(kept(&mut v, &hash).0, at(COLD));
    flush(&mut v);
    assert_eq!(query(&mut v), before);
    rows.check(&mut v);
    assert!(v.open_file("film", place) == bytes);
    let late = v.keep_record(&tale(7, 6), place);
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    let unit = files(&v.text_copies(&late));
    assert_eq!(unit.len(), 1);
    for key in &rows.keys {
        assert_eq!(files(&v.text_copies(key)), unit);
    }
    v.round_of_texts();
    assert_eq!(files(&v.text_copies(&late)), unit);
    rows.check(&mut v);
    folder(&mut v, 1);
}

#[test]
fn the_first_thing_opened_of_a_cold_unit_comes_at_once_and_the_whole_unit_wakes() {
    let mut v = vault();
    change_tier(&mut v, COLD, vec![pair(19, 4 * KIB, true)]);
    let (place, project) = garden(&mut v);
    let rows = Bodies::new(&mut v, place, 24);
    pin(&mut v, PinOn::Project(project), Rule::At(COLD.into()));
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    rows.unit(&mut v);
    v.reopen();
    flush(&mut v);
    let asleep = v.body_pieces_asked().0;
    assert_eq!(opened(&mut v, &rows.keys[5], place), rows.bytes[5]);
    let first = v.body_pieces_asked().0;
    assert_eq!(first - asleep, 1);
    v.tick_after(1000);
    let awake = v.body_pieces_asked().0;
    assert!(awake - first >= 20);
    rows.check(&mut v);
    assert_eq!(v.body_pieces_asked().0, awake);
}

#[test]
fn a_thing_erased_while_cool_or_cold_is_in_no_file_of_the_folder_and_a_sleeping_units_erase_reaches_it()
 {
    let mut v = vault();
    let (place, project) = garden(&mut v);
    let texts = [1, 2, 3].map(|n| tale(n, 6));
    let cool = v.keep_record(&texts[0], log_place());
    let cold = v.keep_record(&texts[1], place);
    let stays = v.keep_record(&texts[2], place);
    let body = opened(&mut v, &stays, place);
    pin(&mut v, PinOn::Thing(cool.clone()), Rule::At(COOL.into()));
    pin(&mut v, PinOn::Project(project), Rule::At(COLD.into()));
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    assert_eq!(text(&mut v, &cool).1, Some(at(COOL)[0]));
    let unit = v.text_copies(&cold);
    assert_eq!(unit.len(), 1);
    assert!(unit[0].pair.packing.one_unit);
    assert_eq!(v.text_copies(&stays), unit);
    let present = |v: &mut Vault| {
        let seen = folder(v, 0);
        texts.each_ref().map(|t| seen.unpacked.holds(needle(t)))
    };
    assert_eq!(present(&mut v), [true; 3]);
    v.erase(&cool, log_place());
    v.erase(&cold, place);
    for key in [cool, cold] {
        assert_eq!(v.text_kept(&key), None);
    }
    assert_eq!(present(&mut v), [false, false, true]);
    let left = v.text_copies(&stays);
    assert_eq!(left.len(), 1);
    assert!(left[0].pair.packing.one_unit && !left[0].missing);
    assert_eq!(opened(&mut v, &stays, place), body);
}

// Keep the second copy out of reach to prove the replacement can stand alone.
fn repaired(v: &mut Vault, copies: &[CopySeen], old: &str) {
    check_copies(copies, [false, false]);
    let names = files(copies);
    assert!(!names.iter().any(|file| file == old));
    v.close();
    v.machine.set_aside(&names[1]);
    v.reopen();
}

#[test]
fn a_missing_copy_of_the_first_of_two_files_of_a_row_is_written_again() {
    let mut v = vault();
    let [first, second] = album(61);
    let (_, b) = v.file("album", &second, log_place());
    let (album, a) = v.file("album", &first, log_place());
    pin(&mut v, PinOn::Thing(album), Rule::At(COOL.into()));
    change_tier(&mut v, COOL, two_pairs());
    round(&mut v);
    assert_eq!(v.tiers_last_refused(), None);
    for hash in [a, b] {
        assert_eq!(kept(&mut v, &hash).0, two_pairs());
    }
    let [damaged, spare] = [a, b].map(|h| files(&v.file_copies(&h)));
    v.close();
    v.machine.change_one_byte_of(&damaged[0]);
    v.reopen();
    assert!(v.open_file("album", log_place()) == first);
    check_copies(&v.file_copies(&a), [true, false]);
    check_copies(&v.file_copies(&b), [false, false]);
    round(&mut v);
    assert_eq!(v.tiers_last_refused(), None);
    check_copies(&v.file_copies(&b), [false, false]);
    assert_eq!(files(&v.file_copies(&b)), spare);
    assert!(v.open_file("album", log_place()) == first);
    assert!(v.file_bytes(&b) == Some(second));
    folder(&mut v, 4);
    let copies = v.file_copies(&a);
    repaired(&mut v, &copies, &damaged[0]);
    assert!(v.open_file("album", log_place()) == first);
}

#[test]
fn a_thing_the_policy_cooled_with_no_pin_gets_its_missing_copy_back() {
    let mut v = vault();
    let bytes = film(63);
    let (_, hash) = v.file("film", &bytes, log_place());
    change_tier(&mut v, COOL, two_pairs());
    v.machine.later(OLD);
    round(&mut v);
    assert_eq!(v.tiers_last_refused(), None);
    assert_eq!(kept(&mut v, &hash).0, two_pairs());
    let names = files(&v.file_copies(&hash));
    v.close();
    v.machine.change_one_byte_of(&names[0]);
    v.reopen();
    assert!(v.open_file("film", log_place()) == bytes);
    check_copies(&v.file_copies(&hash), [true, false]);
    for ms in [HOUR, HOUR, 1000] {
        v.tick_after(ms);
        assert_eq!(kept(&mut v, &hash).0, two_pairs());
    }
    assert_eq!(v.tiers_last_refused(), None);
    let copies = v.file_copies(&hash);
    assert!(v.open_file("film", log_place()) == bytes);
    folder(&mut v, 2);
    repaired(&mut v, &copies, &names[0]);
    assert!(v.open_file("film", log_place()) == bytes);
}

#[test]
fn a_missing_body_copy_is_written_again_as_a_large_files_is() {
    let mut v = vault();
    let rows = Bodies::new(&mut v, log_place(), 4);
    change_tier(&mut v, COOL, two_pairs());
    v.machine.later(OLD);
    let check = |v: &mut Vault| {
        v.round_of_texts();
        assert_eq!(v.tiers_last_refused(), None);
        for key in &rows.keys {
            check_copies(&v.text_copies(key), [false, false]);
        }
    };
    check(&mut v);
    let names = files(&v.text_copies(&rows.keys[0]));
    v.close();
    v.machine.take_away(&names[0]);
    v.reopen();
    rows.check(&mut v);
    for key in &rows.keys {
        check_copies(&v.text_copies(key), [true, false]);
    }
    check(&mut v);
    folder(&mut v, 0);
    let copies = v.text_copies(&rows.keys[0]);
    repaired(&mut v, &copies, &names[0]);
    rows.check(&mut v);
}

//! A program names the tier of a thing, and the thing MOVES (objective 52, piece A1 of the cut: a large file moves).
//! The Gate's mover, a step of its tick, walks the rows that use large files, asks the port `store.tier_of` of each
//! page, and the Store moves each file it is told of: packed in pieces before the seal, each copy an entry of the
//! journal's list, written, read back and hashed, switched in the list, and only then the old bytes removed. The
//! files are real ones of a small pack of the laboratory (`proofs_host::large_files`), in a real, rooted vault.

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{BlobHash, Change, Op, RowKey, View};
use core_pack_api::tier_of::{Pair, Spot};
use pack_storage_tiers::forms::{Pin, PinOn, PinPut, Rule};
use pack_storage_tiers::tiers::{COOL, Tier, Tiers, WARM, zstd};
use pack_storage_tiers::{keys, verbs, words};
use proofs_host::large_files::{StopAfter, copies, filing};
use proofs_host::{Build, Vault, decode, done, log_place};
use std::collections::BTreeMap;

/// The fuel of one step of a guest: a policy over a page of these tests ends in a few million units, and a program
/// that never ends is stopped here.
const FUEL: u64 = 100_000_000;
const KIB: u64 = 1024;
const HOUR: u64 = 60 * 60 * 1000;
const DAY: u64 = 24 * HOUR;

/// A vault with Code Mode and its JavaScript, the pack, and the laboratory's pack of large files, installed;
/// reversible work asks nobody.
fn vault() -> Vault {
    let (code_mode, storage) = (
        pack_code_mode::declaration(),
        pack_storage_tiers::declaration(),
    );
    let (files, files_body) = filing();
    let build = Build::default()
        .with_pack(code_mode.clone(), pack_code_mode::body())
        .with_pack(storage.clone(), pack_storage_tiers::body())
        .with_pack(files.clone(), files_body)
        .with_javascript(FUEL);
    let mut v = Vault::open(build);
    v.install(&code_mode);
    v.install(&storage);
    v.install(&files);
    v.never_ask_for_reversible_work();
    v
}

/// The pairs a file at `tier` is kept at, as the shipped tiers say.
fn at(tier: &str) -> Vec<Pair> {
    Tiers::shipped().pairs(tier, false)
}

/// The bytes of a large file, a megabyte and a half: a block of 200 KiB that no packing makes smaller, again and
/// again. A piece of 64 KiB (warm) holds no part of it twice and is kept as long as it is; a piece of a megabyte
/// (cool) holds the block five times and packs to little more than one. `seed` tells one file from another.
fn film(seed: u64) -> Vec<u8> {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 24) as u8
    };
    let block: Vec<u8> = (0..200 * KIB).map(|_| next()).collect();
    block
        .iter()
        .copied()
        .cycle()
        .take(1536 * KIB as usize)
        .collect()
}

/// The mover's walk goes round once: a round begins an hour after the open and an hour after the round before
/// it, on the vault's clock, and a round of these tests is one page.
fn round(v: &mut Vault) {
    v.tick_after(HOUR);
    v.tick_after(HOUR);
    v.tick_after(1000);
}

/// The pairs the open vault's Store keeps the file at, and the bytes its copies take in the folder.
fn kept(v: &mut Vault, hash: &BlobHash) -> (Vec<Pair>, u64) {
    v.file_kept(hash).expect("a row uses the file")
}

fn pin(v: &mut Vault, on: PinOn, rule: Rule) -> PinPut {
    v.owner(verbs::PIN_PUT, &Pin { on, rule }, log_place())
}

/// Keeps `text` as a `memory.record` at `place`, as a board block's program is kept, and makes it the Owner's
/// policy (the Setting `storage.policy`).
fn policy(v: &mut Vault, text: &str, place: Place) {
    let put = PutRecordInput {
        kind: Name::new("memory.record"),
        text: text.to_owned(),
        fields: BTreeMap::new(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: Vec::new(),
        occurred: None,
    };
    let frame = ActInput {
        place: Some(place),
        args: postcard::to_allocvec(&put).expect("put record encodes"),
        ..ActInput::default()
    };
    let (bytes, _) = done(v.owner_frame(PUT_RECORD, frame, place), &PUT_RECORD);
    let key: RowKey = decode(&bytes);
    let record = Id::from_stored(&key.key).expect("a record's key is its id");
    v.put_setting(keys::POLICY, Value::Text(record.to_hex()));
}

#[test]
fn a_large_file_goes_cool_takes_less_disk_and_opens_the_same_bytes() {
    let mut v = vault();
    let bytes = film(1);
    let (_, hash) = v.file("film", &bytes, log_place());
    // As it was staged: one file under its hash, sealed whole, at no tier.
    let seen = v.folder_seen();
    assert_eq!(seen.staged, [hash.to_hex()]);
    assert!(seen.files_of_pieces().is_empty());

    // A thing at no tier is told warm: the mover packs it in pieces of 64 KiB, an entry of the journal's list, and
    // the staged file goes.
    round(&mut v);
    assert_eq!(v.tiers_last_refused(), None);
    let (pairs, warm_bytes) = kept(&mut v, &hash);
    assert_eq!(pairs, at(WARM));
    let seen = v.folder_seen();
    assert!(seen.staged.is_empty(), "{:?}", seen.staged);
    let warm_files = seen.files_of_pieces();
    assert_eq!(warm_files.len(), 1);
    assert_eq!(seen.large_bytes(&v.machine.data()), warm_bytes);
    assert!(seen.nothing_left_over());
    assert_eq!(v.open_file("film", log_place()), bytes);

    // Unused past the 90 days of `storage.cool_after_days`, the shipped policy names it cool: packed harder in
    // pieces of a megabyte, it takes less of the disk, the warm file is gone, and it opens to the same bytes.
    v.machine.later(91 * DAY);
    round(&mut v);
    let (pairs, cool_bytes) = kept(&mut v, &hash);
    assert_eq!(pairs, at(COOL));
    assert!(
        cool_bytes * 2 < warm_bytes,
        "cool {cool_bytes}, warm {warm_bytes}"
    );
    let seen = v.folder_seen();
    assert!(seen.staged.is_empty(), "{:?}", seen.staged);
    let cool_files = seen.files_of_pieces();
    assert_eq!(cool_files.len(), 1);
    assert_ne!(cool_files, warm_files);
    assert_eq!(seen.large_bytes(&v.machine.data()), cool_bytes);
    assert!(seen.nothing_left_over());
    assert_eq!(v.open_file("film", log_place()), bytes);

    // At the tier it is told, nothing moves again.
    round(&mut v);
    assert_eq!(v.folder_seen().files_of_pieces(), cool_files);
}

#[test]
fn the_owners_own_tier_and_a_pin_warm_work_with_no_change_of_code() {
    let mut v = vault();
    let (shelved, pinned, left) = (film(2), film(3), film(4));
    let (shelf_key, shelf_hash) = v.file("shelved", &shelved, log_place());
    let (pin_key, pin_hash) = v.file("pinned", &pinned, log_place());
    let (_, left_hash) = v.file("left", &left, log_place());

    // The Owner adds a tier of his own name to the Setting, a packing no shipped tier has, and pins one file to it
    // and one to warm.
    let shelf = Tier {
        name: "shelf".into(),
        pairs: vec![Pair {
            packing: zstd(12, 256 * KIB, false),
            spot: Spot::Folder,
        }],
    };
    let mut tiers = Tiers::shipped();
    tiers.list.push(shelf.clone());
    v.put_setting(keys::TIERS, tiers.to_value());
    pin(
        &mut v,
        PinOn::Thing(shelf_key),
        Rule::At(shelf.name.clone()),
    );
    pin(&mut v, PinOn::Thing(pin_key), Rule::At(WARM.into()));

    // All three unused past the age: the policy names each cool, and the pins stand over it.
    v.machine.later(91 * DAY);
    round(&mut v);
    assert_eq!(v.tiers_last_refused(), None);
    assert_eq!(kept(&mut v, &shelf_hash).0, shelf.pairs);
    assert_eq!(kept(&mut v, &pin_hash).0, at(WARM));
    assert_eq!(kept(&mut v, &left_hash).0, at(COOL));
    // The same after the vault is opened again and the walk went round again: each file as its list entry says.
    v.reopen();
    round(&mut v);
    assert_eq!(kept(&mut v, &shelf_hash).0, shelf.pairs);
    assert_eq!(kept(&mut v, &pin_hash).0, at(WARM));
    assert_eq!(kept(&mut v, &left_hash).0, at(COOL));
    assert_eq!(v.open_file("shelved", log_place()), shelved);
    assert_eq!(v.open_file("pinned", log_place()), pinned);
    assert_eq!(v.open_file("left", log_place()), left);
    let seen = v.folder_seen();
    assert_eq!(seen.files_of_pieces().len(), 3);
    assert!(seen.staged.is_empty() && seen.nothing_left_over());
}

#[test]
fn a_policy_that_fails_or_never_ends_moves_nothing_and_loses_nothing() {
    let mut v = vault();
    let (moved, staged) = (film(5), film(6));
    let (_, moved_hash) = v.file("moved", &moved, log_place());
    round(&mut v);
    assert_eq!(kept(&mut v, &moved_hash).0, at(WARM));
    // A second file, still as it was staged, when the Owner's policy begins to fail.
    let (_, staged_hash) = v.file("staged", &staged, log_place());
    let before = (kept(&mut v, &moved_hash), kept(&mut v, &staged_hash));
    let files_before = v.folder_seen();

    for program in ["throw new Error('no tier today');", "while (true) {}"] {
        policy(&mut v, program, log_place());
        // Both files unused past the age: a policy that ran would name them cool.
        v.machine.later(91 * DAY);
        round(&mut v);
        let refused = v.tiers_last_refused().expect(program);
        assert_eq!(refused.word, words::POLICY_FAILED, "{program}: {refused:?}");
        let now = (kept(&mut v, &moved_hash), kept(&mut v, &staged_hash));
        assert_eq!(now, before, "{program}");
        assert_eq!(v.open_file("moved", log_place()), moved, "{program}");
        assert_eq!(v.open_file("staged", log_place()), staged, "{program}");
        let files = v.folder_seen();
        assert_eq!(files.files_of_pieces(), files_before.files_of_pieces());
        assert_eq!(files.staged, files_before.staged, "{program}");
        assert!(files.nothing_left_over(), "{program}");
    }

    // A policy that ends is asked at the next round, and the files move as it says.
    let all_cool = "const asked = JSON.parse(input); \
                    finish(JSON.stringify(asked.things.map((thing) => [thing.n, 'cool'])));";
    policy(&mut v, all_cool, log_place());
    round(&mut v);
    assert_eq!(v.tiers_last_refused(), None);
    assert_eq!(kept(&mut v, &moved_hash).0, at(COOL));
    assert_eq!(kept(&mut v, &staged_hash).0, at(COOL));
    assert_eq!(v.open_file("moved", log_place()), moved);
    assert_eq!(v.open_file("staged", log_place()), staged);
}

#[test]
fn a_move_stopped_at_any_step_still_has_all_it_had_before_the_switch() {
    let mut v = vault();
    let bytes = film(7);
    let (_, hash) = v.file("film", &bytes, log_place());
    round(&mut v);
    assert_eq!(kept(&mut v, &hash).0, at(WARM));
    let now = Moment(v.now());
    v.close();

    // The Store's one way to move, at the Store's own door, on files that stop it after a named step: 1 the move
    // begun, 2 and 3 the new copy written under a temporary name, 4 in place under its name and read back, 5 the
    // journal with the new list written beside the old, 6 THE SWITCH (the new journal in place), 7 the old bytes
    // removed.
    let (cool, warm) = (copies(&at(COOL)), copies(&at(WARM)));
    for step in 1..=7 {
        let (store, mut w) = v.machine.closed_store_writing();
        let before = store.large_kept(&hash).expect("the file is kept");
        assert!(w.stop_after_compaction_step(step), "step {step}");
        let stopped = w.move_large(&hash, &cool, now);
        assert!(stopped.is_err(), "step {step}: {stopped:?}");
        drop((store, w));

        // The machine starts again: every byte is there, at the pairs before the switch or at those after it.
        let (store, mut w) = v.machine.closed_store_writing();
        let read = store.blob(&hash).expect("the file reads");
        assert!(read.as_deref() == Some(&bytes[..]), "step {step}");
        let after = store.large_kept(&hash).expect("the file is kept");
        let pairs: Vec<_> = after.copies.iter().map(|copy| copy.pair).collect();
        if step < 6 {
            assert_eq!(after, before, "step {step}");
        } else {
            assert_eq!(pairs, cool, "step {step}");
            // Back to warm for the next step, by the same way, not stopped.
            w.move_large(&hash, &warm, now).expect("the move back");
        }
        drop((store, w));
        // Nothing of the move cut short lies in the folder: one file of pieces, and no other.
        let seen = v.machine.folder_seen();
        assert_eq!(seen.files_of_pieces().len(), 1, "step {step}");
        assert!(seen.staged.is_empty(), "step {step}: {:?}", seen.staged);
        assert!(seen.nothing_left_over(), "step {step}");
    }
    v.reopen();
    assert_eq!(kept(&mut v, &hash).0, at(WARM));
    assert_eq!(v.open_file("film", log_place()), bytes);
}

#[test]
fn an_erase_of_a_cool_large_file_leaves_it_in_no_piece_and_no_file() {
    let mut v = vault();
    let (bytes, other) = (film(8), film(9));
    let (key, hash) = v.file("film", &bytes, log_place());
    let (_, other_hash) = v.file("other", &other, log_place());
    v.machine.later(91 * DAY);
    round(&mut v);
    assert_eq!(kept(&mut v, &hash).0, at(COOL));
    assert_eq!(kept(&mut v, &other_hash).0, at(COOL));
    let (needle, other_needle) = (&bytes[..64], &other[..64]);
    let seen = v.folder_seen();
    assert_eq!(seen.files_of_pieces().len(), 2);
    assert!(seen.unpacked.holds(needle) && seen.unpacked.holds(other_needle));

    // The Store's part of an erase, at the Store's own door: the row is deleted, its use of the bytes goes with
    // it, and the files that held a version of it are written again without it.
    v.close();
    let (store, mut w) = v.machine.closed_store_writing();
    let since = store.snapshot().seq();
    let delete = Change {
        expects: Vec::new(),
        ops: vec![Op::Delete { key }],
    };
    w.apply(delete).expect("the row is deleted");
    w.compact_erasing(since).expect("the erase is done");
    assert_eq!(store.blob(&hash).expect("the Store reads"), None);
    assert_eq!(store.large_kept(&hash), None);
    drop((store, w));

    // No file of pieces of it, no file under its hash, and no piece of the folder holds a run of its bytes; the
    // other file is as it was.
    let seen = v.machine.folder_seen();
    assert_eq!(seen.files_of_pieces().len(), 1);
    assert!(seen.staged.is_empty(), "{:?}", seen.staged);
    assert!(!seen.unpacked.holds(needle));
    assert!(seen.unpacked.holds(other_needle));
    assert!(seen.nothing_left_over());
    v.reopen();
    assert_eq!(v.file_kept(&hash), None);
    assert_eq!(v.open_file("other", log_place()), other);
    assert!(!v.folder_seen().unpacked.holds(needle));
}

#[test]
fn a_file_an_act_opened_within_the_age_stays_and_a_file_only_the_mover_read_goes_cool() {
    let mut v = vault();
    let (opened, left) = (film(10), film(11));
    let (_, opened_hash) = v.file("opened", &opened, log_place());
    let (_, left_hash) = v.file("left", &left, log_place());

    // Sixty days on the mover reads both to pack them warm, and the Owner opens one: an act that is handed it.
    v.machine.later(60 * DAY);
    round(&mut v);
    assert_eq!(v.tiers_last_refused(), None);
    assert_eq!(kept(&mut v, &opened_hash).0, at(WARM));
    assert_eq!(kept(&mut v, &left_hash).0, at(WARM));
    assert_eq!(v.open_file("opened", log_place()), opened);

    // Past the 90 days since both were filed. The file only the mover read is unused for all of them and goes
    // cool; the one the Owner opened 31 days ago stays.
    v.machine.later(31 * DAY);
    round(&mut v);
    assert_eq!(v.tiers_last_refused(), None);
    assert_eq!(kept(&mut v, &left_hash).0, at(COOL));
    assert_eq!(kept(&mut v, &opened_hash).0, at(WARM));

    // Its age counts from that opening, also after a close and an open: past 90 days from it, it goes cool too.
    v.reopen();
    v.machine.later(60 * DAY);
    round(&mut v);
    assert_eq!(kept(&mut v, &opened_hash).0, at(COOL));
    assert_eq!(v.open_file("opened", log_place()), opened);
    assert_eq!(v.open_file("left", log_place()), left);
}

/// Which of the two files of one row the Store keeps at warm.
fn at_warm(v: &mut Vault, files: [BlobHash; 2]) -> [bool; 2] {
    files.map(|hash| kept(v, &hash).0 == at(WARM))
}

#[test]
fn every_large_file_of_a_row_moves_though_the_first_moved_before_the_pass_was_cut() {
    let mut v = vault();
    let (one, two) = (film(12), film(13));
    // One row with two large files, both as they were staged: a thing at no tier, which is told warm.
    let (_, one_hash) = v.file("album", &one, log_place());
    let (_, two_hash) = v.file("album", &two, log_place());
    let files = [one_hash, two_hash];
    assert_eq!(at_warm(&mut v, files), [false, false]);

    // The round is due, and a tick may take ONE step of its budget: the pass is cut after the first file it moves.
    v.machine.later(2 * HOUR);
    let mut ticks = 0;
    while at_warm(&mut v, files) == [false, false] {
        ticks += 1;
        assert!(ticks <= 256, "no tick of one step reached the mover");
        v.tick_of_steps(1000, 1);
    }
    assert_ne!(at_warm(&mut v, files), [true, true], "the pass was cut");

    // The page is asked again: the row is not at warm while a file of it is not, and the rest of it moves.
    round(&mut v);
    assert_eq!(v.tiers_last_refused(), None);
    assert_eq!(at_warm(&mut v, files), [true, true]);
    assert_eq!(v.file_bytes(&one_hash).as_deref(), Some(&one[..]));
    assert_eq!(v.file_bytes(&two_hash).as_deref(), Some(&two[..]));
    let seen = v.folder_seen();
    assert_eq!(seen.files_of_pieces().len(), 2);
    assert!(seen.staged.is_empty(), "{:?}", seen.staged);
    assert!(seen.nothing_left_over());
}

#[test]
fn a_second_large_file_added_to_a_row_already_at_its_tier_moves_too() {
    let mut v = vault();
    // The file that is there first is also the first of the row's files in the Store's order, that of their
    // hashes: the one a look at the row's first file alone would take for the whole row.
    let (mut first, mut second) = (film(14), film(15));
    if BlobHash::of(&second) < BlobHash::of(&first) {
        std::mem::swap(&mut first, &mut second);
    }
    let (_, first_hash) = v.file("album", &first, log_place());
    round(&mut v);
    assert_eq!(kept(&mut v, &first_hash).0, at(WARM));
    let first_files = v.folder_seen().files_of_pieces();
    assert_eq!(first_files.len(), 1);

    // A second file of the same row, as it was staged, while the first is at the tier the row is told.
    let (_, second_hash) = v.file("album", &second, log_place());
    assert_ne!(kept(&mut v, &second_hash).0, at(WARM));
    round(&mut v);
    assert_eq!(v.tiers_last_refused(), None);
    assert_eq!(kept(&mut v, &second_hash).0, at(WARM));
    assert_eq!(kept(&mut v, &first_hash).0, at(WARM));
    assert_eq!(v.file_bytes(&first_hash).as_deref(), Some(&first[..]));
    assert_eq!(v.file_bytes(&second_hash).as_deref(), Some(&second[..]));
    // The first file did not move again: its file of pieces is the one it had, beside the second's.
    let seen = v.folder_seen();
    let files = seen.files_of_pieces();
    assert_eq!(files.len(), 2);
    assert!(files.contains(&first_files[0]), "{files:?}");
    assert!(seen.staged.is_empty(), "{:?}", seen.staged);
    assert!(seen.nothing_left_over());
}

//! A program names the tier of a thing, and the thing MOVES (objective 52, piece A1 of the cut: a large file moves).
//! The Gate's mover, a step of its tick, walks the rows that use large files, asks the port `store.tier_of` of each
//! page, and the Store moves each file it is told of: packed in pieces before the seal, each copy an entry of the
//! journal's list, written, read back and hashed, switched in the list, and only then the old bytes removed. The
//! files are real ones of a small pack of the laboratory (`proofs_host::large_files`), in a real, rooted vault.

use core_gate::core_body::part_a::memory::{
    PUT_RECORD, PutRecordInput, READ_ROW, SEARCH, SearchHit, SearchQuery, SeenRow,
};
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{Source, TABLE_RECORD};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{BlobHash, Change, Op, RowKey, View};
use core_pack_api::tier_of::{Pair, Spot};
use pack_storage_tiers::forms::{Pin, PinDropped, PinOn, PinPut, Rule};
use pack_storage_tiers::tiers::{COOL, Tier, Tiers, WARM, zstd};
use pack_storage_tiers::{keys, verbs, words};
use proofs_host::large_files::{StopAfter, copies, filing};
use proofs_host::texts::{SEEK, Seek, seeking};
use proofs_host::{Build, MovedByHand, Vault, decode, done, log_place};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The fuel of one step of a guest: a policy over a page of these tests ends in a few million units, and a program
/// that never ends is stopped here.
const FUEL: u64 = 100_000_000;
const KIB: u64 = 1024;
const HOUR: u64 = 60 * 60 * 1000;
const DAY: u64 = 24 * HOUR;

/// A vault with Code Mode and its JavaScript, the pack, and the laboratory's pack of large files, installed;
/// reversible work asks nobody.
fn vault() -> Vault {
    vault_with(Build::default())
}

/// The vault of [`vault()`], built from `build` with those packs: a pack `build` holds already is the caller's to
/// install.
fn vault_with(build: Build) -> Vault {
    let (code_mode, storage) = (
        pack_code_mode::declaration(),
        pack_storage_tiers::declaration(),
    );
    let (files, files_body) = filing();
    let build = build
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

// ---------------------------------------------------------------------------------------------------------------
// Piece A2 of the cut: A LONG TEXT MOVES, and the word index is made again. The texts are records the Owner keeps
// through the Gate; the mover's second walk goes over every row (`proofs_host::texts`).

/// How many of the long texts of these tests hold one block of letters: the text `n` and the text `n + TWINS`.
const TWINS: u64 = 40;
/// A word every long text of these tests holds, and no other row of their vaults.
const COMMON: &str = "fenwillow";

/// A long text: the common word, a word of its own, and a block of `block` letters that no packing makes much
/// smaller and that the text `TWINS` further on holds too. A page of rows holds a few texts and no block twice; a
/// piece of a megabyte (cool) holds every text of these tests, and each block twice.
fn long_text(n: u64, block: usize) -> String {
    let mut state = (n % TWINS + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        char::from(b'a' + ((state >> 24) % 26) as u8)
    };
    let letters: String = (0..block).map(|_| next()).collect();
    format!("{COMMON} tale{n} {letters}")
}

/// What the Owner's search for `words` finds, best first: each hit's key, its score to the bit, and its row's body.
fn found(v: &mut Vault, words: &str, limit: u32) -> Vec<(RowKey, u32, Vec<u8>)> {
    let query = SearchQuery {
        words: Some(words.to_owned()),
        vector: None,
        tables: Vec::new(),
        limit,
        inside: Vec::new(),
    };
    let hits: Vec<SearchHit> = v.owner(SEARCH, &query, log_place());
    let hit = |hit: SearchHit| (hit.key, hit.score.to_bits(), hit.row.body);
    hits.into_iter().map(hit).collect()
}

/// The row at `key`, as the Owner's act is handed it.
fn opened(v: &mut Vault, key: &RowKey) -> Vec<u8> {
    let seen: Option<SeenRow> = v.owner(READ_ROW, key, log_place());
    seen.expect("the row is there").row.body
}

/// The one pair a cool text is kept at, as the shipped tiers say.
fn cool_pair() -> Pair {
    at(COOL)[0]
}

/// The tick's compaction writes what the journal holds as files of rows.
fn into_files(v: &mut Vault) {
    v.put_setting(Name::new("store.compaction_threshold_bytes"), Value::Int(1));
    v.ticks(8);
}

#[test]
fn a_long_old_text_goes_cool_takes_less_disk_and_is_found_with_the_same_hits_and_scores() {
    let mut v = vault();
    let texts: Vec<String> = (0..2 * TWINS)
        .map(|n| long_text(n, 5 * KIB as usize))
        .collect();
    let keys: Vec<RowKey> = texts
        .iter()
        .map(|text| v.keep_record(text, log_place()))
        .collect();
    let asked = found(&mut v, COMMON, 100);
    assert_eq!(asked.len(), texts.len());
    let one = found(&mut v, "tale7", 100);
    assert_eq!(one.len(), 1);

    // Young, each lies in the page of its row, whatever the walk asks.
    into_files(&mut v);
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    for key in &keys {
        let (bytes, pair) = v.text_kept(key).expect("the text is kept");
        assert!(bytes > 5 * KIB && pair.is_none(), "{bytes} {pair:?}");
    }
    // Unused past the age, each body leaves its page for the cool pieces: a megabyte a piece, zstd at level 9.
    v.machine.later(91 * DAY);
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    for key in &keys {
        let (_, pair) = v.text_kept(key).expect("the text is kept");
        assert_eq!(pair, Some(cool_pair()));
    }
    let cool = v.folder_seen().rows_bytes();

    // The key, the place, the stamp, the kind and the words stayed: the same hits, the same scores, the same rows,
    // also where no page and no piece is at hand (the one number of memory was a byte for a moment).
    v.memory_of(Some(1));
    v.memory_of(None);
    let cool_time = std::time::Instant::now();
    assert_eq!(found(&mut v, COMMON, 100), asked);
    let cool_time = cool_time.elapsed();
    assert_eq!(found(&mut v, "tale7", 100), one);

    // The Owner pins their kind warm: each body lies in the page of its row again, and there the same texts of
    // the same vault take more of the disk than they took cool.
    let seen: Option<SeenRow> = v.owner(READ_ROW, &keys[0], log_place());
    let kind = seen.expect("the row is there").row.kind;
    pin(&mut v, PinOn::Kind(kind), Rule::At(WARM.into()));
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    for key in &keys {
        assert_eq!(v.text_kept(key).and_then(|kept| kept.1), None);
    }
    let warm = v.folder_seen().rows_bytes();
    assert!(
        cool < warm,
        "the texts take {cool} bytes cool and {warm} in their pages"
    );
    v.memory_of(Some(1));
    v.memory_of(None);
    let warm_time = std::time::Instant::now();
    assert_eq!(found(&mut v, COMMON, 100), asked);
    let warm_time = warm_time.elapsed();
    // The two measures of the hand-in, for whoever runs this test with its output shown.
    println!("the files of rows and bodies take {cool} bytes with the texts cool, {warm} in pages");
    println!(
        "one question's 80 hits read back from the disk: {cool_time:?} cool, {warm_time:?} in pages"
    );
}

#[test]
fn opening_a_cool_text_gives_the_same_bytes_and_the_core_knows_its_tier_place_and_packing() {
    let mut v = vault();
    let keys: Vec<RowKey> = (0..3)
        .map(|n| v.keep_record(&long_text(n, 6 * KIB as usize), log_place()))
        .collect();
    let bodies: Vec<Vec<u8>> = keys.iter().map(|key| opened(&mut v, key)).collect();
    v.machine.later(91 * DAY);
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);

    // By the core's own facts (no verb of the pack reports where a thing is): the pair of the file of bodies the
    // text left its page for is the one pair of the cool tier, in the folder, zstd at level 9 in pieces of a
    // megabyte; and the bytes of the body are those of before.
    for (key, body) in keys.iter().zip(&bodies) {
        let (bytes, pair) = v.text_kept(key).expect("the text is kept");
        assert_eq!(bytes, body.len() as u64);
        let pair = pair.expect("the body left its page");
        assert_eq!(Tiers::shipped().at(&[pair], false).as_deref(), Some(COOL));
        assert_eq!(pair.spot, Spot::Folder);
        assert_eq!(pair.packing, zstd(9, 1024 * KIB, false));
    }
    // Opened, each gives the same bytes; and after a close and an open, where no page is at hand.
    for (key, body) in keys.iter().zip(&bodies) {
        assert_eq!(&opened(&mut v, key), body);
    }
    v.reopen();
    for (key, body) in keys.iter().zip(&bodies) {
        assert_eq!(v.text_kept(key).and_then(|kept| kept.1), Some(cool_pair()));
        assert_eq!(&opened(&mut v, key), body);
    }
}

#[test]
fn a_body_at_or_below_the_smallest_bytes_stays_in_its_page_and_a_pin_on_the_one_thing_moves_it() {
    let mut v = vault();
    let long = v.keep_record(&long_text(1, 6 * KIB as usize), log_place());
    let at_them = v.keep_record(&long_text(2, 2 * KIB as usize), log_place());
    let below = v.keep_record(&long_text(3, KIB as usize), log_place());
    // The smallest bytes are the very bytes of the second text's body: at them, not above.
    let (bytes, _) = v.text_kept(&at_them).expect("the text is kept");
    v.put_setting(keys::SMALLEST_BYTES, Value::Int(bytes as i64));
    let bodies = [opened(&mut v, &at_them), opened(&mut v, &below)];

    v.machine.later(91 * DAY);
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    assert_eq!(
        v.text_kept(&long).and_then(|kept| kept.1),
        Some(cool_pair())
    );
    assert_eq!(v.text_kept(&at_them), Some((bytes, None)));
    assert_eq!(v.text_kept(&below).and_then(|kept| kept.1), None);

    // A pin on the one thing goes below the smallest bytes: that body leaves its page, the other stays.
    pin(&mut v, PinOn::Thing(below.clone()), Rule::At(COOL.into()));
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    assert_eq!(
        v.text_kept(&below).and_then(|kept| kept.1),
        Some(cool_pair())
    );
    assert_eq!(v.text_kept(&at_them), Some((bytes, None)));
    assert_eq!([opened(&mut v, &at_them), opened(&mut v, &below)], bodies);
}

#[test]
fn the_bodies_of_a_questions_hits_are_opened_eight_at_a_time() {
    let mut v = vault();
    // The Owner's cool tier packs in pieces of four kibibytes: a body of six lies alone in its piece.
    let mut tiers = Tiers::shipped();
    for tier in tiers.list.iter_mut().filter(|tier| tier.name == COOL) {
        tier.pairs = vec![Pair {
            packing: zstd(9, 4 * KIB, false),
            spot: Spot::Folder,
        }];
    }
    v.put_setting(keys::TIERS, tiers.to_value());
    let keys: Vec<RowKey> = (0..24)
        .map(|n| v.keep_record(&long_text(n, 6 * KIB as usize), log_place()))
        .collect();
    let asked = found(&mut v, COMMON, 24);
    assert_eq!(asked.len(), 24);
    // A pin on their kind: these texts go cool now, and no other row of the vault does.
    let seen: Option<SeenRow> = v.owner(READ_ROW, &keys[0], log_place());
    let kind = seen.expect("the row is there").row.kind;
    pin(&mut v, PinOn::Kind(kind), Rule::At(COOL.into()));
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    for key in &keys {
        let pair = v.text_kept(key).and_then(|kept| kept.1);
        assert_eq!(pair.map(|pair| pair.packing), Some(zstd(9, 4 * KIB, false)));
    }

    // No page and no piece is at hand (the one number of memory was a byte for a moment). One question with 24
    // hits: their 24 pieces are asked of the disk in three asks, eight together, and the hits are those of before.
    v.reopen();
    v.memory_of(Some(1));
    v.memory_of(None);
    let (pieces, asks) = v.body_pieces_asked();
    assert_eq!(found(&mut v, COMMON, 24), asked);
    let (pieces_after, asks_after) = v.body_pieces_asked();
    assert_eq!(
        (pieces_after - pieces, asks_after - asks),
        (24, 3),
        "after the open {pieces} pieces in {asks} asks"
    );
}

#[test]
fn a_text_move_stopped_at_any_step_still_has_all_it_had_before_the_switch() {
    let mut v = vault();
    let keys: Vec<RowKey> = (0..3)
        .map(|n| v.keep_record(&long_text(n, 6 * KIB as usize), log_place()))
        .collect();
    let now = Moment(v.now());
    v.close();
    let cool = copies(&at(COOL))[0];

    // The Store's one way to move a text, at the Store's own door, on files that stop it after a named step: 1 the
    // move begun, 2 and 3 the files written under temporary names, 4 in place under their names and the new file
    // of bodies read back, 5 the journal with the new list written beside the old, 6 THE SWITCH (the new journal
    // in place), 7 the old files let go.
    for step in 1..=7 {
        let (store, mut w) = v.machine.closed_store_writing();
        // The journal's records become a file first, not stopped: the steps that follow are the move's own.
        w.compact().expect("the compaction");
        let rows: Vec<_> = keys.iter().map(|key| store.snapshot().get(key)).collect();
        let before: Vec<_> = keys.iter().map(|key| store.text_kept(key)).collect();
        assert!(rows.iter().all(Option::is_some), "step {step}");
        assert!(
            before.iter().flatten().all(|kept| kept.away.is_none()),
            "step {step}"
        );
        assert!(w.stop_after_compaction_step(step), "step {step}");
        let stopped = w.move_texts(&keys, Some(cool.packing), now);
        assert!(stopped.is_err(), "step {step}: {stopped:?}");
        drop((store, w));

        // The machine starts again: every row reads the same bytes, in its page as before the switch or in the
        // cool file of bodies after it; never nothing.
        let (store, mut w) = v.machine.closed_store_writing();
        let read: Vec<_> = keys.iter().map(|key| store.snapshot().get(key)).collect();
        assert_eq!(read, rows, "step {step}");
        assert_eq!(store.unread_since(0), None, "step {step}");
        let after: Vec<_> = keys.iter().map(|key| store.text_kept(key)).collect();
        if step < 6 {
            assert_eq!(after, before, "step {step}");
        } else {
            let pairs = after
                .iter()
                .flatten()
                .map(|kept| kept.away.map(|copy| copy.pair));
            assert_eq!(pairs.collect::<Vec<_>>(), [Some(cool); 3], "step {step}");
            // Back into their pages for the next step, by the same way, not stopped.
            let back = w.move_texts(&keys, None, now).expect("the move back");
            assert_eq!(back.moved, 3, "step {step}");
        }
        drop((store, w));
        // Nothing of the move cut short lies in the folder.
        assert!(v.machine.folder_seen().nothing_left_over(), "step {step}");
    }
    v.reopen();
    for key in &keys {
        assert_eq!(v.text_kept(key).and_then(|kept| kept.1), None);
    }
}

#[test]
fn an_erase_of_a_cool_text_leaves_it_in_no_piece_and_no_file() {
    let mut v = vault();
    let (text, other) = (
        long_text(1, 6 * KIB as usize),
        long_text(2, 6 * KIB as usize),
    );
    let key = v.keep_record(&text, log_place());
    let other_key = v.keep_record(&other, log_place());
    let other_body = opened(&mut v, &other_key);
    v.machine.later(91 * DAY);
    v.round_of_texts();
    assert_eq!(v.text_kept(&key).and_then(|kept| kept.1), Some(cool_pair()));
    assert_eq!(
        v.text_kept(&other_key).and_then(|kept| kept.1),
        Some(cool_pair())
    );
    let (needle, other_needle) = (
        &text.as_bytes()[KIB as usize..][..64],
        &other.as_bytes()[KIB as usize..][..64],
    );
    let seen = v.folder_seen();
    assert!(seen.unpacked.holds(needle) && seen.unpacked.holds(other_needle));

    // The Owner erases the one text, through the Gate: the row goes, and its body with it.
    v.erase(&key, log_place());
    assert_eq!(v.text_kept(&key), None);
    assert!(found(&mut v, "tale1", 10).is_empty());

    // No piece of the folder holds a run of its bytes, in no file of rows and in no file of bodies; the other
    // text is as it was, cool, and opens the same bytes.
    let seen = v.folder_seen();
    assert!(!seen.unpacked.holds(needle));
    assert!(seen.unpacked.holds(other_needle));
    assert!(seen.nothing_left_over());
    assert_eq!(
        v.text_kept(&other_key).and_then(|kept| kept.1),
        Some(cool_pair())
    );
    assert_eq!(opened(&mut v, &other_key), other_body);
}

/// The Owner's policy of the two tests below: at a FULL place (the memory of this machine is bounded, and a bound
/// is set there only where the place is full) it lets go of the word index, which the shipped policy never does;
/// with room it names the word index hot again. It names nothing else.
const LETS_GO_OF_THE_WORDS: &str = "const asked = JSON.parse(input); \
    const full = asked.spaces.some((space) => space.place === 'memory' && space.size > 0); \
    const words = asked.things.filter((thing) => thing.kind.startsWith('memory.index.words')); \
    finish(JSON.stringify(words.map((thing) => [thing.n, full ? 'warm' : 'hot'])));";

/// A vault of some three hundred documents, each holding the word `marshwren`: fewer than the mover lets an ask read
/// one by one while the word index is away (65,536), so a test that needs more lets the index go with a limit of its
/// own (`Vault::let_go_of_word_index`). The Owner's policy in force, the shipped pin of the word index dropped, and
/// every thing large enough for a policy.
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

#[test]
fn the_word_index_dropped_and_made_again_answers_the_same_and_never_nothing_found() {
    let mut v = vault_of_words();
    let asked = found(&mut v, "marshwren", 10);
    let one = found(&mut v, "tale123", 10);
    assert_eq!((asked.len(), one.len()), (10, 1));

    // With room the Owner's policy keeps it.
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    assert!(v.word_index_here());

    // The place is full: the word index is let go. The same question finds the same rows with the same scores.
    v.memory_of(Some(256 * KIB));
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    assert!(!v.word_index_here());
    assert_eq!(found(&mut v, "marshwren", 10), asked);
    assert_eq!(found(&mut v, "tale123", 10), one);

    // Still full, the next round tells the same and nothing is made: the two do not chase each other.
    v.round_of_texts();
    assert!(!v.word_index_here());

    // With room again it is made again from the list rows, and answers the same.
    v.memory_of(None);
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    assert!(v.word_index_here());
    assert_eq!(found(&mut v, "marshwren", 10), asked);
    assert_eq!(found(&mut v, "tale123", 10), one);
}

#[test]
fn an_ask_that_needs_the_word_index_while_it_is_made_again_answers_from_the_rows_or_says_it_is_being_made()
 {
    let mut v = vault_of_words();
    let asked = found(&mut v, "marshwren", 400);
    assert_eq!(asked.len(), 300);
    v.memory_of(Some(256 * KIB));
    v.round_of_texts();
    assert!(!v.word_index_here());

    // A text kept while the index is away is found too: the answer comes from the rows.
    let late = v.keep_record("marshwren lantern latecomer", log_place());
    let query = |words: &str| SearchQuery {
        words: Some(words.to_owned()),
        vector: None,
        tables: Vec::new(),
        limit: 400,
        inside: Vec::new(),
    };
    for (words, most) in [("marshwren", 301), ("latecomer", 1)] {
        // Either the rows answer, with every row the words stand for, or the Store says the index is being made:
        // never an answer that found nothing.
        match v.owner_answer(SEARCH, &query(words), log_place()) {
            CallAnswer::Refused { refusal, .. } => {
                let being_made = core_pack_api::rows::store::words::WORD_INDEX_BEING_MADE;
                assert_eq!(refusal.word, being_made, "{refusal:?}");
            }
            answer => {
                let hits: Vec<SearchHit> = decode(&done(answer, &SEARCH).0);
                assert_eq!(hits.len(), most, "{words}");
                assert!(hits.iter().any(|hit| hit.key == late), "{words}");
            }
        }
    }
    assert!(!v.word_index_here());

    // Made again, the index answers with the same rows.
    v.memory_of(None);
    v.round_of_texts();
    assert!(v.word_index_here());
    let again = found(&mut v, "marshwren", 400);
    assert_eq!(again.len(), 301);
    // A document more changes every score; the rows of before are all found, each with its body.
    let found_again = |(key, _, body): &(RowKey, u32, Vec<u8>)| {
        again.iter().any(|(k, _, b)| (k, b) == (key, body))
    };
    assert!(asked.iter().all(found_again));
}

// ---------------------------------------------------------------------------------------------------------------
// The fix-hold of piece A2: the answer of an ask over more documents than are read one by one while the word index
// is away, reached in a test's vault; and the hits of a question past the first 64 asked for ahead too, eight pieces
// together, by every reader of a question's bodies.

#[test]
fn an_ask_over_more_documents_than_the_limit_while_the_word_index_is_away_says_it_is_being_made() {
    let mut v = vault_of_words();
    // With the index: every row the words stand for, one row, and none for a word no row holds.
    let asked = found(&mut v, "marshwren", 400);
    let one = found(&mut v, "tale123", 400);
    assert_eq!((asked.len(), one.len()), (300, 1));
    assert!(found(&mut v, "nightjar", 400).is_empty());

    // The place is full: the mover lets the index go, and an ask reads the documents one by one.
    v.memory_of(Some(256 * KIB));
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    assert!(!v.word_index_here());

    // Some three hundred documents, and an ask may read a hundred of them one by one (let go already, the index only
    // takes the new limit: no bytes are let go). Every ask that needs the index ends with the word, whether its words
    // stand for every row, for one or for none: no answer at all, not an empty one, and not a part of the rows with
    // no mark that it is a part.
    assert_eq!(v.let_go_of_word_index(100), 0);
    let query = |words: &str| SearchQuery {
        words: Some(words.to_owned()),
        vector: None,
        tables: Vec::new(),
        limit: 400,
        inside: Vec::new(),
    };
    for words in ["marshwren", "tale123", "nightjar"] {
        match v.owner_answer(SEARCH, &query(words), log_place()) {
            CallAnswer::Refused { refusal, .. } => {
                let being_made = core_pack_api::rows::store::words::WORD_INDEX_BEING_MADE;
                assert_eq!(refusal.word, being_made, "{words}: {refusal:?}");
            }
            answer => panic!("{words}: answered while the index is being made: {answer:?}"),
        }
    }
    assert!(!v.word_index_here());

    // The same asks with the limit above the documents: the rows answer them as the index did.
    v.let_go_of_word_index(1000);
    assert_eq!(found(&mut v, "marshwren", 400), asked);
    assert_eq!(found(&mut v, "tale123", 400), one);
    assert!(found(&mut v, "nightjar", 400).is_empty());

    // With room again the mover makes it again: the same answers.
    v.memory_of(None);
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    assert!(v.word_index_here());
    assert_eq!(found(&mut v, "marshwren", 400), asked);
    assert_eq!(found(&mut v, "tale123", 400), one);
}

/// The Owner's cool tier packs in pieces of four kibibytes, and `n` long texts of six are kept and pinned cool by
/// their kind: each body leaves its page and lies alone in a piece of its own. Their keys.
fn texts_each_in_a_piece_of_its_own(v: &mut Vault, n: u64) -> Vec<RowKey> {
    let mut tiers = Tiers::shipped();
    for tier in tiers.list.iter_mut().filter(|tier| tier.name == COOL) {
        tier.pairs = vec![Pair {
            packing: zstd(9, 4 * KIB, false),
            spot: Spot::Folder,
        }];
    }
    v.put_setting(keys::TIERS, tiers.to_value());
    let keys: Vec<RowKey> = (0..n)
        .map(|n| v.keep_record(&long_text(n, 6 * KIB as usize), log_place()))
        .collect();
    let seen: Option<SeenRow> = v.owner(READ_ROW, &keys[0], log_place());
    let kind = seen.expect("the row is there").row.kind;
    pin(v, PinOn::Kind(kind), Rule::At(COOL.into()));
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    for key in &keys {
        let pair = v.text_kept(key).and_then(|kept| kept.1);
        assert_eq!(pair.map(|pair| pair.packing), Some(zstd(9, 4 * KIB, false)));
    }
    keys
}

#[test]
fn the_bodies_of_a_questions_hits_past_sixty_four_are_opened_eight_at_a_time() {
    let mut v = vault();
    let keys = texts_each_in_a_piece_of_its_own(&mut v, 160);
    let asked = found(&mut v, COMMON, 80);
    let all = found(&mut v, COMMON, 400);
    assert_eq!((asked.len(), all.len()), (80, keys.len()));

    // No page and no piece is at hand (the one number of memory was a byte for a moment). One question of 80 hits:
    // the rows of the first 64 are asked for together and read, then those of the 16 after them, eight pieces an
    // ask: 10 asks, where the 16 read alone made 24.
    v.reopen();
    v.memory_of(Some(1));
    v.memory_of(None);
    let (pieces, asks) = v.body_pieces_asked();
    let time = std::time::Instant::now();
    assert_eq!(found(&mut v, COMMON, 80), asked);
    let time = time.elapsed();
    let (pieces_after, asks_after) = v.body_pieces_asked();
    assert_eq!(
        (pieces_after - pieces, asks_after - asks),
        (80, 10),
        "after the open {pieces} pieces in {asks} asks"
    );

    // A question of a larger limit: its 160 hits in turns of 64, 64 and 32, each ask eight pieces together, and no
    // hit read alone.
    v.memory_of(Some(1));
    v.memory_of(None);
    let (pieces, asks) = v.body_pieces_asked();
    assert_eq!(found(&mut v, COMMON, 400), all);
    let (pieces_after, asks_after) = v.body_pieces_asked();
    assert_eq!((pieces_after - pieces, asks_after - asks), (160, 20));
    // The measure of the hand-in, for whoever runs this test with its output shown.
    println!(
        "one question's 80 hits, each body in a piece of its own, read back from the disk: 10 asks, {time:?}"
    );
}

/// [`vault()`] with the laboratory's pack that asks Memory one question through each door a pack's body has
/// (`proofs_host::texts::seeking`), installed.
fn vault_that_seeks() -> Vault {
    let (seeking, seeking_body) = seeking();
    let mut v = vault_with(Build::default().with_pack(seeking.clone(), seeking_body));
    v.install(&seeking);
    v
}

#[test]
fn every_reader_of_a_questions_bodies_asks_ahead_by_one_function() {
    let mut v = vault_that_seeks();
    let keys = texts_each_in_a_piece_of_its_own(&mut v, 80);
    let keys: BTreeSet<RowKey> = keys.into_iter().collect();
    v.reopen();
    // Every reader of a question's bodies reads them by `core_memory::read::read_back`, which asks for the rows of
    // each turn together, and so does every judgement of an entry that reads the row it is of whole. Each door below
    // reaches some of them: the core's search by words (the walk over the counts kept beside the rows,
    // `index::impact`, then `read::narrow_hits`) and by words and a vector (`index::words`, judged by the caller's
    // scope, then `read::narrow_hits`); a pack's search by words over its act's own view, whole or hit by hit
    // (`index::impact`, then `ActMemory::find_each`); and a pack's search by words and a vector, which no count kept
    // beside the rows answers (the view's judgement of the index rows, `NarrowedView::given`, then
    // `narrowed::plain_search` or `narrowed::search_each`). Each asks of the texts' table alone.
    enum Question {
        Core(SearchQuery),
        Pack(Seek),
    }
    let core = |vector: Option<Vec<f32>>| {
        let (words, tables) = (Some(COMMON.to_owned()), vec![TABLE_RECORD]);
        Question::Core(SearchQuery {
            words,
            vector,
            tables,
            limit: 80,
            inside: Vec::new(),
        })
    };
    let pack = |by_vector: bool, hit_by_hit: bool| {
        let (words, tables) = (COMMON.to_owned(), vec![TABLE_RECORD]);
        Question::Pack(Seek {
            words,
            tables,
            limit: 80,
            by_vector,
            hit_by_hit,
        })
    };
    let readers = [
        ("core: words", core(None)),
        ("core: words and a vector", core(Some(vec![1.0]))),
        ("pack: words, whole", pack(false, false)),
        ("pack: words, hit by hit", pack(false, true)),
        ("pack: words and a vector, whole", pack(true, false)),
        ("pack: words and a vector, hit by hit", pack(true, true)),
    ];
    for (reader, question) in readers {
        // No page and no piece is at hand. The 80 hits, each body in a piece of its own, are opened in turns of 64
        // rows and 16, eight pieces an ask: 10 asks, or 11 where the first turn held rows of the table's other
        // documents too, whose bodies lie in their pages (a question that no count kept beside the rows answers
        // judges every document of its table). Read alone they took 80 asks, and with only the first 64 asked for
        // ahead 24.
        v.memory_of(Some(1));
        v.memory_of(None);
        let (pieces, asks) = v.body_pieces_asked();
        let rows: BTreeSet<RowKey> = match question {
            Question::Core(query) => {
                let hits: Vec<SearchHit> = v.owner(SEARCH, &query, log_place());
                hits.into_iter().map(|hit| hit.key).collect()
            }
            Question::Pack(seek) => {
                let rows: Vec<RowKey> = v.owner(SEEK, &seek, log_place());
                rows.into_iter().collect()
            }
        };
        let (pieces_after, asks_after) = v.body_pieces_asked();
        let (pieces, asks) = (pieces_after - pieces, asks_after - asks);
        assert_eq!(rows, keys, "{reader}");
        assert_eq!(pieces, 80, "{reader}");
        assert!(asks <= 11, "{reader}: 80 pieces in {asks} asks");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The second fix of piece A2: the hits a pack is handed one by one are read while its act has time, and no longer.

/// The records of the two tests below, each a hit of their one question: two turns of the reader of a question's hits,
/// each of the 64 it reads together at most.
const HITS: usize = 128;

/// The vault of [`vault_that_seeks()`] with [`HITS`] records, on a steady clock that moves by a millisecond as the
/// pack's `each` handles a hit, and at no other time.
fn vault_where_a_hit_takes_a_millisecond() -> Vault {
    let clock = MovedByHand::default();
    let steady = Arc::new(clock.clone());
    let (seeking, seeking_body) = seeking();
    let build = Build::default()
        .with_pack(
            seeking.clone(),
            seeking_body.handling(move || clock.later(1)),
        )
        .opening_with(move |opening| opening.ports.steady = Some(steady.clone()));
    let mut v = vault_with(build);
    v.install(&seeking);
    for n in 0..HITS {
        v.keep_record(&format!("{COMMON} tale{n}"), log_place());
    }
    v
}

/// The hits the pack's `each` is handed of one question of `limit` (0: none), in their order, by an act that has
/// `deadline_ms`; and whether its receipt says that the answer is of a part.
fn handed(v: &mut Vault, limit: usize, deadline_ms: Option<u64>) -> (Vec<RowKey>, bool) {
    let seek = Seek {
        words: COMMON.to_owned(),
        tables: vec![TABLE_RECORD],
        limit: limit as u32,
        by_vector: false,
        hit_by_hit: true,
    };
    let frame = ActInput {
        args: postcard::to_allocvec(&seek).expect("plain data"),
        deadline_ms,
        ..ActInput::default()
    };
    let (output, receipt) = done(v.owner_frame(SEEK, frame, log_place()), &SEEK);
    (decode(&output), receipt.partial)
}

#[test]
fn a_packs_find_each_stops_at_a_deadline_passed_inside_its_each() {
    let mut v = vault_where_a_hit_takes_a_millisecond();
    // The act's time is over as its `each` handles a hit of the first turn, and of the second: no hit after that one is
    // read, and the receipt says that the answer is of a part.
    for (limit, last) in [(40, 30), (0, 70)] {
        let (whole, _) = handed(&mut v, limit, None);
        let (given, partial) = handed(&mut v, limit, Some(last as u64));
        assert_eq!((given.len(), partial), (last, true), "limit {limit}");
        assert_eq!(given, whole[..last], "limit {limit}");
    }
}

#[test]
fn a_packs_find_each_with_the_deadline_passed_at_its_last_hit_is_whole_and_not_cut() {
    let mut v = vault_where_a_hit_takes_a_millisecond();
    for (limit, hits) in [(40, 40), (0, HITS)] {
        let (whole, _) = handed(&mut v, limit, None);
        assert_eq!(whole.len(), hits, "limit {limit}");
        // The act's time is over as its `each` handles the last hit: nothing is left to read, so nothing was cut.
        let given = handed(&mut v, limit, Some(hits as u64));
        assert_eq!(given, (whole, false), "limit {limit}");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The word index is made again when an ask needs it (objective 52, after piece A2 and its fix-hold): the ask that is
// told `store.word_index_being_made` leaves the mark "needed" in the open Gate's memory, and the mover's next step
// with budget makes the index again, with no round waited for and the port not asked.

/// A policy that names nothing: a thing nobody names stays where it is.
const NAMES_NOTHING: &str = "finish(JSON.stringify([]));";

/// The Owner's search for `words`, every row it stands for: refused at once with `store.word_index_being_made`,
/// never answered and never waited for.
fn told_being_made(v: &mut Vault, words: &str) {
    let query = SearchQuery {
        words: Some(words.to_owned()),
        vector: None,
        tables: Vec::new(),
        limit: 400,
        inside: Vec::new(),
    };
    match v.owner_answer(SEARCH, &query, log_place()) {
        CallAnswer::Refused { refusal, .. } => {
            let being_made = core_pack_api::rows::store::words::WORD_INDEX_BEING_MADE;
            assert_eq!(refusal.word, being_made, "{words}: {refusal:?}");
        }
        answer => panic!("{words}: answered while the index is being made: {answer:?}"),
    }
}

/// The word index of [`vault_of_words`] let go at a full place by the round's end, and an ask then reads a hundred
/// documents one by one at most: every ask that needs the index is above that bound.
fn words_let_go_above_the_bound(v: &mut Vault) {
    v.memory_of(Some(256 * KIB));
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    assert!(!v.word_index_here());
    assert_eq!(v.let_go_of_word_index(100), 0);
}

#[test]
fn an_ask_told_being_made_makes_the_word_index_again_at_the_movers_next_step() {
    let mut v = vault_of_words();
    // The program that names nothing is kept before the asks are answered, so every answer is over one set of
    // documents.
    let names_nothing = v.keep_record(NAMES_NOTHING, log_place());
    let asked = found(&mut v, "marshwren", 400);
    let one = found(&mut v, "tale123", 400);
    assert_eq!((asked.len(), one.len()), (300, 1));

    // Let go above the bound; then the Owner's policy names nothing, and no answer of the port makes it again.
    words_let_go_above_the_bound(&mut v);
    let record = Id::from_stored(&names_nothing.key).expect("a record's key is its id");
    v.put_setting(keys::POLICY, Value::Text(record.to_hex()));
    let rounds = v.host().gate().text_rounds();
    let (let_go, made) = v.word_index_moves();

    // The ask is told the word at once, and nothing is made while it is answered.
    told_being_made(&mut v, "marshwren");
    assert!(!v.word_index_here());

    // The mover's next step makes it: no round ended, so the port was not asked again.
    let step = std::time::Instant::now();
    v.tick_after(1000);
    let step = step.elapsed();
    assert!(v.word_index_here());
    assert_eq!(v.host().gate().text_rounds(), rounds);
    assert_eq!(v.word_index_moves(), (let_go, made + 1));

    // The same asks answer with the hits and scores of before the letting go.
    assert_eq!(found(&mut v, "marshwren", 400), asked);
    assert_eq!(found(&mut v, "tale123", 400), one);
    // The measure of the hand-in, for whoever runs this test with its output shown.
    println!(
        "the word index over some three hundred documents stood again at the mover's next step after the refused ask: that step took {step:?}"
    );
}

#[test]
fn with_no_ask_above_the_bound_steps_pass_and_nothing_is_made() {
    let mut v = vault_of_words();
    words_let_go_above_the_bound(&mut v);
    let moves = v.word_index_moves();
    // Steps a second apart, then a whole round: no ask was told the word, so none of them makes the index.
    for _ in 0..8 {
        v.tick_after(1000);
    }
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    assert!(!v.word_index_here());
    assert_eq!(v.word_index_moves(), moves);
}

#[test]
fn an_ask_at_or_below_the_bound_while_the_index_is_away_is_answered_from_the_documents_and_makes_nothing()
 {
    let mut v = vault_of_words();
    let asked = found(&mut v, "marshwren", 400);
    let one = found(&mut v, "tale123", 400);
    // Let go at a full place with the mover's own bound, far above the three hundred documents.
    v.memory_of(Some(256 * KIB));
    v.round_of_texts();
    assert!(!v.word_index_here());
    let moves = v.word_index_moves();

    // Each ask is answered from the documents one by one, with the hits and scores of the index: none is told the
    // word, none leaves the mark, and the steps after them make nothing.
    for _ in 0..3 {
        assert_eq!(found(&mut v, "marshwren", 400), asked);
        assert_eq!(found(&mut v, "tale123", 400), one);
        v.tick_after(1000);
    }
    assert!(!v.word_index_here());
    assert_eq!(v.word_index_moves(), moves);
}

#[test]
fn a_policy_that_lets_the_index_go_every_round_meets_at_most_one_making_by_need_a_round() {
    let mut v = vault_of_words();
    let asked = found(&mut v, "marshwren", 400);
    // A place that stays near its end: the Owner's policy lets the word index go at every round's end.
    v.memory_of(Some(256 * KIB));
    let (let_go, made) = v.word_index_moves();
    for round in 1..=3 {
        v.round_of_texts();
        assert_eq!(v.tiers_last_refused(), None);
        assert!(!v.word_index_here(), "round {round}");
        assert_eq!(v.word_index_moves(), (let_go + round, made + round - 1));

        // Every ask is above the bound: the first after the letting go is told the word, once, and the mover's next
        // step makes the index again.
        assert_eq!(v.let_go_of_word_index(100), 0);
        told_being_made(&mut v, "marshwren");
        v.tick_after(1000);
        assert!(v.word_index_here(), "round {round}");
        assert_eq!(v.word_index_moves(), (let_go + round, made + round));

        // Between the making and the round's end every ask is answered by the index, and no step makes it again.
        for _ in 0..3 {
            assert_eq!(found(&mut v, "marshwren", 400), asked, "round {round}");
            v.tick_after(1000);
        }
        assert!(v.word_index_here(), "round {round}");
        assert_eq!(v.word_index_moves(), (let_go + round, made + round));
    }
}

#[test]
fn with_the_port_filler_out_of_force_an_ask_told_being_made_still_makes_the_index_again() {
    let mut v = vault_of_words();
    let asked = found(&mut v, "marshwren", 400);
    words_let_go_above_the_bound(&mut v);
    // The pack that fills the port is taken out of force: no answer of the port can make the index again.
    v.remove_pack(&pack_storage_tiers::PACK);
    let rounds = v.host().gate().text_rounds();
    let (let_go, made) = v.word_index_moves();

    told_being_made(&mut v, "marshwren");
    v.tick_after(1000);
    assert!(v.word_index_here());
    assert_eq!(v.host().gate().text_rounds(), rounds);
    assert_eq!(v.word_index_moves(), (let_go, made + 1));
    assert_eq!(found(&mut v, "marshwren", 400), asked);
}

#[test]
fn the_making_by_need_writes_no_row_and_no_file() {
    let mut v = vault_of_words();
    let asked = found(&mut v, "marshwren", 400);
    words_let_go_above_the_bound(&mut v);
    v.ticks(8);
    told_being_made(&mut v, "marshwren");

    // The store's last commit and its folder as it lies, before the mover's next step and after it.
    let commit = v.host().gate().seq();
    let files = v.files_now();
    v.tick_after(1000);
    assert!(v.word_index_here());
    assert_eq!(v.host().gate().seq(), commit, "no row: no commit");
    let after = v.files_now();
    assert_eq!(
        after.keys().collect::<Vec<_>>(),
        files.keys().collect::<Vec<_>>()
    );
    assert!(
        after == files,
        "no file: every file of the folder holds the bytes it held"
    );

    // The search finds the same.
    assert_eq!(found(&mut v, "marshwren", 400), asked);
}

// Objective 52, piece A3 of the cut: COPIES AND THE COLD UNIT of a moved thing. A tier of several pairs keeps one
// copy of a thing for each pair, each a file of its own; a copy that does not open counts as missing, the next good
// one answers, and the mover writes it again; each copy keeps when it was last read good; a project pinned cold is
// one unit, packed hardest, of which the first thing opened comes at once and the rest wakes.

use core_pack_api::rows::scope::Axis;
use pack_storage_tiers::tiers::COLD;
use std::time::Instant;

/// The Owner's cool tier of the tests below: TWO PAIRS, both in the folder of this disk. A light one, read first
/// (zstd at level 3 in pieces of 128 KiB), and a heavy one (zstd at level 9 in pieces of a megabyte).
fn two_pairs() -> Vec<Pair> {
    let folder = |packing| Pair {
        packing,
        spot: Spot::Folder,
    };
    vec![
        folder(zstd(3, 128 * KIB, false)),
        folder(zstd(9, 1024 * KIB, false)),
    ]
}

/// The Owner changes the Setting `storage.tiers`: cool is [`two_pairs`] from here on.
fn cool_in_two_pairs(v: &mut Vault) {
    let mut tiers = Tiers::shipped();
    for tier in tiers.list.iter_mut().filter(|tier| tier.name == COOL) {
        tier.pairs = two_pairs();
    }
    v.put_setting(keys::TIERS, tiers.to_value());
}

/// A vault with a large file and four long texts, each pinned cool by the Owner: whatever opens them later, the
/// mover is told cool of each.
struct Things {
    v: Vault,
    film: RowKey,
    hash: BlobHash,
    bytes: Vec<u8>,
    keys: Vec<RowKey>,
    texts: Vec<String>,
    bodies: Vec<Vec<u8>>,
}

fn things(seed: u64) -> Things {
    let mut v = vault();
    let bytes = film(seed);
    let (film_key, hash) = v.file("film", &bytes, log_place());
    let texts: Vec<String> = (0..4).map(|n| long_text(n, 6 * KIB as usize)).collect();
    let keys: Vec<RowKey> = texts
        .iter()
        .map(|text| v.keep_record(text, log_place()))
        .collect();
    let bodies = keys.iter().map(|key| opened(&mut v, key)).collect();
    for thing in std::iter::once(&film_key).chain(&keys) {
        pin(&mut v, PinOn::Thing(thing.clone()), Rule::At(COOL.into()));
    }
    Things {
        v,
        film: film_key,
        hash,
        bytes,
        keys,
        texts,
        bodies,
    }
}

/// [`things`] with the Owner's cool tier of two pairs, after the mover went round: each thing in two copies.
fn kept_twice(seed: u64) -> Things {
    let mut all = things(seed);
    cool_in_two_pairs(&mut all.v);
    round(&mut all.v);
    all.v.round_of_texts();
    assert_eq!(all.v.tiers_last_refused(), None);
    assert_eq!(kept(&mut all.v, &all.hash).0, two_pairs());
    all
}

/// The names of the files of `copies`, in their order.
fn files_of(copies: &[proofs_host::copies::CopySeen]) -> Vec<String> {
    let files = copies.iter().map(|copy| copy.file.clone());
    files
        .map(|file| file.expect("a copy in the folder is a file"))
        .collect()
}

/// [`found`] by an act of the Owner's at `place`.
fn found_in(v: &mut Vault, words: &str, limit: u32, place: Place) -> Vec<(RowKey, u32, Vec<u8>)> {
    let query = SearchQuery {
        words: Some(words.to_owned()),
        vector: None,
        tables: Vec::new(),
        limit,
        inside: Vec::new(),
    };
    let hits: Vec<SearchHit> = v.owner(SEARCH, &query, place);
    let hit = |hit: SearchHit| (hit.key, hit.score.to_bits(), hit.row.body);
    hits.into_iter().map(hit).collect()
}

/// [`opened`] by an act of the Owner's at `place`.
fn opened_in(v: &mut Vault, key: &RowKey, place: Place) -> Vec<u8> {
    let seen: Option<SeenRow> = v.owner(READ_ROW, key, place);
    seen.expect("the row is there").row.body
}

/// The Owner starts the project "garden" in the world of the log's place: its place, and its id.
fn garden(v: &mut Vault) -> (Place, Id) {
    let place = v.start_project("garden", log_place().world);
    let Axis::One(project) = place.project else {
        panic!("the place of a project names it");
    };
    (place, project)
}

#[test]
fn a_tier_of_two_pairs_keeps_two_good_copies_of_each_thing() {
    let Things {
        mut v,
        hash,
        bytes,
        keys,
        bodies,
        ..
    } = things(41);
    // Cool as the pack ships it, ONE pair: what the things take of the disk there.
    round(&mut v);
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    assert_eq!(kept(&mut v, &hash).0, at(COOL));
    let one_pair = (kept(&mut v, &hash).1, v.folder_seen().rows_bytes());

    // The Owner's cool tier is two pairs: the mover keeps one copy for each, a file of its own each.
    cool_in_two_pairs(&mut v);
    round(&mut v);
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    let film_copies = v.file_copies(&hash);
    let pairs: Vec<Pair> = film_copies.iter().map(|copy| copy.pair).collect();
    assert_eq!(pairs, two_pairs());
    let good = |copies: &[proofs_host::copies::CopySeen]| {
        let read_good =
            |copy: &proofs_host::copies::CopySeen| !copy.missing && copy.last_read_good > 0;
        copies.iter().all(read_good)
    };
    assert!(good(&film_copies), "{film_copies:?}");
    let film_files = files_of(&film_copies);
    assert_ne!(film_files[0], film_files[1]);
    // The four texts lie together, in two files of bodies: a light one and a heavy one.
    let text_copies = v.text_copies(&keys[0]);
    let pairs: Vec<Pair> = text_copies.iter().map(|copy| copy.pair).collect();
    assert_eq!(pairs, two_pairs());
    assert!(good(&text_copies), "{text_copies:?}");
    for key in &keys {
        assert_eq!(v.text_copies(key), text_copies);
    }
    let text_files = files_of(&text_copies);
    assert_ne!(text_files[0], text_files[1]);
    let two = (kept(&mut v, &hash).1, v.folder_seen().rows_bytes());
    assert!(
        two.0 > one_pair.0 && two.1 > one_pair.1,
        "{one_pair:?} {two:?}"
    );
    println!(
        "MEASURED disk of a thing in one pair and in two: a large file of {} bytes takes {} bytes in one pair \
         (cool, zstd 9 in pieces of 1 MiB) and {} in two (with zstd 3 in pieces of 128 KiB), and the files of rows \
         and of bodies of a vault with four texts of 6 KiB take {} bytes with the texts in one pair and {} in two",
        bytes.len(),
        one_pair.0,
        two.0,
        one_pair.1,
        two.1
    );

    // EACH copy is good: with the first set aside every thing opens from the second, and with the second set
    // aside from the first.
    for which in 0..2 {
        v.close();
        v.machine.set_aside(&film_files[which]);
        v.machine.set_aside(&text_files[which]);
        v.reopen();
        assert!(v.open_file("film", log_place()) == bytes, "copy {which}");
        for (key, body) in keys.iter().zip(&bodies) {
            assert_eq!(&opened(&mut v, key), body, "copy {which}");
        }
        v.close();
        v.machine.put_back(&film_files[which]);
        v.machine.put_back(&text_files[which]);
    }
    v.reopen();
    assert_eq!(files_of(&v.file_copies(&hash)), film_files);
    assert_eq!(files_of(&v.text_copies(&keys[0])), text_files);
    let seen = v.folder_seen();
    assert!(seen.nothing_left_over());
    assert_eq!(seen.files_of_pieces().len(), 2);
    assert_eq!(seen.unpacked.unopened, 0);
}

#[test]
fn a_move_into_two_copies_stopped_at_any_step_still_has_all_it_had_before_the_switch() {
    let mut v = vault();
    let bytes = film(42);
    let (_, hash) = v.file("film", &bytes, log_place());
    let keys: Vec<RowKey> = (0..3)
        .map(|n| v.keep_record(&long_text(n, 6 * KIB as usize), log_place()))
        .collect();
    round(&mut v);
    assert_eq!(kept(&mut v, &hash).0, at(WARM));
    let now = Moment(v.now());
    v.close();

    // The Store's one way to move, at the Store's own door, into TWO copies, on files that stop it after a named
    // step: 1 the move begun, 2 and 3 both copies written under temporary names, 4 both in place under their names
    // and read back, 5 the journal with the new list written beside the old, 6 THE SWITCH, 7 the old files gone.
    let (two, warm) = (copies(&two_pairs()), copies(&at(WARM)));
    let packings: Vec<_> = two.iter().map(|copy| copy.packing).collect();
    for step in 1..=7 {
        let (store, mut w) = v.machine.closed_store_writing();
        // The journal's records become a file first, not stopped: the steps that follow are the moves' own.
        w.compact().expect("the compaction");
        let before = store.large_kept(&hash).expect("the file is kept");
        let rows: Vec<_> = keys.iter().map(|key| store.snapshot().get(key)).collect();
        let texts_before: Vec<_> = keys.iter().map(|key| store.text_kept(key)).collect();
        assert!(rows.iter().all(Option::is_some), "step {step}");
        assert!(w.stop_after_compaction_step(step), "step {step}");
        let stopped = w.move_large(&hash, &two, now);
        assert!(stopped.is_err(), "step {step}: {stopped:?}");
        drop((store, w));
        let (store, mut w) = v.machine.closed_store_writing();
        assert!(w.stop_after_compaction_step(step), "step {step}");
        let stopped = w.move_texts_to(&keys, &packings, now);
        assert!(stopped.is_err(), "step {step}: {stopped:?}");
        drop((store, w));

        // The machine starts again: every byte is there, as it was kept before the switch or in two copies after
        // it; never nothing.
        let (store, mut w) = v.machine.closed_store_writing();
        let read = store.blob(&hash).expect("the file reads");
        assert!(read.as_deref() == Some(&bytes[..]), "step {step}");
        let read: Vec<_> = keys.iter().map(|key| store.snapshot().get(key)).collect();
        assert_eq!(read, rows, "step {step}");
        assert_eq!(store.unread_since(0), None, "step {step}");
        let after = store.large_kept(&hash).expect("the file is kept");
        let texts_after: Vec<_> = keys.iter().map(|key| store.text_kept(key)).collect();
        if step < 6 {
            assert_eq!(after, before, "step {step}");
            assert_eq!(texts_after, texts_before, "step {step}");
        } else {
            let pairs: Vec<_> = after.copies.iter().map(|copy| copy.pair).collect();
            assert_eq!(pairs, two, "step {step}");
            for kept in texts_after.iter().flatten() {
                let pairs: Vec<_> = kept.copies.iter().map(|copy| copy.pair).collect();
                assert_eq!(pairs, two, "step {step}");
                assert_eq!(kept.files.len(), 2, "step {step}");
            }
            // Back for the next step, by the same way, not stopped.
            w.move_large(&hash, &warm, now).expect("the move back");
            let back = w.move_texts(&keys, None, now).expect("the move back");
            assert_eq!(back.moved, 3, "step {step}");
        }
        drop((store, w));
        // Nothing of the moves cut short lies in the folder: the one file of pieces, and no other.
        let seen = v.machine.folder_seen();
        assert_eq!(seen.files_of_pieces().len(), 1, "step {step}");
        assert!(seen.staged.is_empty(), "step {step}: {:?}", seen.staged);
        assert!(seen.nothing_left_over(), "step {step}");
    }
    v.reopen();
    assert_eq!(kept(&mut v, &hash).0, at(WARM));
    assert!(v.open_file("film", log_place()) == bytes);
    for key in &keys {
        assert_eq!(v.text_kept(key).and_then(|kept| kept.1), None);
    }
}

#[test]
fn one_byte_changed_in_the_first_copy_opens_the_thing_from_the_second() {
    let Things {
        mut v,
        hash,
        bytes,
        keys,
        bodies,
        ..
    } = kept_twice(43);
    let asked = found(&mut v, COMMON, 10);
    assert_eq!(asked.len(), keys.len());
    let (film_files, text_files) = (
        files_of(&v.file_copies(&hash)),
        files_of(&v.text_copies(&keys[0])),
    );
    // The disk went bad under the first copy of each: one byte of its file is another.
    v.close();
    v.machine.change_one_byte_of(&film_files[0]);
    v.machine.change_one_byte_of(&text_files[0]);
    v.reopen();

    // Every thing opens the same bytes, and the search gives the same hits with the same scores and rows.
    assert!(v.open_file("film", log_place()) == bytes);
    for (key, body) in keys.iter().zip(&bodies) {
        assert_eq!(&opened(&mut v, key), body);
    }
    assert_eq!(found(&mut v, COMMON, 10), asked);
    // It was the second copy that answered: the first counts as missing, and the list names both as before.
    let film_copies = v.file_copies(&hash);
    assert_eq!(files_of(&film_copies), film_files);
    let missing: Vec<bool> = film_copies.iter().map(|copy| copy.missing).collect();
    assert_eq!(missing, [true, false]);
    for key in &keys {
        let text_copies = v.text_copies(key);
        assert_eq!(files_of(&text_copies), text_files);
        let missing: Vec<bool> = text_copies.iter().map(|copy| copy.missing).collect();
        assert_eq!(missing, [true, false]);
    }
    // Nothing was removed for it: both files of each lie in the folder.
    v.close();
    let seen = v.machine.folder_seen();
    for file in film_files.iter().chain(&text_files) {
        assert!(seen.names.contains(file), "{file}");
    }
    assert!(seen.nothing_left_over());
}

#[test]
fn a_copy_that_does_not_open_counts_as_missing_and_the_mover_writes_it_again_and_removes_nothing() {
    let Things {
        mut v,
        hash,
        bytes,
        keys,
        bodies,
        ..
    } = kept_twice(44);
    let asked = found(&mut v, COMMON, 10);
    let (film_files, text_files) = (
        files_of(&v.file_copies(&hash)),
        files_of(&v.text_copies(&keys[0])),
    );
    // The first copy of the large file is not there any more, and the first copy of the texts does not open.
    v.close();
    v.machine.take_away(&film_files[0]);
    v.machine.change_one_byte_of(&text_files[0]);
    v.reopen();
    assert!(v.open_file("film", log_place()) == bytes);
    for (key, body) in keys.iter().zip(&bodies) {
        assert_eq!(&opened(&mut v, key), body);
    }
    // Each counts as missing; the entry of the list and the other copy stay as they are.
    let film_copies = v.file_copies(&hash);
    assert_eq!(files_of(&film_copies), film_files);
    assert!(
        film_copies[0].missing && !film_copies[1].missing,
        "{film_copies:?}"
    );
    let text_copies = v.text_copies(&keys[0]);
    assert_eq!(files_of(&text_copies), text_files);
    assert!(
        text_copies[0].missing && !text_copies[1].missing,
        "{text_copies:?}"
    );

    // The mover writes the missing copy as it writes any other: by the one way to move.
    round(&mut v);
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    let film_copies = v.file_copies(&hash);
    let pairs: Vec<Pair> = film_copies.iter().map(|copy| copy.pair).collect();
    assert_eq!(pairs, two_pairs());
    assert!(
        film_copies.iter().all(|copy| !copy.missing),
        "{film_copies:?}"
    );
    for key in &keys {
        let text_copies = v.text_copies(key);
        let pairs: Vec<Pair> = text_copies.iter().map(|copy| copy.pair).collect();
        assert_eq!(pairs, two_pairs());
        assert!(
            text_copies.iter().all(|copy| !copy.missing),
            "{text_copies:?}"
        );
    }
    // Nothing was removed or dropped: every thing is there and opens the same bytes, the search gives what it
    // gave, and every piece of the folder opens again.
    assert!(v.open_file("film", log_place()) == bytes);
    for (key, body) in keys.iter().zip(&bodies) {
        assert_eq!(&opened(&mut v, key), body);
    }
    assert_eq!(found(&mut v, COMMON, 10), asked);
    let seen = v.folder_seen();
    assert_eq!(seen.unpacked.unopened, 0);
    assert_eq!(seen.files_of_pieces().len(), 2);
    assert!(seen.nothing_left_over());
    // Each of the two copies written is good alone.
    let (film_files, text_files) = (
        files_of(&v.file_copies(&hash)),
        files_of(&v.text_copies(&keys[0])),
    );
    v.close();
    v.machine.set_aside(&film_files[1]);
    v.machine.set_aside(&text_files[1]);
    v.reopen();
    assert!(v.open_file("film", log_place()) == bytes);
    assert_eq!(opened(&mut v, &keys[0]), bodies[0]);
}

#[test]
fn each_copy_keeps_when_it_was_last_read_good_and_a_check_of_a_copy_is_no_use() {
    let Things {
        mut v,
        film,
        hash,
        bytes,
        keys,
        bodies,
        ..
    } = things(45);
    cool_in_two_pairs(&mut v);
    let used = (v.last_use_of(&film), v.last_use_of(&keys[0]));
    // The mover writes both copies of each and reads each back, hashed: every copy says when. Its reading is a
    // check, and no use of the thing.
    v.machine.later(DAY);
    round(&mut v);
    v.round_of_texts();
    let moved = v.file_copies(&hash);
    let text_moved = v.text_copies(&keys[0]);
    assert_eq!((moved.len(), text_moved.len()), (2, 2));
    let read_good = |copy: &proofs_host::copies::CopySeen| copy.last_read_good > 0;
    assert!(moved.iter().chain(&text_moved).all(read_good));
    assert_eq!((v.last_use_of(&film), v.last_use_of(&keys[0])), used);

    // Three days on the Owner opens each: the copy that answered was hashed at that read and says so; the other
    // copy keeps its own moment. FOR EACH COPY.
    v.machine.later(3 * DAY);
    let at = v.now();
    assert!(v.open_file("film", log_place()) == bytes);
    assert_eq!(opened(&mut v, &keys[0]), bodies[0]);
    let read = v.file_copies(&hash);
    assert!(read[0].last_read_good >= at, "{read:?}");
    assert_eq!(read[1], moved[1]);
    let text_read = v.text_copies(&keys[0]);
    assert!(text_read[0].last_read_good >= at, "{text_read:?}");
    assert_eq!(text_read[1], text_moved[1]);
    // That opening was a use of the thing.
    let used = (v.last_use_of(&film), v.last_use_of(&keys[0]));
    assert!(used.0.is_some_and(|used| used.0 >= at), "{used:?}");
    assert!(used.1.is_some_and(|used| used.0 >= at), "{used:?}");

    // IN BATCHES, with the marks of last use: they are written as the vault closes, and stand after an open.
    v.reopen();
    assert_eq!(v.file_copies(&hash), read);
    assert_eq!(v.text_copies(&keys[0]), text_read);

    // A CHECK OF A COPY IS NO USE: a day on the Store reads the file by its door for large bytes and hashes it.
    // The copy read says when; the thing's last use is where the Owner's opening left it.
    v.tick_after(DAY);
    let checked_at = v.now();
    let whole = Instant::now();
    assert!(v.file_bytes(&hash).as_deref() == Some(&bytes[..]));
    let whole = whole.elapsed();
    let checked = v.file_copies(&hash);
    assert!(checked[0].last_read_good >= checked_at, "{checked:?}");
    assert_eq!(checked[1], moved[1]);
    assert_eq!(v.last_use_of(&film), used.0);
    let hashing = Instant::now();
    let hashed = BlobHash::of(&bytes);
    let hashing = hashing.elapsed();
    assert!(hashed == hash);
    println!(
        "MEASURED cost of a check of a copy at a read: the check is the hash of the plain bytes, {hashing:?} for \
         {} bytes, within a read of the whole file (unsealed and unpacked) of {whole:?}",
        bytes.len()
    );
}

#[test]
fn an_erase_takes_every_copy() {
    let Things {
        mut v,
        film,
        hash,
        bytes,
        keys,
        texts,
        bodies,
    } = kept_twice(46);
    let (needle, other_needle, film_needle) = (
        &texts[0].as_bytes()[KIB as usize..][..64],
        &texts[1].as_bytes()[KIB as usize..][..64],
        &bytes[..64],
    );
    let seen = v.folder_seen();
    assert!(seen.unpacked.holds(needle) && seen.unpacked.holds(other_needle));
    assert!(seen.unpacked.holds(film_needle));
    assert_eq!(seen.files_of_pieces().len(), 2);

    // The Owner erases one text, through the Gate: no piece of the folder holds a run of its bytes, in neither
    // file of bodies; the others are as they were, in two copies, and open the same bytes.
    v.erase(&keys[0], log_place());
    assert_eq!(v.text_kept(&keys[0]), None);
    let seen = v.folder_seen();
    assert!(!seen.unpacked.holds(needle));
    assert!(seen.unpacked.holds(other_needle));
    assert!(seen.nothing_left_over());
    assert_eq!(seen.unpacked.unopened, 0);
    let left = v.text_copies(&keys[1]);
    let pairs: Vec<Pair> = left.iter().map(|copy| copy.pair).collect();
    assert_eq!(pairs, two_pairs());
    assert!(left.iter().all(|copy| !copy.missing), "{left:?}");
    assert_eq!(opened(&mut v, &keys[1]), bodies[1]);

    // The Store's part of an erase of the large file, at the Store's own door: both copies go.
    v.close();
    let (store, mut w) = v.machine.closed_store_writing();
    let since = store.snapshot().seq();
    let delete = Change {
        expects: Vec::new(),
        ops: vec![Op::Delete { key: film }],
    };
    w.apply(delete).expect("the row is deleted");
    w.compact_erasing(since).expect("the erase is done");
    assert_eq!(store.blob(&hash).expect("the Store reads"), None);
    assert_eq!(store.large_kept(&hash), None);
    drop((store, w));
    let seen = v.machine.folder_seen();
    assert!(seen.files_of_pieces().is_empty());
    assert!(seen.staged.is_empty(), "{:?}", seen.staged);
    assert!(!seen.unpacked.holds(film_needle));
    assert!(!seen.unpacked.holds(needle));
    assert!(seen.unpacked.holds(other_needle));
    assert!(seen.nothing_left_over());
    v.reopen();
    assert_eq!(v.file_kept(&hash), None);
    assert_eq!(opened(&mut v, &keys[1]), bodies[1]);
}

#[test]
fn an_owners_change_of_a_tier_is_carried_out_in_the_background_and_no_answer_changes_meanwhile() {
    let Things {
        mut v,
        hash,
        bytes,
        keys,
        bodies,
        ..
    } = things(47);
    let other = film(48);
    let (other_key, other_hash) = v.file("other", &other, log_place());
    pin(&mut v, PinOn::Thing(other_key), Rule::At(COOL.into()));
    round(&mut v);
    v.round_of_texts();
    assert_eq!(kept(&mut v, &hash).0, at(COOL));
    assert_eq!(kept(&mut v, &other_hash).0, at(COOL));
    let asked = found(&mut v, COMMON, 10);
    let one = found(&mut v, "tale2", 10);
    let answers = |v: &mut Vault| {
        assert!(v.open_file("film", log_place()) == bytes);
        assert!(v.open_file("other", log_place()) == other);
        for (key, body) in keys.iter().zip(&bodies) {
            assert_eq!(&opened(v, key), body);
        }
        assert_eq!(found(v, COMMON, 10), asked);
        assert_eq!(found(v, "tale2", 10), one);
    };

    // The Owner changes the tier: cool is two pairs from here on. His act moves nothing, and every answer is as
    // it was.
    cool_in_two_pairs(&mut v);
    assert_eq!(kept(&mut v, &hash).0, at(COOL));
    assert_eq!(kept(&mut v, &other_hash).0, at(COOL));
    for key in &keys {
        assert_eq!(v.text_kept(key).and_then(|kept| kept.1), Some(cool_pair()));
    }
    answers(&mut v);

    // The mover carries it out, in the background: a tick that may take ONE step of its budget moves one file,
    // and the pass is cut. Half done, every answer is as it was.
    let in_two = |v: &mut Vault| [hash, other_hash].map(|hash| kept(v, &hash).0 == two_pairs());
    v.machine.later(2 * HOUR);
    let mut ticks = 0;
    while in_two(&mut v) == [false, false] {
        ticks += 1;
        assert!(ticks <= 256, "no tick of one step reached the mover");
        v.tick_of_steps(1000, 1);
    }
    assert_ne!(in_two(&mut v), [true, true], "the pass was cut");
    answers(&mut v);

    // The rounds go on, and the change is carried out whole: each thing in two copies, every answer as it was,
    // also after a close and an open.
    round(&mut v);
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    assert_eq!(in_two(&mut v), [true, true]);
    for key in &keys {
        let pairs: Vec<Pair> = v.text_copies(key).iter().map(|copy| copy.pair).collect();
        assert_eq!(pairs, two_pairs());
    }
    answers(&mut v);
    v.reopen();
    answers(&mut v);
    assert!(v.folder_seen().nothing_left_over());
}

#[test]
fn taking_out_every_shipped_pin_changes_no_answer() {
    let Things {
        mut v,
        hash,
        bytes,
        keys,
        bodies,
        ..
    } = kept_twice(49);
    let asked = found(&mut v, COMMON, 10);
    let one = found(&mut v, "tale1", 10);
    let how = |v: &mut Vault| {
        let texts: Vec<_> = keys.iter().map(|key| v.text_kept(key)).collect();
        (kept(v, &hash), texts)
    };
    let kept_before = how(&mut v);

    // The Owner takes out every pin the pack ships (all hot: grants, people, Settings, the lists of words).
    let shipped = pack_storage_tiers::pins::shipped();
    assert!(!shipped.is_empty());
    for pin in shipped {
        let dropped: PinDropped = v.owner(verbs::PIN_DROP, &pin.on, log_place());
        let was = PinDropped {
            was: pin.rule,
            shipped: true,
        };
        assert_eq!(dropped, was);
    }
    // The mover goes round with none of them in force: nothing is refused, every thing is kept as it was, opens
    // the same bytes, and the search gives the same hits with the same scores and rows, also after an open.
    round(&mut v);
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    assert_eq!(how(&mut v), kept_before);
    for again in 0..2 {
        assert!(v.open_file("film", log_place()) == bytes, "{again}");
        for (key, body) in keys.iter().zip(&bodies) {
            assert_eq!(&opened(&mut v, key), body, "{again}");
        }
        assert_eq!(found(&mut v, COMMON, 10), asked, "{again}");
        assert_eq!(found(&mut v, "tale1", 10), one, "{again}");
        v.reopen();
    }
}

#[test]
fn a_project_pinned_cold_becomes_one_unit_hardest_packed_and_search_finds_its_things_as_before() {
    let mut v = vault();
    let (place, project) = garden(&mut v);
    let keys: Vec<RowKey> = (0..6)
        .map(|n| v.keep_record(&long_text(n, 6 * KIB as usize), place))
        .collect();
    let outside = v.keep_record(&long_text(9, 6 * KIB as usize), log_place());
    let bytes = film(50);
    let (_, hash) = v.file("film", &bytes, place);
    let bodies: Vec<Vec<u8>> = keys
        .iter()
        .map(|key| opened_in(&mut v, key, place))
        .collect();
    let asked = found_in(&mut v, COMMON, 20, place);
    assert!(asked.len() >= keys.len(), "{}", asked.len());
    let one = found_in(&mut v, "tale3", 20, place);
    assert_eq!(one.len(), 1);

    // A person's act: the Owner pins the project cold. The mover gathers the bodies of its rows into ONE UNIT.
    pin(&mut v, PinOn::Project(project), Rule::At(COLD.into()));
    round(&mut v);
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    let cold = at(COLD);
    let unit = v.text_copies(&keys[0]);
    assert_eq!(unit.len(), 1, "{unit:?}");
    assert_eq!(unit[0].pair, cold[0]);
    assert!(unit[0].pair.packing.one_unit);
    for key in &keys {
        assert_eq!(v.text_copies(key), unit, "one file holds the unit");
    }
    // Hardest packed: no tier the pack ships packs at a higher level.
    let shipped = Tiers::shipped();
    let levels = shipped.list.iter().flat_map(|tier| tier.pairs.iter());
    let hardest = levels.map(|pair| pair.packing.level).max();
    assert_eq!(Some(unit[0].pair.packing.level), hardest);
    // A text outside the project is no thing of the unit, and the project's large file is a unit of its own.
    assert!(v.text_copies(&outside).is_empty());
    assert_eq!(kept(&mut v, &hash).0, cold);

    // The key, the place, the stamp, the kind and the words stayed: the search finds the project's things as
    // before, the same hits, scores and rows, also where no page and no piece is at hand.
    v.memory_of(Some(1));
    v.memory_of(None);
    assert_eq!(found_in(&mut v, COMMON, 20, place), asked);
    assert_eq!(found_in(&mut v, "tale3", 20, place), one);
    for (key, body) in keys.iter().zip(&bodies) {
        assert_eq!(&opened_in(&mut v, key, place), body);
    }
    assert!(v.open_file("film", place) == bytes);

    // A text that comes to the project later joins the unit: one file holds them all again, and a round after
    // that moves nothing.
    let late = v.keep_record(&long_text(7, 6 * KIB as usize), place);
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    let unit = v.text_copies(&late);
    assert_eq!(unit.len(), 1, "{unit:?}");
    for key in &keys {
        assert_eq!(files_of(&v.text_copies(key)), files_of(&unit));
    }
    v.round_of_texts();
    assert_eq!(files_of(&v.text_copies(&late)), files_of(&unit));
    for (key, body) in keys.iter().zip(&bodies) {
        assert_eq!(&opened_in(&mut v, key, place), body);
    }
    let seen = v.folder_seen();
    assert!(seen.nothing_left_over());
    assert_eq!(seen.unpacked.unopened, 0);
}

#[test]
fn the_first_thing_opened_of_a_cold_unit_comes_at_once_and_the_whole_unit_wakes() {
    let mut v = vault();
    // The Owner's cold tier packs in pieces of four kibibytes: a body of six lies alone in its piece, so the unit
    // of these texts is as many pieces as it has things.
    let mut tiers = Tiers::shipped();
    for tier in tiers.list.iter_mut().filter(|tier| tier.name == COLD) {
        tier.pairs = vec![Pair {
            packing: zstd(19, 4 * KIB, true),
            spot: Spot::Folder,
        }];
    }
    v.put_setting(keys::TIERS, tiers.to_value());
    let (place, project) = garden(&mut v);
    let keys: Vec<RowKey> = (0..24)
        .map(|n| v.keep_record(&long_text(n, 6 * KIB as usize), place))
        .collect();
    let bodies: Vec<Vec<u8>> = keys
        .iter()
        .map(|key| opened_in(&mut v, key, place))
        .collect();
    pin(&mut v, PinOn::Project(project), Rule::At(COLD.into()));
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    let unit = v.text_copies(&keys[0]);
    assert_eq!(unit.len(), 1, "{unit:?}");
    assert!(unit[0].pair.packing.one_unit);
    for key in &keys {
        assert_eq!(v.text_copies(key), unit);
    }

    // The unit sleeps: no piece of it is at hand (after an open with memory free the pieces are, so the one number
    // of memory was a byte for a moment, as in piece A2's proofs). The first thing opened comes AT ONCE, with its
    // one piece and no other.
    v.reopen();
    v.memory_of(Some(1));
    v.memory_of(None);
    let (asleep, _) = v.body_pieces_asked();
    let first = Instant::now();
    assert_eq!(opened_in(&mut v, &keys[5], place), bodies[5]);
    let first = first.elapsed();
    let (after_first, _) = v.body_pieces_asked();
    assert_eq!(
        after_first - asleep,
        1,
        "the first thing came with its one piece"
    );

    // THE WHOLE UNIT WAKES at the next tick: its other pieces are read, and from then on no thing of it asks the
    // disk for a piece.
    let wake = Instant::now();
    v.tick_after(1000);
    let wake = wake.elapsed();
    let (awake, _) = v.body_pieces_asked();
    assert!(awake - after_first >= 20, "{}", awake - after_first);
    for (key, body) in keys.iter().zip(&bodies) {
        assert_eq!(&opened_in(&mut v, key, place), body);
    }
    assert_eq!(
        v.body_pieces_asked().0,
        awake,
        "a thing of a unit awake asked the disk"
    );
    println!(
        "MEASURED first open of a cold unit's thing and the whole unit's wake: a unit of {} texts of 6 KiB, {} \
         bytes on the disk in {} pieces (zstd 19, pieces of 4 KiB), in a temporary folder of this machine with \
         nothing else running in the vault: the first thing opened in {first:?} through the Gate (one piece), and \
         the wake, one tick, read the other {} pieces in {wake:?}",
        keys.len(),
        unit[0].bytes,
        awake - asleep,
        awake - after_first
    );
}

#[test]
fn a_thing_erased_while_cool_or_cold_is_in_no_file_of_the_folder_and_a_sleeping_units_erase_reaches_it()
 {
    let mut v = vault();
    let (place, project) = garden(&mut v);
    let texts = [1, 2, 3].map(|n| long_text(n, 6 * KIB as usize));
    let cool_key = v.keep_record(&texts[0], log_place());
    let cold_key = v.keep_record(&texts[1], place);
    let stays_key = v.keep_record(&texts[2], place);
    let stays_body = opened_in(&mut v, &stays_key, place);
    pin(
        &mut v,
        PinOn::Thing(cool_key.clone()),
        Rule::At(COOL.into()),
    );
    pin(&mut v, PinOn::Project(project), Rule::At(COLD.into()));
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    assert_eq!(
        v.text_kept(&cool_key).and_then(|kept| kept.1),
        Some(cool_pair())
    );
    let unit = v.text_copies(&cold_key);
    assert_eq!(unit.len(), 1, "{unit:?}");
    assert!(unit[0].pair.packing.one_unit);
    assert_eq!(v.text_copies(&stays_key), unit);
    let needles = [0, 1, 2].map(|n| &texts[n].as_bytes()[KIB as usize..][..64]);
    // The folder is looked at closed and the vault opened again: the unit sleeps, no piece of it at hand.
    let seen = v.folder_seen();
    assert!(needles.iter().all(|needle| seen.unpacked.holds(needle)));

    // The Owner erases the cool text and one thing of the sleeping unit, through the Gate.
    v.erase(&cool_key, log_place());
    v.erase(&cold_key, place);
    assert_eq!(v.text_kept(&cool_key), None);
    assert_eq!(v.text_kept(&cold_key), None);

    // No piece of any file of the folder holds a run of the bytes of either; the unit's other thing is in it as
    // it was, cold, one unit, and opens the same bytes.
    let seen = v.folder_seen();
    assert!(!seen.unpacked.holds(needles[0]), "the cool text");
    assert!(
        !seen.unpacked.holds(needles[1]),
        "the thing of the sleeping unit"
    );
    assert!(seen.unpacked.holds(needles[2]));
    assert!(seen.nothing_left_over());
    assert_eq!(seen.unpacked.unopened, 0);
    let left = v.text_copies(&stays_key);
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(left[0].pair.packing.one_unit && !left[0].missing);
    assert_eq!(opened_in(&mut v, &stays_key, place), stays_body);
}

// The fix-hold of piece A3: A MISSING COPY IS A REASON TO MOVE A THING, whichever of a row's files it is in and
// however the thing came to its tier, by a pin or by the policy. The port is told the pairs the list names, and the
// mover writes a thing that lacks a copy again at those pairs unless it is told others.

#[test]
fn a_missing_copy_of_the_first_of_two_files_of_a_row_is_written_again() {
    let mut v = vault();
    // One row with two large files, pinned cool, cool in two pairs. The mover takes a row's files in the Store's
    // order, that of their hashes: `first` is the first of them there. It is filed last, so the row names it and
    // the Owner's opening of the row reads it.
    let (mut first, mut second) = (film(61), film(62));
    if BlobHash::of(&second) < BlobHash::of(&first) {
        std::mem::swap(&mut first, &mut second);
    }
    let (_, second_hash) = v.file("album", &second, log_place());
    let (album, first_hash) = v.file("album", &first, log_place());
    pin(&mut v, PinOn::Thing(album), Rule::At(COOL.into()));
    cool_in_two_pairs(&mut v);
    round(&mut v);
    assert_eq!(v.tiers_last_refused(), None);
    assert_eq!(kept(&mut v, &first_hash).0, two_pairs());
    assert_eq!(kept(&mut v, &second_hash).0, two_pairs());
    let first_files = files_of(&v.file_copies(&first_hash));
    let second_files = files_of(&v.file_copies(&second_hash));

    // The disk went bad under the first copy of the FIRST file, and the Owner opens it: the second copy answers,
    // and the first counts as missing. The row's last file has both its copies good.
    v.close();
    v.machine.change_one_byte_of(&first_files[0]);
    v.reopen();
    assert!(v.open_file("album", log_place()) == first);
    let missing = |v: &mut Vault, hash: &BlobHash| -> Vec<bool> {
        let copies = v.file_copies(hash);
        copies.iter().map(|copy| copy.missing).collect()
    };
    assert_eq!(missing(&mut v, &first_hash), [true, false]);
    assert_eq!(missing(&mut v, &second_hash), [false, false]);

    // A round: the first file is written again, both copies of it; the last, kept as the row is told, lies in
    // the files it had.
    round(&mut v);
    assert_eq!(v.tiers_last_refused(), None);
    for hash in [first_hash, second_hash] {
        assert_eq!(kept(&mut v, &hash).0, two_pairs());
        assert_eq!(missing(&mut v, &hash), [false, false]);
    }
    let first_again = files_of(&v.file_copies(&first_hash));
    assert!(!first_again.contains(&first_files[0]), "{first_again:?}");
    assert_eq!(files_of(&v.file_copies(&second_hash)), second_files);
    // Nothing was removed: both files of the row are there and open the same bytes, and every piece of the four
    // files of pieces in the folder opens.
    assert!(v.open_file("album", log_place()) == first);
    assert!(v.file_bytes(&second_hash).as_deref() == Some(&second[..]));
    let seen = v.folder_seen();
    assert_eq!(seen.unpacked.unopened, 0);
    assert_eq!(seen.files_of_pieces().len(), 4);
    assert!(seen.nothing_left_over());
    // The copy written again is good alone.
    v.close();
    v.machine.set_aside(&first_again[1]);
    v.reopen();
    assert!(v.open_file("album", log_place()) == first);
}

#[test]
fn a_thing_the_policy_cooled_with_no_pin_gets_its_missing_copy_back() {
    let mut v = vault();
    let bytes = film(63);
    let (_, hash) = v.file("film", &bytes, log_place());
    cool_in_two_pairs(&mut v);
    // No pin is on it. Unused past the 90 days of `storage.cool_after_days`, the shipped policy names it cool: a
    // copy for each of the two pairs.
    v.machine.later(91 * DAY);
    round(&mut v);
    assert_eq!(v.tiers_last_refused(), None);
    assert_eq!(kept(&mut v, &hash).0, two_pairs());
    let files = files_of(&v.file_copies(&hash));

    // The first copy goes bad and the Owner opens the file: the second copy answers. That opening is a use of the
    // thing, so the policy names it nothing in the round that follows.
    v.close();
    v.machine.change_one_byte_of(&files[0]);
    v.reopen();
    assert!(v.open_file("film", log_place()) == bytes);
    let copies = v.file_copies(&hash);
    assert!(copies[0].missing && !copies[1].missing, "{copies:?}");

    // The round, tick by tick: after each the thing is kept at cool's two pairs, never at warm's one.
    for ms in [HOUR, HOUR, 1000] {
        v.tick_after(ms);
        assert_eq!(kept(&mut v, &hash).0, two_pairs());
    }
    assert_eq!(v.tiers_last_refused(), None);
    // The missing copy was written again: two good copies, the first in a file of its own name.
    let copies = v.file_copies(&hash);
    assert!(copies.iter().all(|copy| !copy.missing), "{copies:?}");
    let again = files_of(&copies);
    assert!(!again.contains(&files[0]), "{again:?}");
    assert!(v.open_file("film", log_place()) == bytes);
    let seen = v.folder_seen();
    assert_eq!(seen.unpacked.unopened, 0);
    assert_eq!(seen.files_of_pieces().len(), 2);
    assert!(seen.nothing_left_over());
    // The copy written again is good alone.
    v.close();
    v.machine.set_aside(&again[1]);
    v.reopen();
    assert!(v.open_file("film", log_place()) == bytes);
}

#[test]
fn a_missing_body_copy_is_written_again_as_a_large_files_is() {
    let mut v = vault();
    let keys: Vec<RowKey> = (0..4)
        .map(|n| v.keep_record(&long_text(n, 6 * KIB as usize), log_place()))
        .collect();
    let bodies: Vec<Vec<u8>> = keys.iter().map(|key| opened(&mut v, key)).collect();
    cool_in_two_pairs(&mut v);
    // No pin is on them. Unused past the age, the shipped policy names each cool: each body lies in two files of
    // bodies, a copy for each pair.
    v.machine.later(91 * DAY);
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    let pairs_of = |v: &mut Vault, key: &RowKey| -> Vec<Pair> {
        let copies = v.text_copies(key);
        copies.iter().map(|copy| copy.pair).collect()
    };
    for key in &keys {
        assert_eq!(pairs_of(&mut v, key), two_pairs());
    }
    let files = files_of(&v.text_copies(&keys[0]));

    // The first copy is not there any more, and the Owner opens each text: the second copy answers, and that
    // opening is a use, so the policy names the texts nothing in the round that follows.
    v.close();
    v.machine.take_away(&files[0]);
    v.reopen();
    for (key, body) in keys.iter().zip(&bodies) {
        assert_eq!(&opened(&mut v, key), body);
        let copies = v.text_copies(key);
        assert!(copies[0].missing && !copies[1].missing, "{copies:?}");
    }

    // A round: each body is cool as it was, in two good copies, the missing one written again from the other.
    v.round_of_texts();
    assert_eq!(v.tiers_last_refused(), None);
    for key in &keys {
        assert_eq!(pairs_of(&mut v, key), two_pairs());
        let copies = v.text_copies(key);
        assert!(copies.iter().all(|copy| !copy.missing), "{copies:?}");
    }
    let again = files_of(&v.text_copies(&keys[0]));
    assert!(!again.contains(&files[0]), "{again:?}");
    let seen = v.folder_seen();
    assert_eq!(seen.unpacked.unopened, 0);
    assert!(seen.nothing_left_over());
    // Nothing was removed, and the copy written again is good alone: every text opens the same bytes from it.
    v.close();
    v.machine.set_aside(&again[1]);
    v.reopen();
    for (key, body) in keys.iter().zip(&bodies) {
        assert_eq!(&opened(&mut v, key), body);
    }
}

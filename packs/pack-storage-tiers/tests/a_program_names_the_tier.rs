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
use proofs_host::{Build, Vault, decode, done, log_place};
use std::collections::{BTreeMap, BTreeSet};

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

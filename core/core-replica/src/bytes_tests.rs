//! A row and its large bytes must land in the same commit. Every piece is judged against the
//! sender's current offer, including after the receiving peer has already learned a hash.

use crate::behind::{Level, fresh_state_for, move_copy, take_replacement_with};
use crate::life::{BehindMove, BehindState};
use crate::bytes::{BytesBound, BytesHere, Gathered, Gathering, PIECE_FORMAT_VERSION, Piece, PieceAsk, Step, decode_ask, decode_piece, encode_ask, encode_piece, name_uses, piece_to_serve};
use crate::holding::Carriage;
use crate::merge::{MergeRule, mark_delete};
use crate::receive::{Handed, Outcome, receive_with_bytes};
use crate::tests::{Copy, NOTE, Vault, memo, mid, note_key, row_by, unit_of, world};
use crate::unit::{CarriedRow, CarriedUse, MarkUnit, UNIT_FORMAT_USES_BYTES, UNIT_FORMAT_VERSION, Unit, decode, encode, mark_key_in};
use crate::{PeerWants, TABLE_DELETE_MARK, row_unit_for_peer, units_for_peer, deletes_that_travel, words};
use core_base::register::{Name, Refusal};
use core_memory::{erase_taken, mark_key_of};
use core_rows::scope::Moment;
use core_rows::store::{Batch, BlobHash, ByteRange, Draft, Op, RowKey, View};
use std::cell::Cell;
use std::convert::identity;
use std::collections::{BTreeMap, BTreeSet};

static SETTING: Name = Name::new("gate.large_bytes_one_max_bytes");

fn bound(max_bytes: u64) -> BytesBound<'static> {
    BytesBound { max_bytes, setting: &SETTING }
}

// The example page spans several pieces but fits in a single receiving commit.
const SENDERS: u64 = 256;
const RECEIVERS: u64 = 4096;

fn named(from: &Copy, units: Vec<Unit>) -> Vec<Unit> {
    let uses = units.iter().filter_map(|unit| {
        let Unit::Row(row) = unit else { return None };
        let blobs = from.store.blobs_of_row(&row.key).into_iter().map(|hash| {
            let bytes = from.store.blob(&hash).unwrap().expect("the bytes named by a row");
            CarriedUse { hash, len: bytes.len() as u64 }
        });
        Some((row.key.clone(), blobs.collect()))
    }).collect();
    name_uses(units, &uses)
}

fn keep(c: &mut Copy, at: u64, name: &str, bytes: &[u8]) -> (RowKey, BlobHash) {
    let key = note_key(name);
    let hash = c.handle.stage_blob(bytes).expect("the bytes are staged");
    c.write(at, Batch::new().put(Draft::of(key.clone(), NOTE, world("w1"), &format!("{name}.pdf"))).use_blob(key.clone(), hash));
    (key, hash)
}

fn offered(v: &Vault, from: &Copy, to: &PeerWants) -> Vec<Unit> {
    named(from, units_for_peer(&from.view(), &v.machines, to, None))
}

fn serve(v: &Vault, from: &Copy, peer: &PeerWants, ask: &PieceAsk, bound: BytesBound<'_>) -> Result<Piece, Refusal> {
    let ByteRange { from: start, len } = piece_to_serve(&offered(v, from, peer), ask, bound)?;
    let whole = from.store.blob(&ask.hash)?.expect("bytes the row uses are kept");
    Ok(Piece { ask: ask.clone(), bytes: whole[start as usize..(start + len) as usize].to_vec() })
}

fn take(v: &Vault, from: &Copy, to: &mut Copy, unit: &Unit, bound: BytesBound<'_>, wire: &dyn Fn(Piece) -> Piece) -> Result<Outcome, Refusal> {
    to.clock += 1;
    let view = to.view();
    let sweep_owed = crate::receive::sweep_owed_for(unit, |w, k| view.owes_for(w, k));
    // A wire fault can invalidate a later piece. Only verified, complete uses may reach the commit.
    let mut gathered = Vec::new();
    loop {
        let h = Handed { sweep_owed, ..to.handed(v, from.me) };
        let used = if let Unit::Row(c) = unit { to.store.blobs_of_row(&c.key) } else { Vec::new() };
        let received = receive_with_bytes(&view, unit, &h, &BytesHere { used: &used, gathered: &gathered }, bound)?;
        if received.lacking.is_empty() {
            for op in &received.taken.carried {
                if let Op::UseBlobFor { hash, .. } = op {
                    assert!(gathered.iter().any(|g: &Gathered| g.hash() == *hash), "a use is bound only to gathered bytes");
                }
            }
            let outcome = received.taken.outcome;
            to.handle.apply(received.taken.into_change(&to.stamp(h.at.0)))?;
            return Ok(outcome);
        }
        let Unit::Row(c) = unit else { panic!("only a row lacks bytes") };
        for lacks in received.lacking {
            let mut step = Gathering::begin(&c.key, lacks, bound)?;
            loop {
                match step {
                    Step::Whole(whole, bytes) => {
                        to.handle.stage_blob(&bytes)?;
                        break gathered.push(whole);
                    }
                    Step::More(more) => {
                        let ask = decode_ask(&encode_ask(&more.next_ask(bound)))?;
                        let piece = encode_piece(&serve(v, from, &v.full(to.me), &ask, self::bound(SENDERS))?);
                        step = more.take(wire(decode_piece(&piece)?), bound)?;
                    }
                }
            }
        }
    }
}

fn no_request(_: Piece) -> Piece {
    panic!("the receiver should not ask for bytes")
}

fn page() -> Vec<u8> {
    b"a scanned page, kept beside its row; ".repeat(20)
}

#[test]
fn a_row_that_uses_large_bytes_reaches_a_second_machine_with_them() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let bytes = page();
    let (key, hash) = keep(&mut a, 10, "page", &bytes);
    let units = offered(&v, &a, &v.full(mid("b")));
    let unit = unit_of(&units, &key);
    assert!(matches!(unit, Unit::Row(c) if c.uses == vec![CarriedUse { hash, len: bytes.len() as u64 }] && c.digest_holds()), "the row's unit names the use: hash and length");

    assert_eq!((encode(unit)[0], decode(&encode(unit)).as_ref()), (UNIT_FORMAT_USES_BYTES, Ok(unit)));
    assert!(units.iter().filter(|u| *u != unit).all(|u| encode(u)[0] == UNIT_FORMAT_VERSION && !matches!(u, Unit::Row(c) if !c.uses.is_empty())));

    let pieces = Cell::new(0);
    let counted = |piece: Piece| {
        assert!(piece.bytes.len() as u64 <= SENDERS, "no piece is larger than the bound");
        pieces.set(pieces.get() + 1);
        piece
    };
    assert_eq!(take(&v, &a, &mut b, unit, bound(RECEIVERS), &counted), Ok(Outcome::Applied));
    assert_eq!(pieces.get(), bytes.len().div_ceil(SENDERS as usize));
    assert_eq!(b.view().get(&key), a.view().get(&key), "the row stands on the second machine as on the first");
    assert_eq!(b.store.blobs_of_row(&key), vec![hash], "and uses its bytes there");
    assert_eq!(b.store.blob(&hash), Ok(Some(bytes)), "which are the bytes of the first machine");

    let ask = PieceAsk { row: key.clone(), hash, from: 0, len: 64 };
    let mut later = encode_ask(&ask);
    assert_eq!((later[0], decode_ask(&later)), (PIECE_FORMAT_VERSION, Ok(ask.clone())));
    later[0] += 1;
    assert_eq!(decode_ask(&later).map_err(|r| r.word), Err(words::UNIT_FORMAT));
    assert_eq!(decode_piece(&encode_ask(&ask)[..3]).map_err(|r| r.word), Err(words::UNIT_UNREADABLE));

    assert_eq!(take(&v, &a, &mut b, unit, bound(RECEIVERS), &no_request), Ok(Outcome::Unchanged));
    assert_eq!(b.store.blob_uses(&hash), 1);
}

#[test]
fn a_wrong_piece_is_refused_and_nothing_of_it_is_kept() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let (key, hash) = keep(&mut a, 10, "page", &page());
    let units = offered(&v, &a, &v.full(mid("b")));
    let unit = unit_of(&units, &key);

    let faults: [(&str, fn(&mut Piece)); 5] = [
        ("changed byte", |p| if p.ask.from > 0 { p.bytes[0] ^= 1 }),
        ("wrong offset", |p| if p.ask.from > 0 { p.ask.from += 1 }),
        ("other hash", |p| p.ask.hash = BlobHash::of(b"other bytes")),
        ("longer than asked", |p| p.bytes.extend_from_slice(&[0; RECEIVERS as usize])),
        ("empty piece", |p| p.bytes.clear()),
    ];
    for (what, alter) in faults {
        let wire = |mut p| {
            alter(&mut p);
            p
        };
        assert_eq!(take(&v, &a, &mut b, unit, bound(RECEIVERS), &wire).map_err(|r| r.word), Err(words::PIECE_REFUSED), "{what}");
        assert!(b.view().get(&key).is_none(), "{what}: the row did not land");
        assert!(b.store.blobs_in_use().is_empty() && b.store.blob(&hash) == Ok(None), "{what}: no byte is kept");
    }

    let Unit::Row(c) = unit else { panic!("a row") };
    let over = Gathering::begin(&key, c.uses[0], bound(100)).expect_err("over the bound");
    assert_eq!(over.word, words::LARGE_BYTES_OVER_THE_BOUND);
    assert!(over.why.contains(SETTING.as_str()), "the refusal names the Setting that would let it through: {}", over.why);

    let mut forged = c.clone();
    forged.uses[0].hash = BlobHash::of(b"bytes of another row");
    assert_eq!(take(&v, &a, &mut b, &Unit::Row(forged), bound(RECEIVERS), &no_request), Ok(Outcome::SetAside));
    assert!(b.view().get(&key).is_none() && b.store.blobs_in_use().is_empty());

    let twice = Unit::Row(CarriedRow { uses: vec![c.uses[0], c.uses[0]], ..c.clone() });
    assert_eq!(decode(&encode(&twice)).map_err(|r| r.word), Err(words::UNIT_FORMAT));

    assert_eq!(take(&v, &a, &mut b, unit, bound(RECEIVERS), &identity), Ok(Outcome::Applied));
    assert_eq!(b.store.blobs_of_row(&key), vec![hash]);
}

#[test]
fn a_delete_and_an_erase_that_arrive_free_the_bytes_there() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, true), Copy::new("b", true, true));
    let (memo_key, record) = memo(&a, 10, "m1", "what was said");
    let recording = a.handle.stage_blob(b"a recording of what was said").expect("staged");
    a.write(10, record.use_blob(memo_key.clone(), recording));
    let (note, page_hash) = keep(&mut a, 11, "page", &page());
    let first = offered(&v, &a, &v.full(mid("b")));
    for unit in &first {
        take(&v, &a, &mut b, unit, bound(RECEIVERS), &identity).expect("the first exchange lands");
    }
    assert_eq!((b.store.blobs_of_row(&memo_key), b.store.blobs_of_row(&note)), (vec![recording], vec![page_hash]), "both rows arrived with their bytes");

    let (_, erase) = erase_taken(&a.view(), &a.cx(30), &memo_key).expect("A erases the record");
    a.write(30, erase);
    let mark_key = mark_key_of(&memo_key);
    let erased = Unit::EraseMark(MarkUnit::new(mark_key.clone(), a.view().get(&mark_key).expect("the erase's mark")));
    assert_eq!(take(&v, &a, &mut b, &erased, bound(RECEIVERS), &identity), Ok(Outcome::Applied));
    assert!(b.view().get(&memo_key).is_none(), "the erased row is gone there");
    assert_eq!((b.store.blob_uses(&recording), b.store.blob(&recording)), (0, Ok(None)), "and so are its bytes");
    assert_eq!(b.store.blobs_of_row(&note), vec![page_hash], "the other row keeps its own");

    a.write(40, mark_delete(&a.view(), &note, Moment(40)).expect("A deletes the note"));
    let mark_key = mark_key_in(TABLE_DELETE_MARK, &note);
    let deleted = Unit::DeleteMark(MarkUnit::new(mark_key.clone(), a.view().get(&mark_key).expect("the delete's mark")));
    assert_eq!(take(&v, &a, &mut b, &deleted, bound(RECEIVERS), &identity), Ok(Outcome::Applied));
    assert!(b.view().get(&note).is_none() && b.store.blobs_in_use().is_empty(), "no byte of either row is left on the second machine");

    for (key, word) in [(&memo_key, core_memory::words::ROW_ERASED), (&note, core_memory::words::ROW_DELETED)] {
        assert_eq!(take(&v, &a, &mut b, unit_of(&first, key), bound(RECEIVERS), &no_request).map_err(|r| r.word), Err(word));
    }
    assert!(b.store.blobs_in_use().is_empty());
}

#[test]
fn a_machine_that_is_not_sent_the_row_is_offered_none_of_its_bytes() {
    let mut v = Vault::of(&["a", "b", "c"]);
    v.carries.insert(mid("c"), Carriage::at(&[world("w2")]));
    let mut a = Copy::new("a", true, false);
    let bytes = page();
    let (key, hash) = keep(&mut a, 10, "page", &bytes);
    a.write(11, Batch::new().put(Draft::of(note_key("plain"), NOTE, world("w1"), &"no bytes".to_string())));

    let to_c = offered(&v, &a, &v.full(mid("c")));
    assert!(to_c.iter().all(|u| !matches!(u, Unit::Row(c) if c.key == key || !c.uses.is_empty())));
    assert!(to_c.iter().all(|u| !encode(u).windows(32).any(|w| w == hash.0)), "the hash is in nothing C is sent");

    let ask = |row: &RowKey, from: u64| PieceAsk { row: row.clone(), hash, from, len: 64 };
    let judged = |a: &Copy, peer: &PeerWants, ask: &PieceAsk| serve(&v, a, peer, ask, bound(SENDERS)).map(|p| p.bytes).map_err(|r| r.word);
    let refused = Err(words::NO_SUCH_LARGE_BYTES);
    let b = v.full(mid("b"));
    assert_eq!(judged(&a, &v.full(mid("c")), &ask(&key, 0)), refused);
    assert_eq!(judged(&a, &b, &ask(&key, 0)), Ok(bytes[..64].to_vec()));
    assert_eq!(judged(&a, &b, &ask(&key, bytes.len() as u64 - 10)), Ok(bytes[bytes.len() - 10..].to_vec()));
    assert_eq!(judged(&a, &b, &ask(&key, bytes.len() as u64)), refused, "no stretch past the end");
    assert_eq!(judged(&a, &b, &ask(&note_key("plain"), 0)), refused);
    assert_eq!(judged(&a, &b, &ask(&note_key("never written"), 0)), refused);
    assert_eq!(judged(&a, &PeerWants { level: Level::Thin, ..v.full(mid("b")) }, &ask(&key, 0)), refused);
    assert_eq!(judged(&a, &PeerWants { machine: mid("a stranger"), ..v.full(mid("b")) }, &ask(&key, 0)), refused);
    a.write(20, mark_delete(&a.view(), &key, Moment(20)).expect("A deletes the row"));
    assert_eq!(judged(&a, &b, &ask(&key, 0)), refused);
}

#[test]
fn bytes_another_row_holds_here_are_not_bound_by_their_hash() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let (mine, hash) = keep(&mut b, 5, "mine", &page());
    let (key, _) = keep(&mut a, 10, "page", &page());
    let units = offered(&v, &a, &v.full(mid("b")));
    let silent = |mut p: Piece| {
        p.bytes.clear();
        p
    };
    assert_eq!(take(&v, &a, &mut b, unit_of(&units, &key), bound(RECEIVERS), &silent).map_err(|r| r.word), Err(words::PIECE_REFUSED));
    assert!(b.view().get(&key).is_none());
    assert_eq!((b.store.blob_uses(&hash), b.store.blobs_of_row(&mine)), (1, vec![hash]));
    assert_eq!(take(&v, &a, &mut b, unit_of(&units, &key), bound(RECEIVERS), &identity), Ok(Outcome::Applied));
    assert_eq!(b.store.blob_uses(&hash), 2);

    // Moving the old key to another world requires a fresh offer even for identical bytes.
    let over = row_by("a", 99, NOTE, world("w2"), "a later row under the same key");
    let named = CarriedUse { hash, len: page().len() as u64 };
    let unit = Unit::Row(CarriedRow::new(mine.clone(), over, MergeRule::LaterStamp, Vec::new()).using(vec![named]));
    assert_eq!(take(&v, &a, &mut b, &unit, bound(RECEIVERS), &identity).map_err(|r| r.word), Err(words::NO_SUCH_LARGE_BYTES));
    assert_eq!(b.view().get(&mine).map(|r| r.place), Some(world("w1")), "B's row stands as it was");
}

#[test]
fn a_row_that_arrives_over_another_ends_the_uses_it_does_not_name() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let (key, old) = keep(&mut a, 10, "page", b"the first scan of the page");
    for unit in &offered(&v, &a, &v.full(mid("b"))) {
        take(&v, &a, &mut b, unit, bound(RECEIVERS), &identity).expect("the first exchange lands");
    }
    assert_eq!(b.store.blobs_of_row(&key), vec![old]);
    let new = a.handle.stage_blob(b"a better scan of the same page").expect("staged");
    let again = Batch::new().delete(key.clone()).put(Draft::of(key.clone(), NOTE, world("w1"), &"page.pdf".to_string())).use_blob(key.clone(), new);
    assert_eq!(deletes_that_travel(&a.view(), &a.kinds, again.clone(), Moment(20)), Ok(again.clone()), "no delete mark for a row the batch puts again");
    a.write(20, again);
    let units = offered(&v, &a, &v.full(mid("b")));
    assert_eq!(take(&v, &a, &mut b, unit_of(&units, &key), bound(RECEIVERS), &identity), Ok(Outcome::Applied));
    assert_eq!(b.store.blobs_of_row(&key), vec![new], "the row uses the new bytes there");
    assert_eq!((b.store.blob(&old), b.store.blob_uses(&new)), (Ok(None), 1), "and the old ones left with the commit");
}

#[test]
fn a_fresh_state_lands_no_row_without_its_bytes_and_the_exchange_then_brings_it() {
    let mut v = Vault::of(&["a", "b"]);
    v.machines.set_home(mid("a"));
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let (kept, kept_hash) = keep(&mut a, 10, "kept", b"a page both machines hold");
    let (changed, first_scan) = keep(&mut a, 11, "changed", b"the first scan");
    for unit in &offered(&v, &a, &v.full(mid("b"))) {
        take(&v, &a, &mut b, unit, bound(RECEIVERS), &identity).expect("the first exchange lands");
    }
    let (same, same_hash) = keep(&mut a, 12, "same", b"a page B holds the row of, not the bytes");
    let same_row = a.view().get(&same).expect("the row on A");
    b.seed([(same.clone(), same_row.clone())]);
    b.write(13, move_copy(&b.view(), mid("a"), BehindMove::Fill, BehindState::Behind, None).expect("B filled"));
    let rewritten = Draft::of(kept.clone(), NOTE, world("w1"), &"kept, under a new name".to_string());
    a.write(20, Batch::new().put(rewritten));
    let better = a.handle.stage_blob(b"a better scan").expect("staged");
    a.write(21, Batch::new().delete(changed.clone()).put(Draft::of(changed.clone(), NOTE, world("w1"), &"changed.pdf".to_string())).use_blob(changed.clone(), better));
    let (new, new_hash) = keep(&mut a, 22, "new", &page());
    b.write(57, move_copy(&b.view(), mid("a"), BehindMove::FallBehindErase, BehindState::BehindErase, None).expect("B is behind an erase"));

    let fresh = named(&a, fresh_state_for(&a.view(), mid("a"), &v.machines, &v.full(mid("b")), None).expect("the home gives a fresh state"));
    let used_on_b: BTreeMap<RowKey, Vec<BlobHash>> = fresh.iter().filter_map(|u| if let Unit::Row(c) = u { Some((c.key.clone(), b.store.blobs_of_row(&c.key))) } else { None }).collect();
    let taken = take_replacement_with(&b.view(), &b.kinds, &used_on_b, mid("a"), &Carriage::whole_vault(), &fresh, &BTreeSet::new()).expect("replaced");
    b.handle.apply(taken.into_change(&b.stamp(70))).expect("the replacement lands");
    assert_eq!((b.view().get(&kept), b.store.blobs_of_row(&kept)), (a.view().get(&kept), vec![kept_hash]));
    assert!(b.view().get(&changed).is_none() && b.view().get(&new).is_none(), "a row whose bytes are not here is left to the exchange");
    assert_eq!(b.view().get(&same), Some(same_row), "the very row held stays where only its bytes lack");
    assert_eq!(take(&v, &a, &mut b, unit_of(&fresh, &same), bound(RECEIVERS), &identity), Ok(Outcome::Applied));
    assert_eq!(b.store.blobs_of_row(&same), vec![same_hash], "and the exchange binds them to it");
    assert_eq!(b.store.blob(&first_scan), Ok(None), "and the bytes of the old copy left with it");
    for key in [&changed, &new] {
        assert_eq!(take(&v, &a, &mut b, unit_of(&fresh, key), bound(RECEIVERS), &identity), Ok(Outcome::Applied));
    }
    assert_eq!((b.store.blobs_of_row(&changed), b.store.blobs_of_row(&new)), (vec![better], vec![new_hash]));
}

#[test]
fn a_unit_whose_uses_are_over_the_bound_in_all_is_refused_before_a_byte_is_asked() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let key = note_key("two scans");
    let (front, back) = (vec![1u8; 400], vec![2u8; 400]);
    let hashes = [&front, &back].map(|bytes| a.handle.stage_blob(bytes).expect("staged"));
    a.write(10, Batch::new().put(Draft::of(key.clone(), NOTE, world("w1"), &"two scans".to_string())).use_blob(key.clone(), hashes[0]).use_blob(key.clone(), hashes[1]));
    let units = offered(&v, &a, &v.full(mid("b")));
    let unit = unit_of(&units, &key);
    let over = take(&v, &a, &mut b, unit, bound(500), &no_request).expect_err("800 bytes in all, 500 taken for one unit");
    assert_eq!(over.word, words::LARGE_BYTES_OVER_THE_BOUND);
    assert!(over.why.contains(SETTING.as_str()), "the refusal names the Setting that would let it through: {}", over.why);
    assert!(b.view().get(&key).is_none() && b.store.blobs_in_use().is_empty(), "nothing of the unit is written");
    assert_eq!(take(&v, &a, &mut b, unit, bound(800), &identity), Ok(Outcome::Applied));
    let mut both = hashes.to_vec();
    both.sort();
    assert_eq!(b.store.blobs_of_row(&key), both);
}

#[test]
fn the_entry_that_is_handed_nothing_of_bytes_lands_a_row_that_names_uses_without_them() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let (key, hash) = keep(&mut a, 10, "page", &page());
    let units = offered(&v, &a, &v.full(mid("b")));
    let unit = unit_of(&units, &key);
    assert_eq!(b.take(&v, mid("a"), unit).expect("the row is taken").0, Outcome::Applied);
    assert_eq!(b.view().get(&key), a.view().get(&key), "the row stands on the second machine");
    assert!(b.store.blobs_of_row(&key).is_empty() && b.store.blobs_in_use().is_empty(), "with none of its bytes, and none claimed");
    assert_eq!(b.take(&v, mid("a"), unit).expect("known").0, Outcome::Unchanged);
    assert_eq!(take(&v, &a, &mut b, unit, bound(RECEIVERS), &identity), Ok(Outcome::Applied));
    assert_eq!(b.store.blobs_of_row(&key), vec![hash]);
}

#[test]
fn an_ask_is_judged_on_the_one_unit_of_its_row_as_on_the_whole_list_that_machine_is_sent() {
    let mut v = Vault::of(&["a", "b", "c"]);
    v.carries.insert(mid("c"), Carriage::at(&[world("w2")]));
    let mut a = Copy::new("a", true, true);
    let (key, hash) = keep(&mut a, 10, "page", &page());
    let (gone, _) = keep(&mut a, 11, "gone", b"the scan of a page that is deleted");
    let (_, batch) = memo(&a, 12, "m1", "a memo with its lineage");
    a.write(12, batch);
    let local = crate::tests::TAG;
    a.write(
        13,
        Batch::new().put(Draft::of(
            RowKey::new(local.clone(), b"t1".to_vec()),
            local,
            world("w1"),
            &"this machine's own",
        )),
    );
    a.write(14, mark_delete(&a.view(), &gone, Moment(14)).unwrap());
    let view = a.view();
    let keys: Vec<RowKey> = view
        .raw_rows()
        .map(|(k, _)| k)
        .chain([gone, note_key("never written")])
        .collect();
    let full = v.full(mid("b"));
    let judged = |sent: &[Unit], row: &RowKey| {
        let ask = PieceAsk {
            row: row.clone(),
            hash,
            from: 0,
            len: 64,
        };
        piece_to_serve(sent, &ask, bound(SENDERS)).map_err(|r| r.word)
    };
    let refused = Err(words::NO_SUCH_LARGE_BYTES);
    let raw = units_for_peer(&view, &v.machines, &full, None);
    assert_eq!(judged(&raw, &key), refused, "no uses named");
    let mut filtered = named(&a, raw);
    assert_eq!(judged(&filtered, &key), Ok(ByteRange { from: 0, len: 64 }));
    filtered.retain(|unit| !matches!(unit,Unit::Row(c) if c.key == key));
    assert_eq!(judged(&filtered, &key), refused, "offered row removed");
    assert_eq!(
        fresh_state_for(&view, a.me, &v.machines, &full, None)
            .unwrap_err()
            .word,
        words::NOT_HOME
    );
    assert_eq!(judged(&[], &key), refused);

    let peers = [
        (&full, Some(true)),
        (
            &PeerWants {
                level: Level::Shallow,
                ..full.clone()
            },
            None,
        ),
        (
            &PeerWants {
                level: Level::Thin,
                ..full.clone()
            },
            Some(false),
        ),
        (&v.full(mid("c")), Some(false)),
    ];
    for (peer, access) in peers {
        let units = units_for_peer(&view, &v.machines, peer, None);
        let all = named(&a, units.clone());
        for k in &keys {
            let found = units.iter().find(|u| matches!(u,Unit::Row(c) if c.key==*k));
            let one = row_unit_for_peer(&view, &v.machines, peer, None, k);
            assert_eq!(one.as_ref(), found, "row at {k:?}");
            let piece = judged(&named(&a, one.into_iter().collect()), k);
            assert_eq!(piece, judged(&all, k));
            if k != &key || access == Some(false) {
                assert_eq!(piece, refused);
            } else if access == Some(true) {
                assert_eq!(piece, Ok(ByteRange { from: 0, len: 64 }));
            }
        }
    }
}

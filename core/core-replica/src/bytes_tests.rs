//! Large bytes between two machines of a vault (need G3), on two stand-in machines over real
//! Stores, each step done as the Gate would do it: the sender names the uses, the receiver asks for
//! what it lacks piece by piece, the sender judges every ask, and the row lands with its bytes.

use crate::behind::{Level, fresh_state_for, move_copy, take_replacement_with};
use crate::life::{BehindMove, BehindState};
use crate::bytes::{BytesBound, BytesHere, Gathered, Gathering, PIECE_FORMAT_VERSION, Piece, PieceAsk, Step, decode_ask, decode_piece, encode_ask, encode_piece, name_uses, piece_to_serve};
use crate::holding::Carriage;
use crate::merge::{MergeRule, mark_delete};
use crate::receive::{Handed, Outcome, receive_with_bytes};
use crate::tests::{Copy, NOTE, Vault, memo, mid, note_key, row_by, world};
use crate::unit::{CarriedRow, CarriedUse, MarkUnit, UNIT_FORMAT_USES_BYTES, UNIT_FORMAT_VERSION, Unit, decode, encode, mark_key_in};
use crate::{PeerWants, TABLE_DELETE_MARK, row_unit_for_peer, units_for_peer, deletes_that_travel, words};
use core_base::register::{Name, Refusal};
use core_memory::{erase_taken, mark_key_of};
use core_rows::scope::Moment;
use core_rows::store::{Batch, BlobHash, ByteRange, Draft, Op, RowKey, View};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

/// The Setting a Gate hands as the bound; its name is what a refusal must say.
const SETTING: Name = Name::new("gate.large_bytes_one_max_bytes");

fn bound(max_bytes: u64) -> BytesBound<'static> {
    static NAME: Name = SETTING;
    BytesBound { max_bytes, setting: &NAME }
}

/// The sender's own bound in these tests: smaller than the bytes, so that they go in several pieces.
const SENDERS: u64 = 256;
/// The receiver's bound in these tests: every use here fits it.
const RECEIVERS: u64 = 4096;

/// What each row of `units` uses on a machine, with each length: the Store's own list, as values.
fn uses_of(c: &Copy, units: &[Unit]) -> BTreeMap<RowKey, Vec<CarriedUse>> {
    let len = |hash: &BlobHash| c.store.blob(hash).expect("the store reads").expect("bytes a row uses are kept").len() as u64;
    let of = |key: &RowKey| c.store.blobs_of_row(key).into_iter().map(|hash| CarriedUse { hash, len: len(&hash) }).collect();
    units.iter().filter_map(|u| if let Unit::Row(r) = u { Some((r.key.clone(), of(&r.key))) } else { None }).collect()
}

/// `units` made on `from`, each row naming its uses there.
fn named(from: &Copy, units: Vec<Unit>) -> Vec<Unit> {
    let uses = uses_of(from, &units);
    name_uses(units, &uses)
}

/// A note at `name` in the world `w1` that uses `bytes`, written on `c` in one commit.
fn keep(c: &mut Copy, at: u64, name: &str, bytes: &[u8]) -> (RowKey, BlobHash) {
    let key = note_key(name);
    let hash = c.handle.stage_blob(bytes).expect("the bytes are staged");
    c.write(at, Batch::new().put(Draft::of(key.clone(), NOTE, world("w1"), &format!("{name}.pdf"))).use_blob(key.clone(), hash));
    (key, hash)
}

/// The units `from` sends `to`, each row naming its uses.
fn offered(v: &Vault, from: &Copy, to: &PeerWants) -> Vec<Unit> {
    named(from, units_for_peer(&from.view(), &v.machines, to, None))
}

fn unit_of<'a>(units: &'a [Unit], key: &RowKey) -> &'a Unit {
    units.iter().find(|u| matches!(u, Unit::Row(c) if c.key == *key)).expect("the row is offered")
}

/// The sender's answer to one ask of `peer`: its judgement, then the stretch read from its Store.
fn serve(v: &Vault, from: &Copy, peer: &PeerWants, ask: &PieceAsk, bound: BytesBound<'_>) -> Result<Piece, Refusal> {
    let ByteRange { from: start, len } = piece_to_serve(&offered(v, from, peer), ask, bound)?;
    let whole = from.store.blob(&ask.hash)?.expect("bytes the row uses are kept");
    Ok(Piece { ask: ask.clone(), bytes: whole[start as usize..(start + len) as usize].to_vec() })
}

/// One unit taken in by `to` as its Gate would: `receive_with_bytes`, every lacking use gathered
/// from `from` through `wire` (the port; a test bends a piece there), then the gathered bytes
/// staged and the one commit.
fn take(v: &Vault, from: &Copy, to: &mut Copy, unit: &Unit, bound: BytesBound<'_>, wire: &dyn Fn(Piece) -> Piece) -> Result<Outcome, Refusal> {
    to.clock += 1;
    let at = Moment(1_000_000 + to.clock);
    let view = to.view();
    let h = Handed {
        this: to.me,
        from: from.me,
        machines: &v.machines,
        this_carries: &v.carries[&to.me],
        sender_carries: &v.carries[&from.me],
        kinds: &to.kinds,
        under_hold: &v.under_hold,
        protected: &v.protected,
        removed_through: &v.removed_through,
        pins: &v.pins,
        proves: crate::tests::proved_by_its_digest,
        catalogue_table: None,
        at,
    };
    let mut gathered = Vec::new();
    loop {
        let used = if let Unit::Row(c) = unit { to.store.blobs_of_row(&c.key) } else { Vec::new() };
        let received = receive_with_bytes(&view, unit, &h, &BytesHere { used: &used, gathered: &gathered }, bound)?;
        if received.lacking.is_empty() {
            for op in &received.taken.carried {
                if let Op::UseBlobFor { hash, .. } = op {
                    assert!(gathered.iter().any(|g: &Gathered| g.hash() == *hash), "a use is bound only to gathered bytes");
                }
            }
            let outcome = received.taken.outcome;
            to.handle.apply(received.taken.into_change(&to.stamp(at.0)))?;
            return Ok(outcome);
        }
        let Unit::Row(c) = unit else { panic!("only a row lacks bytes") };
        for lacks in received.lacking {
            let mut step = Gathering::begin(&c.key, lacks, bound)?;
            loop {
                match step {
                    // Staged as it is whole, as the Gate does; only its hash and length are kept.
                    Step::Whole(whole, bytes) => {
                        to.handle.stage_blob(&bytes)?;
                        break gathered.push(whole);
                    }
                    Step::More(more) => {
                        // The ask and the piece cross the port in their own encoding.
                        let ask = decode_ask(&encode_ask(&more.next_ask(bound)))?;
                        let piece = encode_piece(&serve(v, from, &v.full(to.me), &ask, self::bound(SENDERS))?);
                        step = more.take(wire(decode_piece(&piece)?), bound)?;
                    }
                }
            }
        }
    }
}

fn honest(piece: Piece) -> Piece {
    piece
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

    // The form: a row that names uses travels in its own format; every other unit as before.
    assert_eq!((encode(unit)[0], decode(&encode(unit)).as_ref()), (UNIT_FORMAT_USES_BYTES, Ok(unit)));
    assert!(units.iter().filter(|u| *u != unit).all(|u| encode(u)[0] == UNIT_FORMAT_VERSION && !matches!(u, Unit::Row(c) if !c.uses.is_empty())));

    // With the bytes: each piece judged by the sender and no larger than the sender's bound; the
    // receiver goes on from where a piece ends.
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

    // An ask and a piece have a versioned encoding of their own: another version is not read.
    let ask = PieceAsk { row: key.clone(), hash, from: 0, len: 64 };
    let mut later = encode_ask(&ask);
    assert_eq!((later[0], decode_ask(&later)), (PIECE_FORMAT_VERSION, Ok(ask.clone())));
    later[0] += 1;
    assert_eq!(decode_ask(&later).map_err(|r| r.word), Err(words::UNIT_FORMAT));
    assert_eq!(decode_piece(&encode_ask(&ask)[..3]).map_err(|r| r.word), Err(words::UNIT_UNREADABLE));

    // The same unit again changes nothing and asks for nothing.
    let none = |_: Piece| -> Piece { panic!("bytes this machine holds for the row are not asked again") };
    assert_eq!(take(&v, &a, &mut b, unit, bound(RECEIVERS), &none), Ok(Outcome::Unchanged));
    assert_eq!(b.store.blob_uses(&hash), 1);
}

#[test]
fn a_wrong_piece_is_refused_and_nothing_of_it_is_kept() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let (key, hash) = keep(&mut a, 10, "page", &page());
    let units = offered(&v, &a, &v.full(mid("b")));
    let unit = unit_of(&units, &key);

    let second = |piece: &Piece| piece.ask.from > 0;
    let bent: [(&str, &dyn Fn(Piece) -> Piece); 5] = [
        ("one byte of the second piece is another", &|mut p| {
            if second(&p) {
                p.bytes[0] ^= 1;
            }
            p
        }),
        ("the second piece answers another ask", &|mut p| {
            p.ask.from += u64::from(second(&p));
            p
        }),
        ("a piece of other bytes under the same row", &|mut p| {
            p.ask.hash = BlobHash::of(b"other bytes");
            p
        }),
        ("a piece longer than asked", &|mut p| {
            p.bytes.extend_from_slice(&[0; RECEIVERS as usize]);
            p
        }),
        ("an empty piece", &|mut p| {
            p.bytes.clear();
            p
        }),
    ];
    for (what, wire) in bent {
        assert_eq!(take(&v, &a, &mut b, unit, bound(RECEIVERS), wire).map_err(|r| r.word), Err(words::PIECE_REFUSED), "{what}");
        assert!(b.view().get(&key).is_none(), "{what}: the row did not land");
        assert!(b.store.blobs_in_use().is_empty() && b.store.blob(&hash) == Ok(None), "{what}: no byte is kept");
    }

    // A use longer than this machine's bound is refused before a byte is asked, and the refusal names the Setting.
    let Unit::Row(c) = unit else { panic!("a row") };
    let over = Gathering::begin(&key, c.uses[0], bound(100)).expect_err("over the bound");
    assert_eq!(over.word, words::LARGE_BYTES_OVER_THE_BOUND);
    assert!(over.why.contains(SETTING.as_str()), "the refusal names the Setting that would let it through: {}", over.why);

    // A use changed on the way is not the unit its digest proves: set aside, nothing asked.
    let mut forged = c.clone();
    forged.uses[0].hash = BlobHash::of(b"bytes of another row");
    let none = |_: Piece| -> Piece { panic!("a forged use asks for nothing") };
    assert_eq!(take(&v, &a, &mut b, &Unit::Row(forged), bound(RECEIVERS), &none), Ok(Outcome::SetAside));
    assert!(b.view().get(&key).is_none() && b.store.blobs_in_use().is_empty());

    // A unit that names one use twice is not read: no bytes are gathered twice for one row.
    let twice = Unit::Row(CarriedRow { uses: vec![c.uses[0], c.uses[0]], ..c.clone() });
    assert_eq!(decode(&encode(&twice)).map_err(|r| r.word), Err(words::UNIT_FORMAT));

    // After every refusal the true pieces still land the row with its bytes.
    assert_eq!(take(&v, &a, &mut b, unit, bound(RECEIVERS), &honest), Ok(Outcome::Applied));
    assert_eq!(b.store.blobs_of_row(&key), vec![hash]);
}

#[test]
fn a_delete_and_an_erase_that_arrive_free_the_bytes_there() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, true), Copy::new("b", true, true));
    // A record Memory keeps, with a recording bound to it; and a pack's plain row with a page.
    let (memo_key, record) = memo(&a, 10, "m1", "what was said");
    let recording = a.handle.stage_blob(b"a recording of what was said").expect("staged");
    a.write(10, record.use_blob(memo_key.clone(), recording));
    let (note, page_hash) = keep(&mut a, 11, "page", &page());
    let first = offered(&v, &a, &v.full(mid("b")));
    for unit in &first {
        take(&v, &a, &mut b, unit, bound(RECEIVERS), &honest).expect("the first exchange lands");
    }
    assert_eq!((b.store.blobs_of_row(&memo_key), b.store.blobs_of_row(&note)), (vec![recording], vec![page_hash]), "both rows arrived with their bytes");

    // The erase of the record arrives: its bytes leave the second machine in that commit.
    let (_, erase) = erase_taken(&a.view(), &a.cx(30), &memo_key).expect("A erases the record");
    a.write(30, erase);
    let mark_key = mark_key_of(&memo_key);
    let erased = Unit::EraseMark(MarkUnit::new(mark_key.clone(), a.view().get(&mark_key).expect("the erase's mark")));
    assert_eq!(take(&v, &a, &mut b, &erased, bound(RECEIVERS), &honest), Ok(Outcome::Applied));
    assert!(b.view().get(&memo_key).is_none(), "the erased row is gone there");
    assert_eq!((b.store.blob_uses(&recording), b.store.blob(&recording)), (0, Ok(None)), "and so are its bytes");
    assert_eq!(b.store.blobs_of_row(&note), vec![page_hash], "the other row keeps its own");

    // The delete of the plain row arrives: the same.
    a.write(40, mark_delete(&a.view(), &note, Moment(40)).expect("A deletes the note"));
    let mark_key = mark_key_in(TABLE_DELETE_MARK, &note);
    let deleted = Unit::DeleteMark(MarkUnit::new(mark_key.clone(), a.view().get(&mark_key).expect("the delete's mark")));
    assert_eq!(take(&v, &a, &mut b, &deleted, bound(RECEIVERS), &honest), Ok(Outcome::Applied));
    assert!(b.view().get(&note).is_none() && b.store.blobs_in_use().is_empty(), "no byte of either row is left on the second machine");

    // An old copy of either row that comes late brings neither the row nor a byte back.
    let none = |_: Piece| -> Piece { panic!("a row a mark keeps out asks for no bytes") };
    for (key, word) in [(&memo_key, core_memory::words::ROW_ERASED), (&note, core_memory::words::ROW_DELETED)] {
        assert_eq!(take(&v, &a, &mut b, unit_of(&first, key), bound(RECEIVERS), &none).map_err(|r| r.word), Err(word));
    }
    assert!(b.store.blobs_in_use().is_empty());
}

#[test]
fn a_machine_that_is_not_sent_the_row_is_offered_none_of_its_bytes() {
    let mut v = Vault::of(&["a", "b", "c"]);
    // C's Grant admits another world only: the row's world is not carried there.
    v.carries.insert(mid("c"), Carriage::at(&[world("w2")]));
    let mut a = Copy::new("a", true, false);
    let bytes = page();
    let (key, hash) = keep(&mut a, 10, "page", &bytes);
    a.write(11, Batch::new().put(Draft::of(note_key("plain"), NOTE, world("w1"), &"no bytes".to_string())));

    // Nothing C is sent names the row, the hash or any use.
    let to_c = offered(&v, &a, &v.full(mid("c")));
    assert!(to_c.iter().all(|u| !matches!(u, Unit::Row(c) if c.key == key || !c.uses.is_empty())));
    assert!(to_c.iter().all(|u| !encode(u).windows(32).any(|w| w == hash.0)), "the hash is in nothing C is sent");

    let ask = |row: &RowKey, from: u64| PieceAsk { row: row.clone(), hash, from, len: 64 };
    let judged = |a: &Copy, peer: &PeerWants, ask: &PieceAsk| serve(&v, a, peer, ask, bound(SENDERS)).map(|p| p.bytes).map_err(|r| r.word);
    let refused = Err(words::NO_SUCH_LARGE_BYTES);
    let b = v.full(mid("b"));
    // C asks all the same, by the row's key and the hash it learned elsewhere: the one word.
    assert_eq!(judged(&a, &v.full(mid("c")), &ask(&key, 0)), refused);
    // B is sent the row: it is given the stretch, cut to the bytes' true end.
    assert_eq!(judged(&a, &b, &ask(&key, 0)), Ok(bytes[..64].to_vec()));
    assert_eq!(judged(&a, &b, &ask(&key, bytes.len() as u64 - 10)), Ok(bytes[bytes.len() - 10..].to_vec()));
    assert_eq!(judged(&a, &b, &ask(&key, bytes.len() as u64)), refused, "no stretch past the end");
    // The hash alone opens nothing: not under a row B is sent that does not use the bytes, not under a row that is not there.
    assert_eq!(judged(&a, &b, &ask(&note_key("plain"), 0)), refused);
    assert_eq!(judged(&a, &b, &ask(&note_key("never written"), 0)), refused);
    // A machine that holds no copy, and a machine that is not in the vault, are given nothing.
    assert_eq!(judged(&a, &PeerWants { level: Level::Thin, ..v.full(mid("b")) }, &ask(&key, 0)), refused);
    assert_eq!(judged(&a, &PeerWants { machine: mid("a stranger"), ..v.full(mid("b")) }, &ask(&key, 0)), refused);
    // After the row's delete an ask that was good before is given nothing.
    a.write(20, mark_delete(&a.view(), &key, Moment(20)).expect("A deletes the row"));
    assert_eq!(judged(&a, &b, &ask(&key, 0)), refused);
}

#[test]
fn bytes_another_row_holds_here_are_not_bound_by_their_hash() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    // B keeps bytes under a row of its own. A unit arrives that names their hash for another row.
    let (mine, hash) = keep(&mut b, 5, "mine", &page());
    let (key, _) = keep(&mut a, 10, "page", &page());
    let units = offered(&v, &a, &v.full(mid("b")));
    // The sender cannot give the bytes: the row does not land, and B's own row keeps the one use.
    let silent = |mut p: Piece| {
        p.bytes.clear();
        p
    };
    assert_eq!(take(&v, &a, &mut b, unit_of(&units, &key), bound(RECEIVERS), &silent).map_err(|r| r.word), Err(words::PIECE_REFUSED));
    assert!(b.view().get(&key).is_none());
    assert_eq!((b.store.blob_uses(&hash), b.store.blobs_of_row(&mine)), (1, vec![hash]));
    // A sender that gives them lands the row; the two rows then share the one copy.
    assert_eq!(take(&v, &a, &mut b, unit_of(&units, &key), bound(RECEIVERS), &honest), Ok(Outcome::Applied));
    assert_eq!(b.store.blob_uses(&hash), 2);

    // A later row for the KEY of B's own row, in another world, that names the hash B's row uses:
    // what the held row uses does not count for it. The sender must give the bytes, and cannot.
    let over = row_by("a", 99, NOTE, world("w2"), "a later row under the same key");
    let named = CarriedUse { hash, len: page().len() as u64 };
    let unit = Unit::Row(CarriedRow::new(mine.clone(), over, MergeRule::LaterStamp, Vec::new()).using(vec![named]));
    assert_eq!(take(&v, &a, &mut b, &unit, bound(RECEIVERS), &honest).map_err(|r| r.word), Err(words::NO_SUCH_LARGE_BYTES));
    assert_eq!(b.view().get(&mine).map(|r| r.place), Some(world("w1")), "B's row stands as it was");
}

#[test]
fn a_row_that_arrives_over_another_ends_the_uses_it_does_not_name() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let (key, old) = keep(&mut a, 10, "page", b"the first scan of the page");
    for unit in &offered(&v, &a, &v.full(mid("b"))) {
        take(&v, &a, &mut b, unit, bound(RECEIVERS), &honest).expect("the first exchange lands");
    }
    assert_eq!(b.store.blobs_of_row(&key), vec![old]);
    // New bytes for the row on A: a body's batch takes the row out and puts it again with them, in
    // one commit. The row stands after it, so the commit door's delete marks give it none.
    let new = a.handle.stage_blob(b"a better scan of the same page").expect("staged");
    let again = Batch::new().delete(key.clone()).put(Draft::of(key.clone(), NOTE, world("w1"), &"page.pdf".to_string())).use_blob(key.clone(), new);
    assert_eq!(deletes_that_travel(&a.view(), &a.kinds, again.clone(), Moment(20)), Ok(again.clone()), "no delete mark for a row the batch puts again");
    a.write(20, again);
    let units = offered(&v, &a, &v.full(mid("b")));
    assert_eq!(take(&v, &a, &mut b, unit_of(&units, &key), bound(RECEIVERS), &honest), Ok(Outcome::Applied));
    assert_eq!(b.store.blobs_of_row(&key), vec![new], "the row uses the new bytes there");
    assert_eq!((b.store.blob(&old), b.store.blob_uses(&new)), (Ok(None), 1), "and the old ones left with the commit");
}

#[test]
fn a_row_that_stands_here_without_its_bytes_takes_them_at_the_next_exchange() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let bytes = page();
    let (key, hash) = keep(&mut a, 10, "page", &bytes);
    // The row reached B by a way in that carries no bytes (a fresh state, a saved image): it stands there as on A, with none.
    let row = a.view().get(&key).expect("the row on A");
    b.handle.apply(core_rows::store::Change { expects: Vec::new(), ops: vec![Op::Put { key: key.clone(), row: row.clone() }] }).expect("the row lands alone");
    assert!(b.store.blobs_of_row(&key).is_empty());
    // The next exchange offers the row with its uses: the row is the one held, and the bytes are gathered and bound to it.
    let units = offered(&v, &a, &v.full(mid("b")));
    assert_eq!(take(&v, &a, &mut b, unit_of(&units, &key), bound(RECEIVERS), &honest), Ok(Outcome::Applied));
    assert_eq!((b.view().get(&key), b.store.blobs_of_row(&key)), (Some(row), vec![hash]));
    assert_eq!(b.store.blob(&hash), Ok(Some(bytes)));
}

#[test]
fn a_fresh_state_lands_no_row_without_its_bytes_and_the_exchange_then_brings_it() {
    let mut v = Vault::of(&["a", "b"]);
    v.machines.set_home(mid("a"));
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    let (kept, kept_hash) = keep(&mut a, 10, "kept", b"a page both machines hold");
    let (changed, first_scan) = keep(&mut a, 11, "changed", b"the first scan");
    for unit in &offered(&v, &a, &v.full(mid("b"))) {
        take(&v, &a, &mut b, unit, bound(RECEIVERS), &honest).expect("the first exchange lands");
    }
    // A row that stands on B as on A, without its bytes (it came by a way in that carries none).
    let (same, same_hash) = keep(&mut a, 12, "same", b"a page B holds the row of, not the bytes");
    let same_row = a.view().get(&same).expect("the row on A");
    b.handle.apply(core_rows::store::Change { expects: Vec::new(), ops: vec![Op::Put { key: same.clone(), row: same_row.clone() }] }).expect("the row lands alone");
    b.write(13, move_copy(&b.view(), mid("a"), BehindMove::Fill, BehindState::Behind, None).expect("B filled"));
    // While B is away A rewrites the first row (same bytes), gives the second new bytes and keeps a third.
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
    // The row whose bytes are here lands as rewritten and keeps them; no other row stands without its bytes.
    assert_eq!((b.view().get(&kept), b.store.blobs_of_row(&kept)), (a.view().get(&kept), vec![kept_hash]));
    assert!(b.view().get(&changed).is_none() && b.view().get(&new).is_none(), "a row whose bytes are not here is left to the exchange");
    assert_eq!(b.view().get(&same), Some(same_row), "the very row held stays where only its bytes lack");
    assert_eq!(take(&v, &a, &mut b, unit_of(&fresh, &same), bound(RECEIVERS), &honest), Ok(Outcome::Applied));
    assert_eq!(b.store.blobs_of_row(&same), vec![same_hash], "and the exchange binds them to it");
    assert_eq!(b.store.blob(&first_scan), Ok(None), "and the bytes of the old copy left with it");
    // The exchange that follows lands both with their bytes.
    for key in [&changed, &new] {
        assert_eq!(take(&v, &a, &mut b, unit_of(&fresh, key), bound(RECEIVERS), &honest), Ok(Outcome::Applied));
    }
    assert_eq!((b.store.blobs_of_row(&changed), b.store.blobs_of_row(&new)), (vec![better], vec![new_hash]));
}

#[test]
fn a_unit_whose_uses_are_over_the_bound_in_all_is_refused_before_a_byte_is_asked() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, false), Copy::new("b", true, false));
    // One row that uses two runs of bytes: each fits the bound of 500, the two together do not.
    let key = note_key("two scans");
    let (front, back) = (vec![1u8; 400], vec![2u8; 400]);
    let hashes = [&front, &back].map(|bytes| a.handle.stage_blob(bytes).expect("staged"));
    a.write(10, Batch::new().put(Draft::of(key.clone(), NOTE, world("w1"), &"two scans".to_string())).use_blob(key.clone(), hashes[0]).use_blob(key.clone(), hashes[1]));
    let units = offered(&v, &a, &v.full(mid("b")));
    let unit = unit_of(&units, &key);
    let none = |_: Piece| -> Piece { panic!("a unit over the bound asks for no byte") };
    let over = take(&v, &a, &mut b, unit, bound(500), &none).expect_err("800 bytes in all, 500 taken for one unit");
    assert_eq!(over.word, words::LARGE_BYTES_OVER_THE_BOUND);
    assert!(over.why.contains(SETTING.as_str()), "the refusal names the Setting that would let it through: {}", over.why);
    assert!(b.view().get(&key).is_none() && b.store.blobs_in_use().is_empty(), "nothing of the unit is written");
    // A bound the sum fits lands the row with both.
    assert_eq!(take(&v, &a, &mut b, unit, bound(800), &honest), Ok(Outcome::Applied));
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
    // A Gate that knows nothing of large bytes between machines calls the plain `receive`: the row
    // is never dropped and never left waiting unseen. It lands as a row landed before uses were named.
    assert_eq!(b.take(&v, mid("a"), unit).expect("the row is taken").0, Outcome::Applied);
    assert_eq!(b.view().get(&key), a.view().get(&key), "the row stands on the second machine");
    assert!(b.store.blobs_of_row(&key).is_empty() && b.store.blobs_in_use().is_empty(), "with none of its bytes, and none claimed");
    // The same unit again through that entry changes nothing.
    assert_eq!(b.take(&v, mid("a"), unit).expect("known").0, Outcome::Unchanged);
    // Once its Gate carries bytes, the next exchange binds them to the row that stands.
    assert_eq!(take(&v, &a, &mut b, unit, bound(RECEIVERS), &honest), Ok(Outcome::Applied));
    assert_eq!(b.store.blobs_of_row(&key), vec![hash]);
}

#[test]
fn a_piece_is_served_only_for_a_row_among_the_units_the_sender_gives_that_machine_now() {
    let mut v = Vault::of(&["a", "b", "c"]);
    v.machines.set_home(mid("c"));
    let mut a = Copy::new("a", true, false);
    let (key, hash) = keep(&mut a, 10, "page", &page());
    let ask = PieceAsk { row: key.clone(), hash, from: 0, len: 64 };
    let judged = |sent: &[Unit]| piece_to_serve(sent, &ask, bound(SENDERS)).map_err(|r| r.word);
    let units = offered(&v, &a, &v.full(mid("b")));
    assert_eq!(judged(&units), Ok(ByteRange { from: 0, len: 64 }), "the row is among the units B is sent");
    // A sender that is not the home gives a machine behind an erase no unit at all: it serves no piece.
    let behind_an_erase = fresh_state_for(&a.view(), mid("a"), &v.machines, &v.full(mid("b")), None).unwrap_or_default();
    assert!(behind_an_erase.is_empty(), "only the home gives a fresh state");
    assert_eq!(judged(&named(&a, behind_an_erase)), Err(words::NO_SUCH_LARGE_BYTES));
    // Whatever filter of the sender took the row's unit out, the judgement follows it: the same one word.
    let filtered: Vec<Unit> = units.iter().filter(|u| !matches!(u, Unit::Row(c) if c.key == key)).cloned().collect();
    assert_eq!(judged(&filtered), Err(words::NO_SUCH_LARGE_BYTES));
    // Units whose uses were not named open nothing either.
    assert_eq!(judged(&units_for_peer(&a.view(), &v.machines, &v.full(mid("b")), None)), Err(words::NO_SUCH_LARGE_BYTES));
}

#[test]
fn an_ask_is_judged_on_the_one_unit_of_its_row_as_on_the_whole_list_that_machine_is_sent() {
    let mut v = Vault::of(&["a", "b", "c"]);
    // C's Grant admits another world only.
    v.carries.insert(mid("c"), Carriage::at(&[world("w2")]));
    let mut a = Copy::new("a", true, true);
    let bytes = page();
    let (key, hash) = keep(&mut a, 10, "page", &bytes);
    let (gone, _) = keep(&mut a, 11, "gone", b"the scan of a page that is deleted");
    let (_, batch) = memo(&a, 12, "m1", "a memo with its lineage");
    a.write(12, batch);
    a.write(13, Batch::new().put(Draft::of(RowKey::new(crate::tests::TAG, b"t1".to_vec()), crate::tests::TAG, world("w1"), &"this machine's own".to_string())));
    a.write(14, mark_delete(&a.view(), &gone, Moment(14)).expect("Replica's own move"));
    let view = a.view();
    let keys: Vec<RowKey> = view.raw_rows().map(|(k, _)| k.clone()).chain([gone.clone(), note_key("never written")]).collect();
    let full = v.full(mid("b"));
    let peers = [full.clone(), PeerWants { level: Level::Shallow, ..full.clone() }, PeerWants { level: Level::Thin, ..full.clone() }, v.full(mid("c"))];
    let mut rows_met = 0;
    for peer in &peers {
        let list = units_for_peer(&view, &v.machines, peer, None);
        for k in &keys {
            // The one row's unit is the unit the whole list holds for that row, and none where it holds none.
            let of_the_list = list.iter().find(|u| matches!(u, Unit::Row(c) if c.key == *k)).cloned();
            let one = row_unit_for_peer(&view, &v.machines, peer, None, k);
            assert_eq!(one, of_the_list, "the row at {k:?}");
            rows_met += usize::from(one.is_some());
            // So an ask for the bytes of that row is judged alike on the one unit and on the list.
            let ask = PieceAsk { row: k.clone(), hash, from: 0, len: 64 };
            let on_one = piece_to_serve(&named(&a, one.into_iter().collect()), &ask, bound(SENDERS)).map_err(|r| r.word);
            assert_eq!(on_one, piece_to_serve(&named(&a, list.clone()), &ask, bound(SENDERS)).map_err(|r| r.word));
        }
    }
    assert!(rows_met > 0, "some row is sent as a row unit");
    let served = |peer: &PeerWants| piece_to_serve(&named(&a, row_unit_for_peer(&view, &v.machines, peer, None, &key).into_iter().collect()), &PieceAsk { row: key.clone(), hash, from: 0, len: 64 }, bound(SENDERS)).map_err(|r| r.word);
    assert_eq!(served(&peers[0]), Ok(ByteRange { from: 0, len: 64 }), "B, sent the row, is served on its one unit");
    assert_eq!((served(&peers[2]), served(&peers[3])), (Err(words::NO_SUCH_LARGE_BYTES), Err(words::NO_SUCH_LARGE_BYTES)), "a thin machine and one whose Grant does not admit the row are served nothing");
}

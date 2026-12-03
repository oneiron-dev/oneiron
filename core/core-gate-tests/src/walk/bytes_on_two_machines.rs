//! Need G3 on two machines of one vault, walked through the entries: a row that uses large bytes is on a second
//! machine WITH them, or not at all. The pack and its body are those of `call::bytes_tests`; the two machines are
//! the walk's own bench (a second machine that holds the vault, paired through the Gate's entries), and every
//! exchange is the Gate's own (`exchange`: each side asks the other for the bytes its rows name).

use super::bench::*;
use super::item_04_machines::bench_b::*;
use crate::call::bytes_tests::{Ask, Keeper, keeper, scan_key};
use crate::core_body::part_a::setting::SlotValue;
use crate::open::{Start, StoreAt};
use crate::tick::TickBudget;
use crate::Gate;
use core_base::register::Name;
use core_decls::setting::Value;
use core_grant::Reach;
use core_machine::{MachineId, ResidenceLevel};
use core_replica::{PieceAsk, decode_piece, encode_ask, encode_piece};
use core_rows::store::{BlobHash, ByteRange, RowKey, View};
use core_secret::Keystore;
use core_setting::SettingPlace;
use std::sync::Arc;

fn with_shelf(a: &mut crate::open::OpenArgs) {
    a.compiled = vec![keeper("shelf")];
    a.bodies = vec![Arc::new(Keeper("shelf"))];
}

fn ticks(gate: &mut Gate, from: u64) {
    for n in 0..3 {
        gate.tick(at(from + n * 10), TickBudget::default());
    }
}

/// Two rooted machines of one vault in step, the pack `shelf` installed on both.
fn two_with_shelf(f: &Folders) -> (Gate, Joined) {
    let mut a = opened(open_with(f, Start::OwnersKey, at(1_000), with_shelf));
    let folders = Folders::new();
    let ks = Keystore::open(&folders.keys()).expect("the joining machine's keystore");
    let mut join_args = args(StoreAt::Folder(folders.store()), ks, Start::Joining, at(2_900));
    with_shelf(&mut join_args);
    let mut b = Joined { gate: opened(Gate::open(join_args)), folders };
    let answer = yours(&a);
    let m = pair_through_the_entries(&mut a, &mut b.gate, answer, Reach::Vault, 3_000);
    done(set_residence(&mut a, m, ResidenceLevel::FullCopy, 3_100));
    in_step(&mut a, &mut b.gate, 3_200);
    let me = owner(&a);
    done(call_raw(&mut a, me, "install shelf", "pack.install", keeper("shelf").encode(), vault_place(), at(3_300)));
    ticks(&mut a, 3_400);
    in_step(&mut a, &mut b.gate, 3_500);
    ticks(&mut b.gate, 3_600);
    (a, b)
}

fn page_key() -> RowKey {
    RowKey::new(Name::new("shelf.file"), b"page".to_vec())
}

/// The first machine keeps the page; gives its bytes.
fn keep_page(a: &mut Gate) -> Vec<u8> {
    let bytes = b"a page kept on the first machine".repeat(30);
    let me = owner(a);
    done(call(a, me, "keep", "shelf.keep", &Ask { name: "page".into(), bytes: bytes.clone(), ..Ask::default() }, home(), at(4_000)));
    assert_eq!(a.store.blobs_of_row(&page_key()), vec![BlobHash::of(&bytes)], "on the first machine the row uses the bytes");
    bytes
}

/// The files of large bytes in a machine's folder, staged or used.
fn files_of_bytes(store: std::path::PathBuf) -> usize {
    std::fs::read_dir(store.join("blobs")).map(|files| files.count()).unwrap_or(0)
}

/// Neither the row nor a byte of it: no row, no use, no file.
fn holds_nothing_of_the_page(gate: &Gate, store: std::path::PathBuf) -> bool {
    gate.store.snapshot().get(&page_key()).is_none() && gate.store.blobs_in_use().is_empty() && files_of_bytes(store) == 0
}

/// The row AND its bytes are on the second machine, and a stretch of them is read back there.
// The condition of this test changed with the join of large bytes between machines (`tools/baselines/CHANGED-CONDITIONS.md`): it pinned that the row arrived without its bytes and that its delete did not travel. The delete has a test of its own below.
#[test]
fn g3_a_row_that_uses_large_bytes_reaches_a_second_machine_with_them() {
    let f = Folders::new();
    let (mut a, mut b) = two_with_shelf(&f);
    let bytes = keep_page(&mut a);
    let hash = BlobHash::of(&bytes);
    in_step(&mut a, &mut b.gate, 4_100);
    ticks(&mut b.gate, 4_200);
    assert!(b.gate.store.snapshot().get(&page_key()).is_some(), "the row reached the second machine");
    assert_eq!(b.gate.store.blobs_of_row(&page_key()), vec![hash], "and uses its bytes there");
    let stretch = b.gate.store.blob_range(&hash, ByteRange { from: 7, len: 40 }).expect("read");
    assert_eq!(stretch.as_deref(), Some(&bytes[7..47]), "a stretch of them is read back on the second machine");
    assert_eq!(files_of_bytes(b.folders.store()), 1, "one file of them there");
}

/// NOT SO TODAY (the reason of the ignore): the delete of the row by its pack's body on the first machine should take
/// the row from both machines and leave no file of the bytes on either. It needs Replica's delete mark joined to a
/// body's batch (`call.rs`, `write`), and that mark, as it is, takes away a row written again later under the same
/// key (the last test of this file). An ERASE travels and frees the bytes on both machines (the next test).
#[test]
#[ignore = "a body's plain delete does not travel yet: Replica's delete mark would take away a row written again later under its key"]
fn g3_the_delete_of_a_row_frees_its_large_bytes_on_both_machines() {
    let f = Folders::new();
    let (mut a, mut b) = two_with_shelf(&f);
    keep_page(&mut a);
    in_step(&mut a, &mut b.gate, 4_100);
    assert_eq!(files_of_bytes(b.folders.store()), 1, "the second machine holds the row's bytes");
    let me = owner(&a);
    done(call(&mut a, me, "drop", "shelf.drop", &Ask { name: "page".into(), ..Ask::default() }, home(), at(5_000)));
    // The second machine's copy of the row crosses the delete on its way: the first machine refuses that late
    // copy (RP-3: a delete outranks any later arrival), and nothing else is refused.
    let after = crate::receive::exchange_until_quiet(&mut a, &mut b.gate, at(5_100), 8);
    let refused: Vec<&Name> = after.reports.iter().flat_map(|(x, y)| x.refused.iter().chain(&y.refused)).map(|r| &r.word).collect();
    assert!(after.quiet && refused.iter().all(|word| **word == core_memory::words::ROW_DELETED), "the copies come to rest: {refused:?}");
    ticks(&mut b.gate, 5_200);
    assert!(holds_nothing_of_the_page(&a, f.store()), "the first machine holds neither the row nor a byte of it");
    assert!(holds_nothing_of_the_page(&b.gate, b.folders.store()), "the delete reached the second machine: no row, no use, no file");
}

/// An erase the same. A record Memory keeps, with bytes bound to it, is on the second machine with them; the Owner
/// erases it on the first machine (held for his own confirm); the erase arrives, and neither machine holds the
/// record, a use or a file of its bytes.
#[test]
fn g3_the_erase_of_a_record_frees_its_large_bytes_on_both_machines() {
    let f = Folders::new();
    let (mut a, mut b) = two_with_shelf(&f);
    let me = owner(&a);
    let bytes = b"a scan kept with Memory on the first machine".repeat(40);
    let key = scan_key("shelf", "passport");
    done(call(&mut a, me, "keep a scan", "shelf.keep_scan", &Ask { name: "passport".into(), bytes: bytes.clone(), ..Ask::default() }, home(), at(4_000)));
    in_step(&mut a, &mut b.gate, 4_100);
    ticks(&mut b.gate, 4_200);
    assert_eq!(b.gate.store.blobs_of_row(&key), vec![BlobHash::of(&bytes)], "the record is on the second machine with its bytes");

    let (held_id, _) = held(call(&mut a, me, "erase", "memory.erase", &key, home(), at(5_000)));
    confirm_own(&mut a, me, "his own confirm", &held_id, at(5_100));
    ticks(&mut a, 5_200);
    // The second machine's copy of the record crosses the erase on its way and is refused there as erased.
    let after = crate::receive::exchange_until_quiet(&mut a, &mut b.gate, at(5_300), 8);
    let refused: Vec<&Name> = after.reports.iter().flat_map(|(x, y)| x.refused.iter().chain(&y.refused)).map(|r| &r.word).collect();
    assert!(after.quiet && refused.iter().all(|word| **word == core_memory::words::ROW_ERASED), "the copies come to rest: {refused:?}");
    ticks(&mut b.gate, 5_400);
    for (gate, store) in [(&a, f.store()), (&b.gate, b.folders.store())] {
        assert!(gate.store.snapshot().get(&key).is_none() && gate.store.blobs_in_use().is_empty() && files_of_bytes(store) == 0, "the erase left no row, no use and no file");
    }
}

/// The doors of the exchange of large bytes, on one pair of machines. A row whose bytes cannot be asked for WAITS
/// and is counted so, never as known. A piece that does not answer the ask, or whose bytes are not the bytes the
/// hash names, is kept nowhere, and a carrier that fails refuses the row. A machine that is not sent the row is served no byte of it, and a hash under
/// another row opens nothing. A unit over this machine's bound is refused before a byte is asked.
#[test]
fn g3_a_piece_is_kept_only_whole_and_served_only_with_its_row() {
    let f = Folders::new();
    let (mut a, mut b) = two_with_shelf(&f);
    let bytes = keep_page(&mut a);
    let (ma, mb) = (MachineId(a.machine), MachineId(b.gate.machine));
    let to_b = a.units_for(mb, at(4_100));

    // No way to ask: the row waits.
    let waited = b.gate.receive(ma, to_b.clone(), at(4_110));
    assert_eq!((waited.waiting, waited.refused.len()), (1, 0), "the row waits for its bytes and nothing is refused: {:?}", waited.refused);
    assert!(holds_nothing_of_the_page(&b.gate, b.folders.store()), "nothing of a row that waits is written");

    // A piece bent on the way: other bytes of the same length, then the piece of another ask.
    type Bend = fn(&mut core_replica::Piece);
    let bends: [Bend; 2] = [|p| p.bytes[0] ^= 1, |p| p.ask.from += 1];
    for (n, bend) in bends.into_iter().enumerate() {
        let report = b.gate.receive_asking(ma, to_b.clone(), at(4_120 + n as u64), &mut |ask| {
            let mut piece = decode_piece(&a.piece_for(mb, ask, at(4_120))?)?;
            bend(&mut piece);
            Ok(encode_piece(&piece))
        });
        let words: Vec<&Name> = report.refused.iter().map(|r| &r.word).collect();
        assert_eq!(words, [&core_replica::words::PIECE_REFUSED], "bend {n}: the row is refused with the piece");
        assert!(holds_nothing_of_the_page(&b.gate, b.folders.store()), "bend {n}: nothing of the bytes is kept");
    }

    // The way to the sending machine fails: the row is refused with the carrier's word, and nothing is kept.
    let cut = core_replica::words::PEER_UNREACHABLE;
    let report = b.gate.receive_asking(ma, to_b.clone(), at(4_125), &mut |_| Err(core_base::register::Refusal::new(cut.clone(), "the sending machine cannot be reached now")));
    assert_eq!(report.refused.iter().map(|r| &r.word).collect::<Vec<_>>(), [&cut], "a carrier that fails refuses the row");
    assert!(holds_nothing_of_the_page(&b.gate, b.folders.store()), "and nothing of it is kept");

    // The server judges every ask: the row, the asking machine, the hash under that row.
    let ask = PieceAsk { row: page_key(), hash: BlobHash::of(&bytes), from: 0, len: 16 };
    let served = decode_piece(&a.piece_for(mb, &encode_ask(&ask), at(4_130)).expect("the machine that is sent the row is served")).expect("a piece");
    assert_eq!(served.bytes, bytes[..16]);
    let no = core_replica::words::NO_SUCH_LARGE_BYTES;
    let stranger = MachineId(core_base::fingerprint::Id::of(core_base::fingerprint::Purpose::new("test.gate.stranger"), &[b"no machine of this vault"]));
    assert_eq!(a.piece_for(stranger, &encode_ask(&ask), at(4_131)).expect_err("a machine that is sent nothing").word, no);
    let under_another_row = PieceAsk { row: RowKey::new(Name::new("shelf.file"), b"cover".to_vec()), ..ask.clone() };
    assert_eq!(a.piece_for(mb, &encode_ask(&under_another_row), at(4_132)).expect_err("a hash under a row that does not use it").word, no);

    // Over the bound of one unit: the Owner lowers the Setting for the whole vault and it reaches the second
    // machine in a receive that cannot ask; then the row is refused and no ask leaves.
    let me = owner(&a);
    let low = SlotValue { key: crate::tables::keys::LARGE_BYTES_ACT_MAX, place: SettingPlace::Vault, value: Value::Int(100) };
    done(call(&mut a, me, "a low bound", "setting.set", &low, vault_place(), at(4_200)));
    let to_b = a.units_for(mb, at(4_300));
    b.gate.receive(ma, to_b.clone(), at(4_310));
    let mut asks = 0;
    let report = b.gate.receive_asking(ma, to_b, at(4_320), &mut |ask| {
        asks += 1;
        a.piece_for(mb, ask, at(4_320))
    });
    let over: Vec<&Name> = report.refused.iter().map(|r| &r.word).collect();
    assert_eq!((over, asks), (vec![&core_replica::words::LARGE_BYTES_OVER_THE_BOUND], 0), "refused before a byte is asked");
    assert!(report.refused[0].why.contains(crate::tables::keys::LARGE_BYTES_ACT_MAX.as_str()), "the refusal names the Setting: {}", report.refused[0].why);
    assert!(holds_nothing_of_the_page(&b.gate, b.folders.store()));

    // The row deleted on the first machine: the same ask is served no more.
    done(call(&mut a, me, "drop", "shelf.drop", &Ask { name: "page".into(), ..Ask::default() }, home(), at(5_000)));
    assert_eq!(a.piece_for(mb, &encode_ask(&ask), at(5_010)).expect_err("the row is gone").word, no);
}

/// A row a body deleted and, in a LATER act, wrote again under the same key stands on both machines. It holds because
/// a body's delete leaves no mark of Replica's: such a mark is kept for good and outranks every row at its key
/// whatever its stamp (RP-3), and with it joined to a body's batch this row was taken away on both machines at the
/// next exchange. The price is the test of the plain delete above, which is ignored for that reason.
#[test]
fn g3_a_row_deleted_and_made_again_later_reaches_the_second_machine() {
    let f = Folders::new();
    let (mut a, mut b) = two_with_shelf(&f);
    keep_page(&mut a);
    in_step(&mut a, &mut b.gate, 4_100);
    let me = owner(&a);
    done(call(&mut a, me, "drop", "shelf.drop", &Ask { name: "page".into(), ..Ask::default() }, home(), at(5_000)));
    crate::receive::exchange_until_quiet(&mut a, &mut b.gate, at(5_100), 8);
    let again = b"the page written again after its delete".repeat(20);
    done(call(&mut a, me, "keep again", "shelf.keep", &Ask { name: "page".into(), bytes: again.clone(), ..Ask::default() }, home(), at(6_000)));
    crate::receive::exchange_until_quiet(&mut a, &mut b.gate, at(6_100), 8);
    assert!(a.store.snapshot().get(&page_key()).is_some(), "the first machine holds the row written again");
    assert!(b.gate.store.blobs_of_row(&page_key()).contains(&BlobHash::of(&again)), "the second machine holds it with its bytes");
}

/// The door of a received row's parts: the second machine stages each part on its disk the moment it is whole, so
/// the bytes it holds in working memory (every byte served to it, less the parts on its disk) are never more than one
/// part, here for a row of five parts past 256 MiB (the old bound of an act's sum) with no Setting; the row lands
/// with all five.
#[test]
fn g3_a_received_row_past_256_mib_holds_at_most_one_part_in_memory() {
    let f = Folders::new();
    let (mut a, mut b) = two_with_shelf(&f);
    let (parts, len) = (5u64, 52 * 1024 * 1024);
    let me = owner(&a);
    done(call(&mut a, me, "keep parts", "shelf.keep_parts", &Ask { name: "page".into(), from: parts, len, ..Ask::default() }, home(), at(4_000)));
    let (ma, mb) = (MachineId(a.machine), MachineId(b.gate.machine));
    let (to_b, store) = (a.units_for(mb, at(4_100)), b.folders.store());
    let (mut served, mut most_held) = (0u64, 0u64);
    let report = b.gate.receive_asking(ma, to_b, at(4_110), &mut |ask| {
        most_held = most_held.max(served - files_of_bytes(store.clone()) as u64 * len);
        let piece = a.piece_for(mb, ask, at(4_110))?;
        served += decode_piece(&piece)?.bytes.len() as u64;
        Ok(piece)
    });
    assert!(report.refused.is_empty(), "nothing refused: {:?}", report.refused);
    assert_eq!((served, b.gate.store.blobs_of_row(&page_key()).len()), (parts * len, parts as usize), "the row lands with every part");
    assert!(most_held <= len, "at most one part in working memory at once, held {most_held} bytes");
}

//! Need G3 on two machines of one vault, walked through the entries: what a second machine holds of a row that
//! uses large bytes. The pack and its body are those of `call::bytes_tests`; the two machines are the walk's own
//! bench (a second machine that holds the vault, paired through the Gate's entries).

use super::bench::*;
use super::item_04_machines::bench_b::*;
use crate::call::bytes_tests::{Ask, Keeper, keeper};
use crate::open::{Start, StoreAt};
use crate::tick::TickBudget;
use crate::Gate;
use core_base::register::Name;
use core_grant::Reach;
use core_machine::ResidenceLevel;
use core_rows::store::{BlobHash, RowKey, View};
use core_secret::Keystore;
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

/// As built: the exchange between machines carries the row and not its bytes. The second machine holds the row
/// with no use and no file of the bytes; after the first machine deleted the row and dropped the last use, the
/// second machine still holds no byte of them, and still holds the row: the delete did not arrive there. Until the
/// bytes travel with the row, a read on the second machine finds none.
// TRIAL[cw2-g3-second-machine]: large bytes reach another machine only in an archive (Replica's export); when the exchange carries them with the row, the assertions on the second machine's uses change, and the row's delete or erase must then free the file there (the Store does that in the commit that takes the row).
#[test]
fn g3_a_row_that_uses_large_bytes_reaches_a_second_machine_without_them() {
    let f = Folders::new();
    let mut a = opened(open_with(&f, Start::OwnersKey, at(1_000), with_shelf));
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

    let bytes = b"a page kept on the first machine".repeat(30);
    let hash = BlobHash::of(&bytes);
    done(call(&mut a, me, "keep", "shelf.keep", &Ask { name: "page".into(), bytes: bytes.clone(), ..Ask::default() }, home(), at(4_000)));
    let key = RowKey::new(Name::new("shelf.file"), b"page".to_vec());
    assert_eq!(a.store.blobs_of_row(&key), vec![hash], "on the first machine the row uses the bytes");
    in_step(&mut a, &mut b.gate, 4_100);
    ticks(&mut b.gate, 4_200);
    assert!(b.gate.store.snapshot().get(&key).is_some(), "the row reached the second machine");
    assert!(b.gate.store.blobs_of_row(&key).is_empty() && b.gate.store.blob_uses(&hash) == 0, "as built, without its bytes");

    done(call(&mut a, me, "drop", "shelf.drop", &Ask { name: "page".into(), ..Ask::default() }, home(), at(5_000)));
    assert_eq!(a.store.blob_uses(&hash), 0, "the first machine dropped the last use");
    in_step(&mut a, &mut b.gate, 5_100);
    ticks(&mut b.gate, 5_200);
    assert!(b.gate.store.blobs_in_use().is_empty(), "the second machine holds no byte of the row's, before the delete and after it");
    // What is true today, pinned so that the mend below the Gate turns this line: the delete of the row did not
    // reach the second machine in this exchange; its copy of the row still stands there, with no bytes.
    assert!(b.gate.store.snapshot().get(&key).is_some(), "as built, the second machine still holds the row the first machine deleted");
}

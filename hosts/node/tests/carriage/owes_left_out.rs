//! What a hand-over of changes only left out is owed to the other machine and goes again with no restart
//! (tools/m3/replica_owes_left_out.sh runs this test and reads its lines).

use super::*;
use core_pack::verbs::{ACCEPT_UPGRADE, INSTALL};
use core_pack_api::Version;
use core_pack_api::rows::store::BlobHash;
use proofs_host::Steered;
use proofs_host::large_files::{PUT, Put, TABLE_FILE, filing};

fn put(bytes: Vec<u8>) -> Vec<u8> {
    postcard::to_allocvec(&Put {
        name: "first".into(),
        bytes,
    })
    .unwrap()
}

fn until_steady(two: &mut Two) -> Vec<Pass> {
    let mut passes = Vec::new();
    for nth in 0..4 {
        two.write(&format!("a commit after it {nth}"));
        passes.extend(two.settle(4).0);
    }
    two.write("a steady commit");
    let steady = two.hand_over();
    assert!(
        steady.len() == 1 && only_changes(&steady) && steady[0].looked() < 60,
        "{steady:?}"
    );
    passes
}

fn files(two: &Two) -> usize {
    let units = two
        .owners
        .gate()
        .units_for(two.b_id(), two.times())
        .into_iter();
    let of_table = |unit: &Vec<u8>| matches!(core_replica::decode(unit), Ok(Unit::Row(sent)) if sent.key.table == TABLE_FILE);
    units.filter(of_table).count()
}

#[test]
fn what_a_hand_over_of_changes_left_out_goes_again_with_no_restart() {
    // Only catalogue kinds can change their travel rule without reopening the host.
    let two_with = |linked: bool| {
        let (mut first, _) = filing();
        if !linked {
            let file = &mut first.kinds[0];
            *file = file.clone().stays_on_one_machine("until the upgrade");
        }
        let mut two = Two::paired(|opening| Opening {
            compiled: linked.then(|| first.clone()).into_iter().collect(),
            bodies: vec![Arc::new(Steered::pinned(
                first.pin(),
                filing().1,
                Default::default(),
            ))],
            ..opening
        });
        two.act(INSTALL, first.encode(), false);
        two.rest();
        two
    };
    let mut two = two_with(true);
    let scan = vec![7; 3_000];
    two.act(PUT, put(scan.clone()), false);
    let blob = two
        .a
        .data()
        .join("blobs")
        .join(BlobHash::of(&scan).to_hex());
    std::fs::rename(&blob, blob.with_extension("away")).unwrap();
    assert!(only_changes(&two.settle(4).0));
    std::fs::rename(blob.with_extension("away"), &blob).unwrap();
    assert!(whole_because(&until_steady(&mut two), "left rows out"));
    assert_eq!(files(&two), 1);
    let marker = "a record spoiled on the way";
    two.line.wire().spoil = Some(marker.into());
    two.write(marker);
    let (mut passes, refused) = two.settle(3);
    assert!(refused > 0);
    passes.extend(until_steady(&mut two));
    assert!(whole_because(&passes, "refused units"), "{passes:?}");
    two.rest();
    let units = b_equals_the_full_pass(two);

    let mut two = two_with(false);
    two.act(PUT, put(b"a note of before the upgrade".to_vec()), false);
    two.settle(4);
    assert_eq!(files(&two), 0);
    let mut upgrade = filing().0;
    upgrade.version = Version::new(0, 2, 0);
    two.act(ACCEPT_UPGRADE, upgrade.encode(), false);
    assert!(whole_because(
        &until_steady(&mut two),
        "kind started to travel"
    ));
    assert_eq!(files(&two), 1);
    two.rest();
    println!(
        "steady: after each case; the second machine holds all {units} and {} units",
        b_equals_the_full_pass(two)
    );
}

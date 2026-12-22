//! A commit sends the other machine only the rows it changed (tools/m3/replica_sends_changes.sh runs this test and reads
//! its lines).

use super::*;

/// What a commit passes over does not grow with the vault, nor after the other machine was away. The whole vault is passed
/// over when the other machine's wants change, when it is new to this open, and when the feed no longer keeps what
/// follows the commit it applied; it then holds all of it.
#[test]
fn a_commit_sends_the_other_machine_only_the_rows_it_changed() {
    let mut two = Two::paired(|opening| opening);
    assert!(whole_because(&two.settle(4).0, "wants changed"));
    let stages = std::env::var("M3_STAGES").unwrap_or("0,300".into());
    let (mut written, mut commits, mut rows) = (0, Vec::new(), Vec::new());
    for records in stages.split(',').map(|n| n.parse::<usize>().unwrap()) {
        while written < records {
            two.write(&format!("fill {written}"));
            written += 1;
        }
        two.rest();
        let (b, times) = (two.b_id(), two.times());
        rows.push(two.owners.gate().units_since(b, times, None).pass.looked());
        let mut most = 0;
        for commit in 0..3 {
            two.write(&format!("stage {records} commit {commit}"));
            let passes = two.hand_over();
            assert!(passes.len() == 1 && only_changes(&passes), "{passes:?}");
            most = most.max(passes[0].looked());
            two.settle(3);
        }
        commits.push(most);
    }
    println!(
        "stages: rows passed over per commit (most of three) {commits:?} against the vault's rows {rows:?}"
    );
    assert!(
        commits
            .iter()
            .all(|commit| *commit <= commits[0] + 8 && *commit < 60),
        "{commits:?}"
    );
    assert!(rows.last() > rows.first());

    two.line.wire().down = true;
    for nth in 0..4 {
        two.write(&format!("while the second machine was away {nth}"));
        turn(&mut two.owners);
    }
    two.line.wire().down = false;
    two.a.later(61_000);
    assert!(only_changes(&two.settle(5).0));
    two.write("close together 1");
    let mut close = two.hand_over();
    two.write("close together 2");
    close.extend(two.settle(5).0);
    assert!(only_changes(&close));

    two.level(ResidenceLevel::Shallow);
    two.write("while the second machine was shallow");
    two.settle(4);
    two.level(ResidenceLevel::FullCopy);
    assert!(whole_because(&two.settle(4).0, "wants changed"));

    let path = SharedPath::new(two.line.clone());
    two.owners.close();
    two.owners = proofs_host::open(Opening {
        path: path.clone(),
        ..two.a.opening()
    });
    two.owners.meet(two.b_id());
    two.write("after the first machine opened again");
    let opened = two.settle(5).0;
    assert!(
        whole_because(&opened[..1], "new to this open") && only_changes(&opened[1..]),
        "{opened:?}"
    );
    two.joining.close();
    two.joining = proofs_host::open(Opening {
        path,
        start: Start::Joining,
        ..two.b.opening()
    });
    two.write("after the second machine opened again");
    assert!(only_changes(&two.settle(5).0));

    // Away for longer than the feed is kept; its other readers read it a page a tick.
    two.line.wire().down = true;
    two.write("before the feed was pruned past the second machine");
    let unapplied = two.owners.gate().seq();
    two.a.later(8 * 24 * 60 * 60 * 1000);
    for _ in 0..2_000 {
        if two.owners.gate().feed_pruned_through() >= unapplied {
            break;
        }
        two.a.later(1_000);
        turn(&mut two.owners);
    }
    two.line.wire().down = false;
    two.a.later(61_000);
    assert!(whole_because(&two.settle(5).0, "feed no longer keeps"));
    println!(
        "equal: the second machine holds all {} units the full pass sends it",
        b_equals_the_full_pass(two)
    );
}

//! The third round's tests of the tick and of its own commits: each proves a promise of a card.

use super::*;
use crate::open::{OpenArgs, Start, StoreAt};
use crate::types::Ports;

fn at(ms: u64) -> Times {
    Times { recording: Moment(ms), authority: Moment(ms) }
}

/// Start C in memory, with the build's own tables.
fn start_c() -> Gate {
    let args = OpenArgs {
        store: StoreAt::InMemory,
        keystore: core_secret::Keystore::in_memory(),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::NoRootYet,
        first_person: "the first person".into(),
        times: at(0),
    };
    Gate::open(args).unwrap_or_else(|r| panic!("start C opens: {r}"))
}

/// One commit of the core's own work about `subject`, recorded at `ms`.
fn core_commit(g: &mut Gate, subject: &[u8], ms: u64) -> Receipt {
    let c = CoreCommit::new(g, VERB_TICK, subject);
    land(g, c, at(ms)).expect("the core's commit lands").receipt
}

/// Card T21: the call a commit of the tick's own work is named by counts no commits of the Store.
/// Two vaults that differ only by writes a reader may not see name the same work, about the same
/// subject at the same moment, by the same call. Another subject or another moment is another
/// call; the same work twice at one moment is one call with two receipts.
#[test]
fn t21_the_call_of_a_core_commit_does_not_count_the_stores_commits() {
    let mut plain = start_c();
    let mut busy = start_c();
    for hidden in 0..3u8 {
        core_commit(&mut busy, &[b'h', hidden], 5);
    }
    assert_ne!(plain.seq(), busy.seq(), "the busy vault holds commits the plain one does not");

    let in_plain = core_commit(&mut plain, b"one subject", 9);
    let in_busy = core_commit(&mut busy, b"one subject", 9);
    assert_eq!(in_plain.call, in_busy.call, "a hidden commit changes no call of the core's own work");
    assert_eq!(in_plain.call, core_call(&VERB_TICK, b"one subject", Moment(9)));

    assert_ne!(in_plain.call, core_commit(&mut plain, b"another subject", 9).call);
    let later = core_commit(&mut plain, b"one subject", 10);
    assert_ne!(in_plain.call, later.call, "the moment tells two commits about one subject apart");
    let again = core_commit(&mut plain, b"one subject", 10);
    assert_eq!(later.call, again.call);
    assert_ne!(later.id, again.id, "each commit keeps a receipt of its own");
}

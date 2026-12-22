//! The third round of the Gate, `receive`: a vault that serves nothing takes nothing in; a roster is never taken
//! from a row that arrives, and is not sent.

use super::tests::*;
use super::*;
use core_base::register::Name;
use core_grant::Reach;
use core_replica::{CarriedRow, MergeRule};
use core_rows::scope::Moment;
use core_rows::store::{Row, RowKey};
use core_vault::end::{EndAct, KIND_END, TABLE_END, VaultEnd};
use core_vault::life::EndState;

/// q20, the first hole the trial vault showed: a joined pair that nobody writes to commits nothing. A row written on
/// A travels and is read on B; then each machine ticks and the two exchange, round after round, with no writer. The
/// tick's readers of the feed do not move their cursors by a commit of their own over a page of the Gate's own
/// receipts (an arrival's receipt included): that commit's receipt travels, the other machine takes it in, and its
/// reader passes that arrival the same way, for ever (7 commits a second on each machine of the trial vault).
#[test]
fn a_joined_pair_with_no_writer_comes_to_rest() {
    let mut f = fixture(true, Reach::Vault);
    let key = put_note(&mut f.a, &f.o, "n1", "w1", "from A", 50);
    let budget = crate::tick::TickBudget::default();
    let mut seqs = Vec::new();
    for round in 0..16u64 {
        let at = t(60 + round);
        f.a.tick(at, budget);
        f.b.tick(at, budget);
        exchange(&mut f.a, &mut f.b, at);
        seqs.push((f.a.seq(), f.b.seq()));
    }
    assert!(raw(&f.b, &key).is_some(), "the pair carries: A's row is on B");
    assert!(seqs[8..].windows(2).all(|w| w[0] == w[1]), "with no writer the pair comes to rest; (A, B) commit numbers by round: {seqs:?}");
}

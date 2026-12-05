//! Need C-3, through the base host in a rooted vault: a reader of the Store's feed that had nothing to tell (the
//! Gate's own reader of the waits, and the cursor of a pack that hears) keeps its place when the vault stands idle
//! for longer than the feed is kept (the Setting `store.feed_retention_ms`, seven days by default). Its next read
//! is told of no gap: the tick moves such a cursor before its upkeep prunes the feed.

use proofs_host::Vault;

const DAY: u64 = 86_400_000;

#[test]
fn a_vault_idle_for_longer_than_the_feed_is_kept_tells_no_reader_of_a_gap() {
    let mut vault = Vault::open(super::heard_change::build());
    vault.install(&proofs_test_client::declaration());
    vault.install(&super::labels::declaration());
    for days in [10, 21] {
        vault.machine.later(days * DAY);
        let (_, refusals) = vault.ticks_and_refusals(8);
        assert!(refusals.iter().all(|r| r.word.as_str() != "store.feed_gap"), "after {days} idle days no reader is told of a gap: {refusals:?}");
    }
}

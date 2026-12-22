//! Need C-3, through the base host in a rooted vault: a reader of the Store's feed that had nothing to tell (the
//! Gate's own reader of the waits, and the cursor of a pack that hears) keeps its place when the vault stands idle
//! for longer than the feed is kept (the Setting `store.feed_retention_ms`, seven days by default). Its next read
//! is told of no gap: the tick moves such a cursor before its upkeep prunes the feed.

use proofs_host::Vault;

const DAY: u64 = 86_400_000;

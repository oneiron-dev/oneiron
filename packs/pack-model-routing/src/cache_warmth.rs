//! The warmth hint: an offer whose prompt cache is warm for this request is preferred within the role's list.
//!
//! PORT of old `crates/oneiron-server/src/models/ladder/cache_warmth.rs`. Kept: the prefixes a request can have
//! cached, the lifetime of an observation, the preference within the role's list (never outside it). Replaced: the
//! map with timestamps (observations are handed in) and the vendor list at its line 32 (the windows 300 s, 3600 s
//! and 20 blocks are fields of the `model.provider` row: [`crate::forms::CacheWindows`]).

use crate::forms::{CacheWindows, Message, ToolSpec, Usage};
use core_pack_api::rows::scope::Moment;

/// One observation that a prefix was cached at an offer (old `Observation`, `ServedCacheHorizon`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observation {
    pub offer: String,
    /// The fingerprint of the prefix: never the prefix.
    pub prefix: u64,
    pub sent_at: Moment,
    pub lifetime_secs: u64,
    pub tokens: u64,
}

/// The fingerprints of the prefixes of a request that a provider with these windows can hold cached, the longest
/// first, at most `windows.blocks` (old `prefixes`, `cache_profile`). `fingerprint` hashes bytes; the caller hands
/// the core's.
pub fn prefixes(messages: &[Message], tools: &[ToolSpec], windows: &CacheWindows, fingerprint: &dyn Fn(&[u8]) -> u64) -> Vec<u64> {
    let _ = (messages, tools, windows, fingerprint);
    todo!("port of old models/ladder/cache_warmth.rs: cache_profile, prefixes, feed")
}

/// True while the observation is warm at `now` (old `Observation::warm`, `until`).
pub fn warm(observation: &Observation, now: Moment) -> bool {
    let _ = (observation, now);
    todo!("port of old models/ladder/cache_warmth.rs: Observation::warm")
}

/// The role's list with the offers whose cache is warm for one of `prefixes` moved to the front, the order
/// otherwise kept; no offer is added or dropped (old `first_warm`, `Sending::of`).
pub fn prefer_warm(offers: Vec<String>, prefixes: &[u64], seen: &[Observation], now: Moment) -> Vec<String> {
    let _ = (&offers, prefixes, seen, now);
    todo!("port of old models/ladder/cache_warmth.rs: first_warm, Sending::of")
}

/// The observation an answer leaves; none when the usage shows nothing read from or written to a cache (old
/// `Sending::answered`, `dispatched`). `long` says that the request asked for the longer window.
pub fn observed(offer: &str, prefixes: &[u64], usage: &Usage, windows: &CacheWindows, sent_at: Moment, long: bool) -> Option<Observation> {
    let _ = (offer, prefixes, usage, windows, sent_at, long);
    todo!("port of old models/ladder/cache_warmth.rs: Sending::answered, dispatched, options_mark")
}

// PORTED FROM crates/oneiron-server/src/models/ladder/cache_warmth.rs @ fc850abbb26
//! The warmth hint: an offer whose prompt cache is warm for this request is preferred within the role's list.
//!
//! PORT of old `crates/oneiron-server/src/models/ladder/cache_warmth.rs`. Kept: the prefixes a request can have
//! cached, the lifetime of an observation, the preference within the role's list (never outside it). Replaced: the
//! map with timestamps (observations are handed in) and the vendor list at its line 32 (the windows 300 s, 3600 s
//! and 20 blocks are fields of the `model.provider` row: [`crate::forms::CacheWindows`]).

use crate::forms::{CacheWindows, Message, Role, ToolSpec, Usage, bounds};
use core_pack_api::rows::scope::Moment;
use serde::Serialize;
use std::collections::{BTreeSet, VecDeque};

/// Milliseconds in a second: a `Moment` is milliseconds, the windows are seconds.
const MS: u64 = 1_000;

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

/// The next link of the chain of prefixes: the fingerprint of the link before, then `value`'s JSON, its length first
/// (old `feed`). Each part is read once: the chain is linear in the request.
fn link(before: u64, value: &impl Serialize, fingerprint: &dyn Fn(&[u8]) -> u64) -> u64 {
    let json = serde_json::to_vec(value).unwrap_or_default();
    let mut bytes = Vec::with_capacity(16 + json.len());
    bytes.extend_from_slice(&before.to_le_bytes());
    bytes.extend_from_slice(&(json.len() as u64).to_le_bytes());
    bytes.extend_from_slice(&json);
    fingerprint(&bytes)
}

/// The fingerprints of the prefixes of a request that a provider with these windows can hold cached, the longest
/// first, at most `windows.blocks` (old `prefixes`, `cache_profile`). `fingerprint` hashes bytes; the caller hands
/// the core's.
///
/// Each fingerprint covers, in the order the wire caches a prefix, the tools, every system block, then each
/// message's role and parts through the block it ends at; a prefix ends at each block of a message that is not the
/// system's. A provider that keeps no cache (no window) holds none: cold (old: a route the table does not know).
pub fn prefixes(messages: &[Message], tools: &[ToolSpec], windows: &CacheWindows, fingerprint: &dyn Fn(&[u8]) -> u64) -> Vec<u64> {
    if windows.warm_secs == 0 && windows.long_warm_secs == 0 {
        return Vec::new();
    }
    let blocks = windows.blocks as usize;
    let messages = &messages[..messages.len().min(bounds::PARTS)];
    let mut chain = link(0, &(b"model.cache_warmth.prefix.v1", tools), fingerprint);
    for message in messages.iter().filter(|message| message.role == Role::System) {
        for part in message.parts.iter().take(bounds::PARTS) {
            chain = link(chain, part, fingerprint);
        }
    }
    // Only the last `blocks` prefixes are kept: the provider looks back no further from the request's end.
    let mut last = VecDeque::with_capacity(blocks.min(bounds::PARTS));
    for message in messages.iter().filter(|message| message.role != Role::System) {
        chain = link(chain, &message.role, fingerprint);
        for part in message.parts.iter().take(bounds::PARTS) {
            chain = link(chain, part, fingerprint);
            if blocks > 0 {
                if last.len() == blocks {
                    last.pop_front();
                }
                last.push_back(chain);
            }
        }
    }
    last.into_iter().rev().collect()
}

/// True while the observation is warm at `now` (old `Observation::warm`, `until`).
pub fn warm(observation: &Observation, now: Moment) -> bool {
    now.0.saturating_sub(observation.sent_at.0) < observation.lifetime_secs.saturating_mul(MS)
}

/// The moment the observation goes cold (old `Observation::until`).
fn until(observation: &Observation) -> u64 {
    observation.sent_at.0.saturating_add(observation.lifetime_secs.saturating_mul(MS))
}

/// The role's list with the offers whose cache is warm for one of `prefixes` moved to the front, the order
/// otherwise kept; no offer is added or dropped (old `first_warm`, `Sending::of`).
pub fn prefer_warm(offers: Vec<String>, prefixes: &[u64], seen: &[Observation], now: Moment) -> Vec<String> {
    let wanted: BTreeSet<u64> = prefixes.iter().copied().collect();
    let warm_at: BTreeSet<&str> = seen.iter().filter(|seen| wanted.contains(&seen.prefix) && warm(seen, now)).map(|seen| seen.offer.as_str()).collect();
    let (mut first, rest): (Vec<String>, Vec<String>) = offers.into_iter().partition(|offer| warm_at.contains(offer.as_str()));
    first.extend(rest);
    first
}

/// The observation an answer leaves; none when the usage shows nothing read from or written to a cache (old
/// `Sending::answered`, `dispatched`). `long` says that the request asked for the longer window.
///
/// A prefix is noted only on the provider's own usage: the longest prefix, the one the request marks, when the
/// provider reports a cache write (FIX 6493), with the tokens read and written as its extent, warm from the send for
/// the lifetime of the window asked. A window the provider does not keep notes nothing. An answer that only read
/// refreshes a prefix noted before: [`refreshed`].
pub fn observed(offer: &str, prefixes: &[u64], usage: &Usage, windows: &CacheWindows, sent_at: Moment, long: bool) -> Option<Observation> {
    let input = &usage.input;
    if input.cache_write == 0 {
        return None;
    }
    let lifetime_secs = if long { windows.long_warm_secs } else { windows.warm_secs };
    let prefix = *prefixes.first()?;
    (lifetime_secs > 0).then(|| Observation { offer: offer.to_owned(), prefix, sent_at, lifetime_secs, tokens: input.cache_read.saturating_add(input.cache_write) })
}

/// The note an answer that read from the cache refreshes (FIX 6494): of the observations `seen` warm at `sent_at` for
/// this offer and one of `prefixes`, the one whose extent is the provider's cache read and no other's, warm again
/// from this send. A read that names no noted prefix, or more than one, refreshes nothing. Added beside the spine's
/// names: the old answer read the notes held at the dispatch, which `observed` is not handed.
pub fn refreshed(offer: &str, prefixes: &[u64], usage: &Usage, seen: &[Observation], sent_at: Moment) -> Option<Observation> {
    let read = usage.input.cache_read;
    if read == 0 {
        return None;
    }
    let wanted: BTreeSet<u64> = prefixes.iter().copied().collect();
    let mut matching = seen.iter().filter(|seen| seen.offer == offer && seen.tokens == read && wanted.contains(&seen.prefix) && warm(seen, sent_at));
    match (matching.next(), matching.next()) {
        (Some(one), None) => Some(Observation { sent_at, ..one.clone() }),
        _ => None,
    }
}

/// True when `seen` replaces `prior`, the note kept for the same offer and prefix: a send that answers late never
/// shortens a later one's note (old `CacheWarmth::note`). Added beside the spine's names.
pub fn replaces(prior: Option<&Observation>, seen: &Observation) -> bool {
    prior.is_none_or(|prior| until(prior) < until(seen))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{InputUsage, Part};

    const WINDOWS: CacheWindows = CacheWindows { warm_secs: 300, long_warm_secs: 3_600, blocks: 20 };
    const NOW: Moment = Moment(1_700_000_000_000);

    /// FNV-1a: a stand-in for the core's fingerprint.
    fn fnv(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3))
    }

    fn text(role: Role, words: &[&str]) -> Message {
        Message { role, parts: words.iter().map(|word| Part::Text { text: (*word).to_owned(), signature: None }).collect() }
    }

    fn written(read: u64, write: u64) -> Usage {
        Usage { input: InputUsage { total: read + write, cache_read: read, cache_write: write }, ..Usage::default() }
    }

    fn seen(offer: &str, prefix: u64, sent_at: Moment, tokens: u64) -> Observation {
        Observation { offer: offer.to_owned(), prefix, sent_at, lifetime_secs: 300, tokens }
    }

    #[test]
    fn a_longer_request_holds_the_shorter_ones_prefixes_and_a_changed_tool_or_system_block_holds_none() {
        let short = [text(Role::System, &["rules"]), text(Role::User, &["a", "b"])];
        let long = [text(Role::System, &["rules"]), text(Role::User, &["a", "b"]), text(Role::Assistant, &["c"])];
        let of_short = prefixes(&short, &[], &WINDOWS, &fnv);
        let of_long = prefixes(&long, &[], &WINDOWS, &fnv);
        assert_eq!(of_short.len(), 2);
        assert_eq!(&of_long[1..], &of_short[..], "the longest first; the shorter request's prefixes are the longer one's tail");
        let other_system = [text(Role::System, &["other"]), text(Role::User, &["a", "b"])];
        let tool = ToolSpec { name: "look".into(), description: String::new(), input_schema: "{}".into() };
        for changed in [prefixes(&other_system, &[], &WINDOWS, &fnv), prefixes(&short, &[tool], &WINDOWS, &fnv)] {
            assert!(changed.iter().all(|prefix| !of_short.contains(prefix)));
        }
    }

    #[test]
    fn at_most_the_providers_blocks_are_held_from_the_requests_end() {
        let words: Vec<String> = (0..50).map(|n| n.to_string()).collect();
        let message = text(Role::User, &words.iter().map(String::as_str).collect::<Vec<_>>());
        let all = prefixes(std::slice::from_ref(&message), &[], &CacheWindows { blocks: 100, ..WINDOWS }, &fnv);
        let twenty = prefixes(std::slice::from_ref(&message), &[], &WINDOWS, &fnv);
        assert_eq!((all.len(), twenty.len()), (50, 20));
        assert_eq!(&all[..20], &twenty[..]);
    }

    #[test]
    fn fix_6495_a_provider_that_keeps_no_cache_holds_no_prefix() {
        let request = [text(Role::User, &["a"])];
        assert!(prefixes(&request, &[], &CacheWindows::default(), &fnv).is_empty());
        assert!(prefixes(&request, &[], &CacheWindows { blocks: 0, ..WINDOWS }, &fnv).is_empty());
        assert_eq!(observed("offer-a", &[1], &written(0, 10), &CacheWindows::default(), NOW, false), None);
    }

    #[test]
    fn fix_6493_only_a_cache_write_notes_the_marked_prefix_for_the_window_asked() {
        assert_eq!(observed("offer-a", &[7, 6], &written(40, 0), &WINDOWS, NOW, false), None);
        let note = observed("offer-a", &[7, 6], &written(40, 60), &WINDOWS, NOW, false).unwrap();
        assert_eq!(note, Observation { offer: "offer-a".into(), prefix: 7, sent_at: NOW, lifetime_secs: 300, tokens: 100 });
        assert_eq!(observed("offer-a", &[7], &written(0, 60), &WINDOWS, NOW, true).unwrap().lifetime_secs, 3_600);
        assert_eq!(observed("offer-a", &[7], &written(0, 60), &CacheWindows { long_warm_secs: 0, ..WINDOWS }, NOW, true), None);
    }

    #[test]
    fn fix_6494_a_read_of_one_noted_extent_refreshes_it_and_of_none_or_two_refreshes_nothing() {
        let held = [seen("offer-a", 1, NOW, 40), seen("offer-a", 2, NOW, 90), seen("offer-a", 3, NOW, 90)];
        let later = Moment(NOW.0 + 100_000);
        assert_eq!(refreshed("offer-a", &[1, 2, 3], &written(40, 0), &held, later), Some(seen("offer-a", 1, later, 40)));
        assert_eq!(refreshed("offer-a", &[1, 2, 3], &written(90, 0), &held, later), None, "two notes of the same extent");
        assert_eq!(refreshed("offer-a", &[1, 2, 3], &written(55, 0), &held, later), None);
        assert_eq!(refreshed("offer-b", &[1], &written(40, 0), &held, later), None, "another offer's note");
        assert_eq!(refreshed("offer-a", &[1], &written(40, 0), &held, Moment(NOW.0 + 300_000)), None, "gone cold");
    }

    #[test]
    fn a_note_is_warm_for_its_lifetime_and_a_late_answer_never_shortens_a_later_note() {
        let note = seen("offer-a", 1, NOW, 10);
        assert!(warm(&note, NOW) && warm(&note, Moment(NOW.0 + 299_999)) && !warm(&note, Moment(NOW.0 + 300_000)));
        let later = seen("offer-a", 1, Moment(NOW.0 + 5_000), 10);
        assert!(replaces(None, &note) && replaces(Some(&note), &later) && !replaces(Some(&later), &note));
    }

    #[test]
    fn fix_6029_warm_offers_go_first_within_the_roles_list_and_none_is_added_or_dropped() {
        let offers: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
        // `c` and `b` are warm for a wanted prefix; `a`'s note is of another prefix, `d`'s went cold, `z` is not in the list.
        let notes = [seen("c", 5, NOW, 1), seen("a", 9, NOW, 1), seen("d", 5, Moment(NOW.0 - 400_000), 1), seen("z", 5, NOW, 1), seen("b", 6, NOW, 1)];
        assert_eq!(prefer_warm(offers.clone(), &[5, 6], &notes, NOW), ["b", "c", "a", "d"].map(String::from).to_vec());
        assert_eq!(prefer_warm(offers.clone(), &[], &notes, NOW), offers);
    }
}

// PORTED FROM crates/oneiron/src/reaction/read.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/reaction/signal.rs @ fc850abbb26
//! Reading reactions: the pills of a turn, and what is new on one's own turns. Values in, values out: the body
//! hands in only the entries its act's view gave.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::forms::{Pill, ReactionEntry, Reactor};
use core_pack_api::base::hex;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;

/// The names a line shows before the rest is counted as `+N`.
/// Old `reaction/read.rs`, `NAMED_REACTORS`.
pub const NAMED_REACTORS: usize = 2;

/// The most bytes a cursor's text may hold. A ceiling on text the caller chose, set high: no policy. A longer one
/// is refused as [`BadCursor`] before it is decoded.
pub const MAX_CURSOR_TEXT_BYTES: usize = 4096;

/// The pills of one turn from every entry on it (oldest first): the marks that are live, each with the count of
/// its reactors and whether `me` is one of them. Two entries of one reactor and mark count once; a mark whose
/// every chain is taken back has no pill. Marks stand in the order of their first live put.
/// Old `reaction/read.rs`, `pills_in`.
pub fn pills(entries: &[ReactionEntry], me: &Reactor) -> Vec<Pill> {
    // Per chain: the place of its first put since its last take-back (`None` while the chain is taken back).
    let mut first_live_put: BTreeMap<(&Reactor, &str), Option<usize>> = BTreeMap::new();
    for (place, entry) in entries.iter().enumerate() {
        let slot = first_live_put.entry((&entry.by, entry.mark.as_str())).or_default();
        match (entry.put, *slot) {
            (false, _) => *slot = None,
            (true, None) => *slot = Some(place),
            (true, Some(_)) => {}
        }
    }
    let mut live: Vec<(usize, &Reactor, &str)> =
        first_live_put.into_iter().filter_map(|((by, mark), place)| place.map(|place| (place, by, mark))).collect();
    live.sort_unstable_by_key(|&(place, _, _)| place);
    let mut pills: Vec<Pill> = Vec::new();
    let mut pill_of_mark: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, by, mark) in live {
        let at = *pill_of_mark.entry(mark).or_insert_with(|| {
            pills.push(Pill { mark: mark.to_owned(), count: 0, mine: false });
            pills.len() - 1
        });
        let pill = &mut pills[at];
        pill.count = pill.count.saturating_add(1);
        pill.mine |= by == me;
    }
    pills
}

/// One line for a reader: the mark, its count, the first names and how many more (`mark x8 (Anna, Ben, +6)` with
/// the old file's own signs). `names` holds only the reactors the reader may be told.
/// Old `reaction/read.rs`, `reaction_line`.
pub fn reaction_line(mark: &str, count: usize, names: &[String]) -> String {
    let shown = names.len().min(NAMED_REACTORS);
    let mut people = names[..shown].join(", ");
    if count > shown {
        if !people.is_empty() {
            people.push_str(", ");
        }
        people.push_str(&format!("+{}", count - shown));
    }
    format!("{mark}×{count} ({people})")
}

/// A put or a take-back of a mark on one of the reader's own turns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signal {
    pub turn: RowKey,
    pub by: Reactor,
    pub mark: String,
    /// When the entry was written here.
    pub recorded_at: Moment,
    pub taken_back: bool,
    /// The key of the entry's row: it orders two signals of one moment.
    pub entry: RowKey,
}

/// Why a cursor is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadCursor;

/// The place of a signal in the feed: its moment, the key of its entry's row, then a put before its take-back.
/// Every entry is a row of one table (`channels.reaction`), so its key's bytes order it.
fn feed_place(signal: &Signal) -> (u64, &[u8], u8) {
    (signal.recorded_at.0, &signal.entry.key, u8::from(signal.taken_back))
}

/// The cursor of a signal: its moment, its entry and whether it is a take-back, as text.
/// Old `reaction/signal.rs`, `ReactionSignal::key` and `cursor_hex`.
pub fn cursor_of(signal: &Signal) -> String {
    let (moment, entry, taken_back) = feed_place(signal);
    let mut text = hex::encode(&moment.to_be_bytes());
    hex::encode_into(entry, &mut text);
    hex::encode_into(&[taken_back], &mut text);
    text
}

/// The feed place a cursor names: hex of either case, eight bytes of moment, the entry's key, one byte of flag.
/// Old `reaction/signal.rs`, `parse_cursor` (FIX 1435: a text that is no signal cursor is refused).
fn place_of_cursor(cursor: &str) -> Result<(u64, Vec<u8>, u8), BadCursor> {
    if cursor.len() > MAX_CURSOR_TEXT_BYTES {
        return Err(BadCursor);
    }
    let bytes = hex::decode_vec_any_case(cursor).ok_or(BadCursor)?;
    if bytes.len() < 9 {
        return Err(BadCursor);
    }
    let (moment, rest) = bytes.split_at(8);
    let (entry, flag) = rest.split_at(rest.len() - 1);
    let moment = u64::from_be_bytes(moment.try_into().map_err(|_| BadCursor)?);
    Ok((moment, entry.to_vec(), flag[0]))
}

/// What is new for `me`: the signals strictly after `after`, in feed order (by moment, then by entry, a put
/// before its take-back), never one `me` made, with the cursor of the last one given. (The old FIX 15412 also
/// guards an imported message, which names who its source says spoke and is not the reader's own turn: that is the
/// rule of whoever picks the reader's own turns, the body that hands the signals in.) A cursor that
/// is no signal cursor is refused (FIX 1435). The caller hands in only signals of turns the reader may read, so
/// a cursor never names a signal the reader was not shown.
/// Old `reaction/signal.rs`, `ReactionSignalPaging::checked`, `page` and `page_reaction_signals`.
pub fn signals_after(signals: Vec<Signal>, me: &Reactor, after: Option<&str>) -> Result<(Vec<Signal>, Option<String>), BadCursor> {
    // The cursor is checked before the feed is read (old `ReactionSignalPaging::checked`).
    let after = after.map(place_of_cursor).transpose()?;
    let mut signals: Vec<Signal> = signals
        .into_iter()
        .filter(|signal| &signal.by != me)
        .filter(|signal| {
            after.as_ref().is_none_or(|(moment, entry, flag)| {
                feed_place(signal).cmp(&(*moment, entry.as_slice(), *flag)) == Ordering::Greater
            })
        })
        .collect();
    signals.sort_by(|a, b| feed_place(a).cmp(&feed_place(b)));
    let next = signals.last().map(cursor_of);
    Ok((signals, next))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::register::Name;
    use proptest::prelude::*;

    fn reactor(address: &str) -> Reactor {
        Reactor::Outside { platform: Name::new("channels.test_platform"), address: address.to_owned() }
    }

    fn entry(by: &str, mark: &str, put: bool) -> ReactionEntry {
        ReactionEntry {
            turn: RowKey::new(Name::new("notes.note"), b"turn-1".to_vec()),
            by: reactor(by),
            mark: mark.to_owned(),
            put,
            occurred_at: Moment(1_000),
            origin: None,
        }
    }

    fn signal(by: &str, at: u64, entry: &[u8], taken_back: bool) -> Signal {
        Signal {
            turn: RowKey::new(Name::new("notes.note"), b"turn-1".to_vec()),
            by: reactor(by),
            mark: "👍".to_owned(),
            recorded_at: Moment(at),
            taken_back,
            entry: RowKey::new(Name::new("channels.reaction"), entry.to_vec()),
        }
    }

    /// Two entries of one reactor and mark count once, a taken-back chain has no pill, a put after a take-back
    /// counts again, marks stand in the order of their first live put, and `mine` marks the reader's own.
    #[test]
    fn pills_count_each_live_reactor_once_in_the_order_of_the_first_live_put() {
        let entries = [
            entry("a", "👍", true),
            entry("b", "🎉", true),
            entry("a", "👍", true),
            entry("c", "🎉", true),
            entry("a", "👍", false),
            entry("d", "❤", true),
            entry("b", "👍", true),
            entry("a", "👍", true),
            entry("d", "❤", false),
        ];
        assert_eq!(
            pills(&entries, &reactor("b")),
            vec![
                Pill { mark: "🎉".to_owned(), count: 2, mine: true },
                Pill { mark: "👍".to_owned(), count: 2, mine: true },
            ]
        );
        assert_eq!(pills(&[], &reactor("b")), Vec::new());
    }

    /// The old line: the mark, `×`, the count, at most two names, and the rest as `+N`.
    #[test]
    fn a_line_names_two_reactors_and_counts_the_rest() {
        let names = ["Anna".to_owned(), "Ben".to_owned(), "Cleo".to_owned()];
        assert_eq!(reaction_line("👍", 8, &names), "👍×8 (Anna, Ben, +6)");
        assert_eq!(reaction_line("👍", 2, &names[..2]), "👍×2 (Anna, Ben)");
        assert_eq!(reaction_line("👍", 3, &[]), "👍×3 (+3)", "a reactor the reader may not be told is only counted");
        assert_eq!(reaction_line("👍", 1, &names[..1]), "👍×1 (Anna)");
    }

    /// FIX 1435: a cursor that is no signal cursor is refused, before any signal is read; a cursor of either
    /// case is read; the text is bounded before it is decoded.
    #[test]
    fn fix_1435_a_cursor_that_is_no_signal_cursor_is_refused() {
        let me = reactor("me");
        for bad in ["", "zz", "0", "00000000000000", &"0".repeat(MAX_CURSOR_TEXT_BYTES + 2)] {
            assert_eq!(signals_after(vec![signal("a", 1, b"e", false)], &me, Some(bad)), Err(BadCursor), "{bad:?}");
        }
        let cursor = cursor_of(&signal("a", 7, b"\xab", false)).to_uppercase();
        assert_eq!(signals_after(vec![signal("a", 7, b"\xab", true)], &me, Some(&cursor)).map(|page| page.0.len()), Ok(1));
    }

    /// FIX 15412: the reader's own reactions never come back to them as news.
    #[test]
    fn fix_15412_a_reader_is_never_told_of_a_reaction_of_their_own() {
        let me = reactor("me");
        let (page, next) = signals_after(vec![signal("me", 5, b"e1", false), signal("a", 6, b"e2", false)], &me, None).unwrap();
        assert_eq!(page.iter().map(|s| s.by.clone()).collect::<Vec<_>>(), vec![reactor("a")]);
        assert_eq!(next, Some(cursor_of(&page[0])));
        assert_eq!(signals_after(vec![signal("me", 5, b"e1", false)], &me, None), Ok((Vec::new(), None)));
    }

    proptest! {
        /// Any feed, given in any order and read from any of its own cursors, gives exactly the signals after that
        /// cursor, in feed order (moment, entry, a put before its take-back), and reading on from the last cursor
        /// gives nothing new: no signal is skipped or repeated across moments that tie.
        #[test]
        fn a_feed_read_from_its_own_cursor_skips_and_repeats_nothing(
            raw in proptest::collection::vec((0u64..4, proptest::collection::vec(any::<u8>(), 0..3), any::<bool>()), 0..16),
            cut in any::<prop::sample::Index>(),
        ) {
            let me = reactor("me");
            let feed: Vec<Signal> = raw.iter().map(|(at, key, back)| signal("a", *at, key, *back)).collect();
            let (all, last) = signals_after(feed.clone(), &me, None).unwrap();
            prop_assert!(all.windows(2).all(|w| feed_place(&w[0]) <= feed_place(&w[1])));
            prop_assert_eq!(all.len(), feed.len());
            if let Some(last) = last {
                prop_assert_eq!(signals_after(feed.clone(), &me, Some(&last)).unwrap(), (Vec::new(), None));
            }
            if !all.is_empty() {
                let from = cut.index(all.len());
                let cursor = cursor_of(&all[from]);
                let (rest, _) = signals_after(feed.clone(), &me, Some(&cursor)).unwrap();
                let expected: Vec<Signal> = all.iter().filter(|s| feed_place(s) > feed_place(&all[from])).cloned().collect();
                prop_assert_eq!(rest, expected);
            }
        }
    }
}

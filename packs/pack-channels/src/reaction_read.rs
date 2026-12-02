// PORTED FROM crates/oneiron/src/reaction/read.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/reaction/signal.rs @ fc850abbb26
//! Reading reactions: the pills of a turn, and what is new on one's own turns. Values in, values out: the body
//! hands in only the entries its act's view gave.

use std::collections::BTreeMap;

use crate::forms::{Pill, ReactionEntry, Reactor};
use crate::reaction_chain::{BoundIds, standing_puts};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;

/// The names a line shows before the rest is counted as `+N`.
/// Old `reaction/read.rs`, `NAMED_REACTORS`.
pub const NAMED_REACTORS: usize = 2;

/// The most signals one read answers; a larger ask is served in pages of this size, each with the cursor of the
/// next. A ceiling in code, the old number.
/// Old `reaction/signal.rs`, `MAX_REACTION_SIGNAL_PAGE`.
pub const MAX_SIGNAL_PAGE: usize = 1000;

/// The chains of one turn in which a put stands ([`standing_puts`]: the one rule of which put is live), each with
/// the place of its oldest standing put, in the order of those places.
fn live_chains<'a>(entries: &'a [ReactionEntry], bound: &BoundIds) -> Vec<(usize, &'a Reactor, &'a str)> {
    let mut live: Vec<(usize, &Reactor, &str)> =
        standing_puts(entries, bound).into_iter().filter_map(|((by, mark), puts)| puts.first().map(|&place| (place, by, mark))).collect();
    live.sort_unstable_by_key(|&(place, _, _)| place);
    live
}

/// The pills of one turn from every entry on it (oldest first): the marks that are live, each with the count of
/// its reactors and whether `me` is one of them. Two puts of one reactor and mark count once; a mark none of whose
/// puts stands has no pill. Marks stand in the order of their first standing put.
/// Old `reaction/read.rs`, `pills_in`.
pub fn pills(entries: &[ReactionEntry], bound: &BoundIds, me: &Reactor) -> Vec<Pill> {
    let mut pills: Vec<Pill> = Vec::new();
    let mut pill_of_mark: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, by, mark) in live_chains(entries, bound) {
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

/// The reactors a line of `mark` NAMES: the first [`NAMED_REACTORS`] of the mark's live reactors (in the pill's
/// order) that `nameable` admits. A reactor it does not admit is counted in the line's total and falls into its
/// `+N`, never named; `nameable` is asked only until the line is full. EVERY reactor answered is a SOURCE of the
/// read: the line's name is read from that reactor's own row, and the body names that row as read, so the line
/// goes with the row (FIX 1435).
/// Old `reaction/read.rs`, `grouped_lines_in`.
pub fn named_reactors<'a>(entries: &'a [ReactionEntry], bound: &BoundIds, mark: &str, mut nameable: impl FnMut(&Reactor) -> bool) -> Vec<&'a Reactor> {
    let mut named = Vec::with_capacity(NAMED_REACTORS);
    for (_, by, _) in live_chains(entries, bound).into_iter().filter(|&(_, _, of)| of == mark) {
        if named.len() == NAMED_REACTORS {
            break;
        }
        if nameable(by) {
            named.push(by);
        }
    }
    named
}

/// One line for a reader: the mark, its count, the first names and how many more (`mark x8 (First, Second, +6)` with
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
    /// The id of the entry: it orders two signals of one moment.
    pub entry: Id,
}

/// A signal as the body read it, with the three facts the old read checked before it built one. Each is read
/// through the view of the act: none is a word of the input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub signal: Signal,
    /// The turn was IMPORTED: it names who its source says spoke, never a turn the reader wrote here (FIX 15412).
    pub turn_is_imported: bool,
    /// The reactor may read the entry: the audience rule of the write, read again.
    pub reactor_reads_it: bool,
    /// The reader may read the entry.
    pub reader_reads_it: bool,
}

/// Why a read of the feed is refused before the feed is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageFault {
    /// The text is no signal cursor (FIX 1435).
    BadCursor,
    /// A page of no signal was asked for.
    NoLimit,
}

/// One bounded page. `next` is the exclusive cursor of its last signal, given only when more signals stand after
/// it; it tells apart several signals recorded in one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignalPage {
    pub signals: Vec<Signal>,
    pub next: Option<String>,
}

/// The bytes of one stored id (`Id::to_stored`).
const STORED_ID_BYTES: usize = 33;

/// The bytes of a cursor: eight of the moment, the entry's stored id, one of the flag. ONE fixed shape.
/// Old `reaction/signal.rs`, `CURSOR_BYTES` (25: the old id held 16 bytes).
pub const CURSOR_BYTES: usize = 8 + STORED_ID_BYTES + 1;

/// The place of a signal in the feed: its moment, its entry's id, then a put before its take-back.
/// Old `reaction/signal.rs`, `ReactionSignal::key`.
fn feed_place(signal: &Signal) -> [u8; CURSOR_BYTES] {
    let mut place = [0u8; CURSOR_BYTES];
    place[..8].copy_from_slice(&signal.recorded_at.0.to_be_bytes());
    place[8..CURSOR_BYTES - 1].copy_from_slice(&signal.entry.to_stored());
    place[CURSOR_BYTES - 1] = u8::from(signal.taken_back);
    place
}

/// The cursor of a signal: its place in the feed, as text.
/// Old `reaction/signal.rs`, `cursor_hex`.
pub fn cursor_of(signal: &Signal) -> String {
    hex::encode(&feed_place(signal))
}

/// The feed place a cursor names. A signal cursor is hex (of either case) of EXACTLY [`CURSOR_BYTES`] bytes whose
/// entry reads as a stored id and whose last byte is 0 or 1: any other text is refused, before it is decoded when
/// its length is wrong.
/// Old `reaction/signal.rs`, `parse_cursor` (FIX 1435: a text that is no signal cursor is refused).
fn place_of_cursor(cursor: &str) -> Result<[u8; CURSOR_BYTES], PageFault> {
    if cursor.len() != 2 * CURSOR_BYTES {
        return Err(PageFault::BadCursor);
    }
    let place: [u8; CURSOR_BYTES] = hex::decode_vec_any_case(cursor).and_then(|bytes| bytes.try_into().ok()).ok_or(PageFault::BadCursor)?;
    if Id::from_stored(&place[8..CURSOR_BYTES - 1]).is_none() || place[CURSOR_BYTES - 1] > 1 {
        return Err(PageFault::BadCursor);
    }
    Ok(place)
}

/// What is new for `me`: at most `limit` signals (and at most [`MAX_SIGNAL_PAGE`]) strictly after `after`, in feed
/// order (by moment, then by entry, a put before its take-back), with the cursor of the page's last signal when
/// more stand after it. A limit of 0 and a cursor that is no signal cursor are refused before the feed is read
/// (FIX 1435). Never told (FIX 15412 and the old read's admissions): a reaction `me` made; one on an IMPORTED
/// turn; one its reactor may not read; one the reader may not read.
/// Old `reaction/signal.rs`, `ReactionSignalPaging::checked`, `page`, `each_reaction_signal_since`.
// WAITS[CHAN-R3]: no read verb answers the feed yet; the body that will hands in each candidate with its facts.
pub fn signals_after(candidates: Vec<Candidate>, me: &Reactor, after: Option<&str>, limit: usize) -> Result<SignalPage, PageFault> {
    if limit == 0 {
        return Err(PageFault::NoLimit);
    }
    let limit = limit.min(MAX_SIGNAL_PAGE);
    let after = after.map(place_of_cursor).transpose()?;
    // The first `limit + 1` places after the cursor are kept, never the whole feed (old `page`).
    let mut kept: BTreeMap<[u8; CURSOR_BYTES], Signal> = BTreeMap::new();
    for candidate in candidates {
        let told = !candidate.turn_is_imported && candidate.reactor_reads_it && candidate.reader_reads_it && &candidate.signal.by != me;
        let place = feed_place(&candidate.signal);
        if !told || after.is_some_and(|cursor| place <= cursor) {
            continue;
        }
        kept.insert(place, candidate.signal);
        if kept.len() > limit + 1 {
            kept.pop_last();
        }
    }
    let mut signals: Vec<Signal> = kept.into_values().collect();
    let next = (signals.len() > limit).then(|| cursor_of(&signals[limit - 1]));
    signals.truncate(limit);
    Ok(SignalPage { signals, next })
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

    fn none() -> BoundIds {
        BoundIds::new()
    }

    fn signal(by: &str, at: u64, entry: u8, taken_back: bool) -> Signal {
        Signal {
            turn: RowKey::new(Name::new("notes.note"), b"turn-1".to_vec()),
            by: reactor(by),
            mark: "👍".to_owned(),
            recorded_at: Moment(at),
            taken_back,
            entry: Id::of(crate::purposes::THREAD_KEY, &[&[entry]]),
        }
    }

    /// A candidate every admission of which holds.
    fn told(signal: Signal) -> Candidate {
        Candidate { signal, turn_is_imported: false, reactor_reads_it: true, reader_reads_it: true }
    }

    fn feed_of(signals: &[Signal]) -> Vec<Candidate> {
        signals.iter().cloned().map(told).collect()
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
            pills(&entries, &none(), &reactor("b")),
            vec![
                Pill { mark: "🎉".to_owned(), count: 2, mine: true },
                Pill { mark: "👍".to_owned(), count: 2, mine: true },
            ]
        );
        assert_eq!(pills(&[], &none(), &reactor("b")), Vec::new());
    }

    /// The pills read which put stands by the chain's one rule: a platform's removal of ONE of two peer puts of a
    /// reactor leaves the reactor's pill, and the removal of the other takes it.
    #[test]
    fn a_pill_stands_while_one_put_of_its_reactor_stands() {
        let removal = |id: &str| ReactionEntry { origin: Some(id.to_owned()), ..entry("a", "👍", false) };
        let mut entries = vec![entry("a", "👍", true), entry("a", "👍", true), removal("s2")];
        let bound = BoundIds::from([(0, "s1".to_owned()), (1, "s2".to_owned())]);
        assert_eq!(pills(&entries, &bound, &reactor("a")), vec![Pill { mark: "👍".to_owned(), count: 1, mine: true }]);
        entries.push(removal("s1"));
        assert_eq!(pills(&entries, &bound, &reactor("a")), Vec::new());
    }

    /// The old line: the mark, `×`, the count, at most two names, and the rest as `+N`.
    #[test]
    fn a_line_names_two_reactors_and_counts_the_rest() {
        let names = ["First".to_owned(), "Second".to_owned(), "Third".to_owned()];
        assert_eq!(reaction_line("👍", 8, &names), "👍×8 (First, Second, +6)");
        assert_eq!(reaction_line("👍", 2, &names[..2]), "👍×2 (First, Second)");
        assert_eq!(reaction_line("👍", 3, &[]), "👍×3 (+3)", "a reactor the reader may not be told is only counted");
        assert_eq!(reaction_line("👍", 1, &names[..1]), "👍×1 (First)");
    }

    /// FIX 1435 and the old ruling on withheld names: a line names only reactors the reader may be told, the first
    /// two of them in the pill's order; each one named is answered so that its row is a source of the read; a
    /// reactor who is not nameable is never answered; nobody is asked once the line is full.
    #[test]
    fn fix_1435_a_line_names_only_nameable_reactors_and_each_is_a_source_of_the_read() {
        let entries = [entry("a", "👍", true), entry("b", "👍", true), entry("c", "🎉", true), entry("d", "👍", true), entry("e", "👍", true), entry("b", "👍", false)];
        let mut asked = Vec::new();
        let named = named_reactors(&entries, &none(), "👍", |by| {
            asked.push(by.clone());
            by != &reactor("a")
        });
        assert_eq!(named, vec![&reactor("d"), &reactor("e")], "a is withheld, b took the mark back, c put another mark");
        assert_eq!(asked, vec![reactor("a"), reactor("d"), reactor("e")]);
        let mut asks = 0;
        assert_eq!(named_reactors(&entries, &none(), "👍", |_| { asks += 1; true }).len(), NAMED_REACTORS);
        assert_eq!(asks, NAMED_REACTORS, "the line was full: the third reactor's row is not read");
    }

    /// FIX 1435: a cursor is ONE fixed shape (the moment, the entry's id, a flag of 0 or 1); any other text is
    /// refused before a signal is read: a shorter or longer one, one that is no hex, one whose flag is no boolean,
    /// one whose entry is no stored id. A cursor of either case is read. A page of no signal is refused.
    #[test]
    fn fix_1435_a_cursor_that_is_no_signal_cursor_is_refused() {
        let me = reactor("me");
        let feed = || feed_of(&[signal("a", 7, 1, true)]);
        let good = cursor_of(&signal("a", 7, 1, false));
        assert_eq!(good.len(), 2 * CURSOR_BYTES);
        let no_flag = &good[..good.len() - 2];
        let (flag_of_two, longer, no_hex) = (format!("{no_flag}02"), format!("{good}00"), format!("{no_flag}zz"));
        let no_id = format!("{}{}", &good[..16], "f".repeat(good.len() - 16 - 2) + "00");
        for bad in ["", "zz", "0", "00000000000000", "000000000000000000", no_flag, &flag_of_two, &longer, &no_hex, &no_id] {
            assert_eq!(signals_after(feed(), &me, Some(bad), 10), Err(PageFault::BadCursor), "{bad:?}");
        }
        assert_eq!(signals_after(feed(), &me, Some(&good.to_uppercase()), 10).map(|page| page.signals.len()), Ok(1));
        assert_eq!(signals_after(feed(), &me, None, 0), Err(PageFault::NoLimit));
    }

    /// Old `page`: a read answers at most its limit, in feed order, with a cursor only while more stand after it;
    /// reading on from that cursor gives the rest, nothing twice.
    #[test]
    fn a_page_holds_at_most_its_limit_and_names_a_cursor_only_while_more_stand() {
        let me = reactor("me");
        let feed = [signal("a", 3, 1, false), signal("a", 1, 2, false), signal("a", 2, 3, false)];
        let first = signals_after(feed_of(&feed), &me, None, 2).unwrap();
        assert_eq!(first.signals, vec![feed[1].clone(), feed[2].clone()]);
        assert_eq!(first.next, Some(cursor_of(&feed[2])));
        let rest = signals_after(feed_of(&feed), &me, first.next.as_deref(), 2).unwrap();
        assert_eq!(rest, SignalPage { signals: vec![feed[0].clone()], next: None });
        assert_eq!(signals_after(feed_of(&feed), &me, None, usize::MAX).unwrap().next, None, "a limit over the ceiling is served as the ceiling");
    }

    /// FIX 15412: the reader is never told of a reaction of their own, of one on an IMPORTED turn (it names who
    /// its source says spoke, not a turn the reader wrote here), of one its reactor may not read, or of one the
    /// reader may not read.
    #[test]
    fn fix_15412_a_reader_is_told_only_of_admitted_reactions_of_others_on_turns_written_here() {
        let me = reactor("me");
        let shown = told(signal("a", 6, 2, false));
        let feed = vec![
            told(signal("me", 5, 1, false)),
            shown.clone(),
            Candidate { turn_is_imported: true, ..told(signal("a", 7, 3, false)) },
            Candidate { reactor_reads_it: false, ..told(signal("a", 8, 4, false)) },
            Candidate { reader_reads_it: false, ..told(signal("a", 9, 5, false)) },
        ];
        assert_eq!(signals_after(feed, &me, None, 10), Ok(SignalPage { signals: vec![shown.signal], next: None }));
    }

    proptest! {
        /// Any feed, given in any order and read from any of its own cursors, gives exactly the signals after that
        /// cursor, in feed order (moment, entry, a put before its take-back), and paging through it with any limit
        /// gives every signal once: no signal is skipped or repeated across moments that tie.
        #[test]
        fn a_feed_read_from_its_own_cursor_skips_and_repeats_nothing(
            raw in proptest::collection::btree_set((0u64..4, 0u8..4, any::<bool>()), 0..16),
            cut in any::<prop::sample::Index>(),
            limit in 1usize..5,
        ) {
            let me = reactor("me");
            let feed: Vec<Signal> = raw.iter().rev().map(|(at, key, back)| signal("a", *at, *key, *back)).collect();
            let all = signals_after(feed_of(&feed), &me, None, MAX_SIGNAL_PAGE).unwrap();
            prop_assert!(all.signals.windows(2).all(|w| feed_place(&w[0]) < feed_place(&w[1])));
            prop_assert_eq!((all.signals.len(), &all.next), (feed.len(), &None));
            let (mut paged, mut cursor) = (Vec::new(), None::<String>);
            loop {
                let page = signals_after(feed_of(&feed), &me, cursor.as_deref(), limit).unwrap();
                prop_assert!(page.signals.len() <= limit);
                paged.extend(page.signals);
                match page.next {
                    Some(next) => cursor = Some(next),
                    None => break,
                }
            }
            prop_assert_eq!(&paged, &all.signals);
            if !all.signals.is_empty() {
                let from = cut.index(all.signals.len());
                let rest = signals_after(feed_of(&feed), &me, Some(&cursor_of(&all.signals[from])), MAX_SIGNAL_PAGE).unwrap();
                prop_assert_eq!(rest.signals, all.signals[from + 1..].to_vec());
            }
        }
    }
}

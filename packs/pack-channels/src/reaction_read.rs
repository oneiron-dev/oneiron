// PORTED FROM crates/oneiron/src/reaction/read.rs @ fc850abbb26
//! Reading reactions: the pills of a turn, and the reactors a line of one mark names. Values in, values out: the
//! body hands in only the entries its act's view gave.

use std::collections::BTreeMap;

use crate::forms::{Pill, ReactionEntry, Reactor};
use crate::reaction_chain::{BoundIds, standing_puts};

/// The names a line shows before the rest is counted as `+N`.
/// Old `reaction/read.rs`, `NAMED_REACTORS`.
pub const NAMED_REACTORS: usize = 2;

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

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::scope::Moment;
    use core_pack_api::rows::store::RowKey;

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
}

//! The reader's scope and the reader rule (design chapter 6, "The reader rule in full"; NI-1).
//!
//! "The reader: the caller, the machine the answer goes to, and the audience, met into one. The
//! Gate alone makes this value, once per read." Three functions hold that sentence, from values only:
//! - [`reader_scope`] turns what the Gate proved of ONE reader into that reader's scope value;
//! - [`met_into_one`] meets the values of everyone an answer reaches (SC6, SC7: a reader more only narrows);
//! - [`readable`] is the one filter of a read. What the reader may not read is absent from its
//!   result, with no reason and no count, so it cannot change what the reader gets (SC10, SC12, SC13).
//!
//! A [`Readable`] is made only by [`readable`]: a count, a rank or a page taken over `Readable`s
//! is a sum over what this reader may read (SC11).

use crate::audience::Shown;
use crate::stricter::{Meet, SightRules};
use crate::{Moment, Place, ScopeValue, ScopeValueRules, Sight, Window, level};
use core_base::fingerprint::Id;

/// The band of a sealed row: above every band a Grant, a seat, a room or a given scope can clear.
/// "A sealed row is sealed from everyone else, and the Owner opens it": only [`Proved::Owner`]
/// gives a sight that reaches it.
// TRIAL[seam-sealed-band]: a band is a row's value and belongs beside `core_rows::scope::level::RESTRICTED`; asked of the lead, kept here until the seam has it.
pub const SEALED: u8 = u8::MAX;

/// What the Gate proved of one reader.
#[derive(Clone, Copy, Debug)]
pub enum Proved<'a> {
    /// An Owner of the vault, and the worlds the answer's rows sit in. An Owner adds no term: every
    /// place of those worlds, every moment, every band, the sealed one included.
    Owner { worlds: &'a [Id] },
    /// Anyone else (a member, an agent, a machine, a pack, a contact): one sight per proved fact:
    /// a Grant in force that gives the read power, a seat in a project, a window of a room or a
    /// private thread, the scope the Owner gave a contact, a place whose public rows anyone sees.
    Sights(&'a [Sight]),
}

/// THE reader's scope: values in, the scope value out. The Gate calls this once per reader with
/// what it proved, and hands the value to Memory's read, to the audience rule and to a body.
///
/// For everyone but an Owner no sight reaches above [`level::RESTRICTED`], whatever the fact
/// claims. The value is the same whatever order the facts were proved in (two machines agree): a
/// sight of no moment or inside another is left out, the rest are sorted.
pub fn reader_scope(reader: Id, at: Moment, proved: Proved<'_>) -> ScopeValue {
    let sights = match proved {
        Proved::Owner { worlds } => worlds.iter().map(|w| Sight { place: Place::whole_world(*w), window: Window::ALWAYS, floor: SEALED }).collect(),
        Proved::Sights(sights) => sights.iter().map(|s| Sight { floor: s.floor.min(level::RESTRICTED), ..*s }).collect(),
    };
    ScopeValue { reader, at, sights: canonical(sights) }
}

/// The caller, the machine the answer goes to and the audience, met into one: the value that
/// admits a row exactly when every one of them admits it. It keeps the caller's name and moment.
/// No value of another reader, no default and no second credential can widen it (SC7).
pub fn met_into_one(caller: &ScopeValue, others: &[ScopeValue]) -> ScopeValue {
    let mut sights = caller.sights.clone();
    for other in others {
        sights = sights.iter().flat_map(|a| other.sights.iter().filter_map(move |b| a.meet(b))).collect();
    }
    ScopeValue { reader: caller.reader, at: caller.at, sights: canonical(sights) }
}

fn canonical(mut sights: Vec<Sight>) -> Vec<Sight> {
    sights.retain(|s| s.window.meet(&Window::ALWAYS).is_some());
    sights.sort_by_key(|s| (s.place, s.window.from, s.window.until, s.floor));
    sights.dedup();
    let all = sights.clone();
    sights.retain(|s| !all.iter().any(|wider| wider != s && s.is_inside(wider)));
    sights
}

/// One row a read would give: the row, every source its words came from (Memory hands them in
/// flat, nested ones included; a link to a location is no source), and what would be given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked<T> {
    pub row: Shown,
    pub sources: Vec<Shown>,
    pub body: T,
}

/// A row this reader may read. Only [`readable`] makes one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Readable<T>(T);

impl<T> Readable<T> {
    pub fn get(&self) -> &T {
        &self.0
    }
    pub fn into_body(self) -> T {
        self.0
    }
}

/// The reader rule: of `asked`, the rows `reader` may read, in the order asked. A row is given
/// when the reader's scope admits it and every one of its sources; else it is absent, exactly as
/// a row that never existed. A scope of no sight asks for no row at all (SC20).
pub fn readable<T>(reader: &ScopeValue, asked: impl IntoIterator<Item = Asked<T>>) -> Vec<Readable<T>> {
    if reader.sights.is_empty() {
        return Vec::new();
    }
    let admits = |s: &Shown| reader.admits(&s.place, s.written, s.level);
    asked.into_iter().filter(|a| admits(&a.row) && a.sources.iter().all(admits)).map(|a| Readable(a.body)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Axis;
    use core_base::fingerprint::Purpose;
    use proptest::collection::vec;
    use proptest::prelude::*;

    const P: Purpose = Purpose::new("test.scope.reader");
    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }
    fn axis(kind: &str, n: u8) -> Axis {
        if n == 0 { Axis::Whole } else { Axis::One(id(&format!("{kind}{n}"))) }
    }
    fn place() -> impl Strategy<Value = Place> {
        (0..2u8, 0..2u8, 0..2u8, 0..3u8).prop_map(|(w, f, r, p)| Place {
            world: id(&format!("w{w}")),
            facet: axis("f", f),
            relationship: axis("r", r),
            project: axis("p", p),
        })
    }
    fn band() -> impl Strategy<Value = u8> {
        prop_oneof![0..=level::RESTRICTED, Just(SEALED)]
    }
    fn sight() -> impl Strategy<Value = Sight> {
        (place(), proptest::option::of(0..40u64), proptest::option::of(0..40u64), band())
            .prop_map(|(place, from, until, floor)| Sight { place, window: Window { from: from.map(Moment), until: until.map(Moment) }, floor })
    }
    fn shown() -> impl Strategy<Value = Shown> {
        (0..1000u32, place(), 0..40u64, band()).prop_map(|(n, place, written, level)| Shown { row: id(&format!("row{n}")), place, written: Moment(written), level })
    }
    fn asked() -> impl Strategy<Value = (Shown, Vec<Shown>)> {
        (shown(), vec(shown(), 0..3))
    }
    fn value(who: &str, sights: &[Sight]) -> ScopeValue {
        reader_scope(id(who), Moment(50), Proved::Sights(sights))
    }

    proptest! {
        /// NI-1, the twin vaults in small: the second vault holds every row of the first, and woven
        /// between them rows this reader may not read.
        #[test]
        fn ni_1_what_a_reader_may_not_read_does_not_reach_it_and_does_not_change_what_it_gets(
            sights in vec(sight(), 0..4),
            first in vec(asked(), 0..8),
            woven in vec((asked(), 0..9usize), 0..8),
        ) {
            let reader = value("reader", &sights);
            let may_read = |(row, sources): &(Shown, Vec<Shown>)| std::iter::once(row).chain(sources).all(|s| reader.admits(&s.place, s.written, s.level));
            let numbered = |rows: Vec<(Shown, Vec<Shown>)>, from: usize| -> Vec<Asked<usize>> {
                rows.into_iter().enumerate().map(|(n, (row, sources))| Asked { row, sources, body: from + n }).collect()
            };
            let hidden_in_first: Vec<usize> = first.iter().enumerate().filter(|(_, a)| !may_read(a)).map(|(n, _)| n).collect();
            let first = numbered(first, 0);
            let mut second = first.clone();
            for (n, (hidden, at)) in woven.into_iter().filter(|(a, _)| !may_read(a)).enumerate() {
                let hidden = numbered(vec![hidden], 1000 + n).remove(0);
                second.insert(at.min(second.len()), hidden);
            }
            let given = readable(&reader, first);
            prop_assert!(given.iter().all(|r| !hidden_in_first.contains(r.get())), "a row the reader may not read reached it");
            prop_assert_eq!(given, readable(&reader, second), "rows the reader may not read changed what it got");
        }

        /// SC6 and SC7: an answer that reaches several readers shows what every one of them may
        /// read and nothing more; and the value does not depend on the order of the proofs.
        #[test]
        fn sc_7_the_met_scope_admits_exactly_what_every_reader_admits(
            a in vec(sight(), 0..4), b in vec(sight(), 0..4), c in vec(sight(), 0..4), row in shown(),
        ) {
            let (caller, machine, audience) = (value("caller", &a), value("machine", &b), value("audience", &c));
            let met = met_into_one(&caller, &[machine.clone(), audience.clone()]);
            let admits = |v: &ScopeValue| v.admits(&row.place, row.written, row.level);
            prop_assert_eq!(admits(&met), admits(&caller) && admits(&machine) && admits(&audience));
            prop_assert_eq!(met.reader, caller.reader);
            let raw = ScopeValue { reader: caller.reader, at: caller.at, sights: a.clone() };
            prop_assert_eq!(admits(&caller), row.level != SEALED && admits(&raw), "the value admits what the proved sights admit, below the sealed band");
            let backwards: Vec<Sight> = a.iter().rev().copied().collect();
            prop_assert_eq!(value("caller", &backwards), caller);
        }
    }

    proptest! {
        /// SP-1, SC1 and SC6: what a turn in a room may draw on, and what the audience rule lets be
        /// shown there, are one rule: a member without a value or with a narrower one narrows both,
        /// and one who left counts in neither.
        #[test]
        fn sc_6_the_scope_of_an_audience_admits_a_row_exactly_when_the_audience_rule_lets_it_be_shown(
            caller in vec(sight(), 0..4),
            members in vec((vec(sight(), 0..3), any::<bool>(), any::<bool>()), 0..4),
            row in shown(),
        ) {
            use crate::audience::{audience_scope, judge_audience};
            let at = Moment(50);
            let caller = value("caller", &caller);
            let left = Window { from: None, until: Some(Moment(40)) };
            let roster = crate::Roster {
                of: id("room"),
                members: members.iter().enumerate().map(|(n, (_, _, is_in))| crate::Member { who: id(&format!("member{n}")), window: if *is_in { Window::ALWAYS } else { left }, role: None }).collect(),
            };
            let values: Vec<ScopeValue> = members.iter().enumerate().filter(|(_, (_, has_value, _))| *has_value).map(|(n, (sights, _, _))| value(&format!("member{n}"), sights)).collect();
            let may_be_shown = judge_audience(&[row], &roster, &[], &values, at).is_ok();
            let drawn_on = audience_scope(&caller, &roster, &[], &values, at);
            prop_assert_eq!(drawn_on.admits(&row.place, row.written, row.level), caller.admits(&row.place, row.written, row.level) && may_be_shown);
        }
    }

    /// The ruling "a sealed row is sealed from everyone else, and the Owner opens it", against the
    /// bands and the reader rule.
    #[test]
    fn a_sealed_row_is_sealed_from_everyone_else_and_the_owner_opens_it() {
        let world = id("w1");
        let whole = Place::whole_world(world);
        let row = |name: &'static str, level: u8, sources: Vec<Shown>| Asked { row: Shown { row: id(name), place: whole, written: Moment(5), level }, sources, body: name };
        let sealed = row("sealed", SEALED, vec![]);
        let from_sealed = row("made from the sealed row", level::PRIVATE, vec![sealed.row]);
        let restricted = row("restricted", level::RESTRICTED, vec![]);
        let vault = || vec![sealed.clone(), from_sealed.clone(), restricted.clone()];
        let bodies = |v: &ScopeValue, rows: Vec<Asked<&'static str>>| readable(v, rows).into_iter().map(Readable::into_body).collect::<Vec<_>>();
        // Everyone else: even a proved sight over the whole world that claims every band.
        let admin = reader_scope(id("admin"), Moment(9), Proved::Sights(&[Sight { place: whole, window: Window::ALWAYS, floor: u8::MAX }]));
        assert_eq!(bodies(&admin, vault()), ["restricted"]);
        assert_eq!(bodies(&admin, vault()), bodies(&admin, vec![restricted.clone()]), "the same as a vault that never held the sealed row");
        for band in [level::PUBLIC, level::PRIVATE, level::SENSITIVE, level::UNSTAMPED, level::RESTRICTED] {
            assert!(band < SEALED && admin.admits(&whole, Moment(5), band), "band {band} is below the sealed one");
        }
        // The Owner opens it, and what was made from it.
        let owner = reader_scope(id("owner"), Moment(9), Proved::Owner { worlds: &[world] });
        assert_eq!(bodies(&owner, vault()), ["sealed", "made from the sealed row", "restricted"]);
        // An answer of the Owner's that also reaches someone else is sealed from that someone.
        assert_eq!(bodies(&met_into_one(&owner, &[admin]), vault()), ["restricted"]);
        // SC20: a scope of no sight asks for no row.
        let nobody = ScopeValue::nothing(id("nobody"), Moment(9));
        assert!(readable(&nobody, std::iter::from_fn(|| -> Option<Asked<()>> { panic!("a row was looked up for a reader that may see nothing") })).is_empty());
    }
}

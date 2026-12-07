//! The reader's scope and the reader rule (design chapter 6, "The reader rule in full"; NI-1).
//!
//! "The reader: the caller, the machine the answer goes to, and the audience, met into one. The
//! Gate alone makes this value, once per read." Three functions hold that sentence, from values only:
//! - [`reader_scope`] turns what the Gate proved of ONE reader into that reader's scope value;
//! - [`met_into_one`] meets the values of everyone an answer reaches (SC6, SC7: a reader more only
//!   narrows), and [`resumed`] is the same meet for a read that goes on later (SC8);
//! - [`readable`] is the one filter of a read. What the reader may not read is absent from its
//!   result, with no reason and no count, so it cannot change what the reader gets (SC10, SC12, SC13).
//!
//! A [`Readable`] is made only by [`readable`]: a count, a rank or a page taken over `Readable`s
//! is a sum over what this reader may read (SC11).

use crate::addressed::Addressed;
use crate::audience::Shown;
use crate::stricter::{Meet, SightRules};
use crate::{Moment, Place, ScopeValue, ScopeValueRules, Sight, Window, level};
use core_base::fingerprint::Id;
use core_rows::store::ReaderRule;

/// What the Gate proved of one reader.
#[derive(Clone, Copy, Debug)]
pub enum Proved<'a> {
    /// An Owner of the vault, and the worlds the answer's rows sit in. An Owner adds no term: every
    /// place of those worlds, every moment, every band, the sealed one ([`level::SEALED`]) included:
    /// "a sealed row is sealed from everyone else, and the Owner opens it".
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
        Proved::Owner { worlds } => worlds.iter().map(|w| Sight { place: Place::whole_world(*w), window: Window::ALWAYS, floor: level::SEALED }).collect(),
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

/// The scope a read is resumed under (a next page, a held read served later): what the reader may
/// read now, met with what the saved lane held. A lane saved by another reader resumes as nothing:
/// no second credential and no later Grant widens a saved lane (SC8).
pub fn resumed(saved: &ScopeValue, now: &ScopeValue) -> ScopeValue {
    match saved.reader == now.reader {
        true => met_into_one(now, std::slice::from_ref(saved)),
        false => ScopeValue::nothing(now.reader, now.at),
    }
}

// PORTED FROM crates/oneiron/src/claim/scoped_read/receipt.rs @ fc850abbb26
/// The receipt of a read: what the caller asked under, whose scope bounded it, and what it was
/// read under. It names readers and places, never a row, and it carries no count of what was
/// withheld: a count of hidden rows is no declared release (design chapter 6, "The releases").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadReceipt {
    pub requested: ScopeValue,
    /// Every other reader the answer reaches, sorted.
    pub ceilings: Vec<Id>,
    /// The meet: [`met_into_one`] of the two.
    pub read_under: ScopeValue,
}

/// The receipt of the read that [`met_into_one`] of the same values bounds.
pub fn read_receipt(caller: &ScopeValue, others: &[ScopeValue]) -> ReadReceipt {
    let mut ceilings: Vec<Id> = others.iter().map(|v| v.reader).collect();
    ceilings.sort();
    ceilings.dedup();
    ReadReceipt { requested: caller.clone(), ceilings, read_under: met_into_one(caller, others) }
}

fn canonical(mut sights: Vec<Sight>) -> Vec<Sight> {
    sights.retain(|s| s.window.meet(&Window::ALWAYS).is_some());
    sights.sort_by_key(|s| (s.place, s.window.from, s.window.until, s.floor));
    sights.dedup();
    let all = sights.clone();
    sights.retain(|s| !all.iter().any(|wider| wider != s && s.is_inside(wider)));
    sights
}

/// One source of a row's words: where it sits, and who it is addressed to when it is addressed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub shown: Shown,
    pub to: Option<Addressed>,
}

/// The sources of one row's words, as the notion that owns the row proved them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sources {
    /// Every source, nested ones included, flat (a link to a location is no source). Empty for a
    /// row that was written and not made from others.
    Proved(Vec<Source>),
    /// Some source is unknown, unreadable, or its lookup failed. This is a value of its own and no
    /// band: no proof is no authority to show the row to anyone, the Owner included (SC26). A
    /// sealed row is another thing: its sources are proved and its band is [`level::SEALED`].
    Unproved,
}

impl Sources {
    /// Proved sources of which none is addressed to anyone.
    pub fn unaddressed(sources: impl IntoIterator<Item = Shown>) -> Sources {
        Sources::Proved(sources.into_iter().map(|shown| Source { shown, to: None }).collect())
    }
}

/// One row a read would give: the row, the sources of its words, and what would be given. `body`
/// may be a key: then a body is loaded only for a [`Readable`] (SC30).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked<T> {
    pub row: Shown,
    pub sources: Sources,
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

/// The test of one row: its sources are proved, and the reader's scope admits it and every one of
/// them, and every addressed source is for this read (`is_for`). Unproved sources are refused
/// before any band or place is compared.
fn may_read<T>(reader: &ScopeValue, asked: &Asked<T>, is_for: &dyn Fn(&Addressed) -> bool) -> bool {
    let admits = |s: &Shown| reader.admits(&s.place, s.written, s.level);
    match &asked.sources {
        Sources::Unproved => false,
        Sources::Proved(sources) => admits(&asked.row) && sources.iter().all(|s| admits(&s.shown) && s.to.as_ref().is_none_or(is_for)),
    }
}

/// The reader rule: of `asked`, the rows `reader` may read, in the order asked. A row is given
/// when its sources are proved and the reader's scope admits it and every one of them; else it is
/// absent, exactly as a row that never existed. Unproved sources are refused before any band or
/// place is compared, so no scope, the Owner's included, reaches such a row. A scope of no sight
/// asks for no row at all (SC20). This rule knows nobody a row is addressed to: a row made from an
/// addressed source is absent here, and is read through [`crate::addressed::readable_addressed`].
pub fn readable<T>(reader: &ScopeValue, asked: impl IntoIterator<Item = Asked<T>>) -> Vec<Readable<T>> {
    readable_where(reader, asked, &|_| false)
}

/// "A sealed row is sealed from everyone else": besides an Owner, whose scope reaches the sealed band, ONE reader
/// opens a row stamped at that band, the person who WROTE it. True when `asked` sits at the sealed band, `reader`
/// is `written_by`, and the reader rule ([`readable`]) admits the reader at the row's place and moment and at every
/// source of its words: the row's own band is the one thing not compared. For ONE reader's own value, asked once
/// for every reader an answer reaches and never with a value met into one ([`met_into_one`] keeps the caller's
/// name, and this rule reads that name). It opens no row of another person, nothing to a pack or a machine that
/// acts for the person, nothing whose sources are unproved, and nothing to a scope of no sight. Whether the band
/// is the row's own stamp or the seal of its lineage is the caller's to know: only the first is the writer's to open.
pub fn sealed_row_opened_by_its_writer(reader: &ScopeValue, written_by: Id, asked: &Asked<()>) -> bool {
    let at_its_place = Asked { row: Shown { level: level::PUBLIC, ..asked.row }, sources: asked.sources.clone(), body: () };
    asked.row.level >= level::SEALED && reader.reader == written_by && !readable(reader, [at_its_place]).is_empty()
}

/// THE judge of a held row (`ReaderRule::Holders`; the row only named holders read): true when `reader` is a named
/// person holder of the row, or is the vault's Owner ([`owner_access`], the one door of his access to a held row:
/// PERSONBAND-OWNER-READ); and in every case the reader rule ([`readable`])
/// admits the reader at the row's place and moment and at every source of its words (the band is Memory's other
/// test, which this judge is asked beside: it narrows, it never widens). For ONE reader's own value, never one met
/// into one ([`met_into_one`] keeps the caller's name). It opens nothing to a power holder yet (a later run judges
/// powers), nothing to a scope of no sight, nothing whose sources are unproved, and no row to a pack or a machine
/// that acts for a holder.
pub fn held_row_readable(reader: &ScopeValue, holders: &core_rows::memory::Holders, asked: &Asked<()>) -> bool {
    held_row_readable_as(reader, reader, holders, asked)
}

/// [`held_row_readable`] for a reader on the way of an act its CALLER started (a pack's own Grant in a port call or
/// a filler act): the holders term is judged against `caller`, the value of the act's first caller, who keeps its
/// name through every pack on the way (a named holder, or the Owner by [`owner_access`]); the reader rule at the
/// row's place and sources is judged against `reader`'s own value. With `caller` the reader itself it is
/// [`held_row_readable`]. It can NOT give a held row to an act whose caller is neither a holder nor the Owner, nor
/// skip the holders term for any reader.
pub fn held_row_readable_as(reader: &ScopeValue, caller: &ScopeValue, holders: &core_rows::memory::Holders, asked: &Asked<()>) -> bool {
    let named = holders.names_person(caller.reader);
    let the_owner = !named && owner_access(caller, &asked.row.place, asked.row.written);
    let at_its_place = Asked { row: Shown { level: level::PUBLIC, ..asked.row }, sources: asked.sources.clone(), body: () };
    (named || the_owner) && !readable(reader, [at_its_place]).is_empty()
}

/// THE Owner's access to a row (the owner's ruling PERSONBAND-OWNER-READ: the Owner of a vault opens, reads and may
/// edit every row in it, a member's held row included): true when `reader` is the vault's Owner at the row's
/// `place` and moment `written` (the one scope that reaches the sealed band there). Every write of the Owner's on
/// a row Memory judges (`core_memory::write_target`, `erase_target`) passes HERE. The ruling's second half: each act
/// of his that is given, or writes, a held row he does not hold leaves an access record in its own commit (the
/// Gate's `commit::owner_access_records`, which asks this same judge), and the row's holders read the log
/// (`memory.owner_access`). This judge is a value and records nothing itself. It can NOT admit a reader who is no
/// Owner, nor the Owner of another place.
pub fn owner_access(reader: &ScopeValue, place: &Place, written: Moment) -> bool {
    reader.admits(place, written, level::SEALED)
}

/// [`readable`], with who an addressed source is for.
pub(crate) fn readable_where<T>(reader: &ScopeValue, asked: impl IntoIterator<Item = Asked<T>>, is_for: &dyn Fn(&Addressed) -> bool) -> Vec<Readable<T>> {
    if reader.sights.is_empty() {
        return Vec::new();
    }
    asked.into_iter().filter(|a| may_read(reader, a, is_for)).map(|a| Readable(a.body)).collect()
}

/// One row of a plain table as the Gate read it, for [`plain_row_readable`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlainRow {
    /// Where the row sits, when it was written, and its band. A plain row carries no band of its
    /// own ([`level::UNSTAMPED`]); one whose lineage is sealed is handed in at [`level::SEALED`].
    pub row: Shown,
    /// The subject the row names (`core_rows::store::subject_of_key`), when it names one.
    pub subject: Option<Id>,
    /// The rows it names as sources, as the notion that keeps its lineage proved them; none for a
    /// row that names no source.
    pub sources: Sources,
}

/// Who reads a row of a plain table, by the rule its kind declares (need G95): ONE reader's scope
/// value and one row, values only. The Gate asks it once for EVERY reader an answer reaches (the
/// caller, the machine, each of an audience), never with a value met into one: a met value keeps
/// the caller's name, and the subject rule reads that name.
///
/// What no rule reaches: a row handed in at the sealed band is read through [`readable`] alone, so
/// the Owner opens it and no one else does; a row whose sources are unproved reaches nobody, the
/// Owner included; a scope of no sight is shown nothing (SC20). A kind that declares no rule
/// (`ReaderRule::Undeclared`) adds no narrowing to a row that is neither: it reads as before.
pub fn plain_row_readable(rule: ReaderRule, reader: &ScopeValue, asked: &PlainRow) -> bool {
    let at_band = |band: u8| reader.admits(&asked.row.place, asked.row.written, band);
    let by_the_reader_rule = || !readable(reader, [Asked { row: asked.row, sources: asked.sources.clone(), body: () }]).is_empty();
    if asked.row.level >= level::SEALED || asked.sources == Sources::Unproved {
        return by_the_reader_rule();
    }
    match rule {
        ReaderRule::Undeclared => true,
        ReaderRule::AnyoneInThePlace => at_band(asked.row.level),
        // The Owner is the one reader whose scope reaches the sealed band of the row's place.
        ReaderRule::SubjectAndOwner => (asked.subject == Some(reader.reader) && !reader.sights.is_empty()) || at_band(level::SEALED),
        ReaderRule::ReadersOfSources => match &asked.sources {
            Sources::Proved(named) if !named.is_empty() => by_the_reader_rule(),
            _ => at_band(level::SEALED),
        },
        // A plain row carries no holders row (the rule fits no plain table yet): no one reads it by this rule.
        ReaderRule::Holders => false,
    }
}

/// A kept result (an answer stored to be given again) is one output: it is served only when the
/// reader may read, now, every row recorded with it and every source of each, and else it is
/// absent whole, never in part (SC17, SC12). A scope of no sight is served no kept result and
/// asks for no recorded row; the first row the reader may not read ends the asking.
pub fn kept_result<T>(reader: &ScopeValue, recorded: impl IntoIterator<Item = Asked<()>>, output: T) -> Option<Readable<T>> {
    if reader.sights.is_empty() {
        return None;
    }
    recorded.into_iter().all(|a| may_read(reader, &a, &|_| false)).then_some(Readable(output))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_values::{id, shown, sight, value};
    use proptest::collection::vec;
    use proptest::prelude::*;

    fn asked() -> impl Strategy<Value = (Shown, Vec<Shown>)> {
        (shown(), vec(shown(), 0..3))
    }

    proptest! {
        /// NI-1, the twin vaults in small: the second vault holds every row of the first, and woven
        /// between them rows this reader may not read. SC14: the rows given are the admitted ones,
        /// whole and in the order asked, and nothing stands in for a row withheld. SC19, Scope's half:
        /// one admission judges every row asked, wherever the caller took it from (a row staged
        /// in an overlay and a stored row are both an `Asked`), and no row changes it for another.
        #[test]
        fn ni_1_what_a_reader_may_not_read_does_not_reach_it_and_does_not_change_what_it_gets(
            sights in vec(sight(), 0..4),
            seen in shown(),
            first in vec(asked(), 0..8),
            woven in vec((asked(), 0..9usize), 0..8),
        ) {
            // One sight more that holds `seen`, so the reader may read at least that row: an answer
            // that gave nothing at all would fail here.
            let mut sights = sights;
            sights.push(Sight { place: seen.place, window: Window::ALWAYS, floor: seen.level.min(level::RESTRICTED) });
            let mut first = first;
            first.insert(first.len() / 2, (Shown { level: seen.level.min(level::RESTRICTED), ..seen }, vec![]));
            let reader = value("reader", &sights);
            let may_read = |(row, sources): &(Shown, Vec<Shown>)| std::iter::once(row).chain(sources).all(|s| reader.admits(&s.place, s.written, s.level));
            let numbered = |rows: Vec<(Shown, Vec<Shown>)>, from: usize| -> Vec<Asked<usize>> {
                rows.into_iter().enumerate().map(|(n, (row, sources))| Asked { row, sources: Sources::unaddressed(sources), body: from + n }).collect()
            };
            // What the reader must get: the rows of the first vault it may read, in their order.
            let expected: Vec<usize> = first.iter().enumerate().filter(|(_, a)| may_read(a)).map(|(n, _)| n).collect();
            let first = numbered(first, 0);
            let mut second = first.clone();
            for (n, (hidden, at)) in woven.into_iter().filter(|(a, _)| !may_read(a)).enumerate() {
                let hidden = numbered(vec![hidden], 1000 + n).remove(0);
                second.insert(at.min(second.len()), hidden);
            }
            let given: Vec<usize> = readable(&reader, first).into_iter().map(Readable::into_body).collect();
            prop_assert_eq!(&given, &expected, "the reader got a row it may not read, or lost one it may");
            let from_second: Vec<usize> = readable(&reader, second).into_iter().map(Readable::into_body).collect();
            prop_assert_eq!(given, from_second, "rows the reader may not read changed what it got");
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
            prop_assert_eq!(admits(&caller), row.level != level::SEALED && admits(&raw), "the value admits what the proved sights admit, below the sealed band");
            // SC8: a resumed read stays inside the saved lane and inside what the reader may read now.
            let later = value("caller", &c);
            prop_assert_eq!(admits(&resumed(&caller, &later)), admits(&caller) && admits(&later));
            prop_assert!(!admits(&resumed(&machine, &later)), "a lane saved by another reader was resumed");
            let receipt = read_receipt(&caller, &[audience.clone(), machine.clone()]);
            prop_assert_eq!((&receipt.requested, &receipt.read_under), (&caller, &met), "the receipt says what was asked and what was read under");
            prop_assert_eq!(receipt.ceilings.len(), 2);
            let backwards: Vec<Sight> = a.iter().rev().copied().collect();
            prop_assert_eq!(value("caller", &backwards), caller);
        }
    }

    proptest! {
        /// SP-1, SC1 and SC6: the scope of a room's audience, and what the audience rule lets be
        /// shown there, are one rule: a member without a value or with a narrower one narrows both,
        /// one who left counts in neither, and nobody the act names (a contact, someone present who
        /// is not on the roster) is dropped from the check. What must come out is worked out here
        /// from that sentence, apart from the selector the two functions share.
        #[test]
        fn sc_6_the_scope_of_an_audience_admits_a_row_exactly_when_the_audience_rule_lets_it_be_shown(
            caller in vec(sight(), 0..4),
            members in vec((vec(sight(), 0..3), any::<bool>(), any::<bool>()), 0..4),
            named in vec((vec(sight(), 0..3), any::<bool>()), 0..3),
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
            let named_ids: Vec<Id> = (0..named.len()).map(|n| id(&format!("named{n}"))).collect();
            let values: Vec<ScopeValue> = members.iter().enumerate().filter(|(_, (_, has_value, _))| *has_value).map(|(n, (sights, _, _))| value(&format!("member{n}"), sights))
                .chain(named.iter().enumerate().filter(|(_, (_, has_value))| *has_value).map(|(n, (sights, _))| value(&format!("named{n}"), sights)))
                .collect();
            let admits = |v: &ScopeValue| v.admits(&row.place, row.written, row.level);
            let every_reader_admits = members.iter().enumerate().filter(|(_, (_, _, is_in))| *is_in).all(|(n, (sights, has_value, _))| *has_value && admits(&value(&format!("member{n}"), sights)))
                && named.iter().enumerate().all(|(n, (sights, has_value))| *has_value && admits(&value(&format!("named{n}"), sights)));
            prop_assert_eq!(judge_audience(&[row], &roster, &named_ids, &values, at).is_ok(), every_reader_admits);
            let scope = audience_scope(&caller, &roster, &named_ids, &values, at);
            prop_assert_eq!(admits(&scope), admits(&caller) && every_reader_admits);
        }
    }

    /// The ruling "a sealed row is sealed from everyone else, and the Owner opens it", against the
    /// bands and the reader rule.
    #[test]
    fn a_sealed_row_is_sealed_from_everyone_else_and_the_owner_opens_it() {
        let world = id("w1");
        let whole = Place::whole_world(world);
        let row = |name: &'static str, level: u8, sources: Vec<Shown>| Asked { row: Shown { row: id(name), place: whole, written: Moment(5), level }, sources: Sources::unaddressed(sources), body: name };
        let sealed = row("sealed", level::SEALED, vec![]);
        let from_sealed = row("made from the sealed row", level::PRIVATE, vec![sealed.row]);
        let restricted = row("restricted", level::RESTRICTED, vec![]);
        let vault = || vec![sealed.clone(), from_sealed.clone(), restricted.clone()];
        let bodies = |v: &ScopeValue, rows: Vec<Asked<&'static str>>| readable(v, rows).into_iter().map(Readable::into_body).collect::<Vec<_>>();
        // Everyone else: even a proved sight over the whole world that claims every band.
        let admin = reader_scope(id("admin"), Moment(9), Proved::Sights(&[Sight { place: whole, window: Window::ALWAYS, floor: u8::MAX }]));
        assert_eq!(bodies(&admin, vault()), ["restricted"]);
        assert_eq!(bodies(&admin, vault()), bodies(&admin, vec![restricted.clone()]), "the same as a vault that never held the sealed row");
        for band in [level::PUBLIC, level::PRIVATE, level::SENSITIVE, level::UNSTAMPED, level::RESTRICTED] {
            assert!(band < level::SEALED && admin.admits(&whole, Moment(5), band), "band {band} is below the sealed one");
        }
        // The Owner opens it, and what was made from it.
        let owner = reader_scope(id("owner"), Moment(9), Proved::Owner { worlds: &[world] });
        assert_eq!(bodies(&owner, vault()), ["sealed", "made from the sealed row", "restricted"]);
        // An answer of the Owner's that also reaches someone else is sealed from that someone.
        assert_eq!(bodies(&met_into_one(&owner, &[admin]), vault()), ["restricted"]);
        // SC20: a scope of no sight asks for no row; a sight of no moment (it ends before the first) is no sight.
        let no_moment = Sight { place: whole, window: Window { from: None, until: Some(Moment(0)) }, floor: level::RESTRICTED };
        for nobody in [ScopeValue::nothing(id("nobody"), Moment(9)), reader_scope(id("nobody"), Moment(9), Proved::Sights(&[no_moment]))] {
            assert!(readable(&nobody, std::iter::from_fn(|| -> Option<Asked<()>> { panic!("a row was looked up for a reader that may see nothing") })).is_empty());
        }
    }

    /// SC17: a result kept from an earlier read is served again only through the reader rule, under
    /// what the reader may read now: its own row and every source recorded with it, exactly.
    #[test]
    fn sc_17_a_kept_result_is_served_only_while_its_row_and_every_recorded_source_are_still_readable() {
        let whole = Place::whole_world(id("w1"));
        let room = Place { relationship: crate::Axis::One(id("room")), ..whole };
        let project = Place { project: crate::Axis::One(id("project")), ..whole };
        let see = |place| Sight { place, window: Window::ALWAYS, floor: level::RESTRICTED };
        let at = |name: &'static str, place| Shown { row: id(name), place, written: Moment(5), level: level::PRIVATE };
        let kept = || vec![
            Asked { row: at("summary", project), sources: Sources::unaddressed(vec![at("a line in the room", room)]), body: "summary" },
            Asked { row: at("note", project), sources: Sources::unaddressed(vec![]), body: "note" },
            Asked { row: at("record lost", project), sources: Sources::Unproved, body: "its sources were not recorded" },
        ];
        let bodies = |v: &ScopeValue| readable(v, kept()).into_iter().map(Readable::into_body).collect::<Vec<_>>();
        let then = reader_scope(id("reader"), Moment(9), Proved::Sights(&[see(room), see(project)]));
        assert_eq!(bodies(&then), ["summary", "note"]);
        // The reader's sight of the room is gone. The summary sits where they may still read, and
        // one of its recorded sources does not: it is not served again, and nothing stands in for it.
        let now = reader_scope(id("reader"), Moment(30), Proved::Sights(&[see(project)]));
        assert_eq!(bodies(&resumed(&then, &now)), ["note"]);
        assert_eq!(bodies(&now), ["note"]);
        // A kept answer made from several rows is one output: served whole, or not at all.
        let recorded = |rows: usize| kept().into_iter().take(rows).map(|a| Asked { row: a.row, sources: a.sources, body: () });
        assert_eq!(kept_result(&then, recorded(2), "the answer").map(Readable::into_body), Some("the answer"));
        assert_eq!(kept_result(&now, recorded(2), "the answer"), None, "one recorded source is lost: no part of the kept answer is served");
        assert_eq!(kept_result(&then, recorded(3), "the answer"), None, "a recorded row whose sources were not proved");
        assert_eq!(kept_result(&ScopeValue::nothing(id("reader"), Moment(30)), recorded(0), "the answer"), None, "a scope of no sight");
    }

    /// SC26: a row whose sources could not be proved is a case of its own, refused before any band
    /// is compared. It is not the sealed band: the Owner opens a sealed row, and nobody is shown a
    /// row of unproved sources.
    #[test]
    fn a_row_of_unproved_sources_reaches_nobody_and_the_owner_is_no_exception() {
        let world = id("w1");
        let at = |name: &'static str, level: u8| Shown { row: id(name), place: Place::whole_world(world), written: Moment(5), level };
        let unproved = Asked { row: at("unproved", level::PUBLIC), sources: Sources::Unproved, body: "unproved" };
        let sealed = Asked { row: at("sealed", level::SEALED), sources: Sources::unaddressed(vec![]), body: "sealed" };
        let plain = Asked { row: at("plain", level::PRIVATE), sources: Sources::unaddressed(vec![at("its source", level::PRIVATE)]), body: "plain" };
        let vault = || vec![unproved.clone(), sealed.clone(), plain.clone()];
        let bodies = |v: &ScopeValue| readable(v, vault()).into_iter().map(Readable::into_body).collect::<Vec<_>>();
        let owner = reader_scope(id("owner"), Moment(9), Proved::Owner { worlds: &[world] });
        assert!(owner.admits(&unproved.row.place, unproved.row.written, unproved.row.level), "the Owner's scope holds the row's place and band");
        assert_eq!(bodies(&owner), ["sealed", "plain"], "and the row is still absent: its sources are not proved");
        let member = reader_scope(id("member"), Moment(9), Proved::Sights(&[Sight { place: Place::whole_world(world), window: Window::ALWAYS, floor: level::RESTRICTED }]));
        assert_eq!(bodies(&member), ["plain"]);
    }
}

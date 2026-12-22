//! The rows a cut is made of: each requested row the act's view gives, read by the form of its table, and the
//! families the cut splits by, made from the lineage Memory shows.

use super::refuse;
use crate::forms::Content;
use crate::kinds;
use crate::pure::{self, Collected, CutRow};
use crate::set_layout::{self, Occurrence};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::conversation::{self, MessageBody, TABLE_MESSAGE, TABLE_TURN, TurnBody};
use core_pack_api::rows::memory::{
    ClaimBody, EdgeBody, EntityBody, MemoryCalls, RecordBody, Source, TABLE_CLAIM, TABLE_EDGE,
    TABLE_ENTITY, TABLE_RECORD, Writer,
};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Row, RowKey, View};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// What a cut is made of: the occurrences that entered, each with its row for the cut, and how many were left out by
/// which word.
#[derive(Default)]
pub(super) struct Gathered {
    pub entered: Vec<Occurrence>,
    pub rows: Vec<CutRow>,
    pub left_out: BTreeMap<Name, u64>,
}

/// Reads the requested rows in their order. A row enters when the act's view gives it, it holds words, and nothing it
/// was written from is sealed or withheld; every other one is counted by its word, and nothing of it is copied.
pub(super) fn gather(
    memory: &dyn MemoryCalls,
    view: &dyn View,
    me: Id,
    requested: &[RowKey],
    content: Content,
) -> Result<Gathered, Refusal> {
    let read = |key: &RowKey| seen(memory, view, me, key);
    let mut families = Families::over(&read);
    let mut out = Gathered::default();
    let mut lines = Vec::new();
    let mut collected = Collected::default();
    for (at, key) in requested.iter().enumerate() {
        let taken = words_given(memory, view, me, key)
            .and_then(|(row, words)| Ok((families.enter(key)?, row, words)));
        let (kin, row, words) = match taken {
            Ok(taken) => taken,
            Err(word) => {
                *out.left_out.entry(word).or_default() += 1;
                continue;
            }
        };
        let line = set_layout::content_of(content, words.text, &words.fields);
        set_layout::collect(&mut collected, content, &line)
            .or_else(|(word, why)| refuse(word, why))?;
        lines.push((kin, line));
        out.entered.push(Occurrence {
            at: at as u32,
            source: key.clone(),
            version: row.version(),
        });
    }
    let named = families.named();
    for (kin, line) in lines {
        let family = &named[&families.family(kin)];
        out.rows.push(CutRow {
            group: postcard::to_allocvec(&family.root).expect("a key encodes"),
            line,
            others: family.others.clone(),
        });
    }
    Ok(out)
}

/// The words of a requested row, or the word it is left out by. A row the view does not give is not cut. One that
/// holds no words (a conversation, a session), one whose form this build does not read, and a part of another set are
/// not cut either: no body is ever copied raw.
fn words_given(
    memory: &dyn MemoryCalls,
    view: &dyn View,
    me: Id,
    key: &RowKey,
) -> Result<(Row, Words), Name> {
    let row = memory.read_row(view, key).ok_or(pure::LEFT_NOT_SHOWN)?;
    let words = (row.kind != kinds::SET)
        .then(|| held(me, key, &row))
        .flatten()
        .and_then(|held| held.words)
        .ok_or(pure::LEFT_KIND_NOT_TAKEN)?;
    Ok((row, words))
}

struct Words {
    text: String,
    fields: BTreeMap<String, String>,
}

/// A row of Memory's, read by the form of its table.
struct Held {
    level: u8,
    /// The pack can tell that the words are the caller's own: the writer Memory keeps for the row is the writer of
    /// this act, and its label, where the row has one, says the words are their statement or their own agent's
    /// derivation. Observed, peer-stated, imported, tool and inferred words are another's or the outside's.
    own: bool,
    words: Option<Words>,
}

/// An entity gives its label and its fields, never its document: Memory does not tell a body what an EDIT of a
/// document was written from, so a sealed source behind one could not be kept out.
fn held(me: Id, key: &RowKey, row: &Row) -> Option<Held> {
    let stated = |by: Writer, source: Source| {
        by.id == me && matches!(source, Source::UserStated | Source::Generated)
    };
    let stamped = row.stamp.who == me;
    let of = |level: u8, own: bool, text: String, fields: BTreeMap<String, String>| Held {
        level,
        own,
        words: Some(Words { text, fields }),
    };
    let facts = |pairs: &[(&str, String)]| -> BTreeMap<String, String> {
        let owned = |(name, value): &(&str, String)| (name.to_string(), value.clone());
        pairs.iter().map(owned).collect()
    };
    match &key.table {
        t if *t == TABLE_RECORD => {
            let b = row.read::<RecordBody>()?;
            Some(of(b.level, stated(b.writer, b.source), b.text, b.fields))
        }
        t if *t == TABLE_ENTITY => {
            let b = row.read::<EntityBody>()?;
            Some(of(b.level, stamped, b.label, b.fields))
        }
        t if *t == TABLE_CLAIM => {
            let b = row.read::<ClaimBody>()?;
            let about = facts(&[
                ("predicate", b.predicate.to_string()),
                ("subject", b.subject.0.to_hex()),
            ]);
            Some(of(b.level, stated(b.writer, b.source), b.value, about))
        }
        t if *t == TABLE_EDGE => {
            let b = row.read::<EdgeBody>()?;
            let ends = facts(&[
                ("from", b.from.0.to_hex()),
                ("to", b.to.0.to_hex()),
                ("weight", b.weight.to_string()),
            ]);
            let own = b.writer.id == me;
            Some(of(b.level, own, b.relation.to_string(), ends))
        }
        t if *t == TABLE_TURN => {
            let b = row.read_in_form::<TurnBody>().ok()?;
            Some(of(b.level, b.author == me, b.text, BTreeMap::new()))
        }
        t if *t == TABLE_MESSAGE => {
            let b = row.read_in_form::<MessageBody>().ok()?;
            Some(of(b.level, stamped, b.text, BTreeMap::new()))
        }
        // A conversation or a session: a level and no words, so it brings nobody's.
        t => conversation::stamped_level(t, &row.body).map(|level| Held {
            level,
            own: true,
            words: None,
        }),
    }
}

/// What a row of a lineage is to a cut.
struct Seen {
    /// The rows it was written from, as this act's view gives them.
    sources: Vec<RowKey>,
    /// It names a source the view does not give: that source may be sealed, so the row cannot be placed.
    hidden: bool,
    sealed: bool,
    own: bool,
}

/// A source that is no row of Memory's (a pack's plain table) says nothing of whose words it holds: not the caller's.
fn seen(memory: &dyn MemoryCalls, view: &dyn View, me: Id, key: &RowKey) -> Seen {
    let row = memory.read_row(view, key);
    let held = row.as_ref().and_then(|row| held(me, key, row));
    let (sources, hidden) = memory
        .sources_of(view, key)
        .map_or((Vec::new(), false), |of| (of.shown, of.not_shown > 0));
    Seen {
        sources,
        hidden,
        sealed: held.as_ref().is_some_and(|h| h.level == level::SEALED),
        own: held.is_some_and(|h| h.own),
    }
}

/// How a cut met a row of a lineage: not at all, below the caller's own rows alone, or below (or as) another's.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Met {
    Not,
    Own,
    Foreign,
}

/// One row of a lineage, read once, with what holds of it and of every row it came from.
struct Kin {
    key: RowKey,
    sources: Vec<usize>,
    own: bool,
    sealed: bool,
    unplaced: bool,
    /// The most steps from it to a root.
    steps: usize,
    folded: bool,
    met: Met,
    /// A row of the same family (itself: it stands for the family).
    family: usize,
}

/// A family of a cut: the roots that the rows of the cut connect, named by the smallest of them.
struct Family {
    root: RowKey,
    others: Option<Rc<BTreeSet<String>>>,
}

/// The lineages of the rows of one cut. Each row is read once, however many rows came from it.
struct Families<'a> {
    read: &'a dyn Fn(&RowKey) -> Seen,
    at: BTreeMap<RowKey, usize>,
    kin: Vec<Kin>,
}

impl<'a> Families<'a> {
    fn over(read: &'a dyn Fn(&RowKey) -> Seen) -> Self {
        Families {
            read,
            at: BTreeMap::new(),
            kin: Vec::new(),
        }
    }

    /// A requested row with its lineage joins the cut's families, or is left out by its word: a row cannot be placed
    /// when a source of its lineage is withheld, is its own source, or lies [`pure::FAMILY_DEPTH_MAX`] steps up; and a
    /// sealed row, or one with a sealed row anywhere in its lineage, never trains.
    fn enter(&mut self, key: &RowKey) -> Result<usize, Name> {
        let at = self.place(key);
        if self.kin[at].unplaced {
            return Err(pure::LEFT_UNPLACED);
        }
        if self.kin[at].sealed {
            return Err(pure::LEFT_SEALED);
        }
        self.join(at);
        Ok(at)
    }

    /// The row at `key` with every row above it read, depth first and with no recursion.
    fn place(&mut self, key: &RowKey) -> usize {
        if let Some(known) = self.at.get(key) {
            return *known;
        }
        let mut open = vec![self.read_in(key)];
        let first = open[0].0;
        while let Some((at, named)) = open.last_mut() {
            let at = *at;
            let Some(source) = named.next() else {
                self.fold(at);
                open.pop();
                continue;
            };
            let known = self.at.get(&source).copied();
            let source = known.unwrap_or_else(|| {
                let new = self.read_in(&source);
                let read = new.0;
                open.push(new);
                read
            });
            self.kin[at].sources.push(source);
        }
        first
    }

    fn read_in(&mut self, key: &RowKey) -> (usize, std::vec::IntoIter<RowKey>) {
        let seen = (self.read)(key);
        let at = self.kin.len();
        self.at.insert(key.clone(), at);
        self.kin.push(Kin {
            key: key.clone(),
            sources: Vec::new(),
            own: seen.own,
            sealed: seen.sealed,
            unplaced: seen.hidden,
            steps: 0,
            folded: false,
            met: Met::Not,
            family: at,
        });
        (at, seen.sources.into_iter())
    }

    /// What holds of the rows above holds of this one. A source not folded yet is one that came from this very row: a
    /// ring, which nothing places.
    fn fold(&mut self, at: usize) {
        let above = self.kin[at].sources.iter().map(|source| &self.kin[*source]);
        let (mut sealed, mut unplaced, mut steps) = (false, false, 0);
        for source in above {
            sealed |= source.sealed;
            unplaced |= source.unplaced || !source.folded;
            steps = steps.max(source.steps + 1);
        }
        let kin = &mut self.kin[at];
        kin.sealed |= sealed;
        kin.unplaced |= unplaced || steps >= pure::FAMILY_DEPTH_MAX;
        kin.steps = steps;
        kin.folded = true;
    }

    /// Makes one family of the row and every row above it, and marks the rows that another's words lie on the way to:
    /// each row is passed at most twice.
    fn join(&mut self, row: usize) {
        let mut open = vec![(row, Met::Own)];
        while let Some((at, below)) = open.pop() {
            let own = if self.kin[at].own {
                Met::Own
            } else {
                Met::Foreign
            };
            let met = below.max(own);
            if self.kin[at].met >= met {
                continue;
            }
            self.kin[at].met = met;
            for n in 0..self.kin[at].sources.len() {
                let source = self.kin[at].sources[n];
                let (one, other) = (self.family(at), self.family(source));
                self.kin[one].family = other;
                open.push((source, met));
            }
        }
    }

    /// The row that stands for a row's family.
    fn family(&mut self, mut at: usize) -> usize {
        while self.kin[at].family != at {
            let up = self.kin[at].family;
            self.kin[at].family = self.kin[up].family;
            at = up;
        }
        at
    }

    /// Every family of the cut by the row that stands for it: its smallest root, and the source of each root that
    /// another's words came by.
    fn named(&mut self) -> BTreeMap<usize, Family> {
        let mut named = BTreeMap::<usize, (RowKey, BTreeSet<String>)>::new();
        for at in 0..self.kin.len() {
            if self.kin[at].met == Met::Not || !self.kin[at].sources.is_empty() {
                continue;
            }
            let family = self.family(at);
            let root = &self.kin[at];
            let (smallest, others) = named
                .entry(family)
                .or_insert_with(|| (root.key.clone(), BTreeSet::new()));
            if root.key < *smallest {
                *smallest = root.key.clone();
            }
            if root.met == Met::Foreign {
                others.insert(pure::source_id(&root.key));
            }
        }
        let family = |(root, others): (RowKey, BTreeSet<String>)| Family {
            root,
            others: (!others.is_empty()).then(|| Rc::new(others)),
        };
        named.into_iter().map(|(at, of)| (at, family(of))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn key(n: usize) -> RowKey {
        RowKey::new(TABLE_RECORD, vec![n as u8])
    }

    /// A row of a made-up vault: the earlier rows it came from, sealed, the caller's own, a source withheld.
    #[derive(Clone, Debug)]
    struct Told {
        sources: BTreeSet<usize>,
        sealed: bool,
        own: bool,
        hidden: bool,
    }

    fn vault_strategy() -> impl Strategy<Value = Vec<Told>> {
        let rare = || prop::sample::select(vec![false, false, false, false, false, false, true]);
        let row = (
            prop::collection::vec(any::<prop::sample::Index>(), 0..3),
            rare(),
            any::<bool>(),
            rare(),
        );
        prop::collection::vec(row, 1..14).prop_map(|rows| {
            let told = |(at, (picks, sealed, own, hidden)): (
                usize,
                (Vec<prop::sample::Index>, bool, bool, bool),
            )| Told {
                sources: picks
                    .iter()
                    .filter(|_| at > 0)
                    .map(|pick| pick.index(at))
                    .collect(),
                sealed,
                own,
                hidden,
            };
            rows.into_iter().enumerate().map(told).collect()
        })
    }

    /// Every row a row came from, and the row itself.
    fn lineage(vault: &[Told], of: usize) -> BTreeSet<usize> {
        let mut all = BTreeSet::from([of]);
        for source in &vault[of].sources {
            all.extend(lineage(vault, *source));
        }
        all
    }

    proptest! {
        /// Against the plain reading of the rule: a row enters unless something in its WHOLE lineage is sealed or
        /// withheld; two rows that enter are of one family exactly when a chain of rows that entered connects them by a
        /// shared source; the family is named by its smallest root; and the foreign sources are the roots of every
        /// lineage row that is not the caller's own.
        #[test]
        fn families_are_the_connected_lineages_and_nothing_sealed_enters(
            vault in vault_strategy(),
            picks in prop::collection::vec(any::<bool>(), 14),
        ) {
            let read = |k: &RowKey| {
                let told = &vault[usize::from(k.key[0])];
                Seen {
                    sources: told.sources.iter().map(|n| key(*n)).collect(),
                    hidden: told.hidden,
                    sealed: told.sealed,
                    own: told.own,
                }
            };
            let mut families = Families::over(&read);
            let mut entered = Vec::new();
            for row in (0..vault.len()).rev().filter(|row| picks[*row]) {
                let all = lineage(&vault, row);
                match families.enter(&key(row)) {
                    Ok(at) => {
                        let open = |n: &usize| !vault[*n].sealed && !vault[*n].hidden;
                        prop_assert!(all.iter().all(open), "row {} enters", row);
                        entered.push((row, at));
                    }
                    Err(word) if word == pure::LEFT_UNPLACED => {
                        prop_assert!(all.iter().any(|n| vault[*n].hidden));
                    }
                    Err(word) => {
                        prop_assert_eq!(word, pure::LEFT_SEALED);
                        prop_assert!(all.iter().any(|n| vault[*n].sealed));
                    }
                }
            }
            // The families told plainly: lineages that share a row are poured together until none do.
            let mut poured: Vec<BTreeSet<usize>> = Vec::new();
            for (row, _) in &entered {
                let mut one = lineage(&vault, *row);
                let (touching, apart): (Vec<_>, Vec<_>) =
                    poured.into_iter().partition(|other| !one.is_disjoint(other));
                poured = apart;
                one.extend(touching.into_iter().flatten());
                poured.push(one);
            }
            let roots = |of: &BTreeSet<usize>| -> BTreeSet<usize> {
                let root = |n: &usize| vault[*n].sources.is_empty();
                of.iter().copied().filter(root).collect()
            };
            let named = families.named();
            for (row, at) in &entered {
                let family = &named[&families.family(*at)];
                let all = poured.iter().find(|one| one.contains(row)).expect("poured");
                let smallest = *roots(all).first().expect("a lineage has a root");
                prop_assert_eq!(&family.root, &key(smallest));
                let not_own = all.iter().filter(|n| !vault[**n].own);
                let foreign: BTreeSet<String> = not_own
                    .flat_map(|n| roots(&lineage(&vault, *n)))
                    .map(|n| pure::source_id(&key(n)))
                    .collect();
                prop_assert_eq!(family.others.as_deref().cloned().unwrap_or_default(), foreign);
            }
        }
    }

    /// A ring and a lineage past the ceiling cannot be placed, whichever of its rows is asked for first.
    #[test]
    fn a_ring_and_a_lineage_past_the_ceiling_are_unplaced() {
        let seen = |sources: Vec<RowKey>| Seen {
            sources,
            hidden: false,
            sealed: false,
            own: true,
        };
        let ring = |k: &RowKey| seen(vec![key(usize::from(k.key[0] ^ 1))]);
        for first in [0, 1] {
            let mut families = Families::over(&ring);
            assert_eq!(families.enter(&key(first)), Err(pure::LEFT_UNPLACED));
        }
        let chain = |k: &RowKey| {
            let above = usize::from(k.key[0]).checked_sub(1);
            seen(above.into_iter().map(key).collect())
        };
        let mut families = Families::over(&chain);
        let deepest = pure::FAMILY_DEPTH_MAX;
        assert_eq!(families.enter(&key(deepest)), Err(pure::LEFT_UNPLACED));
        assert!(families.enter(&key(deepest - 1)).is_ok(), "one step less");
    }
}

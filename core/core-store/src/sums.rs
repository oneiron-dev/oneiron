//! Projections of Memory's word rows. Like `filed`, these belong to the moment,
//! not its image or journal. No shared key, expectation or write by Memory.

use crate::kinds::{KindDecl, ReaderRule};
use crate::shared::{SharedMap, TableMap};
use crate::{Row, RowKey};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::memory::{TABLE_CLAIM, TABLE_EDGE, TABLE_ENTITY, TABLE_HOLDERS, TABLE_RECORD};
use core_rows::scope::{Moment, Place};
use core_rows::words::{
    ByChannel, Corpus, Counts, Facet, Impact, Newest, Run, TABLE_DOCUMENT, TABLE_LINEAGE,
    TABLE_POSTING, WordIndex,
};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

/// The table of kinds of the moment (`State::kinds`).
type Kinds = BTreeMap<Name, KindDecl>;

#[derive(Clone, Default)]
pub(crate) struct Sums {
    groups: SharedMap<Facet, Group>,
    // Reverse links let a change of the indexed row or a side row move just
    // its own entries, including when the side row arrives after its words.
    links: SharedMap<RowKey, Links>,
    // The linked rows by the kind their guard read, so that a change of a
    // kind's reader rule moves the entries of that kind's rows and no others.
    by_kind: SharedMap<Name, SharedMap<RowKey, ()>>,
    kinds: SharedMap<(Name, Place, Name), u64>,
    unusable: usize,
}

#[derive(Clone)]
struct Links {
    guard: Guard,
    entries: BTreeSet<RowKey>,
}

#[derive(Clone, Default)]
struct Group {
    corpus: Corpus,
    terms: SharedMap<Id, Term>,
}

#[derive(Clone, Default)]
struct Term {
    df: u64,
    runs: SharedMap<Impact, SharedMap<Newest, ()>>,
}

impl WordIndex for Sums {
    fn facets(&self) -> Box<dyn Iterator<Item = (&Facet, &dyn Counts)> + '_> {
        Box::new(self.groups.iter().map(|(f, g)| (f, g as &dyn Counts)))
    }

    fn kinds_at(&self, table: &Name, place: Place) -> Vec<&Name> {
        self.kinds
            .iter()
            .filter(|((t, p, _), _)| t == table && *p == place)
            .map(|((_, _, kind), _)| kind)
            .collect()
    }
}

impl Counts for Group {
    fn corpus(&self) -> &Corpus {
        &self.corpus
    }

    fn frequency(&self, term: &Id) -> u64 {
        self.terms.get(term).map_or(0, |t| t.df)
    }

    fn runs(&self, term: &Id) -> Vec<Run<'_>> {
        let Some(term) = self.terms.get(term) else {
            return Vec::new();
        };
        term.runs
            .iter()
            .map(|(impact, rows)| Run {
                impact: *impact,
                rows: Box::new(rows.iter().map(|(at, _)| at)),
            })
            .collect()
    }
}

// The positional prefix shared by WordDocument and Posting (IndexedRow).
// Read with Row::read, just as Memory reads these bodies. Keys still carry
// the term id; no text is copied into the in-memory order.
type Header = (RowKey, Place, Moment, u8, Vec<Mark>);

// The two cases of Memory's SourceMark on the wire. Only the place and level
// of a Seen mark enter a facet; the moment still lives in each posting.
#[derive(serde::Deserialize, serde::Serialize)]
pub(crate) enum Mark {
    Seen {
        place: Place,
        written: Moment,
        level: u8,
    },
    Unknown,
}

struct Entry {
    of: Header,
    length: ByChannel,
    posting: Option<(Id, ByChannel)>,
}

impl Entry {
    fn read(key: &RowKey, row: &Row) -> Option<Self> {
        if row.kind != key.table {
            return None;
        }
        if key.table == TABLE_DOCUMENT {
            let (of, length) = row.read::<(Header, ByChannel)>()?;
            return Some(Self {
                of,
                length,
                posting: None,
            });
        }
        let (of, frequency, length) = row.read::<(Header, ByChannel, ByChannel)>()?;
        let term = Id::from_stored(key.key.get(..33)?)?;
        let (table, rest) = key.key[33..].split_at_checked(of.0.table.as_str().len())?;
        if table != of.0.table.as_str().as_bytes() || rest.strip_prefix(&[0])? != of.0.key {
            return None;
        }
        Some(Self {
            of,
            length,
            posting: Some((term, frequency)),
        })
    }

    fn facet(&self, guard: &Guard, row: &Row) -> Option<Facet> {
        let (key, place, _, level, sources) = &self.of;
        let marks = sources.iter().map(|mark| match mark {
            Mark::Seen { place, level, .. } => Some((*place, *level)),
            Mark::Unknown => None,
        });
        Some(Facet {
            ground: (key.table.clone(), *place, *level),
            sources: marks.collect::<Option<_>>()?,
            kind: guard.kind.clone(),
            held_by: guard.held_by,
            individual: guard.individual || row.readers.is_some(),
        })
    }
}

#[derive(Clone, PartialEq)]
struct Guard {
    kind: Option<Name>,
    held_by: Option<Id>,
    individual: bool,
}

impl Guard {
    fn read<'a>(
        key: &RowKey,
        kinds: Option<&Kinds>,
        get: impl Fn(&RowKey) -> Option<&'a Row>,
    ) -> Self {
        let row = get(key);
        let bytes = postcard::to_allocvec(key).expect("a row key encodes");
        let holders = get(&RowKey::new(TABLE_HOLDERS, bytes.clone()));
        let lineage = get(&RowKey::new(TABLE_LINEAGE, bytes));
        // A row whose kind declares `Holders` is held with no list too (Memory's
        // `is_held`): filed by its writer, as a listed row is, never open.
        let held = holders.or(row.filter(|r| rule_of(kinds, &r.kind) == Some(ReaderRule::Holders)));
        Self {
            kind: row.map(|r| r.kind.clone()),
            held_by: held.map(|h| row.unwrap_or(h).stamp.who),
            // Only Memory can judge a standing lineage (including kept sources).
            individual: lineage.is_some() || row.is_some_and(|r| r.readers.is_some()),
        }
    }
}

/// The reader rule the table of kinds declares for `kind`, as `View::kind_of` reads it.
fn rule_of(kinds: Option<&Kinds>, kind: &Name) -> Option<ReaderRule> {
    kinds?.get(kind).map(|decl| decl.readers)
}

fn change(n: &mut u64, amount: u64, add: bool) {
    if add { *n += amount } else { *n -= amount }
}

impl Group {
    fn apply(&mut self, entry: &Entry, add: bool) {
        let Some((id, frequency)) = entry.posting else {
            change(&mut self.corpus.documents, 1, add);
            for (i, n) in entry.length.iter().enumerate() {
                change(&mut self.corpus.with[i], u64::from(*n != 0), add);
                change(&mut self.corpus.length[i], u64::from(*n), add);
            }
            return;
        };
        let term = self.terms.get_or_insert_with(id, Term::default);
        change(&mut term.df, 1, add);
        let impact = Impact {
            frequency,
            length: entry.length,
        };
        let at = (Reverse(entry.of.2), entry.of.0.clone());
        let run = term.runs.get_or_insert_with(impact, SharedMap::default);
        if add {
            run.insert(at, ());
        } else {
            run.remove(&at);
            if run.len() == 0 {
                term.runs.remove(&impact);
            }
            if term.df == 0 {
                self.terms.remove(&id);
            }
        }
    }
}

impl Sums {
    pub fn index(&self) -> Option<&dyn WordIndex> {
        (self.unusable == 0).then_some(self)
    }

    pub fn refile(
        &mut self,
        rows: &TableMap<Row>,
        kinds: Option<&Kinds>,
        key: &RowKey,
        new: Option<&Row>,
    ) {
        if key.table == TABLE_DOCUMENT || key.table == TABLE_POSTING {
            if let Some(old) = rows.get(key) {
                self.file(rows, kinds, key, old, false);
            }
            if let Some(row) = new {
                self.file(rows, kinds, key, row, true);
            }
            return;
        }
        if [TABLE_ENTITY, TABLE_RECORD, TABLE_EDGE, TABLE_CLAIM].contains(&key.table) {
            self.kinds_changed(key, rows.get(key), new);
        }
        let side: RowKey;
        let target = if key.table == TABLE_HOLDERS || key.table == TABLE_LINEAGE {
            let Ok(named) = postcard::from_bytes(&key.key) else {
                return;
            };
            side = named;
            &side
        } else {
            key
        };
        let Some(links) = self.links.get(target) else {
            return;
        };
        let now = Guard::read(
            target,
            kinds,
            |at| if at == key { new } else { rows.get(at) },
        );
        if now != links.guard {
            self.move_entries(rows, target, now);
        }
    }

    /// The table of kinds goes from `was` to `now`: the entries of every linked row
    /// whose kind's reader rule changed move in this same moment, and no word row
    /// or side row is written again for it.
    pub fn refile_kinds(&mut self, rows: &TableMap<Row>, was: Option<&Kinds>, now: &Kinds) {
        let named: BTreeSet<&Name> = was
            .into_iter()
            .flat_map(BTreeMap::keys)
            .chain(now.keys())
            .collect();
        let targets: Vec<RowKey> = named
            .into_iter()
            .filter(|&kind| rule_of(was, kind) != rule_of(Some(now), kind))
            .filter_map(|kind| self.by_kind.get(kind))
            .flat_map(|linked| linked.iter().map(|(target, _)| target.clone()))
            .collect();
        for target in targets {
            let guard = Guard::read(&target, Some(now), |at| rows.get(at));
            let linked = self.links.get(&target).expect("a listed row is linked");
            if linked.guard != guard {
                self.move_entries(rows, &target, guard);
            }
        }
    }

    fn kinds_changed(&mut self, key: &RowKey, old: Option<&Row>, new: Option<&Row>) {
        let slot = |r: &Row| (key.table.clone(), r.place, r.kind.clone());
        if let Some(old) = old {
            let at = slot(old);
            let count = self.kinds.get_mut(&at).expect("filed kind");
            *count -= 1;
            if *count == 0 {
                self.kinds.remove(&at);
            }
        }
        if let Some(new) = new {
            *self.kinds.get_or_insert_with(slot(new), || 0) += 1;
        }
    }

    fn file(
        &mut self,
        rows: &TableMap<Row>,
        kinds: Option<&Kinds>,
        key: &RowKey,
        row: &Row,
        add: bool,
    ) {
        let Some(entry) = Entry::read(key, row) else {
            if add {
                self.unusable += 1
            } else {
                self.unusable -= 1
            }
            return;
        };
        let target = &entry.of.0;
        let links = self.links_of(rows, kinds, target);
        let Some(facet) = entry.facet(&links.guard, row) else {
            if links.entries.is_empty() {
                self.unlink(target);
            }
            return;
        };
        if add {
            links.entries.insert(key.clone());
        } else {
            links.entries.remove(key);
            if links.entries.is_empty() {
                self.unlink(target);
            }
        }
        self.update(facet, &entry, add);
    }

    /// The links of `target`, made with the guard its rows read now when it has none.
    fn links_of(
        &mut self,
        rows: &TableMap<Row>,
        kinds: Option<&Kinds>,
        target: &RowKey,
    ) -> &mut Links {
        if !self.links.contains_key(target) {
            let guard = Guard::read(target, kinds, |at| rows.get(at));
            let entries = BTreeSet::new();
            self.link(target, Links { guard, entries });
        }
        self.links.get_mut(target).expect("a linked row")
    }

    /// Links `target`, listed under the kind its guard read.
    fn link(&mut self, target: &RowKey, links: Links) {
        if let Some(kind) = &links.guard.kind {
            let listed = self
                .by_kind
                .get_or_insert_with(kind.clone(), SharedMap::default);
            listed.insert(target.clone(), ());
        }
        self.links.insert(target.clone(), links);
    }

    /// Takes the links of `target` away, and its place under its kind.
    fn unlink(&mut self, target: &RowKey) -> Option<Links> {
        let links = self.links.remove(target)?;
        if let Some(kind) = &links.guard.kind {
            let listed = self.by_kind.get_mut(kind).expect("a linked row is listed");
            listed.remove(target);
            if listed.len() == 0 {
                self.by_kind.remove(kind);
            }
        }
        Some(links)
    }

    fn move_entries(&mut self, rows: &TableMap<Row>, target: &RowKey, now: Guard) {
        let mut links = self.unlink(target).expect("filed row");
        for key in &links.entries {
            let row = rows.get(key).expect("linked word entry");
            let entry = Entry::read(key, row).expect("filed entry");
            let facet = |guard| entry.facet(guard, row).expect("proved marks");
            self.update(facet(&links.guard), &entry, false);
            self.update(facet(&now), &entry, true);
        }
        links.guard = now;
        self.link(target, links);
    }

    fn update(&mut self, facet: Facet, entry: &Entry, add: bool) {
        let group = self
            .groups
            .get_or_insert_with(facet.clone(), Group::default);
        group.apply(entry, add);
        if group.corpus.documents == 0 && group.terms.len() == 0 {
            self.groups.remove(&facet);
        }
    }
}

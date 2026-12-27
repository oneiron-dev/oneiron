//! A search by words over the packed index a snapshot keeps ([`WordIndex`]): the documents in columns, the postings of
//! each term as numbers. It adds up each document's score term by term, in the order of the terms, and gives the hits
//! best first until its consumer has enough.
//!
//! It narrows before any count. A facet (every document of one table, place, level, sources, kind and holder) that its
//! reader sees whole is counted by its sums; of any other, each document is asked of the view by a row that stands for
//! it, once, before it is counted, and one the view does not give adds nothing to any number. A hit of a facet seen
//! whole is asked of the view as it is served. The view reads the row a document stands for whole to say: the rows of
//! the documents asked next are asked for ahead together, turn by turn, as every reader of a question's bodies asks for
//! them ([`crate::read::read_back`]).
//!
//! Between the documents it counts and the parts of a term's postings it asks the view for the time
//! ([`View::past_deadline`]). Past the act's deadline it adds up no more, and gives the best of what it scored by then.

use super::words::{add_document, channel_terms, contribution, idf, means, term_id};
use super::{Hit, Narrowing, Query, admitted_now, entry_of};
use crate::read::{HitRead, HowFar, in_order, read_back};
use core_base::fingerprint::Id;
use core_rows::scope::{Moment, Place, ScopeValue, Window};
use core_rows::store::{ReaderRule, RowKey, View};
use core_rows::words::{Corpus, Facet, Impact, LARGE, Lot, NO_FACET, PAGE, Page, WordIndex, unpacked};
use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

pub fn whole_sight(scope: &ScopeValue, facet: &Facet) -> bool {
    let sees = |(place, level): &(Place, u8)| {
        scope
            .sights
            .iter()
            .any(|s| s.window == Window::ALWAYS && *level <= s.floor && place.is_inside(&s.place))
    };
    sees(&(facet.ground.1, facet.ground.2)) && facet.sources.iter().all(sees)
}

/// The search of a whole snapshot for one reader's scope value; `None`: the snapshot keeps no counts, or the query asks
/// for a vector too.
pub(super) fn scoped(view: &dyn View, scope: &ScopeValue, query: &Query) -> Option<Vec<Hit>> {
    let mut hits = Vec::new();
    let index = view.word_index()?;
    // A scoped call without the Gate has no declaration history to prove a
    // current Holders kind was always held.
    let whole = |f: &Facet| whole_sight(scope, f) && index.kinds_at(&f.ground.0, f.ground.1).into_iter().all(|kind| view.kind_of(kind) != Some(ReaderRule::Holders));
    walk_words(view, view, query, Some(scope), &sights_reach(scope), &whole, &mut |hit| {
        hits.push(hit);
        hits.len() < query.limit
    })?;
    Some(hits)
}

/// Whether some sight of `scope` covers a place: necessary for a row there to be shown, not sufficient.
pub fn sights_reach(scope: &ScopeValue) -> impl Fn(&Place) -> bool + '_ {
    |place| scope.sights.iter().any(|s| place.is_inside(&s.place))
}

/// The search over the counts of `base`, a whole snapshot, for a reader the Gate narrows `view` to: `possible` says
/// where the reader may see anything, `whole` which facets it sees whole. Only `view` gives a row to the answer. With a
/// `scope` a document is judged by that value also, as [`super::search`] judges it.
pub fn walk_words(
    base: &dyn View,
    view: &dyn View,
    query: &Query,
    scope: Option<&ScopeValue>,
    possible: &dyn Fn(&Place) -> bool,
    whole: &dyn Fn(&Facet) -> bool,
    each: &mut dyn FnMut(Hit) -> bool,
) -> Option<()> {
    let index = base.word_index()?;
    let words = channel_terms(query.words.as_deref().filter(|_| query.vector.is_none())?).0;
    let terms: Vec<Id> = words.keys().map(|word| term_id(word)).collect();
    let narrowing = scope.map_or(Narrowing::View, Narrowing::Scope);
    let search = Search { index, base, view, narrowing, pages: index.pages(), judged: RefCell::default() };
    search.walk(query, &terms, possible, whole, each);
    Some(())
}

/// How the documents of one facet are counted.
#[derive(Clone, Copy, PartialEq)]
enum Count {
    /// Not at all: of a table the query does not name, outside the places it names, or in a place its reader sees
    /// nothing of.
    Not,
    /// By the facet's sums: its reader sees it whole.
    Whole,
    /// One by one, each as the view gives it.
    Each,
}

/// How many postings are counted or scored between two looks at the clock: a few microseconds of work, or some two
/// hundred where the view is asked for the row of each.
const POSTINGS_A_LOOK: usize = 128;

const UNASKED: u8 = 0;
const GIVEN: u8 = 1;
const WITHHELD: u8 = 2;

struct Search<'a> {
    index: &'a dyn WordIndex,
    base: &'a dyn View,
    view: &'a dyn View,
    narrowing: Narrowing<'a>,
    pages: Vec<&'a Page>,
    /// What the view said of each document asked of it.
    judged: RefCell<Vec<u8>>,
}

impl Search<'_> {
    fn usable(&self, facet: &Facet) -> bool {
        !facet.individual
            && facet.held_by.is_none()
            && !core_rows::conversation::KEPT_TABLES.contains(&facet.ground.0)
            && !facet.kind.as_ref().is_some_and(|k| self.base.kind_of(k) == Some(ReaderRule::Holders))
    }

    /// Whether the view gives `document` to its reader: asked once, of one row that stands for it. Every index row of a
    /// document carries the same place, moment, level, sources and readers, so it speaks for all of them.
    fn gives(&self, document: u32) -> bool {
        let mut judged = self.judged.borrow_mut();
        if judged.is_empty() {
            judged.resize(self.pages.len() * PAGE, UNASKED);
        }
        let said = &mut judged[document as usize];
        if *said == UNASKED {
            let row = self.index.witness(document).and_then(|(key, _)| Some((self.view.get(&key)?, key)));
            let of = row.and_then(|(row, key)| entry_of(&key, &row));
            *said = if of.is_some_and(|of| admitted_now(self.view, self.narrowing, &of)) { GIVEN } else { WITHHELD };
        }
        *said == GIVEN
    }

    /// Whether the view was asked of `document` already ([`Self::gives`]).
    fn asked(&self, document: u32) -> bool {
        self.judged.borrow().get(document as usize).is_some_and(|said| *said != UNASKED)
    }

    /// The row `document` stands for: the row the view reads whole to say whether it gives the document.
    fn row_of(&self, document: u32) -> Option<RowKey> {
        let (row, _) = self.index.named(document)?;
        Some(row.clone())
    }

    /// The page of `document` and its place in the page.
    fn at(&self, document: u32) -> (&Page, usize) {
        (self.pages[document as usize / PAGE], document as usize % PAGE)
    }

    /// Asks the view of each of `documents` it was not asked of yet ([`Self::gives`]): the rows they stand for, which it
    /// reads whole to say, are asked for ahead together, turn by turn ([`read_back`]).
    fn judge(&self, documents: impl Iterator<Item = u32>) {
        let unasked: Vec<u32> = documents.filter(|document| !self.asked(*document)).collect();
        if unasked.is_empty() {
            return;
        }
        read_back(self.view, HowFar::Whole, 0, in_order(unasked), |document: &u32| self.row_of(*document), |document: u32| {
            self.gives(document);
            HitRead::Kept
        });
    }

    /// How each facet is counted, by its number, and the corpus the reader sees.
    fn plan(&self, query: &Query, possible: &dyn Fn(&Place) -> bool, whole: &dyn Fn(&Facet) -> bool) -> (Vec<Count>, Corpus) {
        let mut counts = Vec::new();
        let mut corpus = Corpus::default();
        for (number, facet, sum) in self.index.numbered() {
            let count = match () {
                () if !query.tables.is_empty() && !query.tables.contains(&facet.ground.0) => Count::Not,
                () if !facet.ground.1.is_inside_one_of(&query.inside) => Count::Not,
                () if !possible(&facet.ground.1) => Count::Not,
                () if self.usable(facet) && whole(facet) => Count::Whole,
                () => Count::Each,
            };
            if counts.len() <= number as usize {
                counts.resize(number as usize + 1, Count::Not);
            }
            counts[number as usize] = count;
            if count == Count::Whole {
                corpus.documents += sum.documents;
                for c in 0..4 {
                    corpus.with[c] += sum.with[c];
                    corpus.length[c] += sum.length[c];
                }
            }
        }
        if counts.contains(&Count::Each) {
            // Each document of them is asked of the view, the rows they stand for asked for ahead turn by turn.
            let counts_one_by_one = |document: &u32| {
                let (page, at) = self.at(*document);
                counted(&counts, page.facet[at]) == Count::Each && self.index.witness(*document).is_some_and(|(_, counts)| counts)
            };
            let documents = (0..self.pages.len() * PAGE).map(|document| document as u32);
            let one_by_one: Vec<u32> = documents.filter(counts_one_by_one).collect();
            read_back(self.view, HowFar::Whole, 0, in_order(one_by_one), |document: &u32| self.row_of(*document), |document: u32| {
                if self.view.past_deadline() {
                    return HitRead::Enough;
                }
                if self.gives(document) {
                    let (page, at) = self.at(document);
                    add_document(&mut corpus, page.length[at]);
                }
                HitRead::Kept
            });
        }
        (counts, corpus)
    }

    /// The postings of a term, one lot a segment, in parts while the act has time.
    fn parts<'b>(&'b self, lots: &'b [Lot<'_>]) -> impl Iterator<Item = (&'b [u32], &'b [u32])> {
        lots.iter()
            .flat_map(|lot| lot.documents.chunks(POSTINGS_A_LOOK).zip(lot.frequency.chunks(POSTINGS_A_LOOK)))
            .take_while(move |_| !self.view.past_deadline())
    }

    /// The postings of a part that count. Those of facets counted one by one are asked of the view first, together
    /// ([`Self::judge`]). Skip the prefetch scan entirely when no facet needs it.
    fn kept<'b>(&self, (documents, frequency): (&'b [u32], &'b [u32]), counts: &'b [Count], any_each: bool) -> impl Iterator<Item = (u32, u32, &Page, usize)> {
        if any_each {
            let one_by_one = documents.iter().copied().filter(|document| {
                let (page, at) = self.at(*document);
                counted(counts, page.facet[at]) == Count::Each
            });
            self.judge(one_by_one);
        }
        documents.iter().zip(frequency).filter_map(move |(document, frequency)| {
            let (page, at) = (self.pages[*document as usize / PAGE], *document as usize % PAGE);
            let counts = match counted(counts, page.facet[at]) {
                Count::Not => false,
                Count::Whole => true,
                Count::Each => self.gives(*document),
            };
            counts.then_some((*document, *frequency, page, at))
        })
    }

    fn walk(&self, query: &Query, terms: &[Id], possible: &dyn Fn(&Place) -> bool, whole: &dyn Fn(&Facet) -> bool, each: &mut dyn FnMut(Hit) -> bool) {
        let (counts, corpus) = self.plan(query, possible, whole);
        let mean = means(&corpus);
        let any_each = counts.contains(&Count::Each);
        let mut scores = vec![0f64; self.pages.len() * PAGE];
        let mut found = Vec::new();
        for term in terms {
            let lots = self.index.lots(term);
            // Old segments can still name deleted documents (NO_FACET). Even if all live
            // facets are visible, count only their postings, not the raw length of a lot.
            let df: usize = self.parts(&lots).map(|part| {
                if any_each {
                    self.kept(part, &counts, true).count()
                } else {
                    part.0.iter().take(part.1.len()).filter(|&&document| {
                        let (page, at) = self.at(document);
                        counted(&counts, page.facet[at]) == Count::Whole
                    }).count()
                }
            }).sum();
            let weight = idf(corpus.documents, df as u64);
            for part in self.parts(&lots) {
                for (document, frequency, page, at) in self.kept(part, &counts, any_each) {
                    let frequency = match frequency {
                        LARGE => self.index.frequency_in(document, term),
                        packed => unpacked(packed),
                    };
                    let score = contribution(Impact { frequency, length: page.length[at] }, weight, &mean);
                    // Postings of one row in more than one document score as one; each is asked of the view first.
                    let first = page.scored_as[at];
                    let into = if first != document && self.gives(first) { first } else { document };
                    if score <= 0.0 || !score.is_finite() || (into != document && !self.gives(document)) {
                        continue;
                    }
                    let sum = &mut scores[into as usize];
                    if *sum == 0.0 {
                        found.push(into);
                    }
                    *sum += score;
                }
            }
        }
        self.give(&scores, found, query.limit, each);
    }

    /// The hits best first ([`Self::rank`]), each asked of the view before it is handed: the rows of the next hits, which
    /// the view reads whole to say, are asked for ahead together, turn by turn, as many as `limit` expects (0: every
    /// one; [`read_back`]). Past the act's deadline the first of them alone ([`HowFar::WhileTheActHasTime`]).
    fn give(&self, scores: &[f64], found: Vec<u32>, limit: usize, each: &mut dyn FnMut(Hit) -> bool) {
        // Positive finite scores have the same order as their bits.
        let ranked = found.into_iter().map(|document| ((scores[document as usize] as f32).to_bits(), document));
        let ranked: BinaryHeap<(u32, u32)> = ranked.collect();
        let row_of = |(hit, _): &(Hit, u32)| Some(hit.row.clone());
        read_back(self.view, HowFar::WhileTheActHasTime, limit, |take| self.rank(ranked, take), row_of, |(hit, document): (Hit, u32)| {
            if !self.gives(document) {
                return HitRead::Dropped;
            }
            if each(hit) { HitRead::Kept } else { HitRead::Enough }
        });
    }

    /// The hits of `ranked`, each with its document, handed to `take` until it says false: by the score at the answer's
    /// precision, then the newest, then the smallest key.
    fn rank(&self, mut ranked: BinaryHeap<(u32, u32)>, take: &mut dyn FnMut((Hit, u32)) -> bool) {
        let mut tied: Vec<(Moment, Reverse<&RowKey>, u32)> = Vec::new();
        while let Some((bits, document)) = ranked.pop() {
            tied.clear();
            let mut next = Some(document);
            while let Some(document) = next {
                if let Some((row, written)) = self.index.named(document) {
                    tied.push((written, Reverse(row), document));
                }
                next = ranked.peek().is_some_and(|(more, _)| *more == bits).then(|| ranked.pop()).flatten().map(|(_, document)| document);
            }
            tied.sort_unstable_by(|a, b| b.cmp(a));
            for (_, Reverse(row), document) in &tied {
                if !take((Hit { row: (*row).clone(), score: f32::from_bits(bits) }, *document)) {
                    return;
                }
            }
        }
    }
}

fn counted(counts: &[Count], facet: u32) -> Count {
    match facet {
        NO_FACET => Count::Not,
        number => counts.get(number as usize).copied().unwrap_or(Count::Not),
    }
}

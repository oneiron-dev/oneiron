//! Packed BM25 uses whole-facet counts only for fully visible facets.
//! Otherwise each document must pass the view before it can affect a count.
//! A hit still goes through the view when served. Fetches are batched ahead
//! as in [`crate::read::read_back`]. Deadline checks between documents and
//! posting chunks bound the work done for a partial result.

use super::words::{
    Term, add_document, contribution, corpus_key, idf, means, query_terms, term_frequencies,
};
use super::{Hit, Narrowing, Query, admitted_now, entry_of};
use crate::read::{HitRead, HowFar, in_order, read_back};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::memory::WordCorpusStats;
use core_rows::scope::{Moment, Place, ScopeValue, Window};
use core_rows::store::{ReaderRule, RowKey, View};
use core_rows::words::{Corpus, Facet, Impact, LARGE, Lot, NO_FACET, PAGE, Page, WordIndex, unpacked};
use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap};

pub fn whole_sight(scope: &ScopeValue, facet: &Facet) -> bool {
    let sees = |(place, level): &(Place, u8)| {
        scope
            .sights
            .iter()
            .any(|s| s.window == Window::ALWAYS && *level <= s.floor && place.is_inside(&s.place))
    };
    sees(&(facet.ground.1, facet.ground.2)) && facet.sources.iter().all(sees)
}

// A scoped call without the Gate has no declaration history to prove a
// current Holders kind was always held.
fn scoped_whole<'a>(
    view: &'a dyn View,
    scope: &'a ScopeValue,
    index: &'a dyn WordIndex,
) -> impl Fn(&Facet) -> bool + 'a {
    move |facet| {
        whole_sight(scope, facet)
            && index
                .kinds_at(&facet.ground.0, facet.ground.1)
                .into_iter()
                .all(|kind| view.kind_of(kind) != Some(ReaderRule::Holders))
    }
}

/// The search of a whole snapshot for one reader's scope value; `None`: the snapshot keeps no counts, or the query asks
/// for a vector too.
pub(super) fn scoped(view: &dyn View, scope: &ScopeValue, query: &Query) -> Option<Vec<Hit>> {
    let mut hits = Vec::new();
    let whole = scoped_whole(view, scope, view.word_index()?);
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
    let terms = query_terms(query.words.as_deref().filter(|_| query.vector.is_none())?);
    let search = Search::new(index, base, view, scope);
    search.walk(query, terms, possible, whole, each);
    Some(())
}

pub(super) fn corpus_stats_scoped(
    view: &dyn View,
    scope: &ScopeValue,
    tables: &[Name],
    inside: &[Place],
    terms: &[String],
) -> Option<WordCorpusStats> {
    let whole = scoped_whole(view, scope, view.word_index()?);
    word_corpus_stats(view, view, tables, inside, terms, Some(scope), &sights_reach(scope), &whole)
}

/// The corpus and document frequencies over the same admitted facets as [`walk_words`].
/// `None` leaves the table scan to a caller whose snapshot has no packed index.
pub fn word_corpus_stats(
    base: &dyn View,
    view: &dyn View,
    tables: &[Name],
    inside: &[Place],
    terms: &[String],
    scope: Option<&ScopeValue>,
    possible: &dyn Fn(&Place) -> bool,
    whole: &dyn Fn(&Facet) -> bool,
) -> Option<WordCorpusStats> {
    let search = Search::new(base.word_index()?, base, view, scope);
    let keep = (scope.is_none() && inside.is_empty())
        .then(|| corpus_key(&tables.iter().collect::<BTreeSet<_>>()))
        .filter(|what| view.kept(what).is_none());
    let (counts, corpus) = search.plan(tables, inside, possible, whole);
    if let Some(what) = keep && !view.past_deadline() {
        view.keep(&what, &postcard::to_allocvec(&corpus).expect("a corpus encodes"));
    }
    let mut witness = None;
    let term_df = term_frequencies(view, terms, |term| {
        if matches!(term, Term::All(_)) && view.past_deadline() {
            return None;
        }
        term.count(view, |id, add| {
            search.postings(&counts, id, |document, row| {
                witness.get_or_insert(document);
                add(row);
            })
        })
    });
    // A narrowed view records evidence of the count as weighed, not handed to the act.
    // One admitted witness suffices even when the plan used only facet sums.
    if scope.is_none()
        && let Some(document) = witness
        && !search.asked(document)
        && !view.past_deadline()
        && let Some((key, _)) = search.index.witness(document)
    {
        view.get(&key);
    }
    Some(WordCorpusStats { documents: corpus.documents, term_df })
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

/// No posting of the row scored yet. A document is kept as its number and one, so that none is zero and the
/// allocator clears the whole at no cost of its own.
const NONE_SCORED: u32 = 0;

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

impl<'a> Search<'a> {
    fn new(
        index: &'a dyn WordIndex,
        base: &'a dyn View,
        view: &'a dyn View,
        scope: Option<&'a ScopeValue>,
    ) -> Self {
        let narrowing = scope.map_or(Narrowing::View, Narrowing::Scope);
        Self { index, base, view, narrowing, pages: index.pages(), judged: RefCell::default() }
    }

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
            // Zeroed by the allocator, which for a large vault hands pages nobody has touched yet.
            *judged = vec![UNASKED; self.pages.len() * PAGE];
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
        self.index.named(document).map(|(row, _)| row)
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
    fn plan(
        &self,
        tables: &[Name],
        inside: &[Place],
        possible: &dyn Fn(&Place) -> bool,
        whole: &dyn Fn(&Facet) -> bool,
    ) -> (Vec<Count>, Corpus) {
        let mut counts = Vec::new();
        let mut corpus = Corpus::default();
        for (number, facet, sum) in self.index.numbered() {
            let count = match () {
                () if !tables.is_empty() && !tables.contains(&facet.ground.0) => Count::Not,
                () if !facet.ground.1.is_inside_one_of(inside) => Count::Not,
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
            let documents = |take: &mut dyn FnMut(u32) -> bool| {
                for document in 0..self.pages.len() * PAGE {
                    let document = document as u32;
                    let (page, at) = self.at(document);
                    if counted(&counts, page.facet[at]) == Count::Each
                        && self.index.witness(document).is_some_and(|(_, counts)| counts)
                        && !take(document)
                    {
                        break;
                    }
                }
            };
            let row_of = |document: &u32| self.row_of(*document);
            read_back(self.view, HowFar::Whole, 0, documents, row_of, |document| {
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

    fn admitted(&self, counts: &[Count], document: u32) -> Option<(&Page, usize)> {
        let (page, at) = self.at(document);
        let admitted = match counted(counts, page.facet[at]) {
            Count::Not => false,
            Count::Whole => true,
            Count::Each => self.gives(document),
        };
        admitted.then_some((page, at))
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
            let (page, at) = self.admitted(counts, *document)?;
            Some((*document, *frequency, page, at))
        })
    }

    /// Visit only live, admitted postings. A cut part invalidates the entire frequency.
    fn postings(
        &self,
        counts: &[Count],
        term: &Id,
        mut each: impl FnMut(u32, u32),
    ) -> Option<()> {
        for lot in self.index.lots(term) {
            for part in lot.documents.chunks(POSTINGS_A_LOOK) {
                if self.view.past_deadline() {
                    return None;
                }
                for &document in part {
                    if let Some((page, at)) = self.admitted(counts, document) {
                        each(document, page.scored_as[at]);
                    }
                }
            }
        }
        Some(())
    }

    fn walk(
        &self,
        query: &Query,
        terms: impl Iterator<Item = Id>,
        possible: &dyn Fn(&Place) -> bool,
        whole: &dyn Fn(&Facet) -> bool,
        each: &mut dyn FnMut(Hit) -> bool,
    ) {
        let (counts, corpus) = self.plan(&query.tables, &query.inside, possible, whole);
        let mean = means(&corpus);
        let any_each = counts.contains(&Count::Each);
        // By the document a row is scored as: the sum, and the document whose posting was the last to score, which
        // names the hit and its moment as the scan of the rows does ([`super::words::score`]). The first is a place
        // to add to and no more: it need not be given to the reader, nor hold a word of the query.
        let mut scores = vec![0f64; self.pages.len() * PAGE];
        let mut last = vec![NONE_SCORED; self.pages.len() * PAGE];
        let mut found = Vec::new();
        // The postings of one term that count, read once for its frequency and its scores.
        let mut counted = Vec::new();
        // Where each part of the postings ends in `counted`, a part of which none counts too: the scores look at the
        // clock once a part, as the frequency does.
        let mut ends = Vec::new();
        for term in terms {
            let lots = self.index.lots(&term);
            // Old segments can still name deleted documents (NO_FACET). Even if all live
            // facets are visible, count only their postings, not the raw length of a lot.
            counted.clear();
            ends.clear();
            for part in self.parts(&lots) {
                counted.extend(self.kept(part, &counts, any_each));
                ends.push(counted.len());
            }
            let weight = idf(corpus.documents, counted.len() as u64);
            let mut from = 0;
            let in_time = self
                .parts(&lots)
                .zip(&ends)
                .flat_map(|(_, &end)| &counted[std::mem::replace(&mut from, end)..end]);
            for &(document, frequency, page, at) in in_time {
                let frequency = match frequency {
                    LARGE => self.index.frequency_in(document, &term),
                    packed => unpacked(packed),
                };
                let score = contribution(
                    Impact {
                        frequency,
                        length: page.length[at],
                    },
                    weight,
                    &mean,
                );
                if score <= 0.0 || !score.is_finite() {
                    continue;
                }
                // Postings of one row in more than one document score as one; each is asked of the view first. A
                // document alone in its row is asked once, when its hit is given.
                let first = page.scored_as[at];
                let (sum, last) = (&mut scores[first as usize], &mut last[first as usize]);
                if *last == NONE_SCORED {
                    if first != document && !self.gives(document) {
                        continue;
                    }
                    found.push(first);
                } else if first != document || *last != document + 1 {
                    if !self.gives(document) {
                        continue;
                    }
                    // Until now the first scored alone and was not asked.
                    if *last == first + 1 && !self.gives(first) {
                        *sum = 0.0;
                    }
                }
                *sum += score;
                *last = document + 1;
            }
        }
        let found = found
            .into_iter()
            .map(|first| (scores[first as usize], last[first as usize] - 1))
            .collect();
        self.give(found, query.limit, each);
    }

    /// The hits best first ([`Self::rank`]), each a score and the document that names it, and each asked of the view before it is handed: the rows of the next hits, which
    /// the view reads whole to say, are asked for ahead together, turn by turn, as many as `limit` expects (0: every
    /// one; [`read_back`]). Past the act's deadline the first of them alone ([`HowFar::WhileTheActHasTime`]).
    fn give(&self, found: Vec<(f64, u32)>, limit: usize, each: &mut dyn FnMut(Hit) -> bool) {
        // Positive finite scores have the same order as their bits.
        let ranked = found
            .into_iter()
            .map(|(score, document)| ((score as f32).to_bits(), document));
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
        let mut tied: Vec<(Moment, Reverse<RowKey>, u32)> = Vec::new();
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
            for (_, Reverse(row), document) in tied.drain(..) {
                if !take((Hit { row, score: f32::from_bits(bits) }, document)) {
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

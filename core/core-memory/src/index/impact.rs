//! A search by words on a snapshot with local counts. A run has one exact BM25
//! contribution at this moment's corpus means. Merge the runs best first; for a
//! single term the consumer can stop even in the middle of a tie.

use super::words::{channel_terms, contribution, idf, means, partition_key, posting_key, term_id};
use super::{Hit, Narrowing, Posting, Query, TABLE_DOCUMENT, WordDocument, admitted_now};
use super::{RowEntries, TABLE_ROW, encode_row_key, finish_hits};
use crate::lineage::SourceMark;
use core_base::fingerprint::Id;
use core_rows::scope::{Moment, Place, ScopeValue, Window};
use core_rows::store::{ReaderRule, RowKey, View};
use core_rows::words::{ByChannel, Corpus, Counts, Facet, Ground, Run, WordIndex};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

pub fn whole_sight(scope: &ScopeValue, facet: &Facet) -> bool {
    let sees = |(place, level): &(Place, u8)| {
        scope
            .sights
            .iter()
            .any(|s| s.window == Window::ALWAYS && *level <= s.floor && place.is_inside(&s.place))
    };
    sees(&(facet.ground.1, facet.ground.2)) && facet.sources.iter().all(sees)
}

pub(super) fn scoped(view: &dyn View, scope: &ScopeValue, query: &Query) -> Option<Vec<Hit>> {
    let mut hits = Vec::new();
    let index = view.word_index()?;
    // A scoped call without the Gate has no declaration history to prove a
    // current Holders kind was always held.
    let whole = |f: &Facet| {
        whole_sight(scope, f)
            && index
                .kinds_at(&f.ground.0, f.ground.1)
                .into_iter()
                .all(|kind| view.kind_of(kind) != Some(ReaderRule::Holders))
    };
    let search = Search {
        index,
        base: view,
        view,
        narrowing: Narrowing::Scope(scope),
        possible: &|place| scope.sights.iter().any(|s| place.is_inside(&s.place)),
    };
    search.walk(query, &whole, &mut |hit| {
        hits.push(hit);
        hits.len() < query.limit
    })?;
    Some(hits)
}

/// The Gate supplies its whole snapshot and its proof for each facet. Only
/// the act's narrowed view can supply a posting to the answer.
pub fn walk_words(
    base: &dyn View,
    view: &dyn View,
    query: &Query,
    possible: &dyn Fn(&Place) -> bool,
    whole: &dyn Fn(&Facet) -> bool,
    each: &mut dyn FnMut(Hit) -> bool,
) -> Option<()> {
    let index = base.word_index()?;
    Search {
        index,
        base,
        view,
        narrowing: Narrowing::View,
        possible,
    }
    .walk(query, whole, each)
}

struct Search<'a> {
    index: &'a dyn WordIndex,
    base: &'a dyn View,
    view: &'a dyn View,
    narrowing: Narrowing<'a>,
    possible: &'a dyn Fn(&Place) -> bool,
}

struct Plan<'a> {
    corpus: Corpus,
    groups: Vec<(&'a Facet, &'a dyn Counts, bool)>,
}

struct Match<'a> {
    term: Id,
    facet: &'a Facet,
    when: Moment,
    length: ByChannel,
    score: f64,
}

impl Match<'_> {
    fn agrees(&self, list: &RowEntries) -> bool {
        let of = &list.of;
        let (table, place, level) = &self.facet.ground;
        // Whole sights cover all moments, including those of document edits.
        let sources = of.sources.iter().map(|mark| match mark {
            SourceMark::Seen { place, level, .. } => Some((*place, *level)),
            SourceMark::Unknown => None,
        });
        *table == of.row.table
            && *place == of.place
            && *level == of.level
            && self.when == of.written
            && self.facet.kind.is_some()
            && sources.collect::<Option<BTreeSet<_>>>().as_ref() == Some(&self.facet.sources)
            && list.length == Some(self.length.into_iter().fold(0u32, u32::saturating_add))
    }

    fn same_document(&self, other: &Self) -> bool {
        self.when == other.when && self.facet == other.facet && self.length == other.length
    }
}

impl Search<'_> {
    fn plan(&self, query: &Query, whole: &dyn Fn(&Facet) -> bool) -> Plan<'_> {
        let groups: Vec<_> = self
            .index
            .facets()
            .filter(|(f, _)| query.tables.is_empty() || query.tables.contains(&f.ground.0))
            .filter(|(f, _)| (self.possible)(&f.ground.1))
            .collect();
        // A document prefix covers the entire ground, including all derived
        // facets. Replace *all* its sums together so none is counted twice.
        let mut scan = BTreeSet::new();
        for (facet, _) in &groups {
            if !self.usable(facet) || !whole(facet) {
                scan.insert(&facet.ground);
            }
        }
        let mut corpus = Corpus::default();
        for ground in &scan {
            self.documents(ground, &mut corpus);
        }
        let mut plan = Plan {
            corpus,
            groups: Vec::new(),
        };
        for (facet, group) in groups {
            let counted = !scan.contains(&facet.ground);
            if counted {
                let sum = group.corpus();
                plan.corpus.documents += sum.documents;
                for c in 0..4 {
                    plan.corpus.with[c] += sum.with[c];
                    plan.corpus.length[c] += sum.length[c];
                }
            }
            plan.groups.push((facet, group, counted));
        }
        plan
    }

    fn usable(&self, facet: &Facet) -> bool {
        !facet.individual
            && facet.held_by.is_none()
            && !core_rows::conversation::KEPT_TABLES.contains(&facet.ground.0)
            && !facet
                .kind
                .as_ref()
                .is_some_and(|k| self.base.kind_of(k) == Some(ReaderRule::Holders))
    }

    fn documents(&self, (table, place, level): &Ground, corpus: &mut Corpus) {
        let prefix = partition_key(table, place, *level);
        for (_, row) in self.view.scan(&TABLE_DOCUMENT, &prefix) {
            let Some(doc) = row.read::<WordDocument>() else {
                continue;
            };
            if admitted_now(self.view, self.narrowing, &doc.of) {
                super::words::add_document(corpus, doc.length);
            }
        }
    }

    fn admits(&self, term: &Id, key: &RowKey) -> bool {
        let at = posting_key(term, &encode_row_key(key));
        self.view
            .get(&at)
            .and_then(|row| row.read::<Posting>())
            .is_some_and(|p| admitted_now(self.view, self.narrowing, &p.of))
    }

    fn postings<'a>(&self, plan: &'a Plan<'_>, term: &Id) -> (u64, Vec<(&'a Facet, Run<'a>)>) {
        let mut df = 0;
        let mut runs = Vec::new();
        for &(facet, group, counted) in &plan.groups {
            if counted {
                df += group.frequency(term);
                runs.extend(group.runs(term).into_iter().map(|run| (facet, run)));
                continue;
            }
            for run in group.runs(term) {
                let rows: Vec<_> = run.rows.filter(|(_, k)| self.admits(term, k)).collect();
                df += rows.len() as u64;
                runs.push((
                    facet,
                    Run {
                        impact: run.impact,
                        rows: Box::new(rows.into_iter()),
                    },
                ));
            }
        }
        (df, runs)
    }

    // Only the Store's whole, usable runs can share admission. They prove there is no
    // individual reader field, holder or standing lineage. Check the row list as a
    // consistency witness for the projected posting marks, never as a grant.
    fn listed(&self, key: &RowKey, matches: &[Match<'_>]) -> bool {
        let at = RowKey::new(TABLE_ROW, encode_row_key(key));
        let Some(row) = self.base.get(&at) else {
            return false;
        };
        let Some(list) = row.read::<RowEntries>() else {
            return false;
        };
        let first = &matches[0];
        row.kind == TABLE_ROW
            && row.readers.is_none()
            && row.place == list.of.place
            && list.of.row == *key
            && first.agrees(&list)
            && matches
                .iter()
                .all(|m| first.same_document(m) && list.terms.contains(&m.term))
    }

    fn candidates<'a>(
        &self,
        plan: &'a Plan<'_>,
        terms: Vec<Id>,
        mean: &[f64; 4],
    ) -> BTreeMap<&'a RowKey, Vec<Match<'a>>> {
        // Keep each row's contributions in lexical term order. Round only at the cut.
        let mut candidates = BTreeMap::new();
        for term in terms {
            let (df, runs) = self.postings(plan, &term);
            let weight = idf(plan.corpus.documents, df);
            for (facet, run) in runs {
                let score = contribution(run.impact, weight, mean);
                if score <= 0.0 || !score.is_finite() {
                    continue;
                }
                for (Reverse(when), key) in run.rows {
                    candidates.entry(key).or_insert_with(Vec::new).push(Match {
                        term,
                        facet,
                        when: *when,
                        length: run.impact.length,
                        score,
                    });
                }
            }
        }
        candidates
    }

    fn multi(&self, plan: &Plan<'_>, terms: Vec<Id>, mean: &[f64; 4]) -> Vec<Hit> {
        let covered = matches!(self.narrowing, Narrowing::View)
            && plan.groups.iter().all(|(_, _, counted)| *counted);
        let mut scores = BTreeMap::new();
        let mut written = BTreeMap::new();
        for (key, matches) in self.candidates(plan, terms, mean) {
            // Serve an actual posting through the narrowed view, including its current
            // side-row checks. Without proof of equivalence, ask for every posting.
            let shared =
                covered && self.listed(key, &matches) && self.admits(&matches[0].term, key);
            for m in matches {
                if shared || self.admits(&m.term, key) {
                    written.insert(key.clone(), m.when);
                    *scores.entry(key.clone()).or_default() += m.score;
                }
            }
        }
        finish_hits(scores, written, usize::MAX)
    }

    fn walk(
        &self,
        query: &Query,
        whole: &dyn Fn(&Facet) -> bool,
        each: &mut dyn FnMut(Hit) -> bool,
    ) -> Option<()> {
        if query.vector.is_some() {
            return None;
        }
        let words = channel_terms(query.words.as_deref()?).0;
        let terms: Vec<_> = words.keys().map(|word| term_id(word)).collect();
        let plan = self.plan(query, whole);
        let mean = means(&plan.corpus);
        if let [term] = terms.as_slice() {
            let (df, runs) = self.postings(&plan, term);
            let weight = idf(plan.corpus.documents, df);
            for (key, _, score) in Order::new(runs, weight, &mean) {
                if self.admits(term, key)
                    && !each(Hit {
                        row: key.clone(),
                        score: score as f32,
                    })
                {
                    break;
                }
            }
        } else {
            for hit in self.multi(&plan, terms, &mean) {
                if !each(hit) {
                    break;
                }
            }
        }
        Some(())
    }
}

// Positive finite scores have the same order as their bits. Compare at the
// answer's f32 precision before breaking ties by newest, then smallest key.
struct Order<'a> {
    heads: BinaryHeap<(u32, Moment, Reverse<&'a RowKey>, usize)>,
    runs: Vec<(Run<'a>, f64)>,
}

impl<'a> Order<'a> {
    fn new(runs: Vec<(&Facet, Run<'a>)>, weight: f64, mean: &[f64; 4]) -> Self {
        let mut order = Self {
            heads: BinaryHeap::new(),
            runs: Vec::new(),
        };
        for (_, run) in runs {
            let score = contribution(run.impact, weight, mean);
            if score > 0.0 && score.is_finite() {
                let at = order.runs.len();
                order.runs.push((run, score));
                order.advance(at);
            }
        }
        order
    }

    fn advance(&mut self, at: usize) {
        let (run, score) = &mut self.runs[at];
        if let Some((Reverse(when), key)) = run.rows.next() {
            self.heads
                .push(((*score as f32).to_bits(), *when, Reverse(key), at));
        }
    }
}

impl<'a> Iterator for Order<'a> {
    type Item = (&'a RowKey, Moment, f64);

    fn next(&mut self) -> Option<Self::Item> {
        let (_, when, Reverse(key), at) = self.heads.pop()?;
        self.advance(at);
        Some((key, when, self.runs[at].1))
    }
}

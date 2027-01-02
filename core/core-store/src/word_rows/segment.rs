//! The inverted index of one stretch of documents: for each term its postings, a document's number and a packed
//! frequency each, in the order of the documents. It never changes: a document that goes is passed over by whoever
//! reads (its facet says so), and its postings go when the segment is joined with the next.

use super::Doc;
use core_rows::words::Lot;
use std::borrow::Cow;

/// No segment made of two is wider than this, so that no write waits for a longer join.
const WIDEST: u32 = 1 << 15;

pub(super) struct Segment {
    first: u32,
    end: u32,
    /// The terms it holds, by their number; the postings of the n-th lie from `starts[n]` to `starts[n + 1]`.
    terms: Box<[u32]>,
    starts: Box<[u32]>,
    documents: Box<[u32]>,
    frequency: Box<[u32]>,
}

impl Segment {
    /// The segment of `docs`, whose numbers grow from `first` to `end`; `known`: how many terms the dictionary holds.
    pub fn of<'a>(first: u32, end: u32, known: usize, docs: impl Iterator<Item = (u32, &'a Doc)> + Clone) -> Segment {
        Segment::of_terms(first, end, known, docs, |_| true)
    }

    /// [`Segment::of`] with the postings of the `wanted` terms alone.
    pub fn of_terms<'a>(
        first: u32,
        end: u32,
        known: usize,
        docs: impl Iterator<Item = (u32, &'a Doc)> + Clone,
        wanted: impl Fn(u32) -> bool,
    ) -> Segment {
        let mut at = vec![0u32; known + 1];
        for (_, doc) in docs.clone() {
            for term in doc.terms.iter().filter(|term| wanted(**term)) {
                at[*term as usize] += 1;
            }
        }
        let (mut terms, mut starts, mut sum) = (Vec::new(), Vec::new(), 0u32);
        for (term, slot) in at.iter_mut().enumerate() {
            let n = std::mem::replace(slot, sum);
            if n > 0 {
                terms.push(term as u32);
                starts.push(sum);
                sum += n;
            }
        }
        starts.push(sum);
        let (mut documents, mut frequency) = (vec![0; sum as usize], vec![0; sum as usize]);
        for (number, doc) in docs {
            for (term, packed) in doc.terms.iter().zip(&doc.frequency).filter(|(term, _)| wanted(**term)) {
                let slot = &mut at[*term as usize];
                documents[*slot as usize] = number;
                frequency[*slot as usize] = *packed;
                *slot += 1;
            }
        }
        Segment { first, end, terms: terms.into(), starts: starts.into(), documents: documents.into(), frequency: frequency.into() }
    }

    /// Two neighbours are joined when the later is as wide as the one before it, up to [`WIDEST`]: so there are few
    /// segments, and each posting is written again a few times at most.
    pub fn may_join(before: &Segment, last: &Segment) -> bool {
        last.end - last.first >= before.end - before.first && last.end - before.first <= WIDEST
    }

    pub fn join(before: &Segment, last: &Segment, stands: &dyn Fn(u32) -> bool) -> Segment {
        let most = before.documents.len() + last.documents.len();
        let (mut terms, mut starts) = (Vec::new(), Vec::new());
        let (mut documents, mut frequency) = (Vec::with_capacity(most), Vec::with_capacity(most));
        let (mut a, mut b) = (0, 0);
        while a < before.terms.len() || b < last.terms.len() {
            let term = match (before.terms.get(a), last.terms.get(b)) {
                (Some(x), Some(y)) => *x.min(y),
                (Some(x), None) | (None, Some(x)) => *x,
                (None, None) => break,
            };
            let start = documents.len();
            for (segment, at) in [(before, &mut a), (last, &mut b)] {
                if segment.terms.get(*at) != Some(&term) {
                    continue;
                }
                let range = segment.starts[*at] as usize..segment.starts[*at + 1] as usize;
                for (number, packed) in segment.documents[range.clone()].iter().zip(&segment.frequency[range]) {
                    if stands(*number) {
                        documents.push(*number);
                        frequency.push(*packed);
                    }
                }
                *at += 1;
            }
            if documents.len() > start {
                terms.push(term);
                starts.push(start as u32);
            }
        }
        starts.push(documents.len() as u32);
        Segment { first: before.first, end: last.end, terms: terms.into(), starts: starts.into(), documents: documents.into(), frequency: frequency.into() }
    }

    pub fn lot(&self, term: u32) -> Option<Lot<'_>> {
        let at = self.terms.binary_search(&term).ok()?;
        let range = self.starts[at] as usize..self.starts[at + 1] as usize;
        Some(Lot { documents: Cow::Borrowed(&self.documents[range.clone()]), frequency: Cow::Borrowed(&self.frequency[range]) })
    }

    pub fn bytes(&self) -> usize {
        std::mem::size_of::<Segment>() + 4 * (self.terms.len() + self.starts.len() + self.documents.len() + self.frequency.len())
    }

    /// How many postings it holds.
    #[cfg(test)]
    pub fn postings(&self) -> usize {
        self.documents.len()
    }

    pub fn widest() -> u32 {
        WIDEST
    }
}

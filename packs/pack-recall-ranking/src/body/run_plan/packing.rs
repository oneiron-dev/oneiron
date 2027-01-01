//! Materialize a page once, then spend the reader's tokens in priority order.
//! Admission can reorder work, but never the served rows or the reported cuts.

use super::{Placed, Run};
use crate::body::ask::{Candidate, List, TO_ANSWER_MS, fields_of, is_late, times_of};
use crate::body::step::reference_of;
use crate::budget_cut::{critical_claim, critical_field, select_critical_first};
use crate::empty_reply::DroppedFor;
use crate::forms::{Cut, CutWhy, Part, Read, Served, ServedText, Signal};
use crate::passage::{Asked, tokens_within};
use crate::plan::Span;
use core_pack_api::rows::memory::{ClaimBody, SourcesOf, TABLE_CLAIM};
use core_pack_api::rows::store::{Row, RowKey};
use std::cell::OnceCell;
use std::collections::BTreeSet;

struct Budget<'a> {
    tokens: u64,
    left: u64,
    longest: usize,
    question: &'a str,
    passage: OnceCell<Asked>,
}

impl<'a> Budget<'a> {
    fn new(tokens: u64, longest: usize, question: &'a str) -> Self {
        let left = if tokens == 0 { u64::MAX } else { tokens };
        Self {
            tokens,
            left,
            longest,
            question,
            passage: OnceCell::new(),
        }
    }

    fn page_size(&self, uncut: bool) -> usize {
        if uncut && self.longest > 0 {
            let fit = self.left / self.longest as u64;
            usize::try_from(fit).unwrap_or(usize::MAX).saturating_add(1)
        } else {
            usize::MAX
        }
    }

    // A late read counts bytes as a conservative token bound. A failed bound
    // means "try again next step", never "this row cannot fit on its own".
    fn cost(
        &self,
        row: &mut Served,
        part: &mut ServedText,
        fixed: bool,
        mut late: impl FnMut() -> bool,
    ) -> Option<u64> {
        let bytes = row.text.len() as u64;
        let counted = || tiktoken_rs::o200k_base_singleton().count_ordinary(&row.text) as u64;
        let limit = if self.tokens == 0 {
            self.longest
        } else {
            self.longest
                .min(usize::try_from(self.tokens).unwrap_or(usize::MAX))
        };
        if self.tokens == 0 && (self.longest == 0 || fixed || row.text.len() <= limit) {
            return Some(0);
        }
        if self.longest == 0 && self.left == 0 {
            return row.text.is_empty().then_some(0);
        }
        let late = late();
        // An explicit span can be postponed, but never shortened a second time.
        if self.longest == 0 || fixed {
            return if late {
                (bytes <= self.left).then_some(bytes)
            } else {
                Some(counted())
            };
        }
        let whole = if late {
            (row.text.len() <= limit).then_some(row.text.len())
        } else {
            tokens_within(&row.text, limit)
        };
        if let Some(cost) = whole {
            return Some(cost as u64);
        }
        if self.left < limit as u64 {
            return None;
        }
        let asked = self.passage.get_or_init(|| Asked::of(self.question));
        let (passage, cost) = if late {
            asked.passage_in_bytes(&row.text, limit)
        } else {
            asked.passage_of(&row.text, limit)
        };
        if passage.is_empty() {
            return (!late).then(counted);
        }
        row.text = passage.to_owned();
        *part = ServedText::Passage {
            whole: reference_of(&row.key),
        };
        Some(cost as u64)
    }

    fn select(
        &mut self,
        batch: &mut [Placed],
        offers: &mut Vec<Offer>,
        late: &dyn Fn() -> bool,
        past_budget: &mut BTreeSet<RowKey>,
    ) {
        let mut expired = false;
        select_critical_first(
            offers,
            |offer| offer.critical,
            |offer| {
                let (row, part) = batch[offer.index].served.as_mut().expect("prepared row");
                let mut check = || {
                    if self.longest != 0 {
                        return late();
                    }
                    expired = expired || late();
                    expired
                };
                let Some(cost) = self.cost(row, part, offer.fixed, &mut check) else {
                    return false;
                };
                if cost <= self.left {
                    self.left -= cost;
                    true
                } else {
                    if self.tokens != 0 && cost > self.tokens {
                        past_budget.insert(row.key.clone());
                    }
                    false
                }
            },
        );
    }
}

struct Offer {
    index: usize,
    critical: bool,
    fixed: bool,
}

impl Run<'_> {
    pub(super) fn pack(&mut self, said: Option<u64>, last: bool) {
        let asked = self.asked;
        let mut waiting = self.take_placed();
        if last {
            self.pass_over(&mut waiting);
        }
        let offered = !waiting.is_empty();
        let question = self.words.join(" ");
        let mut budget = Budget::new(asked.tokens(said), asked.longest, &question);
        let late = || is_late(asked.core, asked.named_deadline, TO_ANSWER_MS);
        let mut count = budget.page_size(self.uncut);
        // Later pages cannot reclaim tokens, so every critical row belongs in the first page.
        let mut critical = vec![false; waiting.len()];
        if budget.tokens != 0 {
            for (index, placed) in waiting.iter().enumerate() {
                let key = &placed.key;
                if self.set.get(key).is_some_and(|c| is_critical(key, &c.row)) {
                    count = count.max(index + 1);
                    critical[index] = true;
                }
            }
        }
        let mut waiting = waiting.into_iter().zip(critical);
        let mut packed = Vec::new();
        self.full = false;
        while waiting.len() != 0 && !self.full {
            let mut batch = Vec::with_capacity(count.min(waiting.len()));
            let mut offers = Vec::with_capacity(batch.capacity());
            for (mut placed, critical) in waiting.by_ref().take(count) {
                if let Some(fixed) = self.prepare(&mut placed) {
                    offers.push(Offer {
                        index: batch.len(),
                        critical,
                        fixed,
                    });
                    batch.push(placed);
                }
            }
            let mut longer = BTreeSet::new();
            budget.select(&mut batch, &mut offers, &late, &mut longer);
            let mut kept = offers.into_iter().map(|o| o.index).peekable();
            let mut no_room = false;
            for (i, placed) in batch.into_iter().enumerate() {
                if kept.next_if_eq(&i).is_some() {
                    packed.push(placed);
                } else {
                    no_room |= !longer.contains(&placed.key);
                    self.cuts.push(Cut {
                        key: placed.key,
                        why: CutWhy::ReaderBudget,
                    });
                }
            }
            self.past_budget.extend(longer);
            self.full = no_room && (asked.longest == 0 || budget.left < asked.longest as u64);
            count = budget.page_size(self.uncut);
        }
        if offered {
            self.dropped = packed.is_empty().then_some(DroppedFor::TokenBudget);
        }
        for (placed, _) in waiting {
            if !self
                .set
                .get(&placed.key)
                .is_some_and(Candidate::is_near_now)
            {
                self.cuts.push(Cut {
                    key: placed.key,
                    why: CutWhy::ReaderBudget,
                });
            }
        }
        self.narrowed = true;
        self.placed = Some(packed);
        self.packed = true;
    }

    // A previously selected passage must be regenerated from the full source.
    fn prepare(&self, placed: &mut Placed) -> Option<bool> {
        let candidate = self.set.get(&placed.key);
        let span = placed
            .span
            .unwrap_or_else(|| candidate.and_then(Candidate::span));
        if span.is_none() && matches!(placed.served, Some((_, ServedText::Whole))) {
            return Some(false);
        }
        let candidate = candidate?;
        let sources = self.sources_of_cached(&placed.key);
        let text = self.with_words_cached(&placed.key, &candidate.row, str::to_owned);
        let mut row = served_row_with(placed, candidate, &self.lists, sources, text);
        let part = span.and_then(|span| cut_to_span(&mut row, span));
        let fixed = part.is_some();
        placed.served = Some((row, part.unwrap_or(ServedText::Whole)));
        Some(fixed)
    }
}

fn cut_to_span(row: &mut Served, span: Span) -> Option<ServedText> {
    let part = span.of(&row.text)?;
    if part.len() == row.text.len() {
        return Some(ServedText::Whole);
    }
    row.text = part.to_owned();
    Some(ServedText::Passage {
        whole: reference_of(&row.key),
    })
}

/// Decide from the admitted row before replacing its words by a span or passage.
fn is_critical(key: &RowKey, row: &Row) -> bool {
    if key.table == TABLE_CLAIM {
        return row
            .read::<ClaimBody>()
            .is_some_and(|claim| critical_claim(claim.predicate.as_str(), &claim.value));
    }
    fields_of(key, row)
        .iter()
        .any(|(name, value)| critical_field(name, value))
}

fn served_row_with(
    placed: &Placed,
    c: &Candidate,
    lists: &[List],
    sources: SourcesOf,
    text: String,
) -> Served {
    let key = &placed.key;
    let mut parts = Vec::new();
    let raw = [
        (Signal::Words, Read::Words),
        (Signal::Vector, Read::Vector),
        (Signal::Walk, Read::Walk),
    ];
    for (signal, read) in raw {
        let value = c.best(lists, read);
        if value > 0.0 {
            parts.push(Part { signal, value });
        }
    }
    if let Some((relevance, recency)) = placed.signals {
        parts.push(Part {
            signal: Signal::Fused,
            value: relevance as f32,
        });
        parts.push(Part {
            signal: Signal::Recency,
            value: recency as f32,
        });
    }
    parts.push(Part {
        signal: Signal::Matched,
        value: if c.matched(lists) { 1.0 } else { 0.0 },
    });
    let (occurred, learned) = times_of(key, &c.row);
    Served {
        key: key.clone(),
        version: c.row.version(),
        kind: c.row.kind.clone(),
        place: c.row.place,
        sources: sources.shown,
        sources_not_shown: sources.not_shown as u32,
        score: placed.score,
        parts,
        text,
        occurred,
        learned,
    }
}

#[cfg(test)]
#[derive(Default)]
pub(in crate::body) struct BudgetRows {
    critical: BTreeSet<RowKey>,
}

#[cfg(test)]
pub(in crate::body) fn serve_in_budget(
    rows: &mut Vec<Served>,
    (tokens, left): (u64, &mut u64),
    longest: usize,
    question: &str,
    ready: BudgetRows,
    late: &dyn Fn() -> bool,
) -> (Vec<Cut>, BTreeSet<RowKey>, Vec<ServedText>) {
    let mut budget = Budget::new(tokens, longest, question);
    budget.left = *left;
    let mut batch = Vec::new();
    let mut offers = Vec::new();
    for (index, row) in rows.drain(..).enumerate() {
        let mut placed = Placed::new(&row.key, row.score, None);
        offers.push(Offer {
            index,
            critical: ready.critical.contains(&row.key),
            fixed: false,
        });
        placed.served = Some((row, ServedText::Whole));
        batch.push(placed);
    }
    let mut longer = BTreeSet::new();
    budget.select(&mut batch, &mut offers, late, &mut longer);
    let mut kept = offers.into_iter().map(|o| o.index).peekable();
    let mut cuts = Vec::new();
    let mut texts = Vec::new();
    for (i, p) in batch.into_iter().enumerate() {
        if kept.next_if_eq(&i).is_some() {
            let (row, part) = p.served.unwrap();
            rows.push(row);
            texts.push(part);
        } else {
            cuts.push(Cut {
                key: p.key,
                why: CutWhy::ReaderBudget,
            });
        }
    }
    *left = budget.left;
    (cuts, longer, texts)
}

#[cfg(test)]
pub(in crate::body) fn cut_to_reader_budget(
    served: &mut Vec<Served>,
    tokens: u64,
    critical: &dyn Fn(&Served) -> bool,
) -> (Vec<Cut>, BTreeSet<RowKey>) {
    let critical = served
        .iter()
        .filter(|r| critical(r))
        .map(|r| r.key.clone())
        .collect();
    let (cuts, longer, _) = serve_in_budget(
        served,
        (tokens, &mut { tokens }),
        0,
        "",
        BudgetRows { critical },
        &|| false,
    );
    (cuts, longer)
}

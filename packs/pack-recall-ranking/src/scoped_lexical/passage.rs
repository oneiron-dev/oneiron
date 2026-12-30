//! A heading can lend terms to later windows of its own section, never bytes to their spans.

use super::codes::code_spans;
use super::{Scorer, Span, heading};
use std::collections::BTreeSet;
use std::ops::Range;

pub(super) fn part(text: &str, limit: usize, range: Range<usize>) -> Option<Span> {
    if limit == 0 || text.len() <= limit {
        return None;
    }
    let from = range.start;
    let to = text.floor_char_boundary(range.end.min(from.saturating_add(limit)));
    if from >= to {
        return None;
    }
    Some(Span {
        from: from.try_into().ok()?,
        to: to.try_into().ok()?,
    })
}

struct Token {
    term: Option<usize>,
    from: usize,
    to: usize,
}

#[derive(Default)]
struct Best {
    score: f64,
    range: Range<usize>,
}

impl Scorer<'_> {
    pub(super) fn passage(&self, text: &str) -> (f64, Option<Span>) {
        let mut best = Best::default();
        let (mut start, mut at) = (0, 0);
        for line in text.split_inclusive('\n') {
            if at > 0 && heading(line).is_some() {
                self.section(&text[start..at], start, &mut best);
                start = at;
            }
            at += line.len();
        }
        self.section(&text[start..], start, &mut best);
        let span = part(text, self.config.part, best.range);
        (best.score, span)
    }

    fn passage_score_scratch(
        &self,
        words: &[Option<usize>],
        idf: &[f64],
        hit_terms: &mut Vec<usize>,
        hit_pairs: &mut Vec<[usize; 2]>,
    ) -> f64 {
        hit_terms.clear();
        hit_pairs.clear();
        let mut prev: Option<usize> = None;
        for &w in words {
            if let Some(t) = w {
                hit_terms.push(t);
                if let Some(a) = prev {
                    let pair = [a, t];
                    if self.query.pairs.contains(&pair) {
                        hit_pairs.push(pair);
                    }
                }
            }
            prev = w;
        }
        if hit_terms.is_empty() {
            return 0.0;
        }
        hit_terms.sort_unstable();
        hit_terms.dedup();
        let mut score: f64 = hit_terms.iter().map(|&i| idf[i]).sum();
        if hit_terms.len() > 1 && !hit_pairs.is_empty() {
            hit_pairs.sort_unstable();
            hit_pairs.dedup();
            score += self.config.passage_pair_weight
                * hit_pairs.iter().map(|&[a, b]| idf[a] + idf[b]).sum::<f64>();
        }
        score
    }

    fn passage_score(&self, words: &[Option<usize>], idf: &[f64]) -> f64 {
        let mut hit_terms = Vec::new();
        let mut hit_pairs = Vec::new();
        self.passage_score_scratch(words, idf, &mut hit_terms, &mut hit_pairs)
    }

    /// Keep the window or all its matches if possible. Otherwise retain the strongest stretch.
    fn bounds(
        &self,
        start: usize,
        window: &[Token],
        words: &[Option<usize>],
        codes: &[(usize, String, usize)],
    ) -> Range<usize> {
        let limit = self.config.part;
        let end = window[window.len() - 1].to;
        if limit == 0 || end - start <= limit {
            return start..end;
        }
        // The scanner emits non-overlapping spans in byte order.
        let codes = &codes[codes.partition_point(|c| c.0 < start)..];
        let codes = &codes[..codes.partition_point(|c| c.2 <= end)];
        let terms = window
            .iter()
            .filter(|t| t.term.is_some())
            .map(|t| (t.from, t.to));
        let matches = terms.chain(codes.iter().map(|c| (c.0, c.2)));
        let mut anchors = BTreeSet::new();
        let mut last = start;
        for (from, to) in matches {
            anchors.insert(from);
            last = last.max(to);
        }
        let Some(&first) = anchors.first() else {
            return start..end;
        };
        // Overlong token-only windows start at their first hit, as before. With code
        // evidence the original window start also competes, even before the first token.
        let start = if codes.is_empty() { first } else { start };
        if last - start <= limit {
            return start..end;
        }
        if last - first <= limit {
            return first..end;
        }
        anchors.insert(start);
        let mut from = start;
        let mut best_score = 0.0;
        for cand_from in anchors {
            let cand_end = end.min(cand_from.saturating_add(limit));
            let i = window.partition_point(|t| t.from < cand_from);
            // An oversized match counts only at its own anchor.
            let count = window[i..].partition_point(|t| t.to <= cand_end || t.from == cand_from);
            let at = codes.partition_point(|c| c.0 < cand_from);
            let unique: BTreeSet<_> = codes[at..]
                .iter()
                .take_while(|c| c.2 <= cand_end || c.0 == cand_from)
                .map(|c| &c.1)
                .collect();
            let score = self.passage_score(&words[i..i + count], &self.corpus.idf)
                + self.config.body_code_weight * unique.len() as f64;
            if score > best_score {
                best_score = score;
                from = cand_from;
            }
        }
        from..end
    }

    fn section(&self, text: &str, offset: usize, best: &mut Best) {
        let c = self.config;
        let mut tokens: Vec<Token> = Vec::new();
        let mut any_hit = false;
        c.for_each_token(text, |from, word, to| {
            let term = self.query.terms.get(word).copied();
            any_hit |= term.is_some();
            tokens.push(Token {
                term,
                from: offset + from,
                to: offset + to,
            });
        });
        if tokens.is_empty() && best.range.is_empty() {
            best.range = offset..offset + text.len();
        }
        if !any_hit && !best.range.is_empty() {
            return;
        }
        let codes = if self.query.codes.is_empty() || c.part == 0 || text.len() <= c.part {
            Vec::new()
        } else {
            code_spans(text)
                .into_iter()
                .filter(|(_, code, _)| self.query.codes.contains(code))
                .map(|(from, code, to)| (offset + from, code, offset + to))
                .collect()
        };
        let title = text.lines().next().filter(|line| heading(line).is_some());
        let title_end = offset + title.map_or(0, str::len);
        let context: Vec<Option<usize>> = tokens
            .iter()
            .take(c.heading_terms)
            .take_while(|t| t.to <= title_end)
            .map(|t| t.term)
            .collect();
        let mut words = Vec::with_capacity(context.len() + c.window_terms);
        let mut hit_terms = Vec::new();
        let mut hit_pairs = Vec::new();
        for i in (0..tokens.len()).step_by(c.window_stride) {
            let end = (i + c.window_terms).min(tokens.len());
            let window = &tokens[i..end];
            words.clear();
            if i > 0 {
                words.extend_from_slice(&context);
            }
            let context_len = words.len();
            words.extend(window.iter().map(|t| t.term));
            let score = self.passage_score_scratch(
                &words,
                &self.corpus.passage_idf,
                &mut hit_terms,
                &mut hit_pairs,
            );
            if score > best.score || best.range.is_empty() {
                let start = if i == 0 { offset } else { window[0].from };
                best.range = self.bounds(start, window, &words[context_len..], &codes);
                best.score = score;
            }
            if !any_hit || end == tokens.len() {
                break;
            }
        }
    }
}

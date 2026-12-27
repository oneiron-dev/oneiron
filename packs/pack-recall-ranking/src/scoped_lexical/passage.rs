//! A heading can lend terms to later windows of its own section, never bytes to their spans.

use super::{Scorer, Span, heading};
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

    fn passage_score(&self, words: &[Option<usize>]) -> f64 {
        let hits = self.query.hits(words);
        let mut score = hits.weight(&self.corpus.idf);
        if hits.terms.len() > 1 {
            score += self.config.passage_pair_weight * hits.phrases(&self.corpus.idf);
        }
        score
    }

    /// Keep the window or all its matches if possible. Otherwise retain the strongest stretch.
    fn bounds(&self, start: usize, window: &[Token], words: &[Option<usize>]) -> Range<usize> {
        let limit = self.config.part;
        let end = window[window.len() - 1].to;
        if limit == 0 || end - start <= limit {
            return start..end;
        }
        let mut matches = window.iter().filter(|t| t.term.is_some());
        let Some(first) = matches.next() else {
            return start..end;
        };
        let last = matches.next_back().unwrap_or(first);
        if last.to - first.from <= limit {
            return first.from..end;
        }

        let mut from = first.from;
        let mut best_score = 0.0;
        for (i, token) in window.iter().enumerate() {
            if token.term.is_none() {
                continue;
            }
            let until = token.from.saturating_add(limit);
            let count = window[i..].partition_point(|t| t.to <= until).max(1);
            let score = self.passage_score(&words[i..i + count]);
            if score > best_score {
                best_score = score;
                from = token.from;
            }
        }
        from..end
    }

    fn section(&self, text: &str, offset: usize, best: &mut Best) {
        let c = self.config;
        let tokens: Vec<_> = c
            .tokens(text)
            .map(|(from, word, to)| Token {
                term: self.query.terms.get(&word).copied(),
                from: offset + from,
                to: offset + to,
            })
            .collect();
        if tokens.is_empty() && best.range.is_empty() {
            best.range = offset..offset + text.len();
        }
        let title = text.lines().next().filter(|line| heading(line).is_some());
        let title_end = offset + title.map_or(0, str::len);
        let context = tokens
            .iter()
            .take(c.heading_terms)
            .take_while(|t| t.to <= title_end);
        let mut words = Vec::new();
        for i in (0..tokens.len()).step_by(c.window_stride) {
            let end = (i + c.window_terms).min(tokens.len());
            let window = &tokens[i..end];
            words.clear();
            if i > 0 {
                words.extend(context.clone().map(|t| t.term));
            }
            let context_len = words.len();
            words.extend(window.iter().map(|t| t.term));
            let score = self.passage_score(&words);
            if score > best.score || best.range.is_empty() {
                let start = if i == 0 { offset } else { window[0].from };
                best.range = self.bounds(start, window, &words[context_len..]);
                best.score = score;
            }
            if end == tokens.len() {
                break;
            }
        }
    }
}

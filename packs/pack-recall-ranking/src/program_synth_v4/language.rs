//! Evidence from the question and the shown text. Only matches to query terms
//! need to survive the first pass over a document.

use super::{Features, ProgramAsked, ProgramSynthV4, RowAsked, flag};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Intent {
    pub(super) order: bool,
    pub(super) summary: bool,
    multi: bool,
    pref: bool,
    when: bool,
    asst: bool,
    user: bool,
    qty: bool,
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
}

impl Intent {
    pub(super) fn of(question: &str) -> Self {
        let lower = question.to_lowercase();
        let terms: Vec<_> = words(&lower).collect();
        let has = |choices: &[&str]| terms.iter().any(|w| choices.contains(w));
        let q = terms.join(" ");
        Self {
            order: has(&[
                "chronological",
                "chronologically",
                "chronology",
                "timeline",
                "order",
                "sequence",
                "earliest",
                "latest",
            ]) || q.contains("first to last"),
            summary: has(&[
                "summary",
                "summarize",
                "summarise",
                "overview",
                "recap",
                "progression",
                "progressed",
                "evolution",
                "evolved",
            ]) || q.contains("over time"),
            multi: has(&[
                "all",
                "across",
                "compare",
                "comparison",
                "both",
                "each",
                "multiple",
                "every",
                "throughout",
                "list",
                "differences",
                "versus",
                "several",
            ]) || q.contains("multi item")
                || q.contains("multi session"),
            pref: has(&[
                "prefer",
                "preferences",
                "preference",
                "preferred",
                "format",
                "style",
                "recommend",
                "recommendation",
            ]),
            when: has(&[
                "when", "date", "dates", "time", "day", "month", "year", "before", "after",
            ]),
            asst: has(&["assistant", "advice"])
                || q.contains("you recommend")
                || q.contains("you suggest")
                || q.contains("you advise")
                || q.contains("you tell me")
                || q.contains("you say"),
            user: has(&["user"])
                || q.contains("did i ")
                || q.contains("do i ")
                || q.contains("i said")
                || q.contains("i told")
                || q.contains("i mentioned")
                || q.contains("i stated"),
            qty: has(&[
                "count", "quantity", "number", "amount", "total", "cost", "price", "percent",
            ]) || q.contains("how many")
                || q.contains("how much"),
        }
    }

    pub(super) fn spans_sessions(&self) -> bool {
        self.order || self.summary || self.multi
    }
}

#[derive(Default)]
struct Cues {
    directive: bool,
    pref: bool,
    date_metric: bool,
    user: bool,
    asst: bool,
    qty: bool,
}

impl Cues {
    fn of(row: &RowAsked, lower: &str) -> Self {
        let role = ["role", "speaker", "author", "sender", "speaker_role"]
            .iter()
            .find_map(|&k| row.fields.get(k));
        let said_by = |name: &str| role.is_some_and(|r| r.eq_ignore_ascii_case(name));
        let start = lower.trim_start();
        let mut cues = Self {
            user: said_by("user")
                || said_by("human")
                || start.starts_with("user:")
                || start.starts_with("human:"),
            asst: said_by("assistant")
                || said_by("asst")
                || start.starts_with("assistant:")
                || start.starts_with("asst:"),
            qty: lower.contains(char::is_numeric),
            ..Self::default()
        };
        for word in words(lower) {
            match word {
                "must" | "always" | "never" | "please" | "avoid" | "ensure" | "should" | "use"
                | "remember" | "required" => cues.directive = true,
                "prefer" | "prefers" | "preferred" | "preference" | "preferences" | "like"
                | "favorite" | "format" | "style" | "recommend" => cues.pref = true,
                "today" | "tomorrow" | "yesterday" | "monday" | "tuesday" | "wednesday"
                | "thursday" | "friday" | "saturday" | "sunday" | "january" | "february"
                | "march" | "april" | "may" | "june" | "july" | "august" | "september"
                | "october" | "november" | "december" => cues.date_metric = true,
                "one" | "two" | "three" | "four" | "five" | "six" | "seven" | "eight" | "nine"
                | "ten" | "percent" | "dozen" => cues.qty = true,
                _ => {}
            }
        }
        cues.date_metric |= cues.qty;
        cues
    }

    fn score(&self, f: &Features, q: &Intent, length: f64, mean: f64) -> f64 {
        let (short, long) = (length < mean, length > mean);
        f.doc_is_short * flag(short)
            + f.doc_is_long * flag(long)
            + f.doc_has_directive * flag(self.directive)
            + f.doc_has_pref * flag(self.pref)
            + f.doc_has_date_metric * flag(self.date_metric)
            + f.ix_order_x_short * flag(q.order && short)
            + f.ix_order_x_date * flag(q.order && self.date_metric)
            + f.ix_summary_x_long * flag(q.summary && long)
            + f.ix_pref_x_dirpref * flag(q.pref && (self.directive || self.pref))
            + f.ix_when_x_dir * flag(q.when && self.directive)
            + f.ix_multi_x_short * flag(q.multi && short)
            + f.conv_is_user * flag(self.user)
            + f.conv_is_asst * flag(self.asst)
            + f.conv_has_qty * flag(self.qty)
            + f.ix_asst_voice_x_asst * flag(q.asst && self.asst)
            + f.ix_user_voice_x_user * flag(q.user && self.user)
            + f.ix_qty_x_hasqty * flag(q.qty && self.qty)
            + f.ix_summary_x_asst * flag(q.summary && self.asst)
    }
}

// Keep other scripts and identifiers intact. Only English inflections with a
// substantial stem are stripped; e.g. studies/study and running/run.
fn stem(word: &str) -> Cow<'_, str> {
    if word.len() <= 3 || !word.bytes().all(|b| b.is_ascii_lowercase()) {
        return word.into();
    }
    if let Some(base) = word
        .strip_suffix("ies")
        .or_else(|| word.strip_suffix("ied"))
        && base.len() >= 2
    {
        return format!("{base}y").into();
    }
    if let Some(base) = word.strip_suffix("ing").or_else(|| word.strip_suffix("ed"))
        && base.len() >= 3
    {
        let last = base.as_bytes()[base.len() - 1];
        if last == base.as_bytes()[base.len() - 2] && b"bdgmnprt".contains(&last) {
            return Cow::Borrowed(&base[..base.len() - 1]);
        }
        return base.into();
    }
    if ["ches", "shes", "xes", "sses", "zes"]
        .iter()
        .any(|s| word.ends_with(s))
    {
        return Cow::Borrowed(&word[..word.len() - 2]);
    }
    if !word.ends_with("ss") && !word.ends_with("us") && !word.ends_with("is") {
        return word.strip_suffix('s').unwrap_or(word).into();
    }
    word.into()
}

fn head(text: &str) -> BTreeSet<[char; 3]> {
    let chars: Vec<_> = text.chars().take(256).collect();
    chars.windows(3).map(|w| [w[0], w[1], w[2]]).collect()
}

#[derive(Default)]
struct Matches {
    ids: BTreeSet<usize>,
    pairs: BTreeSet<(usize, usize)>,
    length: usize,
    trigrams: f64,
    cues: Cues,
}

pub(super) struct Lexical {
    pub(super) score: f64,
    pub(super) coverage: f64,
    pub(super) rare1: bool,
}

impl ProgramSynthV4<'_> {
    pub(super) fn lexical(&self, told: &ProgramAsked, intent: &Intent) -> Vec<Lexical> {
        let keep = |w: &&str| !self.stop_words.contains(*w);
        let query = told.question.to_lowercase();
        let triples = head(&query);
        let mut terms = BTreeMap::new();
        let mut sequence = Vec::new();
        for term in words(&query).filter(keep).map(stem) {
            let next = terms.len();
            sequence.push(*terms.entry(term).or_insert(next));
        }
        let mut df = vec![0_usize; terms.len()];
        let mut docs = Vec::with_capacity(told.rows.len());
        for row in &told.rows {
            let lower = row.text.to_lowercase();
            let mut doc = Matches {
                trigrams: triples.intersection(&head(&lower)).count() as f64
                    / triples.len().max(1) as f64,
                cues: Cues::of(row, &lower),
                ..Matches::default()
            };
            let mut previous = None;
            for word in words(&lower).filter(keep).map(stem) {
                let current = terms.get(word.as_ref()).copied();
                if let Some(id) = current {
                    if doc.ids.insert(id) {
                        df[id] += 1;
                    }
                    if let Some(prev) = previous {
                        doc.pairs.insert((prev, id));
                    }
                }
                previous = current;
                doc.length += 1;
            }
            docs.push(doc);
        }
        let n = docs.len() as f64;
        let mean = docs.iter().map(|d| d.length).sum::<usize>() as f64 / n;
        let mut rare: Vec<_> = (0..df.len()).collect();
        rare.sort_by_key(|&id| df[id]); // first in the question wins an equal frequency
        let idf: Vec<_> = df
            .into_iter()
            .map(|count| ((n + 1.0) / (count as f64 + 0.5)).ln())
            .collect();
        let total: f64 = idf.iter().map(|x| x * x).sum();
        let pairs = sequence
            .windows(2)
            .map(|w| ((w[0], w[1]), idf[w[0]] + idf[w[1]]));
        let pair_total: f64 = pairs.clone().map(|(_, weight)| weight).sum();
        let f = &self.f;
        docs.into_iter()
            .map(|doc| {
                let covered: f64 = doc.ids.iter().map(|&id| idf[id].powi(2)).sum();
                let coverage = if total > 0.0 { covered / total } else { 0.0 };
                let rare1 = rare.first().is_some_and(|id| doc.ids.contains(id));
                let rare2 = rare.get(1).is_some_and(|id| doc.ids.contains(id));
                let hits: f64 = pairs
                    .clone()
                    .filter(|(pair, _)| doc.pairs.contains(pair))
                    .map(|(_, w)| w)
                    .sum();
                let bigram = if pair_total > 0.0 {
                    hits / pair_total
                } else {
                    0.0
                };
                let score = doc.cues.score(f, intent, doc.length as f64, mean)
                    + f.lex_idf_cov * coverage
                    + f.lex_rare1_hit * flag(rare1)
                    + f.lex_rare2_hit * flag(rare2)
                    + f.lex_bigram_idf * bigram
                    + f.lex_head_tri * doc.trigrams
                    + f.lex_len_factor / (1.0 + 0.08 * (doc.length.max(8) as f64).ln());
                Lexical {
                    score,
                    coverage,
                    rare1,
                }
            })
            .collect()
    }
}

//! View-local lexical ranking. The corpus, graph and evidence checks share a single index space:
//! positions in `ProgramAsked::rows`. Only the boundary with the plan uses row numbers.

mod codes;
mod graph;
mod passage;

use crate::blocks::{NUMBER_AT_MOST, Said, ordered};
use crate::plan::{
    BlockStep, Decision, Leg, Next, Operation, ProgramAsked, Ranked, RowAsked, Span,
};
use crate::shown_more::Links;
use codes::{codes, referenced_codes, required_keys};
use core_pack_api::rows::memory::WordCorpusStats;
use graph::{Graph, LinkIndex, split_link_tokens};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub(crate) struct ScopedLexical {
    bm25_k1: f64,
    bm25_b: f64,
    bm25_floor: f64,
    title_weight: f64,
    title_phrase_weight: f64,
    code_weight: f64,
    doc_id_code_bonus: f64,
    identity_bigram_weight: f64,
    identity_bigram_cap: usize,
    identity_trigram_weight: f64,
    identity_trigram_cap: usize,
    identity_primary_bonus: f64,
    window_terms: usize,
    window_stride: usize,
    heading_terms: usize,
    passage_pair_weight: f64,
    body_code_weight: f64,
    code_range_max: usize,
    link_boost: f64,
    superseded_factor: f64,
    pending_factor: f64,
    pending_kinds: HashSet<String>,
    pending_prefixes: Vec<String>,
    historical_terms: HashSet<String>,
    abstain_enabled: bool,
    abstain_coverage: f64,
    abstain_title_idf: f64,
    abstain_mate_top: usize,
    abstain_bigram_top: usize,
    rows: usize,
    part: usize,
    tokens: u64,
    stop_words: HashSet<String>,
    allow_text_mentions: bool,
    hop_seeds: usize,
    hop_rows: usize,
}

impl ScopedLexical {
    pub(crate) fn of(step: &BlockStep) -> Result<Self, String> {
        let mut said = Said::new(step);
        let words = |s: &str| s.split_whitespace().map(str::to_lowercase).collect();
        let config = Self {
            bm25_k1: said.number("bm25_k1", 0.0..=NUMBER_AT_MOST)?,
            bm25_b: said.number("bm25_b", 0.0..=1.0)?,
            bm25_floor: said.number("bm25_floor", 0.0..=NUMBER_AT_MOST)?,
            title_weight: said.number("title_weight", 0.0..=NUMBER_AT_MOST)?,
            title_phrase_weight: said.number("title_phrase_weight", 0.0..=NUMBER_AT_MOST)?,
            code_weight: said.number("code_weight", 0.0..=NUMBER_AT_MOST)?,
            doc_id_code_bonus: said.number("doc_id_code_bonus", 0.0..=NUMBER_AT_MOST)?,
            identity_bigram_weight: said.number("identity_bigram_weight", 0.0..=NUMBER_AT_MOST)?,
            identity_bigram_cap: said.count("identity_bigram_cap", 0..=255)?,
            identity_trigram_weight: said
                .number("identity_trigram_weight", 0.0..=NUMBER_AT_MOST)?,
            identity_trigram_cap: said.count("identity_trigram_cap", 0..=255)?,
            identity_primary_bonus: said.number("identity_primary_bonus", 0.0..=NUMBER_AT_MOST)?,
            window_terms: said.count("window_terms", 1..=4096)?,
            window_stride: said.count("window_stride", 1..=4096)?,
            heading_terms: said.count("heading_terms", 0..=255)?,
            passage_pair_weight: said.number("passage_pair_weight", 0.0..=NUMBER_AT_MOST)?,
            body_code_weight: said.number("body_code_weight", 0.0..=NUMBER_AT_MOST)?,
            code_range_max: said.count("code_range_max", 0..=64)?,
            link_boost: said.number("link_boost", 0.0..=10.0)?,
            superseded_factor: said.number("superseded_factor", 0.0..=1.0)?,
            pending_factor: said.number("pending_factor", 0.0..=1.0)?,
            pending_kinds: words(said.text("pending_kinds")?),
            pending_prefixes: said
                .text("pending_prefixes")?
                .split('|')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_lowercase)
                .collect(),
            historical_terms: words(said.text("historical_terms")?),
            abstain_enabled: said
                .text("abstain_enabled")?
                .parse()
                .map_err(|_| "abstain_enabled must be true or false")?,
            abstain_coverage: said.number("abstain_coverage", 0.0..=1.0)?,
            abstain_title_idf: said.number("abstain_title_idf", 0.0..=NUMBER_AT_MOST)?,
            abstain_mate_top: said.count("abstain_mate_top", 1..=1000)?,
            abstain_bigram_top: said.count("abstain_bigram_top", 0..=1000)?,
            rows: said.count("rows", 1..=u32::MAX)?,
            part: said.count("part", 0..=u32::MAX)?,
            tokens: said.count("tokens", 0..=u32::MAX)? as u64,
            stop_words: words(said.text("stop_words")?),
            allow_text_mentions: said.optional_bool("allow_text_mentions", true)?,
            hop_seeds: said.optional_count("hop_seeds", 0..=64, 0)?,
            hop_rows: said.optional_count("hop_rows", 0..=200, 0)?,
        };
        said.finish()?;
        Ok(config)
    }

    /// Take offsets before lowercasing: the number of UTF-8 bytes may change.
    /// Reuses a single lowercase buffer across the entire scan to avoid per-token heap allocations.
    fn for_each_token(&self, text: &str, mut f: impl FnMut(usize, &str, usize)) {
        let mut chars = text.char_indices();
        let mut buf = String::new();
        while let Some((from, _)) = chars.find(|(_, c)| c.is_alphanumeric()) {
            let stop = chars.find(|(_, c)| !c.is_alphanumeric());
            let to = stop.map_or(text.len(), |(at, _)| at);
            let slice = &text[from..to];
            buf.clear();
            if slice.is_ascii() {
                buf.push_str(slice);
                buf.make_ascii_lowercase();
            } else if slice.contains('Σ') {
                // Final sigma depends on the surrounding letters, not just this character.
                buf.push_str(&slice.to_lowercase());
            } else {
                for ch in slice.chars() {
                    for lc in ch.to_lowercase() {
                        buf.push(lc);
                    }
                }
            }
            if !self.stop_words.contains(buf.as_str()) {
                f(from, buf.as_str(), to);
            }
        }
    }

}

fn heading(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches('#');
    ((1..=6).contains(&(line.len() - rest.len())) && rest.starts_with(' ')).then(|| rest.trim())
}

struct Document<'a> {
    row: &'a RowAsked,
    id: &'a str,
    qualified_id: &'a str,
    kind: &'a str,
    title: Cow<'a, str>,
    primary: &'a str,
}

impl<'a> Document<'a> {
    fn of(row: &'a RowAsked) -> Self {
        let field = |names: &[&str]| {
            names
                .iter()
                .filter_map(|&name| row.fields.get(name))
                .map(String::as_str)
                .find(|value| !value.trim().is_empty())
        };
        let id = field(&["doc_id", "qualified_id", "id"]).unwrap_or_default();
        let qualified_id = row
            .fields
            .get("qualified_id")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or_default();
        let kind = field(&["doc_kind", "type", "entity_kind"])
            .unwrap_or_else(|| row.kind.as_str().rsplit('.').next().unwrap_or_default());
        let project = field(&["project"]).filter(|_| kind.eq_ignore_ascii_case("project"));
        let title = if let Some(project) = project {
            let world = field(&["world"]).unwrap_or_default();
            Cow::Owned(format!("{project} {kind} {world}"))
        } else if let Some(name) = field(&["title", "label", "name"]) {
            Cow::Borrowed(name)
        } else if let Some(name) = row.text.lines().find_map(heading) {
            Cow::Borrowed(name)
        } else {
            let first = row
                .text
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty());
            Cow::Owned(first.unwrap_or_default().chars().take(160).collect())
        };
        Self {
            row,
            id,
            qualified_id,
            kind,
            title,
            primary: project.unwrap_or(id),
        }
    }

    fn pending(&self, config: &ScopedLexical) -> bool {
        if !config.pending_kinds.contains(&self.kind.to_lowercase()) {
            return false;
        }
        let title = self.title.trim_start_matches('#').trim().to_lowercase();
        config.pending_prefixes.iter().any(|s| title.starts_with(s))
    }
}

/// Query term numbers follow lexicographic order, including for sums over sets of terms and pairs.
pub(crate) struct Query {
    terms: HashMap<String, usize>,
    pairs: HashSet<[usize; 2]>,
    triples: HashSet<[usize; 3]>,
    codes: BTreeSet<String>,
    historical: bool,
}

impl Query {
    fn new(question: &str, config: &ScopedLexical) -> Self {
        let mut words: Vec<String> = Vec::new();
        config.for_each_token(question, |_, word, _| words.push(word.to_owned()));
        let unique: BTreeSet<&String> = words.iter().collect();
        let terms: HashMap<String, usize> = unique.into_iter().cloned().zip(0..).collect();
        let seq: Vec<usize> = words.iter().map(|word| terms[word]).collect();
        let raw = question.split(|c: char| !c.is_alphanumeric());
        let historical = raw
            .map(str::to_lowercase)
            .any(|word| config.historical_terms.contains(&word));
        Self {
            terms,
            pairs: seq.windows(2).map(|w| [w[0], w[1]]).collect(),
            triples: seq.windows(3).map(|w| [w[0], w[1], w[2]]).collect(),
            codes: referenced_codes(question, config.code_range_max),
            historical,
        }
    }

    /// The visible-corpus lookup and the ranker use the same spelling and term order.
    pub(crate) fn ordered_terms(&self) -> Vec<String> {
        let mut words = vec![String::new(); self.terms.len()];
        for (term, &n) in &self.terms {
            words[n] = term.clone();
        }
        words
    }

    /// A non-query token still occupies a position. Removing it would invent adjacent terms.
    fn hits(&self, tokens: &[Option<usize>]) -> Hits {
        let terms = tokens.iter().flatten().copied().collect();
        let pairs = tokens
            .windows(2)
            .filter_map(|w| Some([w[0]?, w[1]?]))
            .filter(|pair| self.pairs.contains(pair))
            .collect();
        Hits { terms, pairs }
    }
}

struct Hits {
    terms: BTreeSet<usize>,
    pairs: BTreeSet<[usize; 2]>,
}

impl Hits {
    fn weight(&self, idf: &[f64]) -> f64 {
        self.terms.iter().map(|&i| idf[i]).sum()
    }

    fn phrases(&self, idf: &[f64]) -> f64 {
        self.pairs.iter().map(|&[a, b]| idf[a] + idf[b]).sum()
    }
}

#[derive(Default)]
struct Counts {
    length: usize,
    frequency: BTreeMap<usize, usize>,
}

struct Corpus {
    rows: Vec<Counts>,
    idf: Vec<f64>,
    passage_idf: Vec<f64>,
    average: f64,
}

impl Corpus {
    fn new(
        docs: &[Document],
        query: &Query,
        config: &ScopedLexical,
        stats: Option<&WordCorpusStats>,
    ) -> Self {
        let mut local_df = vec![0u64; query.terms.len()];
        let mut total = 0;
        let mut rows = Vec::with_capacity(docs.len());
        for doc in docs {
            let mut counts = Counts::default();
            let mut count_word = |_: usize, word: &str, _: usize| {
                counts.length += 1;
                if let Some(&i) = query.terms.get(word) {
                    *counts.frequency.entry(i).or_default() += 1;
                }
            };
            config.for_each_token(&doc.title, &mut count_word);
            config.for_each_token(&doc.row.text, &mut count_word);
            total += counts.length;
            for &i in counts.frequency.keys() {
                local_df[i] += 1;
            }
            rows.push(counts);
        }
        // Lengths are known only for the rows shown, even when IDF sees a wider corpus.
        let average = (total as f64 / (docs.len() as f64).max(1.0)).max(1.0);
        let weight = |n: f64, d: f64| ((n - d + 0.5) / (d + 0.5)).ln_1p();
        // The whole-window passage bonus stays local to the pool. BM25, titles and
        // the choice of which bytes to retain use the visible corpus when available.
        let passage_idf: Vec<_> = local_df
            .iter()
            .map(|&d| weight(docs.len() as f64, d as f64))
            .collect();
        let mut idf = passage_idf.clone();
        if let Some(s) = stats.filter(|s| s.documents >= docs.len() as u64) {
            let n = s.documents as f64;
            for (word, &i) in &query.terms {
                let raw_df = s.term_df.get(word).copied().unwrap_or(0);
                let d = raw_df.max(local_df[i]).min(s.documents) as f64;
                idf[i] = weight(n, d);
            }
        }
        Self {
            rows,
            idf,
            passage_idf,
            average,
        }
    }

    fn bm25(&self, index: usize, config: &ScopedLexical) -> f64 {
        let row = &self.rows[index];
        let (k, b) = (config.bm25_k1, config.bm25_b);
        let norm = k * (1.0 - b + b * row.length as f64 / self.average);
        row.frequency
            .iter()
            .map(|(&i, &count)| {
                let f = count as f64;
                self.idf[i] * (config.bm25_floor + (k + 1.0) * f / (f + norm))
            })
            .sum()
    }
}

#[derive(Default)]
struct Title {
    score: f64,
    rare: bool,
    pair: bool,
}

struct Evidence {
    title: Title,
    fused: f64,
    span: Option<Span>,
}

struct Scorer<'a> {
    config: &'a ScopedLexical,
    query: &'a Query,
    corpus: &'a Corpus,
}

impl Scorer<'_> {
    fn identity(&self, doc: &Document, words: &[Option<usize>], shared: usize) -> f64 {
        if shared == 0 {
            return 0.0;
        }
        let c = self.config;
        let triples: BTreeSet<_> = words
            .windows(3)
            .filter_map(|w| Some([w[0]?, w[1]?, w[2]?]))
            .filter(|triple| self.query.triples.contains(triple))
            .collect();
        let mut bonus = c.identity_bigram_weight * shared.min(c.identity_bigram_cap) as f64
            + c.identity_trigram_weight * triples.len().min(c.identity_trigram_cap) as f64;
        if self.query.terms.contains_key(&doc.kind.to_lowercase()) {
            let mut any_primary = false;
            let mut all_in_query = true;
            c.for_each_token(doc.primary, |_, word, _| {
                any_primary = true;
                if !self.query.terms.contains_key(word) {
                    all_in_query = false;
                }
            });
            if any_primary && all_in_query {
                bonus += c.identity_primary_bonus;
            }
        }
        bonus
    }

    fn title(&self, doc: &Document) -> Title {
        let (c, q, idf) = (self.config, self.query, &self.corpus.idf);
        let name = format!("{} {}", doc.title, doc.id);
        let mut words: Vec<Option<usize>> = Vec::new();
        c.for_each_token(&name, |_, word, _| {
            words.push(q.terms.get(word).copied());
        });
        let hits = q.hits(&words);
        let exact = if q.codes.is_empty() {
            0
        } else {
            codes(&name).intersection(&q.codes).count()
        };
        if hits.terms.is_empty() && exact == 0 {
            return Title::default();
        }
        let mut score = c.title_weight * hits.weight(idf)
            + c.title_phrase_weight * hits.phrases(idf)
            + c.code_weight * exact as f64
            + self.identity(doc, &words, hits.pairs.len());
        if !q.codes.is_empty() && !codes(doc.id).is_disjoint(&q.codes) {
            score += c.doc_id_code_bonus;
        }
        Title {
            score,
            rare: score > 0.0 && hits.terms.iter().any(|&i| idf[i] >= c.abstain_title_idf),
            pair: !hits.pairs.is_empty(),
        }
    }

    fn evidence(&self, i: usize, doc: &Document) -> Evidence {
        let title = self.title(doc);
        let initial = self.corpus.bm25(i, self.config) + title.score;
        let (local, span) = self.passage(&doc.row.text);
        let matches = if self.query.codes.is_empty() {
            0
        } else {
            codes(&doc.row.text).intersection(&self.query.codes).count()
        };
        let passage = local + self.config.body_code_weight * matches as f64;
        Evidence {
            title,
            fused: initial + passage,
            span,
        }
    }

    fn ranked(&self, docs: &[Document], graph: &Graph, evidence: &[Evidence]) -> Vec<(usize, f64)> {
        let mut ranked = Vec::new();
        for (i, doc) in docs.iter().enumerate() {
            // Never read a neighbour's adjusted score or promote a row on links alone.
            let mut score = evidence[i].fused;
            if score <= 0.0 {
                continue;
            }
            let best = graph.recip[i]
                .iter()
                .map(|&j| evidence[j].fused)
                .fold(0.0, f64::max);
            score += self.config.link_boost * best;
            if !self.query.historical {
                if graph.superseded[i] {
                    score *= self.config.superseded_factor;
                }
                if doc.pending(self.config) {
                    score *= self.config.pending_factor;
                }
            }
            if score.is_finite() && score > 0.0 {
                ranked.push((i, score));
            }
        }
        ranked.sort_by(|&(i, a), &(j, b)| {
            b.total_cmp(&a)
                .then_with(|| docs[i].row.n.cmp(&docs[j].row.n))
        });
        ranked.truncate(self.config.rows);
        ranked
    }

    fn supported(&self, ranked: &[(usize, f64)], graph: &Graph, evidence: &[Evidence]) -> bool {
        let Some(&(first, _)) = ranked.first() else {
            return false;
        };
        let count = self.query.terms.len();
        if count == 0 {
            return true;
        }
        let matches = |i: usize| self.corpus.rows[i].frequency.len();
        let support = ranked
            .iter()
            .take(self.config.abstain_mate_top)
            .filter(|(i, _)| graph.recip[first].contains(i))
            .map(|&(i, _)| matches(i))
            .fold(matches(first), usize::max);
        support as f64 >= self.config.abstain_coverage * count as f64
            || evidence[first].title.rare
            || ranked
                .iter()
                .take(self.config.abstain_bigram_top)
                .any(|&(i, _)| evidence[i].title.pair)
    }
}

fn keys_present(question: &str, docs: &[Document], ranked: &[(usize, f64)]) -> bool {
    let mut needed: Vec<_> = required_keys(question)
        .into_iter()
        .map(str::to_ascii_lowercase)
        .collect();
    for &(i, _) in ranked {
        if needed.is_empty() {
            break;
        }
        let doc = &docs[i];
        let visible = format!("{} {} {}", doc.title, doc.row.text, doc.id).to_ascii_lowercase();
        needed.retain(|key| !visible.contains(key));
    }
    needed.is_empty()
}

impl ScopedLexical {
    pub(crate) fn decide_for<'a>(
        &self,
        told: &ProgramAsked,
        links: &[Links],
        visible: impl FnOnce(&Query) -> Option<&'a WordCorpusStats>,
    ) -> Decision {
        if told.question.trim().is_empty() {
            let count = told.rows.len().min(self.rows);
            let rows = told
                .rows
                .iter()
                .take(count)
                .enumerate()
                .map(|(i, row)| Ranked {
                    row: row.n,
                    score: (count - i) as f32,
                    at: None,
                    span: passage::part(&row.text, self.part, 0..row.text.len()),
                });
            return ordered(told, self.tokens, rows.collect());
        }
        let query = Query::new(&told.question, self);
        let stats = visible(&query);
        let docs: Vec<_> = told.rows.iter().map(Document::of).collect();
        let corpus = Corpus::new(&docs, &query, self, stats);
        let scorer = Scorer {
            config: self,
            query: &query,
            corpus: &corpus,
        };
        let evidence: Vec<_> = docs
            .iter()
            .enumerate()
            .map(|(i, doc)| scorer.evidence(i, doc))
            .collect();
        if told.round == 1
            && self.hop_seeds > 0
            && self.hop_rows > 0
            && let Some(hop) = self.round1_hop(&docs, &evidence)
        {
            return hop;
        }
        let graph = Graph::new(&docs, links, self.allow_text_mentions);
        let ranked = scorer.ranked(&docs, &graph, &evidence);
        if self.abstain_enabled
            && (!scorer.supported(&ranked, &graph, &evidence)
                || !keys_present(&told.question, &docs, &ranked))
        {
            return Decision {
                operations: Vec::new(),
                next: Next::Nothing,
            };
        }
        let rows = ranked.into_iter().map(|(i, score)| Ranked {
            row: docs[i].row.n,
            score: score as f32,
            at: None,
            span: evidence[i].span,
        });
        ordered(told, self.tokens, rows.collect())
    }
}

const HOP_LINK_FIELDS: [&str; 4] = ["links", "references", "links_to", "backlinks"];
const HOP_TOKEN_BYTES_AT_MOST: usize = 256;
const HOP_QUESTION_BYTES_AT_MOST: usize = 8192;

fn is_hop_link_id(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= HOP_TOKEN_BYTES_AT_MOST
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'/' | b'-'))
}

fn seed_link_tokens(row: &RowAsked) -> impl Iterator<Item = &str> {
    HOP_LINK_FIELDS
        .into_iter()
        .filter_map(move |field| row.fields.get(field))
        .flat_map(|value| split_link_tokens(value))
        .filter(|raw| is_hop_link_id(raw))
}

fn round1_order(docs: &[Document], evidence: &[Evidence], top_seeds: &[usize]) -> Vec<Ranked> {
    let mut in_top = vec![false; docs.len()];
    let mut order = Vec::with_capacity(docs.len());
    for &i in top_seeds {
        in_top[i] = true;
        order.push(Ranked {
            row: docs[i].row.n,
            score: evidence[i].fused as f32,
            at: None,
            span: None,
        });
    }
    for (i, doc) in docs.iter().enumerate() {
        if !in_top[i] {
            order.push(Ranked {
                row: doc.row.n,
                score: 0.0,
                at: None,
                span: None,
            });
        }
    }
    order
}

fn hop_legs(hop_rows: u32, missing_link_ids: Vec<String>) -> Vec<Leg> {
    let mut legs = vec![
        Leg {
            read: crate::arms::SOURCES,
            named: "s".into(),
            rows: Some(hop_rows),
            ..Leg::from(crate::arms::SOURCES)
        },
        Leg {
            read: crate::arms::WALK,
            named: "g".into(),
            rows: Some(hop_rows),
            with: BTreeMap::from([("links".into(), "1".into())]),
            ..Leg::from(crate::arms::WALK)
        },
    ];
    if !missing_link_ids.is_empty() {
        legs.push(Leg {
            read: crate::arms::WORDS,
            named: "h".into(),
            question: Some(missing_link_ids.join(" ")),
            rows: Some(hop_rows),
            ..Leg::from(crate::arms::WORDS)
        });
    }
    legs
}

impl ScopedLexical {
    fn missing_link_ids(&self, docs: &[Document], top_seeds: &[usize]) -> Vec<String> {
        let has_links = top_seeds.iter().any(|&i| {
            HOP_LINK_FIELDS
                .iter()
                .any(|field| docs[i].row.fields.contains_key(*field))
        });
        if !has_links {
            return Vec::new();
        }
        let index = LinkIndex::new(docs);
        let mut missing = Vec::new();
        let mut seen = BTreeSet::new();
        let mut joined_bytes = 0usize;
        let candidates = top_seeds.iter().flat_map(|&i| {
            let row = docs[i].row;
            seed_link_tokens(row).map(move |raw| (row.place, raw))
        });
        for (place, raw) in candidates {
            let tok = raw.to_ascii_lowercase();
            if !index.resolve(place, &tok).is_empty() || !seen.insert(tok) {
                continue;
            }
            let added = raw.len() + usize::from(!missing.is_empty());
            if joined_bytes + added > HOP_QUESTION_BYTES_AT_MOST {
                break;
            }
            joined_bytes += added;
            missing.push(raw.to_owned());
            if missing.len() == self.hop_rows {
                break;
            }
        }
        missing
    }

    fn round1_hop(&self, docs: &[Document], evidence: &[Evidence]) -> Option<Decision> {
        let mut top_seeds: Vec<usize> = evidence
            .iter()
            .enumerate()
            .filter_map(|(i, ev)| (ev.fused.is_finite() && ev.fused > 0.0).then_some(i))
            .collect();
        if top_seeds.is_empty() {
            return None;
        }
        top_seeds.sort_by(|&i, &j| {
            evidence[j]
                .fused
                .total_cmp(&evidence[i].fused)
                .then_with(|| docs[i].row.n.cmp(&docs[j].row.n))
        });
        top_seeds.truncate(self.hop_seeds);

        let missing = self.missing_link_ids(docs, &top_seeds);
        let order = round1_order(docs, evidence, &top_seeds);
        let legs = hop_legs(self.hop_rows as u32, missing);
        Some(Decision {
            operations: vec![Operation::Order { rows: order }],
            next: Next::Again { gather: Some(legs) },
        })
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;
    use crate::plan::{Process, shipped};
    use core_pack_api::base::{Id, Purpose};
    use core_pack_api::rows::scope::Place;

    fn step(name: &str) -> BlockStep {
        let Process::Block(block) = &shipped(name).unwrap().rounds[0].process else {
            panic!("a block")
        };
        block.clone()
    }

    #[test]
    fn scoped_lexical_parses_v1_and_v2_optional_defaults() {
        let parsed = |name| {
            let c = ScopedLexical::of(&step(name)).unwrap();
            (c.allow_text_mentions, c.hop_seeds, c.hop_rows)
        };
        assert_eq!(parsed("scoped_lexical_v1"), (true, 0, 0));
        assert_eq!(parsed("scoped_lexical_v2"), (false, 15, 60));
    }

    #[test]
    fn scoped_lexical_corpus_idf_uses_visible_stats_over_shown_lengths() {
        let config = ScopedLexical::of(&step("scoped_lexical_v1")).unwrap();
        let place = Place::whole_world(Id::of(Purpose::new("recall.block_test"), &[b"here"]));
        let mut rows: Vec<RowAsked> = (0..)
            .zip(["blue", "green", "red"])
            .map(|(n, text)| RowAsked {
                n,
                kind: core_memory::shapes::KIND_RECORD,
                place,
                text: text.into(),
                fields: Default::default(),
                occurred: None,
                learned: 0,
                legs: Default::default(),
            })
            .collect();
        rows[0].fields.insert("title".into(), "Cobalt".into());
        let docs: Vec<_> = rows.iter().map(Document::of).collect();
        let query = Query::new("cobalt silver copper zinc nickel", &config);
        let i = query.terms["cobalt"];
        let stats = WordCorpusStats {
            documents: 100,
            term_df: [("cobalt".into(), 1)].into(),
        };
        let local = Corpus::new(&docs, &query, &config, None);
        let visible = Corpus::new(&docs, &query, &config, Some(&stats));
        assert_eq!(visible.average, 2.0);
        assert_eq!(visible.idf[i], (99.5_f64 / 1.5).ln_1p());
        assert!(local.idf[i] < 3.0 && visible.idf[i] >= 3.0);
    }
}

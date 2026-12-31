//! The BLOCKS the pack ships: logic that is written once, under a name, and that any plan may call
//! ([`crate::plan::Process::Block`]) in place of a program of its own. A block is told what a program is told and ends by a
//! decision as one does. It is values in, values out: it calls no read, looks at no clock and uses no fuel. All it goes by
//! stands in the `values` of the plan, where whoever owns the plan reads and changes it; the code names no plan and holds
//! none of these numbers and words.
//!
//! [`TERMS`] takes the question apart into terms, in scripts without spaces too, scores each row by them and by the places
//! its legs gave it, and says of a long row which part to serve. Its values, each of which a plan says:
//!
//! - `terms`: the most terms of the question that count: its words, but for the stop words `stop_ascii` (of ASCII letters)
//!   and `stop_other` (any other), and its runs of katakana and of Han.
//! - `names`, `trigrams`: the most names and numbers of the question that count, and the most of its runs of three
//!   characters, taken evenly over it.
//! - `bm25_k1`, `bm25_b`: the two numbers of BM25, by which the terms a row holds are scored.
//! - `ranks`, `rank_from`: a row counts `weight / (rank_from + place)` for its place, from 0, in each order named here as
//!   `name=weight`: `terms` is the one by BM25, and any other name a leg, whose own scores order its rows.
//! - `weight_ranks`, `weight_terms`, `weight_coverage`, `weight_pairs`, `weight_names`, `weight_trigrams`: what counts for
//!   how much in the score: the sum of those places, BM25, and the share the row holds of the question's terms by how rare
//!   they are, of its pairs of terms side by side, of its names, and of its trigrams near the row's start.
//! - `length_power`: the score is divided by the row's length in tokens to this power.
//! - `rows`: the most rows that are given a place.
//! - `part`, `part_before`: of a longer row that holds a term only so many characters are served, those that hold the most
//!   of the terms; so many of them stand before the first of these.
//! - `tokens`: the reader's budget where the caller of the ask says none.
//!
//! For a question that holds a letter of Han or kana the values `terms_cjk`, `rows_cjk`, `part_cjk` and `part_before_cjk`
//! stand in the place of the four without that ending, and a row is read as it is written; for any other without regard to
//! case. Characters are UTF-16 units, as JavaScript counts them, so that a block and a program told the same find the same.

use crate::plan::{BlockStep, Decision, Next, Operation, ProgramAsked, Ranked, RowAsked, Span};
use crate::program_synth_v4::ProgramSynthV4;
use crate::scoped_lexical::ScopedLexical;
use crate::shown_more::Links;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::WordCorpusStats;
use std::collections::{BTreeMap, HashSet};
use std::ops::RangeInclusive;

/// The block that ranks the rows by the terms of the question.
pub const TERMS: Name = Name::new("recall.block.terms");

/// Lexical evidence, passages and reciprocal links within just the rows shown.
pub const SCOPED_LEXICAL: Name = Name::new("recall.block.scoped_lexical");

/// Agreement across active legs, with optional expansion and session coverage.
pub const PROGRAM_SYNTH_V4: Name = Name::new("recall.block.program_synth_v4");

/// Whether a step calls a block that is shipped and says each value of it as it is read, and no other. `Err`: why not.
pub fn check(step: &BlockStep) -> Result<(), String> {
    if step.name == SCOPED_LEXICAL {
        ScopedLexical::of(step).map(drop)
    } else if step.name == PROGRAM_SYNTH_V4 {
        ProgramSynthV4::of(step).map(drop)
    } else {
        Terms::of(step).map(drop)
    }
}

/// What the block of a step decides of the rows it is shown. `Err`: the step does not hold together ([`check`]).
pub fn decide(step: &BlockStep, told: &ProgramAsked) -> Result<Decision, String> {
    decide_with_links(step, told, &[])
}

pub(crate) fn decide_with_links(
    step: &BlockStep,
    told: &ProgramAsked,
    links: &[Links],
) -> Result<Decision, String> {
    if step.name == SCOPED_LEXICAL {
        Ok(ScopedLexical::of(step)?.decide(told, links))
    } else if step.name == PROGRAM_SYNTH_V4 {
        Ok(ProgramSynthV4::of(step)?.decide(told))
    } else {
        Ok(Terms::of(step)?.decide(told))
    }
}

pub(crate) fn decide_scoped_lexical(
    step: &BlockStep,
    told: &ProgramAsked,
    links: &[Links],
    stats: Option<&WordCorpusStats>,
) -> Result<Decision, String> {
    Ok(ScopedLexical::of(step)?.decide_with_stats(told, links, stats))
}

/// Blocks leave the final token budget to the pack, after choosing a row order.
pub(crate) fn ordered(told: &ProgramAsked, tokens: u64, rows: Vec<Ranked>) -> Decision {
    let cut = Operation::Cut {
        rows: Some(rows.len() as u32),
    };
    let said = told.reader_tokens.filter(|tokens| *tokens > 0);
    let tokens = Some(said.map_or(tokens, u64::from));
    let operations = if rows.is_empty() {
        vec![cut]
    } else {
        vec![Operation::Order { rows }, Operation::Pack { tokens }, cut]
    };
    Decision {
        operations,
        next: Next::Return,
    }
}

/// What a row is scored by, in the order the score adds it up. The value `weight_<name>` says what each counts for.
const SIGNALS: [&str; 6] = ["ranks", "terms", "coverage", "pairs", "names", "trigrams"];

/// What `ranks` calls the order by BM25.
const BY_TERMS: &str = "terms";

/// No number of a plan is larger, so that no score is past what a reply can say.
pub(crate) const NUMBER_AT_MOST: f64 = 1e6;
/// The most strings of one sort a question is taken apart into.
const STRINGS_AT_MOST: u32 = 255;

/// The characters of a word and of a token, by which the length of a row is told, and the tokens the shortest row counts as.
const OF_A_WORD: f64 = 5.5;
const OF_A_TOKEN: f64 = 4.0;
const TOKENS_AT_LEAST: f64 = 16.0;

/// A term counts for as many of the times it stands in a row, none over another, and no more.
const TIMES_AT_MOST: usize = 3;
/// How far from the start of a row its trigrams count, and how much of that the share of them is taken over.
const HEAD: usize = 512;
const HEAD_COUNTED: usize = 256;

/// The signs that hold a word together; none begins with one.
const JOINS: [char; 3] = ['\'', '_', '-'];
/// The bytes of a letter of Han or of kana in UTF-8, every one of those below.
const CJK_BYTES: usize = 3;

fn is_hiragana(letter: char) -> bool {
    matches!(letter, '\u{3040}'..='\u{309F}')
}

fn is_katakana(letter: char) -> bool {
    matches!(letter, '\u{30A0}'..='\u{30FF}')
}

fn is_han(letter: char) -> bool {
    matches!(letter, '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}')
}

fn is_cjk(letter: char) -> bool {
    is_hiragana(letter) || is_katakana(letter) || is_han(letter)
}

/// A letter past ASCII of a script that sets words apart: Latin, Greek and Cyrillic, Hebrew and Arabic, Devanagari, Hangul.
fn is_letter_past_ascii(letter: char) -> bool {
    matches!(letter, '\u{C0}'..='\u{24F}' | '\u{370}'..='\u{52F}' | '\u{590}'..='\u{6FF}')
        || matches!(letter, '\u{900}'..='\u{97F}' | '\u{AC00}'..='\u{D7AF}')
}

fn is_capital(letter: char) -> bool {
    matches!(letter, 'A'..='Z' | '\u{C0}'..='\u{DE}' | '\u{410}'..='\u{42F}')
}

/// A character of a word of ASCII letters.
fn is_of_a_word(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || letter == '_'
}

/// White space as JavaScript tells it.
fn is_space(letter: char) -> bool {
    letter == '\u{FEFF}' || letter.is_whitespace() && letter != '\u{85}'
}

/// The values of a plan that calls [`TERMS`], read. Of two the second is for a question with a letter of Han or kana.
struct Terms<'a> {
    terms: [usize; 2],
    stop_ascii: HashSet<&'a str>,
    stop_other: HashSet<&'a str>,
    names: usize,
    trigrams: usize,
    bm25_k1: f64,
    bm25_b: f64,
    ranks: Vec<(&'a str, f64)>,
    rank_from: f64,
    weights: [f64; SIGNALS.len()],
    length_power: f64,
    rows: [usize; 2],
    part: [usize; 2],
    part_before: [usize; 2],
    tokens: u64,
}

fn parse_count(name: &str, text: &str, within: RangeInclusive<u32>) -> Result<usize, String> {
    let count = text.parse::<u32>().ok();
    let count = count.filter(|count| within.contains(count));
    let count = count.and_then(|count| usize::try_from(count).ok());
    count.ok_or_else(|| {
        let (from, to) = (within.start(), within.end());
        format!("{name} is a whole number from {from} to {to}, not {text:?}")
    })
}

/// The values a plan says, each taken out as it is read: one that is left is none of the block's.
pub(crate) struct Said<'a> {
    block: &'a Name,
    values: BTreeMap<&'a str, &'a str>,
}

impl<'a> Said<'a> {
    pub(crate) fn new(step: &'a BlockStep) -> Self {
        Self {
            block: &step.name,
            values: step.values.iter().map(|(k, v)| (&**k, &**v)).collect(),
        }
    }

    pub(crate) fn finish(self) -> Result<(), String> {
        match self.values.keys().next() {
            None => Ok(()),
            Some(unknown) => Err(format!(
                "the block {} knows no value {unknown:?}",
                self.block
            )),
        }
    }

    pub(crate) fn text(&mut self, name: &str) -> Result<&'a str, String> {
        self.values.remove(name).ok_or_else(|| {
            let block = self.block;
            format!("the block {block} goes by a value {name}, and the plan says none")
        })
    }

    pub(crate) fn optional_text(&mut self, name: &str) -> Option<&'a str> {
        self.values.remove(name)
    }

    fn words(&mut self, name: &str) -> Result<HashSet<&'a str>, String> {
        Ok(self.text(name)?.split_whitespace().collect())
    }

    pub(crate) fn number(
        &mut self,
        name: &str,
        within: RangeInclusive<f64>,
    ) -> Result<f64, String> {
        let text = self.text(name)?;
        let number = text.parse::<f64>().ok();
        let number = number.filter(|number| within.contains(number));
        number.ok_or_else(|| {
            let (from, to) = (within.start(), within.end());
            format!("{name} is a number from {from} to {to}, not {text:?}")
        })
    }

    pub(crate) fn count(
        &mut self,
        name: &str,
        within: RangeInclusive<u32>,
    ) -> Result<usize, String> {
        let text = self.text(name)?;
        parse_count(name, text, within)
    }

    pub(crate) fn optional_count(
        &mut self,
        name: &str,
        within: RangeInclusive<u32>,
        default: usize,
    ) -> Result<usize, String> {
        match self.values.remove(name) {
            None => Ok(default),
            Some(text) => parse_count(name, text, within),
        }
    }

    pub(crate) fn optional_bool(&mut self, name: &str, default: bool) -> Result<bool, String> {
        match self.values.remove(name) {
            None => Ok(default),
            Some(text) => text
                .parse()
                .map_err(|_| format!("{name} must be true or false, not {text:?}")),
        }
    }

    /// The count of this name and the one that stands in its place for Han and kana.
    fn two(&mut self, name: &str, within: RangeInclusive<u32>) -> Result<[usize; 2], String> {
        let cjk = format!("{name}_cjk");
        Ok([self.count(name, within.clone())?, self.count(&cjk, within)?])
    }

    /// Names, each with its weight.
    fn weights(&mut self, name: &str) -> Result<Vec<(&'a str, f64)>, String> {
        let text = self.text(name)?;
        let weights = text.split_whitespace().map(|one| {
            let (of, weight) = one.rsplit_once('=')?;
            let weight = weight.parse::<f64>().ok()?;
            (0.0..=NUMBER_AT_MOST)
                .contains(&weight)
                .then_some((of, weight))
        });
        let weights = weights.collect::<Option<_>>();
        weights.ok_or_else(|| {
            format!("{name} is names, each with a weight up to {NUMBER_AT_MOST} (a=1 b=0.5), not {text:?}")
        })
    }
}

impl<'a> Terms<'a> {
    fn of(step: &'a BlockStep) -> Result<Terms<'a>, String> {
        if step.name != TERMS {
            let name = &step.name;
            return Err(format!(
                "no block is shipped under the name {name}: {TERMS}, {SCOPED_LEXICAL} and {PROGRAM_SYNTH_V4} are"
            ));
        }
        let mut said = Said::new(step);
        let (any, number) = (0..=u32::MAX, 0.0..=NUMBER_AT_MOST);
        let strings = 0..=STRINGS_AT_MOST;
        let mut weights = [0.0; SIGNALS.len()];
        for (weight, signal) in weights.iter_mut().zip(SIGNALS) {
            *weight = said.number(&format!("weight_{signal}"), number.clone())?;
        }
        let terms = Terms {
            terms: said.two("terms", strings.clone())?,
            stop_ascii: said.words("stop_ascii")?,
            stop_other: said.words("stop_other")?,
            names: said.count("names", strings.clone())?,
            trigrams: said.count("trigrams", strings)?,
            bm25_k1: said.number("bm25_k1", number.clone())?,
            bm25_b: said.number("bm25_b", 0.0..=1.0)?,
            ranks: said.weights("ranks")?,
            rank_from: said.number("rank_from", 1.0..=NUMBER_AT_MOST)?,
            weights,
            length_power: said.number("length_power", number)?,
            rows: said.two("rows", 1..=u32::MAX)?,
            part: said.two("part", any.clone())?,
            part_before: said.two("part_before", any.clone())?,
            tokens: said.count("tokens", any)? as u64,
        };
        said.finish()?;
        Ok(terms)
    }

    fn decide(&self, told: &ProgramAsked) -> Decision {
        let sought = self.sought(&told.question);
        let mut scratch = Scratch::default();
        // Each row keeps only the term positions. A question with no terms still scores names and legs.
        let width = sought.of_each[0].max(1);
        let mut positions = vec![Stands::default(); told.rows.len() * width];
        let held: Vec<_> = told
            .rows
            .iter()
            .zip(positions.chunks_mut(width))
            .map(|(row, slot)| Held::of(&row.text, &sought, &mut scratch, slot))
            .collect();
        let rarity = rarity_of(&held, sought.of_each[0]);
        let scores = self.scores(&told.rows, &held, &rarity);
        let mut order = best_first(&scores);
        order.truncate(self.rows[usize::from(sought.cjk)]);
        let placed = order.into_iter().map(|at| Ranked {
            row: told.rows[at].n,
            score: scores[at] as f32,
            at: None,
            span: self.part_of(&told.rows[at].text, &held[at], &rarity, sought.cjk),
        });
        ordered(told, self.tokens, placed.collect())
    }

    /// The question taken apart. One in Han or kana has no spaces, so neither pairs of its terms nor its trigrams tell
    /// anything of it, and it names nothing by a capital.
    fn sought(&self, question: &str) -> Sought {
        let cjk = question.contains(is_cjk);
        let past_ascii = cjk || question.contains(is_letter_past_ascii);
        let asked = if cjk && !question.contains(is_capital) {
            question.to_owned()
        } else {
            question.to_lowercase()
        };
        let terms = self.terms_of(question, &asked, past_ascii);
        let (mut pairs, mut names, mut trigrams) = (Vec::new(), Vec::new(), Vec::new());
        if !cjk {
            pairs.extend(terms.windows(2).map(|two| units(&two.join(" "))));
            let named = names_of(question, past_ascii).into_iter();
            let named = named.map(str::to_lowercase).filter(|name| {
                let stops = [&self.stop_ascii, &self.stop_other];
                name.chars().nth(1).is_some() && !stops.iter().any(|stops| stops.contains(&**name))
            });
            keep(&mut names, self.names, named.map(|name| units(&name)));
            let words = asked.split(is_space).filter(|word| !word.is_empty());
            let spaced = units(&words.collect::<Vec<_>>().join(" "));
            let step = spaced.len().saturating_sub(2) / self.trigrams.max(1);
            let threes = spaced.windows(3).step_by(step.max(1));
            keep(&mut trigrams, self.trigrams, threes.map(<[u16]>::to_vec));
        }
        let terms = terms.into_iter().map(units).collect();
        Sought::new(cjk, [terms, pairs, names, trigrams])
    }
}

impl Terms<'_> {
    /// The terms of the question, each once: its words, its runs of katakana and what its runs of Han are taken for; and
    /// behind them what tells little, a letter of Han by itself and, where the terms are few, a run of hiragana.
    fn terms_of<'q>(&self, question: &'q str, asked: &'q str, past_ascii: bool) -> Vec<&'q str> {
        let most = self.terms[usize::from(question.contains(is_cjk))];
        let runs = |of: fn(char) -> bool, least: usize| {
            let runs = question.split(move |letter| !of(letter));
            runs.filter(move |run| run.len() >= least * CJK_BYTES)
        };
        let mut terms = Vec::new();
        keep(&mut terms, most, self.words_of(asked, past_ascii));
        keep(&mut terms, most, runs(is_katakana, 2));
        keep(&mut terms, most, runs(is_han, 2).flat_map(terms_of_han));
        let few = terms.len() < 3;
        keep(
            &mut terms,
            most,
            runs(is_han, 1).filter(|run| run.len() == CJK_BYTES),
        );
        if few {
            let hiragana = runs(is_hiragana, 3).filter(|run| !self.stop_other.contains(*run));
            keep(&mut terms, most, hiragana);
        }
        terms
    }

    /// The words of a question in lower case that are no stop word: of ASCII letters those of three characters and more,
    /// of others those of two.
    fn words_of<'q>(&self, asked: &'q str, past_ascii: bool) -> impl Iterator<Item = &'q str> {
        let of_a_word = move |letter: char| {
            let past_ascii = past_ascii && is_letter_past_ascii(letter);
            matches!(letter, 'a'..='z' | '0'..='9') || past_ascii || JOINS.contains(&letter)
        };
        let words = asked.split(move |letter| !of_a_word(letter));
        let words = words.map(|word| word.trim_start_matches(JOINS));
        words.filter(move |word| {
            if word.is_ascii() {
                word.len() >= 3 && !self.stop_ascii.contains(*word)
            } else {
                word.chars().nth(1).is_some() && !self.stop_other.contains(*word)
            }
        })
    }

    /// The score of each row.
    fn scores(&self, rows: &[RowAsked], held: &[Held], rarity: &[f64]) -> Vec<f64> {
        let words: f64 = held.iter().map(|row| row.words).sum();
        let mean = (words / held.len().max(1) as f64).max(1.0);
        let of_terms = held.iter().map(|row| self.bm25(row, rarity, mean));
        let (bm25, coverage): (Vec<f64>, Vec<f64>) = of_terms.unzip();
        let ranks = self.ranks_of(rows, &bm25);
        let all = 1.0 / rarity.iter().sum::<f64>().max(1e-6);
        let score = |(n, row): (usize, &Held)| {
            let share = coverage[n] * all;
            let signals = [ranks[n], bm25[n], share, row.pairs, row.names, row.trigrams];
            let weighed = self.weights.iter().zip(signals);
            let score: f64 = weighed.map(|(weight, signal)| weight * signal).sum();
            let tokens = (row.characters as f64 / OF_A_TOKEN).max(TOKENS_AT_LEAST);
            score * (1.0 / tokens.powf(self.length_power))
        };
        held.iter().enumerate().map(score).collect()
    }

    /// The BM25 score of a row by the terms it holds, and the sum of how rare these are.
    fn bm25(&self, row: &Held, rarity: &[f64], mean: f64) -> (f64, f64) {
        let of_length = (1.0 - self.bm25_b) + (self.bm25_b * row.words) / mean;
        let of_length = self.bm25_k1 * of_length;
        let (mut score, mut covered) = (0.0, 0.0);
        for (term, rare) in row
            .terms
            .iter()
            .zip(rarity)
            .filter(|(term, _)| term.times > 0)
        {
            let times = term.times as f64;
            covered += rare;
            score += (rare * (times * (self.bm25_k1 + 1.0))) / (times + of_length);
        }
        (score, covered)
    }

    /// What the places of each row in the orders named count for. One that an order does not score has no place in it.
    fn ranks_of(&self, rows: &[RowAsked], bm25: &[f64]) -> Vec<f64> {
        let mut ranks = vec![0.0; rows.len()];
        for (order, weight) in &self.ranks {
            let of_leg = |row: &RowAsked| {
                let found = row.legs.get(*order);
                found.map_or(0.0, |found| f64::from(found.score))
            };
            let scores = match *order {
                BY_TERMS => bm25.to_vec(),
                _ => rows.iter().map(of_leg).collect(),
            };
            for (place, row) in best_first(&scores).into_iter().enumerate() {
                if scores[row] > 0.0 {
                    ranks[row] += weight / (self.rank_from + place as f64);
                }
            }
        }
        ranks
    }

    /// The part to serve of a row longer than one: of those that begin so far before one of its terms, the first that
    /// holds the most of them by how rare they are. `None`: the row is no longer, or holds no term.
    fn part_of(&self, text: &str, row: &Held, rarity: &[f64], cjk: bool) -> Option<Span> {
        let at = usize::from(cjk);
        let (most, before) = (self.part[at], self.part_before[at]);
        let last = row
            .characters
            .checked_sub(most)
            .filter(|last| most > 0 && *last > 0)?;
        let holds = || {
            row.terms
                .iter()
                .zip(rarity)
                .filter(|(term, _)| term.times > 0)
        };
        let mut best = (0.0, None);
        for (term, _) in holds() {
            let from = term.first.saturating_sub(before).min(last);
            let part = from..from + most;
            let within = holds().filter(|(term, _)| part.contains(&term.first));
            let weighs: f64 = within.map(|(_, rare)| rare).sum();
            if weighs > best.0 {
                best = (weighs, Some(from));
            }
        }
        let from = best.1?;
        let (from, to) = (byte_at(text, from)?, byte_at(text, from + most)?);
        (to > from).then_some(Span { from, to })
    }
}

/// Adds to `kept` each of `more` that is not among it yet, until there are `most`.
fn keep<T: PartialEq>(kept: &mut Vec<T>, most: usize, more: impl IntoIterator<Item = T>) {
    for one in more {
        if kept.len() < most && !kept.contains(&one) {
            kept.push(one);
        }
    }
}

/// The places of the scores, the best first; of two that are alike the one before.
fn best_first(scores: &[f64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..scores.len()).collect();
    order.sort_by(|one, other| scores[*other].total_cmp(&scores[*one]));
    order
}

/// What a run of Han is taken for: a word where it has two to five letters, and from four on each two of them besides.
fn terms_of_han(run: &str) -> impl Iterator<Item = &str> {
    let letters = run.len() / CJK_BYTES;
    let whole = (2..=5).contains(&letters).then_some(run);
    let twos = if letters < 4 { 0 } else { letters / 2 };
    let two = 2 * CJK_BYTES;
    let twos = (0..twos).map(move |n| &run[n * two..(n + 1) * two]);
    whole.into_iter().chain(twos)
}

/// The names and the numbers of a question, in its order. Where all its letters are ASCII's each stands apart from the
/// word before it and the one after.
fn names_of(question: &str, past_ascii: bool) -> Vec<&str> {
    let mut names = Vec::new();
    let (mut rest, mut before) = (question, None);
    while let Some(first) = rest.chars().next() {
        let apart = past_ascii || !before.is_some_and(is_of_a_word);
        let name = apart.then(|| name_at(rest, past_ascii)).flatten();
        names.extend(name);
        let (taken, left) = rest.split_at(name.map_or(first.len_utf8(), str::len));
        (rest, before) = (left, taken.chars().next_back());
    }
    names
}

/// The name or the number a text begins with: a capital with two characters more, or digits with their fraction and their
/// percent sign.
fn name_at(text: &str, past_ascii: bool) -> Option<&str> {
    let of_a_name = |letter: char| match letter {
        '-' | '\u{C0}'..='\u{24F}' | '\u{410}'..='\u{44F}' => true,
        '\'' => past_ascii,
        _ => is_of_a_word(letter),
    };
    if text.starts_with(is_capital) {
        let end = text.find(|letter| !of_a_name(letter)).unwrap_or(text.len());
        let name = &text[..end];
        let name = if past_ascii {
            name
        } else {
            name.trim_end_matches('-')
        };
        return name.chars().nth(2).map(|_| name);
    }
    let digits = |text: &str| {
        let end = text.find(|letter: char| !letter.is_ascii_digit());
        end.unwrap_or(text.len())
    };
    let whole = Some(digits(text)).filter(|digits| *digits > 0)?;
    let fraction = text[whole..].strip_prefix('.').map_or(0, digits);
    let number = if fraction > 0 {
        whole + 1 + fraction
    } else {
        whole
    };
    let percent = number + usize::from(text[number..].starts_with('%'));
    let ends_apart = |end: &usize| {
        let (number, after) = text.split_at(*end);
        past_ascii || number.ends_with(is_of_a_word) != after.starts_with(is_of_a_word)
    };
    let end = [percent, number, whole].into_iter().find(ends_apart)?;
    Some(&text[..end])
}

/// The byte of a text its character at this place begins at, in UTF-16 units; of one that takes two units, for both.
fn byte_at(text: &str, unit: usize) -> Option<u32> {
    let mut units = 0;
    let mut letters = text.char_indices();
    let at = letters.find(|(_, letter)| {
        units += letter.len_utf16();
        units > unit
    });
    u32::try_from(at.map_or(text.len(), |(at, _)| at)).ok()
}

/// A text as JavaScript counts it.
fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// How rare each of so many terms is among the rows, as BM25 has it.
fn rarity_of(rows: &[Held], terms: usize) -> Vec<f64> {
    let all = rows.len() as f64;
    let rare = |term: usize| {
        let hold = rows.iter().filter(|row| row.terms[term].times > 0).count() as f64;
        ((all - hold + 0.5) / (hold + 0.5) + 1.0).ln()
    };
    (0..terms).map(rare).collect()
}

/// What the rows are read for, in UTF-16 units.
struct Sought {
    /// The question holds a letter of Han or kana.
    cjk: bool,
    /// The terms, then their pairs, the names and the trigrams, and how many there are of each.
    strings: Vec<Vec<u16>>,
    of_each: [usize; 4],
    /// The strings that begin with a unit, by the lower byte of that unit.
    by_unit: Vec<Vec<usize>>,
}

/// Where a string stands first in a text, and how many times, none over another.
#[derive(Clone, Copy, Default)]
struct Stands {
    first: usize,
    times: usize,
    /// Where the last of these times ends.
    end: usize,
}

impl Sought {
    fn new(cjk: bool, strings: [Vec<Vec<u16>>; 4]) -> Sought {
        let of_each = strings.each_ref().map(Vec::len);
        let strings: Vec<Vec<u16>> = strings.into_iter().flatten().collect();
        let mut by_unit = vec![Vec::new(); 1 << u8::BITS];
        for (n, string) in strings.iter().enumerate() {
            by_unit[usize::from(string[0] & 0xFF)].push(n);
        }
        Sought {
            cjk,
            strings,
            of_each,
            by_unit,
        }
    }

    /// Where each string stands in a text. It is read once for all of them.
    fn stand_in(&self, text: &[u16], stands: &mut Vec<Stands>) {
        stands.clear();
        stands.resize(self.strings.len(), Stands::default());
        for (at, unit) in text.iter().enumerate() {
            for n in &self.by_unit[usize::from(unit & 0xFF)] {
                let (string, so_far) = (&self.strings[*n], &mut stands[*n]);
                let counts = so_far.times < TIMES_AT_MOST && at >= so_far.end;
                if counts && text[at..].starts_with(string) {
                    if so_far.times == 0 {
                        so_far.first = at;
                    }
                    so_far.times += 1;
                    so_far.end = at + string.len();
                }
            }
        }
    }
}

/// Only term positions outlive a row. Reuse the text and the pair/name/trigram counters.
#[derive(Default)]
struct Scratch {
    read: Vec<u16>,
    stands: Vec<Stands>,
}

/// Put the first hits back in the row's UTF-16 coordinates when lowercasing grew it.
/// Keep the search itself on the whole lowercased string (case can depend on context).
fn original_positions(text: &str, terms: &mut [Stands]) {
    let mut hits: Vec<_> = terms.iter_mut().filter(|term| term.times > 0).collect();
    hits.sort_unstable_by_key(|term| term.first);
    let mut hits = hits.into_iter().peekable();
    let (mut original, mut lower) = (0, 0);
    for letter in text.chars() {
        lower += letter.to_lowercase().map(char::len_utf16).sum::<usize>();
        while let Some(hit) = hits.next_if(|hit| hit.first < lower) {
            hit.first = original;
        }
        if hits.peek().is_none() {
            break;
        }
        original += letter.len_utf16();
    }
}

/// What a row holds of what is sought.
struct Held<'a> {
    characters: usize,
    /// Its length in words, as BM25 counts it.
    words: f64,
    terms: &'a [Stands],
    pairs: f64,
    names: f64,
    trigrams: f64,
}

impl<'a> Held<'a> {
    fn of(text: &str, sought: &Sought, scratch: &mut Scratch, slot: &'a mut [Stands]) -> Self {
        let Scratch { read, stands } = scratch;
        read.clear();
        let characters = if sought.cjk {
            read.extend(text.encode_utf16());
            read.len()
        } else if text.is_ascii() {
            read.extend(text.bytes().map(|b| u16::from(b.to_ascii_lowercase())));
            text.len()
        } else {
            // Lowercase the whole string (contextual sigma); spans still refer to the original.
            read.extend(text.to_lowercase().encode_utf16());
            text.encode_utf16().count()
        };
        sought.stand_in(read, stands);
        let [of_terms, of_pairs, of_names, _] = sought.of_each;
        let (terms, other) = stands.split_at_mut(of_terms);
        let (pairs, other) = other.split_at(of_pairs);
        let (names, trigrams) = other.split_at(of_names);
        let kept = &mut slot[..of_terms];
        kept.copy_from_slice(terms);
        if read.len() != characters {
            original_positions(text, kept);
        }
        let count = |of: &[Stands], end: usize| {
            let held = of.iter().filter(|one| one.times > 0 && one.first < end);
            held.count() as f64
        };
        let share = |of: &[Stands]| count(of, read.len()) / of.len().max(1) as f64;
        let near = trigrams.len() * read.len().clamp(1, HEAD_COUNTED);
        Held {
            characters,
            words: (characters as f64 / OF_A_WORD).max(1.0),
            pairs: share(pairs),
            names: share(names),
            // One of three characters that begins further on ends past the head.
            trigrams: count(trigrams, HEAD - 2) / (near.max(1) as f64).sqrt(),
            terms: kept,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{Found, Process, shipped};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::scope::Place;
    use proptest::prelude::*;

    /// The step by which a shipped plan calls the block.
    fn step() -> BlockStep {
        let plan = shipped("unicode_v3").expect("it is shipped");
        match &plan.rounds[0].process {
            Process::Block(step) => step.clone(),
            other => panic!("a plan that calls a block: {other:?}"),
        }
    }

    #[test]
    fn a_step_says_every_value_of_its_block_and_no_other() {
        assert_eq!(check(&step()), Ok(()));
        for (name, value, said) in [
            ("rows", None, "goes by a value rows"),
            ("rows", Some("0"), "rows is a whole number from 1"),
            ("bm25_b", Some("1.5"), "bm25_b is a number from 0 to 1"),
            ("weight_terms", Some("NaN"), "weight_terms is a number"),
            ("ranks", Some("w"), "ranks is names, each with a weight"),
            ("luck", Some("1"), "knows no value \"luck\""),
        ] {
            let mut step = step();
            step.values.remove(name);
            let value = value.map(|value| (name.to_owned(), value.to_owned()));
            step.values.extend(value);
            let why = check(&step).expect_err(name);
            assert!(why.contains(said), "{why}");
        }
        let unknown = BlockStep {
            name: Name::new("recall.block.luck"),
            ..step()
        };
        let why = check(&unknown).expect_err("no such block");
        assert!(why.contains("no block is shipped"), "{why}");
    }

    #[test]
    fn a_part_starts_at_the_original_term_after_lowercase_expands() {
        let step = step();
        let mut terms = Terms::of(&step).expect("a shipped step");
        terms.part[0] = 3;
        terms.part_before[0] = 0;
        for (text, word) in [("İ cat dog", "cat"), ("İİİ🦆dog", "dog")] {
            let sought = terms.sought(word);
            let mut slot = vec![Stands::default(); sought.of_each[0]];
            let held = Held::of(text, &sought, &mut Scratch::default(), &mut slot);
            let part = terms.part_of(text, &held, &[1.0], sought.cjk);
            assert_eq!(part.and_then(|span| span.of(text)), Some(word), "{text}");
        }
    }

    /// Letters of one to four bytes, of one unit and of two, with and without case, one that grows in lower case, and the
    /// signs a word, a name and a number are told by.
    const TEXT: &str = "[abAB12.% '_\\-éİΣσж水車のカ🦆\u{a0}]{0,40}";

    proptest! {
        /// Whatever is asked and whatever rows are shown, the decision holds together: as many rows as the plan lets
        /// through have a place, each one and the best first, and what is to be served of a row is a part of its text,
        /// of a longer one alone and no longer than the plan says but for a letter it would else break.
        #[test]
        fn a_decision_places_each_row_once_and_names_parts_of_its_text(
            question in TEXT,
            texts in prop::collection::vec((TEXT, -1.0f32..9.0), 0..6),
            most in 1usize..5,
            part in 0usize..12,
        ) {
            let mut step = step();
            for (name, value) in [("rows", most), ("part", part), ("part_before", part / 3)] {
                step.values.insert(name.into(), value.to_string());
                step.values.insert(format!("{name}_cjk"), value.to_string());
            }
            let row = |(n, (text, score)): (u32, &(String, f32))| RowAsked {
                n,
                kind: Name::new("memory.record"),
                place: Place::whole_world(Id::of(Purpose::new("recall.block_test"), &[b"home"])),
                text: text.clone(),
                fields: BTreeMap::new(),
                occurred: None,
                learned: 7,
                legs: [("w".into(), Found { rank: n, score: *score, span: None })].into(),
            };
            let told = ProgramAsked {
                question,
                round: 1,
                now_ms: 7,
                values: BTreeMap::new(),
                rows: (0..).zip(&texts).map(row).collect(),
                reader_tokens: None,
            };
            let decision = decide(&step, &told).expect("the step holds together");
            prop_assert_eq!(decision.check(), Ok(()));
            let placed = texts.len().min(most);
            let cut = Operation::Cut { rows: Some(placed as u32) };
            prop_assert_eq!(decision.operations.last(), Some(&cut));
            let ranked = match &decision.operations[0] {
                Operation::Order { rows } => &rows[..],
                _ => &[],
            };
            let rows: HashSet<u32> = ranked.iter().map(|row| row.row).collect();
            prop_assert_eq!((ranked.len(), rows.len()), (placed, placed));
            prop_assert!(ranked.iter().all(|row| row.score.is_finite()));
            prop_assert!(ranked.is_sorted_by(|one, next| one.score >= next.score));
            for row in ranked {
                let text = &texts[row.row as usize].0;
                let Some(span) = row.span else { continue };
                let served = span.of(text).map(|served| units(served).len());
                prop_assert!(units(text).len() > part && served.is_some_and(|len| len <= part + 1));
            }
        }
    }
}

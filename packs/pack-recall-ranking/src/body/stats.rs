//! `recall.stats` weighs rows, never returns them or keeps a run.

use super::{ask::over, encode};
use crate::forms::{StatsArgs, StatsReply, TableCounts};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{
    Filter, MemoryCalls, TABLE_CLAIM, TABLE_EDGE, TABLE_ENTITY, TABLE_RECORD,
};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::rows::words::{ByChannel, TABLE_DOCUMENT};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::cell::Cell;

pub(super) fn answer(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    mut asked: StatsArgs,
) -> Result<Answer, Refusal> {
    if asked.places.len() > 32 {
        return over("places", 32);
    }
    if asked.tables.len() > 16 {
        return over("tables", 16);
    }
    if asked.terms.len() > 64 {
        return over("terms", 64);
    }
    if asked.terms.iter().any(|term| term.len() > 256) {
        return over("bytes in a term", 256);
    }
    if asked.places.is_empty() {
        asked.places.push(cx.place);
    }
    asked.terms.sort_unstable();
    asked.terms.dedup();
    let cap = asked.count_cap.unwrap_or(10_000).min(50_000);
    core.reads_end_by(None);
    let lengths = WordLengths {
        view,
        places: &asked.places,
        tokens: Cell::new(0),
    };
    let stats = if view.past_deadline() {
        None
    } else {
        core.memory()
            .word_corpus_stats(&lengths, &asked.tables, &asked.places, &asked.terms)
    };
    let mut deadline_hit = view.past_deadline();
    let word_stats_complete = stats.is_some() && !deadline_hit;
    let stats = stats.unwrap_or_default();
    let mean = (lengths.tokens.get() * 1000).checked_div(u128::from(stats.documents));
    // Memory keys its answers by the trimmed, lowercased term. Return the caller's spelling,
    // including a zero for a term with no posting or one the deadline did not reach.
    let term_df = asked
        .terms
        .into_iter()
        .map(|term| {
            let key = term.trim().to_lowercase();
            (term, stats.term_df.get(&key).copied().unwrap_or(0))
        })
        .collect();
    let mut visible_counts = TableCounts::default();
    view.weighs(true);
    for (table, count) in [
        (TABLE_ENTITY, &mut visible_counts.entities),
        (TABLE_CLAIM, &mut visible_counts.claims),
        (TABLE_RECORD, &mut visible_counts.records),
        (TABLE_EDGE, &mut visible_counts.edges),
    ] {
        if deadline_hit {
            break;
        }
        *count = count_table(core.memory(), view, &table, &asked.places, cap);
        visible_counts.capped |= *count == cap;
        deadline_hit = view.past_deadline();
    }
    view.weighs(false);
    let reply = StatsReply {
        word_documents: stats.documents,
        mean_length_milli: mean.unwrap_or(0) as u64,
        term_df,
        word_stats_complete,
        complete: word_stats_complete && !visible_counts.capped && !deadline_hit,
        visible_counts,
        deadline_hit,
    };
    Ok(Answer {
        output: encode(&reply, "the corpus statistics")?,
        ..Answer::default()
    })
}

/// Memory applies a single place before the limit. For overlapping places charge a row
/// to the first one that covers it, without retaining a set of all the keys counted.
fn count_table(
    memory: &dyn MemoryCalls,
    view: &dyn View,
    table: &Name,
    places: &[Place],
    cap: u32,
) -> u32 {
    let mut count = 0;
    for (i, &place) in places.iter().enumerate() {
        let covered = |p: &Place| places[..i].iter().any(|previous| p.is_inside(previous));
        if covered(&place) {
            continue;
        }
        let filter = Filter {
            inside: Some(place),
            ..Filter::default()
        };
        let mut after = None;
        while count < cap && !view.past_deadline() {
            let limit = (cap - count).min(256) as usize;
            let page = memory.read_rows_after(view, table, &filter, &[], after.as_deref(), limit);
            count += page.iter().filter(|seen| !covered(&seen.row.place)).count() as u32;
            if page.len() < limit {
                break;
            }
            after = page.into_iter().next_back().map(|seen| seen.key.key);
        }
    }
    count
}

/// WordCorpusStats exposes documents and DF, not lengths. Observe just the word documents
/// Memory weighs in that very call, after the Gate narrowed them. No second index scan or
/// re-tokenization of the content tables (which need not even be indexed).
struct WordLengths<'a> {
    view: &'a dyn View,
    places: &'a [Place],
    tokens: Cell<u128>,
}

// Memory's WordDocument on the wire: IndexedRow (including its source marks), then
// the four channel lengths. As in WordDocument::total, all channels contribute.
type WordDocument = ((RowKey, Place, Moment, u8, Vec<SourceMark>), ByChannel);

#[derive(serde::Deserialize)]
enum SourceMark {
    Seen {
        _place: Place,
        _written: Moment,
        _level: u8,
    },
    Unknown,
}

impl View for WordLengths<'_> {
    fn scan_in_time(&self, table: &Name, prefix: &[u8], each: &mut dyn FnMut(Row)) -> bool {
        self.view.scan_in_time(table, prefix, &mut |row| {
            if *table == TABLE_DOCUMENT
                && let Some(((_, place, ..), length)) = row.read::<WordDocument>()
                && place.is_inside_one_of(self.places)
            {
                let total: u128 = length.into_iter().map(u128::from).sum();
                self.tokens.set(self.tokens.get() + total);
            }
            each(row);
        })
    }

    fn get(&self, key: &RowKey) -> Option<Row> {
        self.view.get(key)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.view.scan(table, prefix)
    }

    fn seq(&self) -> u64 {
        self.view.seq()
    }

    fn past_deadline(&self) -> bool {
        self.view.past_deadline()
    }

    fn weighs(&self, begins: bool) -> bool {
        self.view.weighs(begins)
    }

    fn fault(&self) -> Option<Refusal> {
        self.view.fault()
    }
}

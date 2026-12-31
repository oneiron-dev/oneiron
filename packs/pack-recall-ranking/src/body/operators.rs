//! Operations on a caller's set, without a plan or a retained handle. A key is never authority:
//! each operation resolves it again, including both ends of every link it follows.

use super::{ask, decode, encode, refused};
use crate::forms::{
    ExpandedItem, OpCandidate, OpDiffuseArgs, OpDiversifyArgs, OpExpandArgs, OpExpandReply, OpItem,
    OpItemsReply, OpRerankArgs,
};
use crate::{passage, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::conversation::{MessageBody, TABLE_MESSAGE, TABLE_TURN, TurnBody};
use core_pack_api::rows::memory::{EdgeBody, EntityBody, Filter, TABLE_EDGE, TABLE_ENTITY};
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{Answer, CoreCalls};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

const MAX_OP_CANDIDATES: usize = 512;
const MAX_EDGES: usize = 4096;
const EDGES_PER_ENTITY: usize = 128;
const MAX_MESSAGES: usize = 128;
const MAX_TOKENS: u32 = 65_536;
const PPM: u32 = 1_000_000;

fn limit(n: Option<u32>) -> usize {
    n.unwrap_or(20).min(256) as usize
}

pub(super) fn answer<A: serde::de::DeserializeOwned, R: serde::Serialize>(
    input: &[u8],
    run: impl FnOnce(A) -> R,
) -> Result<Answer, Refusal> {
    // Bound even the allocation to decode a list of keys, before taking its first 512.
    if input.len() > 256 * 1024 {
        return Err(refused(
            words::INPUT_REFUSED,
            "operator input exceeds 256 KiB",
        ));
    }
    Ok(Answer {
        output: encode(&run(decode(input)?), "the operator result")?,
        ..Answer::default()
    })
}

pub(super) struct Reads<'a> {
    pub(super) view: &'a dyn View,
    pub(super) core: &'a dyn CoreCalls,
}

impl Reads<'_> {
    fn row(&self, key: &RowKey) -> Option<Row> {
        let row = self.core.memory().read_row(self.view, key)?;
        // Edge keys themselves encode both endpoints. They are links, not candidate text.
        (key.table != TABLE_EDGE && ask::status_gate(key, &row).is_none()).then_some(row)
    }

    fn candidates(
        &self,
        input: Vec<OpCandidate>,
        dropped: &mut u32,
    ) -> impl Iterator<Item = (OpCandidate, Row)> {
        let mut seen = BTreeSet::new();
        input
            .into_iter()
            .take(MAX_OP_CANDIDATES)
            .filter_map(move |mut c| {
                if seen.contains(&c.key) {
                    return None;
                }
                let Some(row) = self.row(&c.key) else {
                    *dropped += 1;
                    return None;
                };
                c.score_ppm = c.score_ppm.min(PPM);
                seen.insert(c.key.clone());
                Some((c, row))
            })
    }

    // The flag says whether a long turn still has messages beyond our page.
    fn text(&self, key: &RowKey, row: &Row) -> (String, bool) {
        if key.table == TABLE_TURN {
            let mut text = row.read::<TurnBody>().map(|t| t.text).unwrap_or_default();
            // A later message hangs under the turn key, but has its own visibility and order.
            let mut messages: Vec<_> = self
                .core
                .memory()
                .read_rows_after(
                    self.view,
                    &TABLE_MESSAGE,
                    &Filter::default(),
                    &key.key,
                    None,
                    MAX_MESSAGES + 1,
                )
                .into_iter()
                .filter_map(|part| part.row.read::<MessageBody>())
                .collect();
            messages.sort_by_key(|part| part.order);
            let clipped = messages.len() > MAX_MESSAGES;
            for part in messages.into_iter().take(MAX_MESSAGES) {
                append(&mut text, &part.text);
            }
            return (text, clipped);
        }
        if key.table == TABLE_MESSAGE {
            let text = row
                .read::<MessageBody>()
                .map(|m| m.text)
                .unwrap_or_default();
            return (text, false);
        }
        let mut text = ask::words_of(self.core, self.view, key, row);
        let mut fields = ask::fields_of(key, row);
        if let Some(mut title) = fields.remove("title").filter(|s| !text.starts_with(s)) {
            append(&mut title, &text);
            text = title;
        }
        if let Some(body) = fields.remove("body").filter(|s| !text.ends_with(s)) {
            append(&mut text, &body);
        }
        (text, false)
    }

    pub(super) fn rerank(&self, args: OpRerankArgs) -> OpItemsReply {
        let mut reply = OpItemsReply::default();
        let query = lowercase(args.query.trim());
        let terms: BTreeSet<_> = tokens(&query).collect();
        for (c, row) in self.candidates(args.candidates, &mut reply.dropped_unreadable) {
            let text = lowercase(&self.text(&c.key, &row).0);
            let found: BTreeSet<_> = tokens(&text).filter(|t| terms.contains(t)).collect();
            let phrase = !query.is_empty() && text.contains(&query);
            let hits = found.len() as u64;
            let count = terms.len() as u64;
            let score_ppm = if count == 0 {
                c.score_ppm
            } else {
                (700_000 * hits / count) as u32 + u32::from(phrase) * 200_000 + c.score_ppm / 10
            };
            reply.items.push(OpItem {
                key: c.key,
                score_ppm,
                why: format!("{hits}/{count} terms, exact phrase: {phrase}"),
            });
        }
        ranked(reply, args.limit)
    }

    /// Edge keys start with the source entity. Read only a bounded page under that prefix,
    /// then check the target independently, before it can affect even the fan-out divisor.
    fn neighbors(&self, source: &RowKey, left: &mut usize) -> impl Iterator<Item = (RowKey, Row)> {
        let mut seen = BTreeSet::new();
        let edges = if source.table == TABLE_ENTITY && *left > 0 {
            self.core.memory().read_rows_after(
                self.view,
                &TABLE_EDGE,
                &Filter::default(),
                &source.key,
                None,
                EDGES_PER_ENTITY.min(*left),
            )
        } else {
            Vec::new()
        };
        *left -= edges.len();
        edges.into_iter().filter_map(move |seen_edge| {
            let edge = seen_edge.row.read::<EdgeBody>()?;
            let key = RowKey::by_id(TABLE_ENTITY, edge.to.0);
            if key == *source || !seen.insert(key.clone()) {
                return None;
            }
            let row = self.row(&key)?;
            Some((key, row))
        })
    }

    pub(super) fn diffuse(&self, args: OpDiffuseArgs) -> OpItemsReply {
        let mut reply = OpItemsReply::default();
        let mut wave = BTreeMap::new();
        for (seed, _) in self.candidates(args.seeds, &mut reply.dropped_unreadable) {
            // Keep three extra decimal places when splitting heat. Unscored seeds start equal.
            wave.insert(seed.key, u64::from(seed.score_ppm.max(1)) * 1000);
        }
        let damping = u64::from(args.damping_milli.unwrap_or(850).min(1000));
        let steps = args.steps.unwrap_or(2).clamp(1, 6);
        let mut heat = wave.clone();
        let mut links = BTreeMap::new();
        let mut left = MAX_EDGES;
        for _ in 0..steps {
            if damping == 0 || wave.is_empty() {
                break;
            }
            let mut next = BTreeMap::new();
            for (key, mass) in wave {
                let targets = links.entry(key.clone()).or_insert_with(|| {
                    self.neighbors(&key, &mut left)
                        .map(|(key, _)| key)
                        .collect::<Vec<_>>()
                });
                let share = mass * damping / (1000 * targets.len().max(1) as u64);
                if share > 0 {
                    for target in targets.iter() {
                        *next.entry(target.clone()).or_default() += share;
                    }
                }
            }
            for (key, mass) in &next {
                *heat.entry(key.clone()).or_default() += mass;
            }
            wave = next;
        }
        // Each of at most seven waves has at most 512 * 10^9 units; even scaled by PPM this fits u64.
        let total = heat.values().sum::<u64>();
        for (key, mass) in heat {
            reply.items.push(OpItem {
                key,
                score_ppm: (mass * u64::from(PPM) / total) as u32,
                why: format!("accumulated heat over {steps} steps"),
            });
        }
        ranked(reply, args.limit)
    }

    pub(super) fn diversify(&self, args: OpDiversifyArgs) -> OpItemsReply {
        let mut reply = OpItemsReply::default();
        let lambda = i64::from(args.lambda_milli.unwrap_or(700).min(1000));
        let mut pool = Vec::new();
        for (candidate, row) in self.candidates(args.candidates, &mut reply.dropped_unreadable) {
            let mut terms = BTreeSet::new();
            if lambda != 1000 {
                let text = lowercase(&self.text(&candidate.key, &row).0);
                terms.extend(tokens(&text).take(512).map(str::to_owned));
            }
            pool.push(Choice {
                candidate,
                terms,
                redundancy: 0,
            });
        }
        while reply.items.len() < limit(args.limit) {
            // Removing a winner preserves the original rank order among all who remain.
            let best = pool.iter().enumerate().min_by_key(|(i, choice)| {
                let gain = lambda * i64::from(choice.candidate.score_ppm);
                let cost = (1000 - lambda) * i64::from(choice.redundancy);
                (Reverse(gain - cost), *i, &choice.candidate.key)
            });
            let Some((index, _)) = best else { break };
            let winner = pool.remove(index);
            for choice in &mut pool {
                let overlap = jaccard(&choice.terms, &winner.terms);
                choice.redundancy = choice.redundancy.max(overlap);
            }
            reply.items.push(OpItem {
                key: winner.candidate.key,
                score_ppm: winner.candidate.score_ppm,
                why: format!("MMR, maximum overlap {} ppm", winner.redundancy),
            });
        }
        reply
    }

    pub(super) fn expand(&self, args: OpExpandArgs) -> OpExpandReply {
        let mut reply = OpExpandReply::default();
        let budget = args.max_tokens.unwrap_or(MAX_TOKENS).min(MAX_TOKENS);
        let mut left = MAX_EDGES;
        let over_limit = args.keys.len() > MAX_OP_CANDIDATES;
        for key in args.keys.into_iter().take(MAX_OP_CANDIDATES) {
            let Some(row) = self.row(&key) else { continue };
            let (text, clipped) = self.text(&key, &row);
            reply.truncated = clipped;
            if !fits(&mut reply, budget, &text) {
                break;
            }
            let mut neighbors = Vec::new();
            if args.include_neighbors == Some(true) {
                for (target, row) in self.neighbors(&key, &mut left) {
                    let Some(entity) = row.read::<EntityBody>() else {
                        continue;
                    };
                    let summary = entity.label.chars().take(160).collect::<String>();
                    if !fits(&mut reply, budget, &summary) {
                        break;
                    }
                    neighbors.push((target, summary));
                }
            }
            reply.items.push(ExpandedItem {
                key,
                text,
                neighbors,
            });
            if reply.truncated {
                break;
            }
        }
        reply.truncated |= over_limit;
        reply
    }
}

fn append(text: &mut String, part: &str) {
    if !text.is_empty() && !part.is_empty() {
        text.push('\n');
    }
    text.push_str(part);
}

fn lowercase(text: &str) -> String {
    text[..text.floor_char_boundary(64 * 1024)].to_lowercase()
}

fn tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
}

fn ranked(mut reply: OpItemsReply, n: Option<u32>) -> OpItemsReply {
    reply.items.sort_by(|a, b| {
        b.score_ppm
            .cmp(&a.score_ppm)
            .then_with(|| a.key.cmp(&b.key))
    });
    reply.items.truncate(limit(n));
    reply
}

struct Choice {
    candidate: OpCandidate,
    terms: BTreeSet<String>,
    redundancy: u32,
}

fn jaccard(a: &BTreeSet<String>, b: &BTreeSet<String>) -> u32 {
    let common = a.intersection(b).count() as u32;
    let union = a.len() as u32 + b.len() as u32 - common;
    common * PPM / union.max(1)
}

fn fits(reply: &mut OpExpandReply, budget: u32, text: &str) -> bool {
    let left = (budget - reply.total_tokens) as usize;
    if text.len() <= 1024 * 1024
        && let Some(tokens) = passage::tokens_within(text, left)
    {
        reply.total_tokens += tokens as u32;
        return true;
    }
    reply.truncated = true;
    false
}

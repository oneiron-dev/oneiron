//! Programs use Code Mode as the caller. Blocks use the same visible rows.
//! Validate the decision before applying any operation.

use super::arms::asked_as_viewer;
use super::ask::{fields_of, times_of};
use super::plan_of::check_leg;
use super::run_plan::{PROCESS, Run};
use crate::plan::{
    BlockStep, Decision, Found, More, Next, ProgramAsked, ProgramStep, RowAsked, ShownMore,
};
use crate::scoped_lexical::ScopedLexical;
use crate::shown_more::{AskedAndMore, InSpace, Links, Similarities, Vectors};
use crate::{blocks, words};
use core_pack_api::base::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{
    ClaimBody, EntityId, TABLE_CLAIM, TABLE_ENTITY, claim_key, claim_subject_of,
};
use core_pack_api::rows::store::RowKey;
use core_pack_api::rows::time::GuestPhase;
use core_pack_api::{ActInput, CoreCalls, ServedLink};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

pub(crate) const CODE_VIEW: Name = Name::new("codemode.view");

/// Probe Code Mode availability and caller grants without evaluating any code.
pub(super) fn may_run_programs(core: &dyn CoreCalls) -> bool {
    let nothing = CodeAsked {
        sources: Vec::new(),
    };
    let frame = postcard::to_allocvec(&nothing).map(|args| ActInput {
        args,
        ..ActInput::default()
    });
    frame.is_ok_and(|frame| core.read_as_viewer(&CODE_VIEW, &frame.encode()).is_ok())
}

impl Run<'_> {
    /// Code Mode failures, refusals and invalid decisions report their word without applying a
    /// partial decision.
    pub(super) fn ask_program(
        &mut self,
        round: u32,
        step: &ProgramStep,
        characters: Option<u32>,
        more: &[ShownMore],
    ) -> Result<Decision, Name> {
        let input_span = self.asked.core.guest_span(GuestPhase::PackInput);
        let told = self.told(round, step.values.clone(), characters);
        let input = if more.is_empty() {
            serde_json::to_vec(&told)
        } else {
            self.told_with(&told, more)
        };
        let input = input.map_err(|_| words::STEP_NOT_RUN)?;
        let code = Code {
            handle: PROCESS.to_owned(),
            code: step.code.clone(),
            input,
            imports: step.calls.clone(),
            source: CodeSource::Vault,
            language: Language::JavaScript,
        };
        let sources = vec![CodeAskedSource::Code(code)];
        drop(input_span);
        let answer = {
            let _view_span = self.asked.core.guest_span(GuestPhase::ViewCall);
            asked_as_viewer(self.asked, &CODE_VIEW, &CodeAsked { sources })?
        };
        let _decode_span = self.asked.core.guest_span(GuestPhase::PackInput);
        let decision: Decision =
            serde_json::from_slice(&ended_by(&answer)?).map_err(|_| words::STEP_NOT_RUN)?;
        let legs = match &decision.next {
            Next::Again { gather: Some(legs) } => legs.as_slice(),
            _ => &[],
        };
        let holds = decision.check().is_ok() && legs.iter().all(|leg| check_leg(leg).is_ok());
        holds.then_some(decision).ok_or(words::PLAN_UNFIT)
    }

    pub(super) fn ask_block(&mut self, round: u32, step: &BlockStep) -> Result<Decision, Name> {
        let told = self.told(round, BTreeMap::new(), Some(step.characters));
        if step.name != blocks::SCOPED_LEXICAL {
            return blocks::decide(step, &told).map_err(|_| words::PLAN_UNFIT);
        }
        let shown = self.shown_keys(&told);
        let links = self.links(&shown, shown.len());
        let config = ScopedLexical::of(step).map_err(|_| words::PLAN_UNFIT)?;
        Ok(config.decide_for(&told, &links, move |query| {
            self.corpus_stats_cached(query.ordered_terms())
        }))
    }

    fn told(
        &mut self,
        round: u32,
        values: BTreeMap<String, String>,
        characters: Option<u32>,
    ) -> ProgramAsked {
        let budget = self.asked.args.reader_tokens;
        ProgramAsked {
            question: self.asked.args.question.trim().to_owned(),
            round,
            now_ms: self.asked.cx.at.0,
            values,
            rows: self.rows_shown(characters),
            reader_tokens: budget.map(|tokens| u32::try_from(tokens).unwrap_or(u32::MAX)),
        }
    }

    /// Keep visible rank order and original row numbers even when the program sees only a character
    /// prefix.
    fn rows_shown(&mut self, characters: Option<u32>) -> Vec<RowAsked> {
        let placed = self.take_placed();
        let most = characters.and_then(|most| usize::try_from(most).ok());
        let shown: Vec<RowAsked> = placed
            .iter()
            .zip(0..)
            .filter_map(|(placed, n)| {
                let (key, c) = (&placed.key, self.set.get(&placed.key)?);
                let text = self.with_words_cached(key, &c.row, |full| {
                    match most.and_then(|most| full.char_indices().nth(most)) {
                        Some((end, _)) => full[..end].to_owned(),
                        None => full.to_owned(),
                    }
                });
                let (occurred, learned) = times_of(key, &c.row);
                let of_leg = |&(at, score): &(usize, f32)| {
                    let rank = *self.ranks.as_ref()?.get(at)?.get(key)?;
                    let span = c.spans.get(&at).copied();
                    let found = Found { rank, score, span };
                    Some((self.lists.get(at)?.name.clone(), found))
                };
                Some(RowAsked {
                    n,
                    kind: c.row.kind.clone(),
                    place: c.row.place,
                    text,
                    fields: fields_of(key, &c.row),
                    occurred: occurred.map(|at| at.0),
                    learned: learned.0,
                    legs: c.finds.iter().filter_map(of_leg).collect(),
                })
            })
            .collect();
        self.placed = Some(placed);
        shown
    }

    fn shown_keys(&self, told: &ProgramAsked) -> Vec<(u32, &RowKey)> {
        let placed = self.placed.as_deref().unwrap_or_default();
        let key_of = |row: &RowAsked| Some((row.n, &placed.get(row.n as usize)?.key));
        told.rows.iter().filter_map(key_of).collect()
    }

    /// Each requested extra input sees its own prefix of the visible row list.
    fn told_with(&self, told: &ProgramAsked, more: &[ShownMore]) -> serde_json::Result<Vec<u8>> {
        let shown = self.shown_keys(told);
        let rows_of = |name: More| {
            let said = more.iter().find(|more| more.name == name)?.rows;
            let said = said.filter(|rows| *rows != 0);
            let most = said.map_or(usize::MAX, |rows| rows as usize);
            Some(most.min(shown.len()))
        };
        let (vectors, similarities) = (rows_of(More::Vectors), rows_of(More::Similarities));
        let of_vectors = vectors.max(similarities);
        let question = of_vectors.and_then(|_| self.asked.vector());
        let question = question.as_ref();
        let (memory, view) = (self.asked.core.memory(), self.asked.view);
        let kept_of = |(n, key): &(u32, &RowKey)| {
            let kept = memory.stored_vector(view, key);
            (*n, kept.map(|(vector, space)| (vector, Some(space))))
        };
        let read = shown.iter().take(of_vectors.unwrap_or(0));
        let kept: Vec<(u32, Option<InSpace>)> = read.map(kept_of).collect();
        serde_json::to_vec(&AskedAndMore {
            asked: told,
            vectors: vectors.map(|rows| Vectors::of(question, &kept[..rows])),
            similarities: similarities.map(|rows| Similarities::of(question, &kept[..rows])),
            links: rows_of(More::Links).map(|rows| self.links(&shown, rows)),
        })
    }

    /// A link can name only another row shown to the program. Hidden endpoints leave no trace.
    fn links(&self, shown: &[(u32, &RowKey)], rows: usize) -> Vec<Links> {
        let numbers: HashMap<&RowKey, u32> = shown.iter().map(|(n, key)| (*key, *n)).collect();
        let number = |key: &RowKey| numbers.get(key).copied();
        let mut subjects: HashMap<EntityId, Option<u32>> = HashMap::new();
        let mut next_subject = 0..;
        let links = shown.iter().take(rows).map(|&(n, key)| {
            let sources = self.sources_of_cached(key).shown;
            let row = self.set.get(key).filter(|_| key.table == TABLE_CLAIM);
            let claim = row.and_then(|found| found.row.read::<ClaimBody>());
            let subject = claim.as_ref().and_then(|claim| {
                let subject = subjects.entry(claim.subject);
                *subject.or_insert_with_key(|subject| {
                    let is_given = self.is_given_subject(*subject, &sources);
                    is_given.then(|| next_subject.next()).flatten()
                })
            });
            let superseded = |claim: ClaimBody| Some(claim_key(claim.subject, claim.supersedes?));
            let mut written_from: Vec<u32> = sources.iter().filter_map(number).collect();
            written_from.sort_unstable();
            Links {
                n,
                subject,
                supersedes: claim.and_then(superseded).as_ref().and_then(number),
                written_from,
            }
        });
        links.collect()
    }

    /// A claim can concern an entity or one of its source rows. Check the subject within the
    /// requested places.
    fn is_given_subject(&self, subject: EntityId, sources: &[RowKey]) -> bool {
        let asked = self.asked;
        let is_given = |key: &RowKey| {
            let row = asked.core.memory().read_row(asked.view, key);
            row.is_some_and(|row| row.place.is_inside_one_of(asked.inside))
        };
        let mut about = sources
            .iter()
            .filter(|source| claim_subject_of(source) == Some(subject));
        is_given(&RowKey::by_id(TABLE_ENTITY, subject.0)) || about.any(is_given)
    }
}

fn ended_by(answer: &[u8]) -> Result<Vec<u8>, Name> {
    let viewed: CodeViewed = postcard::from_bytes(answer).map_err(|_| words::STEP_NOT_RUN)?;
    match viewed.sources.into_iter().next().map(|source| source.state) {
        Some(CodeState::Ran {
            state: RunState::Finished,
            output,
        }) => Ok(output),
        Some(CodeState::Ran {
            state: RunState::Failed { word },
            ..
        }) => Err(word),
        Some(CodeState::Refused(refusal)) => Err(refusal.word),
        _ => Err(words::STEP_NOT_RUN),
    }
}

// Wire forms published by `codemode.view`. Variant order is significant.

#[derive(Serialize)]
struct CodeAsked {
    sources: Vec<CodeAskedSource>,
}

#[derive(Serialize)]
enum CodeAskedSource {
    #[allow(dead_code, reason = "a plan asks its reads by its legs")]
    Question,
    Code(Code),
}

#[derive(Serialize)]
struct Code {
    handle: String,
    code: String,
    input: Vec<u8>,
    imports: Vec<Name>,
    source: CodeSource,
    language: Language,
}

#[derive(Serialize)]
enum CodeSource {
    Vault,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum Language {
    #[allow(dead_code, reason = "a program of a plan is JavaScript")]
    Python,
    JavaScript,
}

#[derive(Deserialize)]
struct CodeViewed {
    sources: Vec<CodeAnswer>,
}

#[derive(Deserialize)]
#[allow(dead_code, reason = "the fields are read in their places")]
struct CodeAnswer {
    handle: String,
    state: CodeState,
    links: Vec<ServedLink>,
}

#[derive(Deserialize)]
enum CodeState {
    #[allow(dead_code, reason = "the answer of a question, and none is asked")]
    Rows,
    Ran {
        state: RunState,
        output: Vec<u8>,
    },
    Refused(Refusal),
}

#[derive(Deserialize)]
#[allow(dead_code, reason = "only a program that ended by itself has decided")]
enum RunState {
    Running,
    Finished,
    Failed { word: Name },
    Cancelled,
    AwaitingReview,
    EndedOnHeld { held: Option<Id> },
    Expired,
}

//! A step of a plan that is LOGIC. A program (`crate::plan::ProgramStep`) is JavaScript that Code Mode evaluates and that
//! only reads. It is asked as the asker (`codemode.view`, through `CoreCalls::read_as_viewer`), and Code Mode holds every
//! call it makes itself to the same. It is handed the set as the asker is given it and answers a decision, checked before
//! anything of it is done. A block (`crate::blocks`) is told the same and answers the same, and is code of this pack.

use super::arms::asked_as_viewer;
use super::ask::{fields_of, times_of, words_of};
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

/// The read of Code Mode a program runs through.
pub(crate) const CODE_VIEW: Name = Name::new("codemode.view");

/// Whether a program would run for the asker: Code Mode is installed, and they may ask its read. It is asked to evaluate
/// nothing.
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
    /// What the program of a round decided over the set as it stands, of each row shown the first `characters` of its
    /// text (`None`: all of them), and whatever `more` its step names. `Err`: the word it is named by in the reply. It was
    /// refused, it failed, or what it ended by is no decision that holds together: whichever, nothing was done.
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

    /// What the block of a round decided over the set as it stands. `Err`: the plan does not hold together.
    pub(super) fn ask_block(&mut self, round: u32, step: &BlockStep) -> Result<Decision, Name> {
        // The values it goes by it reads of its step.
        let told = self.told(round, BTreeMap::new(), Some(step.characters));
        let decision = if step.name == blocks::SCOPED_LEXICAL {
            let shown = self.shown_keys(&told);
            let links = self.links(&shown, shown.len());
            let stats = if told.question.trim().is_empty() {
                None
            } else {
                let config = ScopedLexical::of(step).map_err(|_| words::PLAN_UNFIT)?;
                let terms = config.query_terms(&told.question);
                self.asked.core.memory().word_corpus_stats(
                    self.asked.view,
                    &[],
                    self.asked.counts_inside,
                    &terms,
                )
            };
            blocks::decide_scoped_lexical(step, &told, &links, stats.as_ref())
        } else {
            blocks::decide(step, &told)
        };
        decision.map_err(|_| words::PLAN_UNFIT)
    }

    /// What the logic of a round is told.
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

    /// The rows of the set in the order it stands in, as the asker is given them, each with the first `characters` of
    /// its text (`None`: all of them) and what every leg made of it.
    fn rows_shown(&mut self, characters: Option<u32>) -> Vec<RowAsked> {
        let placed = self.take_placed();
        let (core, view) = (self.asked.core, self.asked.view);
        let shown = placed.iter().zip(0..).filter_map(|(placed, n)| {
            let (key, c) = (&placed.key, self.set.get(&placed.key)?);
            let mut text = words_of(core, view, key, &c.row);
            let most = characters.and_then(|most| usize::try_from(most).ok());
            if let Some((end, _)) = most.and_then(|most| text.char_indices().nth(most)) {
                text.truncate(end);
            }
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
        });
        let shown = shown.collect();
        self.placed = Some(placed);
        shown
    }

    fn shown_keys(&self, told: &ProgramAsked) -> Vec<(u32, &RowKey)> {
        let placed = self.placed.as_deref().unwrap_or_default();
        let key_of = |row: &RowAsked| Some((row.n, &placed.get(row.n as usize)?.key));
        told.rows.iter().filter_map(key_of).collect()
    }

    /// The input of a program whose step names `more`: what it is told as ever, then each thing named, of as many of the
    /// first rows it was told of as the step says.
    fn told_with(&self, told: &ProgramAsked, more: &[ShownMore]) -> serde_json::Result<Vec<u8>> {
        let shown = self.shown_keys(told);
        let rows_of = |name: More| {
            let said = more.iter().find(|more| more.name == name)?.rows;
            let said = said.filter(|rows| *rows != 0);
            let most = said.map_or(usize::MAX, |rows| rows as usize);
            Some(most.min(shown.len()))
        };
        let (vectors, similarities) = (rows_of(More::Vectors), rows_of(More::Similarities));
        // Each vector is read once, whichever of the two is of more rows.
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

    /// How each of the first `rows` of the rows `shown` is linked to the others. A row is looked for among those shown and
    /// nowhere else: one that is none of them leaves no trace here.
    fn links(&self, shown: &[(u32, &RowKey)], rows: usize) -> Vec<Links> {
        let numbers: HashMap<&RowKey, u32> = shown.iter().map(|(n, key)| (*key, *n)).collect();
        let number = |key: &RowKey| numbers.get(key).copied();
        let mut subjects: HashMap<EntityId, Option<u32>> = HashMap::new();
        let mut next_subject = 0..;
        let links = shown.iter().take(rows).map(|&(n, key)| {
            let sources = self.asked.core.memory().sources_of(self.asked.view, key);
            let sources = sources.unwrap_or_default().shown;
            let row = self.set.get(key).filter(|_| key.table == TABLE_CLAIM);
            let claim = row.and_then(|found| found.row.read::<ClaimBody>());
            // One the asker is not given takes no number either.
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

    /// Whether the asker is given what a claim is about, in the places asked: the entity that is its `subject`, or, of a
    /// claim about a row that is none, that row, which is one of the claim's `sources`.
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

/// The text a program ended by. `Err`: the word it failed or was refused with.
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

// ---------------------------------------------------------------------------------------------
// The forms of `codemode.view`, spelled again from its published names
// ---------------------------------------------------------------------------------------------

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

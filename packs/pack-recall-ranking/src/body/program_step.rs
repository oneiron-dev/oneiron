//! A step of a plan that is LOGIC. A program (`crate::plan::ProgramStep`) is JavaScript that Code Mode evaluates and that
//! only reads. It is asked as the asker (`codemode.view`, through `CoreCalls::read_as_viewer`), and Code Mode holds every
//! call it makes itself to the same. It is handed the set as the asker is given it and answers a decision, checked before
//! anything of it is done. A block (`crate::blocks`) is told the same and answers the same, and is code of this pack.

use super::arms::asked_as_viewer;
use super::ask::{fields_of, times_of, words_of};
use super::plan_of::check_leg;
use super::run_plan::{PROCESS, Run};
use crate::plan::{BlockStep, Decision, Found, Next, ProgramAsked, ProgramStep, RowAsked};
use crate::{blocks, words};
use core_pack_api::base::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::time::GuestPhase;
use core_pack_api::{ActInput, CoreCalls, ServedLink};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
    /// text (`None`: all of them). `Err`: the word it is named by in the reply. It was refused, it failed, or what it
    /// ended by is no decision that holds together: whichever, nothing was done.
    pub(super) fn ask_program(
        &mut self,
        round: u32,
        step: &ProgramStep,
        characters: Option<u32>,
    ) -> Result<Decision, Name> {
        let input_span = self.asked.core.guest_span(GuestPhase::PackInput);
        let input = self.told(round, step.values.clone(), characters);
        let input = serde_json::to_vec(&input).map_err(|_| words::STEP_NOT_RUN)?;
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
        blocks::decide(step, &told).map_err(|_| words::PLAN_UNFIT)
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

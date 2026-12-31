//! `codemode.view`: each source read for the one who looks, and answered by itself. A question is one read. A Code
//! Mode block goes the way of a run's program (its source policy, its screen, its runner, its budget), but every call
//! it makes is a read, and nothing of it is kept: no run, no journal, no end.

use super::*;
use crate::forms::{Block, Question, SourceAnswer, SourceState, ViewArgs, ViewSource, Viewed};
use core_pack_api::ViewRead;
use std::cell::RefCell;

impl CodeModeBody {
    pub(super) fn view(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: ViewArgs,
    ) -> Result<Answer, Refusal> {
        let numbered = args.sources.into_iter().zip(0..);
        let answered = numbered.map(|(source, nth)| match source {
            ViewSource::Question(question) => ask(cx, core, question),
            ViewSource::Code(block) => self.evaluate(cx, view, core, block, nth),
        });
        let sources = answered.collect();
        Ok(Answer {
            output: forms::encode(&Viewed { sources }),
            ..Answer::default()
        })
    }

    /// A block, from its program to its end. It was read from its program's record, when it is a saved one, and from
    /// the rows named by the answers its calls were given. It is the `nth` source of its call.
    fn evaluate(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        block: Block,
        nth: u64,
    ) -> SourceAnswer {
        let Block {
            handle,
            code,
            input,
            imports,
            source,
            language,
            model_ids,
        } = block;
        let sources = RefCell::new(BTreeMap::new());
        let note = |link: ServedLink| {
            sources.borrow_mut().insert(link.row.clone(), link);
        };
        let read = |verb: &Name, frame: &[u8]| -> Result<Vec<u8>, Refusal> {
            let ViewRead { output, links } = core.read_as_viewer(verb, frame)?;
            links.into_iter().for_each(note);
            Ok(output)
        };
        let run = || -> Result<Ran, Refusal> {
            let (program, screened) = {
                let _span = core.guest_span(GuestPhase::Prepare);
                let mut program = program_of(cx, view, core, &source, &code)?;
                program.record.take().into_iter().for_each(note);
                // As at an opening: a program that would be refused does not wait for a review either.
                let screened = prepare(
                    core,
                    Attempt::View(&read),
                    language,
                    &program.code,
                    &imports,
                    &input,
                )?;
                (program, screened)
            };
            // In the form the runner's path takes a run. No record holds this one: its id is this act's.
            let block = StoredRun {
                run: cx.act,
                key: record_key(RecordId(cx.act)),
                place: cx.place,
                starter: cx.actor.id,
                code: program.code,
                language,
                ids: IdView::asked(model_ids),
                vault_own: program.lane == Lane::Free,
                imports,
                framed: Vec::new(),
                guest_input: GuestInput {
                    input,
                    frozen_unix_ms: cx.at.0,
                    seed: seed_of(cx.act, Some(nth)),
                },
            };
            if !block.vault_own && review_waits(cx) {
                return Ok(Ran::stopped(RunState::AwaitingReview, Settled::default()));
            }
            let (ran, _) =
                self.run_program(cx, view, core, &block, Attempt::View(&read), Some(screened))?;
            Ok(ran)
        };
        let state = match run() {
            Ok(Ran { state, output, .. }) => SourceState::Ran { state, output },
            Err(refusal) => SourceState::Refused(refusal),
        };
        SourceAnswer {
            handle,
            state,
            links: sources.into_inner().into_values().collect(),
        }
    }
}

/// One question, read as it stands: its order and its count are its verb's own. Every field of it is named here, so a
/// question that says more stops the build and is never asked without it.
fn ask(cx: &ActContext, core: &dyn CoreCalls, question: Question) -> SourceAnswer {
    let Question {
        handle,
        role,
        verb,
        args,
        place_in_frame,
    } = question;
    let frame = ActInput {
        place: place_in_frame.then_some(cx.place),
        args,
        ..ActInput::default()
    };
    let (state, links) = match core.read_as_viewer(&verb, &frame.encode()) {
        Ok(ViewRead { output, links }) => (SourceState::Rows { role, verb, output }, links),
        Err(refusal) => (SourceState::Refused(refusal), Vec::new()),
    };
    SourceAnswer {
        handle,
        state,
        links,
    }
}

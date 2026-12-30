//! The start view, asked for the host that opens a start: its questions put as the reader, each answer in its read's own
//! form, and the fields that say how much a start carries.

use super::view::sources::{self, Read};
use super::{Call, done, explain, layout_rows, legacy_shape, view};
use crate::forms::{
    BlockState, BuildArgs, Cut, Frame, FrameAnswer, FrameMore, RenderSeen, StartPlan, StartSlot,
    ViewAsked, WhyOmitted,
};
use crate::{keys, kinds};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::definition::{self, BlockSource};
use core_pack_api::rows::store::{Batch, RowKey};
use std::collections::BTreeSet;

/// `board.frame.peek` of the start view. It draws nothing: the frame beside the plan is an empty one.
pub(crate) fn plan(
    call: &Call<'_>,
    args: &BuildArgs,
    asked: &ViewAsked,
) -> Result<Answer, Refusal> {
    let row = layout_rows::for_frame(call);
    let now = layout_rows::in_force(row.as_ref(), false, &args.turn, asked.opened);
    let mut view = view::of(call, &kinds::START_VIEW, &now.views, asked)?;
    let caller = args.budget_tokens;
    let cap = view.keep_to(0, caller);
    view.room.caller = caller;
    view.room.cap = u32::try_from(cap).unwrap_or(u32::MAX);
    let turn = asked.turn.unwrap_or(1);
    let (mut slots, mut blocks) = (Vec::new(), Vec::new());
    let mut rows: BTreeSet<RowKey> = view.made_from.iter().cloned().collect();
    for planned in std::mem::take(&mut view.plan.blocks) {
        let block = planned
            .path
            .last()
            .cloned()
            .unwrap_or(definition::BlockId::WHOLE);
        let question = match &planned.source {
            BlockSource::Query(query) => Some(query.read.clone()),
            BlockSource::Program(_) | BlockSource::Text(_) => None,
        };
        let answered = if !sources::holds(call, &planned.when, turn, definition::Part::State) {
            Err(WhyOmitted::NotNow)
        } else {
            match &planned.source {
                BlockSource::Query(query) => sources::query(call, query, usize::MAX),
                BlockSource::Program(program) => sources::program(call, &block.0, program),
                BlockSource::Text(words) => Ok(Read {
                    output: words.clone().into_bytes(),
                    ..Read::default()
                }),
            }
        };
        let (state, read) = match answered {
            Ok(read) => (BlockState::Included, read),
            Err(why) => (BlockState::Omitted(why), Read::default()),
        };
        rows.extend(read.behind.iter().cloned());
        let mut seen = explain::unseen(&view, planned, &read);
        seen.state = state.clone();
        blocks.push(seen);
        slots.push(StartSlot {
            block,
            read: question,
            state,
            output: read.output,
        });
    }
    let value = |zone: &str, key: &Name| {
        let said = view.value(zone).cloned();
        said.unwrap_or_else(|| legacy_shape::shipped_value(key))
    };
    let number = |zone: &str, key: &Name| {
        let said = value(zone, key).as_int();
        let shipped = || legacy_shape::shipped_value(key).as_int();
        said.or_else(shipped).unwrap_or_default()
    };
    let start = StartPlan {
        slots,
        count: number("count", &keys::START_COUNT),
        bytes: number("bytes", &keys::START_BYTES),
        fit: value("fit", &keys::START_FIT),
        ranking: value("ranking", &keys::START_RANKING),
        labels_min: number("labels_min", &keys::START_LABELS_MIN),
    };
    let text_hash = Id::of(super::assembly::PURPOSE_TEXT, &[b""]);
    let render = RenderSeen {
        renders: 0,
        text_hash,
        tokens: 0,
        cut: Cut::default(),
    };
    let budget_tokens = view.room.cap;
    let derivation = explain::derivation(call, args, view, blocks, render);
    let more = FrameMore {
        prefix_text: String::new(),
        start: Some(start),
        sources: rows.into_iter().collect(),
        derivation: asked.explain.then_some(derivation),
    };
    let frame = Frame {
        frame: None,
        none: true,
        sections: Vec::new(),
        state_text: String::new(),
        query_text: None,
        text_hash,
        delta: None,
        budget_tokens,
        rendered_tokens: 0,
        cut: Cut::default(),
    };
    let answer = FrameAnswer {
        plain: frame,
        view: Some(more),
    };
    done(&answer, Batch::new())
}

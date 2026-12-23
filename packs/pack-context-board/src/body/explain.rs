//! Why a view was as it was: the record made with a frame, and its read. It is never made again from what stands now:
//! a kept frame holds it (`kept`), and a frame a model call was made with stands in the record of that call, which the
//! agent's loop keeps.

use super::view::{View, sources};
use super::{Call, kept, unreadable};
use crate::forms::{BlockSeen, BuildArgs, Derivation, Frame, FrameAnswer, FrameMore, RenderSeen};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::definition::PlannedBlock;
use core_pack_api::rows::store::RowKey;

/// The read of an agent run's steps, and the number of its projection of their boards.
const LOOP_STEPS: Name = Name::new("loop.steps");
const BOARDS_ONLY: u32 = 4;

/// The record of a frame drawn for `args` from `view`, whose blocks were shown as `blocks` say.
pub(crate) fn derivation(
    call: &Call<'_>,
    args: &BuildArgs,
    view: View,
    blocks: Vec<BlockSeen>,
    render: RenderSeen,
) -> Derivation {
    Derivation {
        view: view.kind,
        reader: call.cx.for_whom.id,
        run: args.run,
        step: args.step,
        at: call.cx.at,
        digest: view.plan.digest,
        room: view.room,
        blocks,
        values: view.plan.values,
        references: view.plan.references,
        left_out: view.plan.left_out,
        scoped: view.scoped,
        render,
    }
}

/// `board.frame.read` of what step `step` of the agent run `run` was sent. The step's record is shown to the readers of
/// all it was made from, the rows of its board with them, and to nobody else.
pub(crate) fn of_step(call: &Call<'_>, run: Id, step: u64) -> Result<FrameAnswer, Refusal> {
    let asked = (run, step, Some(1_u32), BOARDS_ONLY);
    let frame = ActInput {
        args: postcard::to_allocvec(&asked).expect("plain data"),
        ..ActInput::default()
    };
    let read = call.core.read_as_viewer(&LOOP_STEPS, &frame.encode())?;
    // The run, how many steps it has, and of each step asked: the case of the answer, its number, and its board.
    type Shown = (Id, u64, Vec<(u32, u64, Vec<u8>)>);
    let shown = postcard::take_from_bytes::<Shown>(&read.output);
    let ((.., steps), _) = shown.map_err(|_| unreadable("the run's steps"))?;
    let of_step = steps.into_iter().find(|(_, number, _)| *number == step);
    let (.., kept) = of_step.ok_or_else(kept::gone)?;
    let derivation: Option<Derivation> =
        postcard::from_bytes(&kept).map_err(|_| unreadable("the step's board"))?;
    let derivation = derivation.ok_or_else(kept::gone)?;
    let render = &derivation.render;
    let frame = Frame {
        frame: None,
        none: render.tokens == 0,
        sections: Vec::new(),
        state_text: String::new(),
        query_text: None,
        text_hash: render.text_hash,
        delta: None,
        budget_tokens: derivation.room.cap,
        rendered_tokens: render.tokens,
        cut: render.cut.clone(),
    };
    let more = FrameMore {
        sources: sources_of(&derivation),
        derivation: Some(derivation),
        ..FrameMore::default()
    };
    Ok(FrameAnswer {
        plain: frame,
        view: Some(more),
    })
}

/// Every row a recorded view was made from.
fn sources_of(derivation: &Derivation) -> Vec<RowKey> {
    let rows = derivation.blocks.iter().flat_map(|block| &block.sources);
    let rows: std::collections::BTreeSet<RowKey> = rows.cloned().collect();
    rows.into_iter().collect()
}

/// A block as a frame shows it before anything was drawn of it.
pub(crate) fn unseen(view: &View, planned: PlannedBlock, read: &sources::Read) -> BlockSeen {
    BlockSeen {
        sized_by: view.sized_by(&planned),
        planned,
        state: crate::forms::BlockState::Included,
        sources: read.behind.clone(),
        total: read.total,
        read: u32::try_from(read.rows.len()).unwrap_or(u32::MAX),
        lines: 0,
        whole_tokens: 0,
        tokens: 0,
    }
}

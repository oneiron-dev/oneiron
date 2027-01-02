//! Part 4 of a window, the board: STATE ONLY (pins, worlds, tasks, marks and whatever the reader's own view holds;
//! never a summary), by `board.frame.peek`, the read twin of `board.frame.build` that keeps no frame. A window is a read
//! and writes nothing, so what the board says of WHY it is as it is goes to the one try that sends the window, which
//! keeps it with the reply it brought.
//!
//! The view is fitted to the window of the model this call goes to: the first offer the router names able for it, asked
//! again at every try, so another route has its own figure. No name of a model is read for it.

use super::encode;
use crate::forms::agentdef::FacetResolvedOut;
use crate::forms::{
    Bind, BoardAsked, BoardFrame, BoardPart, CallKind, OffersAsked, OffersWithContexts, SeatRun,
};
use crate::outside;
use crate::steps::KeptStep;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, CoreCalls, InnerCall};
use std::collections::BTreeSet;

/// The id of the step a board frame is peeked for: the run and the step's number.
const BOARD_STEP: Purpose = Purpose::new("loop.board.step");

/// The board as one window carries it.
#[derive(Default)]
pub(super) struct Board {
    /// The blocks that stand before the talk, rendered.
    pub(super) prefix: Option<String>,
    /// The others, rendered: after the steps.
    pub(super) state: Option<String>,
    /// The rows its lines name.
    pub(super) rows: Vec<RowKey>,
    pub(super) record: Option<Rode>,
}

impl Board {
    pub(super) fn rode(&self) -> bool {
        self.prefix.is_some() || self.state.is_some()
    }
}

/// What the board said of the frame a window carries.
pub(crate) struct Rode {
    /// Why it is as it is, in the board's own form: this pack keeps the bytes and reads none.
    pub(crate) record: Vec<u8>,
    /// Every row it was made from.
    pub(crate) sources: Vec<RowKey>,
}

// ---- NAMES[context-board]: what stands after the plain forms of a peek (`ViewAsked`, `FrameMore`); no crate holds it ----

/// The byte that says a late part follows a plain form.
const FOLLOWS: u8 = 1;

/// After the board's `Frame`: the byte, then the late part up to its record: the prefix, no plan of a start, and the rows
/// it was made from. What follows is the record.
type AfterFrame = (u8, String, Option<()>, Vec<RowKey>);

/// The last field of what a peek is asked, the facet it is for: nothing at all for none, so that those bytes are what they
/// were; else an option that holds it, its fields in the board's order. It is for the facet's skills and its lane of
/// memory; the prompt tells its frames from those of its siblings.
fn for_the_facet(facet: Option<&FacetResolvedOut>) -> Vec<u8> {
    let Some(facet) = facet else {
        return Vec::new();
    };
    let stamp = &facet.stamp;
    let skills = facet.effective_skills.iter().map(|skill| &skill.name);
    encode(&Some((
        stamp.person,
        &stamp.facet_id,
        stamp.facet_key,
        &stamp.display_name,
        &facet.effective_prompt,
        Some(skills.collect::<BTreeSet<_>>()),
        facet.memory_sharing,
        facet.revision,
    )))
}

/// The window of the model a call bound so goes to, and the offer that names it. None: the read is refused, no offer is
/// able, or the model's row states none.
fn window(core: &dyn CoreCalls, bind: &Bind) -> Option<(u64, String)> {
    let offers = OffersAsked {
        bind: bind.clone(),
        kind: CallKind::Generate,
    };
    let asked = ActInput {
        args: encode(&offers),
        ..ActInput::default()
    };
    let answer = core.call_verb(&outside::MODEL_OFFERS, &asked.encode());
    let InnerCall::Done(bytes) = answer else {
        return None;
    };
    let (shown, _) = postcard::take_from_bytes::<OffersWithContexts>(&bytes).ok()?;
    let able = shown.offers.offers.able;
    let (first, tokens) = (able.into_iter().next()?, *shown.contexts.first()?);
    (tokens > 0).then_some((tokens, first.offer))
}

/// The board for the step this window is built for, at the call's place and for the reader the act is for. A board with
/// nothing to read (`none`), or a refused peek, adds no part; the first still says why, where the reader's own view had
/// a part in it.
pub(super) fn peek(
    core: &dyn CoreCalls,
    run: &SeatRun,
    kept: &[KeptStep],
    source: &RowKey,
    bind: &Bind,
    opened: Option<Moment>,
    facet: Option<&FacetResolvedOut>,
) -> Board {
    let step = match kept.last() {
        Some(last) if last.closed.is_none() => last.step,
        Some(last) => last.step + 1,
        None => 0,
    };
    let asked = BoardAsked {
        run: run.id,
        step: Id::of(BOARD_STEP, &[&run.id.to_stored(), &step.to_be_bytes()]),
        turn: Some(source.clone()),
        part: BoardPart::State,
        message: None,
        budget_tokens: None,
        base: None,
        filler: None,
    };
    // The view of a turn, with why it is so; the turn's number is not known here, no template is laid over it, and the
    // call says nothing of it (four empty lists).
    let (of_a_turn, explain) = (0_u32, true);
    let (turn, template) = (None::<u64>, None::<()>);
    let room = window(core, bind);
    let view = (of_a_turn, explain, room, turn, opened, template, [0_u8; 4]);
    let mut args = encode(&(asked, FOLLOWS, view));
    args.extend(for_the_facet(facet));
    // The board acts at the call's place (its verbs refuse a place named in the frame).
    let input = ActInput {
        args,
        ..ActInput::default()
    };
    let answer = core.call_verb(&outside::BOARD_FRAME_PEEK, &input.encode());
    let InnerCall::Done(bytes) = answer else {
        return Board::default();
    };
    let Ok((frame, rest)) = postcard::take_from_bytes::<BoardFrame>(&bytes) else {
        return Board::default();
    };
    let text = |text: String| Some(text).filter(|text| !text.trim().is_empty());
    // A board from before its views ends with the frame.
    let late = postcard::take_from_bytes::<AfterFrame>(rest).ok();
    let (prefix, record) = match late {
        Some(((FOLLOWS, prefix, _, sources), record)) => {
            let record = record.to_vec();
            (text(prefix), Some(Rode { record, sources }))
        }
        _ => (None, None),
    };
    if frame.none {
        // Nothing was there to show. Where the reader's own view asked for something, its record says why.
        let record = record.filter(|rode| !rode.sources.is_empty());
        return Board {
            record,
            ..Board::default()
        };
    }
    let sections = frame.sections.into_iter();
    let of_state = sections.filter(|section| section.part == BoardPart::State);
    let lines = of_state.flat_map(|section| section.lines);
    let rows = lines.filter_map(|line| line.row).collect();
    Board {
        prefix,
        state: text(frame.state_text),
        rows,
        record,
    }
}

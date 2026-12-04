//! The ONE place where a verb's plan meets the rows of a conversation. Every verb does first what needs no stored
//! turn (it decodes its form, runs the checks of the input alone, reads the pack's own rows) and hands its ask here.

use super::{Call, refuse};
use crate::forms::{AskAgainArgs, HeadMoveArgs, LinkOriginArgs, PostArgs, SessionCloseArgs};
use crate::turn_plan::{self, Ceilings, PlanRefused, PostAsk};
use crate::words;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Draft, RowKey};
use core_pack_api::{ActContext, Answer};

/// What a verb asks of the kept rows. The fields are read by the keeper's run (`keep`).
#[allow(dead_code)]
pub(crate) enum Ask {
    /// A turn to write, or further messages of one. `stream`: the post hands over a stream's saved text.
    Post { ask: Box<PostAsk>, stream: Option<StreamRows> },
    AskAgain(AskAgainArgs),
    HeadMove(HeadMoveArgs),
    SessionClose(SessionCloseArgs),
    LinkOrigin(LinkOriginArgs),
    /// One of the six reads, of this room.
    Read(Id),
}

/// What the batch of a post that hands over a stream's saved text does with the stream's own rows, in the SAME
/// commit as the turn's rows. An end drops them all and disarms the deadline; a flush drops the saved parts, puts
/// the stream's row and its one kept part again, and arms the deadline again.
#[allow(dead_code)]
pub(crate) struct StreamRows {
    /// The stream row's own place: the turn is written there, never at a caller's wider place.
    pub place: Place,
    pub dropping: Vec<RowKey>,
    pub putting: Vec<Draft>,
    pub disarming: Option<RowKey>,
    pub arming: Option<(RowKey, Moment)>,
    /// The answer IN PLACE of the post when `turn_plan::plan_hand_over` says `Dropped` (a cancel: the stream's rows
    /// deleted, nothing posted) or `Waits` (the idle firing: the same deadline armed again). `None` for a finish
    /// and a flush, which the plan refuses.
    pub writer_left: Option<Answer>,
}

impl Ask {
    /// The ask of `talk.turn.post`: the writer is the proved actor, the moment the act's.
    pub(crate) fn post(cx: &ActContext, args: &PostArgs, ceilings: Ceilings) -> Result<Ask, Refusal> {
        turn_plan::check_ask(&args.placing, &args.parts, false, ceilings).map_err(refused)?;
        let ask = PostAsk { writer: cx.actor.id, at: cx.at, act: cx.act, placing: args.placing.clone(), parts: args.parts.clone(), end: args.end, asks_again: None, may_be_empty: false, from_stream: None };
        Ok(Ask::Post { ask: Box::new(ask), stream: None })
    }

    fn what(&self) -> &'static str {
        match self {
            Ask::Post { .. } => "the turn and its messages are planned and not written",
            Ask::AskAgain(_) => "the request turn is not written",
            Ask::HeadMove(_) => "the head is not moved",
            Ask::SessionClose(_) => "the session is not closed",
            Ask::LinkOrigin(_) => "the origin is not linked",
            Ask::Read(_) => "no turn can be read",
        }
    }
}

/// A plan's refusal, as the body answers it: the declared word and the rule's text.
pub(crate) fn refused(refusal: PlanRefused) -> Refusal {
    refuse(refusal.word(), refusal.reason())
}

/// The rows of a conversation, read and written.
// NEED[G50] NEED[ROSTER]: the keeper's run fills this ONE function and changes no verb. For a write it reads what
// stands (`turn_plan::Standing`: the room's turns and this machine's `talk.head` through the view, the roster
// through the scoped roster read), calls the plan (`turn_plan::plan_post`; for a stream's text,
// `turn_plan::plan_hand_over`, and answers `StreamRows::writer_left` when it says so; for `Ask::AskAgain`,
// `turn_plan::ask_again` first; for `Ask::HeadMove`, `turn_plan::plan_head_move`), and answers the batch: the
// core's rows through the keeper, `talk.head` and `talk.line` (declared then), the expectations of
// `PostPlan::expects_no_answer` and of `PostPlan::expects_rows` (each one through `ExpectedRow::in_the_store`: the
// stream's row, this machine's head row and a turn's tail row, each at the VERSION this act read, or absent), the
// tail row of `PostPlan::tail` put at `turn_plan::tail_key` (`talk.turn.tail`, declared then: derived, the last
// order as a number), and for a stream (`StreamRows`) its rows dropped and put, its deadline disarmed or armed
// again, the turn written at the stream row's own place; then the receipt's word (a flush ends in
// `talk.arriving`). When a stream's writer is no longer on the roster, a finish and a flush are refused
// (`talk.not_in_room`; nothing of the stream is dropped), a cancel deletes the stream's rows and posts nothing, and
// the idle firing arms the same deadline again, so the text is posted at the first firing after the writer is of
// the room again; it goes with the writer's erase. For a read it cuts a page with `room_pages`, `quote_strips`
// and `conversation_shape`. A stream that
// `regenerates` is checked here at its end; the old code also checked it at its opening (old FIX 3152), which
// `talk.stream.begin` owes once turns can be read.
// NEED[MADE-WITH]: `talk.read.turn_models` names the model of each TURN, so it needs the turn (G50). The core now
// writes the model on the receipt of the act (`Receipt::made_with`), and a row names its act (`Stamp::basis`), but
// the contract hands a body no read of a receipt (need TALK-N4). The keeper's run answers, for each turn of the
// page, what that read says of the act that wrote the turn's first message; until then `model: None`. It reads no
// row of another pack for it.
// CHOICE[S1-Q1]: A, this pack is the one writer of the four kinds; until the core admits it, nothing is written.
pub(crate) fn keep(_call: &Call<'_>, ask: Ask) -> Result<Answer, Refusal> {
    Err(refuse(words::KEEPER_MISSING, format!("the core does not yet admit this pack as the writer of a conversation's rows: {}", ask.what())))
}

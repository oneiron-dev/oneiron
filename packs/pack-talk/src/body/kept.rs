//! The ONE place where a verb's plan meets the rows of a conversation. Every verb does first what needs no stored
//! turn (it decodes its form, runs the checks of the input alone, reads the pack's own rows) and hands its ask here.

use super::{Call, refuse};
use crate::forms::{AskAgainArgs, HeadMoveArgs, LinkOriginArgs, PostArgs, SessionCloseArgs};
use crate::turn_plan::{self, Ceilings, PlanRefused, PostAsk};
use crate::words;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActContext, Answer};

/// What a verb asks of the kept rows. The fields are read by the keeper's run (`keep`).
#[allow(dead_code)]
pub(crate) enum Ask {
    /// A turn to write. A stream's end also drops the stream's rows and its deadline in the same commit.
    Post { ask: Box<PostAsk>, dropping: Vec<RowKey>, disarming: Option<RowKey> },
    AskAgain(AskAgainArgs),
    HeadMove(HeadMoveArgs),
    SessionClose(SessionCloseArgs),
    LinkOrigin(LinkOriginArgs),
    /// One of the six reads, of this room.
    Read(Id),
}

impl Ask {
    /// The ask of `talk.turn.post`: the writer is the proved actor, the moment the act's.
    pub(crate) fn post(cx: &ActContext, args: &PostArgs, ceilings: Ceilings) -> Result<Ask, Refusal> {
        turn_plan::check_ask(&args.placing, &args.parts, false, ceilings).map_err(refused)?;
        let ask = PostAsk { writer: cx.actor.id, at: cx.at, act: cx.act, placing: args.placing.clone(), parts: args.parts.clone(), end: args.end, asks_again: None, may_be_empty: false, from_stream: None };
        Ok(Ask::Post { ask: Box::new(ask), dropping: Vec::new(), disarming: None })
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
// through the scoped roster read), calls the plan (`turn_plan::plan_post`; for `Ask::AskAgain`,
// `turn_plan::ask_again` first; for `Ask::HeadMove`, `turn_plan::plan_head_move`), and answers the batch: the
// core's rows through the keeper, `talk.head` and `talk.line` (declared then), the expectations of
// `PostPlan::expects_no_answer` and of `PostPlan::expects_rows` (the stream's row at the version its end read, as
// `Expected::Version` at `stream_text::stream_key`; the last message of a turn gone on with), the rows of `dropping` deleted, the deadline of `disarming` disarmed, the receipt's
// word. For a read it cuts a page with `room_pages`, `quote_strips` and `conversation_shape`. A stream that
// `regenerates` is checked here at its end; the old code also checked it at its opening (old FIX 3152), which
// `talk.stream.begin` owes once turns can be read.
// NEED[MADE-WITH]: `talk.read.turn_models` answers `model: None` for every turn until the core marks the model
// that made a row; it reads no row of another pack for it.
// CHOICE[S1-Q1]: A, this pack is the one writer of the four kinds; until the core admits it, nothing is written.
pub(crate) fn keep(_call: &Call<'_>, ask: Ask) -> Result<Answer, Refusal> {
    Err(refuse(words::KEEPER_MISSING, format!("the core does not yet admit this pack as the writer of a conversation's rows: {}", ask.what())))
}

//! Compiled body of the `dispatch` pack (`dispatch.spawn`, CoreOnly `dispatch.step`,
//! `dispatch.wake`, `dispatch.advance`, internal self-only `dispatch.cursor.move`, and the read
//! `dispatch.inbox`, plus team validation, launch and outcome recording).

pub mod advance;
mod exhaust;
pub mod inbox;
pub(crate) mod lanes;
pub mod seat;
pub mod spawn;
pub mod step;
mod team_recipe;
pub mod wake;

use crate::{kinds, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{KindDecl, RowIndex, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint,
    Pin, WorkTry, read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct AgentDispatch {
    declaration: Declaration,
}

pub fn body() -> AgentDispatch {
    AgentDispatch {
        declaration: crate::declaration(),
    }
}

impl AgentDispatch {
    fn cursor_kind(&self) -> &KindDecl {
        self.declaration
            .kinds
            .iter()
            .find(|k| k.name == kinds::CURSOR)
            .expect("dispatch declares dispatch.cursor")
    }
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain dispatch form encodes")
}

pub(crate) fn decode_exact<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    let (val, rest) = postcard::take_from_bytes::<T>(bytes).map_err(|_| {
        Refusal::new(
            words::UNREADABLE,
            format!("{what} does not decode as its form"),
        )
    })?;
    if !rest.is_empty() {
        return Err(Refusal::new(
            words::UNREADABLE,
            format!("{what} carries trailing bytes"),
        ));
    }
    Ok(val)
}

impl CompiledBody for AgentDispatch {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name == &verbs::STEP {
            let tried = WorkTry::read(input)?;
            return step::run_step(cx, view, core, self.cursor_kind(), &tried);
        }
        let verb = self
            .declaration
            .verbs
            .iter()
            .find(|v| &v.name == name)
            .ok_or_else(|| {
                Refusal::new(words::UNREADABLE, format!("{name} is no verb of this pack"))
            })?;
        let args = read_input(verb, &cx.place, input)?.args;
        if name == &verbs::SPAWN {
            return spawn::run_spawn(cx, view, core, &args);
        }
        if name == &verbs::TEAM_VALIDATE {
            return team_recipe::validate(cx, core, decode_exact(&args, name.as_str())?);
        }
        if name == &verbs::TEAM_LAUNCH {
            return team_recipe::launch(cx, view, core, decode_exact(&args, name.as_str())?);
        }
        if name == &verbs::TEAM_RECORD_OUTCOME {
            return team_recipe::record_outcome(
                cx,
                view,
                core,
                decode_exact(&args, name.as_str())?,
            );
        }
        if name == &verbs::WAKE {
            return wake::run_wake(cx, view, core, self.cursor_kind(), &args);
        }
        if name == &verbs::ADVANCE {
            return advance::run_advance(cx, view, core, self.cursor_kind(), &args);
        }
        if name == &verbs::CURSOR_MOVE {
            return advance::run_cursor_move(cx, view, core, self.cursor_kind(), &args);
        }
        if name == &verbs::INBOX {
            return inbox::run_inbox(cx, view, core, &args);
        }
        if name == &verbs::EXHAUST {
            return exhaust::read(cx, view, core, decode_exact(&args, "dispatch.exhaust")?);
        }
        if name == &verbs::FORKS_LIST {
            return lanes::run_list(cx, view, core, decode_exact(&args, name.as_str())?);
        }
        if name == &verbs::LANE_CLAIM {
            return lanes::run_claim(cx, view, core, decode_exact(&args, name.as_str())?);
        }
        if name == &verbs::LANE_RENEW {
            return lanes::run_renew(cx, view, core, decode_exact(&args, name.as_str())?);
        }
        if name == &verbs::LANE_SETTLE {
            return lanes::run_settle(cx, view, core, decode_exact(&args, name.as_str())?);
        }
        if name == &verbs::FORK_TRANSITION {
            return lanes::run_transition(cx, view, core, decode_exact(&args, name.as_str())?);
        }
        if name == &verbs::SEAT_INFO {
            return seat::info(cx, core, decode_exact(&args, "dispatch.seat_info")?);
        }
        if name == &verbs::SEAT_NOTE {
            return seat::note(cx, view, core, decode_exact(&args, "dispatch.seat_note")?);
        }
        if name == &verbs::NOTIFY {
            return wake::run_notify(cx, view, core, self.cursor_kind(), &args);
        }
        Err(Refusal::new(
            words::UNREADABLE,
            format!("{name} has no entry in this body"),
        ))
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Continue])
    }

    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        use crate::forms::*;
        use core_pack_api::notifier::Notice;

        fn exact<T: DeserializeOwned>(args: &[u8]) -> bool {
            matches!(postcard::take_from_bytes::<T>(args), Ok((_, [])))
        }

        type Reader = fn(&[u8]) -> bool;
        const READERS: &[(Name, Reader)] = &[
            (verbs::SPAWN, |args| spawn::decode(args).is_ok()),
            (verbs::TEAM_VALIDATE, exact::<TeamValidateArgs>),
            (verbs::TEAM_LAUNCH, exact::<TeamLaunchArgs>),
            (verbs::TEAM_RECORD_OUTCOME, exact::<TeamOutcomeInput>),
            (verbs::WAKE, exact::<WakeArgs>),
            (verbs::ADVANCE, exact::<AdvanceRequest>),
            (verbs::CURSOR_MOVE, exact::<CursorMove>),
            (verbs::INBOX, exact::<InboxArgs>),
            (verbs::EXHAUST, exact::<ExhaustArgs>),
            (verbs::FORKS_LIST, exact::<ForksListArgs>),
            (verbs::LANE_CLAIM, exact::<LaneClaimArgs>),
            (verbs::LANE_RENEW, exact::<LaneRenewArgs>),
            (verbs::LANE_SETTLE, exact::<LaneSettleArgs>),
            (verbs::FORK_TRANSITION, exact::<ForkLifecycleArgs>),
            (verbs::SEAT_INFO, exact::<SeatInfoArgs>),
            (verbs::SEAT_NOTE, exact::<SeatNote>),
            (verbs::NOTIFY, exact::<Notice>),
        ];
        let Some((_, read)) = READERS.iter().find(|(name, _)| name == verb) else {
            return true;
        };
        let Ok((frame, [])) = postcard::take_from_bytes::<ActInput>(input) else {
            return false;
        };
        frame.place.is_none() && read(&frame.args)
    }

    fn row_indexes(&self) -> Vec<RowIndex> {
        vec![wake::WAKES_BY_AGENT, lanes::OPEN_FORKS]
    }
}

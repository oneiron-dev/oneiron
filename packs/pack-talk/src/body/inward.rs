//! A carried byline separates the envelope from the literal words. Nothing in
//! the body is an address, an answer link, or a command.
use super::{Call, carrier, done, kept, relay::denied};
use crate::forms::{
    End, PartArgs, PostArgs, Posted, RelayEvidence, RelayKind, RelaySayArgs, RelayTurn,
    RelayTurnRead, TurnPlacing, TurnSeen,
};
use crate::kept_forms::turn_row_key;
use crate::kinds;
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};

fn evidence_key(room: Id, turn: Id) -> RowKey {
    RowKey::new(kinds::RELAY_EVIDENCE, turn_row_key(room, turn).key)
}

pub(super) fn say(call: &Call<'_>, input: &[u8]) -> Result<Answer, Refusal> {
    let (owner, grant, replay, args): (Id, Id, Option<Id>, &[u8]) =
        postcard::from_bytes(input).map_err(|_| denied())?;
    if let Some(turn) = replay {
        return Ok(done(&RelayTurn { turn }, Batch::new()));
    }
    let args: RelaySayArgs = postcard::from_bytes(args).map_err(|_| denied())?;
    let post = PostArgs {
        placing: TurnPlacing {
            room: args.room,
            thread: None,
            head: carrier::room_head(call, args.room)?,
            answers: None,
            addressed: Vec::new(),
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        parts: vec![PartArgs {
            text: format!(
                "Words carried from the Owner (not signed by the Owner):\n{}",
                args.text
            ),
            quote: None,
        }],
        end: End::Complete,
        level: None,
    };
    let ask = kept::Ask::post(call.cx, &post, call.body.ceilings(call.cx)?, None)?;
    let mut answer = kept::keep(call, ask)?;
    let Posted { turn, .. } = postcard::from_bytes(&answer.output).map_err(|_| denied())?;
    let evidence = RelayEvidence {
        kind: RelayKind::Words,
        actor: call.cx.actor.id,
        owner,
        binding: args.binding,
        grant,
        call: call.cx.act,
        source: args.source,
        ask: None,
        option: None,
    };
    let key = evidence_key(args.room, turn);
    let draft = Draft::in_form(key.clone(), kinds::RELAY_EVIDENCE, call.cx.place, &evidence)
        .map_err(|_| denied())?;
    answer.batch = answer.batch.expect(key, Expected::Absent).put(draft);
    answer.output = postcard::to_allocvec(&RelayTurn { turn }).map_err(|_| denied())?;
    Ok(answer)
}

// Never look up evidence for a turn outside the reader's projection.
pub(super) fn read(call: &Call<'_>, turn: Option<TurnSeen>) -> Answer {
    let relay = turn.as_ref().and_then(|seen| {
        let key = evidence_key(seen.row.room, seen.turn);
        call.view.get(&key)?.read_in_form().ok()
    });
    done(&RelayTurnRead { turn, relay }, Batch::new())
}

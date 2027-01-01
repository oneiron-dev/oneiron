//! A carried byline separates the envelope from the literal words. Nothing in
//! the body is an address, an answer link, or a command.
use super::{Call, carrier, done, kept, refuse, relay, relay::denied};
use crate::forms::{
    Addressed, CARRIED_WORDS, End, PartArgs, PostArgs, Posted, RelayEvidence, RelayKind,
    RelayPressArgs, RelaySayArgs, RelayTurn, RelayTurnRead, TurnMark, TurnPlacing, TurnSeen,
};
use crate::kept_forms::turn_row_key;
use crate::{kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};

fn evidence_key(room: Id, turn: Id) -> RowKey {
    RowKey::new(kinds::RELAY_EVIDENCE, turn_row_key(room, turn).key)
}

fn carried_ask(
    call: &Call<'_>,
    room: Id,
    text: String,
    reply: Option<(Id, Id)>,
) -> Result<kept::Ask, Refusal> {
    let (answers, addressed, mark) = match reply {
        Some((last_msg, lead)) => (
            Some(last_msg),
            vec![Addressed::Person(lead)],
            Some(TurnMark::Carried),
        ),
        None => (None, Vec::new(), None),
    };
    let post = PostArgs {
        placing: TurnPlacing {
            room,
            thread: None,
            head: carrier::room_head(call, room)?,
            answers,
            addressed,
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        parts: vec![PartArgs { text, quote: None }],
        end: End::Complete,
        level: None,
    };
    kept::Ask::post(call.cx, &post, call.body.ceilings(call.cx)?, mark)
}

fn record(
    call: &Call<'_>,
    room: Id,
    mut answer: Answer,
    evidence: RelayEvidence,
) -> Result<Answer, Refusal> {
    let Posted { turn, .. } = postcard::from_bytes(&answer.output).map_err(|_| denied())?;
    let key = evidence_key(room, turn);
    let draft = Draft::in_form(key.clone(), kinds::RELAY_EVIDENCE, call.cx.place, &evidence)
        .map_err(|_| denied())?;
    answer.batch = answer.batch.expect(key, Expected::Absent).put(draft);
    answer.output = postcard::to_allocvec(&RelayTurn { turn }).map_err(|_| denied())?;
    Ok(answer)
}

pub(super) fn say(call: &Call<'_>, input: &[u8]) -> Result<Answer, Refusal> {
    let (owner, grant, replay, args): (Id, Id, Option<Id>, &[u8]) =
        postcard::from_bytes(input).map_err(|_| denied())?;
    if let Some(turn) = replay {
        return Ok(done(&RelayTurn { turn }, Batch::new()));
    }
    let args: RelaySayArgs = postcard::from_bytes(args).map_err(|_| denied())?;
    let text = format!("{CARRIED_WORDS}\n{}", args.text);
    let answer = kept::keep(call, carried_ask(call, args.room, text, None)?)?;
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
    record(call, args.room, answer, evidence)
}

pub(super) fn press(call: &Call<'_>, input: &[u8]) -> Result<Answer, Refusal> {
    let (owner, grant, replay, args): (Id, Id, Option<Id>, &[u8]) =
        postcard::from_bytes(input).map_err(|_| denied())?;
    if let Some(turn) = replay {
        return Ok(done(&RelayTurn { turn }, Batch::new()));
    }
    let args: RelayPressArgs = postcard::from_bytes(args).map_err(|_| denied())?;
    let bound = relay::load_verified_binding(call, args.room, args.binding)?;
    let binding = &bound.binding;
    if binding.giver != owner || binding.grant != grant || binding.route != args.source.route {
        return Err(denied());
    }
    let open = relay::eligible_choice_for_press(call, &bound, args.ask)?;
    let chosen = open
        .stored
        .options
        .into_iter()
        .find(|opt| opt.id == args.option)
        .ok_or_else(|| refuse(words::RELAY_BAD_OPTION, "unknown choice option".into()))?;
    let text = format!(
        "answer to ask {} (ask, carried, not signed by the Owner): {}: {}",
        args.ask.to_hex(),
        chosen.id,
        chosen.then
    );
    let reply = Some((open.last_msg, binding.lead));
    let kept::Ask::Post { ask, .. } = carried_ask(call, args.room, text, reply)? else {
        return Err(denied());
    };
    let mut answer = kept::keep(
        call,
        kept::Ask::Press {
            ask,
            lead: binding.lead,
            choice_turn: args.ask,
        },
    )?;
    answer.batch = answer.batch.and(open.as_read);
    let evidence = RelayEvidence {
        kind: RelayKind::Press,
        actor: call.cx.actor.id,
        owner,
        binding: args.binding,
        grant,
        call: call.cx.act,
        source: args.source,
        ask: Some(args.ask),
        option: Some(chosen.id),
    };
    record(call, args.room, answer, evidence)
}

// Never look up evidence for a turn outside the reader's projection.
pub(super) fn read(call: &Call<'_>, mut turn: Option<TurnSeen>) -> Answer {
    if let Some(turn) = &mut turn {
        super::imported::link(call, turn);
        super::reactions::mark(call, std::slice::from_mut(turn));
    }
    let turn_files = super::turn_files::beside(call, turn.as_slice());
    let relay = turn.as_ref().and_then(|seen| {
        let key = evidence_key(seen.row.room, seen.turn);
        call.view.get(&key)?.read_in_form().ok()
    });
    let read = RelayTurnRead {
        turn,
        relay,
        turn_files,
    };
    done(&read, Batch::new())
}

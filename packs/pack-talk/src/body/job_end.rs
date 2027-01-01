//! Unbound and bound `talk.turn.job_end`: plain `PostArgs` keeps the existing unbound path;
//! `PostArgs` followed by the four bound ids verifies caller, report bytes, named act,
//! visible request note writer, and active room membership without reading any roster.
//! A pack is in no room and is shown no roster: the one person its own job end is for is
//! looked for in the room by the core, as the bound lead is.

use super::kept::{self, Ask};
use super::{Call, REQUEST_ANSWER, refuse};
use crate::forms::{Addressed, BoundJobEnd, End, PostArgs, TurnMark};
use crate::words;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::{EntityBody, TABLE_ENTITY};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, Answer, InnerCall};
use serde::Deserialize;

const GPU_DELIVERY: Name = Name::new("gpu.result.delivery");
const GATE_CALL: Purpose = Purpose::new("gate.call");
const VERDICT_MAX_BYTES: usize = 256;

#[derive(Deserialize)]
enum WireDelivery {
    Due,
    Unknown,
    Applied { _receipt: Id, _turn: Id },
}

#[derive(Deserialize)]
struct WireReport {
    id: Id,
    order: Id,
    call: String,
    args: Vec<u8>,
    _status: WireDelivery,
}

fn invalid(why: &str) -> Refusal {
    refuse(words::INVALID_JOB_END, why.into())
}

fn unreadable(why: &str) -> Refusal {
    refuse(words::INPUT_UNREADABLE, why.into())
}

pub(crate) fn call(call: &Call<'_>, raw: &[u8]) -> Result<Answer, Refusal> {
    let (post, tail) = postcard::take_from_bytes::<PostArgs>(raw)
        .map_err(|_| unreadable("the arguments of talk.turn.job_end do not decode"))?;
    if tail.is_empty() {
        return post_unbound(call, post);
    }
    let ((order, request, result, report), rest) =
        postcard::take_from_bytes::<(Id, Id, Id, Id)>(tail)
            .map_err(|_| unreadable("bound talk.turn.job_end tail does not decode"))?;
    if !rest.is_empty() {
        return Err(unreadable(
            "bound talk.turn.job_end tail carries unexpected trailing bytes",
        ));
    }
    let bound = BoundJobEnd {
        post,
        order,
        request,
        result,
        report,
    };
    post_bound(call, bound, raw)
}

fn post_unbound(call: &Call<'_>, mut args: PostArgs) -> Result<Answer, Refusal> {
    if args.placing.head.is_none() && args.placing.thread.is_none() {
        args.placing.head = super::carrier::room_head(call, args.placing.room)?;
    }
    let ask = Ask::post(
        call.cx,
        &args,
        call.body.ceilings(call.cx)?,
        Some(TurnMark::JobEnd),
    )?;
    let room = args.placing.room;
    let ask = match (ask, args.placing.addressed.as_slice()) {
        (Ask::Post { ask, .. }, [Addressed::Person(lead)])
            if call.cx.actor.person_id().is_none() && call.core.room_has_member(room, *lead) =>
        {
            Ask::Bound { ask, lead: *lead }
        }
        (ask, _) => ask,
    };
    kept::keep(call, ask)
}

fn check_bound_shape(bound: &BoundJobEnd) -> Result<Id, Refusal> {
    let placing = &bound.post.placing;
    if placing.thread.is_some()
        || placing.head.is_some()
        || placing.answers.is_some()
        || placing.once_for.is_some()
        || placing.continues.is_some()
        || placing.regenerates.is_some()
        || placing.started_session.is_some()
        || bound.post.level.is_some()
        || bound.post.end != End::Complete
    {
        return Err(invalid("bound job_end post shape is not canonical"));
    }
    let [Addressed::Person(lead)] = placing.addressed.as_slice() else {
        return Err(invalid(
            "bound job_end must address exactly the sole bound lead",
        ));
    };
    let [part] = bound.post.parts.as_slice() else {
        return Err(invalid("bound job_end must carry exactly one message part"));
    };
    if part.quote.is_some() {
        return Err(invalid("bound job_end must not carry a quote"));
    }
    let prefix = format!(
        "{REQUEST_ANSWER}{} (job): {}\n",
        bound.request.to_hex(),
        bound.result.to_hex()
    );
    let Some(verdict) = part.text.strip_prefix(&prefix) else {
        return Err(invalid(
            "bound job_end first line does not match the frozen format",
        ));
    };
    if verdict.trim().is_empty()
        || verdict.len() > VERDICT_MAX_BYTES
        || verdict.contains('\n')
        || verdict.contains('\r')
        || verdict.bytes().any(|b| b == 0)
    {
        return Err(invalid(
            "bound job_end verdict must be one bounded non-empty line",
        ));
    }
    Ok(*lead)
}

fn fetch_bound_report(call: &Call<'_>, order: Id) -> Result<Result<WireReport, Answer>, Refusal> {
    let args =
        postcard::to_allocvec(&order).map_err(|_| invalid("bound order id failed to encode"))?;
    let frame = ActInput {
        args,
        ..ActInput::default()
    }
    .encode();
    match call.core.call_verb(&GPU_DELIVERY, &frame) {
        InnerCall::Held(held) => Ok(Err(Answer::waiting_on(held))),
        InnerCall::Done(bytes) => {
            let found: Option<WireReport> = postcard::from_bytes(&bytes)
                .map_err(|_| invalid("gpu.result.delivery answer did not decode"))?;
            let report = found.ok_or_else(|| invalid("bound order has no published report"))?;
            Ok(Ok(report))
        }
        InnerCall::Refused(r) if r.word.is_under(&Name::new("grant")) => Err(r),
        InnerCall::Refused(_) => Err(invalid("bound order delivery is not authorized here")),
        InnerCall::DoneNotAtHand(_) => Err(invalid("bound order delivery answer was not at hand")),
    }
}

fn check_visible_request(call: &Call<'_>, request: Id, lead: Id) -> Result<(), Refusal> {
    let key = RowKey::by_id(TABLE_ENTITY, request);
    let note = call
        .core
        .memory()
        .read_row(call.view, &key)
        .ok_or_else(|| invalid("bound request note is not visible to this caller"))?;
    if note.kind.as_str() != "notes.note" || note.place != call.cx.place || note.stamp.who != lead {
        return Err(invalid("bound request note writer or place does not match"));
    }
    let body = note
        .read::<EntityBody>()
        .ok_or_else(|| invalid("bound request note body does not read"))?;
    let tags = body
        .fields
        .get("tags")
        .ok_or_else(|| invalid("bound request note lacks tags"))?;
    if !["request", "request-job"]
        .iter()
        .all(|want| tags.lines().any(|tag| tag == *want))
    {
        return Err(invalid("bound request note is not tagged as a job request"));
    }
    Ok(())
}

fn post_bound(call: &Call<'_>, mut bound: BoundJobEnd, raw: &[u8]) -> Result<Answer, Refusal> {
    if call.core.called_by_a_body() {
        return Err(invalid(
            "bound job_end must be called directly by its carrier",
        ));
    }
    let caller = call
        .cx
        .actor
        .person_id()
        .ok_or_else(|| invalid("bound job_end caller must be a proved person"))?;
    if call.cx.for_whom != Holder::person(caller) {
        return Err(invalid("bound job_end does not allow a for_whom override"));
    }
    let lead = check_bound_shape(&bound)?;
    let report = match fetch_bound_report(call, bound.order)? {
        Ok(report) => report,
        Err(wait) => return Ok(wait),
    };
    let expected_suffix = format!("/{}", bound.order.to_hex());
    let expected_act = Id::of(GATE_CALL, &[report.call.as_bytes()]);
    if report.id != bound.report
        || report.order != bound.order
        || report.args != raw
        || !report.call.starts_with("job-end/")
        || !report.call.ends_with(&expected_suffix)
        || call.cx.act != expected_act
    {
        return Err(invalid(
            "bound job_end does not match the frozen report or named act",
        ));
    }
    check_visible_request(call, bound.request, lead)?;
    let room = bound.post.placing.room;
    if !call.core.room_has_member(room, lead) || !call.core.room_has_member(room, caller) {
        return Err(invalid(
            "bound room membership does not stand at this place",
        ));
    }
    bound.post.placing.head = super::carrier::room_head(call, room)?;
    let ask = match Ask::post(
        call.cx,
        &bound.post,
        call.body.ceilings(call.cx)?,
        Some(TurnMark::JobEnd),
    )? {
        Ask::Post { ask, .. } => Ask::Bound { ask, lead },
        other => other,
    };
    kept::keep(call, ask)
}

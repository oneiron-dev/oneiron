//! Narrow read-only Gate queries for compiled pack bodies: local home identity,
//! local issuer meter settlement, and a caller's own exact named call outcome.
//! No job policy, receipt listing, or roster reading lives here.

use super::GateCalls;
use crate::types::{CallId, CallReq, ReceiptEnd};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_pack_api::{ActInput, CoreCalls, InnerCall};
use core_rows::scope::Place;
use core_rows::store::View;

const HOME_IDENTITY: Name = Name::new("gate.internal.home_identity");
const METER_SETTLEMENT: Name = Name::new("gate.internal.meter_settlement");
const NAMED_CALL: Name = Name::new("gate.internal.named_call");

fn bad(why: &str) -> InnerCall {
    InnerCall::Refused(Refusal::new(crate::words::INPUT_UNREADABLE, why))
}

fn denied(why: &str) -> InnerCall {
    InnerCall::Refused(Refusal::new(crate::words::NO_SUCH_VERB, why))
}

fn encode<T: serde::Serialize>(value: &T) -> InnerCall {
    match postcard::to_allocvec(value) {
        Ok(bytes) => InnerCall::Done(bytes),
        Err(_) => bad("internal read answer failed to encode"),
    }
}

fn decode_args<T: serde::de::DeserializeOwned>(input: &[u8]) -> Result<T, InnerCall> {
    let frame: ActInput =
        postcard::from_bytes(input).map_err(|_| bad("internal read frame did not decode"))?;
    postcard::from_bytes(&frame.args).map_err(|_| bad("internal read args did not decode"))
}

pub(super) fn try_read(nested: &GateCalls<'_>, verb: &Name, input: &[u8]) -> Option<InnerCall> {
    if *verb == HOME_IDENTITY {
        Some(home_identity(nested, input))
    } else if *verb == METER_SETTLEMENT {
        Some(meter_settlement(nested, input))
    } else if *verb == NAMED_CALL {
        Some(named_call(nested, input))
    } else {
        None
    }
}

fn home_identity(nested: &GateCalls<'_>, input: &[u8]) -> InnerCall {
    if let Err(err) = decode_args::<()>(input) {
        return err;
    }
    let Ok(gate) = nested.gate.try_borrow() else {
        return InnerCall::Refused(Refusal::new(
            crate::call::words::NESTED_TOO_DEEP,
            "the Gate is already lent to a call of this body",
        ));
    };
    let vault = gate.folded.vault.vault().map(|v| v.0);
    encode(&(vault, gate.machine))
}

fn meter_settlement(nested: &GateCalls<'_>, input: &[u8]) -> InnerCall {
    let effect = match decode_args::<Id>(input) {
        Ok(effect) => effect,
        Err(err) => return err,
    };
    let Ok(gate) = nested.gate.try_borrow() else {
        return InnerCall::Refused(Refusal::new(
            crate::call::words::NESTED_TOO_DEEP,
            "the Gate is already lent to a call of this body",
        ));
    };
    let local = Holder::machine(gate.machine);
    if nested.called_by_a_body()
        || nested.header.act.actor != local
        || nested.header.act.for_whom != local
    {
        return denied("only a direct local machine act may query issuer meter settlement");
    }
    match crate::meter::read_settlement(&gate, effect, nested.place) {
        Ok(seen) => encode(&seen),
        Err(refusal) => InnerCall::Refused(refusal),
    }
}

type NamedCallArgs = (String, Name, Holder, Place, Vec<u8>, Name, Vec<u8>);
type NamedCallAnswer = (u8, Option<Id>, Vec<(Vec<u8>, Vec<u8>)>);

fn named_call(nested: &GateCalls<'_>, input: &[u8]) -> InnerCall {
    let (call_name, verb, actor, place, input_frame, changed_table, changed_prefix) =
        match decode_args::<NamedCallArgs>(input) {
            Ok(args) => args,
            Err(err) => return err,
        };
    if nested.called_by_a_body()
        || place != nested.place
        || actor != nested.header.act.actor
        || nested.header.act.for_whom != actor
    {
        return denied("named call query is scoped to the proved caller at the call place");
    }
    let Ok(gate) = nested.gate.try_borrow() else {
        return InnerCall::Refused(Refusal::new(
            crate::call::words::NESTED_TOO_DEEP,
            "the Gate is already lent to a call of this body",
        ));
    };
    let view = gate.store.snapshot();
    let call_id = CallId::of(&[call_name.as_bytes()]);
    let Some(kept) = crate::commit::find_call(&view, &call_id) else {
        return encode::<NamedCallAnswer>(&(0u8, None, Vec::new()));
    };
    let req = CallReq {
        call: call_id,
        verb: verb.clone(),
        input: input_frame,
        presented: core_people::Presented::OneMachine,
        for_whom: None,
        place,
    };
    if kept.request != crate::commit::request_digest(&req, &actor) {
        return encode::<NamedCallAnswer>(&(1u8, None, Vec::new()));
    }
    if kept.end != ReceiptEnd::Applied {
        return encode::<NamedCallAnswer>(&(2u8, None, Vec::new()));
    }
    let Some(receipt) = crate::commit::read_receipt(&view, &kept.receipt) else {
        return encode::<NamedCallAnswer>(&(2u8, None, Vec::new()));
    };
    if receipt.end != ReceiptEnd::Applied
        || receipt.call != call_id
        || receipt.actor != actor
        || receipt.for_whom != actor
        || receipt.verb != verb
        || receipt.place != place
    {
        return encode::<NamedCallAnswer>(&(2u8, None, Vec::new()));
    }
    let mut rows = Vec::new();
    for key in &receipt.changed {
        if key.table == changed_table
            && key.key.starts_with(&changed_prefix)
            && let Some(row) = view.get(key)
            && row.place == place
        {
            rows.push((key.key.clone(), row.body.clone()));
        }
    }
    encode::<NamedCallAnswer>(&(3u8, Some(receipt.id.0), rows))
}

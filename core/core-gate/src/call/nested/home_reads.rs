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
use core_rows::store::{RowKey, View};

const HOME_IDENTITY: Name = Name::new("gate.internal.home_identity");
const METER_SETTLEMENT: Name = Name::new("gate.internal.meter_settlement");
const NAMED_CALL: Name = Name::new("gate.internal.named_call");
const DETACHED_FACTS: Name = Name::new("gate.internal.detached_facts");
const ORDER_METER_BOOKING: Name = Name::new("gate.internal.order_meter_booking");
const ORDER_METER_SHORTAGE: Name = Name::new("gate.internal.order_meter_shortage");
const EFFECT_MONEY: Name = Name::new("gate.internal.effect_money");
const GPU_AUTHORITY: Name = Name::new("gate.internal.gpu_authority");
const VERIFY_OPENING_INTAKE: Name = Name::new("gate.internal.verify_opening_intake");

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
    } else if *verb == DETACHED_FACTS {
        Some(detached_facts(nested, input))
    } else if *verb == ORDER_METER_BOOKING {
        Some(order_meter_booking(nested, input))
    } else if *verb == ORDER_METER_SHORTAGE {
        Some(order_meter_shortage(nested, input))
    } else if *verb == EFFECT_MONEY {
        Some(effect_money(nested, input))
    } else if *verb == GPU_AUTHORITY {
        Some(gpu_authority(nested, input))
    } else if *verb == VERIFY_OPENING_INTAKE {
        Some(verify_opening_intake(nested, input))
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

type DetachedFactsAnswer = (
    bool,
    Option<core_decls::setting::Value>,
    Option<Id>,
    Vec<String>,
    Vec<(Place, Id, Vec<u8>)>,
    Vec<(Place, Vec<u8>)>,
    Vec<(Place, Vec<u8>)>,
    Vec<(Place, Vec<u8>)>,
    Vec<Vec<u8>>,
);

fn detached_facts(nested: &GateCalls<'_>, input: &[u8]) -> InnerCall {
    let (lead, grant_id, place) = match decode_args::<(Id, Id, Place)>(input) {
        Ok(args) => args,
        Err(err) => return err,
    };
    if nested.pack.as_str() != "gpu" || place != nested.place {
        return denied("detached facts query is scoped to pack gpu at its call place");
    }
    let Ok(gate) = nested.gate.try_borrow() else {
        return InnerCall::Refused(Refusal::new(
            crate::call::words::NESTED_TOO_DEEP,
            "the Gate is already lent to a call of this body",
        ));
    };
    let read = gate.read_state(nested.times);
    let now = nested.times.authority;
    let grant_stands = crate::grant_authorizes_job(&read, lead, grant_id, place, now);
    let (roles_value, rule_revision) =
        match crate::effective_setting_value(&read, &Name::new("model.roles"), place, Some(lead)) {
            Some((val, rev)) => (Some(val), rev),
            None => (None, None),
        };
    let agent_models =
        crate::effective_setting_value(&read, &Name::new("model.agent.models"), place, Some(lead))
            .and_then(|(v, _)| {
                v.as_list().map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_text().map(str::to_string))
                        .collect::<Vec<_>>()
                })
            })
            .unwrap_or_default();

    let view = &read.snapshot;
    let offer_rows: Vec<(Place, Id, Vec<u8>)> = view
        .scan(&Name::new("model.offer"), &[])
        .into_iter()
        .filter(|(_, row)| place.is_inside(&row.place))
        .map(|(_, row)| (row.place, row.version(), row.body))
        .collect();
    let provider_rows: Vec<(Place, Vec<u8>)> = view
        .scan(&Name::new("model.provider"), &[])
        .into_iter()
        .filter(|(_, row)| place.is_inside(&row.place))
        .map(|(_, row)| (row.place, row.body))
        .collect();
    let model_rows: Vec<(Place, Vec<u8>)> = view
        .scan(&Name::new("model.model"), &[])
        .into_iter()
        .filter(|(_, row)| place.is_inside(&row.place))
        .map(|(_, row)| (row.place, row.body))
        .collect();
    let cooldown_rows: Vec<(Place, Vec<u8>)> = view
        .scan(&Name::new("model.cooldown"), &[])
        .into_iter()
        .filter(|(_, row)| row.place.is_inside(&place) || place.is_inside(&row.place))
        .map(|(_, row)| (row.place, row.body))
        .collect();
    let here_rows: Vec<Vec<u8>> = view
        .scan(&Name::new("model.here"), &[])
        .into_iter()
        .map(|(_, row)| row.body)
        .collect();

    encode::<DetachedFactsAnswer>(&(
        grant_stands,
        roles_value,
        rule_revision,
        agent_models,
        offer_rows,
        provider_rows,
        model_rows,
        cooldown_rows,
        here_rows,
    ))
}

fn order_meter_booking(nested: &GateCalls<'_>, input: &[u8]) -> InnerCall {
    let (effect, place) = match decode_args::<(Id, Place)>(input) {
        Ok(args) => args,
        Err(err) => return err,
    };
    if nested.pack.as_str() != "gpu" || place != nested.place {
        return denied("order meter booking query is scoped to pack gpu at its call place");
    }
    let Ok(gate) = nested.gate.try_borrow() else {
        return InnerCall::Refused(Refusal::new(
            crate::call::words::NESTED_TOO_DEEP,
            "the Gate is already lent to a call of this body",
        ));
    };
    match crate::meter::read_booking(&gate, effect, place) {
        Ok(seen) => encode(&seen),
        Err(refusal) => InnerCall::Refused(refusal),
    }
}

fn order_meter_shortage(nested: &GateCalls<'_>, input: &[u8]) -> InnerCall {
    let (effect, ticket_key, place, launch_body) =
        match decode_args::<(Id, RowKey, Place, Vec<u8>)>(input) {
            Ok(args) => args,
            Err(err) => return err,
        };
    if nested.pack.as_str() != "gpu" || place != nested.place {
        return denied("order meter shortage query is scoped to pack gpu at its call place");
    }
    let Ok(gate) = nested.gate.try_borrow() else {
        return InnerCall::Refused(Refusal::new(
            crate::call::words::NESTED_TOO_DEEP,
            "the Gate is already lent to a call of this body",
        ));
    };
    match crate::meter::probe_shortage(&gate, effect, &ticket_key, place, launch_body, nested.times)
    {
        Ok(short) => encode(&short),
        Err(refusal) => InnerCall::Refused(refusal),
    }
}

/// How money stands for an effect the asking pack derives itself. The pack's own loop is judged for the vault and
/// names the place its row stands at; any other act reads at its own place.
fn effect_money(nested: &GateCalls<'_>, input: &[u8]) -> InnerCall {
    let (effect, place) = match decode_args::<(Id, Place)>(input) {
        Ok(args) => args,
        Err(err) => return err,
    };
    let own_act = nested.header.act.actor.kind == core_decls::grant::HolderKind::Pack;
    if nested.pack.as_str() != "gpu"
        || nested.called_by_a_body()
        || (place != nested.place && !own_act)
    {
        return denied("effect money query is scoped to pack gpu's own acts at their place");
    }
    let Ok(gate) = nested.gate.try_borrow() else {
        return InnerCall::Refused(Refusal::new(
            crate::call::words::NESTED_TOO_DEEP,
            "the Gate is already lent to a call of this body",
        ));
    };
    match crate::meter::read_effect_money(&gate, effect, place, nested.header.act.call) {
        Ok(seen) => encode(&seen),
        Err(refusal) => InnerCall::Refused(refusal),
    }
}

type GpuAuthorityArgs = (Place, Option<Id>, Option<Id>, Option<(Holder, Name)>);
type GpuAuthorityAnswer = (bool, bool, Option<(Id, Id, Id)>, bool);

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

fn parse_id_hex(s: &str) -> Option<Id> {
    if s.len() != 66 || !s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut bytes = [0u8; 33];
    for (i, slot) in bytes.iter_mut().enumerate() {
        let hi = hex_nibble(s.as_bytes()[i * 2])?;
        let lo = hex_nibble(s.as_bytes()[i * 2 + 1])?;
        *slot = (hi << 4) | lo;
    }
    let id = Id::from_stored(&bytes)?;
    (id.to_hex() == s).then_some(id)
}

fn carry_place_key(place: &Place) -> String {
    let axis = |a: core_rows::scope::Axis| match a {
        core_rows::scope::Axis::Whole => "*".to_string(),
        core_rows::scope::Axis::One(id) => id.to_hex(),
    };
    format!(
        "{}:{}:{}:{}",
        place.world.to_hex(),
        axis(place.facet),
        axis(place.relationship),
        axis(place.project),
    )
}

fn valid_carry_handler(kind_key: &str, val: &core_decls::setting::Value) -> bool {
    const SUPPORTED: [&str; 6] = ["ask", "job", "fetch", "queue-order", "picture", "publish"];
    const PERSON_KINDS: [&str; 4] = ["fetch", "queue-order", "picture", "publish"];
    let Some(map) = val.as_map() else {
        return false;
    };
    let Some(via) = map.get("via").and_then(core_decls::setting::Value::as_text) else {
        return false;
    };
    let Some(list) = map
        .get("accepts")
        .and_then(core_decls::setting::Value::as_list)
    else {
        return false;
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut accepts = Vec::with_capacity(list.len());
    for item in list {
        let Some(k) = item.as_text() else {
            return false;
        };
        if !SUPPORTED.contains(&k) || !seen.insert(k) {
            return false;
        }
        accepts.push(k);
    }
    if !accepts.contains(&kind_key) {
        return false;
    }
    match via {
        "relay" => map.len() == 2 && accepts.iter().all(|k| *k == "ask"),
        "ticket" => map.len() == 2 && accepts.iter().all(|k| *k == "job"),
        "person" => {
            map.len() == 3
                && accepts.iter().all(|k| PERSON_KINDS.contains(k))
                && map
                    .get("to")
                    .and_then(core_decls::setting::Value::as_text)
                    .and_then(parse_id_hex)
                    .is_some()
        }
        _ => false,
    }
}

fn parse_carry_entry(val: &core_decls::setting::Value) -> Option<(Id, Id)> {
    const SUPPORTED: [&str; 6] = ["ask", "job", "fetch", "queue-order", "picture", "publish"];
    let map = val.as_map()?;
    if map.len() != 3 {
        return None;
    }
    let room = parse_id_hex(map.get("room")?.as_text()?)?;
    let lead = parse_id_hex(map.get("lead")?.as_text()?)?;
    let raw_handlers = map.get("handlers")?.as_map()?;
    for (k, hval) in raw_handlers {
        if !SUPPORTED.contains(&k.as_str()) || !valid_carry_handler(k, hval) {
            return None;
        }
    }
    Some((room, lead))
}

fn carry_room_duplicated(
    map: &std::collections::BTreeMap<String, core_decls::setting::Value>,
    own_key: &str,
    room: Id,
) -> bool {
    map.iter()
        .filter(|(k, _)| k.as_str() != own_key)
        .any(|(_, val)| {
            val.as_map()
                .and_then(|m| m.get("room"))
                .and_then(core_decls::setting::Value::as_text)
                .and_then(parse_id_hex)
                == Some(room)
        })
}

fn gpu_authority(nested: &GateCalls<'_>, input: &[u8]) -> InnerCall {
    let (place, room_opt, person_opt, explicit_power) = match decode_args::<GpuAuthorityArgs>(input)
    {
        Ok(args) => args,
        Err(err) => return err,
    };
    if nested.pack.as_str() != "gpu" || place != nested.place {
        return denied("gpu authority query is scoped to pack gpu at its call place");
    }
    let Ok(gate) = nested.gate.try_borrow() else {
        return InnerCall::Refused(Refusal::new(
            crate::call::words::NESTED_TOO_DEEP,
            "the Gate is already lent to a call of this body",
        ));
    };
    let snapshot = gate.store.snapshot();
    let chain = match place.project {
        core_rows::scope::Axis::One(p) => {
            core_project::parent_chain(&snapshot, core_project::ProjectId(p)).unwrap_or_default()
        }
        core_rows::scope::Axis::Whole => core_scope::ParentChain::alone(place),
    };
    let room_member = match (room_opt, person_opt) {
        (Some(room), Some(person)) if gate.folded.people.is_in(&core_people::PersonId(person)) => {
            snapshot
                .get(&core_rows::store::RowKey::by_id(
                    core_scope::TABLE_ROOM,
                    room,
                ))
                .and_then(|row| core_scope::room::RoomRoster::from_bytes(&row.body).ok())
                .is_some_and(|roster| {
                    let implicit = core_gate_read::folded::is_house_room_agent(
                        roster.place(),
                        person,
                        &gate.folded.people,
                    );
                    *roster.place() == place
                        && roster.state_of_with_implicit(&person, implicit)
                            == core_scope::room::RoomState::In
                })
        }
        _ => false,
    };
    let at = core_setting::ReadAt {
        chain: chain.clone(),
        person: None,
        machine: None,
        item: None,
        row: None,
    };
    let owners: Vec<Id> = core_grant::owners(&gate.folded.grant, &gate.folded.people)
        .into_iter()
        .map(|p| p.0)
        .collect();
    let mut carry_configured = false;
    let mut verified_carry = None;
    if let Ok(origin) = core_setting::value_with_origin(
        &snapshot,
        &gate.folded.setting,
        &gate.tables.keys,
        &Name::new("talk"),
        &Name::new("talk.carry"),
        &at,
        gate.folded.rooted,
    ) {
        carry_configured = !origin.acts.is_empty();
        if origin.mark == core_decls::setting::SetBy::Risky && origin.acts.len() == 1 {
            let act_id = origin.acts[0];
            let signer =
                core_vault::log::act(&snapshot, &core_vault::ActId(act_id)).and_then(|signed| {
                    signed.body.actor.or_else(|| {
                        gate.folded
                            .people
                            .person_of_key(&signed.body.signer)
                            .map(Into::into)
                    })
                });
            if signer.is_some_and(|p| owners.contains(&p))
                && let Some(map) = origin.in_force.value.as_map()
            {
                let key = carry_place_key(&place);
                if let Some(raw_entry) = map.get(&key)
                    && let Some((room, lead)) = parse_carry_entry(raw_entry)
                    && !carry_room_duplicated(map, &key, room)
                {
                    verified_carry = Some((act_id, room, lead));
                }
            }
        }
    }
    let has_explicit_power = match explicit_power {
        Some((holder, power)) => core_grant::judge(
            &holder,
            &power,
            &core_grant::Reach::At(place),
            &gate.folded.grant,
            &core_decls::setting::Value::Map(std::collections::BTreeMap::new()),
            &gate.folded.people,
            &chain,
            nested.times.authority,
        )
        .is_yes(),
        None => false,
    };
    encode::<GpuAuthorityAnswer>(&(
        room_member,
        carry_configured,
        verified_carry,
        has_explicit_power,
    ))
}

type VerifyOpeningArgs = (Id, Place, Id, Id, Id, core_rows::scope::Moment);

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum WireTalkEnd {
    Complete,
    Incomplete,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum WireTurnMark {
    JobEnd,
    Carried,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum WireOnceScope {
    Author,
    All,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct WireOnceFor {
    turn: Id,
    scope: WireOnceScope,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum WireAskHow {
    GoOn,
    MakeAgain,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct WireAskAgain {
    turn: Id,
    how: WireAskHow,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct WireQuoteArgs {
    message: Id,
    start: u32,
    end: u32,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct WireTurnKept {
    room: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    answers: Option<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    addressed_to: Vec<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    once_for: Option<WireOnceFor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    regenerates: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    asks_again: Option<WireAskAgain>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    started_session: Option<Id>,
    end: WireTalkEnd,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mark: Option<WireTurnMark>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct WireMessageKept {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    answers: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    quote: Option<WireQuoteArgs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    end: Option<WireTalkEnd>,
}

fn verify_opening_intake(nested: &GateCalls<'_>, input: &[u8]) -> InnerCall {
    use core_rows::conversation::{
        ConversationId, MessageBody, TABLE_MESSAGE, TurnBody, TurnId, turn_key,
    };
    use core_rows::form;

    const PURPOSE_TALK_CONVERSATION: core_base::fingerprint::Purpose =
        core_base::fingerprint::Purpose::new("talk.conversation");
    const TALK_POST: Name = Name::new("talk.turn.post");
    const UNREAD_PREFIX: &str = "the end of this turn is not kept: ";

    let (room, place, lead, opening, receipt_id, published_at) =
        match decode_args::<VerifyOpeningArgs>(input) {
            Ok(args) => args,
            Err(err) => return err,
        };
    if nested.pack.as_str() != "gpu" || place != nested.place {
        return denied("opening intake verification is scoped to pack gpu at its call place");
    }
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
        return denied("only a direct local home machine act may verify opening intake");
    }
    let view = gate.store.snapshot();
    let conversation = ConversationId(Id::of(
        PURPOSE_TALK_CONVERSATION,
        &[room.to_stored().as_slice()],
    ));
    let tkey = turn_key(conversation, TurnId(opening));
    let Some(turn_row) = view.get(&tkey) else {
        return encode(&0u8);
    };
    if turn_row.place != place || turn_row.stamp.when < published_at {
        return encode(&0u8);
    }
    let Ok(turn_body) = form::decode::<TurnBody>(&turn_row.body) else {
        return encode(&0u8);
    };
    let Ok(turn_kept) = form::decode::<WireTurnKept>(&turn_body.kept) else {
        return encode(&0u8);
    };
    if turn_body.conversation != conversation || turn_body.author != lead || turn_kept.room != room
    {
        return encode(&0u8);
    }
    if turn_body.text.starts_with(UNREAD_PREFIX) {
        return encode(&1u8);
    }
    let prefix = [conversation.0.to_stored(), opening.to_stored()].concat();
    let mut latest_msg: Option<(u32, core_rows::store::RowKey, WireMessageKept)> = None;
    for (raw_key, msg_row) in view.scan(&TABLE_MESSAGE, &prefix) {
        if msg_row.place != place {
            continue;
        }
        let Ok(msg_body) = form::decode::<MessageBody>(&msg_row.body) else {
            continue;
        };
        if msg_body.conversation != conversation || msg_body.turn != TurnId(opening) {
            continue;
        }
        if msg_body.text.starts_with(UNREAD_PREFIX) {
            return encode(&1u8);
        }
        let Ok(msg_kept) = form::decode::<WireMessageKept>(&msg_body.kept) else {
            continue;
        };
        let row_key = core_rows::store::RowKey::new(TABLE_MESSAGE, raw_key);
        if latest_msg
            .as_ref()
            .is_none_or(|(ord, _, _)| msg_body.order >= *ord)
        {
            latest_msg = Some((msg_body.order, row_key, msg_kept));
        }
    }
    let completing_key = match latest_msg {
        Some((_, key, kept)) => {
            if kept.end != Some(WireTalkEnd::Complete) {
                return encode(&1u8);
            }
            key
        }
        None => {
            if turn_kept.end != WireTalkEnd::Complete {
                return encode(&1u8);
            }
            tkey
        }
    };
    let Some(receipt) = crate::commit::read_receipt(&view, &crate::types::ReceiptId(receipt_id))
    else {
        return encode(&0u8);
    };
    let expected_actor = Holder::person(lead);
    if receipt.end != ReceiptEnd::Applied
        || receipt.place != place
        || receipt.verb != TALK_POST
        || receipt.actor != expected_actor
        || receipt.for_whom != expected_actor
        || receipt.at < published_at
        || !receipt.changed.contains(&completing_key)
    {
        return encode(&0u8);
    }
    encode(&2u8)
}

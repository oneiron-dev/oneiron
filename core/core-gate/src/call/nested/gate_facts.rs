//! The Gate's handler for the core-offered `gate.facts` port (`core_pack_api::gate_facts`).
//!
//! Each operation is declared in the core's tables (`tables.rs`) and reached only after
//! `GateCalls::check_port_line` confirms the calling verb listed it. No pack name is hard-coded
//! here; every authorization rule is expressed in terms of the asking pack, the pack a fill
//! serves, or `tables.keeper_of`.

use super::GateCalls;
use crate::Gate;
use crate::types::{CallId, CallReq, ReceiptEnd};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_decls::grant::{Holder, HolderKind};
use core_pack_api::gate_facts::{
    self, CallOutcomeAnswer, CallOutcomeRequest, EffectMoneyAnswer, EffectMoneyRequest,
    HoldsPowerAnswer, HoldsPowerRequest, HomeIdentityAnswer, HomeIdentityRequest, MeterBooking,
    MeterBookingAnswer, MeterBookingRequest, MeterSettlementAnswer, MeterSettlementRequest,
    MeterShortageAnswer, MeterShortageRequest, OpeningIntakeAnswer, OpeningIntakeRequest,
    PersonSettingAnswer, PersonSettingRequest, PersonSettingSeen,
};
use core_pack_api::{CoreCalls, PortAnswer, PortCall};
use core_rows::store::{RowKey, View};

fn bad(why: &str) -> Refusal {
    Refusal::new(crate::words::INPUT_UNREADABLE, why)
}

fn denied(why: &str) -> Refusal {
    Refusal::new(crate::words::NO_SUCH_VERB, why)
}

impl GateCalls<'_> {
    /// Answers one declared operation of `gate.facts`, after its port line was checked and its
    /// slot was taken.
    pub(super) fn gate_facts_call(
        &self,
        call: &PortCall,
        request: &[u8],
    ) -> Result<PortAnswer, Refusal> {
        if let Some(filler) = &call.filler {
            return Err(Refusal::new(
                crate::words::NOT_AVAILABLE_HERE,
                format!(
                    "the port {} is answered by the Gate itself, and the call names the pack {filler} as its filler",
                    call.port
                ),
            ));
        }
        if call.at.is_some() {
            return Err(Refusal::new(
                crate::words::NOT_AVAILABLE_HERE,
                format!(
                    "a call of the port {} runs at the place of the calling act, and the call names another",
                    call.port
                ),
            ));
        }
        let gate = self.gate.try_borrow().map_err(|_| {
            Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        self.route_through(&gate, &call.port, None)?;

        let op = &call.operation;
        if *op == gate_facts::HOME_IDENTITY {
            home_identity(&gate, request)
        } else if *op == gate_facts::METER_SETTLEMENT {
            meter_settlement(self, &gate, request)
        } else if *op == gate_facts::CALL_OUTCOME {
            call_outcome(self, &gate, request)
        } else if *op == gate_facts::METER_BOOKING {
            meter_booking(self, &gate, request)
        } else if *op == gate_facts::METER_SHORTAGE {
            meter_shortage(self, &gate, request)
        } else if *op == gate_facts::EFFECT_MONEY {
            effect_money(self, &gate, request)
        } else if *op == gate_facts::HOLDS_POWER {
            holds_power(self, &gate, request)
        } else if *op == gate_facts::PERSON_SETTING {
            person_setting(self, &gate, request)
        } else if *op == gate_facts::OPENING_INTAKE {
            opening_intake(self, &gate, request)
        } else {
            Err(Refusal::new(
                crate::words::NOT_AVAILABLE_HERE,
                format!("the port {} has no operation {op}", call.port),
            ))
        }
    }
}

fn home_identity(gate: &Gate, request: &[u8]) -> Result<PortAnswer, Refusal> {
    let _ = HomeIdentityRequest::read(request)
        .ok_or_else(|| bad("home_identity request did not decode"))?;
    let vault = gate.folded.vault.vault().map(|v| v.0);
    Ok(PortAnswer::Answered(
        HomeIdentityAnswer {
            vault,
            machine: gate.machine,
        }
        .encode(),
    ))
}

fn meter_settlement(
    nested: &GateCalls<'_>,
    gate: &Gate,
    request: &[u8],
) -> Result<PortAnswer, Refusal> {
    let req = MeterSettlementRequest::read(request)
        .ok_or_else(|| bad("meter_settlement request did not decode"))?;
    let local = Holder::machine(gate.machine);
    if nested.called_by_a_body()
        || nested.header.act.actor != local
        || nested.header.act.for_whom != local
    {
        return Err(denied(
            "only a direct local machine act may query issuer meter settlement",
        ));
    }
    let settlement = crate::meter::read_settlement(gate, req.effect, nested.place)?;
    Ok(PortAnswer::Answered(
        MeterSettlementAnswer { settlement }.encode(),
    ))
}

fn call_outcome(
    nested: &GateCalls<'_>,
    gate: &Gate,
    request: &[u8],
) -> Result<PortAnswer, Refusal> {
    let req = CallOutcomeRequest::read(request)
        .ok_or_else(|| bad("call_outcome request did not decode"))?;
    let actor = nested.header.act.actor;
    let place = nested.place;
    if nested.called_by_a_body() || nested.header.act.for_whom != actor {
        return Err(denied(
            "call_outcome query is scoped to the direct proved caller at the call place",
        ));
    }
    let conversation_keeper = gate
        .tables
        .keeper_of(&core_rows::conversation::PORT_CONVERSATION_KEEPER)
        .map(|keeper| &keeper.name);
    if !gate.tables.verbs.owner_of(&req.verb).is_some_and(|owner| {
        *owner == nested.pack
            || *owner == core_pack::CORE
            || (Some(owner) == conversation_keeper
                && core_rows::conversation::KEPT_TABLES.contains(&req.changed_table))
    }) {
        return Err(denied(
            "call_outcome query may only inspect verbs of the calling pack, core, or the conversation keeper's kept tables",
        ));
    }
    let view = gate.store.snapshot();
    let call_id = CallId::of(&[req.call_name.as_bytes()]);
    let Some(kept) = crate::commit::find_call(&view, &call_id) else {
        return Ok(PortAnswer::Answered(CallOutcomeAnswer::NotFound.encode()));
    };
    let call_req = CallReq {
        call: call_id,
        verb: req.verb.clone(),
        input: req.input_frame,
        presented: core_people::Presented::OneMachine,
        for_whom: None,
        place,
    };
    if kept.request != crate::commit::request_digest(&call_req, &actor) {
        return Ok(PortAnswer::Answered(
            CallOutcomeAnswer::RequestMismatch.encode(),
        ));
    }
    if kept.end != ReceiptEnd::Applied {
        return Ok(PortAnswer::Answered(CallOutcomeAnswer::NotApplied.encode()));
    }
    let Some(receipt) = crate::commit::read_receipt(&view, &kept.receipt) else {
        return Ok(PortAnswer::Answered(CallOutcomeAnswer::NotApplied.encode()));
    };
    if receipt.end != ReceiptEnd::Applied
        || receipt.call != call_id
        || receipt.actor != actor
        || receipt.for_whom != actor
        || receipt.verb != req.verb
        || receipt.place != place
    {
        return Ok(PortAnswer::Answered(CallOutcomeAnswer::NotApplied.encode()));
    }
    let mut changed = Vec::new();
    for key in &receipt.changed {
        if key.table == req.changed_table
            && key.key.starts_with(&req.changed_prefix)
            && let Some(row) = view.get(key)
            && row.place == place
            && row.stamp.basis == receipt.id.0
            && (nested.header.gives)(key)
        {
            changed.push((key.key.clone(), row.body.clone()));
        }
    }
    Ok(PortAnswer::Answered(
        CallOutcomeAnswer::Applied {
            receipt: receipt.id.0,
            changed,
        }
        .encode(),
    ))
}

fn meter_booking(
    nested: &GateCalls<'_>,
    gate: &Gate,
    request: &[u8],
) -> Result<PortAnswer, Refusal> {
    let req = MeterBookingRequest::read(request)
        .ok_or_else(|| bad("meter_booking request did not decode"))?;
    let held = crate::meter::read_booking(gate, req.effect, nested.place)?.map(
        |(hold, booked_seconds)| MeterBooking {
            hold,
            booked_seconds,
        },
    );
    Ok(PortAnswer::Answered(MeterBookingAnswer { held }.encode()))
}

fn meter_shortage(
    nested: &GateCalls<'_>,
    gate: &Gate,
    request: &[u8],
) -> Result<PortAnswer, Refusal> {
    let req = MeterShortageRequest::read(request)
        .ok_or_else(|| bad("meter_shortage request did not decode"))?;
    let short = crate::meter::probe_shortage(
        gate,
        &nested.pack,
        req.effect,
        &req.ticket_key,
        nested.place,
        &req.operation,
        &req.frame,
        nested.times,
    )?;
    Ok(PortAnswer::Answered(MeterShortageAnswer { short }.encode()))
}

/// How money stands for an effect the asking pack derives itself. The pack's own loop is judged for
/// the vault and names the place its row stands at; any other act reads at its own place.
fn effect_money(
    nested: &GateCalls<'_>,
    gate: &Gate,
    request: &[u8],
) -> Result<PortAnswer, Refusal> {
    let req = EffectMoneyRequest::read(request)
        .ok_or_else(|| bad("effect_money request did not decode"))?;
    let own_act = nested.header.act.actor.kind == HolderKind::Pack;
    let place = req.place.unwrap_or(nested.place);
    if nested.called_by_a_body() || (place != nested.place && !own_act) {
        return Err(denied(
            "effect_money query is scoped to a pack's direct acts at their place",
        ));
    }
    let money = crate::meter::read_effect_money(gate, req.effect, place, nested.header.act.call)?;
    Ok(PortAnswer::Answered(EffectMoneyAnswer { money }.encode()))
}

fn holds_power(nested: &GateCalls<'_>, gate: &Gate, request: &[u8]) -> Result<PortAnswer, Refusal> {
    let req = HoldsPowerRequest::read(request)
        .ok_or_else(|| bad("holds_power request did not decode"))?;
    if !req.power.is_under(&nested.pack) {
        return Err(denied(
            "holds_power may only check a power under the asking pack's own name",
        ));
    }
    let snapshot = gate.store.snapshot();
    let chain = match nested.place.project {
        core_rows::scope::Axis::One(p) => {
            core_project::parent_chain(&snapshot, core_project::ProjectId(p)).unwrap_or_default()
        }
        core_rows::scope::Axis::Whole => core_scope::ParentChain::alone(nested.place),
    };
    let holds = core_gate_read::judge::judge_with_max_hops_folded(
        &gate.folded,
        &gate.tables.keys,
        &req.holder,
        &req.power,
        &core_grant::Reach::At(nested.place),
        &core_decls::setting::Value::Map(std::collections::BTreeMap::new()),
        &chain,
        nested.times.authority,
    )
    .is_yes();
    Ok(PortAnswer::Answered(HoldsPowerAnswer { holds }.encode()))
}

fn person_setting(
    nested: &GateCalls<'_>,
    gate: &Gate,
    request: &[u8],
) -> Result<PortAnswer, Refusal> {
    let req = PersonSettingRequest::read(request)
        .ok_or_else(|| bad("person_setting request did not decode"))?;
    let Some(served_pack) = &nested.fill_for_pack else {
        return Err(denied(
            "person_setting may only be called while filling a port for another pack",
        ));
    };
    if gate.tables.keys.owner_of(&req.key) != Some(&nested.pack) {
        return Err(denied(
            "person_setting may only read a setting key owned by the asking pack",
        ));
    }
    if !req.power.is_under(served_pack) {
        return Err(denied(
            "person_setting requires a power under the name of the pack this fill serves",
        ));
    }
    let read = gate.read_state(nested.times);
    if !crate::grant_authorizes_job(
        &read,
        req.person,
        req.grant,
        nested.place,
        nested.times.authority,
        &req.power,
    ) {
        return Ok(PortAnswer::Answered(
            PersonSettingAnswer { setting: None }.encode(),
        ));
    }
    let (value, revision) =
        match crate::effective_setting_value(&read, &req.key, nested.place, Some(req.person)) {
            Some((val, rev)) => (Some(val), rev),
            None => (None, None),
        };
    Ok(PortAnswer::Answered(
        PersonSettingAnswer {
            setting: Some(PersonSettingSeen { value, revision }),
        }
        .encode(),
    ))
}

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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    thread_participants: Vec<Id>,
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    host_ended: bool,
}

fn opening_intake(
    nested: &GateCalls<'_>,
    gate: &Gate,
    request: &[u8],
) -> Result<PortAnswer, Refusal> {
    use core_rows::conversation::{
        ConversationId, MessageBody, PORT_CONVERSATION_KEEPER, TABLE_MESSAGE, TurnBody, TurnId,
        turn_key,
    };
    use core_rows::form;

    const UNREAD_PREFIX: &str = "the end of this turn is not kept: ";

    let req = OpeningIntakeRequest::read(request)
        .ok_or_else(|| bad("opening_intake request did not decode"))?;
    let local = Holder::machine(gate.machine);
    if nested.called_by_a_body()
        || nested.header.act.actor != local
        || nested.header.act.for_whom != local
    {
        return Err(denied(
            "only a direct local machine act may verify opening intake",
        ));
    }
    let Some(keeper) = gate.tables.keeper_of(&PORT_CONVERSATION_KEEPER) else {
        return Ok(PortAnswer::Answered(OpeningIntakeAnswer::Denied.encode()));
    };
    if gate.tables.verbs.owner_of(&req.verb) != Some(&keeper.name) {
        return Err(denied(
            "opening_intake verb must belong to the conversation keeper pack",
        ));
    }
    let place = nested.place;
    let view = gate.store.snapshot();
    let conversation = ConversationId(req.conversation);
    let tkey = turn_key(conversation, TurnId(req.turn));
    let Some(turn_row) = view.get(&tkey) else {
        return Ok(PortAnswer::Answered(OpeningIntakeAnswer::Denied.encode()));
    };
    if turn_row.place != place || turn_row.stamp.when < req.published_at {
        return Ok(PortAnswer::Answered(OpeningIntakeAnswer::Denied.encode()));
    }
    let Ok(turn_body) = form::decode::<TurnBody>(&turn_row.body) else {
        return Ok(PortAnswer::Answered(OpeningIntakeAnswer::Denied.encode()));
    };
    let Ok(turn_kept) = form::decode::<WireTurnKept>(&turn_body.kept) else {
        return Ok(PortAnswer::Answered(OpeningIntakeAnswer::Denied.encode()));
    };
    if turn_body.conversation != conversation
        || turn_body.author != req.author
        || turn_kept.room != req.room_id
    {
        return Ok(PortAnswer::Answered(OpeningIntakeAnswer::Denied.encode()));
    }
    if turn_body.text.starts_with(UNREAD_PREFIX) {
        return Ok(PortAnswer::Answered(OpeningIntakeAnswer::NotReady.encode()));
    }
    let prefix = [conversation.0.to_stored(), req.turn.to_stored()].concat();
    let mut latest_msg: Option<(u32, RowKey, WireMessageKept)> = None;
    for (raw_key, msg_row) in view.scan(&TABLE_MESSAGE, &prefix) {
        if msg_row.place != place {
            continue;
        }
        let Ok(msg_body) = form::decode::<MessageBody>(&msg_row.body) else {
            continue;
        };
        if msg_body.conversation != conversation || msg_body.turn != TurnId(req.turn) {
            continue;
        }
        if msg_body.text.starts_with(UNREAD_PREFIX) {
            return Ok(PortAnswer::Answered(OpeningIntakeAnswer::NotReady.encode()));
        }
        let Ok(msg_kept) = form::decode::<WireMessageKept>(&msg_body.kept) else {
            continue;
        };
        let row_key = RowKey::new(TABLE_MESSAGE, raw_key);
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
                return Ok(PortAnswer::Answered(OpeningIntakeAnswer::NotReady.encode()));
            }
            key
        }
        None => {
            if turn_kept.end != WireTalkEnd::Complete {
                return Ok(PortAnswer::Answered(OpeningIntakeAnswer::NotReady.encode()));
            }
            tkey
        }
    };
    let Some(receipt) = crate::commit::read_receipt(&view, &crate::types::ReceiptId(req.receipt))
    else {
        return Ok(PortAnswer::Answered(OpeningIntakeAnswer::Denied.encode()));
    };
    let expected_actor = Holder::person(req.author);
    if receipt.end != ReceiptEnd::Applied
        || receipt.place != place
        || receipt.verb != req.verb
        || receipt.actor != expected_actor
        || receipt.for_whom != expected_actor
        || receipt.at < req.published_at
        || !receipt.changed.contains(&completing_key)
    {
        return Ok(PortAnswer::Answered(OpeningIntakeAnswer::Denied.encode()));
    }
    Ok(PortAnswer::Answered(OpeningIntakeAnswer::Complete.encode()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::nested::{GateCalls, PortFacts};
    use crate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
    use crate::core_body::part_b::checkin::{ANSWER, AnswerArgs, OPEN_ASKS, OpenAskSeen};
    use crate::core_body::part_b::grant::{GIVE, Give, TAKE_BACK, TakeBack};
    use crate::core_body::part_b::people::{
        ACCEPT, ENROL_KEY, EnrolKeyArgs, INVITE, InvitationArgs, InviteArgs, Invited,
    };
    use crate::judge::{self, FirstProof};
    use crate::open::{OpenArgs, Start, StoreAt, vault_place};
    use crate::types::{ActHeader, CallAnswer, CallId, CallReq, OnTheWay, Origin, Ports, Times};
    use crate::view::{BodyOf, NarrowedView};
    use core_base::fingerprint::{Id, Purpose};
    use core_base::register::{Name, Refusal};
    use core_decls::grant::{GrantKind, Holder, Reach, powers};
    use core_gate_read::view::run_sight::RunSight;
    use core_pack::verbs::INSTALL;
    use core_pack_api::{
        ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
        HookOutcome, HookPoint, Pin, PortAnswer, PortCall, Undo, VerbDecl, Version, read_input,
    };
    use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
    use core_people::{PersonKind, Presented};
    use core_rows::conversation::{PORT_CONVERSATION_KEEPER, TABLE_TURN};
    use core_rows::memory::{Source, TABLE_RECORD};
    use core_rows::scope::{Moment, Place, level};
    use core_rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, View};
    use core_secret::{KeyHandle, Keystore};
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;

    const ALPHA: Name = Name::new("alpha");
    const ALPHA_ITEM: Name = Name::new("alpha.item");
    const ALPHA_AUDIT: Name = Name::new("alpha.audit");
    const ALPHA_REC: Name = Name::new("alpha.rec");
    const ALPHA_EFF: Name = Name::new("alpha.rows");
    const ALPHA_WRITE: Name = Name::new("alpha.write");
    const ALPHA_INSPECT: Name = Name::new("alpha.inspect");
    const ALPHA_FORM: Name = Name::new("alpha.form");

    const BETA: Name = Name::new("beta");
    const BETA_SECRET: Name = Name::new("beta.secret");
    const BETA_EFF: Name = Name::new("beta.rows");
    const BETA_WRITE: Name = Name::new("beta.write");
    const BETA_FORM: Name = Name::new("beta.form");

    const KEEPER: Name = Name::new("keeper");
    const KEEPER_PRIVATE: Name = Name::new("keeper.private");
    const KEEPER_EFF: Name = Name::new("keeper.rows");
    const KEEPER_WRITE: Name = Name::new("keeper.write");
    const KEEPER_FORM: Name = Name::new("keeper.form");

    #[derive(serde::Serialize, serde::Deserialize)]
    struct InspectArgs {
        req: CallOutcomeRequest,
        audit_key: Option<Vec<u8>>,
    }

    fn alpha_decl() -> Declaration {
        let mut d = Declaration::new(ALPHA, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: ALPHA_EFF,
            guarded: false,
        }];
        d.kinds = vec![
            KindDecl::new(ALPHA_ITEM, ALPHA_ITEM, Shape::Table),
            KindDecl::new(ALPHA_AUDIT, ALPHA_AUDIT, Shape::Table),
            KindDecl::new(ALPHA_REC, TABLE_RECORD, Shape::Record).read_by(ReaderRule::Holders),
        ];
        d.verbs = vec![
            VerbDecl::write(
                ALPHA_WRITE,
                ALPHA_FORM,
                ALPHA_FORM,
                core_checkin::classes::REVERSIBLE_WORK,
                Undo::Unstated,
                &[ALPHA_EFF],
            ),
            VerbDecl::write(
                ALPHA_INSPECT,
                ALPHA_FORM,
                ALPHA_FORM,
                core_checkin::classes::REVERSIBLE_WORK,
                Undo::Unstated,
                &[ALPHA_EFF],
            )
            .calling(gate_facts::PORT, gate_facts::CALL_OUTCOME),
        ];
        d
    }

    struct AlphaBody(Declaration);

    impl CompiledBody for AlphaBody {
        fn pin(&self) -> Pin {
            self.0.pin()
        }

        fn call(
            &self,
            verb: &Name,
            cx: &ActContext,
            _view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let decl = self
                .0
                .verbs
                .iter()
                .find(|v| v.name == *verb)
                .expect("alpha verb");
            let frame = read_input(decl, &cx.place, input)?;
            if *verb == ALPHA_WRITE {
                let (key, val): (Vec<u8>, String) =
                    postcard::from_bytes(&frame.args).expect("write args");
                let draft = Draft::of(RowKey::new(ALPHA_ITEM, key), ALPHA_ITEM, cx.place, &val);
                return Ok(Answer {
                    batch: Batch::new().put(draft),
                    ..Answer::default()
                });
            }
            let args: InspectArgs = postcard::from_bytes(&frame.args).expect("inspect args");
            let pc = PortCall::new(gate_facts::PORT, gate_facts::CALL_OUTCOME);
            let bytes = match core.call_port(&pc, &args.req.encode(), None) {
                PortAnswer::Answered(b) => b,
                PortAnswer::Refused(r) => return Err(r),
                other => panic!("unexpected port answer: {other:?}"),
            };
            let mut batch = Batch::new();
            if let Some(akey) = args.audit_key {
                batch = batch.put(Draft::of(
                    RowKey::new(ALPHA_AUDIT, akey),
                    ALPHA_AUDIT,
                    cx.place,
                    &"audited".to_string(),
                ));
            }
            Ok(Answer {
                output: bytes,
                batch,
                ..Answer::default()
            })
        }

        fn hook(
            &self,
            _hook: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    fn beta_decl() -> Declaration {
        let mut d = Declaration::new(BETA, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: BETA_EFF,
            guarded: false,
        }];
        d.kinds = vec![KindDecl::new(BETA_SECRET, BETA_SECRET, Shape::Table)];
        d.verbs = vec![VerbDecl::write(
            BETA_WRITE,
            BETA_FORM,
            BETA_FORM,
            core_checkin::classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[BETA_EFF],
        )];
        d
    }

    struct BetaBody(Declaration);

    impl CompiledBody for BetaBody {
        fn pin(&self) -> Pin {
            self.0.pin()
        }

        fn call(
            &self,
            _verb: &Name,
            cx: &ActContext,
            _view: &dyn View,
            input: &[u8],
            _core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let frame = read_input(&self.0.verbs[0], &cx.place, input)?;
            let (key, val): (Vec<u8>, String) =
                postcard::from_bytes(&frame.args).expect("beta write args");
            let draft = Draft::of(RowKey::new(BETA_SECRET, key), BETA_SECRET, cx.place, &val);
            Ok(Answer {
                batch: Batch::new().put(draft),
                ..Answer::default()
            })
        }

        fn hook(
            &self,
            _hook: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    fn keeper_decl() -> Declaration {
        let mut d = Declaration::new(KEEPER, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.ports_filled = vec![PORT_CONVERSATION_KEEPER];
        d.effects = vec![EffectDecl {
            name: KEEPER_EFF,
            guarded: false,
        }];
        d.kinds = vec![KindDecl::new(KEEPER_PRIVATE, KEEPER_PRIVATE, Shape::Table)];
        d.verbs = vec![VerbDecl::write(
            KEEPER_WRITE,
            KEEPER_FORM,
            KEEPER_FORM,
            core_checkin::classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[KEEPER_EFF],
        )];
        d
    }

    struct KeeperBody(Declaration);

    impl CompiledBody for KeeperBody {
        fn pin(&self) -> Pin {
            self.0.pin()
        }

        fn call(
            &self,
            _verb: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _input: &[u8],
            _core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            Ok(Answer::default())
        }

        fn hook(
            &self,
            _hook: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn call_outcome_enforces_narrowed_view_and_basis() {
        let at = |ms: u64| Times {
            recording: Moment(ms),
            authority: Moment(ms),
        };
        let ad = alpha_decl();
        let bd = beta_decl();
        let kd = keeper_decl();
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: vec![ad.clone(), bd.clone(), kd.clone()],
            bodies: vec![
                Arc::new(AlphaBody(ad.clone())),
                Arc::new(BetaBody(bd.clone())),
                Arc::new(KeeperBody(kd.clone())),
            ],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Ann".into(),
            times: at(1_000),
        })
        .expect("rooted gate opens");

        let owner_call = |gate: &mut Gate, tag: &str, verb: Name, args: Vec<u8>, ms: u64| {
            let call = CallId::of(&[tag.as_bytes()]);
            let t = at(ms);
            let presented = gate.present_signing_key(call, t).expect("owner key");
            gate.call(
                CallReq {
                    call,
                    verb,
                    input: ActInput {
                        args,
                        ..ActInput::default()
                    }
                    .encode(),
                    presented,
                    for_whom: None,
                    place: vault_place(),
                },
                t,
            )
        };
        let expect_done = |ans: CallAnswer, what: &str| match ans {
            CallAnswer::Done { output, receipt } => (output, receipt),
            other => panic!("{what} expected Done, got {other:?}"),
        };

        for (tag, decl, ms) in [
            ("install-alpha", &ad, 1_001),
            ("install-beta", &bd, 1_002),
            ("install-keeper", &kd, 1_003),
        ] {
            let _ = expect_done(owner_call(&mut gate, tag, INSTALL, decl.encode(), ms), tag);
        }

        // Enroll non-Owner caller `Bob`.
        let mut ks = Keystore::in_memory();
        let (inv_out, _) = expect_done(
            owner_call(
                &mut gate,
                "invite-bob",
                INVITE,
                postcard::to_allocvec(&InviteArgs {
                    kind: PersonKind::Human,
                    label: "Bob".into(),
                    lasts: 86_400_000,
                    by_link: false,
                    asks_account: false,
                })
                .unwrap(),
                1_010,
            ),
            "invite bob",
        );
        let inv: Invited = postcard::from_bytes(&inv_out).expect("invited");
        let bob = inv.person;
        let _ = expect_done(
            owner_call(
                &mut gate,
                "accept-bob",
                ACCEPT,
                postcard::to_allocvec(&InvitationArgs {
                    invitation: inv.invitation,
                })
                .unwrap(),
                1_011,
            ),
            "accept bob",
        );
        let bob_key: KeyHandle = ks.generate();
        let bob_pub = ks.public(&bob_key).unwrap();
        let vault = gate.folded.vault.vault().unwrap();
        let proof = ks
            .sign(
                &bob_key,
                PURPOSE_KEY_POSSESSION,
                &possession_message(Some(vault), bob, bob_pub, KeyClass::Device),
            )
            .unwrap();
        let enrol_ans = owner_call(
            &mut gate,
            "enrol-bob",
            ENROL_KEY,
            postcard::to_allocvec(&EnrolKeyArgs {
                person: bob,
                key: bob_pub,
                class: KeyClass::Device,
                possession: Some(proof),
            })
            .unwrap(),
            1_012,
        );
        if let CallAnswer::Held { held, .. } = enrol_ans {
            let (asks_out, _) = expect_done(
                owner_call(&mut gate, "open-asks-enrol", OPEN_ASKS, Vec::new(), 1_013),
                "open asks",
            );
            let asks: Vec<OpenAskSeen> = postcard::from_bytes(&asks_out).unwrap();
            let ask = asks
                .into_iter()
                .find(|a| {
                    a.ask == core_checkin::AskId::of(&[&held.0.to_stored(), &a.effect.to_stored()])
                })
                .expect("enrol ask");
            let _ = expect_done(
                owner_call(
                    &mut gate,
                    "confirm-enrol",
                    ANSWER,
                    postcard::to_allocvec(&AnswerArgs {
                        ask: ask.ask,
                        reply: core_checkin::Reply::ApproveOnce,
                        proof: core_checkin::ProofKind::ConfirmByHand,
                        effect: ask.effect,
                    })
                    .unwrap(),
                    1_014,
                ),
                "confirm enrol",
            );
            gate.tick(at(1_015), crate::tick::TickBudget::default());
        }

        let purpose = Purpose::new("test.gate_facts.call_outcome");
        let work_place = Place::whole_world(Id::of(purpose, &[b"world-a"]));
        let other_place = Place::whole_world(Id::of(purpose, &[b"world-b"]));

        // Grant Bob pack verbs + `memory.put_record` in one grant, and `memory.read` in a
        // separate grant so we can revoke `memory.read` independently.
        let _ = expect_done(
            owner_call(
                &mut gate,
                "give-bob-work",
                GIVE,
                postcard::to_allocvec(&Give::new(
                    Holder::person(bob),
                    None,
                    BTreeSet::from([ALPHA_WRITE, ALPHA_INSPECT, BETA_WRITE, powers::WORK]),
                    Reach::At(work_place),
                    GrantKind::Ordinary,
                ))
                .unwrap(),
                1_020,
            ),
            "give bob work",
        );
        let _ = expect_done(
            owner_call(
                &mut gate,
                "give-bob-read",
                GIVE,
                postcard::to_allocvec(&Give::new(
                    Holder::person(bob),
                    None,
                    BTreeSet::from([powers::READ]),
                    Reach::At(work_place),
                    GrantKind::Ordinary,
                ))
                .unwrap(),
                1_021,
            ),
            "give bob read",
        );
        let read_grant_id = gate
            .folded
            .grant
            .standing_of(&Holder::person(bob))
            .into_iter()
            .find(|g| g.powers.contains(&powers::READ))
            .expect("bob read grant")
            .id;

        let bob_call = |gate: &mut Gate, call_name: &str, verb: Name, frame: Vec<u8>, ms: u64| {
            let call = CallId::of(&[call_name.as_bytes()]);
            let t = at(ms);
            let msg = gate.challenge_for(call, t).message();
            let sig = ks
                .sign(&bob_key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                .unwrap();
            gate.call(
                CallReq {
                    call,
                    verb,
                    input: frame,
                    presented: Presented::Key {
                        key: bob_pub,
                        signature: sig,
                    },
                    for_whom: None,
                    place: work_place,
                },
                t,
            )
        };

        // 1. Cross-pack verb ownership: `alpha` must be refused when inspecting `beta.write`.
        let beta_frame = ActInput {
            args: postcard::to_allocvec(&(b"s1".to_vec(), "top-secret".to_string())).unwrap(),
            ..ActInput::default()
        }
        .encode();
        let _ = expect_done(
            bob_call(&mut gate, "beta-1", BETA_WRITE, beta_frame.clone(), 1_030),
            "beta write",
        );
        let cross_pack_args = InspectArgs {
            req: CallOutcomeRequest {
                call_name: "beta-1".into(),
                verb: BETA_WRITE,
                input_frame: beta_frame,
                changed_table: BETA_SECRET,
                changed_prefix: Vec::new(),
            },
            audit_key: None,
        };
        let cross_pack_frame = ActInput {
            args: postcard::to_allocvec(&cross_pack_args).unwrap(),
            ..ActInput::default()
        }
        .encode();
        match bob_call(
            &mut gate,
            "inspect-beta",
            ALPHA_INSPECT,
            cross_pack_frame,
            1_031,
        ) {
            CallAnswer::Refused { refusal, .. } => {
                assert_eq!(refusal.word, crate::words::NO_SUCH_VERB);
            }
            other => panic!("cross-pack call_outcome must be refused, got {other:?}"),
        }

        // 1b. Conversation keeper verb: refused for keeper's non-kept table, permitted for KEPT_TABLES.
        let keeper_private_frame = ActInput {
            args: postcard::to_allocvec(&InspectArgs {
                req: CallOutcomeRequest {
                    call_name: "keeper-none".into(),
                    verb: KEEPER_WRITE,
                    input_frame: Vec::new(),
                    changed_table: KEEPER_PRIVATE,
                    changed_prefix: Vec::new(),
                },
                audit_key: None,
            })
            .unwrap(),
            ..ActInput::default()
        }
        .encode();
        match bob_call(
            &mut gate,
            "inspect-keeper-private",
            ALPHA_INSPECT,
            keeper_private_frame,
            1_032,
        ) {
            CallAnswer::Refused { refusal, .. } => {
                assert_eq!(refusal.word, crate::words::NO_SUCH_VERB);
            }
            other => panic!("keeper private table must be refused, got {other:?}"),
        }
        let keeper_kept_frame = ActInput {
            args: postcard::to_allocvec(&InspectArgs {
                req: CallOutcomeRequest {
                    call_name: "keeper-none".into(),
                    verb: KEEPER_WRITE,
                    input_frame: Vec::new(),
                    changed_table: TABLE_TURN,
                    changed_prefix: Vec::new(),
                },
                audit_key: None,
            })
            .unwrap(),
            ..ActInput::default()
        }
        .encode();
        let (keeper_out, _) = expect_done(
            bob_call(
                &mut gate,
                "inspect-keeper-turn",
                ALPHA_INSPECT,
                keeper_kept_frame,
                1_033,
            ),
            "keeper kept table query",
        );
        assert_eq!(
            CallOutcomeAnswer::read(&keeper_out),
            Some(CallOutcomeAnswer::NotFound)
        );

        // 2. Basis enforcement: own-pack write is returned when `row.stamp.basis == receipt.id.0`,
        //    then withheld once a later call overwrites the same key with a new basis.
        let alpha_v1_frame = ActInput {
            args: postcard::to_allocvec(&(b"k1".to_vec(), "v1".to_string())).unwrap(),
            ..ActInput::default()
        }
        .encode();
        let (_, r_w1) = expect_done(
            bob_call(
                &mut gate,
                "alpha-1",
                ALPHA_WRITE,
                alpha_v1_frame.clone(),
                1_040,
            ),
            "alpha write v1",
        );
        let inspect_w1_frame = ActInput {
            args: postcard::to_allocvec(&InspectArgs {
                req: CallOutcomeRequest {
                    call_name: "alpha-1".into(),
                    verb: ALPHA_WRITE,
                    input_frame: alpha_v1_frame.clone(),
                    changed_table: ALPHA_ITEM,
                    changed_prefix: b"k1".to_vec(),
                },
                audit_key: None,
            })
            .unwrap(),
            ..ActInput::default()
        }
        .encode();
        let (out_w1, _) = expect_done(
            bob_call(
                &mut gate,
                "inspect-alpha-1-match",
                ALPHA_INSPECT,
                inspect_w1_frame.clone(),
                1_041,
            ),
            "inspect matching basis",
        );
        match CallOutcomeAnswer::read(&out_w1).expect("decode outcome") {
            CallOutcomeAnswer::Applied { receipt, changed } => {
                assert_eq!(receipt, r_w1.id.0);
                assert_eq!(changed.len(), 1);
                assert_eq!(changed[0].0, b"k1");
            }
            other => panic!("expected Applied with 1 row, got {other:?}"),
        }

        // Overwrite `k1` with a second call so `row.stamp.basis` becomes `r_w2.id.0`.
        let alpha_v2_frame = ActInput {
            args: postcard::to_allocvec(&(b"k1".to_vec(), "v2".to_string())).unwrap(),
            ..ActInput::default()
        }
        .encode();
        let (_, r_w2) = expect_done(
            bob_call(&mut gate, "alpha-2", ALPHA_WRITE, alpha_v2_frame, 1_042),
            "alpha write v2",
        );
        assert_ne!(r_w1.id, r_w2.id);
        let (out_w1_stale, _) = expect_done(
            bob_call(
                &mut gate,
                "inspect-alpha-1-stale",
                ALPHA_INSPECT,
                inspect_w1_frame,
                1_043,
            ),
            "inspect overwritten basis",
        );
        match CallOutcomeAnswer::read(&out_w1_stale).expect("decode stale outcome") {
            CallOutcomeAnswer::Applied { receipt, changed } => {
                assert_eq!(receipt, r_w1.id.0);
                assert!(
                    changed.is_empty(),
                    "row overwritten by later receipt must be withheld by basis check"
                );
            }
            other => panic!("expected Applied with empty changed, got {other:?}"),
        }

        // 3. NarrowedView + served provenance enforcement on a held `memory.record` row.
        let rec_input = PutRecordInput {
            kind: ALPHA_REC,
            text: "held secret note".into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::SENSITIVE,
            written_from: Vec::new(),
            origin: b"origin-1".to_vec(),
            occurred: None,
        };
        let rec_frame = ActInput {
            place: Some(work_place),
            args: postcard::to_allocvec(&rec_input).unwrap(),
            ..ActInput::default()
        }
        .encode();
        let (_, r_mem) = expect_done(
            bob_call(&mut gate, "mem-1", PUT_RECORD, rec_frame.clone(), 1_050),
            "memory.put_record",
        );
        let rec_key = r_mem
            .changed
            .iter()
            .find(|k| k.table == TABLE_RECORD)
            .expect("record key in receipt")
            .clone();

        // While Bob holds `memory.read`, `call_outcome` returns the record AND records served
        // provenance (so `alpha.audit` written by `alpha.inspect` inherits the held served floor).
        let inspect_mem_with_read = ActInput {
            args: postcard::to_allocvec(&InspectArgs {
                req: CallOutcomeRequest {
                    call_name: "mem-1".into(),
                    verb: PUT_RECORD,
                    input_frame: rec_frame.clone(),
                    changed_table: TABLE_RECORD,
                    changed_prefix: Vec::new(),
                },
                audit_key: Some(b"audit-with-read".to_vec()),
            })
            .unwrap(),
            ..ActInput::default()
        }
        .encode();
        let (out_mem_ok, _) = expect_done(
            bob_call(
                &mut gate,
                "inspect-mem-ok",
                ALPHA_INSPECT,
                inspect_mem_with_read,
                1_051,
            ),
            "inspect mem with read",
        );
        match CallOutcomeAnswer::read(&out_mem_ok).expect("decode mem ok") {
            CallOutcomeAnswer::Applied { receipt, changed } => {
                assert_eq!(receipt, r_mem.id.0);
                assert_eq!(changed.len(), 1);
                assert_eq!(changed[0].0, rec_key.key);
            }
            other => panic!("expected Applied with record row, got {other:?}"),
        }
        let audit_with_read = gate
            .store
            .snapshot()
            .get(&RowKey::new(ALPHA_AUDIT, b"audit-with-read".to_vec()))
            .expect("audit row written");
        assert!(
            audit_with_read.readers.is_some(),
            "call_outcome must record served provenance in NarrowedView so derived rows inherit the served floor"
        );

        // 4. Direct RunSight enforcement: a restrictive `RunSight` excluding `work_place`
        //    withholds the row and leaves `narrowed.served()` empty; admitting `work_place`
        //    returns the row and records `rec_key` in `narrowed.served()`.
        let run_with_sight = |gate: &mut Gate, allowed_place: Place| {
            let t = at(1_055);
            let read_state = gate.read_state(t);
            let bob_holder = Holder::person(bob);
            let chain = judge::parent_chain_of(&read_state, &work_place).unwrap();
            let role_table = judge::role_table_in_force(&read_state, &chain).unwrap();
            let caller_reader = judge::scope_of(&read_state, &bob_holder, &role_table);
            let narrowed =
                NarrowedView::new(&read_state, BodyOf::Pack(ALPHA), caller_reader, Vec::new())
                    .with_run_sight(RunSight {
                        places: Some(BTreeSet::from([allowed_place])),
                        frozen_readers: Vec::new(),
                        incarnation: Id::of(purpose, &[b"inc"]),
                        case_sources: None,
                    });
            let req = CallOutcomeRequest {
                call_name: "mem-1".into(),
                verb: PUT_RECORD,
                input_frame: rec_frame.clone(),
                changed_table: TABLE_RECORD,
                changed_prefix: Vec::new(),
            };
            let holders = [bob_holder];
            let answer = {
                let header = Box::new(PortFacts {
                    act: ActHeader {
                        call: CallId::of(&[b"direct-sight"]),
                        verb: ALPHA_INSPECT,
                        actor: bob_holder,
                        for_whom: bob_holder,
                        place: work_place,
                        under: Vec::new(),
                        origin: Origin::Host,
                        proved: None,
                    },
                    clock_enrolled: false,
                    declared: vec![PortCall::new(gate_facts::PORT, gate_facts::CALL_OUTCOME)],
                    route: None,
                    shown: Box::new(|| narrowed.shown()),
                    read: Box::new(|| {
                        narrowed
                            .served()
                            .into_iter()
                            .map(|s| (s.key, s.version))
                            .collect()
                    }),
                    gives: Box::new(|k| narrowed.get(k).is_some()),
                    own_work: false,
                    in_outcome: false,
                    on_the_way: OnTheWay {
                        asked: vec![bob_holder],
                        power: ALPHA_INSPECT,
                        reach: Reach::At(work_place),
                    },
                    audience: Vec::new(),
                    proved_destination_places: Vec::new(),
                    memory: narrowed.memory(),
                    owners: Box::new(Vec::new),
                    cover: None,
                    hold: None,
                    pricing: None,
                    pack_holds_people_read: Box::new(|| false),
                    artifact_file_place: Box::new(|_, _| None),
                    readers_cover_place: Box::new(|_| false),
                });
                let nested = GateCalls::new(
                    gate,
                    ALPHA,
                    CallId::of(&[b"direct-sight"]),
                    Id::of(purpose, &[b"direct-req"]),
                    &holders,
                    false,
                    FirstProof {
                        owner_grade: false,
                        sign_in_alone: false,
                    },
                    None,
                    work_place,
                    t,
                    None,
                    None,
                    header,
                );
                let g = nested.gate.borrow();
                call_outcome(&nested, &g, &req.encode()).expect("call_outcome runs")
            };
            let served_keys: Vec<RowKey> = narrowed.served().into_iter().map(|s| s.key).collect();
            let decoded = match answer {
                PortAnswer::Answered(b) => CallOutcomeAnswer::read(&b).expect("decode"),
                other => panic!("expected Answered, got {other:?}"),
            };
            (decoded, served_keys)
        };

        let (blocked_ans, blocked_served) = run_with_sight(&mut gate, other_place);
        match blocked_ans {
            CallOutcomeAnswer::Applied { receipt, changed } => {
                assert_eq!(receipt, r_mem.id.0);
                assert!(
                    changed.is_empty(),
                    "RunSight excluding work_place must withhold changed rows"
                );
            }
            other => panic!("expected Applied(empty) under blocking RunSight, got {other:?}"),
        }
        assert!(
            blocked_served.is_empty(),
            "RunSight-withheld row must not be recorded in served"
        );

        let (admitted_ans, admitted_served) = run_with_sight(&mut gate, work_place);
        match admitted_ans {
            CallOutcomeAnswer::Applied { receipt, changed } => {
                assert_eq!(receipt, r_mem.id.0);
                assert_eq!(changed.len(), 1);
                assert_eq!(changed[0].0, rec_key.key);
            }
            other => panic!("expected Applied(1) under admitting RunSight, got {other:?}"),
        }
        assert!(
            admitted_served.contains(&rec_key),
            "admitted row must be recorded in narrowed.served()"
        );

        // 5. Revoke Bob's `memory.read` grant: `NarrowedView` now withholds the `memory.record` row.
        let _ = expect_done(
            owner_call(
                &mut gate,
                "revoke-bob-read",
                TAKE_BACK,
                postcard::to_allocvec(&TakeBack {
                    grant: read_grant_id,
                })
                .unwrap(),
                1_060,
            ),
            "revoke read grant",
        );
        let inspect_mem_no_read = ActInput {
            args: postcard::to_allocvec(&InspectArgs {
                req: CallOutcomeRequest {
                    call_name: "mem-1".into(),
                    verb: PUT_RECORD,
                    input_frame: rec_frame,
                    changed_table: TABLE_RECORD,
                    changed_prefix: Vec::new(),
                },
                audit_key: Some(b"audit-no-read".to_vec()),
            })
            .unwrap(),
            ..ActInput::default()
        }
        .encode();
        let (out_mem_denied, _) = expect_done(
            bob_call(
                &mut gate,
                "inspect-mem-denied",
                ALPHA_INSPECT,
                inspect_mem_no_read,
                1_061,
            ),
            "inspect mem after read revoked",
        );
        match CallOutcomeAnswer::read(&out_mem_denied).expect("decode mem denied") {
            CallOutcomeAnswer::Applied { receipt, changed } => {
                assert_eq!(receipt, r_mem.id.0);
                assert!(
                    changed.is_empty(),
                    "revoking memory.read must cause NarrowedView to withhold the record from call_outcome"
                );
            }
            other => panic!("expected Applied with empty changed after revoke, got {other:?}"),
        }
        let audit_no_read = gate
            .store
            .snapshot()
            .get(&RowKey::new(ALPHA_AUDIT, b"audit-no-read".to_vec()))
            .expect("audit row written");
        assert!(
            audit_no_read.readers.is_none(),
            "withheld row must not taint served provenance"
        );
    }
}

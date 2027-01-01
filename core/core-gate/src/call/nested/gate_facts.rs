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
        let gate = self.try_gate()?;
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
    use crate::call::nested::tests::with_nested_call;
    use crate::call::tests::{
        done, refused,
        rooted::{Device, Vault, open_args},
    };
    use crate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
    use crate::core_body::part_b::grant::Give;
    use crate::types::{CallAnswer, Receipt};
    use crate::walk::verbs::verbs;
    use core_base::fingerprint::Purpose;
    use core_base::register::Name;
    use core_decls::grant::{GrantKind, Reach, powers};
    use core_gate_read::view::run_sight::RunSight;
    use core_pack_api::{
        ActInput, Answer, BodyForm, CompiledBody, Declaration, EffectDecl, Undo, VerbDecl, Version,
        read_input,
    };
    use core_people::PersonKind;
    use core_rows::conversation::{PORT_CONVERSATION_KEEPER, TABLE_TURN};
    use core_rows::memory::{Source, TABLE_RECORD};
    use core_rows::scope::{Place, level};
    use core_rows::store::{Batch, Draft, KindDecl, ReaderRule, Shape};
    use proofs_host::openings::{at as frame_at, plain};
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

    fn writer(pack: Name, table: Name, verb: Name, effect: Name, form: Name) -> Declaration {
        let mut decl = Declaration::new(pack, Version::new(1, 0, 0));
        decl.body = BodyForm::Compiled;
        decl.kinds
            .push(KindDecl::new(table.clone(), table, Shape::Table));
        decl.effects.push(EffectDecl {
            name: effect.clone(),
            guarded: false,
        });
        decl.verbs.push(VerbDecl::write(
            verb,
            form.clone(),
            form,
            core_checkin::classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[effect],
        ));
        decl
    }

    fn body(decl: &Declaration) -> Arc<dyn CompiledBody + Send + Sync> {
        let writers = decl.verbs.clone();
        let table = decl.kinds[0].table.clone();
        Arc::new(verbs(decl.pin(), move |call| {
            let verb = writers.iter().find(|v| v.name == *call.verb).unwrap();
            let place = call.context.place;
            let input = read_input(verb, &place, call.input)?;
            let mut answer = Answer::default();
            if *call.verb == ALPHA_INSPECT {
                let args: InspectArgs = postcard::from_bytes(&input.args).unwrap();
                let port = PortCall::new(gate_facts::PORT, gate_facts::CALL_OUTCOME);
                answer.output = match call.core.call_port(&port, &args.req.encode(), None) {
                    PortAnswer::Answered(bytes) => bytes,
                    PortAnswer::Refused(r) => return Err(r),
                    other => panic!("unexpected port answer: {other:?}"),
                };
                if let Some(key) = args.audit_key {
                    let audit = RowKey::new(ALPHA_AUDIT, key);
                    answer.batch =
                        Batch::new().put(Draft::of(audit, ALPHA_AUDIT, place, &"audited"));
                }
            } else {
                let (key, text): (Vec<u8>, String) = postcard::from_bytes(&input.args).unwrap();
                let draft = Draft::of(RowKey::new(table.clone(), key), table.clone(), place, &text);
                answer.batch = Batch::new().put(draft);
            }
            Ok(answer)
        }))
    }

    fn installed() -> Vault {
        let mut alpha = writer(ALPHA, ALPHA_ITEM, ALPHA_WRITE, ALPHA_EFF, ALPHA_FORM);
        alpha.kinds.extend([
            KindDecl::new(ALPHA_AUDIT, ALPHA_AUDIT, Shape::Table),
            KindDecl::new(ALPHA_REC, TABLE_RECORD, Shape::Record).read_by(ReaderRule::Holders),
        ]);
        alpha.verbs.push(
            VerbDecl::write(
                ALPHA_INSPECT,
                ALPHA_FORM,
                ALPHA_FORM,
                core_checkin::classes::REVERSIBLE_WORK,
                Undo::Unstated,
                &[ALPHA_EFF],
            )
            .calling(gate_facts::PORT, gate_facts::CALL_OUTCOME),
        );
        let beta = writer(BETA, BETA_SECRET, BETA_WRITE, BETA_EFF, BETA_FORM);
        let mut keeper = writer(
            KEEPER,
            KEEPER_PRIVATE,
            KEEPER_WRITE,
            KEEPER_EFF,
            KEEPER_FORM,
        );
        keeper.ports_filled.push(PORT_CONVERSATION_KEEPER);
        let bodies = vec![
            body(&alpha),
            body(&beta),
            Arc::new(verbs(keeper.pin(), |_| Ok(Answer::default()))),
        ];
        Vault::installed(open_args(vec![alpha, beta, keeper], bodies))
    }

    struct Auditor {
        vault: Vault,
        caller: Device,
        place: Place,
    }

    impl Auditor {
        fn write(
            &mut self,
            name: &str,
            verb: Name,
            input: ActInput,
            table: Name,
        ) -> (CallOutcomeRequest, Receipt) {
            let call = CallId::of(&[name.as_bytes()]);
            let query = CallOutcomeRequest {
                call_name: name.into(),
                verb: verb.clone(),
                input_frame: input.encode(),
                changed_table: table,
                changed_prefix: Vec::new(),
            };
            let (_, receipt) =
                done(
                    self.vault
                        .call_as(&self.caller, verb, input, self.place, Some(call)),
                );
            (query, receipt)
        }

        fn inspect(&mut self, req: &CallOutcomeRequest, audit_key: Option<&[u8]>) -> CallAnswer {
            let args = InspectArgs {
                req: req.clone(),
                audit_key: audit_key.map(<[u8]>::to_vec),
            };
            self.vault
                .call_as(&self.caller, ALPHA_INSPECT, plain(&args), self.place, None)
        }

        fn query(&mut self, req: &CallOutcomeRequest, audit: Option<&[u8]>) -> CallOutcomeAnswer {
            let (out, _) = done(self.inspect(req, audit));
            CallOutcomeAnswer::read(&out).expect("decode outcome")
        }

        fn check_audit(
            &mut self,
            req: &CallOutcomeRequest,
            receipt: &Receipt,
            key: Option<&RowKey>,
            audit: &[u8],
        ) {
            let out = self.query(req, Some(audit));
            self.check_applied(out, receipt, key);
            let row = self
                .vault
                .gate
                .store
                .snapshot()
                .get(&RowKey::new(ALPHA_AUDIT, audit.to_vec()))
                .expect("audit row");
            assert_eq!(
                row.readers.is_some(),
                key.is_some(),
                "only served rows narrow the audit"
            );
        }

        fn check_applied(&self, out: CallOutcomeAnswer, receipt: &Receipt, key: Option<&RowKey>) {
            let changed = key
                .into_iter()
                .map(|key| {
                    let row = self.vault.gate.store.snapshot().get(key).unwrap();
                    (key.key.clone(), row.body)
                })
                .collect();
            assert_eq!(
                out,
                CallOutcomeAnswer::Applied {
                    receipt: receipt.id.0,
                    changed
                }
            );
        }

        // The receipt omits the ephemeral run restriction and the ledger of served rows.
        fn check_sight(
            &mut self,
            req: &CallOutcomeRequest,
            receipt: &Receipt,
            allowed: Place,
            key: Option<&RowKey>,
        ) {
            let sight = RunSight {
                places: Some(BTreeSet::from([allowed])),
                frozen_readers: Vec::new(),
                incarnation: Id::of(PURPOSE, &[b"inc"]),
                case_sources: None,
            };
            let input = plain(&InspectArgs {
                req: req.clone(),
                audit_key: None,
            });
            let time = self.vault.next_time();
            let outer = self.caller.request(
                &self.vault,
                CallId::of(&[b"direct-sight"]),
                ALPHA_INSPECT,
                input,
                self.place,
                time,
            );
            let out = with_nested_call(
                &mut self.vault.gate,
                outer,
                time,
                Some(sight),
                |calls, view| {
                    let port = PortCall::new(gate_facts::PORT, gate_facts::CALL_OUTCOME);
                    let answer = calls.call_port(&port, &req.encode(), None);
                    let PortAnswer::Answered(bytes) = answer else {
                        panic!("unexpected port answer: {answer:?}")
                    };
                    let served = view.served().into_iter().map(|s| s.key).collect::<Vec<_>>();
                    assert_eq!(served.as_slice(), key.cloned().as_slice());
                    CallOutcomeAnswer::read(&bytes).unwrap()
                },
            );
            self.check_applied(out, receipt, key);
        }
    }

    const PURPOSE: Purpose = Purpose::new("test.gate_facts.call_outcome");

    #[test]
    fn call_outcome_enforces_narrowed_view_and_basis() {
        let work = Place::whole_world(Id::of(PURPOSE, &[b"world-a"]));
        let other = Place::whole_world(Id::of(PURPOSE, &[b"world-b"]));
        let mut vault = installed();
        let caller = vault.device(PersonKind::Human, "Bob");
        let bob = Holder::person(caller.person);
        let grant_at_work =
            |powers| Give::new(bob, None, powers, Reach::At(work), GrantKind::Ordinary);
        vault.issue_grant(grant_at_work(BTreeSet::from([
            ALPHA_WRITE,
            ALPHA_INSPECT,
            BETA_WRITE,
            powers::WORK,
        ])));
        let grant = vault.issue_grant(grant_at_work(BTreeSet::from([powers::READ])));
        let mut bob = Auditor {
            vault,
            caller,
            place: work,
        };

        let (beta, _) = bob.write(
            "beta-1",
            BETA_WRITE,
            plain(&(b"s1".to_vec(), "top-secret")),
            BETA_SECRET,
        );
        let mut keeper = CallOutcomeRequest {
            call_name: "keeper-none".into(),
            verb: KEEPER_WRITE,
            input_frame: Vec::new(),
            changed_table: KEEPER_PRIVATE,
            changed_prefix: Vec::new(),
        };
        for request in [&beta, &keeper] {
            assert_eq!(
                refused(bob.inspect(request, None)).0.word,
                crate::words::NO_SUCH_VERB
            );
        }
        keeper.changed_table = TABLE_TURN;
        assert_eq!(bob.query(&keeper, None), CallOutcomeAnswer::NotFound);

        let key = RowKey::new(ALPHA_ITEM, b"k1".to_vec());
        let frame = |text: &str| plain(&(&key.key, text));
        let (mut first, receipt) = bob.write("alpha-1", ALPHA_WRITE, frame("v1"), ALPHA_ITEM);
        let mut mismatch = first.clone();
        mismatch.input_frame = frame("v2").encode();
        assert_eq!(
            bob.query(&mismatch, None),
            CallOutcomeAnswer::RequestMismatch
        );
        first.changed_prefix = b"other".to_vec();
        let out = bob.query(&first, None);
        bob.check_applied(out, &receipt, None);
        first.changed_prefix = key.key.clone();
        let out = bob.query(&first, None);
        bob.check_applied(out, &receipt, Some(&key));
        let (_, next) = bob.write("alpha-2", ALPHA_WRITE, frame("v2"), ALPHA_ITEM);
        assert_ne!(receipt.id, next.id);
        let stale = bob.query(&first, None);
        bob.check_applied(stale, &receipt, None);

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
        let rec_frame = frame_at(work, &rec_input);
        let (record, receipt) = bob.write("mem-1", PUT_RECORD, rec_frame, TABLE_RECORD);
        let key = receipt
            .changed
            .iter()
            .find(|key| key.table == TABLE_RECORD)
            .unwrap();
        bob.check_audit(&record, &receipt, Some(key), b"audit-with-read");
        bob.check_sight(&record, &receipt, other, None);
        bob.check_sight(&record, &receipt, work, Some(key));
        bob.vault.take_back(grant);
        bob.check_audit(&record, &receipt, None, b"audit-no-read");
    }
}

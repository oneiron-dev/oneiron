//! One off-the-record Chat attempt. The host owns the proved caller B and the frozen
//! catalogue binding; the attempt verb checks the role and the filler's no-keep report.

use core_gate::{CallAnswer, CallId, HeldId, Receipt, ReceiptEnd, call, judge, kinds};
use core_pack_api::ActInput;
use core_pack_api::base::{Id, Purpose, register::Name};
use core_pack_api::rows::scope::Moment;
use pack_model_routing::forms::{
    AttemptAnswered, AttemptAsked, Bind, CallAsked, CallKind, Message, Part, Role, SlotAnswer,
};
use pack_model_routing::{model_facts::EFFORTS, verbs::ATTEMPT_FREE_UNKEPT};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct Pin {
    pub offer: String,
    pub model: String,
    pub wire: String,
    pub role: String,
    pub cap: u64,
    pub effort: Option<String>,
}

/// A pin, and what a call says beside it, by the names of a model's own parameters.
#[derive(Clone, Copy, Debug)]
pub struct Asking<'a> {
    pub pin: &'a Pin,
    pub beside: &'a BTreeMap<String, String>,
}

impl<'a> From<&'a Pin> for Asking<'a> {
    fn from(pin: &'a Pin) -> Self {
        static NOTHING: BTreeMap<String, String> = BTreeMap::new();
        Self {
            pin,
            beside: &NOTHING,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Step {
    pub session: Id,
    pub turn: Id,
    pub ordinal: u32,
    pub operation: String,
    pub digest: Id,
    pub messages: Vec<Message>,
    pub expiry: Moment,
}

impl Step {
    pub fn digest_of(&self) -> Id {
        let bytes = postcard::to_allocvec(&self.messages).expect("messages are plain data");
        Id::of(Purpose::new("native.attempt.input"), &[&bytes])
    }

    fn name(&self) -> CallId {
        CallId::of(&[
            b"native.attempt",
            &self.session.to_stored(),
            &self.turn.to_stored(),
            &self.ordinal.to_le_bytes(),
            self.operation.as_bytes(),
            &self.digest.to_stored(),
        ])
    }
}

#[derive(Debug)]
pub struct Delivered {
    pub held: HeldId,
    pub first: Receipt,
    pub made: Receipt,
    pub answer: AttemptAnswered,
    pub wire: String,
}

#[derive(Default, Debug)]
pub enum State {
    #[default]
    New,
    Held(CallId, Vec<u8>, Id, HeldId, Receipt),
    Closed,
}

/// Waiting on a known send, or the tick's end and the transient output of that act.
/// The Gate does not keep this output for a repeat. A missing half is terminal.
pub enum Evidence {
    Waiting,
    End(Option<Receipt>, Option<AttemptAnswered>),
}

impl Evidence {
    /// While Chat's port has a pending request, link its act back to B's wait.
    /// An ask for the filler's entry would also hold the outer call, but would
    /// not have a request at the port.
    pub(super) fn observing(state: &State, fill: CallId) -> Self {
        match state {
            State::Held(_, _, _, _, first) if waiting_on(first) == Some(judge::held_of(fill)) => {
                Self::Waiting
            }
            _ => Self::End(None, None),
        }
    }
}

fn uses_tool(message: &Message) -> bool {
    message.role == Role::Tool
        || message
            .parts
            .iter()
            .any(|part| matches!(part, Part::ToolCall { .. } | Part::ToolResult { .. }))
}

fn valid_wire(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"./:_@+-".contains(&c))
}

fn request(Asking { pin, beside }: Asking<'_>, step: &Step) -> Option<Vec<u8>> {
    // Chat reads token limits through f64. Keep the cap positive and exact.
    if !(1..=(1 << 53)).contains(&pin.cap)
        || !valid_wire(&pin.wire)
        || pin.offer.is_empty()
        || pin.model.is_empty()
        || pin.role.is_empty()
        || step.messages.is_empty()
        || step.digest != step.digest_of()
        || step.messages.iter().any(uses_tool)
    {
        return None;
    }
    let mut params = beside.clone();
    params.insert("max_output_tokens".into(), pin.cap.to_string());
    if let Some(effort) = &pin.effort {
        if !EFFORTS.contains(&effort.as_str()) {
            return None;
        }
        params.insert(
            "reasoning_effort".into(),
            serde_json::to_string(effort).ok()?,
        );
    }
    let asked = AttemptAsked {
        offer: pin.offer.clone(),
        kind: CallKind::Generate,
        call: CallAsked {
            bind: Bind::Role(pin.role.clone()),
            messages: step.messages.clone(),
            tools: Vec::new(),
            params,
            schema: None,
            deadline: Some(step.expiry),
            nobody_waits: false,
            voice: None,
        },
        ends_when_held: false,
    };
    Some(
        ActInput {
            args: postcard::to_allocvec(&asked).ok()?,
            ..ActInput::default()
        }
        .encode(),
    )
}

fn waiting_on(receipt: &Receipt) -> Option<HeldId> {
    let mut waits = receipt
        .changed
        .iter()
        .filter(|key| key.table == kinds::TABLE_WAITING);
    let inner = HeldId(Id::from_stored(&waits.next()?.key)?);
    (waits.next().is_none() && inner != call::parked_of(receipt.call)).then_some(inner)
}

fn awaited(prior: &State, call: CallId, held: HeldId, first: &Receipt) -> bool {
    if let State::Held(_, _, _, same, original) = prior {
        return *same == held && original == first;
    }
    first.call == call
        && first.verb == ATTEMPT_FREE_UNKEPT
        && first.end == ReceiptEnd::Held
        && first.outer.is_none()
        && first.actor == first.for_whom
        && held == judge::held_of(call)
        && waiting_on(first).is_some()
        && !first.changed.contains(&call::held_key(&held))
}

fn correlated(first: &Receipt, made: &Receipt) -> bool {
    made.call == first.call
        && made.verb == first.verb
        && made.end == ReceiptEnd::Applied
        && made.id != first.id
        && made.actor == first.actor
        && made.for_whom == first.for_whom
        && made.machine == first.machine
        && made.place == first.place
        && made.outer.is_none()
        && waiting_on(made) == waiting_on(first)
}

fn served(pin: &Pin, made: &Receipt, answer: &AttemptAnswered) -> bool {
    // A provider echo is not an identity: an alias may answer as its snapshot or tag.
    // The answer carries the echo as reported, beside the pinned wire name.
    matches!(answer.answer, SlotAnswer::Served { .. })
        && answer.attempt == made.call.0
        && answer.model == pin.model
        && answer.cost.is_none()
        && made
            .made_with
            .as_ref()
            .is_some_and(|by| by.model == pin.model)
}

fn pending(prior: &State, call: CallId, bytes: &[u8], binding: Id) -> bool {
    match prior {
        State::Held(id, input, original, ..) => {
            (*id, input.as_slice(), *original) == (call, bytes, binding)
        }
        State::New => true,
        State::Closed => false,
    }
}

/// The tick returns the commit's keys in write order. Gate shows B the keys in
/// sorted order. Check the entire receipt, not just its id (which is not a hash
/// of its contents).
fn confirmed(made: &Receipt, repeat: CallAnswer) -> bool {
    let CallAnswer::Done { output, receipt } = repeat else {
        return false;
    };
    let mut sorted = made.clone();
    sorted.changed.sort();
    output.is_empty() && receipt == sorted
}

/// The whole of an attempt that a filler on this machine answered inside the act:
/// nothing was sent, so there is no wait and no second look at it.
fn at_once(pin: &Pin, call: CallId, output: &[u8], made: Receipt) -> Option<Delivered> {
    let answer: AttemptAnswered = postcard::from_bytes(output).ok()?;
    let own = made.call == call
        && made.verb == ATTEMPT_FREE_UNKEPT
        && made.end == ReceiptEnd::Applied
        && made.outer.is_none()
        && made.actor == made.for_whom;
    (own && served(pin, &made, &answer)).then(|| Delivered {
        held: judge::held_of(call),
        first: made.clone(),
        made,
        answer,
        wire: pin.wire.clone(),
    })
}

/// `tell` uses B's proof at the same place on every observation. No error or
/// change of input can send the state back to New, even if Gate kept no call.
pub fn drive<'a>(
    state: &mut State,
    asking: impl Into<Asking<'a>>,
    step: &Step,
    tell: impl FnOnce(CallId, Name, Vec<u8>) -> CallAnswer,
    evidence: Evidence,
) -> Option<Delivered> {
    let prior = std::mem::replace(state, State::Closed);
    let call = step.name();
    let asking = asking.into();
    let pin = asking.pin;
    let bytes = request(asking, step)?;
    // The two facts not carried in AttemptAsked must stay frozen as well.
    let binding = Id::of(
        Purpose::new("native.attempt.binding"),
        &[pin.model.as_bytes(), pin.wire.as_bytes()],
    );
    if !pending(&prior, call, &bytes, binding) {
        return None;
    }
    match evidence {
        Evidence::Waiting => match tell(call, ATTEMPT_FREE_UNKEPT, bytes.clone()) {
            CallAnswer::Held { held, receipt } => {
                if awaited(&prior, call, held, &receipt) {
                    *state = State::Held(call, bytes, binding, held, receipt);
                }
                None
            }
            CallAnswer::Done { output, receipt } if matches!(prior, State::New) => {
                at_once(pin, call, &output, receipt)
            }
            _ => None,
        },
        Evidence::End(Some(made), Some(answer)) => {
            let State::Held(_, _, _, held, first) = prior else {
                return None;
            };
            if !correlated(&first, &made) || !served(pin, &made, &answer) {
                return None;
            }
            confirmed(&made, tell(call, ATTEMPT_FREE_UNKEPT, bytes)).then(|| Delivered {
                held,
                first,
                made,
                answer,
                wire: pin.wire.clone(),
            })
        }
        _ => None,
    }
}

//! The body: one read of the endpoints, and the three entries of `dispatch.seat`.
//!
//! A try (old `dispatch_byoa/dispatcher/execution.rs`, the endpoint arm) is: read the agent's definition
//! (`agentdef.get`), take the ONE slug it names, read whether that slug is an offer bound to the role
//! [`crate::ROLE`] here (`model.offers`), and make ONE unkept attempt at that offer (the Gate keeps
//! no copy of the agent's words). What the endpoint answered is handed back as the try's exhaust, bytes as they came: the
//! seat runs nothing and calls no verb for the agent (DISP-I7).

mod fork;

use crate::forms::*;
use crate::{PACK, ROLE, STREAM_ANSWER, outside, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, AnswerNotAtHand, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

pub struct SeatEndpoint {
    declaration: Declaration,
}

pub fn body() -> SeatEndpoint {
    SeatEndpoint { declaration: crate::declaration() }
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data encodes")
}

fn decode<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| Refusal::new(words::UNREADABLE, format!("{what} does not read as its form")))
}

/// The frame of a nested call: the arguments alone, at the act's own place.
fn frame<T: Serialize>(args: &T) -> Vec<u8> {
    ActInput { args: encode(args), ..ActInput::default() }.encode()
}

/// What a try is about, as far as the seat may say it: the names of its child's need and of the kinds that woke it.
/// The seat reads no row's words (JUDGE-N1), so these names are the situation the persona's kit is compiled for.
pub fn situation(run: &SeatRun) -> String {
    let names = run.child.iter().map(|child| child.need.as_str()).chain(run.wakes.iter().map(|wake| wake.cause.kind.as_str()));
    names.collect::<Vec<_>>().join(" ")
}

/// Where a kit handed to `slug` leaves to, from the offer's locality as `model-routing` shows it. An offer whose
/// locality the seat is not shown (one marked as an outside agent) reads as hosted: the side on which less leaves.
pub fn leaves_to(shown: &OffersShown, slug: &str) -> LeavesTo {
    match shown.able.iter().find(|offer| offer.offer == slug).map(|offer| offer.locality) {
        Some(Locality::OnDevice) => LeavesTo::Home,
        Some(Locality::OwnServer) => LeavesTo::OwnMachines,
        Some(Locality::ThirdParty) | None => LeavesTo::Hosted,
    }
}

/// A try that ends with `word`, with no stream: no word of the endpoint's is handed on.
fn failed(word: Name) -> Answer {
    Answer { output: encode(&SeatEnded { end: SeatEnd::Failed { word }, undone: Vec::new(), streams: Vec::new() }), ..Answer::default() }
}

/// The bytes of a nested call that ended done, or the word a try ends `Failed` with. A HELD call ends the entry
/// REFUSED: the core keeps a held inner act of an act that ends done and drops it, with its ask, when the act ends
/// refused, so no yes is left to send a request no run waits for. The entry never waits: a try of work cannot
/// (NAMES[agent-dispatch]).
fn done_bytes(answer: InnerCall) -> Result<Result<Vec<u8>, Name>, Refusal> {
    match answer {
        InnerCall::Done(bytes) => Ok(Ok(bytes)),
        InnerCall::Held(_) => Err(Refusal::new(words::CALL_HELD_FOR_AN_ASK, "a call of this try was held for an ask: the try ends and nothing is sent")),
        // The inner act ran before and its answer is not kept, or not handed over (two deep): nothing is sent again.
        InnerCall::DoneNotAtHand(AnswerNotAtHand::NotKept | AnswerNotAtHand::Withheld) => Ok(Err(words::ANSWER_NOT_AT_HAND)),
        InnerCall::Refused(refusal) => Ok(Err(refusal.word)),
    }
}

/// The offers bound to the role of outside agents at the act's place, as `model-routing` shows them.
fn offers(core: &dyn CoreCalls) -> Result<OffersShown, Refusal> {
    let asked = OffersAsked { bind: Bind::Role(ROLE.to_string()), kind: CallKind::Generate };
    match core.call_verb(&outside::MODEL_OFFERS, &frame(&asked)) {
        InnerCall::Done(bytes) => decode(&bytes, "the answer of model.offers"),
        InnerCall::Refused(refusal) => Err(refusal),
        _ => Err(Refusal::new(words::ANSWER_NOT_AT_HAND, "model.offers, a read, answered nothing at hand")),
    }
}

/// `seatendpoint.describe`: every slug bound to the role, ready or not, and why not.
pub fn endpoints(shown: OffersShown) -> EndpointsSeen {
    let able = shown.able.into_iter().map(|offer| EndpointSeen { slug: offer.offer, provider: Some(offer.provider), ready: true, why_not: None });
    // An offer marked as an outside agent is passed over by every walk and served by the seat's attempt, which names
    // it: for this seat it is ready (the hub names it so only when nothing else stops it).
    let unable = shown.unable.into_iter().map(|passed| EndpointSeen { slug: passed.offer, provider: None, ready: passed.why == Unable::OutsideAgent, why_not: Some(passed.why) });
    EndpointsSeen { endpoints: able.chain(unable).collect() }
}

/// Whether a try at `slug` may be attempted, as reported by the hub at this place.
pub fn may_attempt(shown: &OffersShown, slug: &str) -> Result<(), Name> {
    attempt_for(shown, slug).map(|_| ())
}

enum Attempt {
    Free,
    Paid,
}

/// Only an offer shown as payable by use can draw on the payer's line. A plan is
/// already paid for. A passed-over offer carries no price: respect the hub's explicit
/// refusal, and let its free attempt judge marked outside agents and resting offers.
fn attempt_for(shown: &OffersShown, slug: &str) -> Result<Attempt, Name> {
    if let Some(offer) = shown.able.iter().find(|offer| offer.offer == slug) {
        return Ok(match offer.paid {
            PaidBy::Use => Attempt::Paid,
            PaidBy::Free | PaidBy::Plan => Attempt::Free,
        });
    }
    match shown.unable.iter().find(|passed| passed.offer == slug) {
        Some(PassedOver { why: Unable::PaidNotCarried, .. }) => Err(Name::new("model.paid_not_carried")),
        Some(_) => Ok(Attempt::Free),
        None => Err(words::SLUG_NOT_BOUND),
    }
}

impl Attempt {
    fn call(self, core: &dyn CoreCalls, asked: &AttemptAsked) -> InnerCall {
        // The paid verb requires a quote in micro-USD. Neither the offer nor the run
        // supplies a price, so bound the request to the smallest positive line hold.
        let (verb, amount) = match self {
            Self::Free => (outside::MODEL_ATTEMPT_FREE_UNKEPT, None),
            Self::Paid => (outside::MODEL_ATTEMPT_PAID_UNKEPT, Some(1)),
        };
        let input = ActInput { args: encode(asked), amount, ..ActInput::default() };
        core.call_verb(&verb, &input.encode())
    }
}

/// The word the endpoint is sent for a wake's class: fixed words, not the enum's names.
fn class_word(class: MessageClass) -> &'static str {
    match class {
        MessageClass::Interrupt => "interrupt",
        MessageClass::Steer => "steer",
        MessageClass::FollowUp => "follow_up",
        MessageClass::Digest => "digest",
    }
}

/// How a failed answer ends, told apart by whether the request left (old `dispatcher/execution.rs:38, :64-73`: no
/// text of the provider's is handed on, only the class's word). `None`: nothing left, no receipt word says the
/// endpoint was reached: `Unsupported` and `InvalidRequest` are made before any send (by model-routing before its
/// filler is called, by the filler while it builds the request).
pub fn receipt_of_a_failure(class: FailureClass) -> Option<Name> {
    use FailureClass::*;
    match class {
        NotSent | RouteRefused | Unsupported | InvalidRequest => None,
        Timeout | CutAfterSend => Some(words::END_NOT_KNOWN),
        RateLimited | QuotaSpent | ServerError | Auth | SeatSignedOut | Empty | ContextExceeded | ContentFiltered => Some(words::REFUSED_BY_ENDPOINT),
    }
}

/// How a try ends that its attempt ended with a WORD (a refusal, or an answer not at hand): `model.not_confirmed`, and
/// an attempt that ran before whose answer is not at hand, say that a request may have left, so the end is not known
/// and the seat does not send again. Every other word of the attempt is said before any send (the hub's names: it
/// never says that nothing was sent where it may run again after a wait), and the seat hands it on as it is.
pub fn receipt_of_an_attempts_word(word: &Name) -> Option<Name> {
    (word == &outside::MODEL_NOT_CONFIRMED || word == &words::ANSWER_NOT_AT_HAND).then_some(words::END_NOT_KNOWN)
}

/// The one request of a try: the definition's instructions, then what fills its persona hole (`kit`: the text
/// `persona.kit.compile` answered, a second system part), then the try's wakes and its child's prompt BY REFERENCE
/// (kind and key), never a row's words: the seat reads no other pack's rows (JUDGE-N1).
pub fn request(definition: &Definition, run: &SeatRun, kit: Option<&str>) -> Vec<Message> {
    let text = |text: String| Part::Text { text, signature: None };
    let key = |row: &core_pack_api::rows::store::RowKey| format!("{}/{}", row.table.as_str(), row.key.iter().map(|b| format!("{b:02x}")).collect::<String>());
    let mut references: Vec<String> = run.wakes.iter().map(|wake| format!("{{\"wake\":\"{}\",\"kind\":\"{}\",\"row\":\"{}\",\"class\":\"{}\"}}", wake.wake.to_hex(), wake.cause.kind.as_str(), key(&wake.cause.row), class_word(wake.class))).collect();
    references.extend(run.child.iter().map(|child| format!("{{\"prompt\":\"{}\",\"need\":\"{}\"}}", key(&child.prompt), child.need.as_str())));
    let mut messages = Vec::new();
    if !definition.instructions.is_empty() {
        messages.push(Message { role: Role::System, parts: vec![text(definition.instructions.clone())] });
    }
    if let Some(kit) = kit.filter(|kit| !kit.is_empty()) {
        messages.push(Message { role: Role::System, parts: vec![text(kit.to_string())] });
    }
    messages.push(Message { role: Role::User, parts: vec![text(format!("[{}]", references.join(",")))] });
    messages
}

/// NAMES[agentdef]: a child names its definition and version; a resident agent's definition and
/// version come from `agentdef.seat_of` for its admitted person id, falling back to `run.agent`
/// only when no binding exists or the installed pack predates `agentdef.seat_of`.
fn definition_asked(core: &dyn CoreCalls, run: &SeatRun) -> Result<Result<GetArgs, Name>, Refusal> {
    if let Some(child) = &run.child {
        return Ok(Ok(GetArgs { definition: child.definition, version: Some(child.version) }));
    }
    let seat = core.call_verb(
        &outside::AGENTDEF_SEAT_OF,
        &frame(&SeatOfArgs { agent: run.agent }),
    );
    if matches!(
        &seat,
        InnerCall::Refused(refusal)
            if refusal.word == outside::NO_SUCH_VERB
                || refusal.word == outside::AGENTDEF_NO_SUCH_AGENT
    ) {
        return Ok(Ok(GetArgs { definition: run.agent, version: None }));
    }
    let bytes = match done_bytes(seat)? {
        Ok(bytes) => bytes,
        Err(word) => return Ok(Err(word)),
    };
    let seat: SeatOf = decode(&bytes, "the answer of agentdef.seat_of")?;
    Ok(Ok(GetArgs { definition: seat.definition, version: Some(seat.version) }))
}

impl SeatEndpoint {
    pub(crate) fn run(&self, core: &dyn CoreCalls, place: Place, args: &[u8]) -> Result<Answer, Refusal> {
        let run: SeatRun = decode(args, "the request of dispatch.seat.run")?;
        let asked = match definition_asked(core, &run)? {
            Ok(asked) => asked,
            Err(word) => return Ok(failed(word)),
        };
        let saved = core.call_verb(&outside::AGENTDEF_GET, &frame(&asked));
        let mut seen: DefinitionSeen = match done_bytes(saved)? {
            Ok(bytes) => decode(&bytes, "the answer of agentdef.get")?,
            Err(word) => return Ok(failed(word)),
        };
        if seen.fields.seat.as_ref() != Some(&PACK) {
            return Ok(failed(words::NOT_THIS_SEAT));
        }
        if !seen.on || seen.retired {
            return Ok(failed(words::AGENT_OFF));
        }
        let Some(slug) = seen.fields.models.first() else { return Ok(failed(words::NO_ENDPOINT_NAMED)) };
        // The role binds the endpoint; the Owner's mark on its offer (`OfferRow.outside_agent`) keeps it out of every walk.
        let shown = offers(core)?;
        let attempt = match attempt_for(&shown, slug) {
            Ok(attempt) => attempt,
            Err(word) => return Ok(failed(word)),
        };
        // A forked child is sent the instructions it was started with; its seat and its endpoint are the ones above.
        match fork::instructions(core, &run)? {
            Ok(Some(rendered)) => seen.fields.instructions = rendered,
            Ok(None) => {}
            Err(word) => return Ok(failed(word)),
        }
        // THE PERSONA HOLE (the continuity plan, N3): a definition that names one is sent the kit of its agent, as
        // `persona` compiles it for this try, in every request: a try of this seat is ONE request, the first model
        // call of its session, and nothing folds inside it. An absent compiler or an empty kit lets the try run
        // without its person. Other refusals stop it before any send. An endpoint with a host the Owner chose is
        // served the kit as one on his own machines is. The seat knows no window of the endpoint, so it names
        // no room: the kit's own Setting bounds it where the Owner set one.
        let kit = match &seen.fields.persona_hole {
            None => None,
            Some(_) => {
                let asked = KitCompileArgs { person: run.agent, situation: situation(&run), room_tokens: u32::MAX, reader: slug.clone(), leaves_to: leaves_to(&shown, slug) };
                let framed = ActInput { place: Some(place), args: encode(&asked), ..ActInput::default() }.encode();
                match done_bytes(core.call_verb(&outside::PERSONA_KIT_COMPILE, &framed))? {
                    Ok(bytes) => Some(decode::<Kit>(&bytes, "the answer of persona.kit.compile")?),
                    Err(word)
                        if word == outside::NO_SUCH_VERB || word == outside::NOT_AVAILABLE_HERE =>
                    {
                        None
                    }
                    Err(word) => return Ok(failed(word)),
                }
            }
        };
        let answered_as = if seen.fields.persona_hole.is_some()
            && kit.as_ref().is_none_or(|kit| kit.parts.is_empty())
        {
            words::ANSWERED_WITHOUT_PERSON
        } else {
            words::ANSWERED
        };
        let call = CallAsked { bind: Bind::Role(ROLE.to_string()), messages: request(&seen.fields, &run, kit.as_ref().map(|kit| kit.text.as_str())), tools: Vec::new(), params: BTreeMap::new(), schema: None, deadline: run.wrap_at, nobody_waits: false, voice: None };
        let asked = AttemptAsked { offer: slug.clone(), kind: CallKind::Generate, call, ends_when_held: false };
        let bytes = match done_bytes(attempt.call(core, &asked))? {
            Ok(bytes) => bytes,
            // The hub's word as it is, translated into nothing; the receipt says whether a request may have left.
            Err(word) => {
                let receipt = receipt_of_an_attempts_word(&word);
                let answer = failed(word);
                return Ok(match receipt {
                    Some(receipt) => answer.ending_in(receipt),
                    None => answer,
                });
            }
        };
        let answered: AttemptAnswered = decode(&bytes, "the answer of the attempt")?;
        if let SlotAnswer::Failed(failure) = &answered.answer {
            // The streams stay empty: the provider's own text (`Failure.detail`) is not handed on. Whatever the end,
            // the run reads failed and the seat sends nothing again.
            let answer = failed(failure.class.word());
            return Ok(match receipt_of_a_failure(failure.class) {
                Some(receipt) => answer.ending_in(receipt),
                None => answer,
            });
        }
        // The answer is data: its bytes as model-routing handed them, for the try's exhaust. A provider with a host
        // is reached with the login the broker places (the seat cannot see whether its row names one: the safe side).
        let stream = StreamLeft { label: STREAM_ANSWER, used_a_secret: answered.locality != Locality::OnDevice, bytes };
        Ok(Answer { output: encode(&SeatEnded { end: SeatEnd::Ended, undone: Vec::new(), streams: vec![stream] }), ..Answer::default() }.ending_in(answered_as))
    }
}

impl CompiledBody for SeatEndpoint {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.declaration.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| Refusal::new(words::UNREADABLE, format!("{name} is no verb of this pack")))?;
        let args = read_input(verb, &cx.place, input)?.args;
        let output = if name == &verbs::DESCRIBE {
            encode(&endpoints(offers(core)?))
        } else if name == &verbs::SEAT_DESCRIBE {
            // An outside seat: its run has tools of its own and is not taken again.
            encode(&SeatDescribed { outside: true })
        } else if name == &verbs::SEAT_NOTE {
            let _: SeatNote = decode(&args, "the request of dispatch.seat.note")?;
            // Every try is one request: no run stands between two tries to take a note.
            encode(&SeatNoted { taken: false })
        } else {
            return self.run(core, cx.place, &args);
        };
        Ok(Answer { output, ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Continue])
    }
}

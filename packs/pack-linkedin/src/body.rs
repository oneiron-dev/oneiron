//! The entries of the pack. Each is called by the Gate with one context, a view of one moment and the input's
//! frame, and answers with output bytes and a `Batch`; it writes nothing itself, judges no permission and starts
//! nothing. The box's verbs it calls are acts of their own, judged by the Gate: a press of a member's send asks.
//!
//! The send (`encode`) reads the member's seat, journals what the conversation showed before, types the words and
//! presses the send control, all in ONE commit: the journal row stands before the press leaves (the box's effects
//! leave after the commit), and a repeat under the same key answers from the row and presses nothing. The outcome is
//! the read-back (`lookup`): proved, or "cannot tell"; never "not there", and never a second press.

use crate::conversation::{self, ORIGIN};
use crate::forms::{
    Act, ActArgs, AfterSend, Decoded, DecodeRequest, Described, EncodeRequest, Encoded, EventIn, EventSort, LookedUp, LookupRequest, Observed, ObserveArgs, PressArgs, PullRequest, Pulled, PulledPage, Repeat, SeatArgs, SeatRef, SeatRow, SeatSet, SeatUnset, SeatUnsetArgs,
    SendRow, SendState, WordCarried, browser,
};
use crate::proof::{self, ConnectBefore, SendSeen};
use crate::{PACK, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The word of a direct message in an open conversation (the old manifest's `send_dm`, the channels pack's `send`).
pub const WORD_MESSAGE: &str = "send";
/// The word of a request to connect (the old manifest's `connect_request`).
pub const WORD_CONNECT: &str = "connect";

pub struct LinkedInBody {
    declaration: Declaration,
    pin: Pin,
}

impl LinkedInBody {
    pub fn new() -> LinkedInBody {
        let declaration = crate::declaration();
        let pin = declaration.pin();
        LinkedInBody { declaration, pin }
    }

    fn frame(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<core_pack_api::InputRead, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        read_input(decl, &cx.place, input)
    }

    fn kind(&self, name: &Name) -> &core_pack_api::rows::store::KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("the declaration this body is made from holds every kind of the pack")
    }
}

impl Default for LinkedInBody {
    fn default() -> Self {
        LinkedInBody::new()
    }
}

impl CompiledBody for LinkedInBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let frame = self.frame(name, cx, input)?;
        match name {
            n if n == &verbs::SEAT_SET => seat_set(self, cx, decode(&frame.args)?, core),
            n if n == &verbs::SEAT_UNSET => seat_unset(cx, view, decode(&frame.args)?),
            n if n == &verbs::DESCRIBE => answer(&described(), Batch::new()),
            n if n == &verbs::ENCODE => encode(self, cx, view, decode(&frame.args)?, frame.recipients.len(), core),
            n if n == &verbs::LOOKUP => lookup(cx, view, decode(&frame.args)?, core),
            n if n == &verbs::PULL_PLAN => pull_plan(decode(&frame.args)?, view, cx, core),
            n if n == &verbs::DECODE => decode_page(cx, decode(&frame.args)?),
            _ => Err(no_such_entry(name)),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// What LinkedIn carries: a direct message in an open conversation and a request to connect, text only, neither
/// safe to repeat, no price (the old `linkedin_manifest`).
pub fn described() -> Described {
    let word = |word: &str, platform_call: &str, creates_a_message: bool, terms: &str| WordCarried {
        word: word.into(),
        platform_call: platform_call.into(),
        interrupts: true,
        after: AfterSend::FireAndForget,
        repeat: Repeat::NonIdempotentInterrupt,
        carries_text: true,
        about_a_message: false,
        creates_a_message,
        terms: Some(terms.into()),
        metered: false,
    };
    Described {
        platform: PACK,
        pushes: false,
        words: vec![
            word(WORD_MESSAGE, "send_message", true, "LinkedIn does not support automated sending; your own signed-in seat presses each send, and LinkedIn may restrict an account that sends at a machine's pace."),
            word(WORD_CONNECT, "connect_with_person", false, "LinkedIn limits requests to connect; your own signed-in seat presses each one."),
        ],
    }
}

/// The key of the seat row of `identity` for the person `for_whom`: a seat one person named is pressed only in
/// sends made for that person.
fn seat_key(identity: &Id, for_whom: &Id) -> RowKey {
    RowKey::by_id(kinds::SEAT, Id::of(crate::purposes::JOURNAL, &[identity.as_bytes(), for_whom.as_bytes()]))
}

fn send_key(key: &Id) -> RowKey {
    RowKey::by_id(kinds::SEND, *key)
}

/// `linkedin.seat.set`: the seat must be one the caller's `browser.seat.read` gives (the box cuts seats to the call's
/// place and its reader); the row holds its id alone.
fn seat_set(body: &LinkedInBody, cx: &ActContext, args: SeatArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let _: crate::forms::SeatSeen = inner(core, &browser::SEAT_READ, &SeatRef { seat: args.seat }, Vec::new())?.ok_or_else(|| unreadable("the seat"))?;
    let row = Draft::in_form(seat_key(&args.identity, &cx.for_whom.id), body.kind(&kinds::SEAT).name.clone(), cx.place, &SeatRow { seat: args.seat }).map_err(|_| unreadable("the seat row"))?;
    answer(&SeatSet { identity: args.identity, seat: args.seat }, Batch::new().put(row))
}

/// `linkedin.seat.unset`: the caller's own row for the identity goes, when it stands inside the call's place.
fn seat_unset(cx: &ActContext, view: &dyn View, args: SeatUnsetArgs) -> Result<Answer, Refusal> {
    let key = seat_key(&args.identity, &cx.for_whom.id);
    let removed = own_row::<SeatRow>(cx, view, &key).is_some();
    let batch = if removed { Batch::new().delete(key) } else { Batch::new() };
    answer(&SeatUnset { identity: args.identity, removed }, batch)
}

/// A row of the pack's own table by its key, cut to the call's place: a row out of reach is one that is not there.
fn own_row<T: DeserializeOwned + Serialize>(cx: &ActContext, view: &dyn View, key: &RowKey) -> Option<T> {
    let row = view.get(key)?;
    if !row.place.is_inside(&cx.place) {
        return None;
    }
    row.read_in_form::<T>().ok()
}

/// The send at LinkedIn (`channels.platform.encode`).
fn encode(body: &LinkedInBody, cx: &ActContext, view: &dyn View, request: EncodeRequest, recipients: usize, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    // A send that names a list of people in one act, while sweeps are off: refused, naming the key.
    let sweeps = cx.settings.get(&keys::SWEEPS).and_then(Value::as_bool).unwrap_or(false);
    if recipients > 1 && !sweeps {
        return Err(Refusal::new(words::NO_SWEEPS, format!("this send names {recipients} people in one act; LinkedIn restricts an account that writes to many people at a machine's pace, and {} is off: the Owner turns it on", keys::SWEEPS)));
    }
    // ONE SEND UNDER ONE KEY: a repeat answers from the journal and presses nothing.
    if let Some(row) = own_row::<SendRow>(cx, view, &send_key(&request.key)) {
        return answer(&repeat_answer(&row), Batch::new());
    }
    let seat = own_row::<SeatRow>(cx, view, &seat_key(&request.identity, &cx.for_whom.id))
        .ok_or_else(|| Refusal::new(words::NO_SEAT, format!("no seat of the box is named for this LinkedIn address: sign in in a seat and call {}", verbs::SEAT_SET)))?
        .seat;
    let observed = look(core, seat)?.ok_or_else(|| unreadable("the box's look"))?;
    if !conversation::signed_in(&observed) {
        return Err(session_ended());
    }
    let page = conversation::read_page(&observed, &request.from);
    let mut row = SendRow { seat, thread: proof::fingerprint(&request.thread), words: proof::fingerprint(&request.text), before: Vec::new(), press: None, state: SendState::Pressed };
    let target = match request.word.as_str() {
        WORD_MESSAGE => {
            if page.thread.as_deref() != Some(request.thread.as_str()) {
                return answer(&Encoded::Failed { reason: "seat_not_at_conversation".into() }, Batch::new());
            }
            let messages = conversation::page_messages(&request.thread, &page.text);
            row.before = proof::ids_before(&messages);
            // The message composer by its name: the page has other text boxes (the search at its top), and words
            // typed there would leave as a search while the press sent what the composer held.
            let composer = observed.rows.iter().find(|r| r.role == "textbox" && r.press.is_none() && r.secret.is_none() && r.name.to_ascii_lowercase().contains("message"));
            let Some(composer) = composer else { return answer(&Encoded::Failed { reason: "no_composer".into() }, Batch::new()) };
            let typed = ActArgs { seat, act: Act::Type { target: composer.target.clone(), text: request.text.clone(), clear: true } };
            if let Step::Held(held) = step(core, &browser::ACT, &typed, &request)? {
                return Ok(Answer::waiting_on(held));
            }
            send_control(&observed, "send")
        }
        WORD_CONNECT => {
            let on_profile = conversation::profile_member(&observed.address).is_some_and(|member| member.eq_ignore_ascii_case(&request.thread));
            let before = if on_profile { proof::connect_before(conversation::connection(&observed)) } else { ConnectBefore::CannotTell };
            match before {
                ConnectBefore::AlreadyStands(state) => {
                    row.state = SendState::AlreadyStands;
                    let batch = journal(body, cx, view, core, &request, &row)?;
                    return answer(&Encoded::Failed { reason: format!("already_{}", connection_word(state)) }, batch);
                }
                ConnectBefore::CannotTell => return answer(&Encoded::Failed { reason: "connection_state_not_shown".into() }, Batch::new()),
                // A note is typed into a dialog the press opens: a step chain the box does not give one act yet.
                ConnectBefore::Press if !request.text.trim().is_empty() => return answer(&Encoded::Failed { reason: "note_not_carried_yet".into() }, Batch::new()),
                ConnectBefore::Press => send_control(&observed, "connect"),
            }
        }
        _ => return Err(unreadable("the word")),
    };
    let Some(target) = target else { return answer(&Encoded::Failed { reason: "no_send_control".into() }, Batch::new()) };
    match step(core, &browser::PRESS_SEND, &PressArgs { seat, target }, &request)? {
        Step::Held(held) => return Ok(Answer::waiting_on(held)),
        Step::Started(step) => row.press = step,
    }
    let batch = journal(body, cx, view, core, &request, &row)?;
    answer(&Encoded::Leaving, batch)
}

/// What a repeat of a journalled send answers: the press was asked once; its outcome is the look-up's.
fn repeat_answer(row: &SendRow) -> Encoded {
    match row.state {
        SendState::Pressed => Encoded::Leaving,
        SendState::AlreadyStands => Encoded::Failed { reason: "already_stands".into() },
    }
}

fn connection_word(state: conversation::Connection) -> &'static str {
    match state {
        conversation::Connection::Pending => "pending",
        conversation::Connection::Connected => "connected",
        conversation::Connection::Connectable => "connectable",
    }
}

/// The control of the send class whose name is `name`: the box says which verb a click of a row goes under.
fn send_control(observed: &Observed, name: &str) -> Option<String> {
    observed.rows.iter().find(|r| r.press.as_ref() == Some(&browser::PRESS_SEND) && crate::page_text::normalize_whitespace(&r.name).eq_ignore_ascii_case(name)).map(|r| r.target.clone())
}

/// The journal row of one send, written from the turn: the turn's readers read it, the turn's erase takes it.
fn journal(body: &LinkedInBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, request: &EncodeRequest, row: &SendRow) -> Result<Batch, Refusal> {
    let draft = Draft::in_form(send_key(&request.key), kinds::SEND, cx.place, row).map_err(|_| unreadable("the journal row"))?;
    core.memory().put_table_row(view, body.kind(&kinds::SEND), &writer(cx, core), draft, std::slice::from_ref(&request.source))
}

fn writer(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    let writer = core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Outside });
    WriteContext { writer, at: cx.at }
}

/// The read-back (`channels.platform.lookup`): the seat's page read fresh against the journal.
fn lookup(cx: &ActContext, view: &dyn View, request: LookupRequest, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    // No journal row: no press was asked under this key in a commit this reader is shown, or the turn was erased
    // (its erase takes the row). Neither proves that nothing went.
    let Some(row) = own_row::<SendRow>(cx, view, &send_key(&request.key)) else { return answer(&LookedUp::CannotTell, Batch::new()) };
    if row.state == SendState::AlreadyStands {
        return answer(&LookedUp::Refused { reason: "already_stands".into() }, Batch::new());
    }
    let observed = match core.call_verb(&browser::OBSERVE, &ActInput { args: encode_form(&ObserveArgs { seat: row.seat, full: true, cursor: None }), ..ActInput::default() }.encode()) {
        InnerCall::Done(bytes) => postcard::from_bytes::<Observed>(&bytes).ok(),
        InnerCall::Refused(refusal) if refusal.word.as_str() == browser::HELD_BY_PERSON => return answer(&LookedUp::WaitsForAPerson, Batch::new()),
        _ => None,
    };
    let Some(observed) = observed.filter(conversation::signed_in) else { return answer(&LookedUp::CannotTell, Batch::new()) };
    let looked_up = match conversation::profile_member(&observed.address) {
        // A request to connect: the profile read fresh shows the request pending, or the members connected.
        Some(member) if proof::fingerprint(&member) == row.thread => match proof::connect_proved(conversation::connection(&observed)) {
            true => LookedUp::Taken { service_id: format!("connect:{member}") },
            false => LookedUp::CannotTell,
        },
        _ => {
            let page = conversation::read_page(&observed, "");
            let at_thread = page.thread.as_deref().is_some_and(|thread| proof::fingerprint(thread) == row.thread);
            // The box's look names no sender and no id of a message (NAMES-GAP[browser-automation]): the page is
            // text, and text proves nothing. When the look carries them, the attributed read goes here.
            match at_thread.then(|| proof::judge_send(&[], &row.before, &row.words)) {
                Some(SendSeen::Proved { id }) => LookedUp::Taken { service_id: id },
                _ => LookedUp::CannotTell,
            }
        }
    };
    answer(&looked_up, Batch::new())
}

/// The pull (`channels.platform.pull_plan`): the page the member's seat shows, as bytes for `decode`. A session that
/// ended stops the pull, and the cursor does not move.
fn pull_plan(request: PullRequest, view: &dyn View, cx: &ActContext, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let seat = own_row::<SeatRow>(cx, view, &seat_key(&request.identity, &cx.for_whom.id)).ok_or_else(|| Refusal::new(words::NO_SEAT, format!("no seat is named for this LinkedIn address: {}", verbs::SEAT_SET)))?.seat;
    let observed = look(core, seat)?.ok_or_else(|| unreadable("the box's look"))?;
    if !conversation::signed_in(&observed) {
        return Err(session_ended());
    }
    let page = conversation::read_page(&observed, &request.from);
    let last = page.thread.as_deref().and_then(|thread| conversation::page_messages(thread, &page.text).pop()).map(|message| message.id);
    answer(&Pulled { bytes: encode_form(&PulledPage { own_member: request.from, observed }), cursor: last.or(request.cursor), more: false }, Batch::new())
}

/// The events of a conversation's page (`channels.platform.decode`), keyed by LinkedIn's own ids: each turn of
/// another member, from that member's profile key. The seat's own turns are not events: what the vault sent is a
/// delivery, and a turn with no member's link names nobody it came from.
fn decode_page(cx: &ActContext, request: DecodeRequest) -> Result<Answer, Refusal> {
    let pulled: PulledPage = postcard::from_bytes(&request.bytes).map_err(|_| unreadable("the page"))?;
    let page = conversation::read_page(&pulled.observed, &pulled.own_member);
    let Some(thread) = page.thread.clone() else { return answer(&Decoded { events: Vec::new() }, Batch::new()) };
    let events = conversation::page_messages(&thread, &page.text)
        .into_iter()
        .filter_map(|message| {
            let sender = message.sender?;
            let (_, member) = page.members.iter().find(|(name, _)| name.eq_ignore_ascii_case(&sender))?;
            let id = conversation::normalize_message_id(&message.id)?;
            Some(EventIn { id, thread: thread.clone(), from: member.clone(), sort: EventSort::Message, text: message.text, about: None, mark: None, taken_back: false, at: cx.at, reaction_id: None })
        })
        .collect();
    answer(&Decoded { events }, Batch::new())
}

/// The seat's look. `None`: the box answered bytes that do not read.
fn look(core: &dyn CoreCalls, seat: Id) -> Result<Option<Observed>, Refusal> {
    inner(core, &browser::OBSERVE, &ObserveArgs { seat, full: true, cursor: None }, Vec::new())
}

/// A read of the box: its answer, or its refusal as it stands.
fn inner<A: Serialize, T: DeserializeOwned>(core: &dyn CoreCalls, verb: &Name, args: &A, binds: Vec<RowKey>) -> Result<Option<T>, Refusal> {
    match core.call_verb(verb, &ActInput { args: encode_form(args), binds, ..ActInput::default() }.encode()) {
        InnerCall::Done(bytes) => Ok(postcard::from_bytes(&bytes).ok()),
        InnerCall::Refused(refusal) => Err(refusal),
        InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => Ok(None),
    }
}

enum Step {
    /// The box started the step: its id, when the answer was at hand.
    Started(Option<Id>),
    Held(core_pack_api::HeldAct),
}

/// An act of the box that carries the send's words or presses its control. It names the turn the words come from
/// (`binds`): under one yes the Owner said yes to that row as it stood.
fn step<A: Serialize>(core: &dyn CoreCalls, verb: &Name, args: &A, request: &EncodeRequest) -> Result<Step, Refusal> {
    match core.call_verb(verb, &ActInput { args: encode_form(args), binds: vec![request.source.clone()], ..ActInput::default() }.encode()) {
        InnerCall::Done(bytes) => Ok(Step::Started(postcard::from_bytes::<crate::forms::StepStarted>(&bytes).ok().map(|started| started.step))),
        InnerCall::DoneNotAtHand(_) => Ok(Step::Started(None)),
        InnerCall::Held(held) => Ok(Step::Held(held)),
        InnerCall::Refused(refusal) => Err(refusal),
    }
}

fn session_ended() -> Refusal {
    Refusal::new(words::SESSION_ENDED, format!("the LinkedIn session in the seat ended (the page is not a signed-in page of {ORIGIN}): sign in again in the box, typing the password yourself in a takeover"))
}

fn answer<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode_form(output), batch, ..Answer::default() })
}

fn encode_form<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data encodes")
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| unreadable("the arguments"))
}

fn unreadable(what: &str) -> Refusal {
    Refusal::new(words::UNREADABLE, format!("{what} does not read as its form, or is not shown to this reader"))
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the linkedin pack has no entry {name}"))
}

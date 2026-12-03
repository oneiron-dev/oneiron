//! The entries of the pack. Each is called by the Gate with one context, a view of one moment and the input's
//! frame, and answers with output bytes and a `Batch`; it writes nothing itself, judges no permission and starts
//! nothing. The box's verbs it calls are acts of their own, judged by the Gate: a press of a member's send asks.
//!
//! The send (`encode`) PROVES who sends before anything reaches the page: the identity the request names is the
//! member's own live delegated LinkedIn address (`identity.read.own`), the seat is the member's own bound row, and
//! the account the page shows signed in is that address. It matches the approved recipients to the people the live
//! conversation shows (fail closed). Then the JOURNAL of the send is COMMITTED by the pack's own inner write before the
//! words are typed; the typed text is PROVED applied (the step's settled state) and read back in the message box of
//! the same conversation before the press is prepared and pressed. A press whose journal could not be written is
//! never asked; a repeat under the same key answers from the row and presses nothing; an end nobody knows is "not
//! confirmed", never sent again. The outcome is the read-back (`lookup`): proved, or "cannot tell"; never "not there".
//! Every inner call that may be held names the turn and the seat's row in `ActInput::binds`.

use crate::conversation::{self, ORIGIN};
use crate::forms::{
    Act, ActArgs, AddressSeen, AddressShape, AfterSend, DecodeRequest, Decoded, Described, EncodeRequest, Encoded, EventIn, EventSort, JournalKept, JournalPut, LookedUp, LookupRequest, ObserveArgs, Observed, PressArgs, PressStep, PullRequest,
    Pulled, PulledMessage, PulledPage, ReadAnswer, ReadArgs, Repeat, SeatArgs, SeatRef, SeatRow, SeatSeen, SeatSet, SeatUnset, SeatUnsetArgs, SendRow, SendState, SendWord, StateSeen, StepStarted, Steps, WordCarried, browser, identity,
};
use crate::proof::{self, ConnectBefore, SendSeen};
use crate::{PACK, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordId, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HeldAct, HookOutcome, HookPoint, InnerCall, Pin, Recipient, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The word of a direct message in an open conversation (the old manifest's `send_dm`, the channels pack's `send`).
pub const WORD_MESSAGE: &str = "send";
/// The word of a request to connect (the old manifest's `connect_request`).
pub const WORD_CONNECT: &str = "connect";
/// The most bytes of the words of one message (old `verified_send.rs`, its content bound of 16 KiB).
pub const MAX_TEXT_BYTES: usize = 16 * 1024;
/// The most messages one pull hands on: a ceiling that keeps the process alive on a hostile page, no policy.
pub const MAX_PULLED_MESSAGES: usize = 10_000;
/// The most pages of one look that are walked (`Observed.next`): a ceiling that keeps the process alive, no policy.
pub const MAX_LOOK_PAGES: usize = 1_000;

/// THE SEND IS NOT BUILT TO THE REAL BOX, and this build sends nothing (the fifth run, the outside reader's HIGH 1 to
/// 5). The code under the refusal types, looks, prepares and presses in ONE act, but an outside effect leaves only
/// after its act is written, so on the real box the typed words are still unknown when the body checks them; the
/// box's prepared press freezes the control, not the draft's words or its recipients; and a delivery is proved by a
/// message at the right place, not by this press's own id. `false` in every build that ships; the pack's own bench
/// (`cfg(test)`, no key, Setting or feature) opens it to keep the code under it proved for the next wave.
pub(crate) fn send_built_to_the_real_box() -> bool {
    #[cfg(test)]
    return crate::tests_body::BENCH_SEND_OPEN.with(std::cell::Cell::get);
    #[cfg(not(test))]
    false
}

/// The refusal of every send and request to connect in this build, before the box is called.
fn send_not_offered(word: &str) -> Refusal {
    Refusal::new(
        words::SEND_NOT_OFFERED,
        format!(
            "this build sends nothing at LinkedIn ({word:?}): it waits for a press the box binds to the draft's words and its recipients (NAMES-GAP[browser-automation]), for the send built as work over the box's outcomes, one step a try (an outside effect leaves only after its act is written), and for G74; nothing was looked at, typed, pressed or journalled"
        ),
    )
}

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
            n if n == &verbs::SEAT_SET => seat_set(cx, decode(&frame.args)?, core),
            n if n == &verbs::SEAT_UNSET => seat_unset(cx, view, decode(&frame.args)?),
            n if n == &verbs::JOURNAL_PUT => journal_put(self, cx, view, decode(&frame.args)?, core),
            n if n == &verbs::DESCRIBE => answer(&described(), Batch::new()),
            n if n == &verbs::ENCODE => encode(cx, view, decode(&frame.args)?, &frame.recipients, core),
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

/// What LinkedIn carries: a direct message in an open conversation and a request to connect, neither safe to
/// repeat, no price (the old `linkedin_manifest`). A request to connect carries no note yet: its text is empty.
pub fn described() -> Described {
    let word = |word: &str, platform_call: &str, carries_text: bool, creates_a_message: bool, terms: &str| WordCarried {
        word: word.into(),
        platform_call: platform_call.into(),
        interrupts: true,
        after: AfterSend::FireAndForget,
        repeat: Repeat::NonIdempotentInterrupt,
        carries_text,
        about_a_message: false,
        creates_a_message,
        terms: Some(terms.into()),
        metered: false,
    };
    Described {
        platform: PACK,
        pushes: false,
        words: vec![
            word(WORD_MESSAGE, "send_message", true, true, "LinkedIn does not support automated sending; your own signed-in seat presses each send, and LinkedIn may restrict an account that sends at a machine's pace."),
            word(WORD_CONNECT, "connect_with_person", false, false, "LinkedIn limits requests to connect; your own signed-in seat presses each one."),
        ],
    }
}

/// The key of the seat row of the member `for_whom` for the address `identity`. The member's id comes FIRST: every
/// entry reads only the key of the member the act is for, and the core's rule `SubjectAndOwner` (need G95 for a plain
/// table) reads its subject from the key's first stored id.
pub fn seat_key(for_whom: &Id, identity: &Id) -> RowKey {
    let mut key = for_whom.to_stored().to_vec();
    key.extend_from_slice(&identity.to_stored());
    RowKey::new(kinds::SEAT, key)
}

fn send_key(key: &Id) -> RowKey {
    RowKey::by_id(kinds::SEND, *key)
}

/// `linkedin.seat.set`: the identity must be the caller's own live delegated LinkedIn address, and the seat one
/// the box answers this caller (a seat answers only its run: who opened it, for whom, its holder, an Owner).
fn seat_set(cx: &ActContext, args: SeatArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    members_address(core, &args.identity, &cx.for_whom.id)?;
    let seen: SeatSeen = inner(core, &browser::SEAT_READ, &SeatRef { seat: args.seat }, Vec::new())?.ok_or_else(|| unreadable("the seat"))?;
    if seen.seat != args.seat {
        return Err(unreadable("the seat"));
    }
    let row = Draft::in_form(seat_key(&cx.for_whom.id, &args.identity), kinds::SEAT, cx.place, &SeatRow { seat: args.seat, unbound_at: None }).map_err(|_| unreadable("the seat row"))?;
    answer(&SeatSet { identity: args.identity, seat: args.seat }, Batch::new().put(row))
}

/// `linkedin.seat.unset`: the caller's own bound row for the identity is UNBOUND at the same key, with the moment
/// (a put travels to the vault's other machines; a plain delete does not).
fn seat_unset(cx: &ActContext, view: &dyn View, args: SeatUnsetArgs) -> Result<Answer, Refusal> {
    let key = seat_key(&cx.for_whom.id, &args.identity);
    let bound = own_row::<SeatRow>(cx, view, &key).filter(|(row, _)| row.unbound_at.is_none());
    let batch = match &bound {
        Some((row, place)) => Batch::new().put(Draft::in_form(key, kinds::SEAT, *place, &SeatRow { seat: row.seat, unbound_at: Some(cx.at) }).map_err(|_| unreadable("the seat row"))?),
        None => Batch::new(),
    };
    answer(&SeatUnset { identity: args.identity, removed: bound.is_some() }, batch)
}

/// `linkedin.journal.put`: the journal row of one send, written from the turn (its readers read it, its erase
/// takes it). Called by `encode` as an inner act, so that the row is COMMITTED before the press is asked. ONLY THIS
/// PACK'S OWN BODY calls it (`CoreCalls::calling_pack`), and never over the row of another act: a holder of the power
/// who calls it from outside can neither pre-write a send's key (the send would answer from it and press nothing) nor
/// write a `Pressed` row that a look-up takes.
fn journal_put(body: &LinkedInBody, cx: &ActContext, view: &dyn View, args: JournalPut, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let not_own = |why: &str| Refusal::new(words::NOT_OWN_JOURNAL, format!("a journal row is written only by this pack's own send: {why}"));
    if core.calling_pack().as_ref() != Some(&PACK) {
        return Err(not_own("no body of this pack called"));
    }
    if let Some(stored) = view.get(&send_key(&args.key))
        && stored.read_in_form::<SendRow>().map_or(true, |row| row.act != args.row.act)
    {
        return Err(not_own("the key holds the row of another act"));
    }
    let draft = Draft::in_form(send_key(&args.key), kinds::SEND, cx.place, &args.row).map_err(|_| unreadable("the journal row"))?;
    let batch = core.memory().put_table_row(view, body.kind(&kinds::SEND), &writer(cx, core), draft, std::slice::from_ref(&args.source))?;
    answer(&JournalKept { key: args.key }, batch)
}

/// A row of the pack's own table by its key, cut to the call's place, with its place: a row out of reach is one that
/// is not there.
fn own_row<T: DeserializeOwned + Serialize>(cx: &ActContext, view: &dyn View, key: &RowKey) -> Option<(T, Place)> {
    let row = view.get(key)?;
    if !row.place.is_inside(&cx.place) {
        return None;
    }
    Some((row.read_in_form::<T>().ok()?, row.place))
}

/// The seat the member named for the identity, and its row's key; a row taken back (unbound) is no seat.
fn bound_seat(cx: &ActContext, view: &dyn View, identity: &Id) -> Result<(RowKey, Id), Refusal> {
    let key = seat_key(&cx.for_whom.id, identity);
    let (row, _) = own_row::<SeatRow>(cx, view, &key)
        .filter(|(row, _)| row.unbound_at.is_none())
        .ok_or_else(|| Refusal::new(words::NO_SEAT, format!("no seat of the box is named for this LinkedIn address by the member it speaks for: sign in in a seat and call {}", verbs::SEAT_SET)))?;
    Ok((key, row.seat))
}

/// The profile key of the identity, when the channel-identity pack answers it as a LinkedIn address of the shape
/// `Delegated` (the member's own account), live (`Bound`), that speaks for `for_whom`. Anything else: refused.
fn members_address(core: &dyn CoreCalls, identity: &Id, for_whom: &Id) -> Result<String, Refusal> {
    let read: Option<ReadAnswer> = inner(core, &identity::READ_OWN, &ReadArgs::Address { identity: *identity }, Vec::new())?;
    let own = |seen: &AddressSeen| seen.identity == *identity && seen.platform == PACK && seen.shape == AddressShape::Delegated && seen.speaks_for == *for_whom && seen.state == StateSeen::Bound;
    match read {
        Some(ReadAnswer::Addresses(seen)) if seen.len() == 1 && own(&seen[0]) => Ok(member_key(&seen[0].address).to_owned()),
        _ => Err(Refusal::new(words::NOT_THE_MEMBERS_ADDRESS, "the identity the request names is not a live delegated LinkedIn address that speaks for the person this act is for")),
    }
}

/// A member's profile key without the old prefix `linkedin:member:`.
fn member_key(address: &str) -> &str {
    address.trim().strip_prefix("linkedin:member:").unwrap_or(address.trim())
}

/// The page is a signed-in LinkedIn page, and the account it shows signed in is `member`.
fn signed_in_as(observed: &Observed, member: &str) -> Result<(), Refusal> {
    if !conversation::signed_in(observed) {
        return Err(session_ended());
    }
    match conversation::signed_in_member(observed) {
        Some(shown) if shown.eq_ignore_ascii_case(member) => Ok(()),
        _ => Err(Refusal::new(words::OTHER_ACCOUNT, "the page does not show the member's own LinkedIn account signed in (its own profile link in the navigation): nothing is typed or pressed")),
    }
}

/// The approved recipients of the send match the people the live page shows, exactly (fail closed). The channels
/// pack does not hand its fill the recipients yet (NAMES-GAP[channels] LI-C1): until it does, every send is refused
/// here; the conversation's id in the address alone is no proof of whom it reaches.
fn recipients_match(recipients: &[Recipient], shown: &[String]) -> Result<(), Refusal> {
    let fold = |keys: &mut Vec<String>| {
        keys.sort();
        keys.dedup();
    };
    let mut asked: Vec<String> = recipients.iter().map(|r| member_key(&r.address).to_ascii_lowercase()).collect();
    let mut live: Vec<String> = shown.iter().map(|k| member_key(k).to_ascii_lowercase()).collect();
    fold(&mut asked);
    fold(&mut live);
    if asked.is_empty() || asked != live {
        return Err(Refusal::new(words::RECIPIENTS_NOT_MATCHED, format!("the approved recipients ({}) are not the people the conversation shows ({}): nothing is typed or pressed", asked.len(), live.len())));
    }
    Ok(())
}

/// The words of one send, TRIMMED once (old `crates/oneiron-linkedin-policy/src/lib.rs`, the plan's trim): a
/// message's are not blank and at most [`MAX_TEXT_BYTES`]; a request to connect carries none. What is typed and read
/// back is the trimmed text: the page drops the whitespace at its ends.
fn check_text(word: SendWord, text: &str) -> Result<String, Refusal> {
    let text = text.trim();
    let fits = match word {
        SendWord::Message => !text.is_empty() && text.len() <= MAX_TEXT_BYTES,
        SendWord::Connect => text.is_empty(),
    };
    if fits {
        return Ok(text.to_owned());
    }
    Err(Refusal::new(words::TEXT_NOT_SENDABLE, format!("a message's words are not blank and at most {MAX_TEXT_BYTES} bytes; a request to connect carries no note yet")))
}

/// What the send presses: the message box it typed into, or the target's own control to connect.
enum Destination {
    Message { composer: String },
    Connect { control: String },
}

/// The send at LinkedIn (`channels.platform.encode`).
fn encode(cx: &ActContext, view: &dyn View, request: EncodeRequest, recipients: &[Recipient], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    // REFUSED BEFORE ANYTHING: no look, no Type, no prepare, no press, no clear, no journal row (a run again too).
    if !send_built_to_the_real_box() {
        return Err(send_not_offered(&request.word));
    }
    let word = match request.word.as_str() {
        WORD_MESSAGE => SendWord::Message,
        WORD_CONNECT => SendWord::Connect,
        _ => return Err(unreadable("the word")),
    };
    let text = check_text(word, &request.text)?;
    // A send that names a list of people in one act, while sweeps are off: refused, naming the key.
    let sweeps = cx.settings.get(&keys::SWEEPS).and_then(Value::as_bool).unwrap_or(false);
    if recipients.len() > 1 && !sweeps {
        return Err(Refusal::new(words::NO_SWEEPS, format!("this send names {} people in one act; LinkedIn restricts an account that writes to many people at a machine's pace, and {} is off: the Owner turns it on", recipients.len(), keys::SWEEPS)));
    }
    // ONE SEND UNDER ONE KEY: another act under a journalled key answers from the row and presses nothing.
    // ON A RUN AGAIN WHOSE ROW HOLDS THE PREPARED STEP NO PRESS IS ASKED, EVER: what became of it is read (`settle`).
    if let Some((row, _)) = own_row::<SendRow>(cx, view, &send_key(&request.key)) {
        match (row.act == cx.act, &row.state, row.press) {
            (true, SendState::Asked, Some(prepared)) => {
                let binds = vec![request.source.clone(), seat_key(&cx.for_whom.id, &row.identity)];
                return settle(core, &request, row, prepared, &binds);
            }
            (true, SendState::Asked, None) => {}
            _ => return answer(&repeat_answer(&row), Batch::new()),
        }
    }
    // WHO SENDS, FROM WHICH SEAT: proved before anything reaches the page.
    let (seat_row, seat) = bound_seat(cx, view, &request.identity)?;
    let member = members_address(core, &request.identity, &cx.for_whom.id)?;
    if !member_key(&request.from).eq_ignore_ascii_case(&member) {
        return Err(Refusal::new(words::NOT_THE_MEMBERS_ADDRESS, "the request speaks from an address that is not the identity's own"));
    }
    // Every row whose content goes into a request of this send: the turn's words and the seat's mapping.
    let binds = vec![request.source.clone(), seat_row];
    let observed = look(core, seat)?;
    signed_in_as(&observed, &member)?;
    let page = conversation::read_page(&observed, &member);
    let mut row = SendRow {
        act: cx.act,
        word,
        identity: request.identity,
        seat,
        from: proof::fingerprint(&member),
        thread: proof::fingerprint(&request.thread),
        words: proof::fingerprint(&request.text),
        before: Vec::new(),
        press: None,
        state: SendState::Asked,
    };
    let destination = match word {
        SendWord::Message => {
            if page.thread.as_deref() != Some(request.thread.as_str()) {
                return answer(&Encoded::Failed { reason: "seat_not_at_conversation".into() }, Batch::new());
            }
            recipients_match(recipients, &page.members.iter().map(|(_, member)| member.clone()).collect::<Vec<_>>())?;
            row.before = proof::ids_before(&conversation::page_messages(&request.thread, &page.text), &conversation::attributed_messages(&observed));
            let Some(composer) = conversation::composer(&observed) else {
                return answer(&Encoded::Failed { reason: "no_composer".into() }, Batch::new());
            };
            Destination::Message { composer: composer.target.clone() }
        }
        SendWord::Connect => {
            recipients_match(recipients, std::slice::from_ref(&request.thread))?;
            let on_profile = conversation::profile_member(&observed.address).is_some_and(|member| member.eq_ignore_ascii_case(&request.thread));
            let before = if on_profile { proof::connect_before(conversation::connection(&observed)) } else { ConnectBefore::CannotTell };
            match before {
                ConnectBefore::AlreadyStands(state) => {
                    row.state = SendState::AlreadyStands;
                    if let Some(held) = put_journal(core, &request, &row, &binds)? {
                        return Ok(Answer::waiting_on(held));
                    }
                    return answer(&Encoded::Failed { reason: format!("already_{}", connection_word(state)) }, Batch::new());
                }
                ConnectBefore::CannotTell => {
                    return answer(&Encoded::Failed { reason: "connection_state_not_shown".into() }, Batch::new());
                }
                ConnectBefore::Press(control) => Destination::Connect { control },
            }
        }
    };
    // NO PRESS WITHOUT ITS JOURNAL: the row is committed by itself before anything reaches the page.
    if let Some(held) = put_journal(core, &request, &row, &binds)? {
        return Ok(Answer::waiting_on(held));
    }
    let (target, typed_into) = match destination {
        Destination::Message { composer } => {
            let typed = ActArgs { seat, act: Act::Type { target: composer.clone(), text: text.clone(), clear: true } };
            let typed = match step(core, &browser::ACT, &typed, &binds)? {
                Step::Held(held) => return Ok(Answer::waiting_on(held)),
                Step::Started(typed) => typed,
            };
            // THE TYPE IS PROVED APPLIED: its step settled `browser.acted`. Not known, not made, unreadable or not at
            // hand is not applied.
            if !typed.is_some_and(|typed| step_acted(core, seat, typed)) {
                return not_pressed(core, &request, row, &binds, seat, Some(&composer), "not_typed");
            }
            // A FRESH LOOK: the same conversation, signed in as the member, and exactly the words in the message box.
            // A look refused after the words are typed leaves nothing typed either.
            let fresh = match look(core, seat) {
                Ok(fresh) => fresh,
                Err(refusal) => return not_pressed(core, &request, row, &binds, seat, Some(&composer), refusal.word.as_str()),
            };
            let same = signed_in_as(&fresh, &member).is_ok()
                && conversation::thread_id_from_url(&fresh.address).as_deref() == Some(request.thread.as_str())
                && conversation::composer(&fresh).is_some_and(|row| row.target == composer && row.value.as_deref() == Some(text.as_str()));
            if !same {
                return not_pressed(core, &request, row, &binds, seat, Some(&composer), "composer_differs");
            }
            match send_control(&fresh, "send") {
                Some(target) => (target, Some(composer)),
                None => {
                    return not_pressed(core, &request, row, &binds, seat, Some(&composer), "no_send_control");
                }
            }
        }
        Destination::Connect { control } => {
            // A FRESH LOOK, as for a message: the target's own profile, signed in as the member, and its own control
            // still the one to press (another hand may have pressed it since the first look).
            let fresh = look(core, seat)?;
            let same = signed_in_as(&fresh, &member).is_ok()
                && conversation::profile_member(&fresh.address).is_some_and(|shown| shown.eq_ignore_ascii_case(&request.thread))
                && matches!(proof::connect_before(conversation::connection(&fresh)), ConnectBefore::Press(again) if again == control);
            if !same {
                return not_pressed(core, &request, row, &binds, seat, None, "control_differs");
            }
            (control, None)
        }
    };
    // A PRESS IS TWO CALLS: the step is prepared (frozen), then that step is pressed, named in the frame.
    let prepared = match step(core, &browser::PRESS_PREPARE, &PressArgs { seat, target }, &binds) {
        Err(refusal) => return not_pressed(core, &request, row, &binds, seat, typed_into.as_ref(), refusal.word.as_str()),
        Ok(Step::Held(held)) => return Ok(Answer::waiting_on(held)),
        Ok(Step::Started(Some(prepared))) => prepared,
        Ok(Step::Started(None)) => {
            return not_pressed(core, &request, row, &binds, seat, typed_into.as_ref(), "press_not_prepared");
        }
    };
    // THE JOURNAL SAYS THE PRESS IS ASKED, with its prepared step, before it is asked: a run again of this act
    // reads that first. A press whose row could not say so is never asked.
    row.press = Some(prepared);
    match put_journal(core, &request, &row, &binds) {
        Ok(None) => press(core, &request, row, prepared, &binds),
        Ok(Some(held)) => Ok(Answer::waiting_on(held)),
        Err(_) => {
            row.press = None;
            not_pressed(core, &request, row, &binds, seat, typed_into.as_ref(), "journal_not_written")
        }
    }
}

/// The press of the prepared step, named in the frame with the rows of `binds`; asked ONCE, by the run that prepared
/// it. "Not pressed" is never written here: the press was asked. The outcome is the read-back's (`lookup`), below the
/// ids seen before the first look.
fn press(core: &dyn CoreCalls, request: &EncodeRequest, mut row: SendRow, prepared: Id, binds: &[RowKey]) -> Result<Answer, Refusal> {
    let mut press_binds = binds.to_vec();
    press_binds.push(record_key(RecordId(prepared)));
    match step(core, &browser::PRESS_SEND, &PressStep { seat: row.seat, step: prepared }, &press_binds) {
        // A press refused: what became of the step is read as a run again reads it (a step still prepared clears the
        // box), never a refusal over a row left `Asked` with the words typed.
        Err(_) => return settle(core, request, row, prepared, binds),
        Ok(Step::Held(held)) => return Ok(Answer::waiting_on(held)),
        Ok(Step::Started(pressed)) => row.press = Some(pressed.unwrap_or(prepared)),
    }
    // The row says the press was made. When this write fails the row stays `Asked` with its press: not known (the
    // look-up reads the asked press back), never again.
    row.state = SendState::Pressed;
    answer(&written_or_unknown(core, request, &row, binds, Encoded::Leaving), Batch::new())
}

/// A RUN AGAIN of the act whose journal holds the prepared step (after the Owner's yes or no on the held press). The
/// Gate names an inner call by the outer act, ITS NUMBER IN THE RUN (from 0 at every run) and the verb (core-gate
/// `call/nested.rs`): a press asked here would be a NEW inner act, asked anew, so after a yes a send that went would
/// be asked again, and after a no a yes would send what the Owner refused. No press is asked: what became of the step
/// is read from the box's own record (`browser.step.list`) and nothing else. Prepared still: the ask was refused or ran
/// out, or the box refused the resumed press; nothing went (and no verb of the box gives the step up: NOTES.md). Not
/// made: nothing went. Both clear the message box. Any other state: the press went, `Leaving`. No answer at hand, or a
/// step the box does not know: not known, and the look-up reads it back.
fn settle(core: &dyn CoreCalls, request: &EncodeRequest, mut row: SendRow, prepared: Id, binds: &[RowKey]) -> Result<Answer, Refusal> {
    let seat = row.seat;
    let state = match inner::<_, Steps>(core, &browser::STEP_LIST, &SeatRef { seat }, Vec::new()) {
        Ok(Some(steps)) => steps.steps.into_iter().find(|seen| seen.step == prepared).map(|seen| seen.state),
        _ => None,
    };
    let (state, encoded) = match state.as_ref().map(Name::as_str) {
        // A REFUSED SEND LEAVES NOTHING TYPED: the message box is cleared, as at every first-run refusal. A step still
        // prepared tells no "no" (the Owner may have said yes and the box refused the resumed press): a neutral word.
        Some(step @ (browser::PREPARED | browser::NOT_MADE)) => {
            let reason = if step == browser::PREPARED { "press_not_made_after_ask" } else { "press_not_made" };
            return match typed_box(core, &row) {
                Some(composer) => not_pressed(core, request, row, binds, seat, composer.as_ref(), reason),
                None => not_pressed(core, request, row, binds, seat, None, &format!("{reason}+{WORDS_MAY_STAND}")),
            };
        }
        Some(_) => (SendState::Pressed, Encoded::Leaving),
        None => (SendState::NotKnown { reason: "step_not_told".into() }, Encoded::Unknown),
    };
    row.state = state;
    answer(&written_or_unknown(core, request, &row, binds, encoded), Batch::new())
}

/// The journal's last word on a press that was asked, and the send's answer: the answer when the row is written, else
/// `Unknown` (the row stays `Asked` with its press, which the look-up reads back; `Encoded::Unknown` has no place for
/// the refusal's reason: NAMES-GAP[channels]).
fn written_or_unknown(core: &dyn CoreCalls, request: &EncodeRequest, row: &SendRow, binds: &[RowKey], encoded: Encoded) -> Encoded {
    match put_journal(core, request, row, binds) {
        Ok(None) => encoded,
        Ok(Some(_)) | Err(_) => Encoded::Unknown,
    }
}

/// The message box a run again clears after a send that went nowhere: found again by its exact name on a fresh look
/// of the same conversation. `Some(None)`: the box holds none of the send's words (a connect types none). `None`: the
/// box is not found again (another page, a person holds the seat, two boxes): the words may still stand.
fn typed_box(core: &dyn CoreCalls, row: &SendRow) -> Option<Option<String>> {
    if row.word == SendWord::Connect {
        return Some(None);
    }
    let fresh = look(core, row.seat).ok()?;
    let at_thread = conversation::thread_id_from_url(&fresh.address).is_some_and(|thread| proof::fingerprint(&thread) == row.thread);
    let composer = conversation::composer(&fresh).filter(|_| at_thread)?;
    Some(composer.value.as_deref().is_some_and(|value| proof::fingerprint(value) == row.words).then(|| composer.target.clone()))
}

/// The word a refusal carries after its reason when the box would not clear the message box: the words may still
/// stand there, and one Enter by a person at the seat would send them.
pub const WORDS_MAY_STAND: &str = "words_may_stand_in_the_box";

/// Nothing is pressed: the journal says why (an end it knows), the words are cleared from the message box where the
/// page allows, and the send fails with the reason.
fn not_pressed(core: &dyn CoreCalls, request: &EncodeRequest, mut row: SendRow, binds: &[RowKey], seat: Id, composer: Option<&String>, reason: &str) -> Result<Answer, Refusal> {
    // A clearing act the box refused or holds leaves the words standing: the refusal says so, never "nothing typed".
    let clear = |composer: &String| step(core, &browser::ACT, &ActArgs { seat, act: Act::Type { target: composer.clone(), text: String::new(), clear: true } }, binds);
    let reason = if composer.is_none_or(|composer| matches!(clear(composer), Ok(Step::Started(_)))) { reason.to_owned() } else { format!("{reason}+{WORDS_MAY_STAND}") };
    row.state = SendState::NotPressed { reason: reason.clone() };
    let _ = put_journal(core, request, &row, binds);
    answer(&Encoded::Failed { reason }, Batch::new())
}

/// The journal row, written by the pack's own inner act: committed when this answers `None`; held, the act waits.
fn put_journal(core: &dyn CoreCalls, request: &EncodeRequest, row: &SendRow, binds: &[RowKey]) -> Result<Option<HeldAct>, Refusal> {
    let put = JournalPut { key: request.key, source: request.source.clone(), row: row.clone() };
    match core.call_verb(&verbs::JOURNAL_PUT, &ActInput { args: encode_form(&put), binds: binds.to_vec(), ..ActInput::default() }.encode()) {
        InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(None),
        InnerCall::Held(held) => Ok(Some(held)),
        InnerCall::Refused(refusal) => Err(refusal),
    }
}

/// Whether the box's step list shows the step settled `browser.acted`.
fn step_acted(core: &dyn CoreCalls, seat: Id, step: Id) -> bool {
    match inner::<_, Steps>(core, &browser::STEP_LIST, &SeatRef { seat }, Vec::new()) {
        Ok(Some(steps)) => steps.steps.iter().any(|seen| seen.step == step && seen.state.as_str() == browser::ACTED && seen.flagged.is_none()),
        _ => false,
    }
}

/// What a repeat of a journalled send answers: it presses nothing.
fn repeat_answer(row: &SendRow) -> Encoded {
    match &row.state {
        SendState::Asked | SendState::NotKnown { .. } => Encoded::Unknown,
        SendState::NotPressed { reason } => Encoded::Failed { reason: reason.clone() },
        SendState::Pressed => Encoded::Leaving,
        SendState::AlreadyStands => Encoded::Failed { reason: "already_stands".into() },
    }
}

fn connection_word(state: conversation::Connection) -> &'static str {
    match state {
        conversation::Connection::Pending => "pending",
        conversation::Connection::Connectable(_) => "connectable",
    }
}

/// The control of the send class whose name is `name`: the box says which verb a click of a row goes under.
fn send_control(observed: &Observed, name: &str) -> Option<String> {
    observed.rows.iter().find(|r| r.press.as_ref() == Some(&browser::PRESS_SEND) && crate::page_text::normalize_whitespace(&r.name).eq_ignore_ascii_case(name)).map(|r| r.target.clone())
}

fn writer(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    let writer = core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Outside });
    WriteContext { writer, at: cx.at }
}

/// The read-back (`channels.platform.lookup`): the seat's page read fresh against the journal of the SAME identity
/// and the same word.
fn lookup(cx: &ActContext, view: &dyn View, request: LookupRequest, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    // No journal row: no press was asked under this key in a commit this reader is shown, or the turn was erased
    // (its erase takes the row). Neither proves that nothing went.
    let Some((row, _)) = own_row::<SendRow>(cx, view, &send_key(&request.key)).filter(|(row, _)| row.identity == request.identity) else {
        return answer(&LookedUp::CannotTell, Batch::new());
    };
    match &row.state {
        SendState::AlreadyStands => {
            return answer(&LookedUp::Refused { reason: "already_stands".into() }, Batch::new());
        }
        SendState::NotPressed { reason } => {
            return answer(&LookedUp::Refused { reason: reason.clone() }, Batch::new());
        }
        SendState::Asked if row.press.is_none() => return answer(&LookedUp::CannotTell, Batch::new()),
        // This build presses nothing, and the box names no id of a press's own message: a row that says a press was
        // asked (written by a bench or an earlier build) is never taken on a message that merely stands at the right
        // place. The press's own id is not known, so neither is the answer; the page is not looked at.
        SendState::Asked | SendState::Pressed | SendState::NotKnown { .. } if !send_built_to_the_real_box() => return answer(&LookedUp::CannotTell, Batch::new()),
        // Not known (the box would not tell the step's end, e.g. while a person was awaited), or a press asked whose
        // end was never written, is read back as a press: taken only on proof.
        SendState::Asked | SendState::Pressed | SendState::NotKnown { .. } => {}
    }
    // The whole look, every page; a person who holds the seat: wait for them; anything else: cannot tell.
    let observed = match look(core, row.seat) {
        Ok(observed) => observed,
        Err(refusal) if refusal.word.as_str() == browser::HELD_BY_PERSON => return answer(&LookedUp::WaitsForAPerson, Batch::new()),
        Err(_) => return answer(&LookedUp::CannotTell, Batch::new()),
    };
    if !conversation::signed_in(&observed) {
        return answer(&LookedUp::CannotTell, Batch::new());
    }
    let looked_up = match row.word {
        // A request to connect: the target's own profile, read fresh, shows its own control pending.
        SendWord::Connect => match conversation::profile_member(&observed.address) {
            Some(member) if proof::fingerprint(&member) == row.thread && proof::connect_proved(conversation::connection(&observed)) => LookedUp::Taken { service_id: format!("connect:{member}") },
            _ => LookedUp::CannotTell,
        },
        // A message: the conversation's messages as the box attributes them (an id and a sender per row, BA-1).
        SendWord::Message => {
            let at_thread = conversation::thread_id_from_url(&observed.address).is_some_and(|thread| proof::fingerprint(&thread) == row.thread);
            let attributed: Vec<_> = conversation::attributed_messages(&observed).into_iter().map(|(message, from)| (message, proof::fingerprint(&from) == row.from)).collect();
            match at_thread.then(|| proof::judge_send(&attributed, &row.before, &row.words)) {
                Some(SendSeen::Proved { id }) => LookedUp::Taken { service_id: id },
                _ => LookedUp::CannotTell,
            }
        }
    };
    answer(&looked_up, Batch::new())
}

/// The pull (`channels.platform.pull_plan`): of the page the member's own seat shows, ONLY the messages of other
/// members (id, profile key, words), bounded. A session that ended, or another account, stops the pull.
fn pull_plan(request: PullRequest, view: &dyn View, cx: &ActContext, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let (_, seat) = bound_seat(cx, view, &request.identity)?;
    let member = members_address(core, &request.identity, &cx.for_whom.id)?;
    if !member_key(&request.from).eq_ignore_ascii_case(&member) {
        return Err(Refusal::new(words::NOT_THE_MEMBERS_ADDRESS, "the pull reads for an address that is not the identity's own"));
    }
    let observed = look(core, seat)?;
    signed_in_as(&observed, &member)?;
    let page = conversation::read_page(&observed, &member);
    let Some(thread) = page.thread.clone() else {
        return answer(&Pulled { bytes: encode_form(&PulledPage { thread: String::new(), messages: Vec::new() }), cursor: request.cursor, more: false }, Batch::new());
    };
    // LinkedIn's own ids and senders where the box attributes the rows (BA-1); the page's text and its fallback ids
    // only where it attributes none.
    let attributed = conversation::attributed_messages(&observed);
    let seen: Vec<PulledMessage> = if attributed.is_empty() {
        let senders = member_index(&page.members);
        conversation::page_messages(&thread, &page.text)
            .into_iter()
            .filter_map(|message| {
                let from = senders.get(&message.sender?.to_ascii_lowercase())?.clone()?;
                Some(PulledMessage { id: conversation::normalize_message_id(&message.id)?, from, text: message.text })
            })
            .collect()
    } else {
        // Only a sender that is the profile key of another member the conversation shows: the seat's own turns, and
        // a sender the box read as a display name, are no one's message to hand on.
        let other_member = |from: &str| page.members.iter().any(|(_, other)| other.eq_ignore_ascii_case(from));
        attributed.into_iter().filter(|(_, from)| other_member(from)).map(|(message, from)| PulledMessage { id: message.id, from, text: message.text }).collect()
    };
    // THE CURSOR is the last message handed on (old LC/inbox_sync.rs: a message is handed on once BY ITS ID, not by
    // its place on the page): what stands up to it is skipped. A pull never stalls in silence: a cursor the page
    // does not show (its message deleted, more new messages than one look shows) hands on the page as it stands and
    // moves the cursor to its last id; `channels.land` drops by its id what was handed on before (until it stands, a
    // lost cursor hands a page again: NOTES.md). `Pulled` has no word for a lost cursor (NAMES-GAP[channels]). The
    // cursor moves only over what is handed on; a page cut at the ceiling says so (`more`).
    let start = request.cursor.as_ref().and_then(|cursor| seen.iter().rposition(|message| &message.id == cursor)).map_or(0, |at| at + 1);
    let more = seen.len().saturating_sub(start) > MAX_PULLED_MESSAGES;
    let messages: Vec<PulledMessage> = seen.into_iter().skip(start).take(MAX_PULLED_MESSAGES).collect();
    let cursor = messages.last().map(|message| message.id.clone()).or(request.cursor);
    answer(&Pulled { bytes: encode_form(&PulledPage { thread, messages }), cursor, more }, Batch::new())
}

/// Each other member's link name (folded) with their profile key, read once; a name that two members share names
/// nobody (its message is not handed on: it cannot be bound to its author).
pub fn member_index(members: &[(String, String)]) -> std::collections::BTreeMap<String, Option<String>> {
    let mut index = std::collections::BTreeMap::new();
    for (name, member) in members {
        index
            .entry(name.to_ascii_lowercase())
            .and_modify(|seen: &mut Option<String>| {
                if seen.as_deref().is_some_and(|seen| !seen.eq_ignore_ascii_case(member)) {
                    *seen = None
                }
            })
            .or_insert_with(|| Some(member.clone()));
    }
    index
}

/// The events of a pulled conversation (`channels.platform.decode`), keyed by LinkedIn's own ids: each message of
/// another member, from that member's profile key. The seat's own turns were not handed on: what the vault sent is a
/// delivery.
fn decode_page(cx: &ActContext, request: DecodeRequest) -> Result<Answer, Refusal> {
    let pulled: PulledPage = postcard::from_bytes(&request.bytes).map_err(|_| unreadable("the page"))?;
    let events = pulled
        .messages
        .into_iter()
        .take(MAX_PULLED_MESSAGES)
        .map(|message| EventIn { id: message.id, thread: pulled.thread.clone(), from: message.from, sort: EventSort::Message, text: message.text, about: None, mark: None, taken_back: false, at: cx.at, reaction_id: None })
        .collect();
    answer(&Decoded { events }, Batch::new())
}

/// The seat's look. A seat that ended is the member's session that ended; bytes that do not read: refused.
/// Every page of it is walked (`Observed.next`), up to [`MAX_LOOK_PAGES`] and [`conversation::MAX_ROWS_READ`] rows; a
/// page of another address than the first (the page changed while it was read) does not read.
fn look(core: &dyn CoreCalls, seat: Id) -> Result<Observed, Refusal> {
    let page = |cursor: Option<String>| match inner(core, &browser::OBSERVE, &ObserveArgs { seat, full: true, cursor }, Vec::new()) {
        Err(refusal) if refusal.word.as_str() == browser::SEAT_ENDED || refusal.word.as_str() == browser::ENDED => Err(session_ended()),
        other => other?.ok_or_else(|| unreadable("the box's look")),
    };
    let mut whole: Observed = page(None)?;
    let mut pages = 1;
    while let Some(cursor) = whole.next.take() {
        if pages >= MAX_LOOK_PAGES || whole.rows.len() >= conversation::MAX_ROWS_READ {
            return Err(Refusal::new(words::UNREADABLE, format!("the box's look runs past its ceiling of {MAX_LOOK_PAGES} pages or {} rows", conversation::MAX_ROWS_READ)));
        }
        let more = page(Some(cursor))?;
        if more.address != whole.address {
            return Err(unreadable("a later page of the box's look (the page changed while it was read)"));
        }
        whole.rows.extend(more.rows);
        whole.masked_here = whole.masked_here.saturating_add(more.masked_here);
        whole.next = more.next;
        pages += 1;
    }
    Ok(whole)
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
    Held(HeldAct),
}

/// An act of the box that carries the send's words or presses its control. It names every row whose content goes
/// into its request (`binds`): the turn and the seat's mapping (and, for the press, the prepared step); a row put or
/// deleted before the yes ends the press with nothing sent.
fn step<A: Serialize>(core: &dyn CoreCalls, verb: &Name, args: &A, binds: &[RowKey]) -> Result<Step, Refusal> {
    match core.call_verb(verb, &ActInput { args: encode_form(args), binds: binds.to_vec(), ..ActInput::default() }.encode()) {
        InnerCall::Done(bytes) => Ok(Step::Started(postcard::from_bytes::<StepStarted>(&bytes).ok().map(|started| started.step))),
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

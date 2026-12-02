//! What an agent is shown of the page and what it does there, each call through the port the driver answers.
//!
//! PORT of the old `crates/oneiron-browser/src/session.rs` and `session/press.rs` (a click is classed before it
//! is made), `session/trail.rs` (each effect is one step on the seat's one sequence; a typed secret is never in
//! the trail) and the unknown outcome of `verbs.rs` (an input that was sent is never sent again). Not carried:
//! the press read from the vault's grants (the Gate applies the mode of the verb's class), the session's own
//! history (rows of `browser.step`), the host's sink for pictures (staged bytes).

use super::seat::{control_words, listed_at, origin_mark};
use super::{BrowserBody, agent_has, done, seat_key, seat_row, step_state_key, step_state_prefix, write_context};
use crate::effect_class::ControlTextTooLong;
use crate::forms::driver::{DriverAct, DriverFailure, EffectReceipt, HOST, Observation, PATH_ACT, PATH_IMAGE, PATH_OBSERVE, PATH_PRESS, PATH_RECEIPT, PATH_RECORDED, PATH_RENDER, PATH_SCREENSHOT, RenderedPage, Screenshot};
use crate::forms::web::{RenderAnswer, RenderFailure, RenderRequest, Rendered};
use crate::forms::{Act, ActArgs, FillArgs, ObserveArgs, Observed, ObservedRow, Picture, PictureArgs, Pictured, PressArgs, Recorded, ScrollDirection, SeatHolder, SeatRef, SeatRow, StepStarted, StepStateRow};
use crate::outline::is_control;
use crate::page_origin::{origin_of, parse_address};
use crate::press::{Control, class_of_click, class_of_press_verb, press_verb_of};
use crate::row::Row;
use crate::secret_fields::{RowSecret, SECRET_MARK, SecretKind, masked};
use crate::typed_secret::typed_secret_kind;
use crate::{keys, kinds, ports, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{NewRecord, RecordId, Source, record_key};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Draft, Expected, View};
use core_pack_api::{ActContext, Answer, BoundEnvelope, CoreCalls, FarAnswer, LookUpFrame, OutcomeTold, OutsideOutcome, PortCall, RequestFrame};
use serde::de::DeserializeOwned;
use serde_json::json;
use std::collections::BTreeMap;

/// The most pages of rows one read of a target follows.
pub const PAGES_AT_MOST: usize = 64;
/// The old driver's failures after which its input may have been sent (FIX 10426): the outcome stays unknown.
const MAY_HAVE_BEEN_SENT: [&str; 3] = ["browser_timeout", "browser_guest_lost", "browser_protocol"];

fn too_large(what: &str) -> Refusal {
    Refusal::new(words::TOO_LARGE, format!("{what} is past its ceiling"))
}

fn text(pairs: Vec<(&str, String)>) -> Vec<(String, String)> {
    pairs.into_iter().map(|(name, value)| (name.to_string(), value)).collect()
}

/// One read of the driver, sent inside the act.
fn read_driver(core: &dyn CoreCalls, operation: Name, path: &str, query: Vec<(&str, String)>) -> Result<FarAnswer, Refusal> {
    let frame = RequestFrame { host: HOST.into(), method: "GET".into(), path: path.into(), query: text(query), ..RequestFrame::default() };
    let answer = core.call_port(&PortCall::new(ports::DRIVER, operation), &frame.encode(), None).answered()?;
    FarAnswer::read(&answer).ok_or_else(|| Refusal::new(words::DRIVER_FAILED, "the port's answer is not the contract's form of a far side's answer"))
}

/// The driver's failure, by its stable code; an answer that names none reads as a protocol failure.
fn failure_code(answer: &FarAnswer) -> String {
    serde_json::from_slice::<DriverFailure>(&answer.body).map_or_else(|_| "browser_protocol".to_string(), |failure| failure.code)
}

fn read_json<T: DeserializeOwned>(answer: &FarAnswer) -> Result<T, Refusal> {
    if !(200..300).contains(&answer.status) {
        return Err(Refusal::new(words::DRIVER_FAILED, format!("the driver answered {}", failure_code(answer))));
    }
    serde_json::from_slice(&answer.body).map_err(|_| Refusal::new(words::DRIVER_FAILED, "the driver's answer does not read as its contract's form"))
}

/// The receipt an answer of the driver carries: an observation's own, or a receipt alone (the look-up's answer).
pub(super) fn receipt_of(answer: &FarAnswer) -> Option<EffectReceipt> {
    if !(200..300).contains(&answer.status) {
        return None;
    }
    serde_json::from_slice::<Observation>(&answer.body).ok().and_then(|observation| observation.receipt).or_else(|| serde_json::from_slice::<EffectReceipt>(&answer.body).ok())
}

fn observe_once(core: &dyn CoreCalls, seat: Id, full: bool, cursor: Option<String>) -> Result<Observation, Refusal> {
    let mut query = vec![("seat", seat.to_hex()), ("full", full.to_string())];
    query.extend(cursor.map(|cursor| ("cursor", cursor)));
    read_json(&read_driver(core, ports::DRIVER_OBSERVE, PATH_OBSERVE, query)?)
}

/// The whole page as it is now: every page of rows.
fn look(core: &dyn CoreCalls, seat: Id) -> Result<Observation, Refusal> {
    let mut whole = observe_once(core, seat, true, None)?;
    let mut pages = 1;
    while let Some(cursor) = whole.next.take() {
        pages += 1;
        if pages > PAGES_AT_MOST {
            return Err(too_large("the page's rows"));
        }
        let mut more = observe_once(core, seat, true, Some(cursor))?;
        whole.rows.append(&mut more.rows);
        whole.next = more.next;
    }
    Ok(whole)
}

/// What the vault knows of the page a seat shows: its origin, whether the box is signed in to it, the site actions
/// listed for it, and the Owner's rule for an unlisted effect there.
struct PageKnown<'a> {
    address: &'a str,
    origin: Option<String>,
    signed_in: bool,
    unlisted_asks: bool,
    listed: BTreeMap<String, Option<String>>,
}

impl<'a> PageKnown<'a> {
    fn of(body: &BrowserBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, seat: &SeatRow, address: &'a str) -> Result<PageKnown<'a>, Refusal> {
        let origin = origin_of(address).map_err(|_| too_large("the page's address"))?;
        let signed_in = origin.as_deref().is_some_and(|origin| seat.signed_in.contains(&origin_mark(origin)));
        // A value this body does not know is read as `ask`: the stricter one.
        let unlisted_asks = body.setting(cx, &keys::SIGNED_IN_UNLISTED_EFFECT).as_name().is_none_or(|word| word.as_str() != crate::declaration::defaults::ACT);
        let listed = origin.as_deref().map(|origin| listed_at(cx, view, core, origin)).unwrap_or_default();
        Ok(PageKnown { address, origin, signed_in, unlisted_asks, listed })
    }

    /// The class of a click of `row`: none, one of the five, or `browser.unknown`.
    fn class_of(&self, row: &Row) -> Result<Option<&'static str>, Refusal> {
        let listed = self.listed.get(&control_words(&row.name)).map(|class| class.as_deref());
        let control = Control { name: &row.name, address: Some(self.address), listed, signed_in: self.signed_in, unlisted_asks: self.unlisted_asks };
        class_of_click(&control).map_err(|too_long| match too_long {
            ControlTextTooLong::Name { .. } => too_large("the control's name"),
            ControlTextTooLong::Address(_) => too_large("the page's address"),
        })
    }
}

fn kind_word(kind: SecretKind) -> Name {
    match kind {
        SecretKind::Card => Name::new("card"),
        SecretKind::Cvv => Name::new("cvv"),
        SecretKind::Otp => Name::new("otp"),
        SecretKind::Password => Name::new("password"),
    }
}

/// Whether a marked field's value is one of the forms the old display rule gives (`secret_display_policy`) and
/// nothing more: mask glyphs alone, the mark, its handle, or a card's last four digits and its handle.
fn shows_only_its_mark(text: &str, secret: &RowSecret) -> bool {
    if masked(text) || text == SECRET_MARK {
        return true;
    }
    let Some(handle) = secret.handle.as_deref() else { return false };
    let with_handle = format!("[secret {handle}]");
    let last_four = |head: &str| head.strip_suffix(' ').and_then(|head| head.strip_prefix('…')).is_some_and(|digits| digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit()));
    text == with_handle || (secret.kind == SecretKind::Card && text.strip_suffix(with_handle.as_str()).is_some_and(last_four))
}

/// One row as an agent is shown it. With the mask on, a field the driver marked as a secret shows one of the
/// mark's own forms or the bare mark, and a field whose label or value reads as a secret by the one classifier
/// shows the mark: never a readable value.
fn shown(row: Row, page: &PageKnown<'_>, mask: bool, masked_here: &mut u32) -> Result<ObservedRow, Refusal> {
    let press = if is_control(&row.role) { page.class_of(&row)?.map(press_verb_of) } else { None };
    let mut secret = row.secret.as_ref().map(|secret| secret.kind);
    let mut value = row.value.clone();
    if let Some(text) = row.value.as_deref().filter(|text| mask && !text.is_empty()) {
        let readable = match &row.secret {
            Some(marked) => !shows_only_its_mark(text, marked),
            None => {
                secret = typed_secret_kind(&row, text).map_err(|_| too_large("a field's value"))?;
                secret.is_some() && !masked(text)
            }
        };
        if readable {
            value = Some(SECRET_MARK.to_string());
            *masked_here += 1;
        }
    }
    Ok(ObservedRow { target: row.target, locator: row.locator, role: row.role, name: row.name, value, states: row.states, depth: row.depth, href: row.href, secret: secret.map(kind_word), press })
}

/// `browser.observe`: the page as rows. Nothing is written.
pub(super) fn observe(body: &BrowserBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ObserveArgs) -> Result<Answer, Refusal> {
    let (_, seat) = seat_row(cx, view, core, args.seat)?;
    agent_has(cx, &seat)?;
    let observation = observe_once(core, args.seat, args.full, args.cursor)?;
    let page = PageKnown::of(body, cx, view, core, &seat, &observation.url)?;
    let mask = body.switch(cx, &keys::MASK_SECRET_FIELDS);
    let mut masked_here = 0;
    let rows = observation.rows.into_iter().map(|row| shown(row, &page, mask, &mut masked_here)).collect::<Result<Vec<_>, _>>()?;
    done(&Observed { address: observation.url.clone(), title: observation.title, origin: page.origin.clone(), rows, next: observation.next, masked_here }, Batch::new())
}

/// `browser.picture.read`: a picture of the page for one of the named reasons, taken, masked and held by the
/// driver and read by its id. Nothing is written: the vault keeps a picture only with the step of an effect.
pub(super) fn picture(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: PictureArgs) -> Result<Answer, Refusal> {
    let (_, seat) = seat_row(cx, view, core, args.seat)?;
    agent_has(cx, &seat)?;
    let taken: Screenshot = read_json(&read_driver(core, ports::DRIVER_SCREENSHOT, PATH_SCREENSHOT, vec![("seat", args.seat.to_hex()), ("trigger", args.trigger.as_str().to_string())])?)?;
    if taken.bytes > crate::outline::OUTLINE_TEXT_BYTES_CEILING as u64 {
        return Err(too_large("the picture"));
    }
    let bytes = read_driver(core, ports::DRIVER_IMAGE, PATH_IMAGE, vec![("seat", args.seat.to_hex()), ("image", taken.image)])?;
    if !(200..300).contains(&bytes.status) || bytes.body.len() as u64 != taken.bytes {
        return Err(Refusal::new(words::DRIVER_FAILED, "the driver holds no picture of the length it named"));
    }
    done(&Pictured { media_type: taken.media_type, width: taken.width, height: taken.height, bytes: bytes.body }, Batch::new())
}

/// The row a target names on the page as it is now: a live handle, or a locator, which names the first row
/// carrying it.
fn target_row<'p>(page: &'p Observation, target: &str) -> Result<&'p Row, Refusal> {
    page.rows.iter().find(|row| row.target == target).or_else(|| page.rows.iter().find(|row| row.locator == target)).ok_or_else(|| Refusal::new(words::NO_SUCH_TARGET, "no row has that handle or locator now; observe again"))
}

fn use_press_verb(class: &str) -> Refusal {
    Refusal::new(words::USE_PRESS_VERB, format!("the control is of the class {class}: a click of it goes under {}", press_verb_of(class)))
}

/// What one step is, before it leaves.
struct StepStart {
    verb: Name,
    operation: Name,
    path: &'static str,
    driver_verb: &'static str,
    input: serde_json::Value,
    class: Option<&'static str>,
    origin: Option<String>,
    control: Option<String>,
}

/// Journals the act for the driver and writes the step: its record (what was pressed, where, its class and the
/// verb it ran under, which is what set its press) and its state, `browser.unknown` until the outcome is told.
/// The request leaves after this act's commit, once. It is bound to the seat's row as this act read it: an act
/// that was held, or has not left yet, does not leave once the seat changed (a person took the guest, the seat
/// ended): the old rule that a held act is the exact act an owner's press may run.
fn start_step(body: &BrowserBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, seat: Id, step: StepStart) -> Result<Answer, Refusal> {
    let stored = view.get(&seat_key(seat)).ok_or_else(|| Refusal::new(words::NO_SUCH_SEAT, "no browser seat with that id is shown here"))?;
    let sequence = view.scan(&kinds::TABLE_STEP_STATE, &step_state_prefix(seat)).len() as u64 + 1;
    let press = step.operation == ports::DRIVER_PRESS;
    let asked = DriverAct { seat: seat.to_hex(), act: cx.act.to_hex(), verb: step.driver_verb.into(), input: step.input, effect_class: step.class.map(str::to_string), screenshot: body.switch(cx, &keys::STEP_PICTURE) };
    let look_up = LookUpFrame { method: "GET".into(), path: PATH_RECEIPT.into(), query: text(vec![("seat", seat.to_hex()), ("act", cx.act.to_hex())]), headers: Vec::new() };
    let frame = RequestFrame { host: HOST.into(), method: "POST".into(), path: step.path.into(), headers: text(vec![("content-type", "application/json".to_string())]), body: serde_json::to_vec(&asked).expect("plain data"), look_up: Some(look_up), ..RequestFrame::default() };
    let bound = BoundEnvelope::of_row(seat_key(seat), stored.version(), cx.actor.id);
    let journalled = core.call_port(&PortCall::new(ports::DRIVER, step.operation), &frame.encode(), Some(&bound)).journalled()?;
    let mut fields = BTreeMap::from([("sequence".to_string(), sequence.to_string()), ("verb".to_string(), step.verb.as_str().to_string())]);
    fields.extend(step.class.map(|class| ("class".to_string(), class.to_string())));
    fields.extend(step.origin.map(|origin| ("origin".to_string(), origin)));
    fields.extend(step.control.map(|control| ("control".to_string(), control)));
    let record = NewRecord { place: stored.place, text: format!("{} on a browser page", step.driver_verb), fields, source: Source::Observed, level: level::PRIVATE, written_from: vec![record_key(RecordId(seat))], origin: cx.act.to_stored().to_vec() };
    let (RecordId(id), batch) = core.memory().put_record(view, body.kind(&kinds::STEP), &write_context(cx, core), record)?;
    let state = StepStateRow { step: id, press, state: words::UNKNOWN, sent_under: Some((journalled.act, journalled.number)), picture: None, at: cx.at, settled_at: None };
    let key = step_state_key(seat, sequence);
    let draft = Draft::in_form(key.clone(), kinds::STEP_STATE, stored.place, &state).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the step's state does not encode"))?;
    // The state is written from its step's record: its readers are the step's readers, the run's.
    let state_put = core.memory().put_table_row_in_batch(view, body.kind(&kinds::STEP_STATE), &write_context(cx, core), draft, &[record_key(RecordId(id))], &batch)?;
    done(&StepStarted { step: id, seat, sequence, state: words::UNKNOWN }, batch.and(state_put.expect(key, Expected::Absent)))
}

/// `browser.act`: an act of no class. A click of a classed row is refused with the class and its verb; text that
/// reads as a secret is refused (it is typed by its handle).
pub(super) fn act(body: &BrowserBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ActArgs) -> Result<Answer, Refusal> {
    let (_, seat) = seat_row(cx, view, core, args.seat)?;
    agent_has(cx, &seat)?;
    let (driver_verb, input, origin, control) = match args.act {
        Act::Open { address } => {
            // Only http and https pages open (the old `BrowserError::Url`).
            let url = parse_address(&address).map_err(|_| too_large("the address"))?.filter(|url| ["http", "https"].contains(&url.scheme()));
            let url = url.ok_or_else(|| Refusal::new(words::INPUT_UNREADABLE, "only http and https pages open"))?;
            ("open", json!({ "url": url.as_str() }), origin_of(&address).ok().flatten(), None)
        }
        Act::Click { target } => {
            let now = look(core, args.seat)?;
            let page = PageKnown::of(body, cx, view, core, &seat, &now.url)?;
            let row = target_row(&now, &target)?;
            if let Some(class) = page.class_of(row)? {
                return Err(use_press_verb(class));
            }
            ("click", json!({ "ref": target }), page.origin.clone(), Some(row.name.clone()))
        }
        Act::Type { target, text, clear } => {
            let now = look(core, args.seat)?;
            let row = target_row(&now, &target)?;
            if typed_secret_kind(row, &text).map_err(|_| too_large("the typed text"))?.is_some() {
                return Err(Refusal::new(words::USE_FILL_SECRET, format!("the text typed into this field reads as a secret: name it by its handle with {}", verbs::FILL_SECRET)));
            }
            ("type", json!({ "ref": target, "text": text, "clear": clear }), origin_of(&now.url).ok().flatten(), Some(row.name.clone()))
        }
        Act::Select { target, option } => ("select", json!({ "ref": target, "option": option }), None, None),
        Act::Scroll { direction, amount, target } => {
            let direction = match direction {
                ScrollDirection::Up => "up",
                ScrollDirection::Down => "down",
                ScrollDirection::Left => "left",
                ScrollDirection::Right => "right",
            };
            ("scroll", json!({ "direction": direction, "amount": amount, "ref": target }), None, None)
        }
    };
    start_step(body, cx, view, core, args.seat, StepStart { verb: verbs::ACT, operation: ports::DRIVER_ACT, path: PATH_ACT, driver_verb, input, class: None, origin, control })
}

/// A press verb: a click of a classed row, under the verb of THAT class and no other.
pub(super) fn press(body: &BrowserBody, verb: &Name, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: PressArgs, names_money: bool) -> Result<Answer, Refusal> {
    let (_, seat) = seat_row(cx, view, core, args.seat)?;
    agent_has(cx, &seat)?;
    if verb == &verbs::PRESS_PAY && !names_money {
        return Err(Refusal::new(words::AMOUNT_NOT_NAMED, "a pay press names its amount and its payer in the frame of the call"));
    }
    let now = look(core, args.seat)?;
    let page = PageKnown::of(body, cx, view, core, &seat, &now.url)?;
    let row = target_row(&now, &args.target)?;
    let class = page.class_of(row)?.ok_or_else(|| Refusal::new(words::USE_PRESS_VERB, format!("the control is of no class: a click of it goes under {}", verbs::ACT)))?;
    if &press_verb_of(class) != verb {
        return Err(use_press_verb(class));
    }
    // The class on the step is the verb's own: an unclassable control is kept as `browser.unknown`.
    let class = class_of_press_verb(verb).filter(|of_verb| *of_verb == class).unwrap_or(class);
    start_step(body, cx, view, core, args.seat, StepStart { verb: verb.clone(), operation: ports::DRIVER_PRESS, path: PATH_PRESS, driver_verb: "click", input: json!({ "ref": args.target }), class: Some(class), origin: page.origin.clone(), control: Some(row.name.clone()) })
}

/// `browser.fill_secret`: the origin's check, then nothing is typed: the core's use `fill` is not built (G5).
pub(super) fn fill_secret(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: FillArgs) -> Result<Answer, Refusal> {
    let (_, seat) = seat_row(cx, view, core, args.seat)?;
    agent_has(cx, &seat)?;
    let now = look(core, args.seat)?;
    let bound = origin_of(&args.origin).ok().flatten();
    if bound.is_none() || bound != origin_of(&now.url).ok().flatten() {
        return Err(Refusal::new(words::ORIGIN_DIFFERS, "the page's origin is not the one the secret is bound to"));
    }
    target_row(&now, &args.target)?;
    Err(Refusal::new(words::FILL_NOT_BUILT, "a secret is typed by the core's use `fill`, with an origin and a kind of field, which the core does not have yet"))
}

/// `browser.step.settle`: the core tells how an act or a press ended. "Acted" and "pressed" are written only when
/// the driver's receipt proves it; a failure before any input is "not made"; everything else stays unknown and is
/// never sent again. The picture is kept with the step, unless a person holds the guest.
pub(super) fn settle(body: &BrowserBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, told: OutcomeTold) -> Result<Answer, Refusal> {
    let waiting = view.scan(&kinds::TABLE_STEP_STATE, b"").into_iter().find_map(|(key, stored)| {
        let state = stored.read_in_form::<StepStateRow>().ok().filter(|state| state.sent_under == Some((told.act, told.request)))?;
        Some((key, stored, state))
    });
    let Some((key, stored, mut state)) = waiting else { return Ok(Answer::default()) };
    let seat = key.get(..33).and_then(Id::from_stored);
    let mut batch = Batch::new();
    let key = core_pack_api::rows::store::RowKey::new(kinds::TABLE_STEP_STATE, key);
    match told.outcome {
        OutsideOutcome::Sent { answer } => {
            let answer = FarAnswer::read(&answer).unwrap_or_default();
            match receipt_of(&answer) {
                // A receipt settles the step only when it is the receipt of THIS act and its input was sent whole.
                Some(receipt) if receipt.outcome.is_none() && receipt.act.as_deref() == Some(told.act.to_hex().as_str()) => {
                    state.state = if state.press { words::PRESSED } else { words::ACTED };
                    let held = seat.and_then(|seat| view.get(&seat_key(seat))).and_then(|row| row.read_in_form::<SeatRow>().ok()).is_none_or(|seat| seat.holder != SeatHolder::Agent);
                    let kept = !held || body.switch(cx, &keys::PERSON_HOLDS_KEEPS_SCREEN);
                    if let (Some(image), Some(seat), true) = (receipt.screenshot, seat, kept) {
                        let picture = read_driver(core, ports::DRIVER_IMAGE, PATH_IMAGE, vec![("seat", seat.to_hex()), ("image", image)])?;
                        if (200..300).contains(&picture.status) && !picture.body.is_empty() {
                            let hash = core.stage_blob(&picture.body)?;
                            batch = batch.use_blob(key.clone(), hash);
                            state.picture = Some(Picture { hash, len: picture.body.len() as u64 });
                        }
                    }
                }
                Some(_) => {}
                None if !(200..300).contains(&answer.status) && answer.status != 0 && !MAY_HAVE_BEEN_SENT.contains(&failure_code(&answer).as_str()) => state.state = words::NOT_MADE,
                None => {}
            }
        }
        // Only the driver's own answer proves that no input was sent. A request that failed on its way, and one
        // nobody could confirm, may have reached the page: the step stays unknown.
        OutsideOutcome::Failed { .. } | OutsideOutcome::NotConfirmed => {}
    }
    (state.sent_under, state.settled_at) = (None, Some(cx.at));
    let draft = Draft::in_form(key.clone(), kinds::STEP_STATE, stored.place, &state).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the step's state does not encode"))?;
    let state_put = core.memory().put_table_row(view, body.kind(&kinds::STEP_STATE), &write_context(cx, core), draft, &[record_key(RecordId(state.step))])?;
    Ok(Answer { batch: batch.and(state_put.expect(key, Expected::Version(stored.version()))), ..Answer::default() }.ending_in(state.state))
}

/// The entry that fills `web.render.render`: a page rendered with its scripts run, read as text. A read: the Gate
/// keeps no word of the page.
pub(super) fn render(core: &dyn CoreCalls, request: RenderRequest) -> Result<Answer, Refusal> {
    let failed = |failure: RenderFailure| done(&RenderAnswer::Failed { failure, word: words::DRIVER_FAILED }, Batch::new());
    let mut query = vec![("address", request.address.clone()), ("max_bytes", request.max_bytes.to_string())];
    query.extend(request.pinned_origin.clone().map(|origin| ("pinned_origin", origin)));
    let answer = read_driver(core, ports::DRIVER_RENDER, PATH_RENDER, query)?;
    if !(200..300).contains(&answer.status) {
        return failed(match failure_code(&answer).as_str() {
            "browser_url_refused" | "browser_destination_refused" => RenderFailure::DestinationRefused,
            "browser_navigation_failed" | "browser_timeout" | "browser_guest_lost" | "browser_unavailable" => RenderFailure::Transport,
            _ => RenderFailure::InvalidResponse,
        });
    }
    let Ok(page) = serde_json::from_slice::<RenderedPage>(&answer.body) else { return failed(RenderFailure::InvalidResponse) };
    if page.text.len() as u64 > request.max_bytes {
        return failed(RenderFailure::Extraction);
    }
    // Every navigation stays in the pinned origin: a page that landed elsewhere is not handed on.
    if request.pinned_origin.as_deref().is_some_and(|pinned| origin_of(&page.url).ok().flatten().as_deref() != Some(pinned)) {
        return failed(RenderFailure::OtherSite);
    }
    let final_address = (page.url != request.address).then(|| page.url.clone());
    done(&RenderAnswer::Rendered(Rendered { text: page.text, title: page.title, address: request.address, final_address, links: page.links }), Batch::new())
}

/// `browser.recorded.read`: the recorder's trail as the driver gives it, for the pack `workflow-replay`.
pub(super) fn recorded(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: SeatRef) -> Result<Answer, Refusal> {
    let (_, seat) = seat_row(cx, view, core, args.seat)?;
    agent_has(cx, &seat)?;
    let answer = read_driver(core, ports::DRIVER_RECORDED, PATH_RECORDED, vec![("seat", args.seat.to_hex())])?;
    if !(200..300).contains(&answer.status) {
        return Err(Refusal::new(words::DRIVER_FAILED, format!("the driver answered {}", failure_code(&answer))));
    }
    done(&Recorded { trail: answer.body }, Batch::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marked_fields_value_passes_only_as_one_of_the_marks_own_forms() {
        let marked = |kind, handle: Option<&str>| RowSecret { kind, handle: handle.map(str::to_string), note: None };
        let password = marked(SecretKind::Password, Some("sc1"));
        let card = marked(SecretKind::Card, Some("sc2"));
        for (text, secret, passes) in [
            ("[secret sc1]", &password, true),
            ("[secret]", &password, true),
            ("••••••", &password, true),
            ("…1111 [secret sc2]", &card, true),
            // A page that writes the mark's letters beside a readable value does not pass for masked.
            ("stand-in-password-0001 [secret sc1]", &password, false),
            ("[secret sc1] stand-in-password-0001", &password, false),
            ("[secret sc9]", &password, false),
            ("4111111111111111 [secret sc2]", &card, false),
            ("…1111 [secret sc1]", &password, false),
            ("stand-in-password-0001", &marked(SecretKind::Password, None), false),
        ] {
            assert_eq!(shows_only_its_mark(text, secret), passes, "{text:?}");
        }
    }
}

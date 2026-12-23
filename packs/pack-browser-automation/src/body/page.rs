//! What an agent is shown of the page and what it does there, each call through the port the driver answers.
//!
//! PORT of the old `crates/oneiron-browser/src/session.rs` and `session/press.rs` (a click is classed before it
//! is made), `session/trail.rs` (each effect is one step on the seat's one sequence; a typed secret is never in
//! the trail) and the unknown outcome of `verbs.rs` (an input that was sent is never sent again). Not carried:
//! the press read from the vault's grants (the Gate applies the mode of the verb's class), the session's own
//! history (rows of `browser.step`), the host's sink for pictures (staged bytes).

use super::seat::{control_words, listed_at, origin_mark};
use super::{
    BrowserBody, agent_has, done, seat_key, seat_row, source_of, step_state_key, step_state_prefix,
    write_context,
};
use crate::effect_class::ControlTextTooLong;
use crate::forms::driver::{
    CLASS_NONE, DriverAct, DriverFailure, EffectReceipt, Frozen, HOST, OPERAND_BYTES_CEILING,
    Observation, PATH_ACT, PATH_IMAGE, PATH_OBSERVE, PATH_PRESS, PATH_RECEIPT, PATH_RECORDED,
    PATH_RENDER, PATH_SCREENSHOT, RECORDED_STEPS_AT_MOST, RecordedTrail, RenderedPage, Screenshot,
};
use crate::forms::web::{RenderAnswer, RenderFailure, RenderRequest, Rendered};
use crate::forms::{
    Act, ActArgs, AskToShow, FillArgs, ITEM_ATTRIBUTE_BYTES_CEILING, ObserveArgs, Observed,
    ObservedRow, Picture, PictureArgs, Pictured, PressArgs, PressStep, Recorded, ScrollDirection,
    SeatHolder, SeatRef, SeatRow, StepStarted, StepStateRow,
};
use crate::outline::is_control;
use crate::page_origin::{origin_of, parse_address};
use crate::press::{Control, class_of_click, press_verb_of};
use crate::row::{Row, RowQuote, href_recipient};
use crate::secret_fields::{RowSecret, SECRET_MARK, SecretKind, masked};
use crate::typed_secret::typed_secret_kind;
use crate::{keys, kinds, ports, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{NewRecord, RecordBody, RecordId, record_key};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Draft, Expected, View};
use core_pack_api::{
    ActContext, Answer, BoundEnvelope, CoreCalls, FarAnswer, LookUpFrame, OutcomeTold,
    OutsideOutcome, PortCall, RequestFrame,
};
use serde::de::DeserializeOwned;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

/// The most pages of rows one read of a target follows.
pub const PAGES_AT_MOST: usize = 64;
/// The old driver's failures after which its input may have been sent (FIX 10426): the outcome stays unknown.
const MAY_HAVE_BEEN_SENT: [&str; 3] = ["browser_timeout", "browser_guest_lost", "browser_protocol"];

fn too_large(what: &str) -> Refusal {
    Refusal::new(words::TOO_LARGE, format!("{what} is past its ceiling"))
}

fn text(pairs: Vec<(&str, String)>) -> Vec<(String, String)> {
    pairs
        .into_iter()
        .map(|(name, value)| (name.to_string(), value))
        .collect()
}

/// One read of the driver, sent inside the act.
fn read_driver(
    core: &dyn CoreCalls,
    operation: Name,
    path: &str,
    query: Vec<(&str, String)>,
) -> Result<FarAnswer, Refusal> {
    let frame = RequestFrame {
        host: HOST.into(),
        method: "GET".into(),
        path: path.into(),
        query: text(query),
        ..RequestFrame::default()
    };
    let answer = core
        .call_port(
            &PortCall::new(ports::DRIVER, operation),
            &frame.encode(),
            None,
        )
        .answered()?;
    FarAnswer::read(&answer).ok_or_else(|| {
        Refusal::new(
            words::DRIVER_FAILED,
            "the port's answer is not the contract's form of a far side's answer",
        )
    })
}

/// The driver's failure, by its stable code; an answer that names none reads as a protocol failure.
fn failure_code(answer: &FarAnswer) -> String {
    serde_json::from_slice::<DriverFailure>(&answer.body)
        .map_or_else(|_| "browser_protocol".to_string(), |failure| failure.code)
}

fn read_json<T: DeserializeOwned>(answer: &FarAnswer) -> Result<T, Refusal> {
    if !(200..300).contains(&answer.status) {
        return Err(Refusal::new(
            words::DRIVER_FAILED,
            format!("the driver answered {}", failure_code(answer)),
        ));
    }
    serde_json::from_slice(&answer.body).map_err(|_| {
        Refusal::new(
            words::DRIVER_FAILED,
            "the driver's answer does not read as its contract's form",
        )
    })
}

/// The receipt an answer of the driver carries: an observation's own, or a receipt alone (the look-up's answer).
pub(super) fn receipt_of(answer: &FarAnswer) -> Option<EffectReceipt> {
    if !(200..300).contains(&answer.status) {
        return None;
    }
    serde_json::from_slice::<Observation>(&answer.body)
        .ok()
        .and_then(|observation| observation.receipt)
        .or_else(|| serde_json::from_slice::<EffectReceipt>(&answer.body).ok())
}

fn observe_once(
    core: &dyn CoreCalls,
    seat: Id,
    full: bool,
    cursor: Option<String>,
) -> Result<Observation, Refusal> {
    let mut query = vec![("seat", seat.to_hex()), ("full", full.to_string())];
    query.extend(cursor.map(|cursor| ("cursor", cursor)));
    read_json(&read_driver(
        core,
        ports::DRIVER_OBSERVE,
        PATH_OBSERVE,
        query,
    )?)
}

/// The whole page as it is now: every page of rows, all of one capture.
fn look(core: &dyn CoreCalls, seat: Id) -> Result<Observation, Refusal> {
    let mut whole = observe_once(core, seat, true, None)?;
    let mut pages = 1;
    while let Some(cursor) = whole.next.take() {
        pages += 1;
        if pages > PAGES_AT_MOST {
            return Err(too_large("the page's rows"));
        }
        let mut more = observe_once(core, seat, true, Some(cursor))?;
        // Every page is of ONE capture (the old pages repeated the capture's scope and sequence for this): rows
        // stitched from two captures are no evidence for an act.
        if (more.seq, &more.scope, &more.url, more.generation)
            != (whole.seq, &whole.scope, &whole.url, whole.generation)
        {
            return Err(Refusal::new(
                words::DRIVER_FAILED,
                "the pages of the page's rows are not of one capture: the page changed while it was read; observe again",
            ));
        }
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
    fn of(
        body: &BrowserBody,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        seat: &SeatRow,
        address: &'a str,
    ) -> Result<PageKnown<'a>, Refusal> {
        let origin = origin_of(address).map_err(|_| too_large("the page's address"))?;
        let signed_in = origin
            .as_deref()
            .is_some_and(|origin| seat.signed_in.contains(&origin_mark(origin)));
        // A value this body does not know is read as `ask`: the stricter one.
        let unlisted_asks = body
            .setting(cx, &keys::SIGNED_IN_UNLISTED_EFFECT)
            .as_name()
            .is_none_or(|word| word.as_str() != crate::declaration::defaults::ACT);
        // The listing sets a control's class: a list that cannot be read whole refuses the act (fail closed).
        let listed = match origin.as_deref() {
            Some(origin) => listed_at(cx, view, core, origin)?,
            None => BTreeMap::new(),
        };
        Ok(PageKnown {
            address,
            origin,
            signed_in,
            unlisted_asks,
            listed,
        })
    }

    /// The class of a click of `row`: none, one of the five, or `browser.unknown`.
    fn class_of(&self, row: &Row) -> Result<Option<&'static str>, Refusal> {
        let listed = self
            .listed
            .get(&control_words(&row.name))
            .map(|class| class.as_deref());
        let control = Control {
            name: &row.name,
            address: Some(self.address),
            listed,
            signed_in: self.signed_in,
            unlisted_asks: self.unlisted_asks,
        };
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
    let Some(handle) = secret.handle.as_deref() else {
        return false;
    };
    let with_handle = format!("[secret {handle}]");
    let last_four = |head: &str| {
        head.strip_suffix(' ')
            .and_then(|head| head.strip_prefix('…'))
            .is_some_and(|digits| digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit()))
    };
    text == with_handle
        || (secret.kind == SecretKind::Card
            && text
                .strip_suffix(with_handle.as_str())
                .is_some_and(last_four))
}

/// One row as an agent is shown it. With the mask on, a field the driver marked as a secret shows one of the
/// mark's own forms or the bare mark, and a field whose label or value reads as a secret by the one classifier
/// shows the mark: never a readable value.
fn shown(
    row: Row,
    page: &PageKnown<'_>,
    mask: bool,
    masked_here: &mut u32,
) -> Result<ObservedRow, Refusal> {
    let press = if is_control(&row.role) {
        page.class_of(&row)?.map(press_verb_of)
    } else {
        None
    };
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
    // The item's id and its sender: bounded, and masked by the rule of a field's value.
    let mut attribute = |text: Option<&String>| -> Result<Option<String>, Refusal> {
        let Some(text) = text else { return Ok(None) };
        if text.len() > ITEM_ATTRIBUTE_BYTES_CEILING {
            return Err(too_large("an item's id or sender"));
        }
        if mask
            && !masked(text)
            && typed_secret_kind(&row, text)
                .map_err(|_| too_large("an item's id or sender"))?
                .is_some()
        {
            *masked_here += 1;
            return Ok(Some(SECRET_MARK.to_string()));
        }
        Ok(Some(text.clone()))
    };
    let (item_id, item_from) = (
        attribute(row.item_id.as_ref())?,
        attribute(row.item_from.as_ref())?,
    );
    Ok(ObservedRow {
        target: row.target,
        locator: row.locator,
        role: row.role,
        name: row.name,
        value,
        states: row.states,
        depth: row.depth,
        href: row.href,
        secret: secret.map(kind_word),
        press,
        item_id,
        item_from,
    })
}

/// `browser.observe`: the page as rows. Nothing is written.
pub(super) fn observe(
    body: &BrowserBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: ObserveArgs,
) -> Result<Answer, Refusal> {
    let (_, seat) = seat_row(cx, view, core, args.seat)?;
    agent_has(cx, &seat)?;
    let observation = observe_once(core, args.seat, args.full, args.cursor)?;
    let page = PageKnown::of(body, cx, view, core, &seat, &observation.url)?;
    let mask = body.switch(cx, &keys::MASK_SECRET_FIELDS);
    let mut masked_here = 0;
    let rows = observation
        .rows
        .into_iter()
        .map(|row| shown(row, &page, mask, &mut masked_here))
        .collect::<Result<Vec<_>, _>>()?;
    done(
        &Observed {
            address: observation.url.clone(),
            title: observation.title,
            origin: page.origin.clone(),
            rows,
            next: observation.next,
            masked_here,
        },
        Batch::new(),
    )
}

/// `browser.picture.read`: a picture of the page for one of the named reasons, taken, masked and held by the
/// driver and read by its id. Nothing is written: the vault keeps a picture only with the step of an effect.
pub(super) fn picture(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: PictureArgs,
) -> Result<Answer, Refusal> {
    let (_, seat) = seat_row(cx, view, core, args.seat)?;
    agent_has(cx, &seat)?;
    let taken: Screenshot = read_json(&read_driver(
        core,
        ports::DRIVER_SCREENSHOT,
        PATH_SCREENSHOT,
        vec![
            ("seat", args.seat.to_hex()),
            ("trigger", args.trigger.as_str().to_string()),
        ],
    )?)?;
    if taken.bytes > crate::outline::OUTLINE_TEXT_BYTES_CEILING as u64 {
        return Err(too_large("the picture"));
    }
    let bytes = read_driver(
        core,
        ports::DRIVER_IMAGE,
        PATH_IMAGE,
        vec![("seat", args.seat.to_hex()), ("image", taken.image)],
    )?;
    if !(200..300).contains(&bytes.status) || bytes.body.len() as u64 != taken.bytes {
        return Err(Refusal::new(
            words::DRIVER_FAILED,
            "the driver holds no picture of the length it named",
        ));
    }
    done(
        &Pictured {
            media_type: taken.media_type,
            width: taken.width,
            height: taken.height,
            bytes: bytes.body,
        },
        Batch::new(),
    )
}

/// The row a target names on the page as it is now: a live handle, or a locator, which names the first row
/// carrying it. Whatever the target was, what leaves for the driver is THAT ONE ROW's live handle and its
/// identity ([`seen_of`]): a locator is resolved here, at the look, and never again at dispatch.
fn target_row<'p>(page: &'p Observation, target: &str) -> Result<&'p Row, Refusal> {
    page.rows
        .iter()
        .find(|row| row.target == target)
        .or_else(|| page.rows.iter().find(|row| row.locator == target))
        .ok_or_else(|| {
            Refusal::new(
                words::NO_SUCH_TARGET,
                "no row has that handle or locator now; observe again",
            )
        })
}

fn use_press_verb(class: &str) -> Refusal {
    Refusal::new(
        words::USE_PRESS_VERB,
        format!(
            "the control is of the class {class}: a click of it goes under {}",
            press_verb_of(class)
        ),
    )
}

/// What one step is, before it leaves.
struct StepStart {
    verb: Name,
    driver_verb: &'static str,
    input: serde_json::Value,
    origin: Option<String>,
    /// The row the step touches, as the look showed it: the request carries it, and the driver compares it at
    /// dispatch. None: the step names no row (an address opened, the page scrolled).
    seen: Option<Frozen>,
    /// The class the step's record names (the receipt's class): none, or `browser.unknown` for a blank control.
    class: Option<&'static str>,
}

/// The next place in the seat's one sequence, from 1.
fn next_sequence(view: &dyn View, seat: Id) -> u64 {
    view.scan(&kinds::TABLE_STEP_STATE, &step_state_prefix(seat))
        .len() as u64
        + 1
}

/// Journals one request of an act or a press for the driver. It leaves after this act's commit, once, with the
/// look-up of its own receipt. It is bound to the seat's row as this act read it: an act that was held, or has not
/// left yet, does not leave once the seat changed (a person took the guest, the seat ended).
fn journal(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    seat: Id,
    operation: Name,
    path: &str,
    asked: &DriverAct,
) -> Result<(core_pack_api::rows::store::Row, core_pack_api::RequestKey), Refusal> {
    let stored = view.get(&seat_key(seat)).ok_or_else(super::no_such_seat)?;
    let look_up = LookUpFrame {
        method: "GET".into(),
        path: PATH_RECEIPT.into(),
        query: text(vec![("seat", seat.to_hex()), ("act", cx.act.to_hex())]),
        headers: Vec::new(),
    };
    let frame = RequestFrame {
        host: HOST.into(),
        method: "POST".into(),
        path: path.into(),
        headers: text(vec![("content-type", "application/json".to_string())]),
        body: serde_json::to_vec(asked).expect("plain data"),
        look_up: Some(look_up),
        ..RequestFrame::default()
    };
    let bound = BoundEnvelope::of_row(seat_key(seat), stored.version(), cx.actor.id);
    let journalled = core
        .call_port(
            &PortCall::new(ports::DRIVER, operation),
            &frame.encode(),
            Some(&bound),
        )
        .journalled()?;
    Ok((stored, journalled))
}

/// The record of a step (what was acted on, where, its class and the verb it runs under, which is what sets its
/// press) and its state, written from that record, in one batch.
fn step_rows(
    body: &BrowserBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    seat: Id,
    place: core_pack_api::rows::scope::Place,
    about: &str,
    mut fields: BTreeMap<String, String>,
    state: impl FnOnce(Id) -> StepStateRow,
) -> Result<(Id, u64, Batch), Refusal> {
    let sequence = next_sequence(view, seat);
    fields.insert("sequence".to_string(), sequence.to_string());
    let writer = write_context(cx, core);
    let record = NewRecord {
        place,
        text: format!("{about} on a browser page"),
        fields,
        source: source_of(&writer, false),
        level: level::PRIVATE,
        written_from: vec![record_key(RecordId(seat))],
        origin: cx.act.to_stored().to_vec(),
        occurred: None,
    };
    let (RecordId(id), batch) =
        core.memory()
            .put_record(view, body.kind(&kinds::STEP), &writer, record)?;
    let key = step_state_key(seat, sequence);
    let draft = Draft::in_form(key.clone(), kinds::STEP_STATE, place, &state(id))
        .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the step's state does not encode"))?;
    // The state is written from its step's record: its readers are the step's readers, the run's.
    let state_put = core.memory().put_table_row_in_batch(
        view,
        body.kind(&kinds::STEP_STATE),
        &write_context(cx, core),
        draft,
        &[record_key(RecordId(id))],
        &batch,
    )?;
    Ok((
        id,
        sequence,
        batch.and(state_put.expect(key, Expected::Absent)),
    ))
}

/// An act of no class: journalled for the driver, with its step, `browser.unknown` until the outcome is told.
/// An act that touches a row carries what was seen of it and the class it was judged at (`none`), as a press does.
fn start_step(
    body: &BrowserBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    seat: Id,
    step: StepStart,
) -> Result<Answer, Refusal> {
    let asked = DriverAct {
        seat: seat.to_hex(),
        act: cx.act.to_hex(),
        verb: step.driver_verb.into(),
        input: step.input,
        effect_class: step.seen.as_ref().map(|_| CLASS_NONE.to_string()),
        screenshot: body.switch(cx, &keys::STEP_PICTURE),
        frozen: step.seen.clone(),
        held: None,
    };
    let (stored, journalled) = journal(cx, view, core, seat, ports::DRIVER_ACT, PATH_ACT, &asked)?;
    let mut fields = BTreeMap::from([("verb".to_string(), step.verb.as_str().to_string())]);
    fields.extend(step.origin.map(|origin| ("origin".to_string(), origin)));
    fields.extend(step.seen.map(|seen| ("control".to_string(), seen.name)));
    fields.extend(
        step.class
            .map(|class| ("class".to_string(), class.to_string())),
    );
    let state = |step| StepStateRow {
        step,
        press: false,
        state: words::UNKNOWN,
        sent_under: Some((journalled.act, journalled.number)),
        picture: None,
        picture_not_kept: None,
        at: cx.at,
        settled_at: None,
        flagged: None,
        left_under: Some(cx.act),
    };
    let (id, sequence, batch) = step_rows(
        body,
        cx,
        view,
        core,
        seat,
        stored.place,
        step.driver_verb,
        fields,
        state,
    )?;
    done(
        &StepStarted {
            step: id,
            seat,
            sequence,
            state: words::UNKNOWN,
        },
        batch,
    )
}

/// `browser.act`: an act of no class. A click of a classed row is refused with the class and its verb; text that
/// reads as a secret is refused (it is typed by its handle). EVERY act that names a row (a click, a type, a
/// select, a scroll to a row) is looked up on the page as it is now, and its request names that one row by its
/// live handle and carries its identity: the driver makes it only on the row that was seen.
pub(super) fn act(
    body: &BrowserBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: ActArgs,
) -> Result<Answer, Refusal> {
    let (_, seat) = seat_row(cx, view, core, args.seat)?;
    agent_has(cx, &seat)?;
    let origin_now = |now: &Observation| origin_of(&now.url).ok().flatten();
    let (driver_verb, input, origin, seen, class) = match args.act {
        Act::Open { address } => {
            // Only http and https pages open (the old `BrowserError::Url`).
            let url = parse_address(&address)
                .map_err(|_| too_large("the address"))?
                .filter(|url| ["http", "https"].contains(&url.scheme()));
            let url = url.ok_or_else(|| {
                Refusal::new(words::INPUT_UNREADABLE, "only http and https pages open")
            })?;
            (
                "open",
                json!({ "url": url.as_str() }),
                origin_of(&address).ok().flatten(),
                None,
                None,
            )
        }
        Act::Click { target } => {
            let now = look(core, args.seat)?;
            let page = PageKnown::of(body, cx, view, core, &seat, &now.url)?;
            let row = target_row(&now, &target)?;
            if let Some(class) = page.class_of(row)? {
                return Err(use_press_verb(class));
            }
            // The click goes as an act; what its receipt names is another question (the old `receipt_class`): a
            // control with a blank name is recorded as `browser.unknown` although its click was let through.
            (
                "click",
                json!({ "ref": row.target }),
                page.origin.clone(),
                Some(seen_of(&now, row)),
                crate::effect_class::receipt_class(None, Some(&row.name)),
            )
        }
        Act::Type {
            target,
            text,
            clear,
        } => {
            let now = look(core, args.seat)?;
            let row = target_row(&now, &target)?;
            if typed_secret_kind(row, &text)
                .map_err(|_| too_large("the typed text"))?
                .is_some()
            {
                return Err(Refusal::new(
                    words::USE_FILL_SECRET,
                    format!(
                        "the text typed into this field reads as a secret: name it by its handle with {}",
                        verbs::FILL_SECRET
                    ),
                ));
            }
            (
                "type",
                json!({ "ref": row.target, "text": text, "clear": clear }),
                origin_now(&now),
                Some(seen_of(&now, row)),
                None,
            )
        }
        Act::Select { target, option } => {
            let now = look(core, args.seat)?;
            let row = target_row(&now, &target)?;
            (
                "select",
                json!({ "ref": row.target, "option": option }),
                origin_now(&now),
                Some(seen_of(&now, row)),
                None,
            )
        }
        Act::Scroll {
            direction,
            amount,
            target,
        } => {
            let direction = match direction {
                ScrollDirection::Up => "up",
                ScrollDirection::Down => "down",
                ScrollDirection::Left => "left",
                ScrollDirection::Right => "right",
            };
            // A scroll to a row names that row as it was seen; a scroll of the page names none.
            let (now, seen) = match target {
                Some(target) => {
                    let now = look(core, args.seat)?;
                    let seen = seen_of(&now, target_row(&now, &target)?);
                    (Some(now), Some(seen))
                }
                None => (None, None),
            };
            (
                "scroll",
                json!({ "direction": direction, "amount": amount, "ref": seen.as_ref().map(|seen| seen.target.as_str()) }),
                now.as_ref().and_then(origin_now),
                seen,
                None,
            )
        }
    };
    start_step(
        body,
        cx,
        view,
        core,
        args.seat,
        StepStart {
            verb: verbs::ACT,
            driver_verb,
            input,
            origin,
            seen,
            class,
        },
    )
}

fn counterparty_unknown() -> Refusal {
    Refusal::new(
        words::COUNTERPARTY_UNKNOWN,
        "whom this press would reach cannot be resolved (the control is no mail or phone link and the page has no origin): no release covers it, and nothing was pressed",
    )
}

/// Whom a click of `row` reaches (PORT of the old `click_row`, FIX 11907 and FIX 12395): the recipient a
/// `mailto:` or `tel:` link's href names, else the origin of the page it acts on. None: it cannot be resolved.
fn counterparty_of(address: &str, row: &Row) -> Option<String> {
    row.href
        .as_deref()
        .and_then(href_recipient)
        .or_else(|| origin_of(address).ok().flatten())
}

/// What was seen of the one row an act or a press touches: the control, the page, the tab and the document, the
/// guest's generation, and whom a click of it reaches (empty where that cannot be resolved).
fn seen_of(page: &Observation, row: &Row) -> Frozen {
    let counterparty = counterparty_of(&page.url, row).unwrap_or_default();
    Frozen {
        target: row.target.clone(),
        locator: row.locator.clone(),
        role: row.role.clone(),
        name: row.name.clone(),
        url: page.url.clone(),
        scope: page.scope.clone(),
        generation: page.generation,
        counterparty,
    }
}

/// What a press is admitted for, as the page shows it ([`seen_of`]). Refused when the counterparty cannot be
/// resolved: such a press is covered by no general release.
fn frozen_of(page: &Observation, row: &Row) -> Result<Frozen, Refusal> {
    Some(seen_of(page, row))
        .filter(|seen| !seen.counterparty.is_empty())
        .ok_or_else(counterparty_unknown)
}

/// The names of the frozen identity's fields in a step's record.
const FROZEN_FIELDS: [&str; 7] = [
    "ref",
    "locator",
    "role",
    "page",
    "scope",
    "generation",
    "counterparty",
];

fn quote_not_read() -> Refusal {
    Refusal::new(
        words::QUOTE_NOT_READ,
        "a pay press needs a quote the driver read from the page for this control (its amount and its currency), and there is none: nothing was pressed",
    )
}

/// The quote a step's record froze, read from its fields.
pub(super) fn frozen_quote(fields: &BTreeMap<String, String>) -> Option<RowQuote> {
    let amount = fields.get("quote_amount")?.parse().ok()?;
    Some(RowQuote {
        amount,
        currency: fields
            .get("quote_currency")
            .filter(|currency| !currency.is_empty())?
            .clone(),
    })
}

/// What the driver is handed for a pay press: the amount the Gate holds, in the currency of the frozen quote.
/// Refused when the step froze no quote, or the quote asks for more than is held.
fn held_for(quote: Option<RowQuote>, held: u64) -> Result<RowQuote, Refusal> {
    let quote = quote.ok_or_else(quote_not_read)?;
    if quote.amount > held {
        return Err(Refusal::new(
            words::QUOTE_DIFFERS,
            "the page asks for more than the amount this call names: nothing was pressed",
        ));
    }
    Ok(RowQuote {
        amount: held,
        currency: quote.currency,
    })
}

/// `browser.press.prepare`: what a press will be about is read and FROZEN before anybody is asked. The step's
/// record keeps the control (its ref, locator, role and name), the page, the tab and the document, the guest's
/// generation, whom the press reaches, the class and the press verb of that class, and the quote of a control that
/// pays; its state is `browser.prepared`. Nothing reaches the page. The press verb then names this step, and its
/// caller names the step's record in the frame's `binds`.
/// PORT of the old held act (`session/held.rs`, `press_or_hold`): the act an owner's yes may run is the exact act
/// on the exact row, page, tab, document and generation that was asked about.
pub(super) fn prepare(
    body: &BrowserBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: PressArgs,
) -> Result<Answer, Refusal> {
    let (stored, seat) = seat_row(cx, view, core, args.seat)?;
    agent_has(cx, &seat)?;
    let now = look(core, args.seat)?;
    let page = PageKnown::of(body, cx, view, core, &seat, &now.url)?;
    let row = target_row(&now, &args.target)?;
    let class = page.class_of(row)?.ok_or_else(|| {
        Refusal::new(
            words::USE_PRESS_VERB,
            format!(
                "the control is of no class: a click of it goes under {}",
                verbs::ACT
            ),
        )
    })?;
    let frozen = frozen_of(&now, row)?;
    // No pay press without a quote the driver read from the page for THIS control: fail closed.
    let quote = row.quote.clone().filter(|quote| !quote.currency.is_empty());
    if press_verb_of(class) == verbs::PRESS_PAY && quote.is_none() {
        return Err(quote_not_read());
    }
    let mut fields = BTreeMap::from([
        (
            "verb".to_string(),
            press_verb_of(class).as_str().to_string(),
        ),
        ("class".to_string(), class.to_string()),
        ("control".to_string(), frozen.name),
    ]);
    fields.extend(quote.into_iter().flat_map(|quote| {
        [
            ("quote_amount".to_string(), quote.amount.to_string()),
            ("quote_currency".to_string(), quote.currency),
        ]
    }));
    fields.extend(
        page.origin
            .clone()
            .map(|origin| ("origin".to_string(), origin)),
    );
    fields.extend(
        FROZEN_FIELDS
            .into_iter()
            .zip([
                frozen.target,
                frozen.locator,
                frozen.role,
                frozen.url,
                frozen.scope,
                frozen.generation.to_string(),
                frozen.counterparty,
            ])
            .map(|(name, value)| (name.to_string(), value)),
    );
    let state = |step| StepStateRow {
        step,
        press: true,
        state: words::PREPARED,
        sent_under: None,
        picture: None,
        picture_not_kept: None,
        at: cx.at,
        settled_at: None,
        flagged: None,
        left_under: None,
    };
    let (id, sequence, batch) = step_rows(
        body,
        cx,
        view,
        core,
        args.seat,
        stored.place,
        "click",
        fields,
        state,
    )?;
    Ok(done(
        &StepStarted {
            step: id,
            seat: args.seat,
            sequence,
            state: words::PREPARED,
        },
        batch,
    )?
    .ending_in(words::PREPARED))
}

/// A press verb: the click of a prepared step, under the verb of ITS class and no other. The page is read again
/// and compared with what was frozen (any change: `browser.page_changed`, nothing leaves); the request carries
/// the frozen identity, and the driver compares it once more at dispatch. A step is pressed once.
pub(super) fn press(
    body: &BrowserBody,
    verb: &Name,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: PressStep,
    held: Option<u64>,
) -> Result<Answer, Refusal> {
    let (_, seat) = seat_row(cx, view, core, args.seat)?;
    agent_has(cx, &seat)?;
    if verb == &verbs::PRESS_PAY && held.is_none() {
        return Err(Refusal::new(
            words::AMOUNT_NOT_NAMED,
            "a pay press names its amount and its payer in the frame of the call",
        ));
    }
    let no_such_step = || {
        Refusal::new(
            words::NO_SUCH_STEP,
            format!(
                "the seat has no prepared step with that id that was not pressed yet: prepare the press with {}",
                verbs::PRESS_PREPARE
            ),
        )
    };
    let prefix = step_state_prefix(args.seat);
    let prepared = view
        .scan(&kinds::TABLE_STEP_STATE, &prefix)
        .into_iter()
        .find_map(|(key, stored)| {
            let state = stored
                .read_in_form::<StepStateRow>()
                .ok()
                .filter(|state| state.step == args.step && state.state == words::PREPARED)?;
            Some((key, stored, state))
        });
    let (key, stored, mut state) = prepared.ok_or_else(no_such_step)?;
    // A step prepared before a person had the guest is no ground for a press after the hand-back.
    if seat
        .handed_back_at
        .is_some_and(|handed_back| state.at <= handed_back)
    {
        return Err(Refusal::new(
            words::PAGE_CHANGED,
            "a person had the browser since this step was prepared: nothing was pressed; observe and prepare again",
        ));
    }
    let sequence = key
        .get(prefix.len()..)
        .and_then(|n| n.try_into().ok())
        .map(u64::from_be_bytes)
        .ok_or_else(no_such_step)?;
    let record = core
        .memory()
        .read_row(view, &record_key(RecordId(args.step)))
        .and_then(|row| row.read::<RecordBody>())
        .ok_or_else(no_such_step)?;
    let field = |name: &str| record.fields.get(name).cloned().unwrap_or_default();
    let class = field("class");
    if field("verb") != verb.as_str() {
        return Err(Refusal::new(
            words::USE_PRESS_VERB,
            format!(
                "the control is of the class {class}: a click of it goes under {}",
                field("verb")
            ),
        ));
    }
    let frozen = Frozen {
        target: field("ref"),
        locator: field("locator"),
        role: field("role"),
        name: field("control"),
        url: field("page"),
        scope: field("scope"),
        generation: field("generation").parse().map_err(|_| no_such_step())?,
        counterparty: Some(field("counterparty"))
            .filter(|whom| !whom.is_empty())
            .ok_or_else(counterparty_unknown)?,
    };
    // The page as it is now against what was frozen, and the class the control has now against the step's.
    let now = look(core, args.seat)?;
    let page = PageKnown::of(body, cx, view, core, &seat, &now.url)?;
    let changed = || {
        Refusal::new(
            words::PAGE_CHANGED,
            "the page, the tab, the document, the guest or the control is not what the step was prepared for: nothing was pressed; observe and prepare again",
        )
    };
    let row = target_row(&now, &frozen.target)
        .ok()
        .filter(|row| frozen_of(&now, row).is_ok_and(|now| now == frozen))
        .ok_or_else(changed)?;
    if page.class_of(row)? != Some(class.as_str()) {
        return Err(changed());
    }
    // A pay press: the frozen quote against the amount the Gate holds, and against the quote the page shows now.
    let held = match held.filter(|_| verb == &verbs::PRESS_PAY) {
        Some(held) => {
            let held = held_for(frozen_quote(&record.fields), held)?;
            if row
                .quote
                .as_ref()
                .is_none_or(|now| now.currency != held.currency || now.amount > held.amount)
            {
                return Err(Refusal::new(
                    words::QUOTE_DIFFERS,
                    "the page now asks for more than is held, in another currency, or shows no quote: nothing was pressed",
                ));
            }
            Some(held)
        }
        None => None,
    };
    let input = json!({ "ref": frozen.target });
    let asked = DriverAct {
        seat: args.seat.to_hex(),
        act: cx.act.to_hex(),
        verb: "click".into(),
        input,
        effect_class: Some(class),
        screenshot: body.switch(cx, &keys::STEP_PICTURE),
        frozen: Some(frozen),
        held,
    };
    let (_, journalled) = journal(
        cx,
        view,
        core,
        args.seat,
        ports::DRIVER_PRESS,
        PATH_PRESS,
        &asked,
    )?;
    (state.state, state.sent_under, state.at, state.left_under) = (
        words::UNKNOWN,
        Some((journalled.act, journalled.number)),
        cx.at,
        Some(cx.act),
    );
    let key = core_pack_api::rows::store::RowKey::new(kinds::TABLE_STEP_STATE, key);
    let draft = Draft::in_form(key.clone(), kinds::STEP_STATE, stored.place, &state)
        .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the step's state does not encode"))?;
    let state_put = core.memory().put_table_row(
        view,
        body.kind(&kinds::STEP_STATE),
        &write_context(cx, core),
        draft,
        &[record_key(RecordId(args.step))],
    )?;
    done(
        &StepStarted {
            step: args.step,
            seat: args.seat,
            sequence,
            state: words::UNKNOWN,
        },
        state_put.expect(key, Expected::Version(stored.version())),
    )
}

/// `browser.fill_secret`: the origin's check, then nothing is typed: the core's use `fill` is not built (G5).
pub(super) fn fill_secret(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: FillArgs,
) -> Result<Answer, Refusal> {
    let (_, seat) = seat_row(cx, view, core, args.seat)?;
    agent_has(cx, &seat)?;
    let now = look(core, args.seat)?;
    let bound = origin_of(&args.origin).ok().flatten();
    if bound.is_none() || bound != origin_of(&now.url).ok().flatten() {
        return Err(Refusal::new(
            words::ORIGIN_DIFFERS,
            "the page's origin is not the one the secret is bound to",
        ));
    }
    target_row(&now, &args.target)?;
    Err(Refusal::new(
        words::FILL_NOT_BUILT,
        "a secret is typed by the core's use `fill`, with an origin and a kind of field, which the core does not have yet",
    ))
}

/// The picture of a step, read from the driver by its id and staged as large bytes: its hash and its length. A
/// picture that cannot be read or staged is the word of why, and never a refusal of the entry that asked.
fn staged_picture(
    core: &dyn CoreCalls,
    seat: Id,
    image: String,
) -> Result<(core_pack_api::rows::store::BlobHash, u64), Name> {
    let picture = read_driver(
        core,
        ports::DRIVER_IMAGE,
        PATH_IMAGE,
        vec![("seat", seat.to_hex()), ("image", image)],
    )
    .map_err(|refusal| refusal.word)?;
    if !(200..300).contains(&picture.status) || picture.body.is_empty() {
        return Err(words::DRIVER_FAILED);
    }
    let hash = core
        .stage_blob(&picture.body)
        .map_err(|refusal| refusal.word)?;
    Ok((hash, picture.body.len() as u64))
}

/// `browser.step.settle`: the core tells how an act or a press ended. "Acted" and "pressed" are written only when
/// the driver's receipt proves it; a failure before any input is "not made"; everything else stays unknown and is
/// never sent again. The picture is kept with the step, unless a person holds the guest; a picture that cannot be
/// kept stops nothing (`StepStateRow::picture_not_kept` says why). An answer that carries the receipt of ANOTHER
/// act (or of none) closes nothing: the step stays unknown under the request it left with, so that an answer for
/// its own act can still settle it, and it is flagged for the Owner (`browser.receipt_of_another_act`): the Owners
/// are shown it in the activity, and an Owner's release of the guest closes it (`seat::release`). A send that nobody
/// could confirm is sent by nobody again (the declaration's `never_sent_again`): its step stays unknown and is
/// flagged the same way (`browser.not_confirmed`).
pub(super) fn settle(
    body: &BrowserBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    told: OutcomeTold,
) -> Result<Answer, Refusal> {
    let waiting = view
        .scan(&kinds::TABLE_STEP_STATE, b"")
        .into_iter()
        .find_map(|(key, stored)| {
            let state = stored
                .read_in_form::<StepStateRow>()
                .ok()
                .filter(|state| state.sent_under == Some((told.act, told.request)))?;
            Some((key, stored, state))
        });
    let Some((key, stored, mut state)) = waiting else {
        return Ok(Answer::default());
    };
    let (told_before, mut flag) = (state.clone(), None);
    let seat = key.get(..33).and_then(Id::from_stored);
    let mut batch = Batch::new();
    let key = core_pack_api::rows::store::RowKey::new(kinds::TABLE_STEP_STATE, key);
    match told.outcome {
        OutsideOutcome::Sent { answer } => {
            let answer = FarAnswer::read(&answer).unwrap_or_default();
            match receipt_of(&answer) {
                // A receipt settles the step only when it is the receipt of THIS act and its input was sent whole.
                Some(receipt)
                    if receipt.outcome.is_none()
                        && receipt.act.as_deref() == Some(told.act.to_hex().as_str()) =>
                {
                    state.state = if state.press {
                        words::PRESSED
                    } else {
                        words::ACTED
                    };
                    let held = seat
                        .and_then(|seat| view.get(&seat_key(seat)))
                        .and_then(|row| row.read_in_form::<SeatRow>().ok())
                        .is_none_or(|seat| seat.holder != SeatHolder::Agent);
                    let kept = !held || body.switch(cx, &keys::PERSON_HOLDS_KEEPS_SCREEN);
                    // Evidence is best effort (the old rule): the outcome of the press is committed whatever becomes
                    // of the picture, and the step says separately that its picture was not kept and why.
                    match (receipt.screenshot, seat) {
                        (Some(_), _) if !kept => {
                            state.picture_not_kept = Some(words::HELD_BY_PERSON)
                        }
                        (Some(image), Some(seat)) => match staged_picture(core, seat, image) {
                            Ok((hash, len)) => {
                                batch = batch.use_blob(key.clone(), hash);
                                state.picture = Some(Picture { hash, len });
                            }
                            Err(why) => state.picture_not_kept = Some(why),
                        },
                        _ => {}
                    }
                }
                // The receipt of this act that says its input was sent and its end is not known: unknown, for good.
                Some(receipt) if receipt.act.as_deref() == Some(told.act.to_hex().as_str()) => {}
                // A receipt of another act, or of none: no word of this step.
                Some(_) => flag = Some(words::RECEIPT_OF_ANOTHER_ACT),
                None if !(200..300).contains(&answer.status)
                    && answer.status != 0
                    && !MAY_HAVE_BEEN_SENT.contains(&failure_code(&answer).as_str()) =>
                {
                    state.state = words::NOT_MADE
                }
                None => {}
            }
        }
        // Only the driver's own answer proves that no input was sent. A request that failed on its way may have
        // reached the page: the step stays unknown.
        OutsideOutcome::Failed { .. } => {}
        // One nobody could confirm may have reached the page too, and the core sends it to nobody again: the step
        // stays unknown and waits flagged for the Owner.
        OutsideOutcome::NotConfirmed => flag = Some(words::NOT_CONFIRMED),
    }
    let word = match flag.clone() {
        Some(word) => {
            state.flagged = Some(word.clone());
            word
        }
        None => {
            (state.sent_under, state.settled_at) = (None, Some(cx.at));
            state.state.clone()
        }
    };
    // The same answer told again changes no row.
    if state == told_before {
        return Ok(Answer::default().ending_in(word));
    }
    let draft = Draft::in_form(key.clone(), kinds::STEP_STATE, stored.place, &state)
        .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the step's state does not encode"))?;
    let state_put = core.memory().put_table_row(
        view,
        body.kind(&kinds::STEP_STATE),
        &write_context(cx, core),
        draft,
        &[record_key(RecordId(state.step))],
    )?;
    let answer = Answer {
        batch: batch.and(state_put.expect(key, Expected::Version(stored.version()))),
        ..Answer::default()
    }
    .ending_in(word);
    // A step newly flagged is shown to the Owners where a takeover's ask is, by the same piece of work: one piece
    // for the seat and the step.
    match seat.filter(|_| flag.is_some()) {
        Some(seat) => {
            let show = AskToShow {
                seat,
                reason: state.step,
                asked_at: cx.at,
                concerns: core.owners().unwrap_or_default(),
            };
            Ok(answer.enqueuing(
                verbs::TAKEOVER_ASK,
                &[seat.to_stored(), state.step.to_stored()].concat(),
                super::encode(&show),
            ))
        }
        None => Ok(answer),
    }
}

/// The entry that fills `web.render.render`: a page rendered with its scripts run, read as text. A read: the Gate
/// keeps no word of the page.
pub(super) fn render(core: &dyn CoreCalls, request: RenderRequest) -> Result<Answer, Refusal> {
    let failed = |failure: RenderFailure| {
        done(
            &RenderAnswer::Failed {
                failure,
                word: words::DRIVER_FAILED,
            },
            Batch::new(),
        )
    };
    let mut query = vec![
        ("address", request.address.clone()),
        ("max_bytes", request.max_bytes.to_string()),
    ];
    query.extend(
        request
            .pinned_origin
            .clone()
            .map(|origin| ("pinned_origin", origin)),
    );
    let answer = read_driver(core, ports::DRIVER_RENDER, PATH_RENDER, query)?;
    if !(200..300).contains(&answer.status) {
        return failed(match failure_code(&answer).as_str() {
            "browser_url_refused" | "browser_destination_refused" => {
                RenderFailure::DestinationRefused
            }
            "browser_navigation_failed"
            | "browser_timeout"
            | "browser_guest_lost"
            | "browser_unavailable" => RenderFailure::Transport,
            _ => RenderFailure::InvalidResponse,
        });
    }
    let Ok(page) = serde_json::from_slice::<RenderedPage>(&answer.body) else {
        return failed(RenderFailure::InvalidResponse);
    };
    if page.text.len() as u64 > request.max_bytes {
        return failed(RenderFailure::Extraction);
    }
    // Every navigation stays in the pinned origin: a page that landed elsewhere is not handed on.
    if request
        .pinned_origin
        .as_deref()
        .is_some_and(|pinned| origin_of(&page.url).ok().flatten().as_deref() != Some(pinned))
    {
        return failed(RenderFailure::OtherSite);
    }
    done(&RenderAnswer::Rendered(rendered_of(page)), Batch::new())
}

/// A rendered page as the port's caller reads it. The driver witnessed where the render landed (`url`): that is
/// always the landing, redirect or none (a walk of the pack `web` takes no page whose landing is not witnessed).
/// The page's own address is the one it names for itself, where the driver read one, else that landing; never
/// the address that was asked for.
fn rendered_of(page: RenderedPage) -> Rendered {
    let address = page.canonical.unwrap_or_else(|| page.url.clone());
    Rendered {
        text: page.text,
        title: page.title,
        address,
        final_address: Some(page.url),
        links: page.links,
    }
}

/// `browser.recorded.read`: the recorder's trail, read as the contract's form and written again (nothing the
/// contract does not name is handed on), for the pack `workflow-replay`. A PERSON'S INPUT IS NEVER IN THE TRAIL
/// (the old `session/demonstration.rs`): a typed text and a chosen option are handed on only for a step whose
/// receipt names one of this seat's own journalled acts (each was checked against the live row when it was made);
/// for every other step both are withheld and the step says so. Of an own act: the field's own secret mark is
/// taken FIRST, then the recorder's mark, then the one classifier under the control's role and name (the old
/// `session/trail.rs`); a secret leaves the mark that one was typed, and never its text.
pub(super) fn recorded(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: SeatRef,
) -> Result<Answer, Refusal> {
    let (_, seat) = seat_row(cx, view, core, args.seat)?;
    agent_has(cx, &seat)?;
    let mut trail: RecordedTrail = read_json(&read_driver(
        core,
        ports::DRIVER_RECORDED,
        PATH_RECORDED,
        vec![("seat", args.seat.to_hex())],
    )?)?;
    if trail.steps.len() > RECORDED_STEPS_AT_MOST {
        return Err(too_large("the recorder's trail (its steps)"));
    }
    let states = view.scan(&kinds::TABLE_STEP_STATE, &step_state_prefix(args.seat));
    let own_acts: BTreeSet<String> = states
        .iter()
        .filter_map(|(_, stored)| stored.read_in_form::<StepStateRow>().ok()?.left_under)
        .map(|act| act.to_hex())
        .collect();
    for step in &mut trail.steps {
        if [
            &step.target_role,
            &step.target_locator,
            &step.option,
            &step.text,
        ]
        .into_iter()
        .flatten()
        .any(|operand| operand.len() > OPERAND_BYTES_CEILING)
        {
            return Err(too_large("an operand of a recorded step"));
        }
        let (text, own) = (
            step.text.take(),
            step.receipt
                .act
                .as_ref()
                .is_some_and(|act| own_acts.contains(act)),
        );
        let reads_as_secret = match &text {
            Some(_) if step.target_secret || step.secret_typed => true,
            Some(text) => {
                let field = Row {
                    target: String::new(),
                    locator: step.target_locator.clone().unwrap_or_default(),
                    role: step.target_role.clone().unwrap_or_default(),
                    name: step.receipt.target_name.clone().unwrap_or_default(),
                    value: None,
                    states: Vec::new(),
                    depth: 0,
                    href: None,
                    level: None,
                    datetimes: Vec::new(),
                    unavailable: Vec::new(),
                    secret: None,
                    quote: None,
                    item_id: None,
                    item_from: None,
                };
                masked(text)
                    || typed_secret_kind(&field, text)
                        .map_err(|_| too_large("a typed text of a recorded step"))?
                        .is_some()
            }
            None => false,
        };
        step.secret_typed = step.secret_typed || step.target_secret || reads_as_secret;
        if !own {
            step.withheld = text.is_some() | step.option.take().is_some();
        } else if !step.secret_typed {
            step.text = text;
        }
    }
    done(
        &Recorded {
            trail: serde_json::to_vec(&trail).expect("plain data"),
        },
        Batch::new(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pay press's check of the quote: no quote, no press; a quote above what the Gate holds, no press; else
    /// the driver is handed the held amount in the quote's currency.
    #[test]
    fn a_pay_press_is_handed_the_held_amount_only_for_a_frozen_quote_that_asks_for_no_more() {
        let quote = |amount| {
            Some(RowQuote {
                amount,
                currency: "EUR".into(),
            })
        };
        assert_eq!(
            held_for(None, 1_999).unwrap_err().word,
            words::QUOTE_NOT_READ
        );
        assert_eq!(
            held_for(quote(2_000), 1_999).unwrap_err().word,
            words::QUOTE_DIFFERS
        );
        assert_eq!(
            held_for(quote(1_999), 1_999),
            Ok(RowQuote {
                amount: 1_999,
                currency: "EUR".into()
            })
        );
        assert_eq!(
            held_for(quote(1_500), 1_999),
            Ok(RowQuote {
                amount: 1_999,
                currency: "EUR".into()
            })
        );
        let fields = |pairs: &[(&str, &str)]| {
            pairs
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect::<BTreeMap<_, _>>()
        };
        assert_eq!(
            frozen_quote(&fields(&[
                ("quote_amount", "1999"),
                ("quote_currency", "EUR")
            ])),
            quote(1_999)
        );
        assert_eq!(
            frozen_quote(&fields(&[("quote_amount", "1999")])),
            None,
            "a quote with no currency is no quote"
        );
        assert_eq!(
            frozen_quote(&fields(&[
                ("quote_amount", "many"),
                ("quote_currency", "EUR")
            ])),
            None
        );
    }

    #[test]
    fn a_marked_fields_value_passes_only_as_one_of_the_marks_own_forms() {
        let marked = |kind, handle: Option<&str>| RowSecret {
            kind,
            handle: handle.map(str::to_string),
            note: None,
        };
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
            (
                "stand-in-password-0001",
                &marked(SecretKind::Password, None),
                false,
            ),
        ] {
            assert_eq!(shows_only_its_mark(text, secret), passes, "{text:?}");
        }
    }

    // Guards against a marked secret reaching the observing agent in readable form.
    #[test]
    fn a_marked_secret_field_never_shows_a_readable_value_while_masking_is_on() {
        let row = |value: &str| Row {
            target: "e4".into(),
            locator: "card field".into(),
            role: "textbox".into(),
            name: "Card number".into(),
            value: Some(value.into()),
            states: Vec::new(),
            depth: 0,
            href: None,
            level: None,
            datetimes: Vec::new(),
            unavailable: Vec::new(),
            secret: Some(RowSecret {
                kind: SecretKind::Card,
                handle: Some("sc2".into()),
                note: None,
            }),
            quote: None,
            item_id: None,
            item_from: None,
        };
        let page = PageKnown {
            address: "https://example.org/",
            origin: None,
            signed_in: false,
            unlisted_asks: true,
            listed: BTreeMap::new(),
        };
        let mut masked_here = 0;
        let shown_row =
            shown(row("4111111111111111"), &page, true, &mut masked_here).expect("a row shown");
        assert_eq!(
            shown_row.value.as_deref(),
            Some(SECRET_MARK),
            "the readable number is masked"
        );
        assert_eq!(masked_here, 1);
        let mut masked_here = 0;
        let already =
            shown(row("[secret sc2]"), &page, true, &mut masked_here).expect("a row shown");
        assert_eq!(
            already.value.as_deref(),
            Some("[secret sc2]"),
            "the mark's own form passes"
        );
        assert_eq!(masked_here, 0);
    }
}

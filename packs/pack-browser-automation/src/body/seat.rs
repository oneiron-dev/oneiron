//! The seat (one guest for one run), the takeover, the site actions and the read of a seat's steps.
//!
//! PORT of the old `crates/oneiron-browser/src/session/lifecycle.rs` (who has the browser: `take_over`,
//! `hand_back`, `agent_has`) and of `crates/oneiron/src/inbox/takeover_ask.rs` (the ask). Not carried: the seat's
//! lock and lease (the run's claim), the start of the guest (the runner's port), the notification rows (the ask
//! is to be an item of the pack `vault-views`; today its reason is a record of the run).

use super::{
    BrowserBody, agent_has, done, is_human, not_held_by_another, seat_key, seat_row, source_of,
    step_state_prefix, write_context,
};
use crate::declaration::defaults::{ENGINE_FULL, ENGINE_LIGHT};
use crate::effect_class::EFFECT_CLASSES;
use crate::forms::views::ActivityAddArgs;
use crate::forms::{
    AskToShow, OfferArgs, OpenArgs, ReleaseArgs, SeatHolder, SeatRef, SeatRow, SeatSeen,
    SiteAction, SiteActionPut, StepSeen, StepStateRow, Steps,
};
use crate::page_origin::origin_of;
use crate::press::strictness;
use crate::{keys, kinds, purposes, verbs, views, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{
    Filter, NewRecord, RecordBody, RecordId, Seen, TABLE_RECORD, record_key,
};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall, WorkTry};
use std::collections::BTreeMap;

/// The longest line of a takeover's reason: the bound of an activity item's line.
pub const REASON_BYTES_AT_MOST: usize = 16_384;
/// The ceiling of the site actions one classing reads, of every origin. It is set high: it keeps the process
/// alive and is no policy. A read that meets it REFUSES; it never classes from a part of the list.
pub const SITE_ACTIONS_READ_AT_MOST: usize = 4_096;

fn seen(view: &dyn View, seat: Id, row: &SeatRow) -> SeatSeen {
    let steps = view
        .scan(&kinds::TABLE_STEP_STATE, &step_state_prefix(seat))
        .len() as u64;
    // No guest is started here, so no seat is promised a fresh one (`SeatSeen::guest_fresh`).
    SeatSeen {
        seat,
        state: row.state.clone(),
        holder: row.holder,
        engine: row.engine.clone(),
        steps,
        guest_fresh: false,
    }
}

/// The seat's row, written from its run's opening step: its readers are the run's readers (the kind's reader
/// rule), and an erase of the run takes it. `batch`: what the act has so far, the run's own put in it at an open.
pub(super) fn put_seat(
    body: &BrowserBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    seat: Id,
    place: Place,
    expected: Expected,
    row: &SeatRow,
    batch: &Batch,
) -> Result<Batch, Refusal> {
    let key = seat_key(seat);
    let draft = Draft::in_form(key.clone(), kinds::SEAT, place, row)
        .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the seat's row does not encode"))?;
    Ok(core
        .memory()
        .put_table_row_in_batch(
            view,
            body.kind(&kinds::SEAT),
            &write_context(cx, core),
            draft,
            &[record_key(RecordId(seat))],
            batch,
        )?
        .expect(key, expected))
}

/// The seat's row written again as the caller's act read it, and the seat as it stands now.
fn settled(
    body: &BrowserBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    seat: Id,
    stored: &Row,
    row: &SeatRow,
    word: Name,
) -> Result<Answer, Refusal> {
    let batch = put_seat(
        body,
        cx,
        view,
        core,
        seat,
        stored.place,
        Expected::Version(stored.version()),
        row,
        &Batch::new(),
    )?;
    Ok(done(&seen(view, seat, row), batch)?.ending_in(word))
}

/// The fingerprint a seat keeps of an origin a person signed in to.
pub(super) fn origin_mark(origin: &str) -> Id {
    Id::of(purposes::ORIGIN, &[origin.as_bytes()])
}

/// `browser.open`: one seat for one run. Its first step is the run: a record every later row hangs on.
pub(super) fn open(
    body: &BrowserBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: OpenArgs,
) -> Result<Answer, Refusal> {
    let first = body.setting(cx, &keys::ENGINE_FIRST).as_name().cloned();
    let engine = args
        .engine
        .or(first)
        .filter(|engine| [ENGINE_LIGHT, ENGINE_FULL].contains(&engine.as_str()));
    let engine = engine.ok_or_else(|| {
        Refusal::new(
            words::INPUT_UNREADABLE,
            "a browser seat starts on the engine `light` or `full`",
        )
    })?;
    let fields = BTreeMap::from([
        ("verb".to_string(), verbs::OPEN.as_str().to_string()),
        ("engine".to_string(), engine.as_str().to_string()),
    ]);
    let writer = write_context(cx, core);
    let run = NewRecord {
        place: cx.place,
        text: "a browser seat was opened".into(),
        fields,
        source: source_of(&writer, false),
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: cx.act.to_stored().to_vec(),
    };
    let (RecordId(seat), batch) =
        core.memory()
            .put_record(view, body.kind(&kinds::STEP), &writer, run)?;
    let for_whom = (cx.for_whom.id != cx.actor.id).then_some(cx.for_whom.id);
    let row = SeatRow {
        engine,
        holder: SeatHolder::Agent,
        state: words::OPENED,
        opener: cx.actor.id,
        for_whom,
        opened_at: cx.at,
        asked_at: None,
        taken_at: None,
        signed_in: Vec::new(),
        handed_back_at: None,
    };
    let seat_put = put_seat(
        body,
        cx,
        view,
        core,
        seat,
        cx.place,
        Expected::Absent,
        &row,
        &batch,
    )?;
    Ok(done(&seen(view, seat, &row), batch.and(seat_put))?.ending_in(words::OPENED))
}

/// `browser.seat.read`: the seat as it stands, for a caller of its run.
pub(super) fn read(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: SeatRef,
) -> Result<Answer, Refusal> {
    let (_, row) = seat_row(cx, view, core, args.seat)?;
    // A person of the run reads how the seat stands at any time; an agent's call is refused while a person holds it.
    if !is_human(cx, core) {
        not_held_by_another(cx, &row)?;
    }
    done(&seen(view, args.seat, &row), Batch::new())
}

/// `browser.close`: the seat ends, and its sign-ins with it. While a person is awaited or holds the guest only
/// that person ends it (the host's cancel, the old `abandon_takeover`, is the driver's host's). Closing an ended
/// seat changes nothing.
pub(super) fn close(
    body: &BrowserBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: SeatRef,
) -> Result<Answer, Refusal> {
    let (stored, mut row) = seat_row(cx, view, core, args.seat)?;
    not_held_by_another(cx, &row)?;
    if row.holder == SeatHolder::Nobody {
        return done(&seen(view, args.seat, &row), Batch::new());
    }
    (row.state, row.holder, row.asked_at, row.taken_at) =
        (words::ENDED, SeatHolder::Nobody, None, None);
    row.signed_in.clear();
    settled(body, cx, view, core, args.seat, &stored, &row, words::ENDED)
}

/// `browser.takeover.offer`: the agent asks a person to take the guest. One ask that names the run and the
/// agent's reason: the reason is kept as a record written from the run, so an erase of the run takes it, and the
/// seat's row holds no word of it.
pub(super) fn offer(
    body: &BrowserBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: OfferArgs,
) -> Result<Answer, Refusal> {
    let (stored, mut row) = seat_row(cx, view, core, args.seat)?;
    if row.holder != SeatHolder::Agent {
        return Err(agent_has(cx, &row).err().unwrap_or_else(|| {
            Refusal::new(words::HELD_BY_PERSON, "a person has the browser (held)")
        }));
    }
    if args.reason.len() > REASON_BYTES_AT_MOST {
        return Err(Refusal::new(
            words::TOO_LARGE,
            format!("the reason of a takeover is one line of at most {REASON_BYTES_AT_MOST} bytes"),
        ));
    }
    let fields = BTreeMap::from([(
        "verb".to_string(),
        verbs::TAKEOVER_OFFER.as_str().to_string(),
    )]);
    // The reason is the caller's own words: a person's are stated, an agent's are generated, a pack's own work's
    // are a tool's output.
    let writer = write_context(cx, core);
    let reason = NewRecord {
        place: stored.place,
        text: args.reason,
        fields,
        source: source_of(&writer, true),
        level: level::PRIVATE,
        written_from: vec![record_key(RecordId(args.seat))],
        origin: cx.act.to_stored().to_vec(),
    };
    let (RecordId(reason), batch) =
        core.memory()
            .put_record(view, body.kind(&kinds::STEP), &writer, reason)?;
    (row.state, row.holder, row.asked_at) = (words::NEEDS_PERSON, SeatHolder::Awaited, Some(cx.at));
    // The ask is shown to the Owners by a piece of the pack's own work: the same seat and moment is one piece.
    let show = AskToShow {
        seat: args.seat,
        reason,
        asked_at: cx.at,
        concerns: core.owners().unwrap_or_default(),
    };
    let piece = [&args.seat.to_stored()[..], &cx.at.0.to_be_bytes()].concat();
    let seat_put = put_seat(
        body,
        cx,
        view,
        core,
        args.seat,
        stored.place,
        Expected::Version(stored.version()),
        &row,
        &Batch::new(),
    )?;
    let answer = done(&seen(view, args.seat, &row), batch.and(seat_put))?;
    Ok(answer
        .enqueuing(verbs::TAKEOVER_ASK, &piece, super::encode(&show))
        .ending_in(words::NEEDS_PERSON))
}

/// `browser.takeover.ask`, the entry of the pack's one kind of work: one item of the activity that names the run
/// and the agent's reason, for each Owner. The item is about the run's opening step, so an erase of the run takes
/// it. The ask's identity is the seat and the moment it was asked (old: the guest, the run and that moment):
/// showing it again finds the same item.
// NAMES[vault-views]: `views.activity.add`.
pub(super) fn show_ask(
    view: &dyn View,
    core: &dyn CoreCalls,
    input: &[u8],
) -> Result<Answer, Refusal> {
    let unreadable = || {
        Refusal::new(
            words::INPUT_UNREADABLE,
            "the piece of work does not read as an ask to show",
        )
    };
    let show: AskToShow =
        postcard::from_bytes(&WorkTry::read(input)?.bytes).map_err(|_| unreadable())?;
    // The ask is shown only while it stands (the old ask was closed for every owner once it was answered): a seat
    // that was taken, handed back or ended since, or asked again at another moment, is shown to nobody for this ask.
    let stands = view
        .get(&seat_key(show.seat))
        .and_then(|row| row.read_in_form::<SeatRow>().ok())
        .is_some_and(|seat| {
            seat.holder == SeatHolder::Awaited && seat.asked_at == Some(show.asked_at)
        });
    // The piece of a FLAGGED STEP names the step's record: it is shown while the step waits flagged, with the
    // step's id and the word of why, and to nobody once an Owner closed it.
    let flagged = flagged_steps(view, show.seat)
        .into_iter()
        .find_map(|(_, _, state)| state.flagged.filter(|_| state.step == show.reason));
    if !stands && flagged.is_none() {
        return Ok(Answer::default());
    }
    // A reason that is gone (its run was erased) is shown to nobody.
    let Some(reason) = core
        .memory()
        .read_row(view, &record_key(RecordId(show.reason)))
        .and_then(|row| row.read::<RecordBody>())
    else {
        return Ok(Answer::default());
    };
    let (what, event, line) = match flagged {
        Some(word) => (
            views::WHAT_STEP_FLAGGED,
            Id::of(
                purposes::STEP_FLAGGED,
                &[&show.seat.to_stored(), &show.reason.to_stored()],
            ),
            format!("step {}: {}", show.reason.to_hex(), word.as_str()),
        ),
        None => (
            views::WHAT_TAKEOVER_ASKED,
            Id::of(
                purposes::TAKEOVER_ASK,
                &[&show.seat.to_stored(), &show.asked_at.0.to_be_bytes()],
            ),
            reason.text,
        ),
    };
    let add = ActivityAddArgs {
        about: record_key(RecordId(show.seat)),
        what,
        event,
        line,
        concerns: show.concerns,
    };
    let frame = ActInput {
        args: super::encode(&add),
        ..ActInput::default()
    };
    match core.call_verb(&views::ACTIVITY_ADD, &super::encode(&frame)) {
        InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(Answer::default()),
        InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
        InnerCall::Refused(refusal) => Err(refusal),
    }
}

/// The steps of a seat that wait flagged for the Owner: flagged, and not closed.
fn flagged_steps(view: &dyn View, seat: Id) -> Vec<(Vec<u8>, Row, StepStateRow)> {
    let waits = |(key, stored): (Vec<u8>, Row)| {
        let state = stored
            .read_in_form::<StepStateRow>()
            .ok()
            .filter(|state| state.flagged.is_some() && state.settled_at.is_none())?;
        Some((key, stored, state))
    };
    view.scan(&kinds::TABLE_STEP_STATE, &step_state_prefix(seat))
        .into_iter()
        .filter_map(waits)
        .collect()
}

/// Flagged steps of `seat` that this human hand-back may close as not known, seen: only when steps wait flagged,
/// the call is direct (not from another body), and this verb's Owner-access opening stands.
fn settleable_flagged_steps(
    view: &dyn View,
    core: &dyn CoreCalls,
    seat: Id,
) -> Vec<(Vec<u8>, Row, StepStateRow)> {
    let waiting = flagged_steps(view, seat);
    if !waiting.is_empty() && !core.called_by_a_body() && core.owner_access().is_open() {
        waiting
    } else {
        Vec::new()
    }
}

/// The person who calls; an agent of the vault, a machine and a pack are none.
fn a_person(cx: &ActContext, core: &dyn CoreCalls) -> Result<Id, Refusal> {
    is_human(cx, core).then_some(cx.actor.id).ok_or_else(|| {
        Refusal::new(
            words::PERSON_ONLY,
            "a person takes a browser and hands it back",
        )
    })
}

/// `browser.takeover.take` (the old `take_over`): a person takes the guest, asked or not. Taking it again is no
/// change; a guest another person holds is refused.
pub(super) fn take(
    body: &BrowserBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: SeatRef,
) -> Result<Answer, Refusal> {
    let by = a_person(cx, core)?;
    let (stored, mut row) = seat_row(cx, view, core, args.seat)?;
    match row.holder {
        SeatHolder::Agent | SeatHolder::Awaited => {}
        SeatHolder::Person(holder) if holder == by => {
            return done(&seen(view, args.seat, &row), Batch::new());
        }
        SeatHolder::Person(_) => {
            return Err(Refusal::new(
                words::HELD_BY_PERSON,
                "another person has the browser (held)",
            ));
        }
        SeatHolder::Nobody => {
            return Err(Refusal::new(
                words::SEAT_ENDED,
                "the browser seat has ended",
            ));
        }
    }
    (row.state, row.holder, row.taken_at) =
        (words::TAKEN_OVER, SeatHolder::Person(by), Some(cx.at));
    settled(
        body,
        cx,
        view,
        core,
        args.seat,
        &stored,
        &row,
        words::TAKEN_OVER,
    )
}

/// `browser.takeover.release` (the old `hand_back`): the person hands the guest back, from holding it or from an
/// ask they never took. It says what kind of thing was done (a sign-in at an origin), never what was typed.
pub(super) fn release(
    body: &BrowserBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: ReleaseArgs,
) -> Result<Answer, Refusal> {
    let by = a_person(cx, core)?;
    let (stored, mut row) = seat_row(cx, view, core, args.seat)?;
    match row.holder {
        SeatHolder::Person(holder) if holder == by => {}
        SeatHolder::Awaited => {}
        SeatHolder::Person(_) => {
            return Err(Refusal::new(
                words::HELD_BY_PERSON,
                "another person has the browser (held)",
            ));
        }
        SeatHolder::Agent => {
            return Err(Refusal::new(
                words::AGENT_HAS_IT,
                "the agent has the browser",
            ));
        }
        SeatHolder::Nobody => {
            return Err(Refusal::new(
                words::SEAT_ENDED,
                "the browser seat has ended",
            ));
        }
    }
    if let Some(address) = &args.signed_in {
        let origin = origin_of(address).ok().flatten().ok_or_else(|| {
            Refusal::new(
                words::INPUT_UNREADABLE,
                "the origin signed in to reads as scheme://host:port",
            )
        })?;
        let mark = origin_mark(&origin);
        if !row.signed_in.contains(&mark) {
            row.signed_in.push(mark);
        }
    }
    // What was prepared before a person had the guest is not pressed afterwards (the old reset of observations on
    // the hand-back, FIX 7409): the moment is kept for a press to compare with.
    let mut batch = Batch::new();
    if matches!(row.holder, SeatHolder::Person(_)) {
        row.handed_back_at = Some(cx.at);
        // AN OWNER WHO HAD THE GUEST HAS SEEN THE PAGE: each step of the seat that waits flagged is closed as not
        // known, seen (`browser.unknown_seen`). It waits for no answer and is never sent again; its flag stays.
        for (key, stored, mut state) in settleable_flagged_steps(view, core, args.seat) {
            (state.state, state.sent_under, state.settled_at) =
                (words::UNKNOWN_SEEN, None, Some(cx.at));
            let key = core_pack_api::rows::store::RowKey::new(kinds::TABLE_STEP_STATE, key);
            let draft = Draft::in_form(key.clone(), kinds::STEP_STATE, stored.place, &state)
                .map_err(|_| {
                    Refusal::new(words::INPUT_UNREADABLE, "the step's state does not encode")
                })?;
            let put = core.memory().put_table_row_in_batch(
                view,
                body.kind(&kinds::STEP_STATE),
                &write_context(cx, core),
                draft,
                &[record_key(RecordId(state.step))],
                &batch,
            )?;
            batch = batch.and(put.expect(key, Expected::Version(stored.version())));
        }
    }
    (row.state, row.holder, row.asked_at, row.taken_at) =
        (words::OPENED, SeatHolder::Agent, None, None);
    let seat_put = put_seat(
        body,
        cx,
        view,
        core,
        args.seat,
        stored.place,
        Expected::Version(stored.version()),
        &row,
        &batch,
    )?;
    Ok(done(&seen(view, args.seat, &row), batch.and(seat_put))?.ending_in(words::RELEASED))
}

/// The words of a control's name, lower case, joined by one space: how a listed control is compared.
pub(super) fn control_words(name: &str) -> String {
    name.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

/// `browser.site_action.put`: a known control of one site and its class. Of the rows for an origin and a control
/// the strictest counts, and only an Owner's own listing lowers a class ([`listing`]): the row says when an Owner
/// decided it (the Owner's own call, not a body's call with an input that body chose).
pub(super) fn site_action_put(
    body: &BrowserBody,
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: SiteAction,
) -> Result<Answer, Refusal> {
    let unreadable = |why: &str| Refusal::new(words::INPUT_UNREADABLE, why.to_string());
    let origin = origin_of(&args.origin)
        .ok()
        .flatten()
        .ok_or_else(|| unreadable("the origin of a site action reads as scheme://host:port"))?;
    let control = control_words(&args.control);
    if control.is_empty() || args.control.len() > crate::effect_class::CONTROL_NAME_BYTES_CEILING {
        return Err(unreadable(
            "a site action names its control by the words a row shows",
        ));
    }
    let class = args.class.as_ref().map(Name::as_str).unwrap_or_default();
    if args.class.is_some() && !EFFECT_CLASSES.contains(&class) {
        return Err(unreadable(
            "the class of a site action is one of the five classes of a click, or none",
        ));
    }
    let mut fields = BTreeMap::from([
        ("origin".to_string(), origin.clone()),
        ("control".to_string(), control.clone()),
        ("class".to_string(), class.to_string()),
    ]);
    if !core.called_by_a_body() && core.owner_access().is_open() {
        fields.insert(LISTED_BY.to_string(), BY_OWNER.to_string());
    }
    let writer = write_context(cx, core);
    let new = NewRecord {
        place: cx.place,
        text: format!("{control} at {origin}"),
        fields,
        source: source_of(&writer, true),
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: cx.act.to_stored().to_vec(),
    };
    let (RecordId(action), batch) =
        core.memory()
            .put_record(view, body.kind(&kinds::SITE_ACTION), &writer, new)?;
    done(&SiteActionPut { action }, batch)
}

/// The field of a site action that says an Owner decided the listing, and its one value.
const LISTED_BY: &str = "by";
const BY_OWNER: &str = "owner";

/// One site action as it was read: where and when it was listed, whether an Owner decided it, its origin, its
/// control's words and its class. `None`: a row that does not read as a site action.
type Listed = Option<(Place, Moment, bool, String, String, String)>;

/// The site actions of `origin` that apply at `place`: for each control its words, then its class (`None`: of no
/// class). THE STRICTEST APPLICABLE LISTING STANDS, AND ONLY AN OWNER'S LISTING LOWERS A CLASS: the rows are taken
/// oldest first; an Owner's listing stands in place of all that was listed before it; anybody else's listing
/// raises a control's class and never lowers it, and their listing "of no class" says nothing. Rows of one moment
/// are taken the Owner's first and the weaker class first: the same rows give the same list.
/// A listing applies where it was made and inside that place: it is read AT the
/// call's place and at EVERY PLACE ABOVE it, and one made deeper does not reach up (it could say "of no class"
/// for a place its writer has no say over). FAIL CLOSED: the listing sets a control's class, so a list that is not
/// whole refuses (`browser.listing_not_whole`): more rows than the ceiling, or a row that does not read. It never
/// ends in the weaker class.
fn listing(
    read: Vec<Listed>,
    place: &Place,
    origin: &str,
) -> Result<BTreeMap<String, Option<String>>, Refusal> {
    let not_whole = |why: String| {
        Refusal::new(
            words::LISTING_NOT_WHOLE,
            format!(
                "the site actions listed here cannot be read whole ({why}): the class of a control is not known, and nothing is clicked or pressed"
            ),
        )
    };
    if read.len() > SITE_ACTIONS_READ_AT_MOST {
        return Err(not_whole(format!(
            "more than the ceiling of {SITE_ACTIONS_READ_AT_MOST} rows"
        )));
    }
    let mut rows = Vec::new();
    for listed in read {
        let (at, when, by_owner, of, control, class) =
            listed.ok_or_else(|| not_whole("a row does not read as a site action".into()))?;
        if of == origin && place.is_inside(&at) {
            rows.push((when, !by_owner, strictness(&class), control, class));
        }
    }
    rows.sort();
    let mut standing: BTreeMap<String, Option<String>> = BTreeMap::new();
    for (_, by_another, strict, control, class) in rows {
        let raises = strict
            > standing
                .get(&control)
                .map_or(0, |class| class.as_deref().map_or(0, strictness));
        if !by_another || raises {
            standing.insert(control, (!class.is_empty()).then_some(class));
        }
    }
    Ok(standing)
}

/// Whether a site action row is authoritative (may lower a control's class): the row carries the owner label AND
/// provenance holds via either a direct Owner writer stamp or the making receipt's Owner-access opening.
fn is_authoritative_listing(
    view: &dyn View,
    core: &dyn CoreCalls,
    owners: &[Id],
    seen: &Seen,
    label: Option<&str>,
) -> bool {
    label == Some(BY_OWNER)
        && (owners.contains(&seen.row.stamp.who)
            || core.version_made_by_owner_access(view, &seen.key, seen.row.version()))
}

/// The listed site actions of an origin that apply at the call's place ([`listing`]), of the rows the act's view
/// gives: every site action is read, with no cut to a place and one row past the ceiling, so a list that met the
/// ceiling is seen as such.
pub(super) fn listed_at(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    origin: &str,
) -> Result<BTreeMap<String, Option<String>>, Refusal> {
    let filter = Filter {
        kinds: vec![kinds::SITE_ACTION],
        ..Filter::default()
    };
    // An Owner's listing: the row says so AND the core's own stamp names an Owner as its writer. Where the core
    // tells of no Owners, no listing lowers.
    let owners = core.owners().unwrap_or_default();
    let read = core
        .memory()
        .read_rows(view, &TABLE_RECORD, &filter, SITE_ACTIONS_READ_AT_MOST + 1)
        .into_iter()
        .map(|seen| {
            let record = seen.row.read::<RecordBody>()?;
            let field = |name: &str| record.fields.get(name).cloned();
            let by_owner =
                is_authoritative_listing(view, core, &owners, &seen, field(LISTED_BY).as_deref());
            Some((
                seen.row.place,
                seen.row.stamp.when,
                by_owner,
                field("origin")?,
                field("control")?,
                field("class")?,
            ))
        });
    listing(read.collect(), &cx.place, origin)
}

/// `browser.step.list`: the steps of a seat, oldest first, each with its state and what set its press, for a
/// caller of its run. While a person is awaited or holds the guest the trail is read by that person alone.
pub(super) fn step_list(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: SeatRef,
) -> Result<Answer, Refusal> {
    let (_, seat) = seat_row(cx, view, core, args.seat)?;
    not_held_by_another(cx, &seat)?;
    let prefix = step_state_prefix(args.seat);
    let steps = view
        .scan(&kinds::TABLE_STEP_STATE, &prefix)
        .into_iter()
        .filter_map(|(key, stored)| {
            let state = stored.read_in_form::<StepStateRow>().ok()?;
            let sequence = u64::from_be_bytes(key.get(prefix.len()..)?.try_into().ok()?);
            let record = core
                .memory()
                .read_row(view, &record_key(RecordId(state.step)))?
                .read::<RecordBody>()?;
            let field = |name: &str| {
                record
                    .fields
                    .get(name)
                    .filter(|value| !value.is_empty())
                    .cloned()
            };
            let name = |name: &str| field(name).and_then(|value| Name::parse(&value).ok());
            Some(StepSeen {
                step: state.step,
                sequence,
                verb: name("verb")?,
                class: name("class"),
                origin: field("origin"),
                control: field("control"),
                state: state.state,
                picture: state.picture,
                at: state.at,
                quote: super::page::frozen_quote(&record.fields),
                picture_not_kept: state.picture_not_kept,
                counterparty: field("counterparty"),
                flagged: state.flagged,
            })
        });
    done(
        &Steps {
            steps: steps.collect(),
        },
        Batch::new(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::rows::scope::Axis;

    const ORIGIN: &str = "https://shop.example";

    /// The listing that sets a control's class: read at the place and every place above it, the strictest
    /// standing and lowered by an Owner's own listing alone, and refused whenever it is not whole.
    #[test]
    fn a_listing_applies_at_its_place_and_inside_it_never_above_and_a_list_that_is_not_whole_refuses()
     {
        let id = |name: &str| Id::of(Purpose::new("browser.listing_test"), &[name.as_bytes()]);
        let world = Place::whole_world(id("a world"));
        let project = Place {
            project: Axis::One(id("a project")),
            ..world
        };
        let by = |by_owner: bool, at: Place, when: u64, control: &str, class: &str| {
            Some((
                at,
                Moment(when),
                by_owner,
                ORIGIN.to_string(),
                control.to_string(),
                class.to_string(),
            ))
        };
        let listed =
            |at: Place, when: u64, control: &str, class: &str| by(true, at, when, control, class);
        let read = vec![
            listed(world, 1, "help", "browser.destructive"),
            listed(project, 2, "save", ""),
            listed(world, 3, "next", "browser.send"),
            listed(world, 4, "next", "browser.pay"),
        ];
        // In the project: what was listed above it and in it, the newest for each control.
        let in_project = listing(read.clone(), &project, ORIGIN).expect("whole");
        assert_eq!(
            in_project.get("help"),
            Some(&Some("browser.destructive".to_string())),
            "a listing made above applies"
        );
        assert_eq!(
            (in_project.get("save"), in_project.get("next")),
            (Some(&None), Some(&Some("browser.pay".to_string())))
        );
        // At the world: the project's own listing does not reach up.
        assert_eq!(
            listing(read.clone(), &world, ORIGIN)
                .expect("whole")
                .get("save"),
            None
        );
        // Another origin's listings say nothing here.
        assert!(
            listing(read.clone(), &world, "https://other.example")
                .expect("whole")
                .is_empty()
        );
        // The strictest stands and only an Owner lowers: a member's "none" and a member's weaker class after the
        // Owner's pay change nothing, in the place and deeper; a member's stricter class raises; the Owner's own
        // later listing lowers; rows of one moment give one list whatever their order.
        let class_of = |rows: Vec<Listed>, at: &Place| {
            listing(rows, at, ORIGIN).expect("whole").get("go").cloned()
        };
        let pay = Some(Some("browser.pay".to_string()));
        let lowered = vec![
            by(true, world, 1, "go", "browser.pay"),
            by(false, world, 2, "go", ""),
            by(false, project, 3, "go", "browser.send"),
        ];
        assert_eq!(
            (
                class_of(lowered.clone(), &world),
                class_of(lowered.clone(), &project)
            ),
            (pay.clone(), pay.clone())
        );
        assert_eq!(
            class_of(vec![by(false, world, 1, "go", "")], &world),
            None,
            "a member's listing of no class says nothing"
        );
        assert_eq!(
            class_of(
                vec![
                    by(true, world, 1, "go", "browser.send"),
                    by(false, world, 2, "go", "browser.pay")
                ],
                &world
            ),
            pay.clone(),
            "a member's listing raises"
        );
        let by_the_owner = [lowered.clone(), vec![by(true, project, 4, "go", "")]].concat();
        assert_eq!(
            (
                class_of(by_the_owner.clone(), &project),
                class_of(by_the_owner, &world)
            ),
            (Some(None), pay.clone()),
            "the Owner's later listing lowers, where it applies"
        );
        let of_one_moment = vec![
            by(false, world, 5, "go", "browser.send"),
            by(true, world, 5, "go", ""),
            by(true, world, 5, "go", "browser.publish"),
        ];
        let reversed: Vec<Listed> = of_one_moment.iter().rev().cloned().collect();
        assert_eq!(
            (class_of(of_one_moment, &world), class_of(reversed, &world)),
            (
                Some(Some("browser.publish".to_string())),
                Some(Some("browser.publish".to_string()))
            )
        );
        // Not whole: a row that does not read, and a list past the ceiling. Both refuse; neither classes.
        let mut with_a_bad_row = read.clone();
        with_a_bad_row.push(None);
        assert_eq!(
            listing(with_a_bad_row, &world, ORIGIN).unwrap_err().word,
            words::LISTING_NOT_WHOLE
        );
        let past_the_ceiling = vec![listed(world, 1, "help", ""); SITE_ACTIONS_READ_AT_MOST + 1];
        let refusal = listing(past_the_ceiling, &world, "https://other.example").unwrap_err();
        assert!(
            refusal.word == words::LISTING_NOT_WHOLE && refusal.why.contains("4096"),
            "the refusal names the ceiling: {}",
            refusal.why
        );
        assert!(
            listing(
                vec![listed(world, 1, "help", ""); SITE_ACTIONS_READ_AT_MOST],
                &world,
                ORIGIN
            )
            .is_ok(),
            "a list at the ceiling is whole"
        );
    }
}

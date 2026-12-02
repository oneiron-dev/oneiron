//! The tests' filler of the port `calendar.wire`: a small pack that stands where a connector pack will.
//!
//! It answers the port's forms as a CalDAV collection is listed and read: a listing is the hrefs of the
//! collection with their ETags and is a whole view when no cursor is given; a fetch is the calendar text of the
//! named hrefs, one VCALENDAR for each UID; a login the service refuses (a 401) ends `LoginRefused` and names no
//! resource. It speaks no HTTP: what the far calendar holds is a row of its own that a test sets. A connector
//! pack declares its own requests and its login; this stand-in has neither.
//!
//! A collection under `/sync/` keeps sync tokens, as the old CalDAV wire read them (old `calendar_host/caldav.rs`,
//! the `sync-collection` report): its listing names a token; asked with a token it lists what changed since and
//! what is gone, and a token it does not know (here: one older than its last two states) ends `Changed`. Any other
//! collection is listed whole, with no token. A put that lands moves the collection's sync state on, as a set does.
//!
//! A put and a look-up answer as the old CalDAV wire read them (old `crates/oneiron-server/src/calendar_host/
//! caldav.rs`, `put_vevent` and `receipt`): a put that names no resource is sent with "only if none is there" to a
//! name the wire makes from the UID, and ends `Changed` (a 412) when the collection holds the UID already; a put
//! that names a resource carries the revision it was read at and ends `Changed` when the resource has another; a
//! put that lands answers its resource and NO revision (a service that keeps a text its own way sends no ETag
//! with the answer, RFC 4791 section 5.3.4), so what it holds is looked up. A look-up answers the resource that
//! holds the UID, with its ETag and its text, or none.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_calendar::forms::{WireEnd, WireFetch, WireFetched, WireList, WireListed, WireListing, WireLookUp, WireLookedUp, WirePut, WirePutAnswer, WireResource, names as form};
use pack_calendar::ports;
use serde::{Deserialize, Serialize};

pub const FILLER: Name = Name::new("caldavstandin");
pub const FAR: Name = Name::new("caldavstandin.far");
pub const SET: Name = Name::new("caldavstandin.set");
const LIST: Name = Name::new("caldavstandin.list");
const PUT: Name = Name::new("caldavstandin.put");
const LOOK_UP: Name = Name::new("caldavstandin.look_up");
/// How many puts the far calendar took: one row, a count.
pub const PUTS: Name = Name::new("caldavstandin.puts");
/// How many requests to put the far calendar was SENT, the ones it refused too: one row, a count.
pub const PUTS_SENT: Name = Name::new("caldavstandin.puts_sent");
/// A collection under this path takes a put and answers bytes that do not read as the port's form (a reply cut
/// short on its way back).
pub const GARBLED: &str = "/garbled/";
/// What the far calendar held after each set: the state a sync token names.
const HISTORY: Name = Name::new("caldavstandin.history");
/// Collections under this path keep sync tokens.
pub const SYNC: &str = "/sync/";
const FETCH: Name = Name::new("caldavstandin.fetch");
const ROWS: Name = Name::new("caldavstandin.rows");
const UNREADABLE: Name = Name::new("caldavstandin.unreadable");
const FORM_FAR: Name = Name::new("caldavstandin.form.far");
/// The collection the stand-in holds also when it is empty; any other is held while a resource sits under it.
pub const CALENDAR: &str = "/calendars/team-0001/";
/// Resources under this path are in no listing, and every fetch hands them over.
pub const UNLISTED: &str = "/unlisted/";

/// What the far calendar holds: each resource's href, ETag and calendar text; and whether it refuses the login.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Far {
    pub login_refused: bool,
    pub resources: Vec<(String, String, Vec<u8>)>,
}

impl Far {
    fn holds(&self, calendar: &str) -> bool {
        calendar == CALENDAR || calendar.starts_with(SYNC) || calendar.starts_with(GARBLED) || self.resources.iter().any(|(href, _, _)| href.starts_with(calendar))
    }
}

pub fn filler() -> (Declaration, Filler) {
    let mut d = Declaration::new(FILLER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(FAR, FAR, Shape::Table), KindDecl::new(PUTS, PUTS, Shape::Table), KindDecl::new(PUTS_SENT, PUTS_SENT, Shape::Table), KindDecl::new(HISTORY, HISTORY, Shape::Table)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    d.verbs = vec![
        VerbDecl::write(SET, FORM_FAR, FORM_FAR, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
        VerbDecl::read(LIST, form::WIRE_LIST, form::WIRE_LISTING).filling(ports::WIRE, ports::LIST),
        VerbDecl::read(FETCH, form::WIRE_FETCH, form::WIRE_FETCHED).filling(ports::WIRE, ports::FETCH),
        // A put changes what the far calendar holds and counts itself: a write, done once for each call of it.
        VerbDecl::write(PUT, form::WIRE_PUT, form::WIRE_PUT_ANSWER, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]).filling(ports::WIRE, ports::PUT),
        VerbDecl::read(LOOK_UP, form::WIRE_LOOK_UP, form::WIRE_LOOKED_UP).filling(ports::WIRE, ports::LOOK_UP),
    ];
    d.ports_filled = vec![ports::WIRE];
    d.grant_asked.powers = [LIST, FETCH, PUT, LOOK_UP].into_iter().collect();
    d.words.error_words = vec![UNREADABLE];
    (d.clone(), Filler(d))
}

pub struct Filler(Declaration);

fn far_key() -> RowKey {
    RowKey::new(FAR, b"far".to_vec())
}

fn history_key() -> RowKey {
    RowKey::new(HISTORY, b"history".to_vec())
}

fn puts_sent_key() -> RowKey {
    RowKey::new(PUTS_SENT, b"puts sent".to_vec())
}

fn puts_key() -> RowKey {
    RowKey::new(PUTS, b"puts".to_vec())
}

/// True when the calendar text holds an event of `uid`.
fn holds_uid(text: &[u8], uid: &str) -> bool {
    String::from_utf8_lossy(text).lines().any(|line| line.strip_prefix("UID:") == Some(uid))
}

impl CompiledBody for Filler {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, format!("the request of {name} does not read as its form"));
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        let answer = |output: Vec<u8>| Ok(Answer { output, ..Answer::default() });
        if name == &SET {
            let far: Far = postcard::from_bytes(&request).map_err(|_| unreadable())?;
            let mut history: Vec<Vec<(String, String)>> = view.get(&history_key()).and_then(|row| row.read()).unwrap_or_default();
            history.push(far.resources.iter().map(|(href, etag, _)| (href.clone(), etag.clone())).collect());
            return Ok(Answer { output: request, batch: Batch::new().put(Draft::of(far_key(), FAR, cx.place, &far)).put(Draft::of(history_key(), HISTORY, cx.place, &history)), ..Answer::default() });
        }
        let far = view.get(&far_key()).and_then(|row| row.read::<Far>()).unwrap_or_default();
        if name == &LIST {
            let asked: WireList = postcard::from_bytes(&request).map_err(|_| unreadable())?;
            // A collection lists its own members and no other's. A request for a collection the service does not
            // hold finds none there (a 404), so a pull that asks with the wrong calendar is seen.
            let listing = if !far.holds(&asked.calendar) {
                WireListing { end: WireEnd::NotThere, whole_view: false, resources: Vec::new(), gone: Vec::new(), cursor: None }
            } else if far.login_refused {
                WireListing { end: WireEnd::LoginRefused, whole_view: false, resources: Vec::new(), gone: Vec::new(), cursor: None }
            } else {
                let held: Vec<(String, String)> = far.resources.iter().filter(|(href, _, _)| href.starts_with(&asked.calendar)).map(|(href, etag, _)| (href.clone(), etag.clone())).collect();
                let all = |held: &[(String, String)]| held.iter().map(|(href, etag)| WireListed { resource: href.clone(), revision: etag.clone() }).collect();
                let history: Vec<Vec<(String, String)>> = view.get(&history_key()).and_then(|row| row.read()).unwrap_or_default();
                let token = format!("sync-token-{}", history.len());
                match (asked.calendar.starts_with(SYNC), &asked.cursor) {
                    // A collection with no sync tokens is listed whole, and names no token.
                    (false, _) => WireListing { end: WireEnd::Done, whole_view: true, resources: all(&held), gone: Vec::new(), cursor: None },
                    (true, None) => WireListing { end: WireEnd::Done, whole_view: true, resources: all(&held), gone: Vec::new(), cursor: Some(token) },
                    // A token names the state after one set; the service keeps the last two and knows no older one.
                    (true, Some(cursor)) => match cursor.strip_prefix("sync-token-").and_then(|number| number.parse::<usize>().ok()).filter(|number| history.len().saturating_sub(*number) <= 2).and_then(|number| history.get(number.wrapping_sub(1))) {
                        // A token the service does not know.
                        None => WireListing { end: WireEnd::Changed, whole_view: false, resources: Vec::new(), gone: Vec::new(), cursor: None },
                        Some(before) => {
                            let changed: Vec<(String, String)> = held.iter().filter(|resource| !before.contains(resource)).cloned().collect();
                            let gone = before.iter().filter(|(href, _)| href.starts_with(&asked.calendar) && !held.iter().any(|(still, _)| still == href)).map(|(href, _)| href.clone()).collect();
                            WireListing { end: WireEnd::Done, whole_view: false, resources: all(&changed), gone, cursor: Some(token) }
                        }
                    },
                }
            };
            return answer(postcard::to_allocvec(&listing).expect("plain data"));
        }
        if name == &LOOK_UP {
            let asked: WireLookUp = postcard::from_bytes(&request).map_err(|_| unreadable())?;
            let looked = if !far.holds(&asked.calendar) {
                WireLookedUp { end: WireEnd::NotThere, found: None }
            } else if far.login_refused {
                WireLookedUp { end: WireEnd::LoginRefused, found: None }
            } else {
                let found = far.resources.iter().find(|(href, _, text)| href.starts_with(&asked.calendar) && holds_uid(text, &asked.uid));
                WireLookedUp { end: WireEnd::Done, found: found.map(|(href, etag, text)| WireResource { resource: href.clone(), revision: etag.clone(), text: text.clone() }) }
            };
            return answer(postcard::to_allocvec(&looked).expect("plain data"));
        }
        if name == &PUT {
            let asked: WirePut = postcard::from_bytes(&request).map_err(|_| unreadable())?;
            // Every request to put is counted, before any condition is read: the refused ones too.
            let sent = view.get(&puts_sent_key()).and_then(|row| row.read::<u32>()).unwrap_or(0) + 1;
            let counted = || Batch::new().put(Draft::of(puts_sent_key(), PUTS_SENT, cx.place, &sent));
            let ended = |end: WireEnd| Ok(Answer { output: postcard::to_allocvec(&WirePutAnswer { end, resource: None, revision: None }).expect("plain data"), batch: counted(), ..Answer::default() });
            if !far.holds(&asked.calendar) {
                return ended(WireEnd::NotThere);
            }
            if far.login_refused {
                return ended(WireEnd::LoginRefused);
            }
            let puts = view.get(&puts_key()).and_then(|row| row.read::<u32>()).unwrap_or(0) + 1;
            let mut far = far;
            let href = match &asked.resource {
                // "Only if none is there": the collection holds the UID already.
                None if far.resources.iter().any(|(href, _, text)| href.starts_with(&asked.calendar) && holds_uid(text, &asked.uid)) => return ended(WireEnd::Changed),
                None => format!("{}{}.ics", asked.calendar, core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("caldavstandin.resource"), &[asked.uid.as_bytes()]).to_hex()),
                // "Only if unchanged": the resource has another revision than the one the text was read at.
                Some(href) if !far.resources.iter().any(|(held, etag, _)| held == href && Some(etag) == asked.unchanged_since.as_ref()) => return ended(WireEnd::Changed),
                Some(href) => href.clone(),
            };
            far.resources.retain(|(held, _, _)| held != &href);
            far.resources.push((href.clone(), format!("\"etag-after-put-{puts}\""), asked.text));
            // A put changes the collection: its sync state moves on, as it does after a set.
            let mut history: Vec<Vec<(String, String)>> = view.get(&history_key()).and_then(|row| row.read()).unwrap_or_default();
            history.push(far.resources.iter().map(|(href, etag, _)| (href.clone(), etag.clone())).collect());
            let batch = counted().put(Draft::of(far_key(), FAR, cx.place, &far)).put(Draft::of(puts_key(), PUTS, cx.place, &puts)).put(Draft::of(history_key(), HISTORY, cx.place, &history));
            // The service took the text; under `GARBLED` its reply does not read.
            let output = if asked.calendar.starts_with(GARBLED) { vec![0xff; 3] } else { postcard::to_allocvec(&WirePutAnswer { end: WireEnd::Done, resource: Some(href), revision: None }).expect("plain data") };
            return Ok(Answer { output, batch, ..Answer::default() });
        }
        let asked: WireFetch = postcard::from_bytes(&request).map_err(|_| unreadable())?;
        let fetched = if !far.holds(&asked.calendar) {
            WireFetched { end: WireEnd::NotThere, resources: Vec::new() }
        } else if far.login_refused {
            WireFetched { end: WireEnd::LoginRefused, resources: Vec::new() }
        } else {
            // A resource with no text is listed and not handed over (a fetch that came short); one under `UNLISTED`
            // is handed over though nobody asked for it. Both are what a connector may answer: a pull checks them.
            let resources = far.resources.iter().filter(|(href, _, text)| (asked.resources.contains(href) && href.starts_with(&asked.calendar) && !text.is_empty()) || href.starts_with(UNLISTED)).map(|(href, etag, text)| WireResource { resource: href.clone(), revision: etag.clone(), text: text.clone() }).collect();
            WireFetched { end: WireEnd::Done, resources }
        };
        answer(postcard::to_allocvec(&fetched).expect("plain data"))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

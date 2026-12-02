//! The tests' filler of the port `calendar.wire`: a small pack that stands where a connector pack will.
//!
//! It answers the port's forms as a CalDAV collection is listed and read: a listing is the hrefs of the
//! collection with their ETags and is a whole view when no cursor is given; a fetch is the calendar text of the
//! named hrefs, one VCALENDAR for each UID; a login the service refuses (a 401) ends `LoginRefused` and names no
//! resource. It speaks no HTTP: what the far calendar holds is a row of its own that a test sets. A connector
//! pack declares its own requests and its login; this stand-in has neither.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_calendar::forms::{WireEnd, WireFetch, WireFetched, WireList, WireListed, WireListing, WireResource, names as form};
use pack_calendar::ports;
use serde::{Deserialize, Serialize};

pub const FILLER: Name = Name::new("caldavstandin");
pub const FAR: Name = Name::new("caldavstandin.far");
pub const SET: Name = Name::new("caldavstandin.set");
const LIST: Name = Name::new("caldavstandin.list");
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
        calendar == CALENDAR || self.resources.iter().any(|(href, _, _)| href.starts_with(calendar))
    }
}

pub fn filler() -> (Declaration, Filler) {
    let mut d = Declaration::new(FILLER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(FAR, FAR, Shape::Table)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    d.verbs = vec![
        VerbDecl::write(SET, FORM_FAR, FORM_FAR, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
        VerbDecl::read(LIST, form::WIRE_LIST, form::WIRE_LISTING).filling(ports::WIRE, ports::LIST),
        VerbDecl::read(FETCH, form::WIRE_FETCH, form::WIRE_FETCHED).filling(ports::WIRE, ports::FETCH),
    ];
    d.ports_filled = vec![ports::WIRE];
    d.grant_asked.powers = [LIST, FETCH].into_iter().collect();
    d.words.error_words = vec![UNREADABLE];
    (d.clone(), Filler(d))
}

pub struct Filler(Declaration);

fn far_key() -> RowKey {
    RowKey::new(FAR, b"far".to_vec())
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
            return Ok(Answer { output: request, batch: Batch::new().put(Draft::of(far_key(), FAR, cx.place, &far)), ..Answer::default() });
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
                let resources = far.resources.iter().filter(|(href, _, _)| href.starts_with(&asked.calendar)).map(|(href, etag, _)| WireListed { resource: href.clone(), revision: etag.clone() }).collect();
                WireListing { end: WireEnd::Done, whole_view: asked.cursor.is_none(), resources, gone: Vec::new(), cursor: Some("sync-token-0001".into()) }
            };
            return answer(postcard::to_allocvec(&listing).expect("plain data"));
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

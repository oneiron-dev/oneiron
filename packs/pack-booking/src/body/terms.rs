//! The owner's terms: the event type, the page, publishing a page and taking it back.

use super::{BookingBody, Call, done, entity_key, page_event_types_ceiling, page_state_key, read_row, refused, row, token_digest, unreadable};
use crate::forms::{EventTypePut, EventTypeStored, PagePut, PageRef, PageStateRow, PageStored, PageTerms, Published};
use crate::{keys, kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, WriteContext, WriterClass};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::Batch;
use core_pack_api::Answer;

/// The longest key of an event type or a page, in bytes: a ceiling in code (the key is part of a row's origin).
const TERMS_KEY_CEILING: usize = 256;
/// The longest display name of a page, in bytes.
const DISPLAY_NAME_CEILING: usize = 1_024;

/// The label of what a person or an agent wrote as the terms: a person states them; an agent's or a machine's
/// writing claims no person (Memory refuses `UserStated` from an act no human made).
fn terms_source(written: &WriteContext) -> Source {
    match written.writer.class {
        WriterClass::Human => Source::UserStated,
        WriterClass::Agent => Source::Observed,
        _ => Source::ToolOutput,
    }
}

/// The origin of an event type's or a page's Entity: a fingerprint of what it is and the key its owner named it
/// by (as `calendar` makes an event's from its UID). Memory refuses an origin that holds the row's own words, so
/// the key never stands in the origin as text, and the label is a fixed word.
fn origin_of(what: &[u8], key: &str) -> Vec<u8> {
    Id::of(purposes::ORIGIN, &[what, key.as_bytes()]).to_stored().to_vec()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A fresh token: `prefix`, then 32 lowercase hex characters of the act's random bytes (the same on a run again).
pub(super) fn fresh_token(call: &Call, prefix: &str) -> Result<String, Refusal> {
    let random = call.core.act_random()?;
    Ok(format!("{prefix}{}", hex(&random[..16])))
}

impl BookingBody {
    /// `booking.event_type.put`: the terms, whole. One row holds every term (old `booking/config.rs` 57 to 168);
    /// the row's rules are checked in the old order before anything is written.
    pub(super) fn event_type_put(&self, call: &Call, args: EventTypePut) -> Result<Answer, Refusal> {
        let terms = args.terms;
        if terms.key.trim().is_empty() || terms.key.len() > TERMS_KEY_CEILING {
            return Err(Refusal::new(words::INVALID_EVENT_TYPE, "booking.event_type key must be 1 to 256 bytes"));
        }
        let max_lengths = usize::try_from(self.int(call.cx, &keys::EVENT_TYPE_MAX_LENGTHS)).unwrap_or(usize::MAX);
        terms.validate(max_lengths).map_err(refused)?;
        let document = serde_json::to_string(&terms).map_err(|_| unreadable("the terms of an event type"))?;
        let written = call.writer()?;
        let new = NewEntity {
            origin: origin_of(b"event_type", &terms.key),
            place: call.cx.place,
            label: "booking event type".to_owned(),
            fields: Default::default(),
            level: level::PRIVATE,
            document: Some(document),
            source: terms_source(&written),
            written_from: Vec::new(),
        };
        let (EntityId(event_type), batch) = call.core.memory().put_entity(call.view, self.kind(&kinds::EVENT_TYPE), &written, new)?;
        let created = call.view.get(&entity_key(event_type)).is_none();
        Ok(done(&EventTypeStored { event_type, created }, batch))
    }

    /// `booking.page.put`: a page and the event types it offers; each must be shown at the call's place.
    pub(super) fn page_put(&self, call: &Call, args: PagePut) -> Result<Answer, Refusal> {
        let terms = args.terms;
        check_page_terms(&terms)?;
        for event_type in &terms.event_types {
            self.event_type(call, *event_type)?;
        }
        let document = serde_json::to_string(&terms).map_err(|_| unreadable("the terms of a page"))?;
        let written = call.writer()?;
        let new = NewEntity {
            origin: origin_of(b"page", &terms.key),
            place: call.cx.place,
            label: "booking page".to_owned(),
            fields: Default::default(),
            level: level::PRIVATE,
            document: Some(document),
            source: terms_source(&written),
            written_from: Vec::new(),
        };
        let (EntityId(page), batch) = call.core.memory().put_entity(call.view, self.kind(&kinds::PAGE), &written, new)?;
        let published = read_row::<PageStateRow>(call, &page_state_key(page)).is_some_and(|(_, state)| state.published);
        Ok(done(&PageStored { page, published }, batch))
    }

    /// `booking.page.publish`: from now a press that proves the page's token is served. The token is answered
    /// once; the row keeps its digest. A page that offers an event type with a deposit is not published while no
    /// pack fills `booking.payment` (the deposit's moves are not built in this version).
    pub(super) fn page_publish(&self, call: &Call, args: PageRef) -> Result<Answer, Refusal> {
        let terms = self.page_terms(call, args.page).ok_or_else(page_gone)?;
        let max_lengths = usize::try_from(self.int(call.cx, &keys::EVENT_TYPE_MAX_LENGTHS)).unwrap_or(usize::MAX);
        for event_type in &terms.event_types {
            let event_type = self.event_type(call, *event_type)?;
            event_type.validate(max_lengths).map_err(refused)?;
            if event_type.deposit.is_some() {
                return Err(deposit_not_served());
            }
        }
        let page_token = fresh_token(call, "bkp_")?;
        let state = PageStateRow { published: true, token_digest: Some(token_digest(&page_token)), changed_at: call.now() };
        let batch = Batch::new().put(row(call, page_state_key(args.page), kinds::PAGE_STATE, &state)?);
        Ok(done(&Published { page: args.page, page_token }, batch))
    }

    /// `booking.page.unpublish`: the token opens nothing any more. The row is put again, never deleted (a row a
    /// body deletes comes back from a second machine).
    pub(super) fn page_unpublish(&self, call: &Call, args: PageRef) -> Result<Answer, Refusal> {
        self.page_terms(call, args.page).ok_or_else(page_gone)?;
        let state = PageStateRow { published: false, token_digest: None, changed_at: call.now() };
        let batch = Batch::new().put(row(call, page_state_key(args.page), kinds::PAGE_STATE, &state)?);
        Ok(done(&PageStored { page: args.page, published: false }, batch))
    }
}

fn check_page_terms(terms: &PageTerms) -> Result<(), Refusal> {
    let bad = |what: &str| Err(Refusal::new(words::INVALID_REQUEST, what.to_owned()));
    if terms.key.trim().is_empty() || terms.key.len() > TERMS_KEY_CEILING {
        return bad("booking.page key must be 1 to 256 bytes");
    }
    if terms.display_name.len() > DISPLAY_NAME_CEILING {
        return bad("booking.page display name is longer than the ceiling of 1024 bytes");
    }
    if terms.event_types.len() > page_event_types_ceiling() {
        return bad("booking.page offers more event types than the ceiling of 1024");
    }
    Ok(())
}

pub(super) fn page_gone() -> Refusal {
    Refusal::new(words::PAGE_GONE, "no page with that id is shown at the call's place")
}

/// An event type with a deposit is served only with a filler of `booking.payment`; this version moves no money.
pub(super) fn deposit_not_served() -> Refusal {
    Refusal::new(words::DEPOSIT_NOT_PAID, "the event type asks a deposit and no pack fills booking.payment in this vault")
}

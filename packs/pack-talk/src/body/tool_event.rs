//! Eligible typed tool-event wake signals read through scoped Memory's `newest` index.
//!
//! One signal is a Memory entity of kind `tools.event_wake` in `memory.entity`, written by the
//! `tools` pack's own job (`stamp.who == pack_holder("tools").id`), at the act's exact place,
//! with `fields["kind"] == "tools-event/<room hex>/<lead hex>"`, canonical lowercase 66-hex
//! `fields["occurrence"]`, and entity id equal to `entity_id("tools.event_wake", postcard(&(place,
//! room, lead, occurrence)))`.
//!
//! Only an enrolled, resumed place selects an event, and only when room turns, ordinary wake
//! timers and watch hits supply nothing due. A winning take writes the normal lead mark (keeping
//! timer state and room cursor untouched) and a spent mark of kind `talk.wake.mark` (form
//! `WakeMark`) under `<lead key>/event/<stored entity id>`, expected absent, together with an
//! expectation on the source entity row's version.

use super::super::{Call, refuse};
use super::LeadMark;
use crate::forms::{WakeArgs, WakeMark};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::rows::memory::{EntityBody, Newest, Seen, TABLE_ENTITY, entity_id};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};

/// The pack whose own job writes eligible tool-event wake signals.
const TOOLS_PACK: Name = Name::new("tools");
/// The Memory entity kind of a tool-event wake signal.
const EVENT_WAKE_KIND: Name = Name::new("tools.event_wake");
/// Fixed wake reason prefix; untrusted labels or fields are never returned.
const EVENT_REASON: &str = "external event";
/// Facet prefix for per-(room, lead) tool-event lookup through Memory's `newest`.
const FACET_PREFIX: &str = "tools-event";
/// Separator between the lead's mark key and a spent event's stored entity id.
const EVENT_SEGMENT: &[u8] = b"/event/";
/// Domain separation for the stable due token of a tool-event wake.
const EVENT_DUE: Purpose = Purpose::new("talk.wake.due.event");
/// Maximum page size when paging past already-consumed or ineligible entries.
const MAX_PAGE: usize = 64;

/// The one eligible unconsumed tool-event signal selected for a wake read or take, plus row count.
#[derive(Default)]
pub(super) struct Due {
    found: Option<Found>,
    pub(super) rows: u64,
}

/// A verified, unconsumed tool-event signal pinned to the row version read during this act.
pub(super) struct Found {
    id: Id,
    key: RowKey,
    version: Id,
}

impl Due {
    /// Fixed reason plus local opaque entity id; never includes untrusted event text.
    pub(super) fn reason(&self) -> Option<String> {
        self.found
            .as_ref()
            .map(|found| format!("{EVENT_REASON} {}", found.id.to_hex()))
    }

    /// Stable opaque due token distinct per signal, never permission.
    pub(super) fn token(&self) -> Option<String> {
        self.found.as_ref().map(|found| event_due_token(found.id))
    }

    pub(super) fn into_found(self) -> Option<Found> {
        self.found
    }
}

impl Found {
    pub(super) fn id(&self) -> Id {
        self.id
    }

    /// Recheck the source row and its version, then build one atomic batch writing the lead mark,
    /// the spent mark (`<lead key>/event/<stored entity id>`, expected absent), and an expectation
    /// on the source entity row's version.
    pub(super) fn spend(
        self,
        call: &Call<'_>,
        args: &WakeArgs,
        target: LeadMark,
        mark: &WakeMark,
    ) -> Result<Batch, Refusal> {
        let live = call
            .core
            .memory()
            .read_row(call.view, &self.key)
            .ok_or_else(|| {
                refuse(
                    words::INPUT_UNREADABLE,
                    "the event signal is no longer live at take".into(),
                )
            })?;
        let facet = facet_of(args.room, args.lead);
        let writer = pack_holder(&TOOLS_PACK).id;
        if live.version() != self.version
            || verify_row(call, args, &facet, writer, &self.key, &live).is_none()
        {
            return Err(refuse(
                words::INPUT_UNREADABLE,
                "the event signal changed before take".into(),
            ));
        }
        let body = postcard::to_allocvec(mark).map_err(|_| {
            refuse(
                words::INPUT_UNREADABLE,
                "the wake's mark does not encode".into(),
            )
        })?;
        let spent = spent_key(&target.key, self.id);
        Ok(Batch::new()
            .expect(target.key.clone(), target.expected)
            .put(Draft::new(
                target.key,
                kinds::WAKE_MARK,
                call.cx.place,
                body.clone(),
            ))
            .expect(spent.clone(), Expected::Absent)
            .put(Draft::new(spent, kinds::WAKE_MARK, call.cx.place, body))
            .expect(self.key, Expected::Version(self.version)))
    }
}

/// Select at most one eligible, unconsumed tool-event signal for `(args.room, args.lead)` at
/// `call.cx.place`, newest first with indexed key tie-break, paging past consumed entries via
/// scoped Memory's `newest` (no all-vault scan).
pub(super) fn due(
    call: &Call<'_>,
    args: &WakeArgs,
    lead_key: &RowKey,
    page_max: usize,
    enrolled_resumed: bool,
    nothing_else_due: bool,
) -> Due {
    if !enrolled_resumed || !nothing_else_due || !call.core.room_has_member(args.room, args.lead) {
        return Due::default();
    }
    let facet = facet_of(args.room, args.lead);
    let at = Newest {
        place: call.cx.place,
        facet: facet.clone(),
        edited: false,
    };
    let cap = page_max.clamp(1, MAX_PAGE);
    let mut rows = 0u64;
    let mut after: Option<Vec<u8>> = None;
    let mut limit = 1usize;
    while let Some((page, next)) =
        call.core
            .memory()
            .newest(call.view, &at, after.as_deref(), limit)
    {
        rows += page.len() as u64;
        if let Some(found) = first_eligible(call, args, lead_key, &facet, page) {
            return Due {
                found: Some(found),
                rows,
            };
        }
        match next {
            Some(cursor) if after.as_deref() != Some(cursor.as_slice()) => {
                after = Some(cursor);
                limit = (limit * 2).min(cap);
            }
            _ => break,
        }
    }
    Due { found: None, rows }
}

fn first_eligible(
    call: &Call<'_>,
    args: &WakeArgs,
    lead_key: &RowKey,
    facet: &str,
    page: Vec<Seen>,
) -> Option<Found> {
    let writer = pack_holder(&TOOLS_PACK).id;
    page.into_iter().find_map(|Seen { key, row }| {
        // A spent signal is passed over by its id alone: its body is not read, and no id is made from it.
        signal_id(call, writer, &key, &row).filter(|id| !is_spent(call, lead_key, *id))?;
        verify_row(call, args, facet, writer, &key, &row)
    })
}

fn facet_of(room: Id, lead: Id) -> String {
    format!("{FACET_PREFIX}/{}/{}", room.to_hex(), lead.to_hex())
}

fn spent_key(lead_key: &RowKey, event_id: Id) -> RowKey {
    let mut key = Vec::with_capacity(lead_key.key.len() + EVENT_SEGMENT.len() + 33);
    key.extend_from_slice(&lead_key.key);
    key.extend_from_slice(EVENT_SEGMENT);
    key.extend_from_slice(&event_id.to_stored());
    RowKey::new(kinds::WAKE_MARK, key)
}

fn is_spent(call: &Call<'_>, lead_key: &RowKey, event_id: Id) -> bool {
    call.view.get(&spent_key(lead_key, event_id)).is_some()
}

fn event_due_token(id: Id) -> String {
    Id::of(EVENT_DUE, &[&id.to_stored()]).to_hex()
}

fn parse_canonical_id_hex(text: &str) -> Option<Id> {
    let bytes: [u8; 33] = hex::decode(text)?;
    let id = Id::from_stored(&bytes)?;
    (id.to_hex() == text).then_some(id)
}

/// The id of the entity at `key`, when its row alone says that it can be a signal here: of the kind, at the act's
/// exact place, by the `tools` pack's own job (`writer`).
fn signal_id(call: &Call<'_>, writer: Id, key: &RowKey, row: &Row) -> Option<Id> {
    if key.table != TABLE_ENTITY
        || row.kind != EVENT_WAKE_KIND
        || row.place != call.cx.place
        || row.stamp.who != writer
    {
        return None;
    }
    Id::from_stored(&key.key)
}

fn verify_row(
    call: &Call<'_>,
    args: &WakeArgs,
    facet: &str,
    writer: Id,
    key: &RowKey,
    row: &Row,
) -> Option<Found> {
    let id = signal_id(call, writer, key, row)?;
    let body = row.read::<EntityBody>()?;
    if body.kind != EVENT_WAKE_KIND || body.fields.get("kind").map(String::as_str) != Some(facet) {
        return None;
    }
    let occurrence = parse_canonical_id_hex(body.fields.get("occurrence")?)?;
    let origin = postcard::to_allocvec(&(call.cx.place, args.room, args.lead, occurrence)).ok()?;
    if entity_id(&EVENT_WAKE_KIND, &origin).0 != id {
        return None;
    }
    Some(Found {
        id,
        key: key.clone(),
        version: row.version(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kept_forms::conversation_row_key;
    use proptest::prelude::*;

    const P: Purpose = Purpose::new("talk.tool_event_unit");

    fn lead_key(room: Id, lead: Id) -> RowKey {
        let mut key = conversation_row_key(room).key;
        key.extend_from_slice(b"/wake/");
        key.extend_from_slice(&lead.to_stored());
        RowKey::new(kinds::WAKE_MARK, key)
    }

    proptest! {
        #[test]
        fn spent_key_stays_under_lead_key_and_separates_distinct_targets(
            room_a in any::<[u8; 8]>(),
            room_b in any::<[u8; 8]>(),
            lead_a in any::<[u8; 8]>(),
            lead_b in any::<[u8; 8]>(),
            event_a in any::<[u8; 8]>(),
            event_b in any::<[u8; 8]>(),
        ) {
            let id = |tag: &[u8], b: [u8; 8]| Id::of(P, &[tag, &b]);
            let (ra, rb) = (id(b"room", room_a), id(b"room", room_b));
            let (la, lb) = (id(b"lead", lead_a), id(b"lead", lead_b));
            let (ea, eb) = (id(b"event", event_a), id(b"event", event_b));
            let lka = lead_key(ra, la);
            let lkb = lead_key(rb, lb);
            let ska = spent_key(&lka, ea);
            let skb = spent_key(&lkb, eb);
            prop_assert_eq!(ska.table.clone(), kinds::WAKE_MARK);
            prop_assert!(ska.key.starts_with(&lka.key));
            prop_assert_ne!(ska.key.as_slice(), lka.key.as_slice());
            if (ra, la, ea) != (rb, lb, eb) {
                prop_assert_ne!(ska, skb);
            }
        }

        #[test]
        fn event_due_token_is_stable_distinct_and_separate_from_event_id(
            a in any::<[u8; 8]>(),
            b in any::<[u8; 8]>(),
        ) {
            let ida = Id::of(P, &[b"ev", &a]);
            let idb = Id::of(P, &[b"ev", &b]);
            let ta = event_due_token(ida);
            let tb = event_due_token(idb);
            prop_assert_eq!(ta.clone(), event_due_token(ida));
            prop_assert_ne!(ta.clone(), ida.to_hex());
            if ida != idb {
                prop_assert_ne!(ta, tb);
            }
        }

        #[test]
        fn canonical_id_hex_roundtrips_and_rejects_uppercase(raw in any::<[u8; 16]>()) {
            let id = Id::of(P, &[b"occ", &raw]);
            let lower = id.to_hex();
            prop_assert_eq!(parse_canonical_id_hex(&lower), Some(id));
            let upper = lower.to_ascii_uppercase();
            if upper != lower {
                prop_assert_eq!(parse_canonical_id_hex(&upper), None);
            }
        }
    }
}

//! The privacy fence of a pass: what it read decides where its one request may go, and it decides BEFORE any call of a
//! model is made. Words above PUBLIC go to a model on this machine and to no other ([`route`]), and the words of a
//! place the Owner refused go to none ([`refused_places`]).

use crate::body::{outside, routing, words};
use crate::keys;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Place, level};
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, CoreCalls, InnerCall};
use forms_model_call::{may_hand_to_model, served_on_this_machine_only};

/// The fewest hex characters of an id that name a place: a shorter entry of the list is a mistake, and refuses.
const SHORTEST_ENTRY: usize = 8;

/// The band a row is sent at: its level, and never PUBLIC where only the readers named on it may read it.
pub(crate) fn band_of(row: &Row, stated: u8) -> u8 {
    if row.readers.is_some() { stated.max(level::PRIVATE) } else { stated }
}

/// The lowest band rows may be sent at, from who may read them alone ([`band_of`]).
pub(crate) fn floor_of<'a>(view: &dyn View, rows: impl IntoIterator<Item = &'a RowKey>) -> u8 {
    let held = |key: &RowKey| view.get(key).map_or(level::PUBLIC, |row| band_of(&row, level::PUBLIC));
    rows.into_iter().map(held).max().unwrap_or(level::PUBLIC)
}

/// The binding of a request whose words are of `band`. PUBLIC words go wherever `bind` leads. Above it the binding is
/// held to this machine, and the routing pack is asked first whether every way it leaves open ends here: where that is
/// not proved (no able model on this machine, a loopback server the Owner did not attest, the question refused) the
/// pass is refused and nothing was sent. A band no model may be handed (restricted, sealed) is refused the same way.
pub(crate) fn route(core: &dyn CoreCalls, bind: routing::Bind, band: u8) -> Result<routing::Bind, Refusal> {
    if band == level::PUBLIC {
        return Ok(bind);
    }
    let bind = bind.on_device();
    let asked = routing::OffersAsked { bind: bind.clone(), kind: routing::CallKind::Generate };
    let frame = ActInput { args: postcard::to_allocvec(&asked).expect("plain data encodes"), ..ActInput::default() };
    let here = match core.call_verb(&outside::MODEL_OFFERS, &frame.encode()) {
        InnerCall::Done(bytes) => postcard::take_from_bytes::<routing::OffersShown>(&bytes).is_ok_and(|(shown, _)| served_on_this_machine_only(&shown)),
        _ => false,
    };
    if may_hand_to_model(band, here) {
        return Ok(bind);
    }
    Err(Refusal::new(words::ROUTE_NOT_PROVED, "what the pass read is not public, and no route is proved to stay on this machine: nothing was sent"))
}

/// Refuses a pass that is called at, or reads a row of, a world or project the Owner listed in `dreamer.refused_places`.
/// A list that cannot be read, and an entry that is no id, refuse every pass: never "no place is refused".
pub(crate) fn refused_places<'a>(cx: &ActContext, view: &dyn View, rows: impl IntoIterator<Item = &'a RowKey>) -> Result<(), Refusal> {
    let refused = |why: &str| Err(Refusal::new(words::PLACE_REFUSED, why));
    let entries: Vec<String> = match cx.settings.get(&keys::REFUSED_PLACES) {
        Some(Value::List(list)) => {
            let read: Option<Vec<String>> = list.iter().map(entry).collect();
            let Some(read) = read else {
                return refused("an entry of dreamer.refused_places is no id of a place: no pass runs until it is mended");
            };
            read
        }
        _ => return refused("dreamer.refused_places cannot be read: no pass runs until it is mended"),
    };
    if entries.is_empty() {
        return Ok(());
    }
    let places = rows.into_iter().filter_map(|key| view.get(key)).map(|row| row.place);
    for place in std::iter::once(cx.place).chain(places) {
        if ids_of(&place).iter().any(|id| entries.iter().any(|entry| names(entry, id))) {
            return refused("the Owner keeps the Dreamer out of this place");
        }
    }
    Ok(())
}

/// An entry as it is compared: lower-case hex of an id, or of its beginning.
fn entry(value: &Value) -> Option<String> {
    let Value::Text(text) = value else { return None };
    let text = text.trim().to_ascii_lowercase();
    let hex = text.bytes().all(|byte| byte.is_ascii_hexdigit());
    (hex && (SHORTEST_ENTRY..=66).contains(&text.len())).then_some(text)
}

/// Whether `entry` begins the id, as its full text has it or as its short text (without the rule's byte) has it.
fn names(entry: &str, id: &Id) -> bool {
    let full = id.to_hex();
    full.starts_with(entry) || full[2..].starts_with(entry)
}

fn ids_of(place: &Place) -> Vec<Id> {
    let project = match place.project {
        Axis::One(project) => Some(project),
        Axis::Whole => None,
    };
    std::iter::once(place.world).chain(project).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;

    #[test]
    fn an_entry_names_an_id_by_its_full_text_its_short_text_or_their_beginning() {
        let id = Id::of(Purpose::new("dreamer.tests"), &[b"kept out"]);
        let other = Id::of(Purpose::new("dreamer.tests"), &[b"let in"]);
        for text in [id.to_hex(), id.to_hex().to_uppercase(), id.short(), id.to_hex()[..10].to_owned()] {
            let read = entry(&Value::Text(text)).expect("hex of an id");
            assert!(names(&read, &id) && !names(&read, &other), "{read}");
        }
    }

    #[test]
    fn what_is_no_id_is_no_entry() {
        for text in ["", "01", "0132e28", "the owner's home", &"0".repeat(67)] {
            assert_eq!(entry(&Value::Text(text.to_owned())), None, "{text}");
        }
        assert_eq!(entry(&Value::Int(12_345_678)), None);
    }
}

//! Mirror the routing form, not the packs. A plain PlaceAsks prefix is not a
//! routing decision. Every sweep, including recovery, uses fresh proved calls.
use super::{Binding, Fault, Id, ItemKey, Moment, Profile, Wake, source_revision};
use crate::clock::{READ, id, stopping};
use core_gate::types::{CallId, Receipt, ReceiptEnd};
use host_door_client::{OwnKey, ask_calls, fresh_name, fresh_proofs_as};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::Path;

const ASKS: &str = "talk.read.place_asks";
const NOTE: &str = "notes.brief.view";

#[derive(Deserialize, Serialize)]
struct Item {
    id: Id,
    kind: String,
    at: Moment,
    asker: Id,
    text: String,
    messages: Vec<Id>,
}
#[derive(Deserialize, Serialize)]
enum Handler {
    Relay,
    Ticket,
    Person(Id),
}
#[derive(Deserialize, Serialize)]
enum Decision {
    Route {
        room: Id,
        lead: Id,
        handler: Handler,
    },
    Wait(WaitReason),
}
#[derive(Deserialize, Serialize)]
enum WaitReason {
    NoRule,
    InvalidRule,
    WrongRoom,
    NotEligible,
    NoHandler,
    NotPermitted,
}
#[derive(Deserialize, Serialize)]
struct ItemDecision {
    id: Id,
    revision: Option<Id>,
    decision: Decision,
}
#[derive(Deserialize, Serialize)]
struct Routed {
    items: Vec<Item>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    decisions: Vec<ItemDecision>,
}

#[derive(PartialEq, Eq)]
pub(super) struct Candidate {
    pub binding: Binding,
    pub text: String,
    at: Moment,
}

fn route(p: &Profile, item: Item, d: ItemDecision) -> Option<Candidate> {
    let Decision::Route {
        room,
        lead,
        handler,
    } = d.decision
    else {
        return None;
    };
    if room.to_hex() != p.room || lead.to_hex() != p.lead || item.asker != lead {
        return None;
    }
    // A relay ask (even with a local receiver) belongs to the relay's own read.
    let handler = match (item.kind.as_str(), handler) {
        ("fetch" | "queue-order" | "picture" | "publish", Handler::Person(who)) if who != lead => {
            who
        }
        ("job", Handler::Ticket) => lead,
        _ => return None,
    };
    if !item.messages.is_empty() || item.text.trim().is_empty() {
        return None;
    }
    let source = source_revision(
        item.id,
        &item.kind,
        item.at,
        item.asker,
        &item.text,
        &item.messages,
    );
    let key = ItemKey {
        vault: parse(&p.vault)?,
        place: p.place,
        room,
        kind: item.kind,
        item: item.id,
    };
    Some(Candidate {
        binding: Binding {
            key,
            asker: item.asker,
            source,
            messages: item.messages,
            lead,
            carrier: parse(&p.carrier)?,
            handler,
            rule: d.revision?,
        },
        text: item.text,
        at: item.at,
    })
}

pub(super) fn parse(s: &str) -> Option<Id> {
    let value = Id::from_stored(&core_base::hex::decode_vec(s)?)?;
    (value.to_hex() == s).then_some(value)
}

pub(super) fn routed(p: &Profile, result: &Value) -> Option<Vec<Candidate>> {
    let data: Routed = serde_json::from_value(result["output"].clone()).ok()?;
    let raw = postcard::to_allocvec(&data).ok()?;
    if data.items.len() != data.decisions.len()
        || result["output_raw"] != core_base::hex::encode(&raw)
    {
        return None;
    }
    let mut ids = HashSet::new();
    let mut candidates = Vec::new();
    for (item, d) in data.items.into_iter().zip(data.decisions) {
        if item.id != d.id || !ids.insert(item.id) {
            return None;
        }
        if let Some(c) = route(p, item, d) {
            candidates.push(c);
        }
    }
    Some(candidates)
}

pub(super) fn receipt(
    p: &Profile,
    who: &str,
    verb: &str,
    name: &str,
    reply: &Value,
) -> Option<Receipt> {
    let result = &reply["result"];
    if reply.get("error").is_some() || result["answer"] != "done" {
        return None;
    }
    let r: Receipt = serde_json::from_value(result["receipt"].clone()).ok()?;
    let identity = json!({"kind":"Person","id":who});
    let actor_ok = json!(r.actor) == identity && r.for_whom == r.actor && !r.under.is_empty();
    let call_ok =
        r.call == CallId::of(&[name.as_bytes()]) && r.place == p.place && r.verb.as_str() == verb;
    (actor_ok && call_ok && r.outer.is_none() && r.end == ReceiptEnd::Applied).then_some(r)
}

pub(super) fn read(p: &Profile, key: &Path, who: &str, verb: &str, args: Value) -> Option<Value> {
    let name = fresh_name();
    let mut answer = p.call(key, verb, args, &name).ok()?;
    receipt(p, who, verb, &name, &answer)?;
    Some(answer["result"].take())
}

pub(super) fn open(p: &Profile) -> Option<Value> {
    read(p, &p.carrier_key, &p.carrier, ASKS, json!({"room":p.room}))
}

// The clock sweeps only after recovery or guard cleanup. An incomplete
// turn in room history does not mean a lead is still running.
pub(super) struct Cut {
    version: Value,
}

impl Candidate {
    pub(super) fn source(&self, p: &Profile) -> Option<Cut> {
        let note = read(
            p,
            &p.lead_key,
            &p.lead,
            NOTE,
            json!({"note":self.binding.key.item}),
        )?;
        let view = &note["output"];
        let n = &view["note"];
        let source_matches = n["note"] == json!(self.binding.key.item)
            && n["written"] == json!(self.at)
            && n["writer"] == p.lead
            && n["editor"] == p.lead;
        let v = &view["version"];
        let document = view["text"] == self.text && !v.is_null() && *v == n["version"];
        if !source_matches || !document {
            return None;
        }
        Some(Cut { version: v.clone() })
    }
}

// Prove each read with the appropriate seat. The door runs the final reads
// together under its writer; no remote lookup or fsync between these and send.
fn snapshot(p: &Profile, item: Id) -> Option<Vec<Value>> {
    let c = OwnKey::open(&p.carrier_key).ok()?;
    let l = OwnKey::open(&p.lead_key).ok()?;
    let mut proofs = fresh_proofs_as(&p.seats, &c, 2).ok()?;
    proofs.extend(fresh_proofs_as(&p.seats, &l, 1).ok()?);
    let reads = [
        (&p.carrier, ASKS, json!({"room":p.room})),
        (
            &p.carrier,
            READ,
            json!({"room":p.room,"lead":p.lead,"page":64}),
        ),
        (&p.lead, NOTE, json!({"note":item})),
    ];
    let calls = reads
        .iter()
        .zip(&proofs)
        .map(|((_, verb, args), (name, proof))| {
            json!({"place":p.place,"call":name,"as":proof,"verb":verb,"args":args}).to_string()
        })
        .collect::<Vec<_>>();
    let mut replies = ask_calls(&p.seats, &calls).ok()?;
    if replies.len() != reads.len() {
        return None;
    }
    for ((reply, (who, verb, _)), (name, _)) in replies.iter().zip(reads).zip(proofs) {
        receipt(p, who, verb, &name, reply)?;
    }
    Some(replies.iter_mut().map(|r| r["result"].take()).collect())
}

pub(super) fn current(p: &Profile, c: &Candidate, cut: &Cut, stop: &str) -> Result<(), Fault> {
    p.installed().map_err(|_| Fault::Denied)?;
    let [asks, wake, note]: [Value; 3] = snapshot(p, c.binding.key.item)
        .and_then(|v| v.try_into().ok())
        .ok_or(Fault::Denied)?;
    let w: Wake = serde_json::from_value(wake["output"].clone()).map_err(|_| Fault::Unavailable)?;
    if !id(stop) || w.live().is_none_or(|control| control.stop_revision != stop) || w.taken {
        return Err(Fault::Paused);
    }
    if note["output"]["version"] != cut.version || note["output"]["text"] != c.text {
        return Err(Fault::Mismatch);
    }
    if !routed(p, &asks).is_some_and(|items| items.contains(c)) {
        return Err(Fault::Mismatch);
    }
    if stopping() {
        return Err(Fault::Paused);
    }
    Ok(())
}

// Once the first answer closes a request it no longer appears in the open
// projection. Retries and further answers still need the original source and recipient.
fn same_route(p: &Profile, b: &Binding) -> Option<()> {
    let setting = read(p, &p.lead_key, &p.lead, "setting.read", json!("talk.carry"))?;
    let key = format!("{}:*:*:*", p.place.world.to_hex());
    let entry = &setting["output"]["value"]["Map"][key]["Map"];
    let handler = &entry["handlers"]["Map"][&b.key.kind]["Map"];
    (setting["output"]["mark"] == "Risky"
        && setting["output"]["standing"] == "Settled"
        && entry["room"]["Text"] == p.room
        && entry["lead"]["Text"] == p.lead
        && handler["via"]["Text"] == "person"
        && handler["to"]["Text"] == json!(b.handler)
        && handler["accepts"]["List"]
            .as_array()?
            .contains(&json!({"Text":b.key.kind})))
    .then_some(())
}

/// Recheck after the outside lookup and any durable write. The source read as L
/// and both permissions read as C belong to the same door snapshot.
pub(super) fn returning(
    p: &Profile,
    b: &Binding,
    home: Id,
    stop: &str,
    allow_closed: bool,
) -> Option<()> {
    p.installed().ok()?;
    let status = host_door_client::ask(&p.seats, "status", &json!({})).ok()?;
    if status["result"]["vault"] != p.vault || status["result"]["machine"] != json!(home) {
        return None;
    }
    if allow_closed {
        same_route(p, b)?;
    }
    let [asks, wake, note]: [Value; 3] = snapshot(p, b.key.item)?.try_into().ok()?;
    let w: Wake = serde_json::from_value(wake["output"].clone()).ok()?;
    if w.taken || w.live()?.stop_revision != stop || asks["receipt"]["machine"] != json!(home) {
        return None;
    }
    let n = &note["output"]["note"];
    let text = note["output"]["text"].as_str()?;
    let at = Moment(n["written"].as_u64()?);
    if n["note"] != json!(b.key.item)
        || n["writer"] != p.lead
        || n["editor"] != p.lead
        || b.asker != b.lead
        || n["version"].is_null()
        || note["output"]["version"] != n["version"]
        || source_revision(b.key.item, &b.key.kind, at, b.asker, text, &b.messages) != b.source
    {
        return None;
    }
    let routed = routed(p, &asks)?;
    if !routed.iter().any(|c| c.binding == *b) {
        let items = asks["output"]["items"].as_array()?;
        if !allow_closed || items.iter().any(|i| i["id"] == json!(b.key.item)) {
            return None;
        }
    }
    (!stopping()).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_door::TestDoor;
    use core_base::fingerprint::Purpose;
    use core_rows::scope::Place;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    fn tid(n: u8) -> Id {
        Id::of(Purpose::new("clock.handoff.projection.test"), &[&[n]])
    }

    // Guards against a closed handoff retrying under a setting that is not the Risky settled route.
    #[test]
    fn a_closed_handoff_retries_only_under_the_original_route_marked_risky() {
        let dir = tempfile::tempdir().unwrap();
        let vault = tid(1);
        let place = Place::whole_world(tid(2));
        let room = tid(3);
        let lead = tid(4);
        let handler = tid(8);
        let key_dir = dir.path().join("lead-key");
        OwnKey::make(&key_dir).unwrap();
        let lead_hex = lead.to_hex();
        let room_hex = room.to_hex();
        let handler_hex = handler.to_hex();
        let world_hex = place.world.to_hex();
        let mark = Arc::new(Mutex::new("Risky".to_string()));
        let door = TestDoor::open(&dir.path().join("door"), {
            let mark = mark.clone();
            let lead_hex = lead_hex.clone();
            let room_hex = room_hex.clone();
            let handler_hex = handler_hex.clone();
            let world_hex = world_hex.clone();
            move |verb, call| {
                if verb != "setting.read" {
                    return Some(json!({"result": {}}));
                }
                let name = call["call"].as_str().unwrap_or_default();
                let receipt = json!({
                    "id": tid(7),
                    "call": CallId::of(&[name.as_bytes()]),
                    "verb": verb,
                    "actor": {"kind": "Person", "id": lead_hex},
                    "for_whom": {"kind": "Person", "id": lead_hex},
                    "place": place,
                    "at": 1,
                    "machine": tid(9),
                    "under": [tid(10)],
                    "end": "Applied",
                    "word": null,
                    "changed": [],
                    "acts": [],
                    "outer": null,
                });
                let output = json!({
                    "mark": *mark.lock().unwrap(),
                    "standing": "Settled",
                    "value": {"Map": {format!("{world_hex}:*:*:*"): {"Map": {
                        "room": {"Text": room_hex},
                        "lead": {"Text": lead_hex},
                        "handlers": {"Map": {"fetch": {"Map": {
                            "via": {"Text": "person"},
                            "to": {"Text": handler_hex},
                            "accepts": {"List": [{"Text": "fetch"}]},
                        }}}},
                    }}}},
                });
                Some(json!({"result": {"answer": "done", "receipt": receipt, "output": output}}))
            }
        });
        let profile: Profile = serde_json::from_value(json!({
            "vault": vault.to_hex(),
            "place": place,
            "room": room_hex,
            "lead": lead_hex,
            "carrier": tid(6).to_hex(),
            "seats": dir.path().join("door"),
            "carrier_key": dir.path().join("carrier-key"),
            "new": dir.path().join("new"),
            "lead_key": key_dir,
            "table": null,
        }))
        .unwrap();
        let binding = Binding {
            key: ItemKey {
                vault,
                place,
                room,
                kind: "fetch".into(),
                item: tid(5),
            },
            asker: lead,
            source: [0; 32],
            messages: vec![],
            lead,
            carrier: tid(6),
            handler,
            rule: tid(11),
        };
        assert!(
            same_route(&profile, &binding).is_some(),
            "the original Risky settled route retries"
        );
        *mark.lock().unwrap() = "Owner".to_string();
        assert!(
            same_route(&profile, &binding).is_none(),
            "a route not marked Risky does not retry a closed handoff"
        );
        drop(door);
    }
}

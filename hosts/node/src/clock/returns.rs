//! Outstanding return holds are a projection of admission and completion, not a
//! second budget. A journal rename publishes both the decision and its effect.
use super::{Profile, current_euid, protected_home, record};
use crate::vault_ids::whole_id;
use core_base::Id;
use core_rows::scope::Place;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarryHold {
    pub vault: Id,
    pub place: Place,
    pub room: Id,
    pub lead: Id,
    pub suspension: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReturnError {
    InvalidScope,
    Unavailable,
}

use ReturnError::{InvalidScope, Unavailable};

// Keep the identity that read_profile validated. The public profile fields can
// be changed by a caller; none of those changes may redirect a local read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Scope {
    vault: Id,
    place: Place,
    room: Id,
    lead: Id,
    carrier: Id,
}

impl Scope {
    pub(super) fn of(p: &Profile) -> Option<Self> {
        Some(Self {
            vault: whole_id(&p.vault)?,
            place: p.place,
            room: whole_id(&p.room)?,
            lead: whole_id(&p.lead)?,
            carrier: whole_id(&p.carrier)?,
        })
    }

    pub(super) fn outstanding(&self, events: &[Value]) -> Result<Vec<CarryHold>, ReturnError> {
        let mut holds = Vec::new();
        let mut latest = None;
        let mut blocked = false;
        let room = self.room.to_hex();
        let lead = self.lead.to_hex();
        for e in events {
            // Starts count for the entire vault/world, even across a change of room.
            if e["kind"] == "start" {
                latest = Some(e["wall_ms"].as_u64().ok_or(Unavailable)?);
                blocked = false;
            }
            if e["room"] != room || e["lead"] != lead {
                continue;
            }
            match e["kind"].as_str() {
                Some("end") if e["outcome"] == "complete" && e["turn"].is_string() => holds.clear(),
                Some("intent") => blocked = false,
                Some("refused")
                    if !blocked
                        && e["rule"] == "cap"
                        && matches!(
                            e["reason"].as_str(),
                            Some(
                                "an answer in the room"
                                    | "a job's end in the room"
                                    | "the Owner's words in the room"
                            )
                        ) =>
                {
                    let token = e["due_token"].as_str().ok_or(Unavailable)?;
                    let wall = latest.ok_or(Unavailable)?;
                    holds.push(CarryHold {
                        vault: self.vault,
                        place: self.place,
                        room: self.room,
                        lead: self.lead,
                        suspension: format!("{token}/{wall}"),
                        reason: "cap".into(),
                    });
                    blocked = true;
                }
                _ => (),
            }
        }
        Ok(holds)
    }
}

/// Read an atomic snapshot without taking the running clock's slot or opening
/// the vault. A missing journal in an established slot is never an empty one.
pub fn read_holds(profile: &Profile) -> Result<Vec<CarryHold>, ReturnError> {
    let scope = profile.validated_scope.as_ref().ok_or(InvalidScope)?;
    if Scope::of(profile).as_ref() != Some(scope) {
        return Err(InvalidScope);
    }
    let home = PathBuf::from(std::env::var_os("HOME").ok_or(Unavailable)?);
    let mut dir = protected_home(&home).map_err(|_| Unavailable)?;
    let world = profile.place.world.to_hex();
    for component in [".oneiron", "clock", &profile.vault, &world] {
        dir.push(component);
        let meta = match dir.symlink_metadata() {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err(Unavailable),
        };
        let mask = if component == ".oneiron" {
            0o022
        } else {
            0o077
        };
        if !meta.is_dir() || meta.uid() != current_euid() || meta.mode() & mask != 0 {
            return Err(Unavailable);
        }
    }
    let events = record::read_events(&dir, &profile.vault, &world).map_err(|_| Unavailable)?;
    scope.outstanding(&events)
}

#[cfg(test)]
mod tests {
    use super::*;

    use proofs_host::seats::id;
    use proptest::prelude::*;
    use serde_json::json;

    fn scope() -> Scope {
        Scope {
            vault: id("vault"),
            place: Place::whole_world(id("world")),
            room: id("room"),
            lead: id("lead"),
            carrier: id("carrier"),
        }
    }

    const OWNER: &str = "the Owner's words in the room";

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]
        /// Each counted start and each local intent permits one new suspension. Changing a token,
        /// another room's turn or an end without a completed turn never settles the journal.
        #[test]
        fn one_hold_per_suspension_until_a_local_turn_completes(
            first in any::<u64>(),
            repeats in prop::collection::vec(1..8usize, 1..8),
            local in prop::collection::vec(any::<bool>(), 1..12),
        ) {
            let scope = scope();
            let (room, lead) = (scope.room, scope.lead);
            let refused = |token: String, reason: &str| {
                json!({"kind":"refused","rule":"cap",
            "room":room,"lead":lead,"reason":reason,"due_token":token})
            };
            let mut events = Vec::new();
            let mut expected = Vec::new();
            for (i, n) in repeats.into_iter().enumerate() {
                let wall = first.wrapping_add(i as u64);
                events.push(json!({"kind":"start","wall_ms":wall}));
                events.push(json!({"kind":"end","room":room,"lead":lead,"outcome":"failed"}));
                for j in 0..n {
                    events.push(refused(format!("due{j}"), "an answer in the room"));
                }
                expected.push(format!("due0/{wall}"));
                events.push(json!({"kind":"end","room":id("other"),"lead":lead,"outcome":"complete","turn":id("turn")}));
            }
            events.push(json!({"kind":"start","wall_ms":first}));
            for (i, ours) in std::iter::once(true).chain(local).enumerate() {
                let actor = if ours { lead } else { scope.carrier };
                events.push(json!({"kind":"intent","room":room,"lead":actor}));
                events.push(refused(format!("job{i}"), "a job's end in the room"));
                if ours {
                    expected.push(format!("job{i}/{first}"));
                }
            }
            let mut end = json!({"kind":"end","room":room,"lead":lead,"outcome":"complete"});
            events.push(end.clone());
            let holds = scope.outstanding(&events).unwrap();
            let actual = holds
                .into_iter()
                .map(|hold| hold.suspension)
                .collect::<Vec<_>>();
            prop_assert_eq!(actual, expected);
            end["turn"] = json!("finished");
            events.push(end);
            prop_assert!(scope.outstanding(&events).unwrap().is_empty());
        }
    }

    #[test]
    fn owner_holds_require_a_counted_start_and_text_token() {
        let p = scope();
        let mut event = json!({"kind":"refused","rule":"cap","room":p.room,
            "lead":p.lead,"reason":OWNER,"due_token":"due"});
        assert_eq!(
            p.outstanding(std::slice::from_ref(&event)),
            Err(Unavailable)
        );
        let read = |wall: Value, event: &Value| {
            p.outstanding(&[json!({"kind":"start","wall_ms":wall}), event.clone()])
        };
        for bad in [json!(-1), json!("1"), Value::Null] {
            assert_eq!(read(bad, &event), Err(Unavailable));
        }
        let holds = read(json!(7), &event).unwrap();
        let [hold] = holds.as_slice() else {
            panic!("expected one hold, found {holds:?}")
        };
        assert_eq!(hold.suspension, "due/7");
        event["reason"] = json!(format!("the wake the lead set: {OWNER}"));
        assert!(read(json!(7), &event).unwrap().is_empty());
        event["reason"] = json!("an answer in the room");
        for token in [json!(42), json!(false), Value::Null] {
            event["due_token"] = token;
            assert_eq!(read(json!(7), &event), Err(Unavailable));
        }
    }
}

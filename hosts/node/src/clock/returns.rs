//! Outstanding return holds are a projection of admission and completion, not a
//! second budget. A journal rename publishes both the decision and its effect.
use super::{Profile, current_euid, protected_home, record};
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
        let parse = |s: &str| {
            let id = Id::from_stored(&core_base::hex::decode_vec(s)?)?;
            (id.to_hex() == s).then_some(id)
        };
        Some(Self {
            vault: parse(&p.vault)?,
            place: p.place,
            room: parse(&p.room)?,
            lead: parse(&p.lead)?,
            carrier: parse(&p.carrier)?,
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
    use core_base::Purpose;
    use proptest::prelude::*;
    use serde_json::json;

    fn return_scope() -> Scope {
        let id = |n| Id::of(Purpose::new("clock.returns.test"), &[&[n]]);
        Scope {
            vault: id(1),
            place: Place::whole_world(id(2)),
            room: id(3),
            lead: id(4),
            carrier: id(5),
        }
    }

    proptest! {
        #[test]
        fn only_local_intents_reopen_a_hold_until_completion(
            wall in any::<u64>(),
            local in prop::collection::vec(any::<bool>(), 1..12),
        ) {
            let scope = return_scope();
            let mut events = vec![json!({"kind":"start", "wall_ms":wall})];
            let mut expected = Vec::new();
            for (i, same_lead) in std::iter::once(true).chain(local).enumerate() {
                let lead = if same_lead { scope.lead } else { scope.carrier };
                events.push(json!({"kind":"intent", "room":scope.room, "lead":lead}));
                events.push(json!({"kind":"refused", "rule":"cap", "room":scope.room,
                    "lead":scope.lead, "reason":"a job's end in the room",
                    "due_token":format!("due{i}")}));
                if same_lead {
                    expected.push(format!("due{i}/{wall}"));
                }
            }
            let mut end = json!({"kind":"end", "room":scope.room, "lead":scope.lead,
                "outcome":"complete"});
            events.push(end.clone());
            let holds = scope.outstanding(&events).unwrap();
            let actual: Vec<_> = holds.into_iter().map(|hold| hold.suspension).collect();
            prop_assert_eq!(actual, expected);
            end["turn"] = json!("finished");
            events.push(end);
            prop_assert!(scope.outstanding(&events).unwrap().is_empty());
        }
    }

    #[test]
    fn a_hold_needs_both_a_counted_start_and_a_text_token() {
        let scope = return_scope();
        let mut refusal = json!({"kind":"refused", "rule":"cap", "room":scope.room,
            "lead":scope.lead, "reason":"an answer in the room", "due_token":"due"});
        assert_eq!(scope.outstanding(&[refusal.clone()]), Err(Unavailable));
        for wall in [json!(-1), json!("1"), Value::Null] {
            let start = json!({"kind":"start", "wall_ms":wall});
            assert_eq!(scope.outstanding(&[start, refusal.clone()]), Err(Unavailable));
        }
        let start = json!({"kind":"start", "wall_ms":0});
        for token in [json!(42), json!(false), Value::Null] {
            refusal["due_token"] = token;
            assert_eq!(scope.outstanding(&[start.clone(), refusal.clone()]), Err(Unavailable));
        }
    }

    proptest! {
        // Vary the number of polling ticks, other-room observations and failed
        // openings. Only a counted start separates these suspensions.
        #[test]
        fn cap_is_per_suspension_not_per_token(repeats in prop::collection::vec(1..8usize, 1..8)) {
            let id = |n| Id::of(Purpose::new("clock.returns.test"), &[&[n]]);
            let scope = Scope {vault:id(1),place: Place::whole_world(id(2)),room:id(3),lead:id(4),carrier:id(5)};
            let mut events = Vec::new();
            let mut expected = Vec::new();
            for (wall,count) in repeats.into_iter().enumerate() {
                events.push(json!({"kind":"start","wall_ms":wall}));
                events.push(json!({"kind":"end","room":scope.room,"lead":scope.lead,"outcome":"failed"}));
                for i in 0..count {
                    events.push(json!({"kind":"refused", "rule":"cap", "room":scope.room,
                        "lead":scope.lead, "reason":"an answer in the room", "due_token":format!("due{i}")}));
                }
                events.push(json!({"kind":"end","room":id(6),"lead":scope.lead,"outcome":"complete","turn":id(7)}));
                expected.push(format!("due0/{wall}"));
            }
            let got = scope.outstanding(&events).unwrap().into_iter().map(|h|h.suspension).collect::<Vec<_>>();
            prop_assert_eq!(got, expected);
            events.push(json!({"kind":"end","room":scope.room,"lead":scope.lead,"outcome":"complete","turn":id(8)}));
            prop_assert!(scope.outstanding(&events).unwrap().is_empty());
        }
    }

    // The Owner's words lead a batch that also carries other turns: those are held at the
    // cap as before. A timer alone still carries nothing.
    #[test]
    fn a_batch_led_by_the_owner_is_held_at_the_cap() {
        let id = |n| Id::of(Purpose::new("clock.returns.test"), &[&[n]]);
        let scope = Scope {
            vault: id(1),
            place: Place::whole_world(id(2)),
            room: id(3),
            lead: id(4),
            carrier: id(5),
        };
        let refused = |reason: &str| {
            let events = [
                json!({"kind":"start","wall_ms":7}),
                json!({"kind":"refused","rule":"cap","room":scope.room,"lead":scope.lead,
                    "reason":reason,"due_token":"due"}),
            ];
            let holds = scope.outstanding(&events).unwrap();
            holds.into_iter().map(|h| h.suspension).collect::<Vec<_>>()
        };
        assert_eq!(refused("the Owner's words in the room"), ["due/7"]);
        assert!(refused("the wake the lead set: the Owner's words in the room").is_empty());
    }
}

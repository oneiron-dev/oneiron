//! A keyed HTTP seat may only narrow its bound place, never change worlds or widen a
//! pinned axis. The Gate must report a place-scoped grant under the same key. It still
//! decides each call. Positive and negative answers have separate cache limits.

use super::{KeyedServer, LIST_VERBS, Replies};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::PoisonError;
use std::time::{Duration, Instant};

const DECISION_TTL: Duration = Duration::from_secs(15);
const MAX_PER_DECISION: usize = 64;

#[cfg(test)]
const GRANTED_PLACE_TTL: Duration = DECISION_TTL;
#[cfg(test)]
const DENIED_PLACE_TTL: Duration = DECISION_TTL;
#[cfg(test)]
const MAX_GRANTED_PLACES: usize = MAX_PER_DECISION;

const REQUEST_OPENING_VERB: &str = "checkin.request_opening";

/// Self-service and introspection verbs do not prove a grant at the requested place.
const UNGRANTED_PLACE_VERBS: &[&str] = &[REQUEST_OPENING_VERB, "people.accept", LIST_VERBS];
const AXES: [&str; 3] = ["facet", "project", "relationship"];

fn valid_id(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 128
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn valid_place(place: &Value) -> bool {
    place.as_object().is_some_and(|fields| fields.len() == 4)
        && place["world"].as_str().is_some_and(valid_id)
        && AXES.iter().all(|axis| match &place[*axis] {
            Value::String(word) => word == "Whole",
            Value::Object(one) if one.len() == 1 => {
                one.get("One").and_then(Value::as_str).is_some_and(valid_id)
            }
            _ => false,
        })
}

/// Keep the canonical wire order independent of the map's insertion order.
fn canonical_contained_place(requested: &Value, bound: &Value) -> Option<(String, String)> {
    if !valid_place(requested)
        || !valid_place(bound)
        || requested["world"] != bound["world"]
        || AXES
            .into_iter()
            .any(|key| bound[key] != "Whole" && bound[key] != requested[key])
    {
        return None;
    }
    let canonical = |place: &Value| {
        json!({
            "facet":place["facet"],
            "project":place["project"],
            "relationship":place["relationship"],
            "world":place["world"],
        })
        .to_string()
    };
    Some((canonical(bound), canonical(requested)))
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct PlaceAsked {
    door: std::path::PathBuf,
    key: (u8, [u8; 32]),
    bound: String,
    asked: String,
}

#[derive(Default)]
pub(crate) struct GrantedPlaces {
    yes: BTreeMap<PlaceAsked, Instant>,
    no: BTreeMap<PlaceAsked, Instant>,
}

impl GrantedPlaces {
    fn lookup(&mut self, asked: &PlaceAsked, now: Instant) -> Option<bool> {
        for (cache, granted) in [(&mut self.yes, true), (&mut self.no, false)] {
            if let Some(&at) = cache.get(asked) {
                if now.saturating_duration_since(at) < DECISION_TTL {
                    return Some(granted);
                }
                cache.remove(asked);
            }
        }
        None
    }

    fn keep(&mut self, asked: PlaceAsked, granted: bool, now: Instant) {
        let (cache, other) = if granted {
            (&mut self.yes, &mut self.no)
        } else {
            (&mut self.no, &mut self.yes)
        };
        other.remove(&asked);
        if cache.len() >= MAX_PER_DECISION && !cache.contains_key(&asked) {
            cache.retain(|_, at| now.saturating_duration_since(*at) < DECISION_TTL);
            if cache.len() >= MAX_PER_DECISION
                && let Some(oldest) = cache
                    .iter()
                    .min_by_key(|(_, at)| **at)
                    .map(|(k, _)| k.clone())
            {
                cache.remove(&oldest);
            }
        }
        cache.insert(asked, now);
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.yes.len()
    }

    #[cfg(test)]
    pub(crate) fn denied_len(&self) -> usize {
        self.no.len()
    }
}

/// Whether a `pack.list_verbs` output gives the caller at least one verb by a grant: some verb not in
/// [`UNGRANTED_PLACE_VERBS`] marked exactly `granted: true` (and not `requires_grant: false`).
fn grants_any_verb(output: Option<&Value>) -> bool {
    let Some(Value::Array(verbs)) = output else {
        return false;
    };
    verbs.iter().any(|verb| {
        verb.get("granted") == Some(&Value::Bool(true))
            && verb.get("requires_grant") != Some(&Value::Bool(false))
            && verb
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| !UNGRANTED_PLACE_VERBS.contains(&name))
    })
}

impl KeyedServer<'_> {
    pub(crate) fn admits_place(&self, requested: &Value, replies: &Replies) -> bool {
        if requested == &self.place {
            return true;
        }
        let Some((bound_canon, asked_canon)) = canonical_contained_place(requested, &self.place)
        else {
            return false;
        };
        if asked_canon == bound_canon {
            return true;
        }
        let public = self.key.public();
        let asked = PlaceAsked {
            door: self.server.door.clone(),
            key: (public.format(), *public.as_bytes()),
            bound: bound_canon,
            asked: asked_canon,
        };
        let lock = || {
            replies
                .state
                .granted_places
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
        };
        if let Some(cached) = lock().lookup(&asked, Instant::now()) {
            return cached;
        }
        // Do not hold the cache lock over IPC or remember a transport failure as a denial.
        let Ok(answer) = self.server.ask(&format!(
            "{{\"verb\":{},\"place\":{},\"args\":null}}",
            json!(LIST_VERBS),
            asked.asked
        )) else {
            return false;
        };
        let granted =
            answer.get("error").is_none() && grants_any_verb(answer.pointer("/result/output"));
        lock().keep(asked, granted, Instant::now());
        granted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn asked(place: &str) -> PlaceAsked {
        PlaceAsked {
            door: "/door".into(),
            key: (1, [7; 32]),
            bound: r#"{"facet":"Whole","project":"Whole","relationship":"Whole","world":"home"}"#
                .into(),
            asked: place.into(),
        }
    }

    fn whole_world(world: &str) -> Value {
        json!({
            "world": world,
            "facet": "Whole",
            "relationship": "Whole",
            "project": "Whole",
        })
    }

    #[test]
    fn bound_place_containment_blocks_other_worlds_siblings_widening_and_malformed_json() {
        let work_world = whole_world("world_work");
        let owner_home = whole_world("world_owner_home");
        let other_world = whole_world("world_other");
        let proj_a = json!({
            "world": "world_work",
            "facet": "Whole",
            "relationship": "Whole",
            "project": {"One": "proj_a"},
        });
        let proj_b = json!({
            "world": "world_work",
            "facet": "Whole",
            "relationship": "Whole",
            "project": {"One": "proj_b"},
        });
        let proj_a_facet = json!({
            "world": "world_work",
            "facet": {"One": "facet_1"},
            "relationship": "Whole",
            "project": {"One": "proj_a"},
        });

        // Narrowing inside the bound place is admitted and canonicalized deterministically.
        assert!(canonical_contained_place(&proj_a, &work_world).is_some());
        assert!(canonical_contained_place(&proj_a_facet, &proj_a).is_some());

        // Cross-world escapes (Owner Home / Other World) are always refused.
        assert!(canonical_contained_place(&owner_home, &work_world).is_none());
        assert!(canonical_contained_place(&other_world, &work_world).is_none());
        assert!(canonical_contained_place(&owner_home, &proj_a).is_none());

        // Widening out of a project-bound seat or jumping to a sibling project is always refused.
        assert!(canonical_contained_place(&work_world, &proj_a).is_none());
        assert!(canonical_contained_place(&proj_b, &proj_a).is_none());

        // Malformed objects (extra unknown keys, missing keys, non-object, bad axis) are refused.
        let mut with_extra = proj_a.clone();
        with_extra["junk"] = json!(1);
        assert!(canonical_contained_place(&with_extra, &work_world).is_none());
        assert!(canonical_contained_place(&json!({"world": "world_work"}), &work_world).is_none());
        assert!(canonical_contained_place(&json!({}), &work_world).is_none());
        assert!(
            canonical_contained_place(
                &json!({
                    "world": "world_work",
                    "facet": "Whole",
                    "relationship": "Whole",
                    "project": {"One": ""},
                }),
                &work_world
            )
            .is_none()
        );
    }

    #[test]
    fn yes_and_no_decisions_are_cached_within_ttl_and_bounded() {
        let start = Instant::now();
        let mut places = GrantedPlaces::default();
        let a = asked(
            r#"{"facet":"Whole","project":{"One":"a"},"relationship":"Whole","world":"home"}"#,
        );
        let b = asked(
            r#"{"facet":"Whole","project":{"One":"b"},"relationship":"Whole","world":"home"}"#,
        );
        assert_eq!(places.lookup(&a, start), None);
        places.keep(a.clone(), true, start);
        assert_eq!(
            places.lookup(&a, start + GRANTED_PLACE_TTL - Duration::from_secs(1)),
            Some(true)
        );
        assert_eq!(places.lookup(&a, start + GRANTED_PLACE_TTL), None);
        assert_eq!(places.len(), 0, "a stale yes is dropped when looked at");

        // Denials are negative-cached for DENIED_PLACE_TTL to stop repeated IPC probes.
        places.keep(b.clone(), false, start);
        assert_eq!(
            places.lookup(&b, start + DENIED_PLACE_TTL - Duration::from_secs(1)),
            Some(false)
        );
        assert_eq!(places.lookup(&b, start + DENIED_PLACE_TTL), None);
        assert_eq!(places.denied_len(), 0);

        // Another key, binding or door is another seat: no decision carries over.
        places.keep(a.clone(), true, start);
        for other in [
            PlaceAsked {
                key: (1, [8; 32]),
                ..a.clone()
            },
            PlaceAsked {
                bound:
                    r#"{"facet":"Whole","project":"Whole","relationship":"Whole","world":"other"}"#
                        .into(),
                ..a.clone()
            },
            PlaceAsked {
                door: "/other-door".into(),
                ..a.clone()
            },
        ] {
            assert_eq!(places.lookup(&other, start), None);
        }

        for i in 0..(MAX_GRANTED_PLACES + 10) {
            let at = start + Duration::from_millis(i as u64);
            places.keep(asked(&format!(r#"{{"world":"w{i}"}}"#)), true, at);
        }
        assert_eq!(places.len(), MAX_GRANTED_PLACES);
        let newest = asked(&format!(r#"{{"world":"w{}"}}"#, MAX_GRANTED_PLACES + 9));
        assert_eq!(
            places.lookup(&newest, start + Duration::from_secs(1)),
            Some(true)
        );
        assert_eq!(
            places.lookup(&a, start + Duration::from_secs(1)),
            None,
            "the oldest went first"
        );
    }

    #[test]
    fn only_an_explicit_grant_of_a_granted_verb_counts() {
        assert!(!grants_any_verb(None));
        assert!(!grants_any_verb(Some(&json!({"name": "notes.list"}))));
        assert!(!grants_any_verb(Some(&json!([]))));
        assert!(!grants_any_verb(Some(&json!([
            {"name": "notes.list", "granted": false},
            {"name": "notes.create"},
            {"name": "tasks.list", "granted": "true"},
            {"name": REQUEST_OPENING_VERB, "granted": true},
            {"name": "people.accept", "granted": true},
            {"name": "pack.list_verbs", "granted": true},
            {"name": "custom.self_verb", "granted": true, "requires_grant": false},
        ]))));
        assert!(grants_any_verb(Some(&json!([
            {"name": REQUEST_OPENING_VERB, "granted": true},
            {"name": "notes.list", "granted": true},
        ]))));
    }
}

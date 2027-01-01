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

#[test]
fn decisions_are_isolated_bounded_and_expire_after_fifteen_seconds() {
    let now = Instant::now();
    let asked = |n| PlaceAsked {
        door: "/door".into(),
        key: (1, [7; 32]),
        bound: "home".into(),
        asked: format!("p{n}"),
    };
    for granted in [true, false] {
        let mut decisions = GrantedPlaces::default();
        let mut a = asked(0);
        decisions.keep(a.clone(), !granted, now);
        decisions.keep(a.clone(), granted, now);
        assert_eq!(
            decisions.lookup(&a, now + Duration::from_secs(14)),
            Some(granted)
        );
        a.key.1[0] += 1;
        assert_eq!(decisions.lookup(&a, now), None);
        a = asked(0);
        a.door.push("other");
        assert_eq!(decisions.lookup(&a, now), None);
        a = asked(0);
        a.bound.push('x');
        assert_eq!(decisions.lookup(&a, now), None);
        let expires = now + Duration::from_secs(15);
        assert_eq!(decisions.lookup(&asked(0), expires), None);
        assert_eq!(decisions.lookup(&asked(0), now), None);
        decisions.keep(asked(75), !granted, now);
        for n in 0..74 {
            decisions.keep(asked(n), granted, now + Duration::from_millis(n));
        }
        assert_eq!(decisions.lookup(&asked(75), now), Some(!granted));
        for n in 0..74 {
            let actual = decisions.lookup(&asked(n), now + Duration::from_secs(1));
            assert_eq!(actual, (n >= 10).then_some(granted), "p{n}");
        }
    }
}

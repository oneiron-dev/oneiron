//! The places inside its bound one where an HTTP seat may call (row engine-seat-upgrade-places, 29 Dec 2026).
//!
//! A seat is bound to one place, which is both its default place and a hard confinement perimeter (C-1): a call that
//! names another place is refused before touching the Gate unless the requested place is a strictly valid, canonical
//! place object CONTAINED inside the seat's bound place (same `world`; every `One` axis on the bound place must match
//! exactly; only `Whole` axes may be narrowed). An OAuth seat can therefore never escape into Owner Home, Other World, or
//! any sibling world/project regardless of what grants the underlying key holds elsewhere.
//!
//! Inside that bound perimeter, a sub-place is let through to the Gate only when the seat's own enrolled key holds a
//! grant there, as `pack.list_verbs` asked AT that place with that key says: at least one verb requiring a grant (not
//! in [`UNGRANTED_PLACE_VERBS`]) is marked `granted: true`. Any error, refusal or listing without such a verb is a no.
//! The Gate still judges every call at its place; this only decides whether the host passes the call on at all.
//!
//! Both yeses ([`GRANTED_PLACE_TTL`]) and Gate-answered nos ([`DENIED_PLACE_TTL`]) are cached in bounded maps in the
//! seat's own [`crate::Replies`] state (pooled by issuer, subject and scope, and dropped with it when the books no
//! longer resolve the seat), keyed by canonical place JSON plus door, seat key and bound place (H-5).

use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// How long the Gate's yes for one seat at one contained sub-place is kept.
pub(crate) const GRANTED_PLACE_TTL: Duration = Duration::from_secs(15);
/// How long the Gate's no for one seat at one contained sub-place is kept (prevents repeated IPC probing).
pub(crate) const DENIED_PLACE_TTL: Duration = Duration::from_secs(15);
/// At most this many yeses are kept for one seat.
pub(crate) const MAX_GRANTED_PLACES: usize = 64;
/// At most this many nos are kept for one seat.
pub(crate) const MAX_DENIED_PLACES: usize = 64;
/// The core verb every live person may ask at any place: its `granted` mark says nothing of a grant there.
pub(crate) const REQUEST_OPENING_VERB: &str = "checkin.request_opening";
/// Core verbs that do not prove a place-scoped grant (self-scoped / no-grant / introspection verbs).
pub(crate) const UNGRANTED_PLACE_VERBS: &[&str] =
    &[REQUEST_OPENING_VERB, "people.accept", "pack.list_verbs"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis<'a> {
    Whole,
    One(&'a str),
}

impl Axis<'_> {
    fn is_inside(self, bound: Self) -> bool {
        match (self, bound) {
            (_, Axis::Whole) => true,
            (Axis::One(req), Axis::One(bnd)) => req == bnd,
            (Axis::Whole, Axis::One(_)) => false,
        }
    }

    fn canonical_json(self) -> String {
        match self {
            Axis::Whole => "\"Whole\"".into(),
            Axis::One(id) => format!("{{\"One\":{}}}", json!(id)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PlaceObj<'a> {
    world: &'a str,
    facet: Axis<'a>,
    relationship: Axis<'a>,
    project: Axis<'a>,
}

impl PlaceObj<'_> {
    fn is_inside(&self, bound: &Self) -> bool {
        self.world == bound.world
            && self.facet.is_inside(bound.facet)
            && self.relationship.is_inside(bound.relationship)
            && self.project.is_inside(bound.project)
    }

    fn canonical_json(&self) -> String {
        format!(
            "{{\"facet\":{},\"project\":{},\"relationship\":{},\"world\":{}}}",
            self.facet.canonical_json(),
            self.project.canonical_json(),
            self.relationship.canonical_json(),
            json!(self.world),
        )
    }
}

fn valid_id(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 128
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn parse_axis(value: &Value) -> Option<Axis<'_>> {
    match value {
        Value::String(word) if word == "Whole" => Some(Axis::Whole),
        Value::Object(obj) if obj.len() == 1 => {
            let one = obj.get("One")?.as_str()?;
            valid_id(one).then_some(Axis::One(one))
        }
        _ => None,
    }
}

fn parse_place(value: &Value) -> Option<PlaceObj<'_>> {
    let obj = value.as_object()?;
    if obj.len() != 4 {
        return None;
    }
    let world = obj.get("world")?.as_str().filter(|id| valid_id(id))?;
    let facet = parse_axis(obj.get("facet")?)?;
    let relationship = parse_axis(obj.get("relationship")?)?;
    let project = parse_axis(obj.get("project")?)?;
    Some(PlaceObj {
        world,
        facet,
        relationship,
        project,
    })
}

/// Validates and canonicalizes both `requested` and `bound` as strict 4-axis Oneiron places and enforces that
/// `requested` lies inside `bound` (C-1 & H-5). Returns `(bound_canonical_json, requested_canonical_json)` or `None`
/// (fail-closed) for malformed objects, unknown extra keys, or any escape outside `bound`.
pub(crate) fn canonical_contained_place(
    requested: &Value,
    bound: &Value,
) -> Option<(String, String)> {
    let req = parse_place(requested)?;
    let bnd = parse_place(bound)?;
    if !req.is_inside(&bnd) {
        return None;
    }
    Some((bnd.canonical_json(), req.canonical_json()))
}

/// Which seat asked for which place: the door, the seat key (format and bytes), the seat's bound place and the
/// place asked, each as canonical JSON text.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct PlaceAsked {
    pub(crate) door: std::path::PathBuf,
    pub(crate) key: (u8, [u8; 32]),
    pub(crate) bound: String,
    pub(crate) asked: String,
}

/// The Gate's recent yeses and nos for one seat, each bounded and with the moment it was given.
#[derive(Default)]
pub(crate) struct GrantedPlaces {
    yes: BTreeMap<PlaceAsked, Instant>,
    no: BTreeMap<PlaceAsked, Instant>,
}

fn evict_and_insert(
    map: &mut BTreeMap<PlaceAsked, Instant>,
    asked: PlaceAsked,
    now: Instant,
    ttl: Duration,
    max: usize,
) {
    if !map.contains_key(&asked) && map.len() >= max {
        map.retain(|_, at| now.saturating_duration_since(*at) < ttl);
        while map.len() >= max {
            let Some(oldest) = map
                .iter()
                .min_by_key(|(_, at)| **at)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            map.remove(&oldest);
        }
    }
    map.insert(asked, now);
}

impl GrantedPlaces {
    /// Looks up a fresh cached decision for `asked` at `now` (`Some(true)` = yes, `Some(false)` = no, `None` = miss;
    /// stale entries are dropped).
    pub(crate) fn lookup(&mut self, asked: &PlaceAsked, now: Instant) -> Option<bool> {
        if let Some(at) = self.yes.get(asked).copied() {
            if now.saturating_duration_since(at) < GRANTED_PLACE_TTL {
                return Some(true);
            }
            self.yes.remove(asked);
        }
        if let Some(at) = self.no.get(asked).copied() {
            if now.saturating_duration_since(at) < DENIED_PLACE_TTL {
                return Some(false);
            }
            self.no.remove(asked);
        }
        None
    }

    /// Keeps a yes or no for `asked` given at `now`, within its bounded capacity: stale entries go first, then oldest.
    pub(crate) fn keep(&mut self, asked: PlaceAsked, granted: bool, now: Instant) {
        if granted {
            self.no.remove(&asked);
            evict_and_insert(
                &mut self.yes,
                asked,
                now,
                GRANTED_PLACE_TTL,
                MAX_GRANTED_PLACES,
            );
        } else {
            self.yes.remove(&asked);
            evict_and_insert(
                &mut self.no,
                asked,
                now,
                DENIED_PLACE_TTL,
                MAX_DENIED_PLACES,
            );
        }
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
pub(crate) fn grants_any_verb(output: Option<&Value>) -> bool {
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

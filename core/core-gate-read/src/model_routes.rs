//! Reading, validating, fingerprinting and previewing `scope.model_routes`.
//!
//! One recorded Vault Setting (`scope.model_routes`) governs external model sends. Home paths
//! ([`Destination::Home`]) are never external sends and carry whole-world `SEALED` bounds for
//! just the proved reader-visible worlds. External paths ([`Destination::External`]) read only a
//! settled, actual Vault row of `scope.model_routes`, parse the entire map strictly on every use,
//! require an exact route and target match, restrict carries to proved reader-visible places, and
//! return the Vault row's version as revision evidence only when at least one effective carry
//! remains.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_memory::index::WORK_VECTOR;
use core_pack::CORE;
use core_rows::scope::{Axis, Place, level};
use core_rows::store::View;
use core_scope::route::{Carry, Route};
use core_setting::{KeyTable, ReadAt, SettingPlace, SlotStanding, Source, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The Vault Setting key holding external model route selections.
pub const KEY_MODEL_ROUTES: Name = Name::new("scope.model_routes");

/// The fingerprint purpose of a canonical external model target.
pub const PURPOSE_TARGET: Purpose = Purpose::new("gate.model_route_target");

/// Credential-free description of an external model endpoint for [`target`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Endpoint<'a> {
    pub provider: &'a str,
    pub filler: &'a str,
    pub codec: &'a str,
    pub scheme: &'a str,
    pub host: &'a str,
    pub port: u16,
    pub base_path: &'a str,
    pub account: Option<&'a str>,
    pub custody: Option<&'a str>,
    pub server: Option<(&'a str, &'a str, Id)>,
}

/// Gate-proved channel identity for a model call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Destination {
    /// Proved in-process, authenticated same-machine runtime, or live authenticated paired
    /// machine.
    Home,
    /// External endpoint identified by its canonical [`target`] fingerprint.
    External(Id),
}

struct RouteEntry {
    target: Id,
    carries: Vec<Carry>,
}

/// Canonical fingerprint of one external model endpoint bound to `route`.
pub fn target(route: &Name, endpoint: &Endpoint<'_>) -> Id {
    let port = endpoint.port.to_le_bytes();
    let (account_tag, account_ref) = optional_bytes(endpoint.account);
    let (custody_tag, custody_ref) = optional_bytes(endpoint.custody);
    let server_digest = endpoint.server.map(|(_, _, digest)| digest.to_stored());
    let (server_tag, server_key, server_name, server_digest_bytes) =
        server_parts(endpoint.server, server_digest.as_ref());
    let parts: [&[u8]; 16] = [
        route.as_str().as_bytes(),
        endpoint.provider.as_bytes(),
        endpoint.filler.as_bytes(),
        endpoint.codec.as_bytes(),
        endpoint.scheme.as_bytes(),
        endpoint.host.as_bytes(),
        &port,
        endpoint.base_path.as_bytes(),
        account_tag,
        account_ref,
        custody_tag,
        custody_ref,
        server_tag,
        server_key,
        server_name,
        server_digest_bytes,
    ];
    Id::of(PURPOSE_TARGET, &parts)
}

/// Resolves the [`Route`] and effective external selection revision evidence from one snapshot.
pub fn read(
    view: &dyn View,
    keys: &KeyTable,
    route: &Name,
    destination: Destination,
    visible: &[Place],
) -> (Route, Option<Id>) {
    match destination {
        Destination::Home => (home_route(route, visible), None),
        Destination::External(expected_target) => {
            read_external(view, keys, route, expected_target, visible)
        }
    }
}

/// Validates and previews replacing `route`'s entry in `current` with canonical `Place`-ordered
/// `bounds` (omitted floor defaults to PRIVATE) and lists the distinct persons sharing `route`.
pub fn preview(
    current: &Value,
    route: &Name,
    target: Id,
    bounds: &[(Place, Option<u8>)],
    users: &[(Id, Name)],
) -> Option<(Value, Vec<Id>)> {
    if !is_derived_route_name(route) {
        return None;
    }
    parse_routes_map(current)?;
    let mut authored = prepare_authored_bounds(bounds)?;
    authored.sort_by_key(|(place, _, _)| *place);
    let carries: Vec<Carry> = authored
        .iter()
        .map(|(bound, _, floor)| Carry {
            bound: *bound,
            floor: *floor,
        })
        .collect();
    if has_conflict(&carries) {
        return None;
    }
    let mut proposed = current.as_map()?.clone();
    proposed.insert(route.as_str().to_string(), encode_entry(target, &authored));
    let shared: BTreeSet<Id> = users
        .iter()
        .filter(|(_, user_route)| user_route == route)
        .map(|(person, _)| *person)
        .collect();
    Some((Value::Map(proposed), shared.into_iter().collect()))
}

fn optional_bytes(value: Option<&str>) -> (&'static [u8], &[u8]) {
    match value {
        None => (&[0], &[]),
        Some(text) => (&[1], text.as_bytes()),
    }
}

fn server_parts<'a>(
    server: Option<(&'a str, &'a str, Id)>,
    digest: Option<&'a [u8; 33]>,
) -> (&'static [u8], &'a [u8], &'a [u8], &'a [u8]) {
    match (server, digest) {
        (Some((key, name, _)), Some(digest)) => {
            (&[1], key.as_bytes(), name.as_bytes(), digest.as_slice())
        }
        _ => (&[0], &[], &[], &[]),
    }
}

fn empty_route(route: &Name) -> Route {
    Route {
        name: route.clone(),
        carries: Vec::new(),
    }
}

fn home_route(route: &Name, visible: &[Place]) -> Route {
    let worlds: BTreeSet<Id> = visible.iter().map(|place| place.world).collect();
    let carries = worlds
        .into_iter()
        .map(|world| Carry {
            bound: Place::whole_world(world),
            floor: level::SEALED,
        })
        .collect();
    Route {
        name: route.clone(),
        carries,
    }
}

fn read_external(
    view: &dyn View,
    keys: &KeyTable,
    route: &Name,
    expected_target: Id,
    visible: &[Place],
) -> (Route, Option<Id>) {
    match external_selection(view, keys, route, expected_target, visible) {
        Some((carries, revision)) => (
            Route {
                name: route.clone(),
                carries,
            },
            Some(revision),
        ),
        None => (empty_route(route), None),
    }
}

fn external_selection(
    view: &dyn View,
    keys: &KeyTable,
    route: &Name,
    expected_target: Id,
    visible: &[Place],
) -> Option<(Vec<Carry>, Id)> {
    if keys.owner_of(&KEY_MODEL_ROUTES) != Some(&CORE) {
        return None;
    }
    let in_force =
        core_setting::value_in_force(view, keys, &KEY_MODEL_ROUTES, &ReadAt::vault()).ok()?;
    let settled = in_force.source == Source::Row(SettingPlace::Vault)
        && in_force.standing == SlotStanding::Settled;
    let row = settled
        .then(|| {
            view.get(&core_setting::value_row_key(
                &KEY_MODEL_ROUTES,
                &SettingPlace::Vault,
            ))
        })
        .flatten()?;
    let mut routes = parse_routes_map(&in_force.value)?;
    let entry = routes.remove(route)?;
    (entry.target == expected_target)
        .then(|| restrict_to_visible(&entry.carries, visible))
        .filter(|carries| !carries.is_empty())
        .map(|carries| (carries, row.version()))
}

fn restrict_to_visible(carries: &[Carry], visible: &[Place]) -> Vec<Carry> {
    let unique: BTreeSet<(Place, u8)> = carries
        .iter()
        .flat_map(|carry| {
            visible.iter().filter_map(|place| {
                carry
                    .bound
                    .stricter(place)
                    .map(|bound| (bound, carry.floor))
            })
        })
        .collect();
    unique
        .into_iter()
        .map(|(bound, floor)| Carry { bound, floor })
        .collect()
}

fn is_derived_route_name(name: &Name) -> bool {
    let text = name.as_str();
    text.starts_with("model.route.")
        || text.starts_with("model.clone.")
        || text.starts_with("model.train.")
        || *name == WORK_VECTOR
}

fn parse_routes_map(value: &Value) -> Option<BTreeMap<Name, RouteEntry>> {
    value
        .as_map()?
        .iter()
        .map(|(raw_name, raw_entry)| {
            let name = Name::parse(raw_name).ok()?;
            if !is_derived_route_name(&name) {
                return None;
            }
            let entry = parse_entry(raw_entry)?;
            Some((name, entry))
        })
        .collect()
}

fn parse_entry(value: &Value) -> Option<RouteEntry> {
    let map = value.as_map()?;
    if map.len() != 2 {
        return None;
    }
    let target = parse_id(map.get("target")?.as_text()?)?;
    let list = map.get("bounds")?.as_list()?;
    let carries: Vec<Carry> = list.iter().map(parse_bound).collect::<Option<_>>()?;
    if has_conflict(&carries) {
        return None;
    }
    Some(RouteEntry { target, carries })
}

fn parse_bound(value: &Value) -> Option<Carry> {
    let map = value.as_map()?;
    let expected_fields = if map.contains_key("floor") { 5 } else { 4 };
    if map.len() != expected_fields {
        return None;
    }
    let world = parse_id(map.get("world")?.as_text()?)?;
    let facet = parse_axis(map.get("facet")?.as_text()?)?;
    let relationship = parse_axis(map.get("relationship")?.as_text()?)?;
    let project = parse_axis(map.get("project")?.as_text()?)?;
    let floor = match map.get("floor") {
        None => level::PRIVATE,
        Some(v) => parse_floor(v)?,
    };
    Some(Carry {
        bound: Place {
            world,
            facet,
            relationship,
            project,
        },
        floor,
    })
}

fn parse_id(text: &str) -> Option<Id> {
    let bytes = core_base::hex::decode::<33>(text)?;
    Id::from_stored(&bytes)
}

fn parse_axis(text: &str) -> Option<Axis> {
    if text == "*" {
        return Some(Axis::Whole);
    }
    parse_id(text).map(Axis::One)
}

fn is_valid_band(band: u8) -> bool {
    matches!(
        band,
        level::PUBLIC | level::PRIVATE | level::SENSITIVE | level::RESTRICTED | level::SEALED
    )
}

fn parse_floor(value: &Value) -> Option<u8> {
    let raw = value.as_int()?;
    let band = u8::try_from(raw).ok()?;
    is_valid_band(band).then_some(band)
}

fn bounds_conflict(a: &Carry, b: &Carry) -> bool {
    a.bound == b.bound || (a.floor != b.floor && a.bound.stricter(&b.bound).is_some())
}

fn has_conflict(carries: &[Carry]) -> bool {
    carries
        .iter()
        .enumerate()
        .any(|(i, a)| carries[i + 1..].iter().any(|b| bounds_conflict(a, b)))
}

fn prepare_authored_bounds(bounds: &[(Place, Option<u8>)]) -> Option<Vec<(Place, Option<u8>, u8)>> {
    bounds
        .iter()
        .map(|(place, floor)| {
            let effective = match floor {
                None => level::PRIVATE,
                Some(band) if is_valid_band(*band) => *band,
                Some(_) => return None,
            };
            Some((*place, *floor, effective))
        })
        .collect()
}

fn encode_axis(axis: Axis) -> String {
    match axis {
        Axis::Whole => "*".to_string(),
        Axis::One(id) => id.to_hex(),
    }
}

fn encode_bound(place: Place, floor: Option<u8>) -> Value {
    let mut map = BTreeMap::new();
    map.insert("world".to_string(), Value::Text(place.world.to_hex()));
    map.insert("facet".to_string(), Value::Text(encode_axis(place.facet)));
    map.insert(
        "relationship".to_string(),
        Value::Text(encode_axis(place.relationship)),
    );
    map.insert(
        "project".to_string(),
        Value::Text(encode_axis(place.project)),
    );
    if let Some(band) = floor {
        map.insert("floor".to_string(), Value::Int(i64::from(band)));
    }
    Value::Map(map)
}

fn encode_entry(target: Id, bounds: &[(Place, Option<u8>, u8)]) -> Value {
    let list = bounds
        .iter()
        .map(|(place, floor, _)| encode_bound(*place, *floor))
        .collect();
    let mut map = BTreeMap::new();
    map.insert("target".to_string(), Value::Text(target.to_hex()));
    map.insert("bounds".to_string(), Value::List(list));
    Value::Map(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_rows::scope::Moment;
    use core_rows::store::{Change, Stamp};
    use core_setting::{CompareRule, KeyDecl, first_commit, set};
    use core_store::Store;

    fn test_id(label: &str) -> Id {
        Id::of(Purpose::new("test.model_routes.unit"), &[label.as_bytes()])
    }

    #[test]
    fn work_vector_route_previews_and_reads_for_exact_external_target() {
        let endpoint = Endpoint {
            provider: "remote-embed",
            filler: "wire_embed",
            codec: "openai.embed",
            scheme: "https",
            host: "embed.example.test",
            port: 443,
            base_path: "/v1",
            account: Some("acct"),
            custody: Some("custody"),
            server: None,
        };
        let expected_target = target(&WORK_VECTOR, &endpoint);
        let other_target = target(
            &WORK_VECTOR,
            &Endpoint {
                host: "other.example.test",
                ..endpoint
            },
        );
        let permitted = Place::whole_world(test_id("permitted"));
        let unlisted = Place::whole_world(test_id("unlisted"));

        let empty = Value::Map(BTreeMap::new());
        let (authored, _) = preview(
            &empty,
            &WORK_VECTOR,
            expected_target,
            &[(permitted, None)],
            &[],
        )
        .expect("WORK_VECTOR is an admitted model route name");

        let (store, mut writer) = Store::open_in_memory();
        let decl = KeyDecl::new(
            KEY_MODEL_ROUTES,
            empty.clone(),
            empty,
            CompareRule::NotComparable,
        );
        let keys = KeyTable::build([(CORE, decl.risky())]).expect("keys");
        let stamp = |at| Stamp {
            who: test_id("owner"),
            when: Moment(at),
            basis: test_id("basis"),
            machine: test_id("machine"),
        };
        let init = first_commit(&keys);
        if !init.is_empty() {
            writer
                .apply(Change::from_batch(init, &stamp(1)))
                .expect("init");
        }
        let batch = set(
            &store.snapshot(),
            &keys,
            &KEY_MODEL_ROUTES,
            SettingPlace::Vault,
            authored,
        )
        .expect("set model_routes");
        writer
            .apply(Change::from_batch(batch, &stamp(2)))
            .expect("apply");

        let snap = store.snapshot();
        let (route, rev) = read(
            &snap,
            &keys,
            &WORK_VECTOR,
            Destination::External(expected_target),
            &[permitted, unlisted],
        );
        assert!(rev.is_some());
        assert_eq!(
            route.carries,
            vec![Carry {
                bound: permitted,
                floor: level::PRIVATE
            }]
        );
        assert!(route.may_carry(&permitted, level::PRIVATE));
        assert!(!route.may_carry(&permitted, level::SENSITIVE));
        assert!(!route.may_carry(&unlisted, level::PUBLIC));

        let (wrong_route, wrong_rev) = read(
            &snap,
            &keys,
            &WORK_VECTOR,
            Destination::External(other_target),
            &[permitted],
        );
        assert!(wrong_rev.is_none());
        assert!(wrong_route.carries.is_empty());
    }
}

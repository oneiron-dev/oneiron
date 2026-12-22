//! One release candidate: its filing, the parts the Owner requires at its place, and its three rows.
#![allow(dead_code)]

use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::base::{Id, Purpose, hex};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Place};
use pack_release::filing::{Filing, Manifest, Part, ResultKind, Verdict};
use pack_release::requirements::place_key;

pub fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.release"), &[label.as_bytes()])
}

pub fn digest(label: &str) -> String {
    hex::encode(&file_hash(label.as_bytes()))
}

pub fn place() -> Place {
    Place {
        world: id("world"),
        facet: Axis::One(id("facet")),
        relationship: Axis::One(id("relationship")),
        project: Axis::One(id("project")),
    }
}

/// The Owner's required parts at each of these places.
pub fn policy(places: &[(Place, &[&str])]) -> Value {
    let list = |names: &[&str]| {
        names
            .iter()
            .map(|name| Value::Text(name.to_string()))
            .collect()
    };
    let places = places
        .iter()
        .map(|(at, names)| (place_key(*at), Value::List(list(names))));
    Value::Map(places.collect())
}

/// A clean filing of `parts` at `at`, whose every digest is of `label`.
pub fn filing(at: Place, request: Id, publisher: Id, label: &str, parts: &[&str]) -> Filing {
    let of = |what: &str| digest(&format!("{label}:{what}"));
    let part = |name: &&str| Part {
        name: name.to_string(),
        digest: of(name),
    };
    let manifest = Manifest {
        request,
        asker: id("asker"),
        source: of("source"),
        publisher,
        under: vec![id("first"), id("second")],
        target: of("target"),
        audience: of("audience"),
        payload: of("payload"),
        parts: parts.iter().map(part).collect(),
    };
    judged(at, manifest, ResultKind::Clean)
}

/// The filing of this manifest with its verdict.
pub fn judged(at: Place, manifest: Manifest, result: ResultKind) -> Filing {
    let verdict = Verdict {
        manifest: manifest.digest_at(at).unwrap(),
        result,
    };
    Filing { manifest, verdict }
}

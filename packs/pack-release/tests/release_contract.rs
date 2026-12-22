//! What a release filing is: the place it is of, the parts required there, the bytes it is told in and the digest a
//! verdict names.

mod laboratory;

use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::base::hex;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Place};
use laboratory::*;
use pack_release::admission::{Pair, covered};
use pack_release::filing::{Filing, Manifest, ResultKind};
use pack_release::requirements::{key, place_key, required};

#[test]
fn place_and_manifest() {
    let (at, world) = (place(), Place::whole_world(place().world));
    assert_eq!(place_key(world), format!("{}:*:*:*", world.world.to_hex()));

    // The list of the very place, in order; none is no policy, and an empty one is one.
    assert_eq!(required(at, &key().default), None);
    let both = policy(&[(world, &[]), (at, &["z-9", "a_b"])]);
    assert_eq!(required(world, &both), Some(vec![]));
    assert_eq!(required(at, &both).unwrap(), ["a_b", "z-9"]);
    let missing = |change: fn(&mut Place)| {
        let mut other = at;
        change(&mut other);
        let there = policy(&[(other, &[])]);
        assert_eq!(
            (required(other, &there), required(at, &there)),
            (Some(vec![]), None)
        );
        other
    };
    let others = [
        missing(|at| at.world = id("another")),
        missing(|at| at.facet = Axis::Whole),
        missing(|at| at.relationship = Axis::Whole),
        missing(|at| at.project = Axis::Whole),
    ];
    let text = |text: &str| Value::Text(text.into());
    for bad in [text("a"), text(""), text("a.b"), Value::Int(1)] {
        let list = Value::List(vec![text("a"), bad]);
        assert_eq!(
            required(at, &Value::Map([(place_key(at), list)].into())),
            None
        );
    }

    // A verdict covers one place's manifest, whole and clean.
    let filing = filing(at, id("request"), id("publisher"), "one", &["z-9", "a_b"]);
    assert!(filing.well_formed_at(at) && covered(at, &filing));
    assert!(
        others
            .iter()
            .all(|other| filing.well_formed_at(*other) && !covered(*other, &filing))
    );
    for result in [ResultKind::Hit, ResultKind::Unknown] {
        let unclean = judged(at, filing.manifest.clone(), result);
        assert!(unclean.well_formed_at(at) && !covered(at, &unclean));
    }
    let mut other = filing.clone();
    other.verdict.manifest = "11".repeat(32);
    assert!(other.well_formed_at(at) && !covered(at, &other));
    other.verdict.manifest = "FF".repeat(32);
    assert!(!other.well_formed_at(at));

    // The digest is of the place and every field, in any order of the parts.
    let told = filing.manifest.digest_at(at).unwrap();
    let mut sorted = filing.manifest.clone();
    sorted.parts.reverse();
    let bytes = postcard::to_allocvec(&("release.manifest", at, &sorted)).unwrap();
    assert_eq!(told, hex::encode(&file_hash(&bytes)));
    let after = |change: fn(&mut Manifest)| {
        let mut manifest = filing.manifest.clone();
        change(&mut manifest);
        manifest.digest_at(at)
    };
    for change in [
        after(|m| m.parts.reverse()),
        after(|m| m.under.reverse()),
        after(|m| m.payload = "bb".repeat(32)),
        after(|m| m.parts[0].name = "more".into()),
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(change.1.as_ref() == Some(&told), change.0 == 0);
    }
    for bad in [
        after(|m| m.source = "AA".repeat(32)),
        after(|m| m.target = "00".repeat(33)),
        after(|m| m.payload = "gg".repeat(32)),
        after(|m| m.parts[1].name = m.parts[0].name.clone()),
        after(|m| m.parts[0].name.clear()),
        after(|m| m.parts[0].name = "a/b".into()),
    ] {
        assert_eq!(bad, None);
    }

    // The bytes field by field, which a round trip alone would not hold, and no field that is not declared.
    let m = &filing.manifest;
    let parts: Vec<_> = m
        .parts
        .iter()
        .map(|part| (&part.name, &part.digest))
        .collect();
    let digests = (&m.target, &m.audience, &m.payload, parts);
    let fields = (
        (m.request, m.asker, &m.source, m.publisher, &m.under),
        digests,
    );
    let verdict = (&filing.verdict.manifest, &filing.verdict.result);
    let bytes = postcard::to_allocvec(&filing).unwrap();
    assert_eq!(bytes, postcard::to_allocvec(&(fields, verdict)).unwrap());
    let kinds = [ResultKind::Clean, ResultKind::Hit, ResultKind::Unknown];
    assert_eq!(postcard::to_allocvec(&kinds).unwrap(), [0, 1, 2]);
    for path in ["", "/manifest", "/manifest/parts/0", "/verdict"] {
        let mut more = serde_json::to_value(&filing).unwrap();
        more.pointer_mut(path).unwrap()["other"] = true.into();
        assert!(serde_json::from_value::<Filing>(more).is_err());
    }
    let pair = serde_json::json!({"request": id("a"), "revision": id("b"), "other": true});
    assert!(serde_json::from_value::<Pair>(pair).is_err());
}

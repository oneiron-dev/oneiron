use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::base::register::Name;
use core_pack_api::base::{Id, Purpose, hex};
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Value};
use core_pack_api::rows::memory::{RecordBody, RecordId, Source, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::{Axis, Moment, Place, level};
use core_pack_api::rows::store::{Draft, Row, RowKey, Stamp, View};
use pack_release::admission::{Pair, covered};
use pack_release::filing::{Filing, Manifest, Part, ResultKind, Verdict};
use pack_release::requirements::{REQUIRED, key, place_key, required};
use pack_release::rows::{
    Current, DETAIL, Detail, HEAD, Head, RECORD, current, detail_key, head_key,
};
use std::cell::RefCell;
use std::collections::BTreeMap;

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.release"), &[label.as_bytes()])
}

#[test]
fn place_and_manifest() {
    let place = Place {
        world: id("world"),
        facet: Axis::One(id("facet")),
        relationship: Axis::One(id("relationship")),
        project: Axis::One(id("project")),
    };
    let manifest = Manifest {
        request: id("request"),
        asker: id("asker"),
        source: "01".repeat(32),
        publisher: id("publisher"),
        under: vec![id("first"), id("second")],
        target: "ab".repeat(32),
        audience: "cd".repeat(32),
        payload: "ef".repeat(32),
        parts: vec![
            Part {
                name: "z-9".into(),
                digest: "77".repeat(32),
            },
            Part {
                name: "a_b".into(),
                digest: "77".repeat(32),
            },
        ],
    };
    let verdict = Verdict {
        manifest: manifest.digest_at(place).unwrap(),
        result: ResultKind::Clean,
    };
    let filing = Filing { manifest, verdict };
    let pair = Pair {
        request: filing.manifest.request,
        revision: id("revision"),
    };
    check_requirements(place);
    check_scope(place, &filing);
    check_wire(&pair, &filing);
    check_digest(place, &filing.manifest);
    check_coverage(place, &filing);
    check_current(place, pair, filing);
}

fn check_requirements(place: Place) {
    let decl = key();
    assert_eq!(decl.name, REQUIRED);
    assert_eq!(decl.places, [PlaceKind::Vault]);
    assert_eq!(decl.set_by, SetBy::Risky);
    assert_eq!(decl.rule, CompareRule::NotComparable);
    assert_eq!(decl.default, Value::Map(BTreeMap::new()));
    assert_eq!(decl.default, decl.strictest);
    assert_eq!(required(place, &decl.default), None);
    assert_eq!(required(place, &Value::List(vec![])), None);

    let world = Place::whole_world(place.world);
    let point = place_key(place);
    let axes = ["world", "facet", "relationship", "project"];
    assert_eq!(point, axes.map(|s| id(s).to_hex()).join(":"));
    assert_eq!(place_key(world), format!("{}:*:*:*", world.world.to_hex()));
    let mut map = BTreeMap::from([(place_key(world), Value::List(vec![]))]);
    assert_eq!(required(place, &Value::Map(map.clone())), None);
    let names = vec![Value::Text("z-9".into()), Value::Text("a_b".into())];
    map.insert(point.clone(), Value::List(names));
    let configured = Value::Map(map);
    assert_eq!(required(world, &configured), Some(vec![]));
    assert_eq!(required(place, &configured).unwrap(), ["a_b", "z-9"]);

    let at_point = |v| Value::Map(BTreeMap::from([(point.clone(), v)]));
    let a = Value::Text("a".into());
    assert_eq!(required(place, &at_point(a.clone())), None);
    for bad in [
        a.clone(),
        Value::Text("".into()),
        Value::Text("a.b".into()),
        Value::Int(1),
    ] {
        let value = at_point(Value::List(vec![a.clone(), bad]));
        assert_eq!(required(place, &value), None);
    }
}

fn check_scope(place: Place, filing: &Filing) {
    let mut alternatives = [place; 4];
    alternatives[0].world = id("another world");
    alternatives[1].facet = Axis::Whole;
    alternatives[2].relationship = Axis::Whole;
    alternatives[3].project = Axis::Whole;
    for other in alternatives {
        let config = Value::Map(BTreeMap::from([(place_key(other), Value::List(vec![]))]));
        assert_eq!(required(other, &config), Some(vec![]));
        assert_eq!(required(place, &config), None);
        assert!(filing.well_formed_at(other));
        assert!(!covered(other, filing));
    }
}

fn check_wire(pair: &Pair, filing: &Filing) {
    let bytes = postcard::to_allocvec(pair).unwrap();
    let ids = (pair.request, pair.revision);
    assert_eq!(bytes, postcard::to_allocvec(&ids).unwrap());
    assert_eq!(&postcard::from_bytes::<Pair>(&bytes).unwrap(), pair);
    let bytes = postcard::to_allocvec(filing).unwrap();
    assert_eq!(&postcard::from_bytes::<Filing>(&bytes).unwrap(), filing);

    // A round trip alone would not catch two fields trading places on both sides.
    let m = &filing.manifest;
    let parts: Vec<_> = m.parts.iter().map(|p| (&p.name, &p.digest)).collect();
    let fields = (
        m.request,
        m.asker,
        &m.source,
        m.publisher,
        &m.under,
        &m.target,
        &m.audience,
        &m.payload,
        parts,
    );
    let verdict = (&filing.verdict.manifest, &filing.verdict.result);
    assert_eq!(bytes, postcard::to_allocvec(&(fields, verdict)).unwrap());
    let kinds = [ResultKind::Clean, ResultKind::Hit, ResultKind::Unknown];
    assert_eq!(postcard::to_allocvec(&kinds).unwrap(), [0, 1, 2]);

    // Postcard is positional. Use a named form to try undeclared fields at the door.
    let mut input = serde_json::to_value(pair).unwrap();
    assert_eq!(input["request"], pair.request.to_hex());
    input["other"] = true.into();
    assert!(serde_json::from_value::<Pair>(input).is_err());
    for path in ["", "/manifest", "/manifest/parts/0", "/verdict"] {
        let mut input = serde_json::to_value(filing).unwrap();
        input.pointer_mut(path).unwrap()["other"] = true.into();
        assert!(serde_json::from_value::<Filing>(input).is_err());
    }
}

fn check_digest(place: Place, manifest: &Manifest) {
    let digest = manifest.digest_at(place).unwrap();
    let mut sorted = manifest.clone();
    sorted.parts.reverse();
    let bytes = postcard::to_allocvec(&("release.manifest", place, &sorted)).unwrap();
    assert_eq!(digest, hex::encode(&file_hash(&bytes)));
    assert_eq!(digest, sorted.digest_at(place).unwrap());
    let other = Place {
        project: Axis::Whole,
        ..place
    };
    assert_ne!(digest, manifest.digest_at(other).unwrap());

    let changed = |edit: fn(&mut Manifest)| {
        let mut copy = manifest.clone();
        edit(&mut copy);
        assert_ne!(digest, copy.digest_at(place).unwrap());
    };
    changed(|m| m.request = id("new"));
    changed(|m| m.asker = id("new"));
    changed(|m| m.source = "bb".repeat(32));
    changed(|m| m.publisher = id("new"));
    changed(|m| m.under.reverse());
    changed(|m| m.under.clear());
    changed(|m| m.target = "bb".repeat(32));
    changed(|m| m.audience = "bb".repeat(32));
    changed(|m| m.payload = "bb".repeat(32));
    changed(|m| m.parts.clear());
    changed(|m| m.parts[0].digest = "bb".repeat(32));
    changed(|m| m.parts[0].name = "more".into());

    let invalid = |edit: fn(&mut Manifest)| {
        let mut copy = manifest.clone();
        edit(&mut copy);
        assert_eq!(copy.digest_at(place), None);
    };
    invalid(|m| m.source = "AA".repeat(32));
    invalid(|m| m.target = "00".repeat(33));
    invalid(|m| m.audience = "00".repeat(31));
    invalid(|m| m.payload = "gg".repeat(32));
    invalid(|m| m.parts[1].digest.clear());
    invalid(|m| m.parts[1].name = m.parts[0].name.clone());
    invalid(|m| m.parts[0].name.clear());
    invalid(|m| m.parts[0].name = "A".into());
    invalid(|m| m.parts[0].name = "a/b".into());
}

fn check_coverage(place: Place, filing: &Filing) {
    assert!(filing.well_formed_at(place));
    assert!(covered(place, filing));
    assert!(!covered(Place::whole_world(place.world), filing));
    let mut other = filing.clone();
    for result in [ResultKind::Hit, ResultKind::Unknown] {
        other.verdict.result = result;
        assert!(other.well_formed_at(place));
        assert!(!covered(place, &other));
    }
    other.verdict.result = ResultKind::Clean;
    other.verdict.manifest = "11".repeat(32);
    assert!(other.well_formed_at(place));
    assert!(!covered(place, &other));
    other.verdict.manifest = "FF".repeat(32);
    assert!(!other.well_formed_at(place));
    let mut malformed = filing.clone();
    malformed.manifest.source.clear();
    assert!(!malformed.well_formed_at(place));
    assert!(!covered(place, &malformed));
}

// A new scoped view per read, with no way to find a substitute for a withheld key.
struct Scoped<'a> {
    scope: Place,
    rows: &'a BTreeMap<RowKey, Row>,
    gets: RefCell<Vec<RowKey>>,
}

impl View for Scoped<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.gets.borrow_mut().push(key.clone());
        self.rows
            .get(key)
            .filter(|r| r.place.is_inside(&self.scope))
            .cloned()
    }

    fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
        panic!("current must not scan")
    }

    fn seq(&self) -> u64 {
        1
    }
}

/// Only the exact keys may be asked, never a scan or a wider key; a hit asks each of them.
fn read(
    rows: &BTreeMap<RowKey, Row>,
    scope: Place,
    at: Place,
    request: Id,
    exact: &[RowKey],
) -> Option<Current> {
    let view = Scoped {
        scope,
        rows,
        gets: RefCell::default(),
    };
    let result = current(&view, at, request);
    let gets = view.gets.into_inner();
    assert!(gets.iter().all(|key| exact.contains(key)), "{gets:?}");
    assert!(result.is_none() || exact.iter().all(|key| gets.contains(key)));
    result
}

fn check_misses(rows: &BTreeMap<RowKey, Row>, keys: &[RowKey; 3], place: Place, request: Id) {
    let world = Place::whole_world(place.world);
    let miss = |rows: &BTreeMap<_, _>| assert_eq!(read(rows, world, place, request, keys), None);
    for key in keys {
        let mut bad = rows.clone();
        let original = bad.remove(key).unwrap();
        miss(&bad);
        let mut wrong_place = original.clone();
        wrong_place.place = world;
        let mut wrong_kind = original;
        wrong_kind.kind = Name::new("other");
        for row in [wrong_place, wrong_kind] {
            bad.insert(key.clone(), row);
            miss(&bad);
        }
    }
    // The head and the detail are the typed values: a body that does not read exactly is a miss.
    let [head, _, detail] = keys;
    for key in [head, detail] {
        let mut trailing = rows[key].clone();
        trailing.body.push(0);
        let mut unreadable = rows[key].clone();
        unreadable.body.clear();
        for row in [trailing, unreadable] {
            let mut bad = rows.clone();
            bad.insert(key.clone(), row);
            miss(&bad);
        }
    }
}

fn check_current(place: Place, pair: Pair, filing: Filing) {
    let Pair { request, revision } = pair;
    let head = Head {
        revision,
        ready_by: None,
    };
    let detail = Detail {
        filing,
        required: vec!["z-9".into()],
    };
    let stamp = Stamp {
        who: id("filer"),
        when: Moment(10),
        basis: id("act"),
        machine: id("machine"),
    };
    let record = RecordBody {
        text: "filed".into(),
        fields: BTreeMap::new(),
        writer: Writer {
            id: stamp.who,
            class: WriterClass::Human,
        },
        source: Source::UserStated,
        level: level::PRIVATE,
    };
    let head_at = head_key(place, request);
    let record_at = record_key(RecordId(revision));
    let detail_at = detail_key(revision);
    assert_eq!(head_at.table, HEAD);
    assert_eq!(
        head_at.key,
        postcard::to_allocvec(&(place, request)).unwrap()
    );
    assert_eq!(detail_at.table, DETAIL);
    assert_eq!(
        detail_at.key,
        [revision.to_stored().as_slice(), b"/form"].concat()
    );
    let keys = [head_at.clone(), record_at.clone(), detail_at.clone()];
    let mut rows = BTreeMap::from([
        Draft::in_form(head_at, HEAD, place, &head)
            .unwrap()
            .stamped(&stamp),
        Draft::in_form(record_at, RECORD, place, &record)
            .unwrap()
            .stamped(&stamp),
        Draft::in_form(detail_at.clone(), DETAIL, place, &detail)
            .unwrap()
            .stamped(&stamp),
    ]);
    let world = Place::whole_world(place.world);
    let found = read(&rows, world, place, request, &keys).unwrap();
    assert_eq!(found.head, head);
    assert_eq!(found.detail, detail);
    assert_eq!(found.head_row, rows[&keys[0]]);
    assert_eq!(found.record_row, rows[&keys[1]]);
    assert_eq!(found.detail_row, rows[&keys[2]]);
    let other = id("different request");
    let at_other = [head_key(place, other)];
    assert_eq!(read(&rows, world, place, other, &at_other), None);
    let at_world = [head_key(world, request)];
    assert_eq!(read(&rows, world, world, request, &at_world), None);
    let hidden = Place {
        facet: Axis::One(id("another facet")),
        ..place
    };
    assert_eq!(read(&rows, hidden, place, request, &keys), None);

    check_misses(&rows, &keys, place, request);

    let mut wrong = detail;
    wrong.filing.manifest.request = other;
    let draft = Draft::in_form(detail_at.clone(), DETAIL, place, &wrong).unwrap();
    rows.insert(detail_at, draft.stamped(&stamp).1);
    assert_eq!(read(&rows, world, place, request, &keys), None);
}

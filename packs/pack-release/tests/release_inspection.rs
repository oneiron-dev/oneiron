use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::base::register::Name;
use core_pack_api::base::{Id, Purpose, hex};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordBody, RecordId, Source, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue, Sight, Window, level};
use core_pack_api::rows::store::{Draft, Row, RowKey, Stamp, View};
use core_pack_api::{ActContext, Answer};
use pack_release::filing::{Filing, Manifest, Part, ResultKind, Verdict};
use pack_release::inspection::{Inspection, Lookup, read};
use pack_release::requirements::{REQUIRED, place_key};
use pack_release::rows::{DETAIL, Detail, HEAD, Head, RECORD, detail_key, head_key};
use std::cell::RefCell;
use std::collections::BTreeMap;

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.release"), &[label.as_bytes()])
}

fn digest(text: &str) -> String {
    hex::encode(&file_hash(text.as_bytes()))
}

fn context() -> ActContext {
    let world = Place::whole_world(id("world"));
    let place = Place {
        project: Axis::One(id("project")),
        ..world
    };
    let reader = id("reader");
    let at = Moment(50);
    let live = Value::Map(BTreeMap::from([(place_key(place), Value::List(vec![]))]));
    ActContext {
        actor: Holder::person(reader),
        for_whom: Holder::person(reader),
        place,
        settings: BTreeMap::from([(REQUIRED, live)]),
        at,
        act: id("read"),
        scope: ScopeValue {
            reader,
            at,
            sights: vec![Sight {
                place: world,
                window: Window::ALWAYS,
                floor: level::PRIVATE,
            }],
        },
    }
}

#[derive(Default)]
struct Shown {
    rows: BTreeMap<RowKey, Row>,
    gets: RefCell<Vec<RowKey>>,
}

impl View for Shown {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.gets.borrow_mut().push(key.clone());
        self.rows.get(key).cloned()
    }

    fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
        panic!("inspection must not scan")
    }

    fn seq(&self) -> u64 {
        1
    }
}

fn candidate(place: Place, label: &str) -> Inspection {
    let manifest = Manifest {
        request: id("request"),
        asker: id("asker"),
        source: digest("source"),
        publisher: id("publisher"),
        under: vec![id("grant")],
        target: digest("target"),
        audience: digest("audience"),
        payload: digest(label),
        parts: ["extra", "report", "scan"]
            .map(|name| Part {
                name: name.into(),
                digest: digest(name),
            })
            .into(),
    };
    let verdict = Verdict {
        manifest: manifest.digest_at(place).unwrap(),
        result: ResultKind::Clean,
    };
    Inspection {
        filing: Filing { manifest, verdict },
        required: vec!["report".into(), "scan".into()],
        revision: id(label),
        filed_by: id("checker"),
        filed_at: Moment(10),
        ready_by: None,
    }
}

fn show(view: &mut Shown, place: Place, entry: &Inspection) {
    let request = entry.filing.manifest.request;
    let revision = entry.revision;
    let head = Head {
        revision,
        ready_by: entry.ready_by,
    };
    let detail = Detail {
        filing: entry.filing.clone(),
        required: entry.required.clone(),
    };
    let record = RecordBody {
        text: "filed".into(),
        fields: BTreeMap::new(),
        writer: Writer {
            id: id("writer"),
            class: WriterClass::Human,
        },
        source: Source::UserStated,
        level: level::PRIVATE,
    };
    let filed = Stamp {
        who: entry.filed_by,
        when: entry.filed_at,
        basis: id("file"),
        machine: id("machine"),
    };
    // Only the record stamp identifies the original filing.
    let other = Stamp {
        who: id("other"),
        when: Moment(30),
        basis: id("other act"),
        ..filed
    };
    view.rows.extend([
        Draft::in_form(head_key(place, request), HEAD, place, &head)
            .unwrap()
            .stamped(&other),
        Draft::in_form(record_key(RecordId(revision)), RECORD, place, &record)
            .unwrap()
            .stamped(&filed),
        Draft::in_form(detail_key(revision), DETAIL, place, &detail)
            .unwrap()
            .stamped(&other),
    ]);
}

#[test]
fn read_only_exact_current() {
    let cx = context();
    let mut view = Shown::default();
    let world = Place::whole_world(cx.place.world);
    show(&mut view, world, &candidate(world, "wider"));
    let mut first = candidate(cx.place, "first");
    first.filing.verdict.result = ResultKind::Hit;
    let mut next = candidate(cx.place, "next");
    next.ready_by = Some(next.filing.manifest.publisher);

    for expected in [first, next] {
        show(&mut view, cx.place, &expected);
        let request = expected.filing.manifest.request;
        let answer = read(&cx, &view, Lookup { request }).unwrap();
        assert_eq!(
            answer,
            Answer {
                output: postcard::to_allocvec(&expected).unwrap(),
                ..Answer::default()
            }
        );
        assert_eq!(
            view.gets.take(),
            [
                head_key(cx.place, request),
                record_key(RecordId(expected.revision)),
                detail_key(expected.revision),
            ]
        );
    }
}

#[test]
fn hidden_detail_is_missing() {
    let cx = context();
    let mut view = Shown::default();
    let lookup = Lookup {
        request: id("request"),
    };
    let missing = read(&cx, &view, lookup.clone()).unwrap_err();
    assert_eq!(missing.word, Name::new("release.missing"));
    let world = Place::whole_world(cx.place.world);
    show(&mut view, world, &candidate(world, "wider"));
    show(&mut view, cx.place, &candidate(cx.place, "previous"));
    let latest = candidate(cx.place, "latest");
    show(&mut view, cx.place, &latest);
    let keys = [
        head_key(cx.place, lookup.request),
        record_key(RecordId(latest.revision)),
        detail_key(latest.revision),
    ];
    assert_eq!(view.gets.take(), [head_key(cx.place, lookup.request)]);
    for key in &keys {
        let hidden = view.rows.remove(key).unwrap();
        assert_eq!(read(&cx, &view, lookup.clone()).unwrap_err(), missing);
        assert!(view.gets.take().iter().all(|k| keys.contains(k)));
        view.rows.insert(key.clone(), hidden);
    }
}

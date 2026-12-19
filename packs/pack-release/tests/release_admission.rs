use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::base::register::Name;
use core_pack_api::base::{Id, Purpose, hex};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordBody, RecordId, Source, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue, Sight, Window, level};
use core_pack_api::rows::store::{Draft, Expectation, Expected, Row, RowKey, Stamp, View, Want};
use core_pack_api::{ActContext, Answer};
use pack_release::admission::{Pair, Proposal, prepare};
use pack_release::filing::{Filing, Manifest, Part, ResultKind, Verdict};
use pack_release::requirements::{REQUIRED, place_key};
use pack_release::rows::{DETAIL, Detail, HEAD, Head, RECORD, detail_key, head_key};
use std::collections::BTreeMap;

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.release"), &[label.as_bytes()])
}

fn digest(label: &str) -> String {
    hex::encode(&file_hash(label.as_bytes()))
}

fn policy(place: Place, names: &[&str]) -> Value {
    let list = names
        .iter()
        .map(|name| Value::Text((*name).into()))
        .collect();
    Value::Map(BTreeMap::from([(place_key(place), Value::List(list))]))
}

fn fixture() -> (ActContext, Pair, Detail) {
    let place = Place {
        world: id("world"),
        facet: Axis::One(id("facet")),
        relationship: Axis::One(id("relationship")),
        project: Axis::One(id("project")),
    };
    let actor = Holder::person(id("publisher"));
    let at = Moment(20);
    let names = ["scan", "pictures", "evaluation-rows", "owner-card"];
    let cx = ActContext {
        actor,
        for_whom: actor,
        place,
        settings: BTreeMap::from([(REQUIRED, policy(place, &names))]),
        at,
        act: id("decision"),
        scope: ScopeValue {
            reader: actor.id,
            at,
            sights: vec![Sight {
                place,
                window: Window::ALWAYS,
                floor: level::PRIVATE,
            }],
        },
    };
    let pair = Pair {
        request: id("request"),
        revision: id("revision"),
    };
    let mut required = names.map(String::from).to_vec();
    required.sort();
    let parts = required
        .iter()
        .map(String::as_str)
        .chain(["supplement"])
        .map(|name| Part {
            name: name.into(),
            digest: digest(name),
        })
        .collect();
    let manifest = Manifest {
        request: pair.request,
        asker: id("asker"),
        source: digest("source"),
        publisher: actor.id,
        under: vec![id("first"), id("second")],
        target: digest("target"),
        audience: digest("audience"),
        payload: digest("payload"),
        parts,
    };
    let verdict = Verdict {
        manifest: manifest.digest_at(place).unwrap(),
        result: ResultKind::Clean,
    };
    let filing = Filing { manifest, verdict };
    (cx, pair, Detail { filing, required })
}

struct Shown(BTreeMap<RowKey, Row>);

impl View for Shown {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key).cloned()
    }

    fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
        panic!("admission must not scan")
    }

    fn seq(&self) -> u64 {
        1
    }
}

fn filed(place: Place, pair: &Pair, detail: &Detail) -> Shown {
    let stamp = Stamp {
        who: id("checker"),
        when: Moment(10),
        basis: id("filing"),
        machine: id("machine"),
    };
    let head = Head {
        revision: pair.revision,
        ready_by: None,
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
    let drafts = [
        Draft::in_form(head_key(place, pair.request), HEAD, place, &head),
        Draft::in_form(record_key(RecordId(pair.revision)), RECORD, place, &record),
        Draft::in_form(detail_key(pair.revision), DETAIL, place, detail),
    ];
    Shown(BTreeMap::from(drafts.map(|d| d.unwrap().stamped(&stamp))))
}

fn refused(cx: &ActContext, view: &Shown, pair: &Pair, word: &str) {
    let error = prepare(cx, view, pair.clone()).unwrap_err();
    assert_eq!(error.word.as_str(), word, "{}", error.why);
    assert!(!error.why.is_empty());
    assert!(!error.why.contains("supplement"));
    assert!(!error.why.contains(&digest("payload")));
}

#[test]
fn only_this_clean_complete_revision() {
    let (cx, pair, detail) = fixture();
    let view = filed(cx.place, &pair, &detail);
    assert!(prepare(&cx, &view, pair.clone()).is_ok());
    let other = Pair {
        request: id("other"),
        ..pair.clone()
    };
    refused(&cx, &view, &other, "release.missing");
    let old = Pair {
        revision: id("previous"),
        ..pair.clone()
    };
    refused(&cx, &view, &old, "release.stale");
    for key in view.0.keys() {
        let mut hidden = Shown(view.0.clone());
        hidden.0.remove(key);
        refused(&cx, &hidden, &pair, "release.missing");
    }

    let other = Holder::person(id("other"));
    let machine = Holder::machine(cx.actor.id);
    let pack = Holder::pack(cx.actor.id);
    for (actor, for_whom) in [
        (other, other),
        (machine, machine),
        (pack, pack),
        (cx.actor, other),
        (cx.actor, machine),
    ] {
        let wrong = ActContext {
            actor,
            for_whom,
            ..cx.clone()
        };
        refused(&wrong, &view, &pair, "release.publisher");
    }
    check_live_policy(&cx, &view, &pair);
    check_evidence(&cx, &pair, &detail);
    check_empty_requirements(cx, &pair, detail);
}

fn check_live_policy(cx: &ActContext, view: &Shown, pair: &Pair) {
    let mut live = cx.clone();
    live.settings.clear();
    refused(&live, view, pair, "release.policy");
    for off in [
        Value::Int(1),
        policy(Place::whole_world(cx.place.world), &["report"]),
        policy(cx.place, &["scan", "scan"]),
        policy(cx.place, &["bad/name"]),
    ] {
        live.settings.insert(REQUIRED, off);
        refused(&live, view, pair, "release.policy");
    }
    // Even a loosening or a change to names already present needs a new filing.
    for changed in [
        policy(cx.place, &[]),
        policy(cx.place, &["supplement"]),
        policy(cx.place, &["report"]),
    ] {
        live.settings.insert(REQUIRED, changed);
        refused(&live, view, pair, "release.stale");
    }
}

fn check_evidence(cx: &ActContext, pair: &Pair, detail: &Detail) {
    let reject = |changed: &Detail, word| {
        refused(cx, &filed(cx.place, pair, changed), pair, word);
    };
    let mut incomplete = detail.clone();
    incomplete
        .filing
        .manifest
        .parts
        .retain(|p| p.name != "pictures");
    incomplete.filing.verdict.manifest = incomplete.filing.manifest.digest_at(cx.place).unwrap();
    reject(&incomplete, "release.parts");

    let mut invalid = detail.clone();
    invalid.filing.verdict.manifest.clear();
    reject(&invalid, "release.invalid");
    let mut extra = detail.clone();
    let last = extra.filing.manifest.parts.last_mut().unwrap();
    assert_eq!(last.name, "supplement");
    last.digest = digest("other bytes");
    reject(&extra, "release.verdict");
    extra.filing.manifest.parts.last_mut().unwrap().name = "scan".into();
    reject(&extra, "release.invalid");

    let mut changed = detail.clone();
    changed.filing.manifest.under.reverse();
    reject(&changed, "release.verdict");
    for result in [ResultKind::Hit, ResultKind::Unknown] {
        let mut unclean = detail.clone();
        unclean.filing.verdict.result = result;
        reject(&unclean, "release.verdict");
    }
}

fn check_empty_requirements(mut cx: ActContext, pair: &Pair, mut detail: Detail) {
    cx.settings.insert(REQUIRED, policy(cx.place, &[]));
    detail.required.clear();
    detail.filing.manifest.parts.clear();
    detail.filing.manifest.under.clear();
    detail.filing.verdict.manifest = detail.filing.manifest.digest_at(cx.place).unwrap();
    let view = filed(cx.place, pair, &detail);
    assert!(prepare(&cx, &view, pair.clone()).unwrap().under.is_empty());
    detail.filing.verdict.result = ResultKind::Unknown;
    refused(
        &cx,
        &filed(cx.place, pair, &detail),
        pair,
        "release.verdict",
    );
}

#[test]
fn one_versioned_ready_transition() {
    let (cx, pair, detail) = fixture();
    let mut view = filed(cx.place, &pair, &detail);
    let Proposal { under, mut answer } = prepare(&cx, &view, pair.clone()).unwrap();
    assert_eq!(under, detail.filing.manifest.under);
    let batch = std::mem::take(&mut answer.batch);
    assert_eq!(
        answer,
        Answer {
            output: postcard::to_allocvec(&pair).unwrap(),
            ends_in: Some(Name::new("release.ready")),
            ..Answer::default()
        }
    );
    assert!(batch.uses.is_empty());
    assert_eq!(batch.expects.len(), 3);
    for (key, row) in &view.0 {
        assert!(batch.expects.contains(&Expectation {
            key: key.clone(),
            is: Expected::Version(row.version()),
        }));
    }

    let [Want::Put(draft)] = batch.wants.as_slice() else {
        panic!("expected only the head replacement");
    };
    assert_eq!(draft.key, head_key(cx.place, pair.request));
    assert_eq!(draft.kind, HEAD);
    assert_eq!(draft.place, cx.place);
    assert!(draft.readers.is_none());
    let stamp = Stamp {
        who: cx.actor.id,
        when: cx.at,
        basis: cx.act,
        machine: id("machine"),
    };
    let (key, row) = draft.clone().stamped(&stamp);
    let ready = row.read_in_form::<Head>().unwrap();
    assert_eq!(
        ready,
        Head {
            revision: pair.revision,
            ready_by: Some(cx.actor.id)
        }
    );

    // Preparing did not consume the revision. Only the proposed replacement closes it.
    assert!(prepare(&cx, &view, pair.clone()).is_ok());
    view.0.insert(key, row);
    let next = ActContext {
        act: id("next decision"),
        ..cx
    };
    refused(&next, &view, &pair, "release.closed");
    view.0.remove(&record_key(RecordId(pair.revision)));
    refused(&next, &view, &pair, "release.missing");
}

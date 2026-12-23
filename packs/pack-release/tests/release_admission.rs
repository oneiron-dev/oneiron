//! The publisher admits exactly the revision that stands, clean, complete and under the present policy, once.

mod laboratory;

use core_pack_api::ActContext;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::{RecordBody, RecordId, Source, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue, level};
use core_pack_api::rows::store::{Draft, Expected, Row, RowKey, Stamp, View, Want};
use laboratory::*;
use pack_release::admission::{Pair, prepare};
use pack_release::filing::ResultKind;
use pack_release::requirements::REQUIRED;
use pack_release::rows::{DETAIL, Detail, HEAD, Head, RECORD, detail_key, head_key};
use std::collections::BTreeMap;

const NAMES: [&str; 2] = ["pictures", "scan"];

#[derive(Clone)]
struct Shown(BTreeMap<RowKey, Row>);

impl View for Shown {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key).cloned()
    }
    fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
        panic!("only the exact keys are asked")
    }
    fn seq(&self) -> u64 {
        1
    }
}

fn pair() -> Pair {
    Pair {
        request: id("request"),
        revision: id("revision"),
    }
}

fn stamp(who: &str) -> Stamp {
    Stamp {
        who: id(who),
        when: Moment(10),
        basis: id("act"),
        machine: id("machine"),
    }
}

fn filed(detail: &Detail) -> Shown {
    let (at, Pair { request, revision }) = (place(), pair());
    let head = Head {
        revision,
        ready_by: None,
    };
    let record = RecordBody {
        text: "filed".into(),
        fields: BTreeMap::new(),
        writer: Writer {
            id: id("checker"),
            class: WriterClass::Human,
        },
        source: Source::UserStated,
        level: level::PRIVATE,
        occurred: None,
    };
    let drafts = [
        Draft::in_form(head_key(at, request), HEAD, at, &head),
        Draft::in_form(record_key(RecordId(revision)), RECORD, at, &record),
        Draft::in_form(detail_key(revision), DETAIL, at, detail),
    ];
    Shown(
        drafts
            .map(|draft| draft.unwrap().stamped(&stamp("checker")))
            .into(),
    )
}

fn detail() -> Detail {
    let parts = ["pictures", "scan", "supplement"];
    Detail {
        filing: filing(place(), pair().request, id("publisher"), "one", &parts),
        required: NAMES.map(String::from).into(),
    }
}

fn context() -> ActContext {
    let publisher = Holder::person(id("publisher"));
    let at = Moment(20);
    ActContext {
        actor: publisher,
        for_whom: publisher,
        place: place(),
        settings: [(REQUIRED, policy(&[(place(), &NAMES)]))].into(),
        at,
        act: id("decision"),
        scope: ScopeValue::nothing(publisher.id, at),
    }
}

#[track_caller]
fn no(cx: &ActContext, view: &Shown, pair: &Pair, word: &str) {
    let refusal = prepare(cx, view, pair.clone()).unwrap_err();
    assert_eq!(refusal.word.as_str(), word, "{}", refusal.why);
    assert!(!refusal.why.contains("supplement") && !refusal.why.contains(&digest("one:payload")));
}

#[test]
fn only_this_clean_complete_revision() {
    let (cx, view) = (context(), filed(&detail()));
    let request = id("other");
    no(&cx, &view, &Pair { request, ..pair() }, "release.missing");
    let revision = id("previous");
    no(&cx, &view, &Pair { revision, ..pair() }, "release.stale");
    for key in view.0.keys() {
        // Each row: gone, at another place, of another kind, or with a body that does not read whole.
        let world = Place::whole_world(cx.place.world);
        let changes: [fn(&mut Row, Place); 3] = [
            |row, world| row.place = world,
            |row, _| row.kind = Name::new("other"),
            |row, _| row.body.clear(),
        ];
        let mut without = view.clone();
        without.0.remove(key);
        no(&cx, &without, &pair(), "release.missing");
        for change in changes {
            let mut changed = view.clone();
            change(changed.0.get_mut(key).unwrap(), world);
            // The record's own body is the memory's to read.
            if changed.0[key].kind != RECORD || !changed.0[key].body.is_empty() {
                no(&cx, &changed, &pair(), "release.missing");
            }
        }
    }
    let other = Holder::person(id("other"));
    let own = cx.actor;
    for (actor, for_whom) in [
        (other, other),
        (Holder::machine(own.id), Holder::machine(own.id)),
        (own, other),
    ] {
        let cx = ActContext {
            actor,
            for_whom,
            ..cx.clone()
        };
        no(&cx, &view, &pair(), "release.publisher");
    }

    // The policy now: none is none, and any change of its names, even a looser one, needs a new filing.
    let world = Place::whole_world(cx.place.world);
    for (at, names, word) in [
        (world, &NAMES[..], "release.policy"),
        (cx.place, &["scan", "scan"], "release.policy"),
        (cx.place, &[], "release.stale"),
        (cx.place, &["supplement"], "release.stale"),
    ] {
        let mut cx = cx.clone();
        cx.settings.insert(REQUIRED, policy(&[(at, names)]));
        no(&cx, &view, &pair(), word);
    }

    let mut part_gone = detail();
    part_gone.filing.manifest.parts.remove(0);
    part_gone.filing = judged(cx.place, part_gone.filing.manifest, ResultKind::Clean);
    let changed = |change: fn(&mut Detail)| {
        let mut detail = detail();
        change(&mut detail);
        filed(&detail)
    };
    for (view, word) in [
        (filed(&part_gone), "release.parts"),
        (
            changed(|d| d.filing.verdict.manifest.clear()),
            "release.invalid",
        ),
        (
            changed(|d| d.filing.manifest.parts[2].name = "scan".into()),
            "release.invalid",
        ),
        (
            changed(|d| d.filing.manifest.parts[2].digest = digest("other")),
            "release.verdict",
        ),
        (
            changed(|d| d.filing.manifest.under.reverse()),
            "release.verdict",
        ),
        (
            changed(|d| d.filing.verdict.result = ResultKind::Hit),
            "release.verdict",
        ),
        (
            changed(|d| d.filing.verdict.result = ResultKind::Unknown),
            "release.verdict",
        ),
        (
            changed(|d| d.filing.manifest.request = id("other")),
            "release.missing",
        ),
    ] {
        no(&cx, &view, &pair(), word);
    }
}

/// The admission replaces the head alone, holds all three rows to what it read, and closes the request.
#[test]
fn one_versioned_ready_transition() {
    let (cx, mut view) = (context(), filed(&detail()));
    let told = prepare(&cx, &view, pair()).unwrap();
    assert_eq!(told.under, detail().filing.manifest.under);
    assert_eq!(told.answer.ends_in, Some(Name::new("release.ready")));
    let batch = told.answer.batch;
    for (key, row) in &view.0 {
        let held = Expected::Version(row.version());
        assert!(
            batch
                .expects
                .iter()
                .any(|one| one.key == *key && one.is == held)
        );
    }
    let [Want::Put(head)] = &batch.wants[..] else {
        panic!("the head alone")
    };
    let (key, row) = head.clone().stamped(&stamp("publisher"));
    let ready: Head = row.read_in_form().unwrap();
    assert_eq!(key, head_key(cx.place, pair().request));
    assert_eq!(
        (ready.revision, ready.ready_by),
        (pair().revision, Some(cx.actor.id))
    );
    view.0.insert(key, row);
    no(&cx, &view, &pair(), "release.closed");
}

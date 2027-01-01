use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_pack_api::ContentHash;
use core_pack_api::leave::{Reason::*, *};
use core_rows::scope::{Moment, Place};
use core_rows::store::{BlobHash, ByteRange, Row, RowKey, Stamp};

fn row(label: &str, body: &str) -> (RowKey, Row) {
    let id = |tag: &str| Id::of(Purpose::new("test.model_window"), &[tag.as_bytes()]);
    let kind = Name::new("notes.item");
    let stamp = Stamp { who: id("who"), when: Moment(1), basis: id(body), machine: id("machine") };
    let key = RowKey::new(kind.clone(), label.as_bytes().to_vec());
    let row = Row::new(kind, Place::whole_world(id("world")), stamp, body.as_bytes().to_vec());
    (key, row)
}

fn source((key, row): &(RowKey, Row)) -> Source {
    Source { key: key.clone(), revision: row.version() }
}

fn blob(owner: &(RowKey, Row), from: u64) -> Input {
    Input::Blob { owner: source(owner), hash: BlobHash::of(b"blob"), range: ByteRange { from, len: 4 } }
}

fn plan<const N: usize>(roots: [(&'static str, Input); N]) -> Plan {
    let groups = roots.into_iter().enumerate().map(|(index, (part, root))| Group {
        part: Name::new(part),
        occurrence: index as u32,
        root,
        dependencies: vec![],
    }).collect();
    Plan { recipe: Name::new("model.recipe.test"), groups, marks: vec![], work: vec![] }
}

#[test]
fn model_window_source_contract() {
    // Give each role a distinct row so no other requirement can hide a missing check.
    let shown = ["note", "dep", "owner", "work", "mark"].map(|label| row(label, "one"));
    let [note, dep, owner, work, marked] = &shown;
    let mut plan = plan([
        ("frame", Input::Fixed(0)),
        ("prompt", Input::Ingress(0)),
        ("notes", Input::Row(source(note))),
        ("files", Input::Joint(vec![blob(owner, 0), Input::Fixed(1)])),
    ]);
    plan.groups[1].dependencies.push(Input::Row(source(dep)));
    plan.work.push(source(work));
    let mark = PlainMark {
        source: source(marked),
        kind: marked.1.kind.clone(),
        body: ContentHash::of(&marked.1.body),
    };
    plan.marks.push(mark.clone());
    let committed = std::slice::from_ref(&mark);
    assert!(plan.present(&shown, committed));
    assert!(!plan.present(&shown, &[]));
    let bytes = postcard::to_allocvec(&plan).unwrap();
    assert_eq!(postcard::from_bytes::<Plan>(&bytes).unwrap(), plan);
    for i in 0..shown.len() {
        let mut missing = shown.to_vec();
        missing.remove(i);
        assert!(!plan.present(&missing, committed), "row {i} missing");
        let mut stale = shown.clone();
        stale[i].1.body.push(0);
        assert!(!plan.present(&stale, committed), "row {i} stale");
    }
    for forged in [
        PlainMark { body: ContentHash::of(b"other"), ..mark.clone() },
        PlainMark { kind: Name::new("notes.other"), ..mark },
    ] {
        plan.marks[0] = forged.clone();
        assert!(!plan.present(&shown, &[forged]));
    }
}

#[test]
fn what_is_left_out_is_counted_once_by_part_and_reason() {
    let [one, two] = ["one", "two"].map(|body| Input::Row(source(&row("a", body))));
    let file = row("file", "one");
    let plan = plan([
        ("frame", Input::Fixed(0)),
        ("zeta", one.clone()),
        ("zeta", one.clone()),
        ("alpha", one),
        ("zeta", two.clone()),
        ("files", blob(&file, 0)),
        ("files", blob(&file, 4)),
        ("alpha", two),
    ]);
    let mut report = Report::default();
    assert!(report.record(&plan, &[(99, Outside)]).is_none());
    assert!(report.rungs.is_empty());
    let rejected = [(6, Outside), (5, Level), (3, Level), (4, Level), (1, Level), (2, Outside), (0, Outside)];
    let choice = report.record(&plan, &rejected).unwrap();
    assert_eq!(choice.indices(), &[7]);
    let total = |part, reason, count| Total { part: Name::new(part), reason, count };
    let first = vec![
        total("zeta", Outside, 1),
        total("zeta", Level, 1),
        total("alpha", Level, 1),
        total("files", Outside, 1),
    ];
    assert_eq!(report.rungs, [first.clone()]);
    let mut repeated = rejected.to_vec();
    repeated.push((2, Level));
    for _ in 0..repeated.len() {
        repeated.rotate_left(1);
        let mut rotated = Report::default();
        assert_eq!(rotated.record(&plan, &repeated).unwrap(), choice);
        assert!(rotated.record(&plan, &[(1, Level), (99, Outside)]).is_none());
        assert_eq!(rotated, report);
    }
    // Zeta first appears before alpha, even though the first rejected group belongs to alpha.
    let mut later = Report::default();
    later.record(&plan, &[(7, Level), (4, Level), (3, Level)]).unwrap();
    assert_eq!(later.rungs, [vec![total("zeta", Level, 1), total("alpha", Level, 2)]]);
    assert_eq!(serde_json::to_value(&report).unwrap()["rungs"][0][0]["count"], 1);
    let sent = choice.finish(report.clone(), |picked| picked.indices().to_vec());
    assert!(matches!(sent, Window::Outcome { answer, .. } if answer == [7]));
    let clean = report.record(&plan, &[]).unwrap();
    assert_eq!(clean.indices(), &[1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(report.rungs, [first, vec![]]);
    let all = (1..8).map(|i| (i, Outside)).collect::<Vec<_>>();
    let none = report.record(&plan, &all).unwrap();
    let result = none.finish(report.clone(), |_| panic!("nothing to send"));
    assert_eq!(result, Window::<()>::NoSend(report));
}

#[test]
fn joint_root_keeps_order_and_repetitions() {
    let [a, b] = ["a", "b"].map(|key| Input::Row(source(&row(key, "one"))));
    let plan = plan([
        ("part", Input::Joint(vec![a.clone(), b.clone()])),
        ("part", Input::Joint(vec![b, a.clone()])),
        ("part", Input::Joint(vec![a.clone(), a.clone()])),
        ("part", a.clone()),
        ("part", Input::Joint(vec![a.clone(), Input::Fixed(0), Input::Joint(vec![a])])),
    ]);
    let expected = ["ab", "ba", "aa", "a", "aa"];
    for (i, left) in expected.iter().enumerate() {
        for (j, right) in expected.iter().enumerate() {
            let mut report = Report::default();
            report.record(&plan, &[(i, Level), (j, Level)]).unwrap();
            assert_eq!(report.rungs[0][0].count, if left == right { 1 } else { 2 });
        }
    }
}

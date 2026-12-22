//! What a model is about to be shown, as a plan of groups over exact versions of rows: a plan stands only while every
//! version in it is shown, what is left out is counted by part and reason, and with nothing left there is no request.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_pack_api::ContentHash;
use core_pack_api::leave::*;
use core_rows::scope::{Moment, Place};
use core_rows::store::{BlobHash, ByteRange, Row, RowKey, Stamp};

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.model_window"), &[label.as_bytes()])
}

/// A row by its label, at this version of its body.
fn row(label: &str, body: &str) -> (RowKey, Row) {
    let kind = Name::new("notes.item");
    let stamp = Stamp {
        who: id("who"),
        when: Moment(1),
        basis: id(body),
        machine: id("machine"),
    };
    let place = Place::whole_world(id("world"));
    let key = RowKey::new(kind.clone(), label.as_bytes().to_vec());
    (key, Row::new(kind, place, stamp, body.as_bytes().to_vec()))
}

fn source((key, row): &(RowKey, Row)) -> Source {
    Source {
        key: key.clone(),
        revision: row.version(),
    }
}

fn input(of: &(RowKey, Row)) -> Input {
    Input::Row(source(of))
}

fn blob(owner: &(RowKey, Row), from: u64) -> Input {
    Input::Blob {
        owner: source(owner),
        hash: BlobHash::of(b"blob"),
        range: ByteRange { from, len: 4 },
    }
}

/// A plan of these parts, each with its root.
fn plan(roots: Vec<(&'static str, Input)>) -> Plan {
    let group = |(part, root)| Group {
        part: Name::new(part),
        occurrence: 0,
        root,
        dependencies: Vec::new(),
    };
    let mut groups: Vec<Group> = roots.into_iter().map(group).collect();
    for (occurrence, group) in groups.iter_mut().enumerate() {
        group.occurrence = occurrence as _;
    }
    Plan {
        recipe: Name::new("model.recipe.test"),
        groups,
        marks: Vec::new(),
        work: Vec::new(),
    }
}

#[test]
fn model_window_source_contract() {
    let [note, dep, owner, work] = ["note", "dep", "owner", "work"].map(|label| row(label, "one"));
    let mut whole = plan(vec![
        ("frame", Input::Fixed(0)),
        ("prompt", Input::Ingress(0)),
        ("notes", input(&note)),
        (
            "files",
            Input::Joint(vec![blob(&owner, 0), Input::Fixed(1)]),
        ),
    ]);
    whole.groups[1].dependencies = vec![input(&dep)];
    let mark = PlainMark {
        source: source(&note),
        kind: note.1.kind.clone(),
        body: ContentHash::of(&note.1.body),
    };
    whole.marks = vec![mark.clone()];
    whole.work = vec![source(&work)];
    let shown = [note, dep, owner, work];
    assert!(whole.present(&shown, &[mark.clone()]));
    let kept: Plan = postcard::from_bytes(&postcard::to_allocvec(&whole).unwrap()).unwrap();
    assert_eq!(kept, whole);
    // Without any one row, or with another version of it, or with a mark nobody wrote, it does not stand.
    for n in 0..shown.len() {
        let mut fewer = shown.to_vec();
        fewer.remove(n);
        assert!(!whole.present(&fewer, &[mark.clone()]), "without row {n}");
        let mut later = shown.to_vec();
        let label = String::from_utf8(later[n].0.key.clone()).unwrap();
        later[n] = row(&label, "two");
        assert!(
            !whole.present(&later, &[mark.clone()]),
            "row {n} at another version"
        );
    }
    assert!(!whole.present(&shown, &[]));
    let changes: [fn(&mut PlainMark); 2] = [
        |mark| mark.body = ContentHash::of(b"other"),
        |mark| mark.kind = Name::new("notes.other"),
    ];
    for change in changes {
        let mut forged = mark.clone();
        change(&mut forged);
        let mut plan = whole.clone();
        plan.marks = vec![forged.clone()];
        assert!(!plan.present(&shown, &[forged]));
    }
}

#[test]
fn what_is_left_out_is_counted_once_by_part_and_reason() {
    let (one, two, file) = (row("a", "one"), row("a", "two"), row("file", "one"));
    let plan = plan(vec![
        ("frame", Input::Fixed(0)),
        ("zeta", input(&one)),
        ("zeta", input(&one)),
        ("alpha", input(&one)),
        ("zeta", input(&two)),
        ("files", blob(&file, 0)),
        ("files", blob(&file, 4)),
        ("alpha", input(&two)),
    ]);
    let mut report = Report::default();
    assert!(report.record(&plan, &[(99, Reason::Outside)]).is_none());
    assert!(report.rungs.is_empty());
    let out = |n| (n, Reason::Outside);
    let level = |n| (n, Reason::Level);
    let left_out = [
        out(6),
        level(5),
        level(3),
        level(4),
        level(1),
        out(2),
        out(0),
    ];
    let choice = report.record(&plan, &left_out).unwrap();
    assert_eq!(choice.indices(), &[7]);
    let total = |part, reason| Total {
        part: Name::new(part),
        reason,
        count: 1,
    };
    // One source is one, the stronger reason wins, and the parts keep the order of the plan.
    let first = vec![
        total("zeta", Reason::Outside),
        total("zeta", Reason::Level),
        total("alpha", Reason::Level),
        total("files", Reason::Outside),
    ];
    assert_eq!(report.rungs, [first.clone()]);
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["rungs"][0][0]["count"], 1);
    let sent = choice.finish(report.clone(), |picked| picked.indices().to_vec());
    assert!(matches!(sent, Window::Outcome { answer, .. } if answer == [7]));

    let clean = report.record(&plan, &[]).unwrap();
    assert_eq!(
        clean.indices(),
        &[1, 2, 3, 4, 5, 6, 7],
        "what is fixed is no payload"
    );
    assert_eq!(report.rungs, [first, vec![]]);
    let all = (1..8).map(out).collect::<Vec<_>>();
    let nothing = report.record(&plan, &all).unwrap();
    let not_sent = nothing.finish(report.clone(), |_| panic!("nothing to send"));
    assert_eq!(not_sent, Window::<()>::NoSend(report));
}

#[test]
fn joint_root_keeps_order_and_repetitions() {
    let (a, b) = (input(&row("a", "one")), input(&row("b", "one")));
    let joint = |parts: &[&Input]| Input::Joint(parts.iter().map(|i| (*i).clone()).collect());
    let fixed = Input::Fixed(0);
    let nested = joint(&[&a, &fixed, &joint(&[&a])]);
    let plan = plan(vec![
        ("part", joint(&[&a, &b])),
        ("part", joint(&[&b, &a])),
        ("part", joint(&[&a, &a])),
        ("part", a.clone()),
        ("part", nested),
    ]);
    let counted = |pair: [usize; 2]| {
        let mut report = Report::default();
        report
            .record(&plan, &pair.map(|n| (n, Reason::Level)))
            .unwrap();
        report.rungs[0][0].count
    };
    assert_eq!(counted([0, 1]), 2, "another order");
    assert_eq!(counted([2, 3]), 2, "twice is not once");
    assert_eq!(
        counted([2, 4]),
        1,
        "the same but for what is fixed and how it is nested"
    );
}

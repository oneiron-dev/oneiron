use super::laboratory::*;
use core_gate::call::{Measurement, measurement_key};
use core_gate::core_body::part_a::memory::{
    OWNER_ACCESS, PUT_ENTITY, PutEntityInput, READ_ROW, REDACT, Redaction, SeenRow,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{OwnerAccess, TABLE_ENTITY, TABLE_OWNER_ACCESS};
use core_pack_api::rows::scope::{Moment, level};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookAt, HookDecl,
    HookOutcome, HookPoint, OutcomeKind, Pin, VerbPattern, VerbSelector, Version,
};
use pack_notes::forms::*;
use pack_notes::{kinds, verbs};
use proofs_host::{Build, decode, done};
use std::collections::{BTreeMap, BTreeSet};

// A real after-hook makes the Gate record the read receipt and its dependencies.
struct MeasureList(Pin);

impl CompiledBody for MeasureList {
    fn pin(&self) -> Pin {
        self.0.clone()
    }
    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Ok(Answer::default())
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::AddNote("observed".into())])
    }
}

fn measured_notes() -> Notes {
    let mut observer = Declaration::new(Name::new("notes_list_observer"), Version::new(1, 0, 0));
    observer.body = BodyForm::Compiled;
    observer.hooks = vec![HookDecl {
        name: Name::new("notes_list_observer.after"),
        at: HookAt::After(VerbSelector {
            verbs: vec![VerbPattern::Exact(verbs::LIST)],
            keys: Vec::new(),
        }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::AddNote],
    }];
    let pin = observer.pin();
    let mut n = Notes::beside(Build::default().with_pack(observer, MeasureList(pin)));
    n.v.never_ask_for_reversible_work();
    n
}

fn project(n: &mut Notes, name: &str) -> Who {
    n.at = n.v.start_project(name, proofs_host::log_place().world);
    let writer = n.member(name);
    n.v.seat_on_project(n.at, writer.person);
    Some(writer)
}

#[test]
fn writer_only_is_consistent_across_reads_and_filtering_precedes_pagination() {
    let mut n = Notes::open();
    let bea = n.member("Bea");
    let writer = Some(bea);
    let target = id("about-target");
    let [water, soil, sun, first, second] = [
        note("observation", "Pub 1", "orchard water"),
        note("observation", "Pub 2", "orchard soil"),
        note("diary", "Open Diary", "orchard sun"),
        locked("diary", "Private 1", "orchard secret one"),
        locked("diary", "Private 2", "orchard secret two"),
    ]
    .map(|mut entry| {
        entry.tags.push("shared".into());
        entry.about.push(target);
        n.write(writer, &entry)
    });

    let public = [sun, soil, water];
    let mut expected = BTreeSet::from([(first, true), (second, true)]);
    expected.extend(public.map(|id| (id, false)));
    let unfiltered = ListArgs::default();
    let all = n.list(writer, &unfiltered);
    let off = ListArgs {
        exclude_writer_only: Some(false),
        ..unfiltered
    };
    assert_eq!(all, n.list(writer, &off));
    for seen in [all, n.matches(writer, "orchard")] {
        assert_eq!(seen.len(), expected.len());
        let flags = seen.iter().map(|s| (s.note, s.writer_only));
        assert_eq!(flags.collect::<BTreeSet<_>>(), expected);
        for item in seen {
            assert_eq!(
                serde_json::to_value(&item).unwrap()["writer_only"],
                item.writer_only
            );
        }
    }
    n.grant(bea, &[verbs::DIARY_READ]);
    for (note, private) in expected {
        let brief = n.view(writer, note);
        let diary = n.diary(writer, note, "");
        for seen in [brief.note, diary.note] {
            assert_eq!((seen.note, seen.writer_only), (note, private));
        }
    }

    let only_public = ListArgs {
        exclude_writer_only: Some(true),
        ..Default::default()
    };
    let mut check = |args: &ListArgs, expected: &[Id]| {
        let rows = n.list(writer, args);
        assert_eq!(ids(&rows), expected, "{args:?}");
        assert!(rows.iter().all(|note| !note.writer_only));
    };
    check(&only_public, &public);
    for order in [None, Some(ListOrder::Written), Some(ListOrder::Edited)] {
        let mut args = only_public.clone();
        args.order = order;
        args.count = Some(2);
        check(&args, &public[..2]);
        args.count = None;
        args.since = Some(Moment(0));
        check(&args, &public);
    }
    let mut by_subject = only_public.clone();
    by_subject.about = Some(target);
    check(&by_subject, &public);
    let mut by_kind = only_public.clone();
    by_kind.kind = Some("diary".into());
    check(&by_kind, &public[..1]);
    let mut tagged = only_public;
    tagged.tag = Some("shared".into());
    tagged.count = Some(2);
    check(&tagged, &public[..2]);
}

/// The words of private notes are summed once per reader: each write must be seen by the next search, and no other
/// reader may be told by the sum.
#[test]
fn a_private_note_is_found_by_the_words_it_has_now_and_by_its_writer_alone() {
    let mut n = Notes::open();
    let (bea, cal) = (Some(n.member("Bea")), Some(n.member("Cal")));
    let kept = n.write(bea, &locked("diary", "Private 1", "quince by the gate"));
    for _ in 0..2 {
        assert_eq!(n.found(bea, "quince"), [kept]);
        assert!(n.found(bea, "medlar").is_empty());
        assert!(n.found(cal, "quince").is_empty());
    }
    n.edit(bea, kept, "medlar by the gate");
    for _ in 0..2 {
        assert_eq!(n.found(bea, "medlar"), [kept]);
        assert!(n.found(bea, "quince").is_empty());
        assert!(n.found(cal, "medlar").is_empty());
    }
    let more = n.write(bea, &locked("diary", "Private 2", "medlar jam"));
    let found = n.found(bea, "medlar");
    assert_eq!(BTreeSet::from_iter(found), BTreeSet::from([kept, more]));
    n.status(bea, verbs::ARCHIVE, kept);
    assert_eq!(n.found(bea, "medlar"), [more]);
}

#[test]
fn include_above_respects_the_writer_only_filter_at_each_level() {
    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    n.at = proofs_host::log_place();
    let above = n.write(None, &note("observation", "Root Note", "root text"));
    let hidden = n.write(None, &locked("diary", "Root Diary", "root words"));
    let member = project(&mut n, "Sub");
    let here = n.write(member, &note("observation", "Sub Pub", "sub text"));
    let private = n.write(member, &locked("diary", "Sub Priv", "sub secret"));
    let mut args = ListArgs {
        include_above: true,
        ..Default::default()
    };
    let unfiltered = n.list(None, &args);
    assert!(ids(&unfiltered).contains(&hidden));
    assert!(ids(&n.list(member, &args)).contains(&private));
    args.exclude_writer_only = Some(true);
    assert_eq!(ids(&n.list(None, &args)), [here, above]);
    let filtered = n.list(member, &args);
    assert!(ids(&filtered).contains(&here));
    assert!(filtered.iter().all(|s| !s.writer_only && s.note != private));
}

#[test]
fn indexed_list_measures_only_matching_public_rows_and_logs_no_owner_opens() {
    let mut n = measured_notes();
    let target = id("shared-about-target");
    let about = |mut entry: CreateArgs| {
        entry.about = vec![target];
        entry
    };
    let other = project(&mut n, "Birch");
    let outside = n.write(other, &about(locked("diary", "Birch private", "held")));
    let writer = project(&mut n, "Orchard");
    let contact: RowKey = n.v.owner_at(
        PUT_ENTITY,
        &PutEntityInput {
            kind: Name::new("memory.contact"),
            origin: b"other-entity-about-target".to_vec(),
            label: "Other Entity".into(),
            fields: BTreeMap::from([("about".into(), hex::encode(&target.to_stored()))]),
            level: level::PUBLIC,
            written_from: vec![],
        },
        n.at,
    );
    assert_eq!(contact.table, TABLE_ENTITY);
    let shown = n.write(None, &about(note("research", "Shown", "in Orchard")));
    let unrelated = n.write(None, &note("research", "Other", "different subject"));
    let unrelated_rows = [contact, key(unrelated)];
    let mut held = vec![key(outside)];

    for exclude_writer_only in [None, Some(true)] {
        if exclude_writer_only.is_some() {
            let private = n.write(writer, &about(locked("diary", "Orchard private", "hidden")));
            held.push(key(private));
        }
        let excluded = |k: &RowKey| unrelated_rows.contains(k) || held.contains(k);
        let filtered = ListArgs {
            exclude_writer_only,
            ..Default::default()
        };
        let indexed = ListArgs {
            about: Some(target),
            ..filtered.clone()
        };
        for who in [None, writer] {
            let call = n.answer(who, verbs::LIST, &indexed);
            let (bytes, receipt) = done(call, &verbs::LIST);
            let listed: Vec<NoteSeen> = decode(&bytes);
            assert_eq!(ids(&listed), [shown]);
            assert_eq!(ids(&n.list(who, &filtered)), [unrelated, shown]);

            let audit: Vec<OwnerAccess> = n.call(None, OWNER_ACCESS, &None::<RowKey>);
            assert!(audit.is_empty(), "{audit:?}");
            let measured = n.v.host().gate().measure_for_receipt(&receipt.id).unwrap();
            assert!(
                measured
                    .dependencies
                    .iter()
                    .any(|dep| dep.key == key(shown))
            );
            for dep in &measured.dependencies {
                assert!(dep.place.is_inside(&n.at), "{:?}", dep.place);
                assert!(!excluded(&dep.key), "{:?}", dep.key);
            }
            let rows = n.snapshot();
            assert!(rows.keys().all(|k| k.table != TABLE_OWNER_ACCESS));
            let record: Measurement = rows[&measurement_key(&receipt.call)].read().unwrap();
            assert!(record.served.contains(&key(shown)));
            for k in &record.served {
                assert!(!excluded(k), "{k:?}");
                let row = &rows[k];
                assert!(row.place.is_inside(&n.at));
                assert_eq!(row.readers, None, "{k:?}");
                if k.table == TABLE_ENTITY {
                    assert_eq!(row.kind, kinds::NOTE);
                }
            }
            for k in &held {
                assert_eq!(rows[k].kind, kinds::PRIVATE_NOTE);
                assert!(rows[k].readers.is_some());
            }
        }
    }
}

#[test]
fn indexed_and_full_lists_both_drop_notes_sealed_by_source_redaction() {
    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    let writer = project(&mut n, "Orchard");
    let target = id("sealed-about-target");
    let source = n.source("source record", level::PUBLIC, b"sealed-note-source");
    let entry = |title: &str, sources| CreateArgs {
        about: vec![target],
        written_from: sources,
        ..note("research", title, "about target")
    };
    let visible = n.write(writer, &entry("Shown", vec![]));
    let sealed = [writer, None].map(|who| n.write(who, &entry("Derived", vec![source.clone()])));
    let by_subject = ListArgs {
        about: Some(target),
        ..Default::default()
    };
    assert_eq!(
        ids(&n.list(None, &by_subject)),
        [sealed[1], sealed[0], visible]
    );
    let change = Redaction {
        key: source,
        text: "[redacted]".into(),
    };
    let answer = n.v.call_at(None, REDACT, &change, n.at);
    n.v.done_or_confirmed(answer, &REDACT);
    for note in sealed {
        let row: Option<SeenRow> = n.call(None, READ_ROW, &key(note));
        assert!(row.is_some(), "sealed row {note:?} still exists");
    }
    for who in [None, writer] {
        assert_eq!(ids(&n.list(who, &by_subject)), [visible]);
        assert_eq!(n.listed(who), [visible]);
    }
}

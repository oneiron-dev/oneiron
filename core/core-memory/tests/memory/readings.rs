use super::fixture::{Vault, card_kind, everyone, human, new_record, page, whole, word};
use super::rosters::owner;
use core_base::register::Name;
use core_memory::narrowed::ScopedMemory;
use core_memory::*;
use core_rows::memory::{KIND_LINEAGE, MemoryCalls};
use core_rows::scope::{Moment, level};
use core_rows::store::{Batch, Draft, RowKey, View};
use core_scope::ScopeValueRules;

#[test]
fn unreadable_lineage_closes_the_source_and_any_derivative_even_to_the_owner() {
    let mut v = Vault::new();
    let add = |v: &mut Vault, at, from| {
        v.put(
            &human(at),
            new_record(whole(), "a record", from, &format!("source-{at}")),
        )
    };
    let root = add(&mut v, 10, vec![]);
    let middle = add(&mut v, 11, vec![root]);
    let bad = Draft::new(lineage_key(&middle), KIND_LINEAGE, whole(), vec![0xff; 3]);
    v.apply(&human(12), Batch::new().put(bad));
    let child = add(&mut v, 13, vec![middle.clone()]);
    let view = v.view();
    let lineage = lineage_of(&view, &child).unwrap();
    assert_eq!(lineage.sources[&middle], SourceMark::Unknown);
    for row in [child, middle] {
        assert!(read_row(&view, &owner(), &row).is_none());
    }
}

fn card(name: &str) -> Draft {
    let kind = card_kind();
    Draft::of(
        RowKey::new(kind.table, name.as_bytes()),
        kind.name,
        whole(),
        &"card",
    )
}
fn write(v: &mut Vault, at: u64, level: u8) -> RowKey {
    let text = format!("revision {at}");
    let mut note = page("note", Some(&text), vec![]);
    note.level = level;
    entity_key(v.open_page(at, note))
}
fn copy(v: &mut Vault, at: u64, note: &RowKey) -> RowKey {
    let view = v.view();
    let row = card("copy");
    let key = row.key.clone();
    let batch = put_table_row(
        &view,
        SideRows(&view),
        &|_| true,
        &card_kind(),
        &human(at),
        row,
        std::slice::from_ref(note),
    )
    .unwrap();
    v.apply(&human(at), batch);
    key
}

#[test]
fn repeated_copies_keep_the_strictest_band_and_the_latest_source_time() {
    let bands = [level::SENSITIVE, level::RESTRICTED];
    for first in bands {
        for second in bands {
            let mut v = Vault::new();
            let root = write(&mut v, 10, first);
            let original = copy(&mut v, 20, &root);
            let mut member = everyone();
            member.sights[0].floor = level::SENSITIVE;
            let shown = |v: &Vault, scope| {
                let view = v.view();
                plain_row_shown_to(
                    &view,
                    &card_kind(),
                    &original,
                    &view.get(&original).unwrap(),
                    [scope],
                )
            };
            let full = everyone();
            assert!(shown(&v, &full));
            assert_eq!(shown(&v, &member), first <= level::SENSITIVE);
            assert_eq!(write(&mut v, 30, second), root);
            assert_eq!(
                read_row(&v.view(), &member, &root).is_some(),
                second <= level::SENSITIVE
            );
            for at in [40, 50] {
                assert_eq!(copy(&mut v, at, &root), original);
                assert!(shown(&v, &full));
                assert_eq!(shown(&v, &member), first.max(second) <= level::SENSITIVE);
                let lineage = lineage_of(&v.view(), &original).unwrap();
                assert_eq!(
                    lineage.sources[&root],
                    SourceMark::Seen {
                        place: whole(),
                        written: Moment(30),
                        level: first.max(second)
                    }
                );
            }
        }
    }
}

#[test]
fn a_card_can_be_copied_after_its_root_is_edited_until_the_root_is_deleted() {
    let mut v = Vault::new();
    let root = write(&mut v, 10, 0);
    let first = copy(&mut v, 20, &root);
    let derive = |v: &Vault, at, name: &str| {
        let view = v.view();
        let door = ScopedMemory::for_reader_with_side_rows(
            ReaderScope::sealed(everyone()),
            SideRows(&view),
            Name::new("test"),
        );
        door.put_table_row_in_batch(
            &view,
            &card_kind(),
            &human(at),
            card(name),
            std::slice::from_ref(&first),
            &Batch::new(),
        )
    };
    let batch = derive(&v, 21, "second").unwrap();
    v.apply(&human(21), batch);
    assert_eq!(write(&mut v, 30, 0), root);
    derive(&v, 40, "third").unwrap();
    v.apply(
        &human(50),
        delete(&v.view(), &human(50), &root, DeleteCause::Asked).unwrap(),
    );
    assert_eq!(word(derive(&v, 60, "fourth")), words::SOURCE_NOT_SHOWN);
}

#[test]
fn an_older_reading_requires_a_reader_whose_window_includes_it() {
    let mut v = Vault::new();
    let root = write(&mut v, 10, 0);
    let first = copy(&mut v, 26, &root);
    assert_eq!(write(&mut v, 30, 0), root);
    let view = v.view();
    let mut late = everyone();
    late.sights[0].window.from = Some(Moment(25));
    let shown = |k: &RowKey| {
        view.get(k)
            .is_some_and(|r| late.admits(&r.place, r.stamp.when, level::UNSTAMPED))
    };
    assert!(shown(&first) && shown(&root));
    let own = |kind: &Name| kind.is_under(&Name::new("test"));
    let sources = std::slice::from_ref(&first);
    let unjudged = put_table_row_in_batch(
        &view,
        SideRows(&view),
        &shown,
        &|_| true,
        &own,
        &card_kind(),
        &human(40),
        card("unjudged"),
        sources,
        &Batch::new(),
    );
    assert_eq!(word(unjudged), words::SOURCE_NOT_SHOWN);
    let judged = |scope: &core_scope::ScopeValue, name| {
        put_table_row_in_batch_judged(
            &view,
            SideRows(&view),
            &shown,
            &|_| true,
            &|_, _| true,
            &|p, t, b| scope.admits(p, t, b),
            &own,
            &card_kind(),
            &human(40),
            card(name),
            sources,
            &Batch::new(),
        )
    };
    assert_eq!(word(judged(&late, "late")), words::SOURCE_NOT_SHOWN);
    judged(&everyone(), "always").unwrap();
}

#[test]
fn a_source_redaction_leaves_owner_access_but_retention_and_erasure_close_it() {
    use super::fixture::{id, record};
    let mut v = Vault::new();
    let source = record(&mut v, 50, "source text", "source");
    let copy = copy(&mut v, 100, &source);
    let mut lineage = lineage_of(&v.view(), &copy).unwrap();
    assert_eq!(
        lineage.sources[&source],
        SourceMark::Seen {
            place: whole(),
            written: Moment(50),
            level: 0
        }
    );
    let mut writer = everyone();
    writer.reader = id("alder");
    for (cause, visible) in [
        (None, [true, true, true]),
        (Some(SealCause::SourceRedacted), [true, false, false]),
        (Some(SealCause::SourceDropped), [false, false, false]),
        (Some(SealCause::SourceErased), [false, false, false]),
    ] {
        lineage.sealed = cause;
        v.apply(
            &human(100),
            Batch::new().put(lineage_draft(&copy, whole(), &lineage)),
        );
        let view = v.view();
        let held = lineage_held(&view, &copy);
        let row = view.get(&copy).unwrap();
        for (scope, expected) in [owner(), everyone(), writer.clone()]
            .into_iter()
            .zip(visible)
        {
            assert_eq!(admits(&scope, &row, 0, &held), expected);
            assert_eq!(
                plain_row_shown_to(&view, &card_kind(), &copy, &row, [&scope]),
                expected
            );
        }
    }
}

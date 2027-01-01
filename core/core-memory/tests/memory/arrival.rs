use super::fixture::{
    Vault, agent, everyone, human, id, indexed_page_kind, new_record, page, record_kind, register,
    whole,
};
use super::text_ops::{read, replace};
use core_memory::shapes::KIND_RECORD;
use core_memory::*;
use core_rows::document::DocumentId;
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{Batch, Draft, RowKey, View};
use core_scope::ScopeValue;
use proptest::prelude::*;
use std::collections::BTreeSet;

fn indexed() -> Vault {
    let mut v = Vault::new();
    v.handle.keep_index(LINEAGE_BY_SOURCE);
    v
}

fn facet(name: &str) -> Place {
    Place {
        facet: Axis::One(id(name)),
        ..whole()
    }
}

fn key(origin: &str) -> RowKey {
    record_key(record_id(&KIND_RECORD, origin.as_bytes()))
}

fn put(v: &mut Vault, at: u64, place: Place, level: u8, word: &str, from: &[&RowKey]) -> RowKey {
    let sources = from.iter().copied().cloned().collect();
    let new = NewRecord {
        level,
        ..new_record(place, &format!("evidence {word}"), sources, word)
    };
    v.put(&human(at), new)
}

fn visible(v: &Vault, reader: &ScopeValue, word: &str, expected: bool) {
    let view = v.view();
    let row = key(word);
    assert_eq!(
        read_row(&view, reader, &row).is_some(),
        expected,
        "read {word}"
    );
    assert_eq!(
        v.word_rows(reader, word, None, 20).contains(&row),
        expected,
        "search {word}"
    );
}

// Carry the source row and its recorded evidence, leaving its dependencies behind.
fn arrive(v: &mut Vault, at: u64, donor: &dyn View, key: &RowKey, many: bool) {
    let row = donor.get(key).unwrap();
    let mut batch = Batch::new().put(Draft::new(key.clone(), row.kind, row.place, row.body));
    if let Some(lineage) = lineage_of(donor, key) {
        batch = batch.put(lineage_draft(key, row.place, &lineage));
    }
    let kind = indexed_page_kind();
    let kinds = register(vec![record_kind(), kind]);
    v.apply(&human(at), batch);
    let index = if many {
        index_arrived_many(&v.view(), std::slice::from_ref(key), &kinds)
    } else {
        index_arrived(&v.view(), key, &kinds)
    };
    v.apply(&human(at), index);
}

fn seen(place: Place, at: u64, level: u8) -> SourceMark {
    SourceMark::Seen {
        place,
        written: Moment(at),
        level,
    }
}

#[test]
fn reverse_index_includes_waiting_rows_written_before_and_after_its_creation() {
    let mut v = Vault::new();
    let source = key("source");
    let children = |root: &RowKey, v: &Vault| {
        derived_from(&v.view(), &[root.clone()].into())
            .into_iter()
            .collect::<BTreeSet<_>>()
    };
    let first = v.put(
        &agent(1),
        new_record(whole(), "first row", vec![source.clone()], "first"),
    );
    assert_eq!(children(&source, &v), [first.clone()].into());
    assert_eq!(
        lineage_of(&v.view(), &first).unwrap().sources[&source],
        SourceMark::Unknown
    );
    let mut reader = everyone();
    reader.sights[0].floor = 0;
    visible(&v, &reader, "first", false);
    v.handle.keep_index(LINEAGE_BY_SOURCE);
    let second = v.put(
        &agent(2),
        new_record(whole(), "second row", vec![source.clone()], "second"),
    );
    let other = put(&mut v, 3, whole(), 0, "other", &[]);
    let sibling = put(&mut v, 4, whole(), 0, "sibling", &[&other]);
    assert_eq!(
        v.view()
            .indexed(&LINEAGE_BY_SOURCE, &stored::bytes(&source))
            .unwrap()
            .len(),
        2
    );
    let expected = BTreeSet::from([first, second]);
    assert_eq!(children(&source, &v), expected);
    assert_eq!(put(&mut v, 10, whole(), 0, "source", &[&other]), source);
    assert_eq!(
        children(&other, &v),
        &expected | &[source.clone(), sibling].into()
    );
    for row in &expected {
        let marks = lineage_of(&v.view(), row).unwrap().sources;
        assert_eq!(marks[&source], seen(whole(), 10, 0));
        assert_eq!(marks[&other], seen(whole(), 3, 0));
    }
    for word in ["first", "second"] {
        visible(&v, &reader, word, true)
    }
    reader.sights[0].window.until = Some(Moment(9));
    for word in ["first", "second"] {
        visible(&v, &reader, word, false)
    }
}

#[test]
fn late_sources_agree_in_either_key_order_or_stay_unknown() {
    let (pa, pb) = (facet("alpha"), facet("beta"));
    let all = everyone();
    let mut only_b = everyone();
    only_b.sights[0].place = pb;
    let mut low = everyone();
    low.sights[0].floor = 0;
    let mut early = everyone();
    early.sights[0].window.until = Some(Moment(15));

    for (a, b) in [("alpha", "beta"), ("beta", "alpha")] {
        let (ka, kb) = (key(a), key(b));
        assert_ne!(ka, kb);
        let mut v = indexed();
        let row = put(&mut v, 1, whole(), 0, "quartzite", &[&ka, &kb]);
        visible(&v, &all, "quartzite", false);
        assert_eq!(put(&mut v, 10, pa, 1, a, &[]), ka);
        visible(&v, &all, "quartzite", false);
        assert_eq!(put(&mut v, 20, pb, 2, b, &[&ka]), kb);
        let marks = lineage_of(&v.view(), &row).unwrap().sources;
        assert_eq!(marks[&ka], seen(pa, 10, 1));
        assert_eq!(marks[&kb], seen(pb, 20, 2));
        visible(&v, &all, "quartzite", true);
        for reader in [&only_b, &low, &early] {
            visible(&v, reader, "quartzite", false)
        }

        let mut conflict = indexed();
        let row = put(&mut conflict, 1, whole(), 0, "obsidian", &[&ka, &kb]);
        arrive(&mut conflict, 20, &v.view(), &kb, false);
        put(&mut conflict, 99, pa, 1, a, &[]);
        assert_eq!(
            lineage_of(&conflict.view(), &row).unwrap().sources[&ka],
            SourceMark::Unknown
        );
        visible(&conflict, &all, "obsidian", false);

        let mut kept = indexed();
        let row = put(&mut kept, 1, whole(), 0, "jasper", &[&ka, &kb]);
        let mut lineage = lineage_of(&kept.view(), &row).unwrap();
        lineage.kept_levels.insert(ka.clone(), 2);
        kept.apply(
            &human(2),
            Batch::new().put(lineage_draft(&row, whole(), &lineage)),
        );
        put(&mut kept, 10, pa, 1, a, &[]);
        put(&mut kept, 20, pb, 1, b, &[&ka]);
        assert_eq!(
            lineage_of(&kept.view(), &row).unwrap().sources[&ka],
            SourceMark::Unknown
        );
        visible(&kept, &all, "jasper", false);
    }
}

#[test]
fn late_root_opens_a_chain_but_cycles_stay_closed() {
    let mut v = indexed();
    let mut donor = Vault::new();
    let root = put(&mut donor, 10, facet("a"), 1, "source", &[]);
    put(&mut v, 1, whole(), 0, "alabaster", &[&key("middle")]);
    assert_eq!(
        put(&mut v, 2, facet("b"), 1, "middle", &[&root]),
        key("middle")
    );
    visible(&v, &everyone(), "alabaster", false);
    arrive(&mut v, 10, &donor.view(), &root, false);
    visible(&v, &everyone(), "alabaster", true);
    let mut only_b = everyone();
    only_b.sights[0].place = facet("b");
    visible(&v, &only_b, "alabaster", false);

    let mut cycle = indexed();
    let row = put(&mut cycle, 1, whole(), 0, "cyclic", &[&key("a")]);
    let a = put(&mut cycle, 10, facet("a"), 0, "a", &[&key("b")]);
    put(&mut cycle, 20, facet("b"), 0, "b", &[&a]);
    let marks = lineage_of(&cycle.view(), &row).unwrap().sources;
    assert!(marks.values().any(|m| *m == SourceMark::Unknown));
    visible(&cycle, &everyone(), "cyclic", false);
}

#[test]
fn an_operation_resolves_at_its_owning_entitys_level_only_after_it_lands() {
    let mut v = Vault::new();
    let kind = indexed_page_kind();
    let new = NewEntity {
        level: 1,
        ..page("file", Some("base "), vec![])
    };
    let (entity, birth) =
        put_entity_with_document(&v.view(), &|_| true, &kind, &human(1), new).unwrap();
    v.apply(&human(1), birth);
    let head = DocumentId::head(entity);
    let base = read(&v, head, None);
    let changes = vec![replace(&base, 5, 5, "evidence")];
    let (version, edit) = edit_text(
        &v.view(),
        &kind,
        &human(2),
        head,
        &base.version,
        changes,
        Source::UserStated,
        &[],
    )
    .unwrap();
    v.apply(&human(2), edit);
    let op = text_ops::op_key(entity, version.heads[0]);
    let owner = entity_key(entity);
    let donor = v.view();
    let mut low = everyone();
    low.sights[0].floor = 0;
    enum Arrival {
        One,
        Many,
        Put,
    }
    for path in [Arrival::One, Arrival::Many, Arrival::Put] {
        let mut v = indexed();
        let row = put(&mut v, 5, whole(), 0, "vermilion", &[&op]);
        visible(&v, &everyone(), "vermilion", false);
        arrive(&mut v, 10, &donor, &op, false);
        assert_eq!(
            lineage_of(&v.view(), &row).unwrap().sources[&op],
            SourceMark::Unknown
        );
        visible(&v, &everyone(), "vermilion", false);
        match path {
            Arrival::One => arrive(&mut v, 20, &donor, &owner, false),
            Arrival::Many => arrive(&mut v, 20, &donor, &owner, true),
            Arrival::Put => {
                let (_, body) = read_entity(&donor, &entity).unwrap();
                let batch =
                    put_entity(&v.view(), &kind, &human(20), entity, whole(), &body, &[]).unwrap();
                v.apply(&human(20), batch);
            }
        }
        assert_eq!(
            lineage_of(&v.view(), &row).unwrap().sources[&op],
            seen(whole(), 10, 1)
        );
        visible(&v, &everyone(), "vermilion", true);
        visible(&v, &low, "vermilion", false);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]
    #[test]
    fn late_readings_open_exactly_when_all_paths_end_in_proved_sources(
        edges in prop::collection::vec((0usize..5, 0usize..6), 0..14),
    ) {
        // Five local records and one missing source. A path to a cycle
        // or the missing record must keep the entire reading closed.
        let mut v = Vault::new();
        let labels = ["sky", "water", "sand", "snow", "clay", "absent"];
        let keys = labels.map(key);
        let mut paths = [[false; 6]; 6];
        let mut records: [Lineage; 5] = std::array::from_fn(|_| Lineage::default());
        for (from, to) in edges {
            paths[from][to] = true;
            records[from].written_from.insert(keys[to].clone());
            records[from].sources.insert(keys[to].clone(), SourceMark::Unknown);
        }
        let mut batch = Batch::new();
        for (i, lineage) in records.iter().enumerate() {
            let row = put(&mut v, 10, whole(), 0, labels[i], &[]);
            batch = batch.put(lineage_draft(&row, whole(), lineage));
        }
        v.apply(&human(11), batch);

        // Transitive closure includes the starting row only on a cycle.
        for k in 0..5 {
            for i in 0..5 {
                for j in 0..6 {
                    paths[i][j] = paths[i][j] || paths[i][k] && paths[k][j];
                }
            }
        }
        for (i, path) in paths[..5].iter().enumerate() {
            let cycle = (0..5).any(|j| path[j] && paths[j][j]);
            let readable = read_row(&v.view(), &everyone(), &keys[i]).is_some();
            prop_assert_eq!(readable, !cycle && !path[5], "record {}", i);
        }
        let check = |view: &dyn View| {
            for (j, source) in keys.iter().enumerate() {
                let mut expected: Vec<_> = (0..5).filter(|&i| paths[i][j])
                    .map(|i| keys[i].clone()).collect();
                expected.sort_by_key(lineage_key);
                assert_eq!(derived_from(view, &[source.clone()].into()), expected);
            }
        };
        check(&v.view());
        v.handle.keep_index(LINEAGE_BY_SOURCE);
        check(&v.view());
    }
}

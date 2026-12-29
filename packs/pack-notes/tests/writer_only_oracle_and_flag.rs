//! Security tests for F-03 (`NoteSeen.writer_only` & `ListArgs.exclude_writer_only`) and
//! F-04 (`notes.tombstone.proposed` non-Owner oracle closure, `ReaderRule::ReadersOfSources` on
//! `kinds::AGED` and `kinds::READ_RECORD`, untainted `notes.age`, and cross-place isolation).

mod laboratory;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{ReaderRule, Row, RowKey};
use core_pack_api::rows::words::TABLE_LINEAGE;
use laboratory::*;
use pack_notes::forms::*;
use pack_notes::note_kinds::{Level, Retention};
use pack_notes::{jobs, keys, kinds, verbs};
use std::collections::BTreeSet;

fn aging(note: CreateArgs) -> CreateArgs {
    let overrides = Overrides {
        retention: Some(Retention::ArchiveAfterDays),
        archive_after_days: Some(60),
        ..note.overrides
    };
    CreateArgs { overrides, ..note }
}

fn lineage_written_from(rows: &[(RowKey, Row)], row_key: &RowKey) -> Option<BTreeSet<RowKey>> {
    let lkey = RowKey::new(
        TABLE_LINEAGE,
        postcard::to_allocvec(row_key).expect("row key encodes"),
    );
    let (_, row) = rows.iter().find(|(k, _)| k == &lkey)?;
    let (written_from, _) = postcard::take_from_bytes::<BTreeSet<RowKey>>(&row.body).ok()?;
    Some(written_from)
}

#[test]
fn note_seen_marks_writer_only_and_exclude_writer_only_filters_private_notes() {
    let mut n = Notes::open();
    let bea = n.member("Bea");
    let target = id("about-target");

    let tagged = |mut c: CreateArgs| -> CreateArgs {
        c.tags = vec!["shared".into()];
        c.about = vec![target];
        c
    };

    // Ordinary notes written first, then newer `writer_only` notes so pagination must skip them.
    let pub_1 = n.write(
        Some(bea),
        &tagged(note("observation", "Pub 1", "orchard water")),
    );
    let pub_2 = n.write(
        Some(bea),
        &tagged(note("observation", "Pub 2", "orchard soil")),
    );
    let pub_3 = n.write(
        Some(bea),
        &tagged(note("diary", "Open Diary", "orchard sun")),
    );
    let priv_1 = n.write(
        Some(bea),
        &tagged(locked("diary", "Private 1", "orchard secret one")),
    );
    let priv_2 = n.write(
        Some(bea),
        &tagged(locked("diary", "Private 2", "orchard secret two")),
    );

    // Default `notes.list` (`exclude_writer_only: None`) includes all 5 and marks `writer_only`.
    let listed_default: Vec<NoteSeen> = n.call(Some(bea), verbs::LIST, &ListArgs::default());
    assert_eq!(listed_default.len(), 5);
    for item in &listed_default {
        let expect_private = item.note == priv_1 || item.note == priv_2;
        assert_eq!(
            item.writer_only, expect_private,
            "unexpected writer_only on {:?}",
            item.title
        );
    }

    // Explicit `exclude_writer_only: Some(false)` keeps identical results.
    let listed_false: Vec<NoteSeen> = n.call(
        Some(bea),
        verbs::LIST,
        &ListArgs {
            exclude_writer_only: Some(false),
            ..ListArgs::default()
        },
    );
    assert_eq!(listed_false, listed_default);

    // `notes.find`, `notes.brief.view`, and `notes.diary.read` also carry accurate `writer_only`.
    let found: Vec<NoteFound> = n.call(
        Some(bea),
        verbs::FIND,
        &FindArgs {
            words: "orchard".into(),
            kind: None,
            count: None,
        },
    );
    assert_eq!(found.len(), 5);
    for hit in &found {
        let expect_private = hit.note.note == priv_1 || hit.note.note == priv_2;
        assert_eq!(hit.note.writer_only, expect_private);
    }
    assert!(n.view(Some(bea), priv_1).note.writer_only);
    assert!(!n.view(Some(bea), pub_1).note.writer_only);
    n.v.give(
        Holder::person(bea.person),
        None,
        &[verbs::DIARY_READ],
        Reach::At(home()),
    );
    let diary_priv: DiaryRead = n.call(
        Some(bea),
        verbs::DIARY_READ,
        &DiaryReadArgs {
            note: priv_1,
            reason: String::new(),
        },
    );
    let diary_pub: DiaryRead = n.call(
        Some(bea),
        verbs::DIARY_READ,
        &DiaryReadArgs {
            note: pub_1,
            reason: String::new(),
        },
    );
    assert!(diary_priv.note.writer_only);
    assert!(!diary_pub.note.writer_only);

    // `exclude_writer_only: Some(true)` omits `writer_only` notes cleanly across every list mode.
    let filtered_all: Vec<NoteSeen> = n.call(
        Some(bea),
        verbs::LIST,
        &ListArgs {
            exclude_writer_only: Some(true),
            ..ListArgs::default()
        },
    );
    let ids = |v: &[NoteSeen]| -> Vec<Id> { v.iter().map(|s| s.note).collect() };
    assert_eq!(ids(&filtered_all), vec![pub_3, pub_2, pub_1]);
    assert!(filtered_all.iter().all(|s| !s.writer_only));

    // Bounded indexed/ordered pagination: `count: Some(2)` skips newer `priv_2` & `priv_1` and
    // still fills the page with 2 ordinary notes (both `Written` and `Edited` orders).
    for order in [Some(ListOrder::Written), Some(ListOrder::Edited)] {
        let page: Vec<NoteSeen> = n.call(
            Some(bea),
            verbs::LIST,
            &ListArgs {
                count: Some(2),
                order,
                exclude_writer_only: Some(true),
                ..ListArgs::default()
            },
        );
        assert_eq!(ids(&page), vec![pub_3, pub_2], "order={order:?}");
    }

    // Tag-filtered bounded pagination skips `writer_only` notes with the same tag.
    let by_tag: Vec<NoteSeen> = n.call(
        Some(bea),
        verbs::LIST,
        &ListArgs {
            tag: Some("shared".into()),
            count: Some(2),
            exclude_writer_only: Some(true),
            ..ListArgs::default()
        },
    );
    assert_eq!(ids(&by_tag), vec![pub_3, pub_2]);

    // Kind-filtered list keeps unlocked `diary` (`pub_3`) and omits locked `diary` (`priv_1`, `priv_2`).
    let by_kind: Vec<NoteSeen> = n.call(
        Some(bea),
        verbs::LIST,
        &ListArgs {
            kind: Some("diary".into()),
            exclude_writer_only: Some(true),
            ..ListArgs::default()
        },
    );
    assert_eq!(ids(&by_kind), vec![pub_3]);

    // `since` list omits `writer_only` notes in both `Written` and `Edited` orders.
    for order in [None, Some(ListOrder::Edited)] {
        let since_list: Vec<NoteSeen> = n.call(
            Some(bea),
            verbs::LIST,
            &ListArgs {
                since: Some(Moment(0)),
                order,
                exclude_writer_only: Some(true),
                ..ListArgs::default()
            },
        );
        assert_eq!(
            ids(&since_list),
            vec![pub_3, pub_2, pub_1],
            "since order={order:?}"
        );
    }

    // `about` list omits `writer_only` notes.
    let by_about: Vec<NoteSeen> = n.call(
        Some(bea),
        verbs::LIST,
        &ListArgs {
            about: Some(target),
            exclude_writer_only: Some(true),
            ..ListArgs::default()
        },
    );
    assert_eq!(ids(&by_about), vec![pub_3, pub_2, pub_1]);

    // `include_above: true` omits local `writer_only` notes while keeping ancestor + local ordinary notes.
    let root = core_vault::log::log_place();
    let sub = n.v.start_project("Sub", root.world);
    let dee = n.v.let_in("Dee", Some(sub));
    n.at = root;
    let above_pub = n.write(None, &note("observation", "Root Note", "root text"));
    n.at = sub;
    let sub_pub = n.write(Some(dee), &note("observation", "Sub Pub", "sub text"));
    let sub_priv = n.write(Some(dee), &locked("diary", "Sub Priv", "sub secret"));
    let above_filtered: Vec<NoteSeen> = n.call(
        Some(dee),
        verbs::LIST,
        &ListArgs {
            include_above: true,
            exclude_writer_only: Some(true),
            ..ListArgs::default()
        },
    );
    let above_ids = ids(&above_filtered);
    assert!(above_ids.contains(&sub_pub));
    assert!(!above_ids.contains(&sub_priv));
    assert!(above_filtered.iter().all(|s| !s.writer_only));
    let _ = above_pub;

    // JSON and older postcard compatibility for `ListArgs` and `NoteSeen`.
    let from_empty_json: ListArgs = serde_json::from_str("{}").expect("empty json");
    assert_eq!(from_empty_json.exclude_writer_only, None);
    let from_true_json: ListArgs =
        serde_json::from_str(r#"{"exclude_writer_only": true}"#).expect("true json");
    assert_eq!(from_true_json.exclude_writer_only, Some(true));
    let six_fields: &[u8] = &[0, 1, 7, 99, 104, 97, 114, 116, 101, 114, 0, 1, 4, 0, 0];
    let parsed_old: ListArgs = postcard::from_bytes(six_fields).expect("older 6-field ListArgs");
    assert_eq!(parsed_old.exclude_writer_only, None);
    let json_seen = serde_json::to_value(&listed_default[0]).expect("NoteSeen json");
    assert!(
        json_seen
            .get("writer_only")
            .and_then(|v| v.as_bool())
            .is_some()
    );
}

#[test]
fn tombstone_proposed_omits_other_writers_private_note_for_non_owner_admin() {
    let mut n = Notes::open();
    let bea = n.member("Bea");
    let cal = n.member("Cal");

    // Grant `ADMIN`-preset `notes.tombstone.proposed` to non-Owner admin `cal` and writer `bea`.
    for person in [bea.person, cal.person] {
        n.v.give(
            Holder::person(person),
            None,
            &[verbs::TOMBSTONE_PROPOSED],
            Reach::At(home()),
        );
    }

    let ordinary = n.write(
        None,
        &note("handoff", "Public Shift", "regular handoff words"),
    );
    let bea_private = n.write(
        Some(bea),
        &aging(locked("diary", "Bea Secret", "private thoughts")),
    );
    let explicit = n.write(
        None,
        &aging(at_level(
            Level::ExplicitOnly,
            note("observation", "Explicit Only", "hidden from plain list"),
        )),
    );

    // Age all three notes via the scheduled `notes.age` job.
    n.days(68);
    assert_eq!(n.rows(kinds::AGED), 3);

    // Verify `ordinary`'s `AGED` row was NOT tainted by `bea_private`'s served floor.
    let rows = n.v.rows_and_reopen();
    let ordinary_aged = rows
        .iter()
        .find(|(k, _)| k.table == kinds::AGED && k.key.starts_with(ordinary.to_stored().as_slice()))
        .expect("ordinary AGED row stands");
    assert!(
        ordinary_aged.1.readers.is_none(),
        "ordinary note AGED row must not inherit held readers from private notes"
    );

    // Advance past 2x aging window and run `notes.tombstone.review` to propose all three.
    n.days(130);
    let _: u64 = n.call(None, jobs::TOMBSTONE_REVIEW, &Nothing {});
    let again: u64 = n.call(None, jobs::TOMBSTONE_REVIEW, &Nothing {});
    assert_eq!(again, 0);

    let mut proposals = |who: Who| -> Vec<(Id, Option<String>)> {
        let mut out: Vec<_> = n
            .call::<_, Vec<Proposed>>(who, verbs::TOMBSTONE_PROPOSED, &Nothing {})
            .into_iter()
            .map(|p| (p.note, p.title))
            .collect();
        out.sort();
        out
    };

    // Non-Owner admin `cal`: sees ONLY `ordinary`, NEVER Bea's `writer_only` note or `explicit_only`!
    assert_eq!(
        proposals(Some(cal)),
        vec![(ordinary, Some("Public Shift".into()))]
    );

    // Writer `bea` (with `TOMBSTONE_PROPOSED`): sees `ordinary` and her own `bea_private`, omits `explicit`.
    let mut expected_bea = vec![
        (ordinary, Some("Public Shift".into())),
        (bea_private, Some("Bea Secret".into())),
    ];
    expected_bea.sort();
    assert_eq!(proposals(Some(bea)), expected_bea);

    // Owner still sees all three (with `title: None` for unreadable ones so Owner can decide deletion).
    let mut expected_owner = vec![
        (ordinary, Some("Public Shift".into())),
        (bea_private, None),
        (explicit, None),
    ];
    expected_owner.sort();
    assert_eq!(proposals(None), expected_owner);
}

#[test]
fn aged_and_read_record_declare_readers_of_sources_and_isolate_across_places() {
    // 1. Declaration enforces `ReaderRule::ReadersOfSources` on both `AGED` and `READ_RECORD`.
    let decl = pack_notes::declaration();
    for kind_name in [kinds::AGED, kinds::READ_RECORD] {
        let kind_decl = decl
            .kinds
            .iter()
            .find(|k| k.name == kind_name)
            .unwrap_or_else(|| panic!("missing kind {kind_name}"));
        assert_eq!(
            kind_decl.readers,
            ReaderRule::ReadersOfSources,
            "{kind_name} must declare ReaderRule::ReadersOfSources"
        );
    }

    // 2. Two distinct places (`Orchard` and `Birch`) under root.
    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    n.v.put_setting(keys::LOCKED_ACCESS_LOG, Value::Bool(true));

    let root = core_vault::log::log_place();
    let orchard = n.v.start_project("Orchard", root.world);
    let birch = n.v.start_project("Birch", root.world);
    let alice = n.v.let_in("Alice", Some(orchard));
    let eve = n.v.let_in("Eve", Some(orchard));
    let bob = n.v.let_in("Bob", Some(birch));
    let owner_id = n.v.owner_person().0;

    n.v.give(
        Holder::person(alice.person),
        None,
        &[verbs::TOMBSTONE_PROPOSED],
        Reach::At(orchard),
    );
    n.v.give(
        Holder::person(eve.person),
        None,
        &[verbs::TOMBSTONE_PROPOSED],
        Reach::At(orchard),
    );
    n.v.give(
        Holder::person(bob.person),
        None,
        &[verbs::TOMBSTONE_PROPOSED],
        Reach::At(birch),
    );

    n.at = orchard;
    let pub_home = n.write(Some(alice), &note("handoff", "Home Public", "home words"));
    let priv_home = n.write(
        Some(alice),
        &aging(locked("diary", "Home Private", "alice secret")),
    );
    let diary_home = n.write(
        Some(alice),
        &locked("diary", "Home Diary", "alice live diary"),
    );

    n.at = birch;
    let pub_birch = n.write(Some(bob), &note("handoff", "Birch Public", "birch words"));
    let priv_birch = n.write(
        Some(bob),
        &aging(locked("diary", "Birch Private", "bob secret")),
    );
    let diary_birch = n.write(Some(bob), &locked("diary", "Birch Diary", "bob live diary"));

    // Owner opens diaries (including cross-place open of `diary_home` from `root`) so READ_RECORD rows exist in both places.
    n.at = root;
    let _: DiaryRead = n.call(
        None,
        verbs::DIARY_READ,
        &DiaryReadArgs {
            note: diary_home,
            reason: "owner check from root".into(),
        },
    );
    n.at = birch;
    let _: DiaryRead = n.call(
        None,
        verbs::DIARY_READ,
        &DiaryReadArgs {
            note: diary_birch,
            reason: "owner check in birch".into(),
        },
    );
    // Also open `priv_home` BEFORE it is archived so its `READ_RECORD` (written_from = &[priv_home])
    // must NOT falsely block `tombstone.review` as a "linked" note!
    n.at = orchard;
    let _: DiaryRead = n.call(
        None,
        verbs::DIARY_READ,
        &DiaryReadArgs {
            note: priv_home,
            reason: "pre-archive check".into(),
        },
    );

    // Age notes across both places and read `pub_home` from the archive (`ARCHIVED_VIEW`).
    n.days(68);
    assert_eq!(n.rows(kinds::AGED), 4);
    n.at = orchard;
    let _: BriefView = n.call(None, verbs::ARCHIVED_VIEW, &named(pub_home));

    // 3. Verify EVERY `AGED` and `READ_RECORD` row carries `KIND_LINEAGE` with `written_from = &[note_key]`.
    let store_rows = n.v.rows_and_reopen();
    let aged_rows: Vec<_> = store_rows
        .iter()
        .filter(|(k, _)| k.table == kinds::AGED)
        .collect();
    assert_eq!(aged_rows.len(), 4);
    for (aged_key, aged_row) in &aged_rows {
        let note_id = Id::from_stored(&aged_key.key[..33]).expect("note id prefix");
        let sources = lineage_written_from(&store_rows, aged_key)
            .expect("every AGED row must carry KIND_LINEAGE");
        assert!(
            sources.contains(&key(note_id)),
            "AGED lineage must name note_key({note_id:?}): got {sources:?}"
        );
        if note_id == pub_home || note_id == pub_birch {
            assert!(
                aged_row.readers.is_none(),
                "public note AGED row must not be tainted by private notes"
            );
        }
    }

    let read_records: Vec<_> = store_rows
        .iter()
        .filter(|(k, _)| k.table == kinds::READ_RECORD)
        .collect();
    assert_eq!(read_records.len(), 4);
    for (rr_key, _) in &read_records {
        let sources = lineage_written_from(&store_rows, rr_key)
            .expect("every READ_RECORD row must carry KIND_LINEAGE");
        assert_eq!(
            sources.len(),
            1,
            "READ_RECORD lineage must name its single note_key: got {sources:?}"
        );
        assert!(
            [diary_home, diary_birch, priv_home, pub_home]
                .iter()
                .any(|id| sources.contains(&key(*id))),
            "unexpected READ_RECORD source: {sources:?}"
        );
    }

    // 4. Run `notes.tombstone.review`: `pub_home` was read since archive (skip); `pub_birch`,
    // `priv_home` (despite pre-archive READ_RECORD!), and `priv_birch` are proposed.
    n.days(130);
    n.at = root;
    let _: u64 = n.call(None, jobs::TOMBSTONE_REVIEW, &Nothing {});

    // Cross-place isolation on `notes.tombstone.proposed`:
    n.at = orchard;
    let alice_prop: Vec<Id> = n
        .call::<_, Vec<Proposed>>(Some(alice), verbs::TOMBSTONE_PROPOSED, &Nothing {})
        .into_iter()
        .map(|p| p.note)
        .collect();
    assert_eq!(alice_prop, vec![priv_home]);
    let eve_prop: Vec<Id> = n
        .call::<_, Vec<Proposed>>(Some(eve), verbs::TOMBSTONE_PROPOSED, &Nothing {})
        .into_iter()
        .map(|p| p.note)
        .collect();
    assert!(
        eve_prop.is_empty(),
        "non-writer admin Eve must see neither priv_home nor Birch rows"
    );

    n.at = birch;
    let mut bob_prop: Vec<Id> = n
        .call::<_, Vec<Proposed>>(Some(bob), verbs::TOMBSTONE_PROPOSED, &Nothing {})
        .into_iter()
        .map(|p| p.note)
        .collect();
    bob_prop.sort();
    let mut expected_bob = vec![pub_birch, priv_birch];
    expected_bob.sort();
    assert_eq!(bob_prop, expected_bob);

    // 5. Cross-place isolation on `notes.diary.reads` & `notes.diary.clear_reads`:
    n.at = orchard;
    let alice_reads: Vec<ReadRecord> = n.call(Some(alice), verbs::DIARY_READS, &named(diary_home));
    assert_eq!(alice_reads.len(), 1);
    assert_eq!(
        (alice_reads[0].reader, alice_reads[0].reason.as_str()),
        (owner_id, "owner check from root")
    );

    n.at = birch;
    let bob_reads: Vec<ReadRecord> = n.call(Some(bob), verbs::DIARY_READS, &named(diary_birch));
    assert_eq!(bob_reads.len(), 1);
    assert_eq!(
        (bob_reads[0].reader, bob_reads[0].reason.as_str()),
        (owner_id, "owner check in birch")
    );

    // Bob clearing his diary reads at Birch does not touch Alice's records in Orchard.
    let cleared_bob: DiaryReadsCleared =
        n.call(Some(bob), verbs::DIARY_CLEAR_READS, &named(diary_birch));
    assert_eq!(cleared_bob.cleared, 1);
    let bob_after: Vec<ReadRecord> = n.call(Some(bob), verbs::DIARY_READS, &named(diary_birch));
    assert!(bob_after.is_empty());

    n.at = orchard;
    let alice_still: Vec<ReadRecord> = n.call(Some(alice), verbs::DIARY_READS, &named(diary_home));
    assert_eq!(alice_still.len(), 1);

    // 6. Restoring a `PRIVATE_NOTE` and ticking `notes.age` again respects `restored_at` cleanly.
    assert_eq!(
        n.status(Some(alice), verbs::RESTORE, priv_home),
        Status::Active
    );
    n.days(8);
    assert!(
        n.listed(Some(alice)).contains(&priv_home),
        "restored private note must stay active and not fail or re-archive prematurely"
    );
}

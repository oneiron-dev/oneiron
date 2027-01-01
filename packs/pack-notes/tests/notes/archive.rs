use super::laboratory::*;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::Reach;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::readers::Readers;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{ReaderRule, Row, RowKey, subject_of_key};
use core_pack_api::rows::words::TABLE_LINEAGE;
use pack_notes::forms::*;
use pack_notes::note_kinds::{Level, Retention};
use pack_notes::{jobs, keys, kinds, verbs};
use proofs_host::{LetIn, log_place, models::encode};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn aging(mut args: CreateArgs, days: u32) -> CreateArgs {
    args.overrides.retention = Some(Retention::ArchiveAfterDays);
    args.overrides.archive_after_days = Some(days);
    args
}

pub(super) fn reviewer(n: &mut Notes, name: &str) -> LetIn {
    let member = n.member(name);
    n.grant(member, &[verbs::TOMBSTONE_PROPOSED]);
    member
}

pub(super) fn proposals(n: &mut Notes, who: Who, expected: &[(Id, Option<&str>)]) {
    let shown: Vec<Proposed> = n.call(who, verbs::TOMBSTONE_PROPOSED, &Nothing {});
    assert_eq!(shown.len(), expected.len(), "{who:?}: {shown:?}");
    let actual: BTreeMap<_, _> = shown.iter().map(|p| (p.note, p.title.as_deref())).collect();
    assert_eq!(actual, expected.iter().copied().collect(), "{who:?}");
}

fn aged(n: &mut Notes) -> BTreeMap<Id, Row> {
    n.v.rows_and_reopen()
        .into_iter()
        .filter(|(k, _)| k.table == kinds::AGED)
        .map(|(k, row)| (subject_of_key(&k.key).unwrap(), row))
        .collect()
}

#[test]
fn scheduled_and_manual_review_protect_private_titles_and_explicit_notes() {
    for manual in [false, true] {
        let mut n = Notes::open();
        let bea = reviewer(&mut n, "Bea");
        let cal = reviewer(&mut n, "Cal");
        let ordinary = n.write(None, &note("handoff", "Public Shift", "regular words"));
        let private = n.write(
            Some(bea),
            &aging(locked("diary", "Bea Secret", "private thoughts"), 60),
        );
        let mut owner = vec![(ordinary, Some("Public Shift")), (private, None)];
        if manual {
            let explicit = at_level(
                Level::ExplicitOnly,
                note("observation", "By name", "hidden"),
            );
            owner.push((n.write(None, &aging(explicit, 60)), None));
        }
        n.days(68);
        assert_eq!(n.rows(kinds::AGED), owner.len());
        assert!(aged(&mut n)[&ordinary].readers.is_none());
        proposals(&mut n, None, &[]);
        n.days(130);
        if manual {
            let _: u64 = n.call(None, jobs::TOMBSTONE_REVIEW, &Nothing {});
            let repeated: u64 = n.call(None, jobs::TOMBSTONE_REVIEW, &Nothing {});
            assert_eq!(repeated, 0);
        }
        let rows = aged(&mut n);
        assert_eq!(rows[&private].readers, Some(Readers::named([bea.person.0])));
        assert!(rows[&ordinary].readers.is_none());
        let visible = (ordinary, Some("Public Shift"));
        proposals(&mut n, Some(cal), &[visible]);
        proposals(&mut n, Some(bea), &[visible, (private, Some("Bea Secret"))]);
        proposals(&mut n, None, &owner);
    }
}

#[test]
fn age_and_review_keep_reader_restrictions_local_to_the_source() {
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Review {
        archived_at: Moment,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        restored_at: Option<Moment>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proposed_at: Option<Moment>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proposed_days: Option<u32>,
    }

    let mut n = Notes::open();
    let alice = Some(reviewer(&mut n, "Alice"));
    let cal = Some(reviewer(&mut n, "Cal"));
    let private = n.write(alice, &locked("diary", "Alice Private", "locked words"));
    let from = |source, entry| CreateArgs {
        written_from: vec![key(source)],
        ..entry
    };
    let held = n.write(alice, &from(private, note("handoff", "Held", "due soon")));
    let fresh = n.write(
        alice,
        &from(private, aging(note("handoff", "Fresh", "due later"), 365)),
    );
    let clean = n.write(alice, &note("handoff", "Clean", "unrelated"));
    let parent = n.write(alice, &note("handoff", "Parent", "has a private child"));
    n.write(
        alice,
        &from(parent, locked("diary", "Child", "private diary")),
    );

    n.days(68);
    let rows: BTreeMap<_, _> = n.v.rows_and_reopen().into_iter().collect();
    for id in [held, fresh] {
        let entity = &rows[&key(id)];
        assert_eq!(entity.kind, kinds::NOTE);
        assert!(entity.readers.is_some());
    }
    let before = aged(&mut n);
    assert!(before[&held].readers.is_some());
    assert!(!before.contains_key(&fresh));
    for id in [clean, parent] {
        assert!(before[&id].readers.is_none());
    }

    n.days(130);
    let _: u64 = n.call(None, jobs::TOMBSTONE_REVIEW, &Nothing {});
    let after = aged(&mut n);
    for (id, proposed) in [(clean, true), (parent, false)] {
        let record: Review = after[&id].read_in_form().unwrap();
        assert_eq!(record.proposed_at.is_some(), proposed);
    }
    assert!(after[&clean].readers.is_none());
    let public = (clean, Some("Clean"));
    proposals(&mut n, cal, &[public]);
    proposals(&mut n, alice, &[public, (held, Some("Held"))]);
}

#[test]
fn read_logs_and_archives_follow_their_source_across_projects() {
    let decl = pack_notes::declaration();
    for name in [kinds::AGED, kinds::READ_RECORD] {
        let kind = decl.kinds.iter().find(|k| k.name == name).unwrap();
        assert_eq!(kind.readers, ReaderRule::ReadersOfSources);
    }
    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    n.v.put_setting(keys::LOCKED_ACCESS_LOG, Value::Bool(true));
    let root = log_place();
    let owner = n.v.owner_person().0;
    let [orchard, birch] = ["Orchard", "Birch"].map(|name| n.v.start_project(name, root.world));
    let mut fill = |place, author| {
        n.at = place;
        let who = Some(reviewer(&mut n, author));
        let public = n.write(who, &note("handoff", "Public", "shift report"));
        let private = n.write(who, &aging(locked("diary", "Private", "secret"), 60));
        let live = n.write(who, &locked("diary", "Live", "latest entry"));
        (who, public, private, live)
    };
    let (alice, public_a, private_a, diary_a) = fill(orchard, "Alice");
    let (bob, public_b, private_b, diary_b) = fill(birch, "Bob");
    n.at = orchard;
    let eve = Some(reviewer(&mut n, "Eve"));
    for (place, note, reason) in [
        (root, diary_a, "from root"),
        (birch, diary_b, "here"),
        (orchard, private_a, "before archive"),
    ] {
        n.at = place;
        n.diary(None, note, reason);
    }
    n.days(68);
    let _: BriefView = n.call(None, verbs::ARCHIVED_VIEW, &named(public_a));
    let rows: BTreeMap<_, _> = n.v.rows_and_reopen().into_iter().collect();
    let sources = |k: &RowKey| {
        let lineage = &rows[&RowKey::new(TABLE_LINEAGE, encode(k))];
        postcard::take_from_bytes::<BTreeSet<RowKey>>(&lineage.body)
            .unwrap()
            .0
    };
    let mut ages = BTreeSet::new();
    let mut opens = BTreeSet::new();
    for (k, row) in &rows {
        if k.table == kinds::AGED {
            let id = subject_of_key(&k.key).unwrap();
            assert!(ages.insert(id));
            assert!(sources(k).contains(&key(id)));
            if [public_a, public_b].contains(&id) {
                assert!(row.readers.is_none());
            }
        }
        if k.table == kinds::READ_RECORD {
            let source = sources(k);
            assert_eq!(source.len(), 1);
            assert!(opens.insert(source.into_iter().next().unwrap()));
        }
    }
    assert_eq!(
        ages,
        BTreeSet::from([public_a, private_a, public_b, private_b])
    );
    assert_eq!(
        opens,
        BTreeSet::from([diary_a, diary_b, private_a, public_a].map(key))
    );

    n.days(130);
    n.at = root;
    let _: u64 = n.call(None, jobs::TOMBSTONE_REVIEW, &Nothing {});
    n.at = orchard;
    proposals(&mut n, alice, &[(private_a, Some("Private"))]);
    proposals(&mut n, eve, &[]);
    n.at = birch;
    proposals(
        &mut n,
        bob,
        &[(public_b, Some("Public")), (private_b, Some("Private"))],
    );

    for (place, who, diary, reason) in [
        (orchard, alice, diary_a, "from root"),
        (birch, bob, diary_b, "here"),
    ] {
        n.at = place;
        let reads = n.records(who, diary);
        assert_eq!(reads.len(), 1);
        assert_eq!((reads[0].reader, reads[0].reason.as_str()), (owner, reason));
    }
    n.clear_reads(bob, diary_b, 1);
    n.at = orchard;
    assert_eq!(n.records(alice, diary_a).len(), 1);
    assert_eq!(n.status(alice, verbs::RESTORE, private_a), Status::Active);
    n.days(8);
    assert!(n.listed(alice).contains(&private_a));
}

#[test]
fn archived_view_logs_only_successful_opens_including_calls_through_a_pack() {
    use core_gate::core_body::part_a::memory::{DocumentEditForm, DocumentEdited, EDIT_DOCUMENT};
    use core_pack_api::decls::grant::{pack_holder, powers};
    use core_pack_api::document::Version;
    use core_pack_api::rows::memory::{EntityId, Source};
    use core_pack_api::rows::scope::level;
    use pack_notes::words;
    use proofs_host::{Build, calling_pack, decode};

    let (declaration, body) = calling_pack::calling(verbs::ARCHIVED_VIEW);
    let mut n = Notes::beside(Build::default().with_pack(declaration, body));
    n.v.never_ask_for_reversible_work();
    let bea = n.member("Bea");
    let cal = n.member("Cal");
    n.v.give(
        pack_holder(&calling_pack::PACK),
        None,
        &[calling_pack::CALL, verbs::ARCHIVED_VIEW, powers::READ],
        Reach::At(home()),
    );
    for who in [bea, cal] {
        n.grant(who, &[calling_pack::CALL]);
    }
    let secret = "bea private archived body text";
    let private = n.write(Some(bea), &locked("diary", "Bea Archived Private", secret));
    assert_eq!(
        n.status(Some(bea), verbs::ARCHIVE, private),
        Status::Archived
    );
    let created: Created = n.call(
        Some(bea),
        verbs::CREATE,
        &note("observation", "Shared", "opening"),
    );
    let shared = created.note;
    let source = n.source(
        "sealed owner secret",
        level::SEALED,
        b"archived-view/sealed-source",
    );
    let text = "opening plus sealed addendum";
    let edit = DocumentEditForm::replace(
        EntityId(shared),
        text.into(),
        Some(Version::of([created.pin.unwrap()])),
        Source::UserStated,
        vec![source],
    );
    let _: DocumentEdited = n.v.owner_at(EDIT_DOCUMENT, &edit, n.at);
    assert_eq!(n.status(None, verbs::ARCHIVE, shared), Status::Archived);

    let nested = |n: &mut Notes, who, note| -> calling_pack::Called {
        n.v.machine.later(1);
        n.call(Some(who), calling_pack::CALL, &named(note))
    };
    assert_eq!(n.rows(kinds::READ_RECORD), 0);
    for (reader, note) in [(cal, private), (cal, shared), (bea, shared)] {
        assert_eq!(
            n.no(Some(reader), verbs::ARCHIVED_VIEW, &named(note)),
            words::NO_SUCH_NOTE
        );
        let result = nested(&mut n, reader, note);
        assert_eq!(
            result.refused.as_deref(),
            Some(words::NO_SUCH_NOTE.as_str())
        );
        assert!(result.done.is_none());
        assert_eq!(n.rows(kinds::READ_RECORD), 0);
    }
    let owner: BriefView = n.call(None, verbs::ARCHIVED_VIEW, &named(shared));
    assert_eq!(owner.text, text);
    assert_eq!(n.rows(kinds::READ_RECORD), 1);
    let direct: BriefView = n.call(Some(bea), verbs::ARCHIVED_VIEW, &named(private));
    assert_eq!(direct.text, secret);
    assert_eq!(direct.note.status, Status::Archived);
    assert!(direct.note.writer_only);
    assert_eq!(n.rows(kinds::READ_RECORD), 2);
    let result = nested(&mut n, bea, private);
    assert!(result.refused.is_none());
    assert_eq!(decode::<BriefView>(&result.done.unwrap()), direct);
    assert_eq!(n.rows(kinds::READ_RECORD), 3);
}

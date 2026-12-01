//! A kind that declares its rows personal in the whole-vault export (`KindDecl::personal_export_setting`;
//! the mail pack's request R3; the design's chapter 6, "The releases: a closed list", the Owner's whole export).

use super::*;
use crate::copies::archive::FILE_MANIFEST;
use crate::copies::open_form::{Manifest, hex};
use core_memory::index::{IndexDoc, TABLE_ROW, entries_for};
use core_rows::store::{BlobHash, Indexed};

const MAILBOX: Name = Name::new("test.mailbox");
const MESSAGE: Name = Name::new("test.mailbox_message");
const SETTING: Name = Name::new("test.export.members_mailboxes");

fn world_of(person: &str) -> Place {
    Place::whole_world(id(&format!("world of {person}")))
}
/// The person a place names: the worlds of the two persons, and no one for the shared world.
fn person_of(place: &Place) -> Option<Id> {
    ["owner", "member"].into_iter().find(|p| world_of(p) == *place).map(id)
}
fn kinds_with_mailboxes() -> Vec<KindDecl> {
    let mut k = kinds_there();
    let mut mailbox = KindDecl::new(MAILBOX, MAILBOX, Shape::Table).personal_rows_exported_under(SETTING);
    mailbox.erased_with = vec![MESSAGE];
    k.push(mailbox);
    k.push(KindDecl::new(MESSAGE, MESSAGE, Shape::Table));
    k
}
/// The source vault with a mailbox of the Owner, one of a member with one message under it, and a shared one.
fn source_with_mailboxes() -> Source {
    let mut s = source();
    for (person, at) in [("owner", world_of("owner")), ("member", world_of("member")), ("shared", place())] {
        let key = mailbox_key(person);
        put(&mut s.wh, Draft::of(key.clone(), MAILBOX, at, &format!("{person}@example.test")));
        if person == "member" {
            put(&mut s.wh, Draft::of(RowKey::new(MESSAGE, [key.key.as_slice(), b"/1"].concat()), MESSAGE, at, &"a member's letter".to_string()));
        }
    }
    s
}
fn mailbox_key(person: &str) -> RowKey {
    RowKey::new(MAILBOX, id(&format!("mailbox of {person}")).to_stored().to_vec())
}
fn take_judged(s: &Source, kinds: &[KindDecl], on: &[Name], facts: bool) -> TakenOut {
    take_with_files(s, kinds, on, facts, &[], &|_| Vec::new())
}
fn take_with_files(s: &Source, kinds: &[KindDecl], on: &[Name], facts: bool, attached: &[Attached], large_bytes_of: &dyn Fn(&RowKey) -> Vec<BlobHash>) -> TakenOut {
    take_from(&s.store.snapshot(), s, kinds, on, facts, attached, large_bytes_of)
}
fn handed<'a>(kinds: &'a [KindDecl], attached: &'a [Attached]) -> TakeOut<'a> {
    TakeOut { kinds, open_forms: &NoteForm, secrets: &[], secrets_not_opened: &[], attached, fullness: Fullness::ProvedFull, at: Moment(5), by: id("owner") }
}
/// The Owner's export of any store, signed with the source's key.
fn take_from(view: &dyn WholeView, s: &Source, kinds: &[KindDecl], on: &[Name], facts: bool, attached: &[Attached], large_bytes_of: &dyn Fn(&RowKey) -> Vec<BlobHash>) -> TakenOut {
    let settings_on: BTreeSet<Name> = on.iter().cloned().collect();
    let personal = PersonalRows { person_of: &person_of, settings_on: &settings_on, large_bytes_of };
    take_out_judged(view, &handed(kinds, attached), facts.then_some(&personal), &s.ks, &s.owner).expect("the owner's export is never held back")
}
/// True when a file of the archive holds these bytes of a row (a row's bytes are written in hex).
fn holds(archive: &VaultArchive, text: &str) -> bool {
    let stored = hex(&postcard::to_allocvec(text).expect("a text encodes"));
    archive.files().values().any(|f| String::from_utf8_lossy(f).contains(&stored))
}
fn rows_of(archive: &VaultArchive, kind: &str) -> usize {
    archive.files().get(&format!("kinds/{kind}.jsonl")).map_or(0, |f| f.split(|b| *b == b'\n').filter(|l| !l.is_empty()).count())
}
fn withheld(archive: &VaultArchive) -> Vec<Missing> {
    let manifest: Manifest = serde_json::from_slice(&archive.files()[FILE_MANIFEST]).expect("the manifest reads");
    manifest.missing.into_iter().filter(|m| matches!(m, Missing::PersonalRowsWithheld { .. })).collect()
}
fn line(kind: Name, person: Option<&str>) -> Missing {
    Missing::PersonalRowsWithheld { kind, person: person.map(|p| crate::copies::open_form::id_hex(&id(p))), rows: 1, setting: SETTING }
}
fn brought_into_an_empty_store(s: &Source, archive: &VaultArchive, kinds: &[KindDecl]) -> BringInReport {
    let (target, _twh) = new_store("target");
    let keys = owner_keys(s);
    let cx = BringIn { kinds, owner_keys: &keys, now: Moment(10_000), by: id("owner") };
    bring_in(&target.snapshot(), archive, &cx).expect("an archive that left rows out comes in").report
}

#[test]
fn a_members_personal_rows_stay_out_of_the_owners_export_by_default_and_the_manifest_names_them() {
    let (s, kinds) = (source_with_mailboxes(), kinds_with_mailboxes());
    let taken = take_judged(&s, &kinds, &[], true);
    assert!(verify_archive(&taken.archive).is_ok(), "an archive that left rows out still verifies");
    assert_eq!(rows_of(&taken.archive, "test.mailbox"), 2, "the Owner's own mailbox and the shared one are carried");
    assert_eq!(rows_of(&taken.archive, "test.mailbox_message"), 0, "what is erased with the member's mailbox stays out with it");
    assert!(holds(&taken.archive, "owner@example.test") && holds(&taken.archive, "shared@example.test"), "the exporter's own data is never held back");
    assert!(!holds(&taken.archive, "member@example.test") && !holds(&taken.archive, "a member's letter"), "no content of what was left out is in any file");
    assert_eq!(withheld(&taken.archive), vec![line(MAILBOX, Some("member")), line(MESSAGE, Some("member"))], "a count per kind and person, with the Setting");
    assert!(taken.carried_by_setting.is_empty() && taken.members_to_tell.is_empty());

    let report = brought_into_an_empty_store(&s, &taken.archive, &kinds);
    assert_eq!(report.came_back.get(&MAILBOX), Some(&2));
    assert_eq!(report.came_back.get(&MESSAGE), None);
    assert!(report.missing_in_archive.contains(&line(MAILBOX, Some("member"))), "the manifest's line reads back");

    // Over the vault it came from the archive is refused whole (the Owner's archive comes back into an empty store only), so it takes away nothing it left out.
    let keys = owner_keys(&s);
    let cx = BringIn { kinds: &kinds, owner_keys: &keys, now: Moment(10_000), by: id("owner") };
    assert_eq!(bring_in(&s.store.snapshot(), &taken.archive, &cx).unwrap_err().word, words::NOT_AN_EMPTY_PLACE);
    assert!(s.store.snapshot().get(&mailbox_key("member")).is_some(), "the member's live rows stay");
}

#[test]
fn the_setting_on_carries_a_members_rows_and_answers_them_for_the_log_and_the_notice() {
    let (s, kinds) = (source_with_mailboxes(), kinds_with_mailboxes());
    let taken = take_judged(&s, &kinds, &[SETTING], true);
    assert!(verify_archive(&taken.archive).is_ok());
    assert_eq!((rows_of(&taken.archive, "test.mailbox"), rows_of(&taken.archive, "test.mailbox_message")), (3, 1));
    assert!(holds(&taken.archive, "member@example.test") && holds(&taken.archive, "a member's letter"));
    assert!(withheld(&taken.archive).is_empty());
    // The Owner's own mailbox and the shared one are in neither list: only the member's, which the Setting carried.
    assert_eq!(taken.carried_by_setting, vec![MembersRowsCarried { setting: SETTING, kind: MAILBOX, person: id("member"), rows: 1 }]);
    assert_eq!(taken.members_to_tell, vec![id("member")]);
    // Another Setting that is on carries nothing of this kind.
    assert_eq!(rows_of(&take_judged(&s, &kinds, &[Name::new("test.export.other")], true).archive, "test.mailbox"), 2);

    let report = brought_into_an_empty_store(&s, &taken.archive, &kinds);
    assert_eq!((report.came_back.get(&MAILBOX), report.came_back.get(&MESSAGE)), (Some(&3), Some(&1)));
}

#[test]
fn a_kind_that_declares_nothing_personal_is_exported_as_before_whatever_is_handed_in() {
    let s = source_with_mailboxes();
    // The same rows under declarations that say nothing: every file is the same with no facts, with facts, with the Setting on.
    let mut kinds = kinds_with_mailboxes();
    kinds.iter_mut().for_each(|k| k.personal_export_setting = None);
    let files = |t: TakenOut| t.archive.into_files().into_iter().filter(|(n, _)| n.as_str() != FILE_MANIFEST).collect::<BTreeMap<_, _>>();
    let plain = take_judged(&s, &kinds, &[], false);
    assert_eq!((rows_of(&plain.archive, "test.mailbox"), rows_of(&plain.archive, "test.mailbox_message")), (3, 1));
    assert!(withheld(&plain.archive).is_empty());
    let plain = files(plain);
    // The entry every caller used before the line existed gives the same files, the manifest too.
    let (old, _) = take_out(&s.store.snapshot(), &handed(&kinds, &[]), &s.ks, &s.owner).expect("the owner's export is never held back");
    assert_eq!(old.files(), take_judged(&s, &kinds, &[SETTING], true).archive.files());
    assert_eq!(files(TakenOut { archive: old, record: Batch::new(), carried_by_setting: Vec::new(), members_to_tell: Vec::new() }), plain);
    assert_eq!(files(take_judged(&s, &kinds, &[], true)), plain);
    assert_eq!(files(take_judged(&s, &kinds, &[SETTING], true)), plain);
}

#[test]
fn an_export_handed_no_fact_of_whose_a_place_is_leaves_every_personal_row_out_and_says_so() {
    let (s, kinds) = (source_with_mailboxes(), kinds_with_mailboxes());
    // A file is handed too: with no facts no row says whose it is, so it stays out with the rows and is listed.
    let file = b"a file of the member's".to_vec();
    let attached = attached_files(&[(BlobHash::of(&file), file.clone())].into_iter().collect());
    let taken = take_with_files(&s, &kinds, &[SETTING], false, &attached, &|_| Vec::new());
    assert!(verify_archive(&taken.archive).is_ok());
    assert_eq!((rows_of(&taken.archive, "test.mailbox"), rows_of(&taken.archive, "test.mailbox_message")), (0, 0));
    assert!(!taken.archive.files().keys().any(|n| n.starts_with("files/")), "a row left out takes its attached file with it on this entry too");
    let manifest: Manifest = serde_json::from_slice(&taken.archive.files()[FILE_MANIFEST]).expect("the manifest reads");
    assert!(manifest.missing.contains(&Missing::AttachedFileNotHere { hash: BlobHash::of(&file).to_hex() }), "and the manifest lists the file");
    let named = withheld(&taken.archive);
    assert_eq!(named, vec![Missing::PersonalRowsWithheld { kind: MAILBOX, person: None, rows: 3, setting: SETTING }, line(MESSAGE, None)]);
    assert_eq!(rows_of(&taken.archive, "test.note"), 2, "the rows of a kind that says nothing go out");
}

#[test]
fn the_index_entries_and_the_large_bytes_of_a_members_row_left_out_stay_out_with_it() {
    let (mut s, kinds) = (source_with_mailboxes(), kinds_with_mailboxes());
    // The member's mailbox is indexed by its words, as Memory indexes a row; it uses one file alone and shares one with the Owner's.
    let mut doc = IndexDoc::new(mailbox_key("member"), world_of("member"), Moment(1), 0);
    doc.text = Some("words of a member".into());
    let entries = entries_for(&s.store.snapshot(), &doc, &Indexed { words: true, vector: false, graph: false });
    apply(&mut s.wh, entries);
    let (alone, shared) = (b"a file of the member's".to_vec(), b"a file both use".to_vec());
    let attached = attached_files(&[(BlobHash::of(&alone), alone.clone()), (BlobHash::of(&shared), shared.clone())].into_iter().collect());
    let uses = |key: &RowKey| match key {
        k if *k == mailbox_key("member") => vec![BlobHash::of(&alone), BlobHash::of(&shared)],
        k if *k == mailbox_key("owner") => vec![BlobHash::of(&shared)],
        _ => Vec::new(),
    };
    let index_rows = |a: &VaultArchive| rows_of(a, TABLE_ROW.as_str());
    let file_of = |a: &VaultArchive, bytes: &[u8]| a.files().contains_key(&format!("files/{}", BlobHash::of(bytes).to_hex()));

    let carried = take_with_files(&s, &kinds, &[SETTING], true, &attached, &uses).archive;
    assert_eq!(index_rows(&carried), 1, "with the Setting on the row goes out with its index entries");
    assert!(rows_of(&carried, "memory.index.words.posting") > 0);
    assert!(file_of(&carried, &alone) && file_of(&carried, &shared));

    let left_out = take_with_files(&s, &kinds, &[], true, &attached, &uses).archive;
    assert!(verify_archive(&left_out).is_ok());
    assert_eq!(index_rows(&left_out), 0, "no index entry of a row left out goes out");
    assert_eq!(rows_of(&left_out, "memory.index.words.posting"), 0);
    assert!(!file_of(&left_out, &alone), "a file only the member's row uses stays out");
    assert!(file_of(&left_out, &shared), "a file the Owner's own row also uses is carried");
    let manifest: Manifest = serde_json::from_slice(&left_out.files()[FILE_MANIFEST]).expect("the manifest reads");
    assert!(!manifest.missing.iter().any(|m| matches!(m, Missing::AttachedFileNotHere { .. })), "a file left out is not called missing on this machine");
}

#[test]
fn a_retained_row_is_judged_by_the_kind_and_place_of_the_row_it_holds() {
    let (s, kinds) = (source_with_mailboxes(), kinds_with_mailboxes());
    // An archive taken while the Setting was on carried the member's mailbox. Brought in as someone else's, its rows are held retained.
    let carried = take_judged(&s, &kinds, &[SETTING], true).archive;
    let (target, mut twh) = new_store("target");
    let nobody = BTreeSet::new();
    let cx = BringIn { kinds: &kinds, owner_keys: &nobody, now: Moment(10_000), by: id("owner") };
    let brought = bring_in(&target.snapshot(), &carried, &cx).expect("someone else's archive is retained");
    apply(&mut twh, brought.batch());
    let held = retained_rows(&target.snapshot(), brought.report.brought_back);
    assert!(held.iter().any(|(_, r)| r.kind == MAILBOX && r.place == world_of("member")), "control: the member's mailbox is held retained");

    let on = take_from(&target.snapshot(), &s, &kinds, &[SETTING], true, &[], &|_| Vec::new());
    assert!(holds(&on.archive, "member@example.test"), "control: with the Setting on the retained row goes out, and the search finds its bytes");
    assert_eq!(on.carried_by_setting, vec![MembersRowsCarried { setting: SETTING, kind: MAILBOX, person: id("member"), rows: 1 }], "counted under the kind it holds");

    let off = take_from(&target.snapshot(), &s, &kinds, &[], true, &[], &|_| Vec::new());
    assert!(verify_archive(&off.archive).is_ok());
    assert!(!holds(&off.archive, "member@example.test"), "with the Setting off the member's bytes do not go out inside a retained row");
    assert!(holds(&off.archive, "owner@example.test") && holds(&off.archive, "shared@example.test"), "the retained rows of the exporter and of no one person are carried");
    assert_eq!(withheld(&off.archive), vec![line(MAILBOX, Some("member"))], "named under the kind and person of the row it holds");
}

#[test]
fn the_exporters_own_row_under_a_members_row_left_out_is_carried_and_the_members_row_is_not() {
    let (mut s, kinds) = (source_with_mailboxes(), kinds_with_mailboxes());
    // Under the member's mailbox lies a row at the Owner's own place: an erase of the mailbox would take it too.
    let own = RowKey::new(MESSAGE, [mailbox_key("member").key.as_slice(), b"/2"].concat());
    put(&mut s.wh, Draft::of(own, MESSAGE, world_of("owner"), &"the owner's own reply".to_string()));
    let taken = take_judged(&s, &kinds, &[], true);
    assert!(verify_archive(&taken.archive).is_ok());
    assert!(holds(&taken.archive, "the owner's own reply"), "a row whose place names the exporter is always carried (W13)");
    assert_eq!(rows_of(&taken.archive, "test.mailbox_message"), 1, "that row and no other of its kind");
    assert!(!holds(&taken.archive, "member@example.test") && !holds(&taken.archive, "a member's letter"), "never the member's row it hangs on");
    assert_eq!(withheld(&taken.archive), vec![line(MAILBOX, Some("member")), line(MESSAGE, Some("member"))], "the exporter's own row is not counted as left out");
}

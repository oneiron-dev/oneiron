//! A kind that declares its rows personal in the whole-vault export (`KindDecl::personal_export_setting`;
//! the mail pack's request R3; the design's chapter 6, "The releases: a closed list", the Owner's whole export).

use super::*;
use crate::copies::archive::FILE_MANIFEST;
use crate::copies::open_form::Manifest;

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
        let key = id(&format!("mailbox of {person}")).to_stored().to_vec();
        put(&mut s.wh, Draft::of(RowKey::new(MAILBOX, key.clone()), MAILBOX, at, &format!("{person}@example.test")));
        if person == "member" {
            put(&mut s.wh, Draft::of(RowKey::new(MESSAGE, [key.as_slice(), b"/1"].concat()), MESSAGE, at, &"a member's letter".to_string()));
        }
    }
    s
}
fn take_judged(s: &Source, kinds: &[KindDecl], on: &[Name], facts: bool) -> TakenOut {
    let out = TakeOut { kinds, open_forms: &NoteForm, secrets: &[], secrets_not_opened: &[], attached: &[], fullness: Fullness::ProvedFull, at: Moment(5), by: id("owner") };
    let settings_on: BTreeSet<Name> = on.iter().cloned().collect();
    let personal = PersonalRows { person_of: &person_of, settings_on: &settings_on, large_bytes_of: &|_| Vec::new() };
    take_out_judged(&s.store.snapshot(), &out, facts.then_some(&personal), &s.ks, &s.owner).expect("the owner's export is never held back")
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
    let all: Vec<u8> = taken.archive.files().values().flatten().copied().collect();
    assert!(!String::from_utf8_lossy(&all).contains("member@example.test"), "no content of what was left out is in any file");
    assert_eq!(withheld(&taken.archive), vec![line(MAILBOX, Some("member")), line(MESSAGE, Some("member"))], "a count per kind and person, with the Setting");
    assert!(taken.carried_by_setting.is_empty() && taken.members_to_tell.is_empty());

    let report = brought_into_an_empty_store(&s, &taken.archive, &kinds);
    assert_eq!(report.came_back.get(&MAILBOX), Some(&2));
    assert_eq!(report.came_back.get(&MESSAGE), None);
    assert!(report.missing_in_archive.contains(&line(MAILBOX, Some("member"))), "the manifest's line reads back");
}

#[test]
fn the_setting_on_carries_a_members_rows_and_answers_them_for_the_log_and_the_notice() {
    let (s, kinds) = (source_with_mailboxes(), kinds_with_mailboxes());
    let taken = take_judged(&s, &kinds, &[SETTING], true);
    assert!(verify_archive(&taken.archive).is_ok());
    assert_eq!((rows_of(&taken.archive, "test.mailbox"), rows_of(&taken.archive, "test.mailbox_message")), (3, 1));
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
    assert_eq!(files(take_judged(&s, &kinds, &[], true)), plain);
    assert_eq!(files(take_judged(&s, &kinds, &[SETTING], true)), plain);
}

#[test]
fn an_export_handed_no_fact_of_whose_a_place_is_leaves_every_personal_row_out_and_says_so() {
    let (s, kinds) = (source_with_mailboxes(), kinds_with_mailboxes());
    let taken = take_judged(&s, &kinds, &[SETTING], false);
    assert!(verify_archive(&taken.archive).is_ok());
    assert_eq!((rows_of(&taken.archive, "test.mailbox"), rows_of(&taken.archive, "test.mailbox_message")), (0, 0));
    let named = withheld(&taken.archive);
    assert_eq!(named, vec![Missing::PersonalRowsWithheld { kind: MAILBOX, person: None, rows: 3, setting: SETTING }, line(MESSAGE, None)]);
    assert_eq!(rows_of(&taken.archive, "test.note"), 2, "the rows of a kind that says nothing go out");
}

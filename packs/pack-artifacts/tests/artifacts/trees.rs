//! The chief's item ARTIFACTS-PINNED-TREE: an entry of a pinned tree is read by its path, at a version or at a
//! pointer, under the pointer's tier; and another pack asks whether a pointer's tier lets the proved actor through.

use super::sketches;
use super::*;
use core_gate::types::CallAnswer;
use core_pack_api::Audience;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::BlobHash;
use pack_artifacts::{PACK, keys, kinds, pointer_key, words};
use proofs_host::done;
use std::collections::BTreeMap;

const MARKER: &str = "marker-plover tree";

/// A rooted vault with this pack and the test filler `sketches`, named as the filler of its sketches.
fn vault_with_trees() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(sketches::declaration(), sketches::body()));
    vault.install(&declaration());
    vault.install(&sketches::declaration());
    let fillers = Value::Map(BTreeMap::from([(kinds::FILE.as_str().to_owned(), Value::Name(PACK)), (sketches::SKETCH.as_str().to_owned(), Value::Name(sketches::PACK))]));
    done(vault.set(None, keys::KIND_FILLERS, fillers), &Name::new("setting.set"));
    vault
}

/// The Owner draws a sketch that pins a tree and publishes its version 1 at `tier` (the people of `Named` in the frame).
fn published_tree(vault: &mut Vault, label: &str, tier: Tier, audience: Vec<Audience>) -> RowKey {
    let sketch = sketches::key_of(vault.owner(sketches::DRAW, &label.to_string(), home()));
    let publish = Publish { artifact: sketch.clone(), version: 1, pointer: Pointer::Published, tier: Some(tier) };
    let published = vault.owner_frame(verbs::PUBLISH, ActInput { audience, binds: vec![sketch.clone(), pointer_key(&sketch, Pointer::Published)], ..frame_of(&publish) }, home());
    vault.done_or_confirmed(published, &verbs::PUBLISH);
    sketch
}

fn at_pointer(artifact: &RowKey, path: &str) -> TreeReadAsked {
    TreeReadAsked { artifact: artifact.clone(), at: TreeAt::Pointer(Pointer::Published), path: path.into(), from: 0, len: None }
}

fn admits(artifact: &RowKey) -> PointerNamed {
    PointerNamed { artifact: artifact.clone(), pointer: Pointer::Published }
}

fn entry_of(label: &str, path: &str) -> Vec<u8> {
    sketches::tree_of(label).into_iter().find(|(at, _)| at == path).map(|(_, bytes)| bytes).expect("an entry of the test tree")
}

/// Three trees, one at each built tier (the named one names Ned), with Ned and Ula members of `home` (the named
/// tree does not name Ula), Gus holding no Grant and Mia holding the pack's powers at `elsewhere` only.
struct Tiers {
    vault: Vault,
    private: RowKey,
    named: RowKey,
    members: RowKey,
    ned: proofs_host::LetIn,
    ula: proofs_host::LetIn,
    gus: proofs_host::LetIn,
    mia: proofs_host::LetIn,
}

fn three_tiers() -> Tiers {
    let mut vault = vault_with_trees();
    let (ned, ula, gus, mia) = (vault.let_in("Ned", Some(home())), vault.let_in("Ula", Some(home())), vault.let_in("Gus", None), vault.let_in("Mia", Some(elsewhere())));
    let private = published_tree(&mut vault, "private tree", Tier::Private, Vec::new());
    let named = published_tree(&mut vault, "named tree", Tier::Named, vec![Audience::Person(ned.person.0)]);
    let members = published_tree(&mut vault, &format!("{MARKER} of the place"), Tier::PlaceMembers, Vec::new());
    Tiers { vault, private, named, members, ned, ula, gus, mia }
}

#[test]
fn an_entry_of_a_pinned_tree_is_read_by_its_owner_at_the_pointer_and_at_the_version_with_the_hash_and_length_of_the_whole_entry() {
    let mut vault = vault_with_trees();
    let sketch = published_tree(&mut vault, "a tree of the owner", Tier::Private, Vec::new());
    let manifest = entry_of("a tree of the owner", "manifest.json");
    let read: EntryRead = vault.owner(verbs::TREE_READ, &at_pointer(&sketch, "manifest.json"), home());
    assert_eq!(read, EntryRead { version: 1, path: "manifest.json".into(), hash: BlobHash::of(&manifest), total: manifest.len() as u64, bytes: manifest.clone() });
    let stretch: EntryRead = vault.owner(verbs::TREE_READ, &TreeReadAsked { from: 2, len: Some(7), ..at_pointer(&sketch, "manifest.json") }, home());
    assert_eq!((stretch.bytes.as_slice(), stretch.total, stretch.hash), (&manifest[2..9], manifest.len() as u64, BlobHash::of(&manifest)), "a stretch, and what names the whole");
    let handler = entry_of("a tree of the owner", "src/handler.js");
    let at_version: EntryRead = vault.owner(verbs::TREE_READ, &TreeReadAsked { at: TreeAt::Version(1), ..at_pointer(&sketch, "src/handler.js") }, home());
    assert_eq!((at_version.version, at_version.bytes, at_version.hash), (1, handler.clone(), BlobHash::of(&handler)), "the version, under the pointer that pins it");
    // A pointer to a tree is not served whole: the serve names the read, and only to a reader the tier lets through.
    let serve = Serve { artifact: sketch.clone(), pointer: Pointer::Published, link: None, path: String::new(), from: 0, len: None };
    assert_eq!(word(vault.owner_answer(verbs::SERVE, &serve, home())), words::FORM_REFUSED);
}

#[test]
fn a_member_reads_an_entry_of_a_pinned_tree_only_as_its_tier_says_and_neither_without_the_power_nor_with_it_at_another_place() {
    let Tiers { mut vault, private, named, members, ned, ula, gus, mia } = three_tiers();
    // Ula, a member of the place the named tree does not name, reads the place's tree and neither of the others.
    assert_eq!(word(vault.call_as(&ula.key, verbs::TREE_READ, &at_pointer(&private, "manifest.json"), home())), words::NO_TREE_ENTRY);
    assert_eq!(word(vault.call_as(&ula.key, verbs::TREE_READ, &at_pointer(&named, "manifest.json"), home())), words::NO_TREE_ENTRY);
    assert_eq!(vault.done_by::<_, EntryRead>(Some(ula.key), verbs::TREE_READ, &at_pointer(&members, "src/handler.js"), home()).bytes, entry_of(&format!("{MARKER} of the place"), "src/handler.js"));
    // Ned is a member of the place: the private tree is not his, the named one names him, the place's is his place's.
    // A version by its number is judged by the tier of the pointer that pins it, as the pointer itself.
    assert_eq!(word(vault.call_as(&ned.key, verbs::TREE_READ, &at_pointer(&private, "manifest.json"), home())), words::NO_TREE_ENTRY);
    assert_eq!(word(vault.call_as(&ned.key, verbs::TREE_READ, &TreeReadAsked { at: TreeAt::Version(1), ..at_pointer(&private, "manifest.json") }, home())), words::NO_TREE_ENTRY);
    assert_eq!(vault.done_by::<_, EntryRead>(Some(ned.key), verbs::TREE_READ, &TreeReadAsked { at: TreeAt::Version(1), ..at_pointer(&named, "manifest.json") }, home()).version, 1);
    assert_eq!(word(vault.call_as(&ula.key, verbs::TREE_READ, &TreeReadAsked { at: TreeAt::Version(1), ..at_pointer(&named, "manifest.json") }, home())), words::NO_TREE_ENTRY);
    let read: EntryRead = vault.done_by(Some(ned.key), verbs::TREE_READ, &at_pointer(&named, "src/handler.js"), home());
    assert_eq!(read.bytes, entry_of("named tree", "src/handler.js"));
    let read: EntryRead = vault.done_by(Some(ned.key), verbs::TREE_READ, &at_pointer(&members, "manifest.json"), home());
    assert_eq!(read.bytes, entry_of(&format!("{MARKER} of the place"), "manifest.json"));
    let missing_power = Name::new("grant.missing_power");
    for tree in [&private, &named, &members] {
        // In the same place without the power; with the power, at another place.
        assert_eq!(word(vault.call_as(&gus.key, verbs::TREE_READ, &at_pointer(tree, "manifest.json"), home())), missing_power);
        assert_eq!(word(vault.call_as(&mia.key, verbs::TREE_READ, &at_pointer(tree, "manifest.json"), home())), missing_power);
        assert_eq!(word(vault.call_as(&mia.key, verbs::TREE_READ, &at_pointer(tree, "manifest.json"), elsewhere())), words::NO_TREE_ENTRY);
        assert_eq!(word(vault.call_as(&mia.key, verbs::TREE_READ, &TreeReadAsked { at: TreeAt::Version(1), ..at_pointer(tree, "manifest.json") }, elsewhere())), words::NO_TREE_ENTRY);
        // The Owner, who published each, reads each.
        assert_eq!(vault.owner::<_, EntryRead>(verbs::TREE_READ, &at_pointer(tree, "manifest.json"), home()).version, 1);
    }
}

#[test]
fn a_path_not_in_the_tree_a_tree_the_caller_may_not_read_and_an_artifact_that_is_not_there_are_one_answer() {
    let Tiers { mut vault, private, ned, .. } = three_tiers();
    let gone = sketches::key_of(Id::of(TEST, &[b"no sketch was drawn here"]));
    let (text, _) = uploaded(&mut vault, None, "a plain text pins a file, not a tree");
    // `None`: the Owner, who published every tree here.
    let one = |vault: &mut Vault, who: Option<&proofs_host::LetIn>, asked: TreeReadAsked| word(match who {
        Some(who) => vault.call_as(&who.key, verbs::TREE_READ, &asked, home()),
        None => vault.owner_answer(verbs::TREE_READ, &asked, home()),
    });
    let (owner, member) = (None, Some(&ned));
    assert_eq!(one(&mut vault, owner, at_pointer(&private, "src/missing.js")), words::NO_TREE_ENTRY, "a path not in the tree");
    assert_eq!(one(&mut vault, member, at_pointer(&private, "manifest.json")), words::NO_TREE_ENTRY, "a tree the tier does not let through");
    assert_eq!(one(&mut vault, owner, TreeReadAsked { at: TreeAt::Pointer(Pointer::Preview), ..at_pointer(&private, "manifest.json") }), words::NO_TREE_ENTRY, "a pointer that is not there");
    assert_eq!(one(&mut vault, owner, at_pointer(&gone, "manifest.json")), words::NO_TREE_ENTRY, "an artifact that is not there, at a pointer");
    assert_eq!(one(&mut vault, owner, TreeReadAsked { at: TreeAt::Version(1), ..at_pointer(&gone, "manifest.json") }), words::NO_TREE_ENTRY, "and at a version");
    assert_eq!(one(&mut vault, owner, TreeReadAsked { at: TreeAt::Version(1), ..at_pointer(&private, "src/missing.js") }), words::NO_TREE_ENTRY, "a path not in a version's tree");
    assert_eq!(one(&mut vault, owner, TreeReadAsked { at: TreeAt::Version(1), ..at_pointer(&text, "manifest.json") }), words::NO_TREE_ENTRY, "a version no pointer pins");
    assert_eq!(one(&mut vault, owner, TreeReadAsked { at: TreeAt::Version(2), ..at_pointer(&private, "manifest.json") }), words::NO_TREE_ENTRY, "a version that is not the pinned one");
    // A path is judged first, as the old route judged it, whatever stands: it tells nothing of a tree.
    for path in ["", "../manifest.json", "/manifest.json", "src//handler.js", "src/./handler.js", "src\\handler.js", "a\u{7}b"] {
        assert_eq!(one(&mut vault, owner, at_pointer(&private, path)), words::FORM_REFUSED, "{path:?}");
        assert_eq!(one(&mut vault, member, at_pointer(&gone, path)), words::FORM_REFUSED, "{path:?}");
    }
    assert_eq!(one(&mut vault, owner, at_pointer(&private, &"a/".repeat(40_000))), words::FORM_REFUSED, "a path past its bound");
    // A serve of the tree's pointer by a reader the tier does not let through is the serve's one answer, as before.
    let serve = Serve { artifact: private.clone(), pointer: Pointer::Published, link: None, path: String::new(), from: 0, len: None };
    assert_eq!(word(vault.call_as(&ned.key, verbs::SERVE, &serve, home())), words::NOT_PUBLISHED);
    // A filler whose entry is not the bytes its tree names: no pointer is written.
    let forged = sketches::key_of(vault.owner(sketches::DRAW, &"forged tree".to_string(), home()));
    let publish = Publish { artifact: forged.clone(), version: 1, pointer: Pointer::Published, tier: Some(Tier::Private) };
    assert_eq!(word(vault.owner_frame(verbs::PUBLISH, ActInput { binds: vec![forged.clone(), pointer_key(&forged, Pointer::Published)], ..frame_of(&publish) }, home())), words::FILLER_UNREADABLE);
    assert_eq!(word(vault.owner_answer(verbs::TREE_READ, &at_pointer(&forged, "manifest.json"), home())), words::NO_TREE_ENTRY);
    assert_eq!(word(vault.owner_answer(verbs::TREE_READ, &TreeReadAsked { at: TreeAt::Version(1), ..at_pointer(&forged, "src/handler.js") }, home())), words::NO_TREE_ENTRY);
}

#[test]
fn the_tiers_answer_for_another_pack_admits_exactly_the_callers_its_tier_lets_through_and_tells_nothing_more() {
    let Tiers { mut vault, private, named, members, ned, ula, gus, mia } = three_tiers();
    let admitted = |vault: &mut Vault, key: &proofs_host::LetIn, artifact: &RowKey, place| vault.done_by::<_, Admission>(Some(key.key), verbs::ADMITS, &admits(artifact), place).admitted;
    let by_owner = |vault: &mut Vault, asked: PointerNamed| vault.owner::<_, Admission>(verbs::ADMITS, &asked, home()).admitted;
    for tree in [&private, &named, &members] {
        assert!(by_owner(&mut vault, admits(tree)), "the one who published");
    }
    assert_eq!([&private, &named, &members].map(|tree| admitted(&mut vault, &ned, tree, home())), [false, true, true], "Ned, as each tier says");
    assert_eq!([&private, &named, &members].map(|tree| admitted(&mut vault, &ula, tree, home())), [false, false, true], "Ula, whom the named tree does not name");
    let gone = sketches::key_of(Id::of(TEST, &[b"no sketch was drawn here"]));
    assert!(!by_owner(&mut vault, admits(&gone)), "an artifact that is not there: the same answer as a pointer not let through");
    assert!(!by_owner(&mut vault, PointerNamed { artifact: private.clone(), pointer: Pointer::Preview }), "a pointer that is not there");
    let missing_power = Name::new("grant.missing_power");
    for tree in [&private, &named, &members] {
        assert_eq!(word(vault.call_as(&gus.key, verbs::ADMITS, &admits(tree), home())), missing_power);
        assert_eq!(word(vault.call_as(&mia.key, verbs::ADMITS, &admits(tree), home())), missing_power);
        assert!(!admitted(&mut vault, &mia, tree, elsewhere()), "with the power at another place");
    }
}

#[test]
fn after_a_close_and_a_reopen_a_pinned_trees_entries_and_the_tiers_answers_are_the_same() {
    let Tiers { mut vault, private, named, members, ned, .. } = three_tiers();
    let answers = |vault: &mut Vault| {
        [&private, &named, &members].map(|tree| {
            let read = match vault.call_as(&ned.key, verbs::TREE_READ, &at_pointer(tree, "manifest.json"), home()) {
                CallAnswer::Done { output, .. } => Ok(postcard::from_bytes::<EntryRead>(&output).expect("an entry read")),
                other => Err(word(other)),
            };
            (read, vault.done_by::<_, Admission>(Some(ned.key), verbs::ADMITS, &admits(tree), home()).admitted)
        })
    };
    let before = answers(&mut vault);
    assert_eq!(before.iter().map(|(read, admitted)| (read.is_ok(), *admitted)).collect::<Vec<_>>(), vec![(false, false), (true, true), (true, true)]);
    vault.close();
    vault.reopen();
    vault.ticks(2);
    assert_eq!(answers(&mut vault), before, "the same answers after the reopen");
}

#[test]
fn an_erase_of_the_artifact_takes_the_pinned_trees_row_and_every_entrys_bytes_with_the_body_switched_off() {
    let Tiers { mut vault, members, .. } = three_tiers();
    let held = vault.large_bytes_holding(MARKER.as_bytes());
    assert!(held.iter().any(|used| used.contains("artifacts.pointer")), "the tree's row uses the entries' bytes: {held:?}");
    assert!(vault.stored_rows().iter().any(|(key, row)| row.kind == kinds::POINTER_TREE && key.key.starts_with(&members.key)), "the sketch's tree row is stored under its key");
    vault.reopen();
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&members, home());
    let left: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.key.starts_with(&members.key)).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    assert_eq!(left, Vec::<String>::new(), "no row of the erased sketch's tree or pointer is left");
    assert!(vault.tables_holding(MARKER.as_bytes()).is_empty(), "no row holds the tree's words");
    let bytes = vault.large_bytes_holding(MARKER.as_bytes());
    assert!(bytes.is_empty(), "large bytes that still hold the tree's entries: {bytes:?}");
}

/// The Owner publishes (or previews) `version` of `sketch` at `tier`; the publish is confirmed when it is held.
fn publish_version(vault: &mut Vault, sketch: &RowKey, version: u64, pointer: Pointer, tier: Tier) {
    let publish = Publish { artifact: sketch.clone(), version, pointer, tier: Some(tier) };
    let published = vault.owner_frame(verbs::PUBLISH, ActInput { binds: vec![sketch.clone(), pointer_key(sketch, pointer)], ..frame_of(&publish) }, home());
    vault.done_or_confirmed(published, &verbs::PUBLISH);
}

/// The `artifacts.pointer_tree` rows stored under a sketch's key, read after a close; the vault is opened again.
fn tree_rows_of(vault: &mut Vault, sketch: &RowKey) -> usize {
    let rows = vault.stored_rows().into_iter().filter(|(key, row)| row.kind == kinds::POINTER_TREE && key.key.starts_with(&sketch.key)).count();
    vault.reopen();
    rows
}

#[test]
fn a_tree_row_a_publish_of_a_file_deleted_and_the_second_machine_brought_back_is_no_tree_to_the_serve_the_read_or_any_member() {
    let mut vault = vault_with_trees();
    let (ned, mia) = (vault.let_in("Ned", Some(home())), vault.let_in("Mia", Some(elsewhere())));
    let label = format!("{MARKER} private {}", sketches::THEN_A_FILE);
    let sketch = published_tree(&mut vault, &label, Tier::Private, Vec::new());
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    assert_eq!(tree_rows_of(&mut second, &sketch), 1, "the second machine holds the private tree's row");
    // Published over with a FILE, wider: every member of the place reads it.
    publish_version(&mut vault, &sketch, 2, Pointer::Published, Tier::PlaceMembers);
    assert_eq!(tree_rows_of(&mut vault, &sketch), 0, "the publish of a file deleted the tree's row here");
    // A body's delete travels (need ART-N5): the second machine's one late copy of the tree's row crosses the delete
    // and is refused; after the exchange the row is gone on both machines. (Before, it came back from the second
    // machine; what follows held then too: no entry of the private tree is read by anybody.)
    vault.exchange_after_an_erase_with(&mut second);
    vault.exchange_with(&mut second);
    assert_eq!((tree_rows_of(&mut vault, &sketch), tree_rows_of(&mut second, &sketch)), (0, 0), "the deleted tree row stays deleted on both machines");
    let file = sketches::svg(&sketches::label_at(&label, 2));
    let serve = Serve { artifact: sketch.clone(), pointer: Pointer::Published, link: None, path: String::new(), from: 0, len: None };
    let served: BytesRead = vault.done_by(Some(ned.key), verbs::SERVE, &serve, home());
    assert_eq!((served.version, served.bytes), (2, file.clone()), "a member the new tier lets through is served the file");
    assert_eq!(vault.owner::<_, BytesRead>(verbs::SERVE, &serve, home()).bytes, file, "and the Owner");
    assert_eq!(word(vault.call_as(&mia.key, verbs::SERVE, &serve, elsewhere())), words::NOT_PUBLISHED, "a caller the tier does not let through");
    // No entry of the private tree is read by anybody, at the pointer or at the version it pins now. (Version 1 is
    // pinned by no pointer here: its read says nothing of the mend, and is not asked.)
    for path in ["manifest.json", "src/handler.js"] {
        for at in [TreeAt::Pointer(Pointer::Published), TreeAt::Version(2)] {
            let asked = TreeReadAsked { at, ..at_pointer(&sketch, path) };
            assert_eq!(word(vault.owner_answer(verbs::TREE_READ, &asked, home())), words::NO_TREE_ENTRY, "the Owner, {path}");
            assert_eq!(word(vault.call_as(&ned.key, verbs::TREE_READ, &asked, home())), words::NO_TREE_ENTRY, "Ned, {path}");
            assert_eq!(word(vault.call_as(&mia.key, verbs::TREE_READ, &asked, elsewhere())), words::NO_TREE_ENTRY, "Mia, {path}");
        }
    }
    assert!(vault.done_by::<_, Admission>(Some(ned.key), verbs::ADMITS, &admits(&sketch), home()).admitted, "the file's tier admits Ned");
    assert!(!vault.done_by::<_, Admission>(Some(mia.key), verbs::ADMITS, &admits(&sketch), elsewhere()).admitted, "and not Mia");
}

#[test]
fn a_version_is_read_under_a_published_tree_and_a_preview_of_another_tree_each_with_its_own_entries_and_a_repoint_to_another_tree_serves_only_the_new_trees_entries() {
    let mut vault = vault_with_trees();
    let (ned, mia) = (vault.let_in("Ned", Some(home())), vault.let_in("Mia", Some(elsewhere())));
    let label = format!("{MARKER} {}", sketches::THEN_ANOTHER_TREE);
    let second = sketches::label_at(&label, 2);
    let sketch = published_tree(&mut vault, &label, Tier::PlaceMembers, Vec::new());
    publish_version(&mut vault, &sketch, 2, Pointer::Preview, Tier::PlaceMembers);
    for (version, of) in [(1, &label), (2, &second)] {
        let asked = TreeReadAsked { at: TreeAt::Version(version), ..at_pointer(&sketch, "manifest.json") };
        let read: EntryRead = vault.done_by(Some(ned.key), verbs::TREE_READ, &asked, home());
        assert_eq!((read.version, read.bytes), (version, entry_of(of, "manifest.json")), "version {version}, under the pointer that pins it");
        assert_eq!(word(vault.call_as(&mia.key, verbs::TREE_READ, &asked, elsewhere())), words::NO_TREE_ENTRY, "a caller the tier does not let through");
    }
    let repoint = Repoint { artifact: sketch.clone(), pointer: Pointer::Published, expected: 1, version: 2 };
    let moved = vault.owner_frame(verbs::REPOINT, ActInput { binds: vec![sketch.clone(), pointer_key(&sketch, Pointer::Published)], ..frame_of(&repoint) }, home());
    vault.done_or_confirmed(moved, &verbs::REPOINT);
    let read: EntryRead = vault.done_by(Some(ned.key), verbs::TREE_READ, &at_pointer(&sketch, "src/handler.js"), home());
    assert_eq!((read.version, read.bytes), (2, entry_of(&second, "src/handler.js")), "the new tree, under the new version");
    let asked = TreeReadAsked { at: TreeAt::Version(1), ..at_pointer(&sketch, "src/handler.js") };
    assert_eq!(word(vault.call_as(&ned.key, verbs::TREE_READ, &asked, home())), words::NO_TREE_ENTRY, "no pointer pins version 1 now");
    assert_eq!(word(vault.call_as(&mia.key, verbs::TREE_READ, &at_pointer(&sketch, "src/handler.js"), elsewhere())), words::NO_TREE_ENTRY);
}

#[test]
fn a_pinned_trees_path_is_stored_at_four_thousand_and_ninety_six_bytes_and_refused_one_byte_past() {
    assert_eq!(pack_artifacts::serve_check::PINNED_PATH_MAX_BYTES, 4096);
    let mut vault = vault_with_trees();
    let at = published_tree(&mut vault, &format!("tree {}", sketches::PATH_AT_THE_BOUND), Tier::Private, Vec::new());
    let read: EntryRead = vault.owner(verbs::TREE_READ, &at_pointer(&at, &"p".repeat(4096)), home());
    assert_eq!(read.bytes, b"an entry at a long path".to_vec());
    let past = sketches::key_of(vault.owner(sketches::DRAW, &format!("tree {}", sketches::PATH_PAST_THE_BOUND), home()));
    let publish = Publish { artifact: past.clone(), version: 1, pointer: Pointer::Published, tier: Some(Tier::Private) };
    assert_eq!(word(vault.owner_frame(verbs::PUBLISH, ActInput { binds: vec![past.clone(), pointer_key(&past, Pointer::Published)], ..frame_of(&publish) }, home())), words::FILLER_UNREADABLE);
    assert_eq!(word(vault.owner_answer(verbs::TREE_READ, &at_pointer(&past, "manifest.json"), home())), words::NO_TREE_ENTRY, "nothing was pinned");
}

#[test]
fn an_unpublish_of_a_pointer_to_a_tree_takes_its_tree_row_and_every_entrys_bytes() {
    let mut vault = vault_with_trees();
    let sketch = published_tree(&mut vault, &format!("{MARKER} to unpublish"), Tier::Private, Vec::new());
    assert!(!vault.large_bytes_holding(MARKER.as_bytes()).is_empty(), "the tree's row holds the entries' bytes");
    vault.reopen();
    done(vault.owner_answer(verbs::UNPUBLISH, &admits(&sketch), home()), &verbs::UNPUBLISH);
    assert_eq!(tree_rows_of(&mut vault, &sketch), 0, "the tree's row went with its pointer");
    let held = vault.large_bytes_holding(MARKER.as_bytes());
    assert!(held.is_empty(), "large bytes that still hold the tree's entries: {held:?}");
}

#[test]
fn another_packs_body_asks_admits_for_its_outer_caller_and_the_proved_actor_of_the_nested_act_is_that_caller_never_the_calling_pack() {
    let Tiers { mut vault, private, named, members, ned, ula, mia, .. } = three_tiers();
    let through = |vault: &mut Vault, who: Option<&proofs_host::LetIn>, tree: &RowKey, place| vault.done_by::<_, Admission>(who.map(|one| one.key), sketches::ASK_ADMITS, &admits(tree), place).admitted;
    let trees = [&private, &named, &members];
    // The answer differs by the OUTER caller, as each tier says; were the actor the pack `sketches`, it would not.
    assert_eq!(trees.map(|tree| through(&mut vault, None, tree, home())), [true, true, true], "the Owner, who published each");
    assert_eq!(trees.map(|tree| through(&mut vault, Some(&ned), tree, home())), [false, true, true], "Ned, as each tier says");
    assert_eq!(trees.map(|tree| through(&mut vault, Some(&ula), tree, home())), [false, false, true], "Ula, whom the named tree does not name");
    assert_eq!(trees.map(|tree| through(&mut vault, Some(&mia), tree, elsewhere())), [false, false, false], "Mia, at another place");
}

#[test]
fn a_tree_of_three_hundred_entries_named_out_of_order_is_read_at_its_first_a_middle_and_its_last_path() {
    let mut vault = vault_with_trees();
    let label = format!("a tree of {}", sketches::THREE_HUNDRED_ENTRIES);
    let sketch = published_tree(&mut vault, &label, Tier::Private, Vec::new());
    // The first, a middle and the last by path; and the filler's own first (manifest.json) and last (e/293).
    for path in ["e/000", "e/150", "e/299", "manifest.json", "src/handler.js", "e/293"] {
        let read: EntryRead = vault.owner(verbs::TREE_READ, &at_pointer(&sketch, path), home());
        assert_eq!((read.path.as_str(), read.bytes), (path, entry_of(&label, path)), "{path}");
    }
    for path in ["e/300", "a", "zz", "e/15"] {
        assert_eq!(word(vault.owner_answer(verbs::TREE_READ, &at_pointer(&sketch, path), home())), words::NO_TREE_ENTRY, "{path}");
    }
}

#[test]
fn a_tree_that_names_one_hundred_thousand_and_one_entries_is_refused_over_ceiling_before_any_entry_is_asked() {
    assert_eq!(pack_artifacts::serve_check::TREE_ENTRIES_MAX, 100_000);
    let mut vault = vault_with_trees();
    // The filler refuses every entry of this tree: had one been asked before the count, the publish would end in
    // that refusal's word and not in the ceiling's.
    let label = format!("tree {}", sketches::PAST_THE_CEILING);
    assert_eq!(sketches::tree_of(&label).len(), 100_001);
    let sketch = sketches::key_of(vault.owner(sketches::DRAW, &label, home()));
    let publish = Publish { artifact: sketch.clone(), version: 1, pointer: Pointer::Published, tier: Some(Tier::Private) };
    assert_eq!(word(vault.owner_frame(verbs::PUBLISH, ActInput { binds: vec![sketch.clone(), pointer_key(&sketch, Pointer::Published)], ..frame_of(&publish) }, home())), words::OVER_CEILING);
    assert_eq!(word(vault.owner_answer(verbs::TREE_READ, &at_pointer(&sketch, "manifest.json"), home())), words::NO_TREE_ENTRY, "nothing was pinned");
}

/// MARKER of need ART-N5, turned round now that the core gives a delete that travels (the name is the baseline's and
/// stays): an unpublish is a body's plain Delete, and on a vault with two machines the pointer is gone on every
/// machine after the exchange; the serve, the tree read and `artifacts.admits` refuse the tier's readers on both.
/// (The second machine's copy crosses the delete on the way once and is refused by the machine that unpublished:
/// `exchange_after_an_erase_with`.)
#[test]
fn marker_art_n5_an_unpublished_pointer_comes_back_from_a_second_machine_at_the_exchange_until_the_core_gives_a_delete_that_travels() {
    let mut vault = vault_with_trees();
    let ned = vault.let_in("Ned", Some(home()));
    let sketch = published_tree(&mut vault, &format!("{MARKER} to unpublish on one machine"), Tier::PlaceMembers, Vec::new());
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    let serve = Serve { artifact: sketch.clone(), pointer: Pointer::Published, link: None, path: String::new(), from: 0, len: None };
    let reads = |vault: &mut Vault| {
        let admitted = vault.done_by::<_, Admission>(Some(ned.key), verbs::ADMITS, &admits(&sketch), home()).admitted;
        let read = matches!(vault.call_as(&ned.key, verbs::TREE_READ, &at_pointer(&sketch, "manifest.json"), home()), CallAnswer::Done { .. });
        (admitted, read, word(vault.call_as(&ned.key, verbs::SERVE, &serve, home())))
    };
    assert_eq!(reads(&mut vault), (true, true, words::FORM_REFUSED), "published: Ned is let through (a tree is read entry by entry)");
    done(vault.owner_answer(verbs::UNPUBLISH, &admits(&sketch), home()), &verbs::UNPUBLISH);
    assert_eq!(reads(&mut vault), (false, false, words::NOT_PUBLISHED), "unpublished, on this machine");
    vault.exchange_after_an_erase_with(&mut second);
    vault.exchange_with(&mut second);
    assert_eq!(reads(&mut vault), (false, false, words::NOT_PUBLISHED), "unpublished on every machine: no exchange brings the pointer back");
    assert_eq!(reads(&mut second), (false, false, words::NOT_PUBLISHED), "and the second machine no longer serves it");
}

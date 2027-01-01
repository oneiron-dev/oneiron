//! The chief's item ARTIFACTS-PINNED-TREE: an entry of a pinned tree is read by its path, at a version or at a
//! pointer, under the pointer's tier; and another pack asks whether a pointer's tier lets the proved actor through.

use super::sketches;
use super::*;
use core_gate::types::CallAnswer;
use core_pack_api::Audience;
use core_pack_api::decls::setting::Value;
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
    TreeReadAsked {
        artifact: artifact.clone(),
        at: TreeAt::Pointer(Pointer::Published),
        path: path.into(),
        from: 0,
        len: None,
        encoding: None,
        if_none_match: None,
    }
}

#[test]
fn a_tree_entry_etag_matches_only_the_requested_range() {
    use base64::{Engine, engine::general_purpose::STANDARD};

    let mut v = vault_with_trees();
    let tree = published_tree(&mut v, MARKER, Tier::Private, Vec::new());
    let mut ask = at_pointer(&tree, "manifest.json");
    let full: EntryRead = v.owner(verbs::TREE_READ, &ask, home());
    ask.if_none_match = Some(full.etag.expect("whole entry ETag"));
    ask.from = 1;
    ask.len = Some(4);
    ask.encoding = Some("base64".into());
    let part: EntryRead = v.owner(verbs::TREE_READ, &ask, home());
    assert_eq!(part.bytes_b64, Some(STANDARD.encode(&full.bytes[1..5])));
    assert!(part.bytes.is_empty());
    ask.if_none_match = Some(part.etag.expect("range ETag"));
    ask.encoding = None;
    let hit: EntryRead = v.owner(verbs::TREE_READ, &ask, home());
    assert_eq!(hit.not_modified, Some(true));
    assert!(hit.bytes.is_empty() && hit.bytes_b64.is_none());
}

fn admits(artifact: &RowKey) -> PointerNamed {
    PointerNamed { artifact: artifact.clone(), pointer: Pointer::Published }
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
    let serve = Serve {
        artifact: private.clone(),
        pointer: Pointer::Published,
        link: None,
        path: String::new(),
        from: 0,
        len: None,
        encoding: None,
        if_none_match: None,
    };
    assert_eq!(word(vault.call_as(&ned.key, verbs::SERVE, &serve, home())), words::NOT_PUBLISHED);
    // A filler whose entry is not the bytes its tree names: no pointer is written.
    let forged = sketches::key_of(vault.owner(sketches::DRAW, &"forged tree".to_string(), home()));
    let publish = Publish { artifact: forged.clone(), version: 1, pointer: Pointer::Published, tier: Some(Tier::Private) };
    assert_eq!(word(vault.owner_frame(verbs::PUBLISH, ActInput { binds: vec![forged.clone(), pointer_key(&forged, Pointer::Published)], ..frame_of(&publish) }, home())), words::FILLER_UNREADABLE);
    assert_eq!(word(vault.owner_answer(verbs::TREE_READ, &at_pointer(&forged, "manifest.json"), home())), words::NO_TREE_ENTRY);
    assert_eq!(word(vault.owner_answer(verbs::TREE_READ, &TreeReadAsked { at: TreeAt::Version(1), ..at_pointer(&forged, "src/handler.js") }, home())), words::NO_TREE_ENTRY);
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
    let serve = Serve {
        artifact: sketch.clone(),
        pointer: Pointer::Published,
        link: None,
        path: String::new(),
        from: 0,
        len: None,
        encoding: None,
        if_none_match: None,
    };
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

//! Bundle flows through the same page pack and real Gate as the document tests.
#[path = "../../tests/documents/pages.rs"]
mod pages;

use crate::forms::*;
use crate::{keys, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::document::DocumentId;
use core_pack_api::layout::DocumentCut;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::BlobHash;
use proofs_host::{Build, Vault, decode, done, refused};

pub(super) fn id(bytes: &[u8]) -> Id {
    Id::of(Purpose::new("documents.bundle_test"), &[bytes])
}

pub(super) fn place() -> Place {
    Place::whole_world(id(b"world"))
}

pub(super) fn vault() -> Vault {
    let build = Build::default()
        .with_pack(pages::declaration(), pages::body())
        .with_pack(crate::declaration(), crate::body());
    let mut vault = Vault::open(build);
    vault.install(&pages::declaration());
    vault.install(&crate::declaration());
    vault
}

fn read(v: &mut Vault, entity: EntityId) -> TextSeen {
    let args = ReadArgs::Text {
        document: DocumentId::head(entity),
        at: None,
    };
    let DocumentSeen::Text(text) = v.owner(verbs::READ, &args, place()) else {
        panic!("text")
    };
    text
}

pub(super) fn entry(v: &mut Vault, name: &str, text: &str) -> BundleEntryV1 {
    let page = pages::PageArgs {
        name: name.into(),
        text: text.into(),
        closed: false,
        sources: Vec::new(),
    };
    let entity = EntityId(v.owner(pages::WRITE, &page, place()));
    BundleEntryV1 {
        entity,
        expected_head: Some(DocumentCut {
            text: read(v, entity).version,
            layout: None,
        }),
        path_bytes: name.as_bytes().to_vec(),
        mode: FileMode::File,
        file_id: id(name.as_bytes()),
        previous_path_bytes: None,
        payload: BundlePayloadV1::TextLayout {
            text: None,
            layout: Vec::new(),
        },
    }
}

pub(super) fn request(entries: Vec<BundleEntryV1>) -> StageBundleV1 {
    StageBundleV1 {
        schema_version: 1,
        request_id: id(b"request"),
        change_id: id(b"native"),
        parents: vec![id(b"parent")],
        predecessors: Vec::new(),
        entries,
        fork_accepts: Vec::new(),
        checkpoint_unverified: false,
        policy: None,
    }
}

fn rewrite(v: &mut Vault, entity: EntityId, text: &str, proposal: Option<Id>) -> Forked {
    let args = RewriteArgs {
        entity,
        at: None,
        text: text.into(),
        proposal,
        reason: None,
        sources: Vec::new(),
    };
    v.owner(verbs::REWRITE, &args, place())
}

fn accept(fork: DocumentId) -> BundleForkAcceptV1 {
    BundleForkAcceptV1 {
        entity: fork.entity,
        fork,
        how: AcceptHow::Merge,
        at: None,
    }
}

fn fork(v: &mut Vault, entity: EntityId, text: &str) -> BundleForkAcceptV1 {
    accept(rewrite(v, entity, text, None).fork)
}

#[test]
fn partial_proposal_leaves_both_heads_forks_and_bundle_receipt_untouched() {
    let mut v = vault();
    let a = entry(&mut v, "a", "first");
    let b = entry(&mut v, "b", "middle");
    let (first, second) = (a.entity, b.entity);
    let left = rewrite(&mut v, second, "left middle", None);
    let right = rewrite(&mut v, second, "middle right", Some(left.proposal));
    let mut args = request(vec![a, b]);
    args.fork_accepts = vec![fork(&mut v, first, "first!"), accept(right.fork)];

    // HEAD_MOVE includes the immutable request and the receipt-covered root key.
    let stored = |v: &mut Vault| {
        v.rows_and_reopen()
            .into_iter()
            .filter(|(k, _)| k.table == crate::kinds::HEAD_MOVE || k.table == crate::kinds::FORK)
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let heads = |v: &mut Vault| (read(v, first), read(v, second));
    let before = (heads(&mut v), stored(&mut v));
    let why = refused(v.owner_answer(verbs::STAGE_BUNDLE, &args, place()));
    assert_eq!(why.word, words::VERDICT_FOR_EACH_FORK);
    assert_eq!((heads(&mut v), stored(&mut v)), before);

    // The same request id is still free. Join in caller order, not scan order.
    args.fork_accepts.push(accept(left.fork));
    let (output, receipt) = done(
        v.owner_answer(verbs::STAGE_BUNDLE, &args, place()),
        &verbs::STAGE_BUNDLE,
    );
    let answer: BundleSettledV1 = decode(&output);
    assert!(receipt.changed.contains(&answer.receipt_key().unwrap()));
    assert_eq!(answer.settled_forks.len(), 3);
    assert_eq!(answer.settled_forks[1].forks[0].fork, right.fork);
    assert_eq!(read(&mut v, first).text, "first!");
    assert_eq!(read(&mut v, second).text, "left middle right");
}

#[test]
fn bundle_ignores_settled_siblings_and_other_proposals() {
    let mut v = vault();
    let page = entry(&mut v, "a", "middle");
    let entity = page.entity;
    let left = rewrite(&mut v, entity, "left middle", None);
    let right = rewrite(&mut v, entity, "middle right", Some(left.proposal));
    let _other = rewrite(&mut v, entity, "unrelated", None);
    let _: Settled = v.owner(verbs::REJECT, &ForkRef { fork: left.fork }, place());
    let mut args = request(vec![page]);
    args.fork_accepts.push(accept(right.fork));
    let answer: BundleSettledV1 = v.owner(verbs::STAGE_BUNDLE, &args, place());
    assert_eq!(answer.settled_forks.len(), 1);
    assert_eq!(read(&mut v, entity).text, "middle right");
}

#[test]
fn bundle_imports_chain_across_documents_and_one_undo_survives_reopen_and_replay() {
    let mut v = vault();
    let a = entry(&mut v, "a", "middle");
    let b = entry(&mut v, "b", "second");
    let (first, second) = (a.entity, b.entity);
    let mut args = request(vec![a, b]);
    args.fork_accepts = vec![
        fork(&mut v, first, "left middle"),
        fork(&mut v, first, "middle right"),
        fork(&mut v, second, "second!"),
    ];
    let (output, receipt) = done(
        v.owner_answer(verbs::STAGE_BUNDLE, &args, place()),
        &verbs::STAGE_BUNDLE,
    );
    let answer: BundleSettledV1 = decode(&output);
    assert!(receipt.changed.contains(&answer.receipt_key().unwrap()));
    assert_eq!(answer.pin.initial_revisions.len(), 5);
    assert_eq!(answer.settled_forks.len(), 3);
    let merged = read(&mut v, first);
    assert_eq!(merged.text, "left middle right");
    assert_eq!(merged.version.heads.len(), 1);
    assert_eq!(answer.settled_forks[1].head.as_ref(), Some(&merged.version));
    assert_eq!(read(&mut v, second).text, "second!");
    v.reopen();
    let undo = UndoAcceptArgs {
        entity: second,
        head_move: answer.pin.head_move,
    };
    let _: Settled = v.owner(verbs::UNDO_ACCEPT, &undo, place());
    assert_eq!(read(&mut v, first).text, "middle");
    assert_eq!(read(&mut v, second).text, "second");
    let replay: BundleSettledV1 = v.owner(verbs::STAGE_BUNDLE, &args, place());
    assert_eq!(replay.pin.act, answer.pin.act);
    assert_eq!(read(&mut v, first).text, "middle");
    assert_eq!(
        refused(v.owner_answer(verbs::UNDO_ACCEPT, &undo, place())).word,
        words::NO_SUCH_HEAD_MOVE
    );
    args.change_id = id(b"different");
    assert_eq!(
        refused(v.owner_answer(verbs::STAGE_BUNDLE, &args, place())).word,
        words::INPUT_UNREADABLE
    );
}

#[test]
fn stale_bundle_returns_tree_terms_and_a_revoked_writer_cannot_move_other_heads() {
    let mut v = vault();
    let mut a = entry(&mut v, "a", "one");
    let mut b = entry(&mut v, "b", "two");
    let first = a.entity;
    let other = fork(&mut v, b.entity, "two!");
    let accept = AcceptArgs::Fork {
        fork: other.fork,
        how: AcceptHow::Merge,
    };
    let _: Settled = v.owner(verbs::ACCEPT, &accept, place());
    let write = |s: &str| BundlePayloadV1::TextLayout {
        text: Some(s.into()),
        layout: Vec::new(),
    };
    a.payload = write("three");
    b.payload = write("four");
    let mut args = request(vec![a, b]);
    let answer: BundleSettledV1 = v.owner(verbs::STAGE_BUNDLE, &args, place());
    let conflict = answer.conflicts.unwrap();
    assert_eq!(conflict.conflicting_paths, vec![b"b".to_vec()]);
    assert!(!conflict.tree.is_resolved());
    assert!(!answer.receipt_covered);
    assert_eq!(read(&mut v, first).text, "one");
    let page = pages::PageArgs {
        name: "closed".into(),
        text: "sealed".into(),
        closed: true,
        sources: vec![],
    };
    let closed = EntityId(v.owner(pages::WRITE, &page, place()));
    args.entries[1].entity = closed;
    args.entries[1].expected_head = None;
    refused(v.owner_answer(verbs::STAGE_BUNDLE, &args, place()));
    assert_eq!(read(&mut v, first).text, "one");
    assert_eq!(read(&mut v, closed).text, "sealed");
}

#[test]
fn native_bytes_rename_mode_and_proofs_survive_projection_but_not_lineage_erasure() {
    let mut v = vault();
    let a = entry(&mut v, "a", "line\r\n");
    let mut b = entry(&mut v, "opaque", "");
    let mut c = entry(&mut v, "link", "");
    let raw = vec![0, 255, 128];
    b.payload = BundlePayloadV1::OpaqueBlob {
        hash: BlobHash::of(&raw),
        bytes: raw.clone(),
    };
    c.mode = FileMode::Symlink;
    c.payload = BundlePayloadV1::Symlink(vec![254, 47, 97]);
    let mut args = request(vec![c, b, a]);
    args.checkpoint_unverified = true;
    let checkpoint: BundleSettledV1 = v.owner(verbs::STAGE_BUNDLE, &args, place());
    assert!(checkpoint.receipt_key().is_none());
    assert!(checkpoint.proofs.iter().all(|p| !p.verified_by_receipt));
    args.predecessors.push(args.request_id);
    args.request_id = id(b"rename");
    args.checkpoint_unverified = false;
    args.entries[2].previous_path_bytes = Some(b"a".to_vec());
    args.entries[2].path_bytes = vec![255, 47, 97];
    args.entries[2].mode = FileMode::Exec;
    let bytes = postcard::to_allocvec(&args).unwrap();
    let decoded: StageBundleV1 = decode(&bytes);
    assert_eq!(decoded.entries, args.entries);
    let answer: BundleSettledV1 = v.owner(verbs::STAGE_BUNDLE, &args, place());
    assert_eq!(answer.change_id, checkpoint.change_id);
    assert_ne!(answer.pin.parents, answer.pin.predecessors);
    let mut full = answer.project(|_| true);
    let mut reversed = full.leaves.clone();
    reversed.reverse();
    assert_eq!(BundleProjectionV1::build(reversed).tree_id, answer.tree_id);
    let contents: [&[u8]; 3] = [&[254, 47, 97], &raw, b"line\r\n"];
    for ((opening, proof), content) in full.leaves.iter().zip(contents) {
        assert!(proof.verified_by_receipt && proof.verify(answer.tree_id, opening, content));
        let mut changed = content.to_vec();
        changed[0] ^= 1;
        assert!(!proof.verify(answer.tree_id, opening, &changed));
    }
    let thin = answer.project(|opening| opening.file_id == id(b"a"));
    assert_eq!(thin.leaves.len(), 1);
    let old = &thin.leaves[0].1;
    assert_eq!(old.path_bytes, vec![255, 47, 97]);
    assert_eq!(old.mode, 0o100755);
    assert!(!thin.allows(id(b"opaque"), &full.leaves[1].1));
    let map = full
        .erase(id(b"opaque"), &[(id(b"opaque"), id(b"link"))])
        .unwrap();
    assert_eq!(map.exports.len(), 1);
    assert_eq!(map.exports[0].0, id(b"a"));
    assert_ne!(map.exports[0].1, map.exports[0].2);
    assert!(!full.allows(id(b"a"), old));
    assert!(!full.leaves[0].1.verified_by_receipt);

    let mut mode_only = args.entries[2].clone();
    mode_only.previous_path_bytes = None;
    mode_only.mode = FileMode::File;
    let mut next = request(vec![mode_only]);
    next.request_id = id(b"chmod");
    let chmod: BundleSettledV1 = v.owner(verbs::STAGE_BUNDLE, &next, place());
    assert_eq!(chmod.proofs[0].mode, 0o100644);
    assert_eq!(read(&mut v, args.entries[2].entity).text, "line\r\n");

    // Memory's erasure of a source must reach the old group proof, not a later
    // generation of the unrelated survivor. Neither key contains the file bytes.
    let source = super::entity_key(args.entries[1].entity);
    v.erase_confirmed(&source, place());
    let erased = (0..8)
        .find_map(|_| v.ticks(1).into_iter().find(|r| r.changed.contains(&source)))
        .unwrap();
    assert!(erased.changed.contains(&answer.receipt_key().unwrap()));
    assert!(!erased.changed.contains(&chmod.receipt_key().unwrap()));
}

#[test]
fn erasing_a_document_leaves_its_bundle_path_free_for_a_new_document() {
    let mut v = vault();
    let a = entry(&mut v, "x", "first");
    let source = super::entity_key(a.entity);
    let first: BundleSettledV1 = v.owner(verbs::STAGE_BUNDLE, &request(vec![a]), place());
    assert!(first.receipt_covered);
    let erased = v.erase(&source, place());
    assert!(erased.iter().any(|r| r.changed.contains(&source)));

    let mut c = entry(&mut v, "c", "new");
    c.path_bytes = b"x".to_vec();
    let mut reuse = request(vec![c]);
    reuse.request_id = id(b"reuse");
    let answer: BundleSettledV1 = v.owner(verbs::STAGE_BUNDLE, &reuse, place());
    assert!(answer.receipt_covered && answer.conflicts.is_none());
}

#[test]
fn a_released_path_survives_erasure_of_another_bundle_member_and_undo_respects_reuse() {
    let mut v = vault();
    let a = entry(&mut v, "a", "one");
    let b = entry(&mut v, "b", "two");
    let source = super::entity_key(a.entity);
    let mut args = request(vec![a, b]);
    let first: BundleSettledV1 = v.owner(verbs::STAGE_BUNDLE, &args, place());
    assert!(first.receipt_covered);

    args.request_id = id(b"rename");
    args.entries[1].previous_path_bytes = Some(b"b".to_vec());
    args.entries[1].path_bytes = b"c".to_vec();
    let renamed: BundleSettledV1 = v.owner(verbs::STAGE_BUNDLE, &args, place());
    assert!(renamed.receipt_covered);
    let erased = v.erase(&source, place());
    assert!(erased.iter().any(|r| r.changed.contains(&source)));

    args.request_id = id(b"return");
    args.entries.remove(0);
    args.entries[0].previous_path_bytes = Some(b"c".to_vec());
    args.entries[0].path_bytes = b"b".to_vec();
    let back: BundleSettledV1 = v.owner(verbs::STAGE_BUNDLE, &args, place());
    assert!(back.receipt_covered && back.conflicts.is_none());

    // Only the released path changes; the head of the file we try to undo stays put.
    let mut other = request(vec![entry(&mut v, "c", "another file")]);
    other.request_id = id(b"occupy");
    let occupied: BundleSettledV1 = v.owner(verbs::STAGE_BUNDLE, &other, place());
    assert!(occupied.receipt_covered);
    let undo = UndoAcceptArgs {
        entity: args.entries[0].entity,
        head_move: back.pin.head_move,
    };
    assert_eq!(
        refused(v.owner_answer(verbs::UNDO_ACCEPT, &undo, place())).word,
        words::BASE_MOVED
    );
}

#[test]
fn replacing_a_bundle_path_requires_both_setting_authority_and_explicit_opt_in() {
    let mut v = vault();
    let first = request(vec![entry(&mut v, "first", "first")]);
    let seed: BundleSettledV1 = v.owner(verbs::STAGE_BUNDLE, &first, place());
    assert!(!seed.pin.policy.allow_replace);
    let mut replacement = entry(&mut v, "second", "second");
    replacement.path_bytes = b"first".to_vec();
    let mut args = request(vec![replacement]);
    args.request_id = id(b"replace");
    let denied = |v: &mut Vault, args: &StageBundleV1| {
        let why = refused(v.owner_answer(verbs::STAGE_BUNDLE, args, place()));
        assert_eq!(why.word, words::REPLACE_DISABLED);
    };
    denied(&mut v, &args);
    let member = v.let_in("a reviewer", Some(place()));
    refused(v.set_signed(Some(member.key), keys::ALLOW_REPLACE, Value::Bool(true)));
    let policy = BundlePolicyOverride {
        allow_replace: true,
    };
    args.policy = Some(policy);
    denied(&mut v, &args);
    let requested = policy.replacement();
    let set = v.set_signed(None, requested.target, requested.value);
    v.done_or_confirmed(set, &Name::new("setting.set"));
    let answer: BundleSettledV1 = v.owner(verbs::STAGE_BUNDLE, &args, place());
    assert!(answer.pin.policy.allow_replace);
}

#[test]
fn merge_terms_cancel_only_adjacent_opposites_and_reject_even_wire_sums() {
    let mut tree = MergeTree {
        terms: vec![1, 2, 3, 3, 2],
    };
    assert!(tree.simplify().is_resolved());
    assert_eq!(tree.terms, vec![1]);
    let bytes = postcard::to_allocvec(&MergeTree {
        terms: vec![1u8, 2],
    })
    .unwrap();
    assert!(postcard::from_bytes::<MergeTree<u8>>(&bytes).is_err());
}

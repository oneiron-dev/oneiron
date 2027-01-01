use super::*;
use core_pack_api::rows::store::BlobHash;
use fixture::{entry, id, request, unchanged};

fn head(v: &mut Vault, entity: EntityId) -> TextSeen {
    read(v, DocumentId::head(entity))
}

fn stage(v: &mut Vault, args: &StageBundleV1) -> BundleSettledV1 {
    v.owner(verbs::STAGE_BUNDLE, args, home())
}

fn committed(v: &mut Vault, args: &StageBundleV1) -> BundleSettledV1 {
    let (output, receipt) = done(
        v.owner_answer(verbs::STAGE_BUNDLE, args, home()),
        &verbs::STAGE_BUNDLE,
    );
    let result: BundleSettledV1 = decode(&output);
    assert!(receipt.changed.contains(&result.receipt_key().unwrap()));
    result
}

fn rewrite(v: &mut Vault, entity: EntityId, text: &str, proposal: Option<Id>) -> Forked {
    v.owner(
        verbs::REWRITE,
        &rewrite_args(entity, text, proposal),
        home(),
    )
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

// Bundles exclude shipped files. Exercise the same proposal enumeration through accept,
// with review of each fork on and a verdict only for the sibling of the active fork.
fn shipped_home_is_not_pending(vault: &mut Vault) {
    let place = core_vault::log::log_place();
    let fork = |proposal| {
        ForkOf::File(ForkFile {
            file: ShippedFile {
                pack: PACK,
                path: "PACK.md".into(),
            },
            proposal,
            reason: None,
        })
    };
    let active: Forked = vault.owner(verbs::FORK, &fork(None), place);
    let sibling: Forked = vault.owner(verbs::FORK, &fork(Some(active.proposal)), place);
    let entity = active.fork.entity;
    let mut bundle = request(vec![unchanged(entity, "page")]);
    bundle.request_id = id(b"shipped");
    bundle.fork_accepts.push(accept(active.fork));
    assert_eq!(
        refused(vault.owner_answer(verbs::STAGE_BUNDLE, &bundle, place)).word,
        words::NOT_SHOWN
    );
    let accept = AcceptArgs::Proposal {
        entity,
        proposal: active.proposal,
        how: AcceptHow::Merge,
        each: vec![(sibling.fork, Verdict::Accept(AcceptHow::Merge))],
    };
    let settled: Settled = vault.owner(verbs::ACCEPT, &accept, place);
    assert_eq!(settled.forks.len(), 1);
    assert_eq!(settled.forks[0].fork, sibling.fork);
}

#[test]
fn bundle_rejects_partial_proposal_fork_coverage_with_zero_mutation() {
    let mut v = vault();
    let a = entry(&mut v, "a", "first");
    let b = entry(&mut v, "b", "middle");
    let (first, second) = (a.entity, b.entity);
    let opener = v.let_in_agent("author", Some(home()));
    // A held rewrite returns a receipt. Recover its fork from the tree.
    let mut propose = |text: &str, proposal| {
        let args = rewrite_args(second, text, proposal);
        let answer = v.call_as(&opener.key, verbs::REWRITE, &args, home());
        v.done_or_confirmed(answer, &verbs::REWRITE);
        tree(&mut v, second, true).1
    };
    let first_fork = propose("left middle", None);
    let left = &first_fork[0];
    let pair = propose("middle right", Some(left.proposal));
    let right = pair.iter().find(|f| f.fork != left.fork).unwrap();
    assert_eq!(left.proposal, right.proposal);
    assert!(pair.iter().all(|f| f.state == ForkState::Open));

    let mut args = request(vec![a, b]);
    args.fork_accepts = vec![fork(&mut v, first, "first!"), accept(right.fork)];
    // HEAD_MOVE includes the immutable request and the receipt-covered root key.
    let snapshot = |v: &mut Vault| {
        let heads = (head(v, first), head(v, second));
        let rows = v
            .rows_and_reopen()
            .into_iter()
            .filter(|(k, _)| k.table == kinds::HEAD_MOVE || k.table == kinds::FORK)
            .collect::<std::collections::BTreeMap<_, _>>();
        (heads, rows)
    };
    let before = snapshot(&mut v);
    assert!(before.1.keys().all(|k| k.table != kinds::HEAD_MOVE));
    let reviewer = SettingPlace::Person(v.owner_person().0);
    for each in [false, true] {
        v.put_setting_at(keys::REVIEW_EACH_FORK, reviewer.clone(), Value::Bool(each));
        let why = refused(v.owner_answer(verbs::STAGE_BUNDLE, &args, home()));
        assert_eq!(why.word, words::VERDICT_FOR_EACH_FORK);
        assert_eq!(snapshot(&mut v), before);
    }

    // With every power present, only authorship stops the opener.
    v.name_agent(opener.person);
    let power = core_pack_api::act_power_name(verbs::STAGE_BUNDLE.as_str()).unwrap();
    v.give(
        Holder::person(opener.person),
        None,
        &[verbs::STAGE_BUNDLE, power],
        Reach::At(home()),
    );
    args.fork_accepts.push(accept(left.fork));
    let own = v.call_as(&opener.key, verbs::STAGE_BUNDLE, &args, home());
    assert_eq!(v.settled(own).unwrap_err().0.word, words::OWN_PROPOSAL);
    assert_eq!(snapshot(&mut v), before);

    let answer = committed(&mut v, &args);
    let (now, forks, _) = tree(&mut v, second, true);
    assert_ne!(now, left.base);
    assert_eq!(now.heads.len(), 1);
    assert_eq!(forks.len(), 2);
    assert!(forks.iter().all(|f| f.state == ForkState::Merged));
    assert_eq!(answer.settled_forks.len(), 3);
    assert_eq!(answer.settled_forks[1].forks[0].fork, right.fork);
    assert_eq!(answer.settled_forks[2].head.as_ref(), Some(&now));
    assert_eq!(head(&mut v, first).text, "first!");
    assert_eq!(head(&mut v, second).text, "left middle right");
    shipped_home_is_not_pending(&mut v);
}

#[test]
fn bundle_ignores_settled_siblings_and_other_proposals() {
    let mut v = vault();
    let page = entry(&mut v, "a", "middle");
    let entity = page.entity;
    let left = rewrite(&mut v, entity, "left middle", None);
    let right = rewrite(&mut v, entity, "middle right", Some(left.proposal));
    let _other = rewrite(&mut v, entity, "unrelated", None);
    let _: Settled = v.owner(verbs::REJECT, &ForkRef { fork: left.fork }, home());
    let mut args = request(vec![page]);
    args.fork_accepts.push(accept(right.fork));
    let answer = stage(&mut v, &args);
    assert_eq!(answer.settled_forks.len(), 1);
    assert_eq!(head(&mut v, entity).text, "middle right");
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
    let answer = committed(&mut v, &args);
    assert_eq!(answer.pin.initial_revisions.len(), 5);
    assert_eq!(answer.settled_forks.len(), 3);
    let merged = head(&mut v, first);
    assert_eq!(merged.text, "left middle right");
    assert_eq!(merged.version.heads.len(), 1);
    assert_eq!(answer.settled_forks[1].head.as_ref(), Some(&merged.version));
    assert_eq!(head(&mut v, second).text, "second!");
    v.reopen();
    let undo = UndoAcceptArgs {
        entity: second,
        head_move: answer.pin.head_move,
    };
    let _: Settled = v.owner(verbs::UNDO_ACCEPT, &undo, home());
    assert_eq!(head(&mut v, first).text, "middle");
    assert_eq!(head(&mut v, second).text, "second");
    let replay = stage(&mut v, &args);
    assert_eq!(replay.pin.act, answer.pin.act);
    assert_eq!(head(&mut v, first).text, "middle");
    assert_eq!(
        refused(v.owner_answer(verbs::UNDO_ACCEPT, &undo, home())).word,
        words::NO_SUCH_HEAD_MOVE
    );
    args.change_id = id(b"different");
    assert_eq!(
        refused(v.owner_answer(verbs::STAGE_BUNDLE, &args, home())).word,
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
    let _: Settled = v.owner(verbs::ACCEPT, &accept, home());
    let write = |s: &str| BundlePayloadV1::TextLayout {
        text: Some(s.into()),
        layout: Vec::new(),
    };
    a.payload = write("three");
    b.payload = write("four");
    let mut args = request(vec![a, b]);
    let answer = stage(&mut v, &args);
    let conflict = answer.conflicts.unwrap();
    assert_eq!(conflict.conflicting_paths, vec![b"b".to_vec()]);
    assert!(!conflict.tree.is_resolved());
    assert!(!answer.receipt_covered);
    assert_eq!(head(&mut v, first).text, "one");
    let closed = pages::write(&mut v, pages::CLOSED, "closed", "sealed", vec![]).entity;
    args.entries[1].entity = closed;
    args.entries[1].expected_head = None;
    refused(v.owner_answer(verbs::STAGE_BUNDLE, &args, home()));
    assert_eq!(head(&mut v, first).text, "one");
    assert_eq!(head(&mut v, closed).text, "sealed");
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
    let checkpoint = stage(&mut v, &args);
    assert!(checkpoint.receipt_key().is_none());
    assert!(checkpoint.proofs.iter().all(|p| !p.verified_by_receipt));
    args.predecessors.push(args.request_id);
    args.request_id = id(b"rename");
    args.checkpoint_unverified = false;
    args.entries[2].previous_path_bytes = Some(b"a".to_vec());
    args.entries[2].path_bytes = vec![255, 47, 97];
    args.entries[2].mode = FileMode::Exec;
    // Submit paths in descending byte order. The proof indices must still sort by native path.
    args.entries.reverse();
    let answer = stage(&mut v, &args);
    assert_eq!(answer.change_id, checkpoint.change_id);
    assert_ne!(answer.pin.parents, answer.pin.predecessors);
    let mut full = answer.project(|_| true);
    assert_eq!(full.leaves.len(), 3);
    let contents: [&[u8]; 3] = [&[254, 47, 97], &raw, b"line\r\n"];
    for (i, ((opening, proof), content)) in full.leaves.iter().zip(contents).enumerate() {
        assert_eq!(opening.leaf_index as usize, i);
        assert_eq!(proof.path_bytes, args.entries[2 - i].path_bytes);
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

    let mut mode_only = args.entries[0].clone();
    mode_only.previous_path_bytes = None;
    mode_only.mode = FileMode::File;
    let mut next = request(vec![mode_only]);
    next.request_id = id(b"chmod");
    let chmod = stage(&mut v, &next);
    assert_eq!(chmod.proofs[0].mode, 0o100644);
    assert_eq!(head(&mut v, args.entries[0].entity).text, "line\r\n");

    // Memory's erasure of a source must reach the old group proof, not a later
    // generation of the unrelated survivor. Neither key contains the file bytes.
    let source = entity_key(args.entries[1].entity);
    let erased = erase(&mut v, &source);
    assert!(erased.changed.contains(&answer.receipt_key().unwrap()));
    assert!(!erased.changed.contains(&chmod.receipt_key().unwrap()));
}

#[test]
fn erasing_a_document_leaves_its_bundle_path_free_for_a_new_document() {
    let mut v = vault();
    let a = entry(&mut v, "x", "first");
    let source = entity_key(a.entity);
    let first = stage(&mut v, &request(vec![a]));
    assert!(first.receipt_covered);
    erase(&mut v, &source);

    let mut c = entry(&mut v, "c", "new");
    c.path_bytes = b"x".to_vec();
    let mut reuse = request(vec![c]);
    reuse.request_id = id(b"reuse");
    let answer = stage(&mut v, &reuse);
    assert!(answer.receipt_covered && answer.conflicts.is_none());
}

#[test]
fn a_released_path_survives_erasure_of_another_bundle_member_and_undo_respects_reuse() {
    let mut v = vault();
    let a = entry(&mut v, "a", "one");
    let b = entry(&mut v, "b", "two");
    let source = entity_key(a.entity);
    let mut args = request(vec![a, b]);
    let first = stage(&mut v, &args);
    assert!(first.receipt_covered);

    args.request_id = id(b"rename");
    args.entries[1].previous_path_bytes = Some(b"b".to_vec());
    args.entries[1].path_bytes = b"c".to_vec();
    let renamed = stage(&mut v, &args);
    assert!(renamed.receipt_covered);
    erase(&mut v, &source);

    args.request_id = id(b"return");
    args.entries.remove(0);
    args.entries[0].previous_path_bytes = Some(b"c".to_vec());
    args.entries[0].path_bytes = b"b".to_vec();
    let back = stage(&mut v, &args);
    assert!(back.receipt_covered && back.conflicts.is_none());

    // Only the released path changes; the head of the file we try to undo stays put.
    let mut other = request(vec![entry(&mut v, "c", "another file")]);
    other.request_id = id(b"occupy");
    let occupied = stage(&mut v, &other);
    assert!(occupied.receipt_covered);
    let undo = UndoAcceptArgs {
        entity: args.entries[0].entity,
        head_move: back.pin.head_move,
    };
    assert_eq!(
        refused(v.owner_answer(verbs::UNDO_ACCEPT, &undo, home())).word,
        words::BASE_MOVED
    );
}

#[test]
fn replacing_a_bundle_path_requires_both_setting_authority_and_explicit_opt_in() {
    let mut v = vault();
    let first = request(vec![entry(&mut v, "first", "first")]);
    let seed = stage(&mut v, &first);
    assert!(!seed.pin.policy.allow_replace);
    let mut replacement = entry(&mut v, "second", "second");
    replacement.path_bytes = b"first".to_vec();
    let mut args = request(vec![replacement]);
    args.request_id = id(b"replace");
    let denied = |v: &mut Vault, args: &StageBundleV1| {
        let why = refused(v.owner_answer(verbs::STAGE_BUNDLE, args, home()));
        assert_eq!(why.word, words::REPLACE_DISABLED);
    };
    denied(&mut v, &args);
    let member = v.let_in("a reviewer", Some(home()));
    refused(v.set_signed(Some(member.key), keys::ALLOW_REPLACE, Value::Bool(true)));
    let policy = BundlePolicyOverride {
        allow_replace: true,
    };
    args.policy = Some(policy);
    denied(&mut v, &args);
    let requested = policy.replacement();
    let set = v.set_signed(None, requested.target, requested.value);
    v.done_or_confirmed(set, &Name::new("setting.set"));
    let answer = stage(&mut v, &args);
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

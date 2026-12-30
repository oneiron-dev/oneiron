// The sentences of the gate (brief, section 6) that turn on who may settle: the install, the hold of an agent's
// accept, Check-in's ask, who may answer it, one yes that MERGES once, and the ask and the fork across a close.
// Every text is read and written through the Gate's text door (run J3) on a page whose kind admits the documents
// pack's writers; the other sentences are in `text_door.rs`.

use core_gate::types::HeldId;
use core_gate::{CallAnswer, ReceiptEnd};
use core_grant::Reach;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::rows::store::View;
use pack_document_editing::forms::{
    AcceptArgs, AcceptHow, AnchorArgs, AnchorSeen, AnchoredEdit, BundleEntryV1, BundleForkAcceptV1,
    BundlePayloadV1, BundleSettledV1, DocumentSeen, EditArgs, Edited, FileMode, ForkArgs, ForkFile,
    ForkOf, ForkState, Forked, Placement, ReadArgs, RewriteArgs, Settled, ShippedFile,
    StageBundleV1, Verdict,
};
use pack_document_editing::{PACK, keys, kinds, verbs, words};
use proofs_host::{LetIn, refused};

const TEXT: &str = "the heron stood in the shallows at dawn";

/// A text read through the Gate by the Owner.
fn text_of(vault: &mut Vault, document: DocumentId) -> String {
    match vault.owner(verbs::READ, &ReadArgs::Text { document, at: None }, home()) {
        DocumentSeen::Text(seen) => seen.text,
        other => panic!("a text read answers a text: {other:?}"),
    }
}

/// The Owner opens a fork of the head and edits it: "dawn" becomes "dusk" on the fork only.
fn an_open_fork(vault: &mut Vault, head: DocumentId) -> DocumentId {
    let forked: Forked = vault.owner(verbs::FORK, &ForkArgs { entity: head.entity, at: None, proposal: None, reason: Some("a calmer ending".into()) }, home());
    let AnchorSeen::Made(anchor) = vault.owner(verbs::ANCHOR, &AnchorArgs::Make { document: forked.fork, at: None, start: 35, end: 39 }, home()) else { panic!("an anchor") };
    let edit = EditArgs { document: forked.fork, edits: vec![AnchoredEdit { placement: Placement::ReplaceQuotedSpan, anchor, text: "dusk".into() }], sources: Vec::new() };
    let _: Edited = vault.owner(verbs::EDIT, &edit, home());
    forked.fork
}

/// An agent let in as a member, given `documents.accept` at the home place by the Owner's own Grant, calls it on
/// `fork`: the held act. The vault's agents act only where a machine is named for them, and this one is named nowhere.
fn an_agents_accept_is_held(vault: &mut Vault, fork: DocumentId) -> (LetIn, HeldId) {
    vault.agents_act_only_where_named();
    let agent = vault.let_in_agent("an agent of the studio", Some(home()));
    let accept = AcceptArgs::Fork { fork, how: AcceptHow::Merge };
    // A member's role does not hold the power: a missing power is a missing verb, and nothing is asked.
    let refusal = refused(vault.call_as(&agent.key, verbs::ACCEPT, &accept, home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power");
    assert!(vault.open_asks().is_empty(), "a refused call opens no ask");
    vault.give(Holder::person(agent.person), None, &[verbs::ACCEPT], Reach::At(home()));
    let answer = vault.call_as(&agent.key, verbs::ACCEPT, &accept, home());
    let CallAnswer::Held { held, receipt } = answer else { panic!("an agent's accept waits for a person's yes: {answer:?}") };
    assert_eq!((&receipt.verb, receipt.end), (&verbs::ACCEPT, ReceiptEnd::Held));
    (agent, held)
}

/// What ran in the ticks after an answer: of each receipt of `verb` that did not end held, its end and its word.
fn ran(vault: &mut Vault, verb: &Name) -> Vec<(ReceiptEnd, Option<String>)> {
    let (receipts, _) = vault.ticks_and_refusals(8);
    receipts.iter().filter(|r| &r.verb == verb && r.end != ReceiptEnd::Held).map(|r| (r.end, r.word.as_ref().map(|w| w.as_str().to_string()))).collect()
}

/// The accept ran once and merged: the head holds the fork's edit, the fork is merged, one head move stands.
fn the_accept_merged_once(vault: &mut Vault, head: DocumentId, fork: DocumentId) {
    assert_eq!(ran(vault, &verbs::ACCEPT), vec![(ReceiptEnd::Applied, Some("documents.merged".to_string()))], "one yes merges once");
    assert_eq!(text_of(vault, head), "the heron stood in the shallows at dusk", "the head holds the fork's edit");
    let DocumentSeen::Tree { forks, head_moves, .. } = vault.owner(verbs::READ, &ReadArgs::Tree { entity: head.entity, archived: true }, home()) else { panic!("a tree") };
    assert_eq!((forks.iter().find(|f| f.fork == fork).map(|f| f.state), head_moves.len()), (Some(ForkState::Merged), 1), "merged, one head move");
}

/// Sentence 5, and the second of the four every pack owes: close the vault while a fork is open and its accept is
/// pending; after a reopen and a tick the fork, its text and the ask are there, and the yes merges once.
#[test]
fn close_the_vault_while_an_accept_is_pending_after_a_reopen_and_a_tick_the_fork_its_text_and_the_ask_are_there_and_the_yes_merges_once() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", TEXT);
    let fork = an_open_fork(&mut vault, head);
    let (_, held) = an_agents_accept_is_held(&mut vault, fork);
    let before = vault.open_asks();
    vault.close();
    vault.reopen();
    assert!(ran(&mut vault, &verbs::ACCEPT).is_empty(), "a reopen and its ticks run no accept by themselves");
    assert_eq!(vault.open_asks(), before, "the ask is there after the reopen, the same one");
    let DocumentSeen::Tree { forks, .. } = vault.owner(verbs::READ, &ReadArgs::Tree { entity: head.entity, archived: false }, home()) else { panic!("a tree") };
    assert_eq!(forks.iter().find(|f| f.fork == fork).map(|f| f.state), Some(ForkState::Open), "the fork is there, open");
    assert_eq!(text_of(&mut vault, fork), "the heron stood in the shallows at dusk", "and its text");
    vault.answer_the_ask_of(held);
    the_accept_merged_once(&mut vault, head, fork);
    vault.close();
    vault.reopen();
    assert!(ran(&mut vault, &verbs::ACCEPT).is_empty() && vault.open_asks().is_empty(), "and not again after another reopen");
}

fn bundle_merging(entity: EntityId, forks: &[DocumentId]) -> StageBundleV1 {
    StageBundleV1 {
        schema_version: 1,
        request_id: Id::of(TEST, &[b"request", &entity.id().to_stored()]),
        change_id: Id::of(TEST, &[b"change"]),
        parents: vec![],
        predecessors: vec![],
        entries: vec![BundleEntryV1 {
            entity,
            expected_head: None,
            path_bytes: b"page".to_vec(),
            mode: FileMode::File,
            file_id: entity.id(),
            previous_path_bytes: None,
            payload: BundlePayloadV1::TextLayout {
                text: None,
                layout: vec![],
            },
        }],
        fork_accepts: forks
            .iter()
            .map(|&fork| BundleForkAcceptV1 {
                entity,
                fork,
                how: AcceptHow::Merge,
                at: None,
            })
            .collect(),
        checkpoint_unverified: false,
        policy: None,
    }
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
    let bundle = bundle_merging(entity, &[active.fork]);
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
    let mut vault = vault();
    let document = page(&mut vault, "page", "middle");
    let entity = document.entity;
    let opener = vault.let_in_agent("author", Some(home()));
    let tree = |vault: &mut Vault| {
        let read = ReadArgs::Tree {
            entity,
            archived: true,
        };
        let DocumentSeen::Tree { head, forks, .. } = vault.owner(verbs::READ, &read, home()) else {
            panic!("a tree")
        };
        (head, forks)
    };
    // A held rewrite returns a receipt after confirmation. Read its fork from the tree.
    let mut rewrite = |text: &str, proposal| {
        let args = RewriteArgs {
            entity,
            at: None,
            text: text.into(),
            proposal,
            reason: None,
            sources: vec![],
        };
        let call = vault.call_as(&opener.key, verbs::REWRITE, &args, home());
        vault.done_or_confirmed(call, &verbs::REWRITE);
        tree(&mut vault).1
    };
    let first = rewrite("left middle", None);
    let fork_a = &first[0];
    let both = rewrite("middle right", Some(fork_a.proposal));
    let fork_b = both.iter().find(|f| f.fork != fork_a.fork).unwrap();
    assert_eq!(fork_b.proposal, fork_a.proposal);
    let pair = [fork_a.fork, fork_b.fork];
    let status = |vault: &mut Vault| {
        let (head, forks) = tree(vault);
        let states = pair.map(|id| forks.iter().find(|f| f.fork == id).unwrap().state);
        (head, states)
    };
    let partial = bundle_merging(entity, &[fork_a.fork]);
    let reviewer = vault.owner_person();
    for each in [false, true] {
        vault.put_setting_at(
            keys::REVIEW_EACH_FORK,
            SettingPlace::Person(reviewer.0),
            Value::Bool(each),
        );
        let refusal = refused(vault.owner_answer(verbs::STAGE_BUNDLE, &partial, home()));
        assert_eq!(refusal.word, words::VERDICT_FOR_EACH_FORK);
        let (head, states) = status(&mut vault);
        assert_eq!(head, fork_a.base);
        assert_eq!(states, [ForkState::Open; 2]);
        // The table includes the bundle receipt as well as the entity's head moves.
        let store = vault.host().gate().store.snapshot();
        assert!(store.scan(&kinds::HEAD_MOVE, &[]).is_empty());
    }

    // Give the agent the bundle powers only now, so its own proposal is what stops it.
    vault.name_agent(opener.person);
    let power = core_pack_api::act_power_name(verbs::STAGE_BUNDLE.as_str()).unwrap();
    vault.give(
        Holder::person(opener.person),
        None,
        &[verbs::STAGE_BUNDLE, power],
        Reach::At(home()),
    );
    let complete = bundle_merging(entity, &pair);
    let own = vault.call_as(&opener.key, verbs::STAGE_BUNDLE, &complete, home());
    let (refusal, _) = vault.settled(own).unwrap_err();
    assert_eq!(refusal.word, words::OWN_PROPOSAL);

    let bundle: BundleSettledV1 = vault.owner(verbs::STAGE_BUNDLE, &complete, home());
    let (head, states) = status(&mut vault);
    assert_eq!(states, [ForkState::Merged; 2]);
    assert_ne!(head, fork_a.base);
    assert_eq!(head.heads.len(), 1);
    assert_eq!(bundle.settled_forks[1].head.as_ref(), Some(&head));
    assert_eq!(text_of(&mut vault, document), "left middle right");

    shipped_home_is_not_pending(&mut vault);
}

fn rewrite(vault: &mut Vault, entity: EntityId, text: &str, proposal: Option<Id>) -> Forked {
    let args = RewriteArgs {
        entity,
        at: None,
        text: text.into(),
        proposal,
        reason: None,
        sources: vec![],
    };
    vault.owner(verbs::REWRITE, &args, home())
}

#[test]
fn competing_replacements_leave_the_proposal_open() {
    let mut vault = vault();
    let head = page(&mut vault, "bird", "owl");
    let entity = head.entity;
    let first = rewrite(&mut vault, entity, "hen", None);
    rewrite(&mut vault, entity, "duck", Some(first.proposal));
    let accept = AcceptArgs::Proposal {
        entity,
        proposal: first.proposal,
        how: AcceptHow::Merge,
        each: vec![],
    };
    let refusal = refused(vault.owner_answer(verbs::ACCEPT, &accept, home()));
    assert_eq!(refusal.word, words::BASE_MOVED);
    let tree = ReadArgs::Tree { entity, archived: true };
    let DocumentSeen::Tree { head, forks, head_moves, .. } = vault.owner(verbs::READ, &tree, home())
    else { panic!("a tree") };
    assert_eq!(head, first.base);
    assert!(head_moves.is_empty());
    assert_eq!(forks.len(), 2);
    assert!(forks.iter().all(|f| f.state == ForkState::Open));
}

#[test]
fn joint_accept_refuses_insert_inside_deleted_span() {
    let replace = (Placement::ReplaceQuotedSpan, "heron stood", "egret waded");
    let inside = (Placement::InsertAfterAnchor, "heron", " chick");
    let after = (Placement::InsertAfterAnchor, "dawn", " quietly");
    for (first, second, merged) in [
        (replace, inside, None),
        (inside, replace, None),
        (replace, after, Some("the egret waded in the shallows at dawn quietly")),
    ] {
        let mut vault = vault();
        let head = page(&mut vault, "heron", TEXT);
        let entity = head.entity;
        let mut edit_fork = |proposal, (placement, quote, text): (Placement, &str, &str)| {
            let open = ForkArgs {
                entity,
                at: None,
                proposal,
                reason: None,
            };
            let fork: Forked = vault.owner(verbs::FORK, &open, home());
            let document = fork.fork;
            let start = TEXT.find(quote).unwrap() as u32;
            let make = AnchorArgs::Make {
                document,
                at: None,
                start,
                end: start + quote.len() as u32,
            };
            let AnchorSeen::Made(anchor) = vault.owner(verbs::ANCHOR, &make, home()) else {
                panic!("an anchor on {quote}")
            };
            let edit = EditArgs {
                document,
                edits: vec![AnchoredEdit {
                    placement,
                    anchor,
                    text: text.into(),
                }],
                sources: vec![],
            };
            let _: Edited = vault.owner(verbs::EDIT, &edit, home());
            fork
        };
        let first = edit_fork(None, first);
        edit_fork(Some(first.proposal), second);
        let accept = AcceptArgs::Proposal {
            entity,
            proposal: first.proposal,
            how: AcceptHow::Merge,
            each: vec![],
        };
        let answer = vault.owner_answer(verbs::ACCEPT, &accept, home());
        let tree = ReadArgs::Tree { entity, archived: true };
        let DocumentSeen::Tree { head: now, forks, head_moves, .. } =
            vault.owner(verbs::READ, &tree, home())
        else {
            panic!("a tree")
        };
        assert_eq!(forks.len(), 2);
        if let Some(expected) = merged {
            proofs_host::done(answer, &verbs::ACCEPT);
            let [movement] = head_moves.as_slice() else {
                panic!("one joint head move")
            };
            assert_eq!((&movement.before, &movement.after), (&first.base, &now));
            assert_eq!(text_of(&mut vault, head), expected);
            assert!(forks.iter().all(|f| f.state == ForkState::Merged));
        } else {
            assert_eq!(refused(answer).word, words::BASE_MOVED);
            assert_eq!(now, first.base);
            assert_eq!(text_of(&mut vault, head), TEXT);
            assert!(head_moves.is_empty());
            assert!(forks.iter().all(|f| f.state == ForkState::Open));
        }
    }
}

#[test]
fn documents_accept_proposal_merges_multiple_forks_atomically() {
    use pack_document_editing::forms::UndoAcceptArgs;
    use proofs_host::{decode, done};

    let mut vault = vault();
    let head = page(&mut vault, "heron", TEXT);
    let entity = head.entity;
    let first = rewrite(&mut vault, entity, "the egret stood in the shallows at dawn", None);
    let second = rewrite(
        &mut vault, entity, "the heron stood in the shallows at dusk", Some(first.proposal),
    );
    let accept = AcceptArgs::Proposal {
        entity,
        proposal: first.proposal,
        how: AcceptHow::Merge,
        each: vec![],
    };
    let answer = vault.owner_answer(verbs::ACCEPT, &accept, home());
    let (output, receipt) = done(answer, &verbs::ACCEPT);
    let settled: Settled = decode(&output);
    let writes = |table| receipt.changed.iter().filter(|key| key.table == table).count();
    assert_eq!(writes(kinds::FORK), 2);
    assert_eq!(writes(kinds::HEAD_MOVE), 1);
    let tree = ReadArgs::Tree { entity, archived: true };
    let DocumentSeen::Tree { head: now, forks, head_moves, .. } =
        vault.owner(verbs::READ, &tree, home()) else { panic!("a tree") };
    assert_eq!(settled.head.as_ref(), Some(&now));
    assert_eq!(now.heads.len(), 1);
    assert_eq!(text_of(&mut vault, head), "the egret stood in the shallows at dusk");
    let [movement] = &head_moves[..] else { panic!("one move") };
    assert_eq!((&movement.before, &movement.after), (&first.base, &now));
    for line in [first.fork, second.fork] {
        let row = forks.iter().find(|row| row.fork == line).unwrap();
        assert_eq!(row.state, ForkState::Merged);
    }
    let undo = UndoAcceptArgs { entity, head_move: movement.head_move };
    let _: Settled = vault.owner(verbs::UNDO_ACCEPT, &undo, home());
    assert_eq!(text_of(&mut vault, head), TEXT);
    let again = vault.owner_answer(verbs::UNDO_ACCEPT, &undo, home());
    assert_eq!(refused(again).word, words::NO_SUCH_HEAD_MOVE);
}

#[test]
fn documents_accept_refuses_child_in_openers_lineage() {
    use core_gate::types::{CallId, CallReq};
    use core_pack_api::carry::RunCut;
    use core_pack_api::decls::grant::{pack_holder, powers};
    use core_pack_api::{ActInput, Answer, EnqueueWork, InnerCall};
    use pack_document_editing::{body, declaration};
    use proofs_host::running_pack::{Runs, START};
    use proofs_host::{Build, Steered, Steps, decode, done, frame};

    let runs = Runs::of(PACK);
    let runner = runs.declaration();
    let step = runner.work[0].name.clone();
    let steps = Steps::default();
    let build = Build::default()
        .with_pack(crate::pages::declaration(), crate::pages::body())
        .with_pack(declaration(), body())
        .with_pack(runner.clone(), Steered::new(runs, steps.clone()));
    let mut vault = Vault::open(build);
    vault.install(&crate::pages::declaration());
    vault.install(&declaration());
    vault.install(&runner);
    vault.never_ask_for_reversible_work();
    let head = page(&mut vault, "heron", TEXT);
    let opener = vault.let_in_agent("author", Some(home()));
    vault.name_agent(opener.person);
    let author = Holder::person(opener.person);
    vault.give(author, None, &[START, step.clone(), verbs::ACCEPT], Reach::At(home()));
    vault.give(
        pack_holder(&runner.name),
        None,
        &[powers::READ, verbs::ACCEPT],
        Reach::At(home()),
    );
    let rewrite = RewriteArgs {
        entity: head.entity,
        at: None,
        text: "the egret".into(),
        proposal: None,
        reason: None,
        sources: vec![],
    };
    let answer = vault.call_as(&opener.key, verbs::REWRITE, &rewrite, home());
    let fork: Forked = decode(&done(answer, &verbs::REWRITE).0);
    let accept = AcceptArgs::Proposal {
        entity: head.entity,
        proposal: fork.proposal,
        how: AcceptHow::Merge,
        each: vec![],
    };

    // Run the child under the worker's own grant, not a forward as the author.
    // The Gate retains the parent run's lineage across the two work commits.
    let input = frame(postcard::to_allocvec(&accept).unwrap());
    let (send, received) = std::sync::mpsc::channel();
    let child_steps = steps.clone();
    steps.next(step.clone(), move |parent| {
        let run = parent.core.agent_run().expect("a bound run");
        child_steps.next(step.clone(), move |child| {
            let current = child.core.agent_run().expect("a bound child");
            assert_eq!(current.parent, Some(run.id));
            assert_ne!(child.cx.actor, author);
            assert!(child.core.actor_in_lineage_of(author.id));
            send.send(child.core.call_verb(&verbs::ACCEPT, &input)).unwrap();
            Ok(Answer::default())
        });
        let child = EnqueueWork { kind: step, key: b"child".to_vec(), bytes: vec![] };
        Ok(Answer { work: vec![child], ..Answer::default() })
    });
    let call = CallId::of(&[b"author's run"]);
    let start = CallReq {
        call,
        verb: START,
        input: RunCut::default().frame(&ActInput::default()),
        presented: vault.proof_of(call, &opener.key),
        for_whom: None,
        place: home(),
    };
    done(vault.host().call(start), &START);
    let (_, refusals) = vault.ticks_and_refusals(8);
    let result = received.try_recv().unwrap_or_else(|_| panic!("no child: {refusals:?}"));
    let InnerCall::Refused(why) = result else { panic!("child verdict: {result:?}") };
    assert_eq!(why.word, words::OWN_PROPOSAL);
    assert_eq!(text_of(&mut vault, head), TEXT);
    let settled: Settled = vault.owner(verbs::ACCEPT, &accept, home());
    assert_eq!(settled.forks[0].state, ForkState::Merged);
    assert_eq!(text_of(&mut vault, head), "the egret");
}

//! The sentences of the gate (brief, section 6) that turn on who may settle: the install, the hold of an agent's
//! accept, Check-in's ask, who may answer it, one yes that MERGES once, and the ask and the fork across a close.
//! Every text is read and written through the Gate's text door (run J3) on a page whose kind admits the documents
//! pack's writers; the other sentences are in `text_door.rs`.

use crate::{TEST, home, page, vault};
use core_gate::types::HeldId;
use core_gate::{CallAnswer, ReceiptEnd};
use core_grant::Reach;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::document::DocumentId;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::store::View;
use pack_document_editing::forms::{
    AcceptArgs, AcceptHow, AnchorArgs, AnchorSeen, AnchoredEdit, BundleEntryV1, BundleForkAcceptV1,
    BundlePayloadV1, BundleSettledV1, DocumentSeen, EditArgs, Edited, FileMode, ForkArgs, ForkFile,
    ForkOf, ForkState, Forked, Placement, ReadArgs, RewriteArgs, Settled, ShippedFile,
    StageBundleV1, Verdict,
};
use pack_document_editing::{PACK, keys, kinds, verbs, words};
use proofs_host::{LetIn, Vault, refused};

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
/// `fork`: the held act.
fn an_agents_accept_is_held(vault: &mut Vault, fork: DocumentId) -> (LetIn, HeldId) {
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

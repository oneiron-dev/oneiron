//! The sentences of the gate (brief, section 6) through the base host and the real Gate, on the text door (run J3):
//! every text is read and written through the Gate on a page whose kind ADMITS the documents pack's writers
//! (`pages.page`, `writer_admission: documents`). A page whose kind admits none is refused at the door: the last test.

use crate::{closed_page, home, page, vault};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::document::{DocumentId, Version};
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::store::RowKey;
use pack_document_editing::forms::{
    AcceptArgs, AcceptHow, Anchor, AnchorArgs, AnchorSeen, AnchoredEdit, DocumentSeen, EditArgs, Edited, ForkArgs, ForkRef, ForkState, Forked, Placement, ReadArgs, RewriteArgs, Settled,
    UndoAcceptArgs, WholeWritten, WriteWholeArgs,
};
use pack_document_editing::{PACK, keys, kinds, verbs};
use proofs_host::{Vault, decode, done, refused};

const TEXT: &str = "the heron stood in the shallows at dawn";

/// A verb called by `who` (`None`: the Owner) at the home place; its answer read as `O`.
fn by<T: serde::Serialize, O: serde::de::DeserializeOwned>(vault: &mut Vault, who: Option<&proofs_host::LetIn>, verb: Name, args: &T) -> O {
    match who {
        None => vault.owner(verb, args, home()),
        Some(person) => {
            let answer = vault.call_as(&person.key, verb.clone(), args, home());
            decode(&done(answer, &verb).0)
        }
    }
}

fn text_of(vault: &mut Vault, document: DocumentId, at: Option<Version>) -> (String, Version) {
    match by(vault, None, verbs::READ, &ReadArgs::Text { document, at }) {
        DocumentSeen::Text(seen) => (seen.text, seen.version),
        other => panic!("a text read answers a text: {other:?}"),
    }
}

fn anchor(vault: &mut Vault, who: Option<&proofs_host::LetIn>, document: DocumentId, start: u32, end: u32) -> Anchor {
    match by(vault, who, verbs::ANCHOR, &AnchorArgs::Make { document, at: None, start, end }) {
        AnchorSeen::Made(anchor) => anchor,
        other => panic!("an anchor is made: {other:?}"),
    }
}

fn one_edit(document: DocumentId, placement: Placement, anchor: Anchor, text: &str) -> EditArgs {
    EditArgs { document, edits: vec![AnchoredEdit { placement, anchor, text: text.into() }], sources: Vec::new() }
}

fn tree(vault: &mut Vault, entity: EntityId, archived: bool) -> DocumentSeen {
    by(vault, None, verbs::READ, &ReadArgs::Tree { entity, archived })
}

fn fork(vault: &mut Vault, who: Option<&proofs_host::LetIn>, head: DocumentId, reason: Option<&str>) -> Forked {
    by(vault, who, verbs::FORK, &ForkArgs { entity: head.entity, at: None, proposal: None, reason: reason.map(str::to_string) })
}

/// Sentences 3 and 8 (the old head at its version): `documents.rewrite` opens a fork WITH its text and leaves the
/// head; a switch on a moved head is `documents.base_moved` and a merge then works; on an unmoved head a switch
/// moves the head, the old head is readable at its version, and `documents.undo_accept` puts back once the text
/// the text door wrote.
#[test]
fn sentence_3_a_rewrite_leaves_the_head_a_switch_on_a_moved_head_is_base_moved_an_unmoved_switch_is_undone_once() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", TEXT);
    let member = vault.let_in("a member", Some(home()));
    let rewrite = |text: &str| RewriteArgs { entity: head.entity, at: None, text: text.into(), proposal: None, reason: None, sources: Vec::new() };
    let first: Forked = by(&mut vault, Some(&member), verbs::REWRITE, &rewrite("the heron stood in the shallows at dusk"));
    assert_eq!(text_of(&mut vault, head, None).0, TEXT, "a rewrite leaves the head as it was");
    assert_eq!(text_of(&mut vault, first.fork, None).0, "the heron stood in the shallows at dusk", "the fork holds the whole new text");
    let the = anchor(&mut vault, None, head, 0, 4);
    let _: Edited = by(&mut vault, None, verbs::EDIT, &one_edit(head, Placement::InsertAfterAnchor, the, "grey "));
    assert_eq!(refused(vault.owner_answer(verbs::ACCEPT, &AcceptArgs::Fork { fork: first.fork, how: AcceptHow::Switch }, home())).word.as_str(), "documents.base_moved");
    let _: Settled = by(&mut vault, None, verbs::ACCEPT, &AcceptArgs::Fork { fork: first.fork, how: AcceptHow::Merge });
    assert_eq!(text_of(&mut vault, head, None).0, "the grey heron stood in the shallows at dusk", "the merge works");
    // The text the undo puts back is the text door's (an undo that would put back the old door's first text is
    // refused until need DOCED-OP-SOURCES: `mend::the_undo_that_would_restore_an_entitys_first_text_...`).
    let whole = anchor(&mut vault, None, head, 0, 44);
    let _: Edited = by(&mut vault, None, verbs::EDIT, &one_edit(head, Placement::ReplaceQuotedSpan, whole, "a grey heron at dusk"));
    let (merged, old_head) = text_of(&mut vault, head, None);
    // On an unmoved head the switch moves it.
    let second: Forked = by(&mut vault, Some(&member), verbs::REWRITE, &rewrite("an egret waded in the reeds"));
    let switched: Settled = by(&mut vault, None, verbs::ACCEPT, &AcceptArgs::Fork { fork: second.fork, how: AcceptHow::Switch });
    assert_eq!(text_of(&mut vault, head, None).0, "an egret waded in the reeds", "the switch moves the head");
    assert_eq!(text_of(&mut vault, head, Some(old_head.clone())).0, merged, "sentence 8: the old head's edits are readable at their version");
    let head_move = switched.forks[0].head_move.expect("a switch names its head move");
    let undo = UndoAcceptArgs { entity: head.entity, head_move };
    let _: Settled = by(&mut vault, None, verbs::UNDO_ACCEPT, &undo);
    assert_eq!(text_of(&mut vault, head, None).0, merged, "the undo puts the head back");
    assert_eq!(refused(vault.owner_answer(verbs::UNDO_ACCEPT, &undo, home())).word.as_str(), "documents.no_such_head_move", "once");
}

/// The rows of the pack's three tables and of the page's document that stand under `entity`.
fn under_the_page(rows: &[(RowKey, core_pack_api::rows::store::Row)], entity: EntityId) -> Vec<RowKey> {
    let id = entity.id().to_stored();
    rows.iter().map(|(key, _)| key).filter(|key| [kinds::FORK, kinds::PROPOSAL, kinds::HEAD_MOVE].contains(&key.table) || key.table.as_str() == "memory.document").filter(|key| key.key.starts_with(&id)).cloned().collect()
}

/// Sentence 7, and the erase every pack owes with the body switched off: erase the page and its forks, their
/// documents, the proposal rows and the head moves are gone IN THE ERASE'S OWN COMMIT. The store is read right after
/// that commit (its receipt found tick by tick), every table and the large bytes, before any reopen; markers stand in
/// a fork's text, a proposal's reason and a head move's key.
#[test]
fn sentence_7_an_erase_with_the_body_off_takes_forks_their_text_proposals_and_head_moves_in_its_own_commit() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", TEXT);
    let open = fork(&mut vault, None, head, Some("REASON-MARKER-7"));
    let dawn = anchor(&mut vault, None, open.fork, 35, 39);
    let _: Edited = by(&mut vault, None, verbs::EDIT, &one_edit(open.fork, Placement::ReplaceQuotedSpan, dawn, "FORK-MARKER-7"));
    let merged = fork(&mut vault, None, head, None);
    let settled: Settled = by(&mut vault, None, verbs::ACCEPT, &AcceptArgs::Fork { fork: merged.fork, how: AcceptHow::Merge });
    assert!(settled.forks[0].head_move.is_some(), "a merge names its head move");
    let rows = vault.stored_rows();
    let before = under_the_page(&rows, head.entity);
    // A head move holds no word: its marker is its stored body (the versions before and after, its fork). Its id is
    // a name the core's own receipt lines and erase marks keep as a key, not a word of the page's.
    let head_move_body = rows.iter().find(|(key, _)| key.table == kinds::HEAD_MOVE).map(|(_, row)| row.body.clone()).expect("the head move is stored");
    let markers: [&[u8]; 3] = [b"FORK-MARKER-7", b"REASON-MARKER-7", &head_move_body];
    for table in [kinds::FORK, kinds::PROPOSAL, kinds::HEAD_MOVE] {
        assert!(before.iter().any(|k| k.table == table), "a row of {table} stands under the page before the erase");
    }
    // First, where each marker sits before the erase: the fork's text in the page's document, the reason in the
    // proposal's row, the head move's body in its own table.
    for (marker, table) in markers.iter().zip(["memory.document", "documents.proposal", "documents.head_move"]) {
        let tables = vault.tables_holding(marker);
        assert!(tables.iter().any(|t| t.starts_with(table)), "the marker sits in {table} before the erase: {tables:?}");
    }
    vault.reopen();
    let off = vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place());
    done(off, &core_pack::verbs::SWITCH_OFF);
    let entity = RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, head.entity.id());
    vault.erase_confirmed(&entity, home());
    let erase = (0..8).find_map(|_| vault.ticks(1).into_iter().find(|receipt| receipt.changed.contains(&entity))).expect("the erase is committed within eight ticks");
    let missed: Vec<_> = before.iter().filter(|key| !erase.changed.contains(key)).collect();
    assert!(missed.is_empty(), "the ONE receipt of the erase names every row under the page; it missed {missed:?}");
    let left = under_the_page(&vault.stored_rows(), head.entity);
    assert!(left.is_empty(), "right after the erase's commit none of them is stored: {left:?}");
    for marker in markers {
        assert_eq!(vault.tables_holding(marker), Vec::<String>::new(), "no table holds the marker {:?} after the erase's commit", String::from_utf8_lossy(marker));
        assert_eq!(vault.large_bytes_holding(marker), Vec::<String>::new(), "no large bytes hold the marker {:?}", String::from_utf8_lossy(marker));
    }
}

/// Sentence 8: `documents.reject` and `documents.withdraw` archive the fork and `documents.reopen` brings its text
/// back; with `documents.diff.wait` 0 `documents.write_whole` keeps the whole text as a rewrite fork. (The old head
/// at its version: sentence 3's test.) No request leaves the vault (the declaration names none).
#[test]
fn sentence_8_reject_and_withdraw_archive_reopen_brings_the_text_back_and_a_whole_text_with_no_wait_is_a_rewrite_fork() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", TEXT);
    let member = vault.let_in("a member", Some(home()));
    for how in [verbs::REJECT, verbs::WITHDRAW] {
        let forked = fork(&mut vault, Some(&member), head, None);
        let dawn = anchor(&mut vault, Some(&member), forked.fork, 35, 39);
        let _: Edited = by(&mut vault, Some(&member), verbs::EDIT, &one_edit(forked.fork, Placement::ReplaceQuotedSpan, dawn, "dusk"));
        let who = if how == verbs::REJECT { None } else { Some(&member) };
        let archived: Settled = by(&mut vault, who, how.clone(), &ForkRef { fork: forked.fork });
        let state = if how == verbs::REJECT { ForkState::Rejected } else { ForkState::Withdrawn };
        assert_eq!(archived.forks[0].state, state);
        assert_eq!(refused(vault.owner_answer(verbs::READ, &ReadArgs::Text { document: forked.fork, at: None }, home())).word.as_str(), "documents.fork_not_open", "archived");
        let DocumentSeen::Tree { forks, .. } = tree(&mut vault, head.entity, false) else { panic!("a tree") };
        assert!(forks.iter().all(|f| f.fork != forked.fork), "an archived fork is not among the open ones");
        let _: Settled = by(&mut vault, None, verbs::REOPEN, &ForkRef { fork: forked.fork });
        assert_eq!(text_of(&mut vault, forked.fork, None).0, "the heron stood in the shallows at dusk", "the reopen brings its text back");
    }
    assert_eq!(text_of(&mut vault, head, None).0, TEXT, "no archive moved the head");
    // With the wait at 0 the whole text is kept as a rewrite fork; the head is not written.
    done(vault.set(None, keys::DIFF_WAIT, SettingValue::Int(0)), &core_gate::core_body::part_a::setting::SET);
    let whole = WriteWholeArgs { entity: head.entity, base: None, text: "an egret waded in the reeds".into(), proposal: None, reason: None, sources: Vec::new() };
    let written: WholeWritten = by(&mut vault, None, verbs::WRITE_WHOLE, &whole);
    let WholeWritten::RewriteFork { fork, taken_back_by } = written else { panic!("a rewrite fork: {written:?}") };
    assert_eq!(taken_back_by, verbs::WITHDRAW);
    assert_eq!(text_of(&mut vault, fork.fork, None).0, "an egret waded in the reeds", "the fork keeps the whole text");
    assert_eq!(text_of(&mut vault, head, None).0, TEXT, "the head is as it was");
    let DocumentSeen::Tree { forks, .. } = tree(&mut vault, head.entity, false) else { panic!("a tree") };
    assert!(forks.iter().any(|f| f.fork == fork.fork && f.rewrite && f.state == ForkState::Open), "a rewrite fork stands open: {forks:?}");
}

/// The door on a kind that admits NO writer of the documents pack's (`pages.closed_page`): the text is read through
/// the Gate, and every write is refused by the door with the word a caller sees, nothing stored.
#[test]
fn on_a_page_whose_kind_admits_no_documents_writer_the_door_refuses_every_write_and_the_text_still_reads() {
    let mut vault = vault();
    let head = closed_page(&mut vault, "heron", TEXT);
    assert_eq!(text_of(&mut vault, head, None).0, TEXT, "the text is read through the Gate");
    let dawn = anchor(&mut vault, None, head, 35, 39);
    assert_eq!(refused(vault.owner_answer(verbs::EDIT, &one_edit(head, Placement::ReplaceQuotedSpan, dawn, "dusk"), home())).word.as_str(), "memory.wrong_shape");
    assert_eq!(refused(vault.owner_answer(verbs::FORK, &ForkArgs { entity: head.entity, at: None, proposal: None, reason: None }, home())).word.as_str(), "memory.wrong_shape");
    let whole = WriteWholeArgs { entity: head.entity, base: None, text: "the egret".into(), proposal: None, reason: None, sources: Vec::new() };
    assert_eq!(refused(vault.owner_answer(verbs::WRITE_WHOLE, &whole, home())).word.as_str(), "memory.wrong_shape");
    assert_eq!(text_of(&mut vault, head, None).0, TEXT, "nothing was written");
}

//! The mends of the door run's first reading (its HIGH lines 7 to 11), each proved through the base host and the
//! real Gate: a whole text that rewrites no text it did not change, an agent that writes text with a source that
//! fits it, a version that is read only on its own line, an undo that copies no unsourced words, and a proposal an
//! agent opened that the same agent does not settle.

use crate::{home, page, page_from, vault};
use core_gate::ReceiptEnd;
use core_grant::Reach;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::document::{DocumentId, Version};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_document_editing::forms::{
    AcceptArgs, AcceptHow, Anchor, AnchorArgs, AnchorSeen, AnchoredEdit, DocumentSeen, EditArgs, Edited, ForkArgs, ForkRef, Forked, Placement, ReadArgs, RewriteArgs, Settled, UndoAcceptArgs, WholeWritten,
    WriteWholeArgs,
};
use pack_document_editing::{PACK, keys, verbs};
use proofs_host::{LetIn, Vault, decode, done, refused};

const TEXT: &str = "the heron stood in the shallows at dawn";

fn by<T: serde::Serialize, O: serde::de::DeserializeOwned>(vault: &mut Vault, who: Option<&LetIn>, verb: Name, args: &T) -> O {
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

fn anchor(vault: &mut Vault, who: Option<&LetIn>, document: DocumentId, start: u32, end: u32) -> Anchor {
    match by(vault, who, verbs::ANCHOR, &AnchorArgs::Make { document, at: None, start, end }) {
        AnchorSeen::Made(anchor) => anchor,
        other => panic!("an anchor is made: {other:?}"),
    }
}

fn replace(document: DocumentId, anchor: Anchor, text: &str, sources: Vec<RowKey>) -> EditArgs {
    EditArgs { document, edits: vec![AnchoredEdit { placement: Placement::ReplaceQuotedSpan, anchor, text: text.into() }], sources }
}

fn whole(head: DocumentId, base: Option<Version>, text: &str) -> WriteWholeArgs {
    WriteWholeArgs { entity: head.entity, base, text: text.into(), proposal: None, reason: None, sources: Vec::new() }
}

/// Reading 7: a whole text never rewrites text it did not change. Base `the heron stood in ...`; another writer
/// deletes `stood ` (the X); the whole writer changes only the two ends of the text it read. In the first order the
/// whole text comes from the OLD base: it is kept as a rewrite fork and the head keeps the delete. In the second
/// order the whole text lands first on the head as it stood: its two changes are two runs and `stood ` keeps its
/// characters, so the other writer's delete, made on an anchor of the old read, still takes it out.
#[test]
fn a_whole_text_never_brings_back_text_another_writer_deleted_in_either_order() {
    let mut vault = vault();
    let changed_ends = "The heron stood in the shallows at Dawn";
    // First order: the delete, then the whole text from the old base.
    let head = page(&mut vault, "heron", TEXT);
    let (_, base) = text_of(&mut vault, head, None);
    let stood = anchor(&mut vault, None, head, 10, 16);
    let _: Edited = by(&mut vault, None, verbs::EDIT, &replace(head, stood, "", Vec::new()));
    assert_eq!(text_of(&mut vault, head, None).0, "the heron in the shallows at dawn");
    let written: WholeWritten = by(&mut vault, None, verbs::WRITE_WHOLE, &whole(head, Some(base), changed_ends));
    assert!(matches!(written, WholeWritten::RewriteFork { .. }), "a whole text from a base the head left is kept as a rewrite fork: {written:?}");
    assert_eq!(text_of(&mut vault, head, None).0, "the heron in the shallows at dawn", "the deleted text stays deleted on the head");
    // Second order: the whole text first, on the head as it stood; then the delete made on the old read.
    let head = page(&mut vault, "egret", TEXT);
    let stood = anchor(&mut vault, None, head, 10, 16);
    let written: WholeWritten = by(&mut vault, None, verbs::WRITE_WHOLE, &whole(head, None, changed_ends));
    assert!(matches!(written, WholeWritten::MergedIntoHead { .. }), "{written:?}");
    let _: Edited = by(&mut vault, None, verbs::EDIT, &replace(head, stood, "", Vec::new()));
    assert_eq!(text_of(&mut vault, head, None).0, "The heron in the shallows at Dawn", "the unchanged run kept its characters, so the delete took it out");
}

/// The second reading's MED on the whole write's inverse: the answer names one inverse edit per run it changed.
/// A whole text changes the two ends of the text (two runs); a later edit changes the unchanged text between them;
/// the inverse made from the answer's runs alone, in one call, puts both ends back and keeps the later edit (the
/// one bounding span `took`/`landed` would have put the old interior back over it).
#[test]
fn the_inverse_of_a_whole_text_is_one_edit_per_run_and_keeps_a_later_edit_of_the_text_between_the_runs() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", TEXT);
    let written: WholeWritten = by(&mut vault, None, verbs::WRITE_WHOLE, &whole(head, None, "The heron stood in the shallows at Dawn"));
    let WholeWritten::MergedIntoHead { before, after, took, runs, .. } = written else { panic!("written on the head as it stood: {written:?}") };
    assert_eq!((runs.len(), took.start, took.end), (2, 0, 36), "two runs; the bounding span holds the interior too");
    let stood = anchor(&mut vault, None, head, 10, 15);
    assert_eq!(stood.quote, "stood");
    let _: Edited = by(&mut vault, None, verbs::EDIT, &replace(head, stood, "waded", Vec::new()));
    let old: Vec<char> = text_of(&mut vault, head, Some(before)).0.chars().collect();
    let edits = runs
        .iter()
        .map(|run| {
            let AnchorSeen::Made(over) = by(&mut vault, None, verbs::ANCHOR, &AnchorArgs::Make { document: head, at: Some(after.clone()), start: run.landed.start, end: run.landed.end }) else { panic!("an anchor over a run") };
            AnchoredEdit { placement: Placement::ReplaceQuotedSpan, anchor: over, text: old[run.took.start as usize..run.took.end as usize].iter().collect() }
        })
        .collect();
    let _: Edited = by(&mut vault, None, verbs::EDIT, &EditArgs { document: head, edits, sources: Vec::new() });
    assert_eq!(text_of(&mut vault, head, None).0, "the heron waded in the shallows at dawn", "both ends are back and the later edit of the interior stands");
}

/// Reading 20 (its zero branch): with `documents.diff.wait` 0 the whole text is a rewrite fork BEFORE the shortcut
/// for a text equal to its base, as the old verb chose it (old `entity_doc/verbs.rs` lines 231 to 274).
#[test]
fn with_the_wait_at_zero_a_whole_text_equal_to_its_base_is_still_a_rewrite_fork() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", TEXT);
    done(vault.set(None, keys::DIFF_WAIT, SettingValue::Int(0)), &core_gate::core_body::part_a::setting::SET);
    let written: WholeWritten = by(&mut vault, None, verbs::WRITE_WHOLE, &whole(head, None, TEXT));
    let WholeWritten::RewriteFork { fork, .. } = written else { panic!("the zero branch first: {written:?}") };
    assert_eq!(text_of(&mut vault, fork.fork, None).0, TEXT, "the fork reads as its base: no text was written on it");
}

/// A write of an agent's: done at once, or held for a person's yes, answered by the Owner and then applied once.
fn agent_writes<T: serde::Serialize>(vault: &mut Vault, agent: &LetIn, verb: Name, args: &T) {
    match vault.call_as(&agent.key, verb.clone(), args, home()) {
        core_gate::CallAnswer::Held { held, .. } => {
            vault.answer_the_ask_of(held);
            assert_eq!(ran(vault, &verb).into_iter().map(|(end, _)| end).collect::<Vec<_>>(), vec![ReceiptEnd::Applied], "the agent's {verb} runs once on a person's yes");
        }
        other => drop(done(other, &verb)),
    }
}

/// The fork of `head` an agent opened last: its write may be held, so its answer is read from the tree.
fn forked_by(vault: &mut Vault, agent: &LetIn, head: DocumentId, verb: Name, args: &impl serde::Serialize) -> DocumentId {
    let open = |vault: &mut Vault| match by(vault, None, verbs::READ, &ReadArgs::Tree { entity: head.entity, archived: true }) {
        DocumentSeen::Tree { forks, .. } => forks.into_iter().map(|f| f.fork).collect::<Vec<_>>(),
        other => panic!("a tree: {other:?}"),
    };
    let before = open(vault);
    agent_writes(vault, agent, verb, args);
    let after = open(vault);
    let new: Vec<_> = after.into_iter().filter(|f| !before.contains(f)).collect();
    let [fork] = new.as_slice() else { panic!("one fork opened: {new:?}") };
    *fork
}

/// Reading 9: an agent invited as one edits, forks and rewrites through the Gate. Its text is labelled as a model's
/// output, the one label Memory takes from an agent (before, every text was a person's statement and Memory refused
/// it).
#[test]
fn an_invited_agent_edits_forks_and_rewrites_through_the_gate() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", TEXT);
    let agent = vault.let_in_agent("an agent of the studio", Some(home()));
    let dawn = anchor(&mut vault, Some(&agent), head, 35, 39);
    agent_writes(&mut vault, &agent, verbs::EDIT, &replace(head, dawn, "dusk", Vec::new()));
    assert_eq!(text_of(&mut vault, head, None).0, "the heron stood in the shallows at dusk", "the agent's edit stands");
    let fork = forked_by(&mut vault, &agent, head, verbs::FORK, &ForkArgs { entity: head.entity, at: None, proposal: None, reason: None });
    let heron = anchor(&mut vault, Some(&agent), fork, 4, 9);
    agent_writes(&mut vault, &agent, verbs::EDIT, &replace(fork, heron, "egret", Vec::new()));
    assert_eq!(text_of(&mut vault, fork, None).0, "the egret stood in the shallows at dusk", "the agent's edit on its fork stands");
    let rewrite = RewriteArgs { entity: head.entity, at: None, text: "a crane waded".into(), proposal: None, reason: None, sources: Vec::new() };
    let rewritten = forked_by(&mut vault, &agent, head, verbs::REWRITE, &rewrite);
    assert_eq!(text_of(&mut vault, rewritten, None).0, "a crane waded", "the agent's rewrite holds its text");
}

/// Reading 8: the version of an archived fork named as a version of the HEAD reads nothing and anchors nothing,
/// after a reject and after a withdraw; the head's own older version still reads.
#[test]
fn a_version_of_another_line_is_not_read_on_the_head_after_a_reject_and_after_a_withdraw() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", TEXT);
    let member = vault.let_in("a member", Some(home()));
    let (_, old_head) = text_of(&mut vault, head, None);
    for how in [verbs::REJECT, verbs::WITHDRAW] {
        let forked: Forked = by(&mut vault, Some(&member), verbs::FORK, &ForkArgs { entity: head.entity, at: None, proposal: None, reason: None });
        let dawn = anchor(&mut vault, Some(&member), forked.fork, 35, 39);
        let _: Edited = by(&mut vault, Some(&member), verbs::EDIT, &replace(forked.fork, dawn, "FORK-MARKER-8", Vec::new()));
        let (_, fork_version) = text_of(&mut vault, forked.fork, None);
        let who = if how == verbs::REJECT { None } else { Some(&member) };
        let _: Settled = by(&mut vault, who, how.clone(), &ForkRef { fork: forked.fork });
        let read = refused(vault.owner_answer(verbs::READ, &ReadArgs::Text { document: head, at: Some(fork_version.clone()) }, home()));
        assert_eq!(read.word.as_str(), "documents.not_shown", "{how}: the fork's version is no version of the head");
        assert!(!format!("{read:?}").contains("MARKER"), "{read:?}");
        let made = refused(vault.owner_answer(verbs::ANCHOR, &AnchorArgs::Make { document: head, at: Some(fork_version.clone()), start: 0, end: 3 }, home()));
        assert_eq!(made.word.as_str(), "documents.not_shown", "{how}: no anchor on it");
        let forked_there = refused(vault.owner_answer(verbs::FORK, &ForkArgs { entity: head.entity, at: Some(fork_version), proposal: None, reason: None }, home()));
        assert_eq!(forked_there.word.as_str(), "documents.not_shown", "{how}: no fork of the head at it");
    }
    assert_eq!(text_of(&mut vault, head, Some(old_head)).0, TEXT, "the head's own older version still reads");
}

/// Reading 10: an edit cites a source row, an accept changes those words, the undo puts them back; then the source
/// is erased with the body switched off. At the erase's own commit no table holds the words: the undo wrote them
/// with the sources of the text it restores.
#[test]
fn the_undo_of_an_accept_copies_no_unsourced_words_an_erase_of_their_source_takes_them() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", TEXT);
    let source = page(&mut vault, "source", "a note");
    let source_key = RowKey::by_id(TABLE_ENTITY, source.entity.id());
    let dawn = anchor(&mut vault, None, head, 35, 39);
    let _: Edited = by(&mut vault, None, verbs::EDIT, &replace(head, dawn, "SOURCED-MARKER-10", vec![source_key.clone()]));
    let forked: Forked = by(&mut vault, None, verbs::FORK, &ForkArgs { entity: head.entity, at: None, proposal: None, reason: None });
    let marker = anchor(&mut vault, None, forked.fork, 35, 52);
    assert_eq!(marker.quote, "SOURCED-MARKER-10");
    let _: Edited = by(&mut vault, None, verbs::EDIT, &replace(forked.fork, marker, "dusk", Vec::new()));
    let merged: Settled = by(&mut vault, None, verbs::ACCEPT, &AcceptArgs::Fork { fork: forked.fork, how: AcceptHow::Merge });
    let undo = UndoAcceptArgs { entity: head.entity, head_move: merged.forks[0].head_move.expect("a merge moves the head") };
    let _: Settled = by(&mut vault, None, verbs::UNDO_ACCEPT, &undo);
    assert_eq!(text_of(&mut vault, head, None).0, "the heron stood in the shallows at SOURCED-MARKER-10", "the undo put the words back");
    vault.reopen();
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase_confirmed(&source_key, home());
    (0..8).find_map(|_| vault.ticks(1).into_iter().find(|receipt| receipt.changed.contains(&source_key))).expect("the erase is committed within eight ticks");
    assert_eq!(vault.tables_holding(b"SOURCED-MARKER-10"), Vec::<String>::new(), "no table holds the sourced words after the erase of their source");
    assert_eq!(vault.large_bytes_holding(b"SOURCED-MARKER-10"), Vec::<String>::new(), "no large bytes hold them");
}

/// The source is erased with the body switched off; at the erase's own commit, before any reopen of the store,
/// no table and no large bytes hold `marker`.
fn erase_with_the_body_off_leaves_no(vault: &mut Vault, source_key: &RowKey, marker: &[u8]) {
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase_confirmed(source_key, home());
    (0..8).find_map(|_| vault.ticks(1).into_iter().find(|receipt| receipt.changed.contains(source_key))).expect("the erase is committed within eight ticks");
    assert_eq!(vault.tables_holding(marker), Vec::<String>::new(), "no table holds the first text's words after the erase of the source it was written from");
    assert_eq!(vault.large_bytes_holding(marker), Vec::<String>::new(), "no large bytes hold them");
}

/// Reading 1 (the erase side): an entity's FIRST text is the old door's edit that its create wrote, cited from a
/// source row. A fork changes those words, an accept merges it, and the undo would put them back: the restored
/// characters' operation is not answered under the key of an operation of the text door, so the undo cannot name
/// the rows they were written from. It is refused (`documents.restored_text_sources_not_shown`), nothing written;
/// then the erase of the source, body off, leaves those words in no table at its own commit.
#[test]
fn the_undo_that_would_restore_an_entitys_first_text_written_from_a_source_is_refused_and_an_erase_takes_the_words() {
    let mut vault = vault();
    let source = page(&mut vault, "source", "a note");
    let source_key = RowKey::by_id(TABLE_ENTITY, source.entity.id());
    let head = page_from(&mut vault, "heron", "the heron stood in the shallows at FIRST-TEXT-MARKER-1", vec![source_key.clone()]);
    let forked: Forked = by(&mut vault, None, verbs::FORK, &ForkArgs { entity: head.entity, at: None, proposal: None, reason: None });
    let marker = anchor(&mut vault, None, forked.fork, 35, 54);
    assert_eq!(marker.quote, "FIRST-TEXT-MARKER-1");
    let _: Edited = by(&mut vault, None, verbs::EDIT, &replace(forked.fork, marker, "dusk", Vec::new()));
    let merged: Settled = by(&mut vault, None, verbs::ACCEPT, &AcceptArgs::Fork { fork: forked.fork, how: AcceptHow::Merge });
    let undo = UndoAcceptArgs { entity: head.entity, head_move: merged.forks[0].head_move.expect("a merge moves the head") };
    let answer = vault.owner_answer(verbs::UNDO_ACCEPT, &undo, home());
    // The erase scan alone does not prove the mend: `page_from` writes the entity from the source, so that erase
    // takes the entity and its document rows even had the undo written an unsourced copy. The refusal is the proof.
    erase_with_the_body_off_leaves_no(&mut vault, &source_key, b"FIRST-TEXT-MARKER-1");
    assert_eq!(refused(answer).word.as_str(), "documents.restored_text_sources_not_shown", "the undo names no row the first text was written from: it is refused");
}

/// The twin on the rewrite past the diff's bound: the whole text replaces the base's changed span in one change, so
/// the first text's words inside that span are written again. Their operation is the old door's: refused the same
/// way, and the erase of the source takes the words.
#[test]
fn a_rewrite_past_the_diffs_bound_that_copies_a_first_text_written_from_a_source_is_refused_and_an_erase_takes_the_words() {
    let mut vault = vault();
    let source = page(&mut vault, "source", "a note");
    let source_key = RowKey::by_id(TABLE_ENTITY, source.entity.id());
    let first = format!("{}FIRST-TEXT-MARKER-2{}", "a".repeat(1100), "b".repeat(1100));
    let head = page_from(&mut vault, "heron", &first, vec![source_key.clone()]);
    let text = format!("{}FIRST-TEXT-MARKER-2{}", "c".repeat(1100), "d".repeat(1100));
    let args = RewriteArgs { entity: head.entity, at: None, text, proposal: None, reason: None, sources: Vec::new() };
    let answer = vault.owner_answer(verbs::REWRITE, &args, home());
    // As above: the entity is the source's, so the erase scan proves nothing of the rewrite; the refusal does.
    erase_with_the_body_off_leaves_no(&mut vault, &source_key, b"FIRST-TEXT-MARKER-2");
    assert_eq!(refused(answer).word.as_str(), "documents.restored_text_sources_not_shown", "the rewrite names no row the copied words were written from: it is refused");
}

/// MARKER of need DOCED-VERSION-OF-LINE (both readings' HIGH; the core's, no mend in the pack). It pins TODAY'S
/// answer of the clause that turns when the core's `read_at` refuses a version not of the named line: a fork's
/// operation whose characters were all taken out later is in no read the pack can see, so the head read at the
/// version `documents.edit` answered for it reads the fork's text. When the need lands, the assert turns into a
/// refusal (`documents.not_shown`): change it then, do not delete the test. (Its second clause, a head anchor made
/// after the fork that edited the fork, is the pack's and is mended: the test after this one.)
#[test]
fn doced_version_of_line_marker_a_wholly_deleted_fork_version_reads_on_the_head_until_the_core_refuses() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", TEXT);
    let forked: Forked = by(&mut vault, None, verbs::FORK, &ForkArgs { entity: head.entity, at: None, proposal: None, reason: None });
    let dawn = anchor(&mut vault, None, forked.fork, 35, 39);
    let on_fork: Edited = by(&mut vault, None, verbs::EDIT, &replace(forked.fork, dawn, "FORK-ONLY-WORDS", Vec::new()));
    let words = anchor(&mut vault, None, forked.fork, 35, 50);
    assert_eq!(words.quote, "FORK-ONLY-WORDS");
    let _: Edited = by(&mut vault, None, verbs::EDIT, &replace(forked.fork, words, "dusk", Vec::new()));
    // Today the head, read at the fork's version, folds the fork's wholly deleted operation.
    let (read, _) = text_of(&mut vault, head, Some(on_fork.after));
    assert_eq!(read, "the heron stood in the shallows at FORK-ONLY-WORDS", "today's answer; turns into a refusal with DOCED-VERSION-OF-LINE");
}

/// Reading of run 5, MED `body/edit.rs` line 184 (the pack's half of the old rule, old `entity_doc/verbs.rs` lines
/// 438 to 474: an anchor's origin the target does not know fails closed). An anchor made on the head AFTER a fork
/// opened names a version the fork never knew: with its quote unchanged on the fork, it authorises no edit of the
/// fork (`documents.not_shown`, nothing written), and the fork is not read at that version either. An anchor of the
/// fork's own line edits it, and so does one made on the head before the fork opened (a version of its base).
#[test]
fn a_head_anchor_taken_after_the_fork_opened_edits_no_fork_and_an_anchor_of_the_forks_own_line_does() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", TEXT);
    let before_the_fork = anchor(&mut vault, None, head, 0, 3);
    let forked: Forked = by(&mut vault, None, verbs::FORK, &ForkArgs { entity: head.entity, at: None, proposal: None, reason: None });
    let stood = anchor(&mut vault, None, head, 10, 15);
    let _: Edited = by(&mut vault, None, verbs::EDIT, &replace(head, stood, "waded", Vec::new()));
    let heron = anchor(&mut vault, None, head, 4, 9);
    let head_after = heron.version.clone();
    let tried = refused(vault.owner_answer(verbs::EDIT, &replace(forked.fork, heron, "egret", Vec::new()), home()));
    assert_eq!(tried.word.as_str(), "documents.not_shown", "a head version after the fork opened is no version of the fork");
    assert_eq!(text_of(&mut vault, forked.fork, None).0, TEXT, "nothing was written on the fork");
    let read = refused(vault.owner_answer(verbs::READ, &ReadArgs::Text { document: forked.fork, at: Some(head_after) }, home()));
    assert_eq!(read.word.as_str(), "documents.not_shown", "nor is the fork read at it");
    let own = anchor(&mut vault, None, forked.fork, 4, 9);
    let _: Edited = by(&mut vault, None, verbs::EDIT, &replace(forked.fork, own, "egret", Vec::new()));
    let _: Edited = by(&mut vault, None, verbs::EDIT, &replace(forked.fork, before_the_fork, "a", Vec::new()));
    assert_eq!(text_of(&mut vault, forked.fork, None).0, "a egret stood in the shallows at dawn", "the fork's own anchor and its base's both edit it");
    assert_eq!(text_of(&mut vault, head, None).0, "the heron waded in the shallows at dawn", "the head keeps its own edit");
}

/// What ran in the ticks after an answer: of each receipt of `verb` that did not end held, its end and its word.
fn ran(vault: &mut Vault, verb: &Name) -> Vec<(ReceiptEnd, Option<String>)> {
    let (receipts, _) = vault.ticks_and_refusals(8);
    receipts.iter().filter(|r| &r.verb == verb && r.end != ReceiptEnd::Held).map(|r| (r.end, r.word.as_ref().map(|w| w.as_str().to_string()))).collect()
}

/// Reading 11 (the old `entity_doc/forks.rs` line 457): a proposal an AGENT opened is not settled by that same
/// agent, by an accept (held, answered yes, then refused by the body) or by a reject; another agent's held accept
/// of it, answered by the Owner, merges once (three actors: opener, requester, reviewer). A person's own fork stays
/// his to settle.
#[test]
fn an_agent_settles_no_proposal_it_opened_another_requester_with_a_reviewers_yes_does_and_a_person_settles_his_own() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", TEXT);
    let opener = vault.let_in_agent("the opening agent", Some(home()));
    let fork = forked_by(&mut vault, &opener, head, verbs::FORK, &ForkArgs { entity: head.entity, at: None, proposal: None, reason: None });
    let dawn = anchor(&mut vault, Some(&opener), fork, 35, 39);
    agent_writes(&mut vault, &opener, verbs::EDIT, &replace(fork, dawn, "dusk", Vec::new()));
    let requester = vault.let_in_agent("the requesting agent", Some(home()));
    for agent in [&opener, &requester] {
        vault.give(Holder::person(agent.person), None, &[verbs::ACCEPT, verbs::REJECT], Reach::At(home()));
    }
    let own_reject = match vault.call_as(&opener.key, verbs::REJECT, &ForkRef { fork }, home()) {
        core_gate::CallAnswer::Held { held, .. } => {
            vault.answer_the_ask_of(held);
            ran(&mut vault, &verbs::REJECT)
        }
        other => vec![(ReceiptEnd::Refused, Some(refused(other).word.as_str().to_string()))],
    };
    assert_eq!(own_reject, vec![(ReceiptEnd::Refused, Some("documents.own_proposal".to_string()))], "the opening agent rejects nothing it opened: it withdraws");
    let accept = AcceptArgs::Fork { fork, how: AcceptHow::Merge };
    let own = vault.call_as(&opener.key, verbs::ACCEPT, &accept, home());
    let ends = match own {
        core_gate::CallAnswer::Held { held, .. } => {
            vault.answer_the_ask_of(held);
            ran(&mut vault, &verbs::ACCEPT)
        }
        other => vec![(ReceiptEnd::Refused, Some(refused(other).word.as_str().to_string()))],
    };
    assert_eq!(ends, vec![(ReceiptEnd::Refused, Some("documents.own_proposal".to_string()))], "the opener's own accept is refused, even after a person's yes");
    assert_eq!(text_of(&mut vault, head, None).0, TEXT, "the head is as it was");
    let held = vault.call_as(&requester.key, verbs::ACCEPT, &accept, home());
    let core_gate::CallAnswer::Held { held, .. } = held else { panic!("another agent's accept waits for a person's yes: {held:?}") };
    vault.answer_the_ask_of(held);
    assert_eq!(ran(&mut vault, &verbs::ACCEPT), vec![(ReceiptEnd::Applied, Some("documents.merged".to_string()))], "the reviewer's yes merges once");
    assert_eq!(text_of(&mut vault, head, None).0, "the heron stood in the shallows at dusk");
    // A person's own fork stays his to settle.
    let mine: Forked = by(&mut vault, None, verbs::FORK, &ForkArgs { entity: head.entity, at: None, proposal: None, reason: None });
    let _: Settled = by(&mut vault, None, verbs::REJECT, &ForkRef { fork: mine.fork });
}

/// Reading 12, sentence 1 on TWO machines (the brief's section 9): two people edit one head at two anchors, each on
/// a machine of their own, and the edits meet at the exchange; then the other machine deletes only the character
/// just before a quote that does not change, and the replace on that quote's anchor is tried after the exchange.
#[test]
fn sentence_1_on_two_machines_two_peoples_edits_meet_and_doced_cursor_marker_a_delete_just_before_a_quote_detaches_until_the_core_cursor_lands() {
    let mut first = vault();
    let head = page(&mut first, "heron", TEXT);
    let member = first.let_in("a member", Some(home()));
    let mut second = first.pair_a_second_machine();
    first.give_a_full_copy(&mut second);
    let at = |text: &str, word: &str| text.find(word).expect("the word stands") as u32;
    let shallows = anchor(&mut first, None, head, at(TEXT, "shallows"), at(TEXT, "shallows") + 8);
    let heron = anchor(&mut second, Some(&member), head, at(TEXT, "heron"), at(TEXT, "heron") + 5);
    let _: Edited = by(&mut second, Some(&member), verbs::EDIT, &replace(head, heron, "egret", Vec::new()));
    let _: Edited = by(&mut first, None, verbs::EDIT, &replace(head, shallows, "reeds", Vec::new()));
    first.exchange_with(&mut second);
    let met = "the egret stood in the reeds at dawn";
    let DocumentSeen::Text(there) = by(&mut second, Some(&member), verbs::READ, &ReadArgs::Text { document: head, at: None }) else { panic!("a text") };
    assert_eq!((text_of(&mut first, head, None).0, there.text), (met.to_string(), met.to_string()), "both edits stand on both machines");
    // The other machine deletes only the space just before "dawn"; the quote itself does not change.
    let dawn = anchor(&mut first, None, head, at(met, "dawn"), at(met, "dawn") + 4);
    let space = anchor(&mut second, Some(&member), head, at(met, "dawn") - 1, at(met, "dawn"));
    let _: Edited = by(&mut second, Some(&member), verbs::EDIT, &replace(head, space, "", Vec::new()));
    first.exchange_with(&mut second);
    assert_eq!(text_of(&mut first, head, None).0, "the egret stood in the reeds atdawn");
    let tried = first.owner_answer(verbs::EDIT, &replace(head, dawn, "dusk", Vec::new()), home());
    // NOT PASSED with DOCED-CURSOR: the anchor's start cursor is the deleted space, which the live read no longer
    // places, and the Gate gives no cursor carried past a deleted character (`MemoryCalls::cursor_offset` answers
    // `None` through the act's Memory). Today's answer is pinned: the anchor is detached, nothing is written.
    assert_eq!(refused(tried).word.as_str(), "documents.anchor_detached", "today's answer of the clause that waits for DOCED-CURSOR");
    assert_eq!(text_of(&mut first, head, None).0, "the egret stood in the reeds atdawn", "the detached edit wrote nothing");
}

/// Reading 18 (old `entity_doc/verbs.rs` lines 438 to 474): an anchor's version must be one the target line knows
/// before the anchor authorises an edit. An anchor whose cursors and quote fit the live text but whose version
/// names an operation no line of the entity holds is refused, and nothing is written; an anchor of an unmerged
/// fork's version is refused on the head.
#[test]
fn an_anchor_whose_version_the_target_line_does_not_know_authorises_no_edit() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", TEXT);
    let dawn = anchor(&mut vault, None, head, 35, 39);
    let unknown = Version::of([core_pack_api::document::OpId(core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("documents.real_vault_test"), &[b"no operation"]))]);
    let forged = Anchor { version: unknown, ..dawn.clone() };
    let refusal = refused(vault.owner_answer(verbs::EDIT, &replace(head, forged, "dusk", Vec::new()), home()));
    assert_eq!(refusal.word.as_str(), "documents.not_shown", "a version no line holds authorises nothing");
    let forked: Forked = by(&mut vault, None, verbs::FORK, &ForkArgs { entity: head.entity, at: None, proposal: None, reason: None });
    let heron = anchor(&mut vault, None, forked.fork, 4, 9);
    let _: Edited = by(&mut vault, None, verbs::EDIT, &replace(forked.fork, heron, "egret", Vec::new()));
    let (_, fork_version) = text_of(&mut vault, forked.fork, None);
    let of_the_fork = Anchor { version: fork_version, ..dawn.clone() };
    assert_eq!(refused(vault.owner_answer(verbs::EDIT, &replace(head, of_the_fork, "dusk", Vec::new()), home())).word.as_str(), "documents.not_shown", "a fork's version is no version of the head");
    assert_eq!(text_of(&mut vault, head, None).0, TEXT, "nothing was written");
    let _: Edited = by(&mut vault, None, verbs::EDIT, &replace(head, dawn, "dusk", Vec::new()));
    assert_eq!(text_of(&mut vault, head, None).0, "the heron stood in the shallows at dusk", "the anchor of the head's own version still edits");
}

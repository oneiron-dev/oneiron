use super::*;
use AcceptHow::{Merge, Switch};
use Placement::{InsertAfterAnchor, ReplaceQuotedSpan};

const REEDS: &str = "an egret waded in the reeds";

#[test]
fn sentence_3_a_rewrite_leaves_the_head_a_switch_on_a_moved_head_is_base_moved_an_unmoved_switch_is_undone_once()
 {
    let mut v = vault();
    let head = page(&mut v, "heron", TEXT);
    let member = v.let_in("a member", Some(home()));
    let rewrite = |v: &mut Vault, text| -> Forked {
        v.done_by(
            Some(member.key),
            verbs::REWRITE,
            &rewrite_args(head.entity, text, None),
            home(),
        )
    };
    let fork = rewrite(&mut v, DUSK).fork;
    assert_eq!(read(&mut v, head).text, TEXT);
    assert_eq!(read(&mut v, fork).text, DUSK);
    let grey = edit(&mut v, None, head, InsertAfterAnchor, "the ", "grey ");
    let _: Edited = v.owner(verbs::EDIT, &grey, home());
    let after = read(&mut v, head).version;
    let wrong_line = ReadArgs::Text {
        document: fork,
        at: Some(after),
    };
    let hidden = refused(v.owner_answer(verbs::READ, &wrong_line, home()));
    assert_eq!(hidden.word, words::NOT_SHOWN);
    assert!(hidden.why.contains("written after the fork opened"));
    let switch = AcceptArgs::Fork { fork, how: Switch };
    let why = refused(v.owner_answer(verbs::ACCEPT, &switch, home()));
    assert_eq!(why.word.as_str(), "documents.base_moved");
    assert_eq!(
        read(&mut v, head).text,
        "the grey heron stood in the shallows at dawn"
    );
    assert_eq!(tree(&mut v, head.entity, false).1[0].state, ForkState::Open);
    let _: Settled = v.owner(
        verbs::ACCEPT,
        &AcceptArgs::Fork { fork, how: Merge },
        home(),
    );
    let merged = "the grey heron stood in the shallows at dusk";
    assert_eq!(read(&mut v, head).text, merged);

    let change = edit(
        &mut v,
        None,
        head,
        ReplaceQuotedSpan,
        merged,
        "a grey heron at dusk",
    );
    let _: Edited = v.owner(verbs::EDIT, &change, home());
    let old = read(&mut v, head);
    let fork = rewrite(&mut v, REEDS).fork;
    let switched: Settled = v.owner(
        verbs::ACCEPT,
        &AcceptArgs::Fork { fork, how: Switch },
        home(),
    );
    assert_eq!(switched.forks[0].state, ForkState::Switched);
    assert_eq!(read(&mut v, head).text, REEDS);
    let at = |v: &mut Vault, version| {
        let args = ReadArgs::Text {
            document: head,
            at: Some(version),
        };
        let DocumentSeen::Text(seen) = v.owner(verbs::READ, &args, home()) else {
            panic!("text")
        };
        seen.text
    };
    assert_eq!(at(&mut v, old.version.clone()), old.text);
    let undo = |settled: &Settled| UndoAcceptArgs {
        entity: head.entity,
        head_move: settled.forks[0].head_move.unwrap(),
    };
    let undone: Settled = v.owner(verbs::UNDO_ACCEPT, &undo(&switched), home());
    assert_eq!(read(&mut v, head).text, old.text);
    assert_eq!(at(&mut v, switched.head.clone().unwrap()), REEDS);
    assert_eq!(at(&mut v, old.version), old.text);
    for taken in [switched, undone] {
        let why = refused(v.owner_answer(verbs::UNDO_ACCEPT, &undo(&taken), home()));
        assert_eq!(why.word.as_str(), "documents.no_such_head_move");
    }
    let moves = tree(&mut v, head.entity, true).2;
    assert_eq!(
        moves.iter().filter(|m| m.how == HeadMoveHow::Undo).count(),
        1
    );
    assert_eq!(moves.iter().filter(|m| m.undone).count(), 1);
}

#[test]
fn sentence_7_an_erase_with_the_body_off_takes_forks_their_text_proposals_and_head_moves_in_its_own_commit()
 {
    let mut v = vault();
    let head = page(&mut v, "heron", TEXT);
    let reason = "REASON-MARKER-7";
    let marker = "FORK-MARKER-7";
    let open: Forked = v.owner(verbs::FORK, &fork_args(head, None, Some(reason)), home());
    let change = edit(&mut v, None, open.fork, ReplaceQuotedSpan, "dawn", marker);
    let _: Edited = v.owner(verbs::EDIT, &change, home());
    let merged: Forked = v.owner(verbs::FORK, &fork_args(head, None, None), home());
    let accept = AcceptArgs::Fork {
        fork: merged.fork,
        how: Merge,
    };
    let settled: Settled = v.owner(verbs::ACCEPT, &accept, home());
    assert!(settled.forks[0].head_move.is_some());

    let entity = entity_key(head.entity);
    let tables = [kinds::FORK, kinds::PROPOSAL, kinds::HEAD_MOVE];
    let under = |k: &RowKey| {
        (tables.contains(&k.table) || k.table.as_str() == "memory.document")
            && k.key.starts_with(&entity.key)
    };
    let rows = v.stored_rows();
    let before: Vec<_> = rows.iter().map(|(k, _)| k).filter(|k| under(k)).collect();
    for table in &tables {
        let keys: Vec<_> = before.iter().filter(|k| k.table == *table).collect();
        assert!(!keys.is_empty(), "{table}");
        assert!(keys.iter().all(|k| k.key[entity.key.len()] == b'/'));
    }
    // Erase records keep ids. The head move's marker is its body.
    let movement = rows
        .iter()
        .find(|(k, _)| k.table == kinds::HEAD_MOVE)
        .unwrap();
    let markers = [
        marker.as_bytes(),
        reason.as_bytes(),
        movement.1.body.as_slice(),
    ];
    for (mark, table) in markers.iter().zip([
        "memory.document",
        "documents.proposal",
        "documents.head_move",
    ]) {
        assert!(
            v.tables_holding(mark).iter().any(|t| t.starts_with(table)),
            "{table}"
        );
    }
    v.reopen();
    let erased = erase_with_body_off(&mut v, &entity, &markers);
    for key in before {
        assert!(
            erased.changed.contains(key),
            "missing from erase receipt {key:?}"
        );
    }
    assert!(v.stored_rows().iter().all(|(k, _)| !under(k)));
}

fn whole(head: DocumentId, text: &str, proposal: Option<Id>) -> WriteWholeArgs {
    WriteWholeArgs {
        entity: head.entity,
        base: None,
        text: text.into(),
        proposal,
        reason: None,
        sources: vec![],
    }
}

#[test]
fn sentence_8_reject_and_withdraw_archive_reopen_brings_the_text_back_and_a_whole_text_with_no_wait_is_a_rewrite_fork()
 {
    let mut v = vault();
    let head = page(&mut v, "heron", TEXT);
    let member = v.let_in("a member", Some(home()));
    let open = fork_args(head, None, None);
    let branch: Forked = v.done_by(Some(member.key), verbs::FORK, &open, home());
    let fork = branch.fork;
    let change = edit(
        &mut v,
        Some(&member),
        fork,
        ReplaceQuotedSpan,
        "dawn",
        "dusk",
    );
    let _: Edited = v.done_by(Some(member.key), verbs::EDIT, &change, home());
    let line = ForkRef { fork };
    let branch_tip = read(&mut v, fork).version;
    for (who, how, state) in [
        (None, verbs::REJECT, ForkState::Rejected),
        (Some(member.key), verbs::WITHDRAW, ForkState::Withdrawn),
    ] {
        let archived: Settled = v.done_by(who, how, &line, home());
        assert_eq!(archived.forks[0].state, state);
        assert!(archived.head.is_none() && archived.forks[0].head_move.is_none());
        let text = ReadArgs::Text {
            document: fork,
            at: None,
        };
        assert_eq!(
            refused(v.owner_answer(verbs::READ, &text, home()))
                .word
                .as_str(),
            "documents.fork_not_open"
        );
        let at = Some(branch_tip.clone());
        let read_head = ReadArgs::Text {
            document: head,
            at: at.clone(),
        };
        let anchor = AnchorArgs::Make {
            document: head,
            at: at.clone(),
            start: 0,
            end: 3,
        };
        let copy = ForkArgs {
            at,
            ..fork_args(head, None, None)
        };
        for answer in [
            v.owner_answer(verbs::READ, &read_head, home()),
            v.owner_answer(verbs::ANCHOR, &anchor, home()),
            v.owner_answer(verbs::FORK, &copy, home()),
        ] {
            assert_eq!(refused(answer).word, words::NOT_SHOWN);
        }
        assert!(tree(&mut v, head.entity, false).1.is_empty());
        assert_eq!(tree(&mut v, head.entity, true).1[0].state, state);
        let reopened: Settled = v.owner(verbs::REOPEN, &line, home());
        assert_eq!(reopened.forks[0].state, ForkState::Open);
        assert_eq!(read(&mut v, fork).text, DUSK);
        assert_eq!(read(&mut v, head).text, TEXT);
    }

    v.put_setting(keys::DIFF_WAIT, Value::Int(0));
    let foreign = whole(head, REEDS, Some(branch.proposal));
    let why = refused(v.owner_answer(verbs::WRITE_WHOLE, &foreign, home()));
    assert_eq!(why.word, words::NO_SUCH_PROPOSAL);
    let mut proposal = None;
    for text in [REEDS, TEXT] {
        let args = whole(head, text, proposal);
        let written = v.owner(verbs::WRITE_WHOLE, &args, home());
        let WholeWritten::RewriteFork {
            fork,
            taken_back_by,
        } = written
        else {
            panic!("{written:?}")
        };
        assert_eq!(taken_back_by, verbs::WITHDRAW);
        assert_eq!(*proposal.get_or_insert(fork.proposal), fork.proposal);
        assert_eq!(read(&mut v, fork.fork).text, text);
        assert_eq!(read(&mut v, head).text, TEXT);
        let rows = tree(&mut v, head.entity, false).1;
        assert!(
            rows.iter()
                .any(|f| f.fork == fork.fork && f.rewrite && f.state == ForkState::Open)
        );
    }
    assert_eq!(tree(&mut v, head.entity, true).1.len(), 3);
}

#[test]
fn on_a_page_whose_kind_admits_no_documents_writer_the_door_refuses_every_write_and_the_text_still_reads()
 {
    let mut v = vault();
    let head = pages::write(&mut v, pages::CLOSED, "heron", TEXT, vec![]);
    assert_eq!(read(&mut v, head).text, TEXT);
    let change = edit(&mut v, None, head, ReplaceQuotedSpan, "dawn", "dusk");
    for answer in [
        v.owner_answer(verbs::EDIT, &change, home()),
        v.owner_answer(verbs::FORK, &fork_args(head, None, None), home()),
        v.owner_answer(verbs::WRITE_WHOLE, &whole(head, "the egret", None), home()),
    ] {
        assert_eq!(refused(answer).word.as_str(), "memory.wrong_shape");
    }
    assert_eq!(read(&mut v, head).text, TEXT);
}

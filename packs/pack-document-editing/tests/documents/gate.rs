#[test]
fn close_the_vault_while_an_accept_is_pending_after_a_reopen_and_a_tick_the_fork_its_text_and_the_ask_are_there_and_the_yes_merges_once()
 {
    let mut v = vault();
    let head = page(&mut v, "heron", TEXT);
    let branch: Forked = v.owner(
        verbs::FORK,
        &fork_args(head, None, Some("a calmer ending")),
        home(),
    );
    let fork = branch.fork;
    let change = edit(
        &mut v,
        None,
        fork,
        Placement::ReplaceQuotedSpan,
        "dawn",
        "dusk",
    );
    let _: Edited = v.owner(verbs::EDIT, &change, home());

    v.agents_act_only_where_named();
    let agent = v.let_in_agent("an agent of the studio", Some(home()));
    let accept = AcceptArgs::Fork {
        fork,
        how: AcceptHow::Merge,
    };
    let refusal = refused(v.call_as(&agent.key, verbs::ACCEPT, &accept, home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power");
    assert!(v.open_asks().is_empty());

    v.give(
        Holder::person(agent.person),
        None,
        &[verbs::ACCEPT],
        Reach::At(home()),
    );
    let answer = v.call_as(&agent.key, verbs::ACCEPT, &accept, home());
    let CallAnswer::Held { held, receipt } = answer else {
        panic!("{answer:?}")
    };
    assert_eq!(
        (receipt.verb, receipt.end),
        (verbs::ACCEPT, ReceiptEnd::Held)
    );
    let before = v.open_asks();
    assert_eq!(before.len(), 1);
    let ran = |v: &mut Vault| {
        v.ticks_and_refusals(8)
            .0
            .into_iter()
            .filter(|r| r.verb == verbs::ACCEPT && r.end != ReceiptEnd::Held)
            .map(|r| (r.end, r.word))
            .collect::<Vec<_>>()
    };
    let state = |v: &mut Vault, archived| {
        let (_, forks, moves) = tree(v, head.entity, archived);
        let line = forks.into_iter().find(|f| f.fork == fork).unwrap();
        (line.state, moves.len())
    };
    v.reopen();
    assert!(ran(&mut v).is_empty());
    assert_eq!(v.open_asks(), before);
    assert_eq!(state(&mut v, false), (ForkState::Open, 0));
    assert_eq!(read(&mut v, fork).text, DUSK);
    v.answer_the_ask_of(held);
    assert_eq!(
        ran(&mut v),
        [(ReceiptEnd::Applied, Some(Name::new("documents.merged")))]
    );
    assert_eq!(read(&mut v, head).text, DUSK);
    assert_eq!(state(&mut v, true), (ForkState::Merged, 1));
    v.reopen();
    assert!(ran(&mut v).is_empty() && v.open_asks().is_empty());
}

fn settle_pair(
    v: &mut Vault,
    original: &str,
    first: Forked,
    second: Forked,
    expected: Option<&str>,
) {
    let entity = first.fork.entity;
    let head = DocumentId::head(entity);
    let answer = v.owner_answer(verbs::ACCEPT, &proposal(&first), home());
    let (now, forks, moves) = tree(v, entity, true);
    assert_eq!(forks.len(), 2);
    for line in [first.fork, second.fork] {
        let row = forks.iter().find(|f| f.fork == line).unwrap();
        let state = if expected.is_some() {
            ForkState::Merged
        } else {
            ForkState::Open
        };
        assert_eq!(row.state, state);
    }
    assert_eq!(read(v, head).text, expected.unwrap_or(original));
    if expected.is_none() {
        assert_eq!(refused(answer).word, words::BASE_MOVED);
        assert_eq!(now, first.base);
        assert!(moves.is_empty());
        return;
    }
    let (output, receipt) = done(answer, &verbs::ACCEPT);
    let settled: Settled = decode(&output);
    let writes = |table| receipt.changed.iter().filter(|k| k.table == table).count();
    assert_eq!((writes(kinds::FORK), writes(kinds::HEAD_MOVE)), (2, 1));
    assert_eq!(settled.head.as_ref(), Some(&now));
    assert_eq!(now.heads.len(), 1);
    let [movement] = &moves[..] else {
        panic!("one joint head move")
    };
    assert_eq!((&movement.before, &movement.after), (&first.base, &now));
    assert_eq!(settled.forks.len(), 2);
    for line in [first.fork, second.fork] {
        let row = settled.forks.iter().find(|f| f.fork == line).unwrap();
        assert_eq!(
            (row.state, row.head_move),
            (ForkState::Merged, Some(movement.head_move))
        );
    }
    let undo = UndoAcceptArgs {
        entity,
        head_move: movement.head_move,
    };
    let _: Settled = v.owner(verbs::UNDO_ACCEPT, &undo, home());
    assert_eq!(read(v, head).text, original);
    let again = v.owner_answer(verbs::UNDO_ACCEPT, &undo, home());
    assert_eq!(refused(again).word, words::NO_SUCH_HEAD_MOVE);
}

#[test]
fn documents_accept_proposal_merges_multiple_forks_atomically() {
    let egret = "the egret stood in the shallows at dawn";
    let both = "the egret stood in the shallows at dusk";
    for (base, left, right, merged) in [
        (TEXT, egret, DUSK, Some(both)),
        ("owl", "hen", "duck", None),
    ] {
        let mut v = vault();
        let entity = page(&mut v, "bird", base).entity;
        let mut rewrite = |text: &str, proposal| {
            v.owner(
                verbs::REWRITE,
                &rewrite_args(entity, text, proposal),
                home(),
            )
        };
        let a: Forked = rewrite(left, None);
        let b = rewrite(right, Some(a.proposal));
        settle_pair(&mut v, base, a, b, merged);
    }
}

#[test]
fn joint_accept_refuses_insert_inside_deleted_span() {
    let replace = (Placement::ReplaceQuotedSpan, "heron stood", "egret waded");
    let inside = (Placement::InsertAfterAnchor, "heron", " chick");
    let after = (Placement::InsertAfterAnchor, "dawn", " quietly");
    for (first, second, merged) in [
        (replace, inside, None),
        (inside, replace, None),
        (
            replace,
            after,
            Some("the egret waded in the shallows at dawn quietly"),
        ),
    ] {
        let mut v = vault();
        let head = page(&mut v, "heron", TEXT);
        let mut apply = |proposal, (placement, quote, text): (Placement, &str, &str)| {
            let open = fork_args(head, proposal, None);
            let fork: Forked = v.owner(verbs::FORK, &open, home());
            let change = edit(&mut v, None, fork.fork, placement, quote, text);
            let _: Edited = v.owner(verbs::EDIT, &change, home());
            fork
        };
        let a = apply(None, first);
        let b = apply(Some(a.proposal), second);
        settle_pair(&mut v, TEXT, a, b, merged);
    }
}

#[test]
fn documents_accept_refuses_child_in_openers_lineage() {
    use core_gate::types::{CallId, CallReq};
    use core_pack_api::carry::RunCut;
    use core_pack_api::decls::grant::{pack_holder, powers};
    use core_pack_api::{ActInput, Answer, EnqueueWork, InnerCall};
    use proofs_host::running_pack::{Runs, START};
    use proofs_host::{Steered, Steps, frame};

    let runs = Runs::of(PACK);
    let runner = runs.declaration();
    let step = runner.work[0].name.clone();
    let steps = Steps::default();
    let worker = pack_holder(&runner.name);
    let build = pages::build()
        .with_pack(declaration(), body())
        .with_pack(runner, Steered::new(runs, steps.clone()));
    let mut vault = pages::install(build);
    vault.never_ask_for_reversible_work();
    let head = page(&mut vault, "heron", TEXT);
    let opener = vault.let_in_agent("author", Some(home()));
    vault.name_agent(opener.person);
    let author = Holder::person(opener.person);
    vault.give(
        author,
        None,
        &[START, step.clone(), verbs::ACCEPT],
        Reach::At(home()),
    );
    vault.give(
        worker,
        None,
        &[powers::READ, verbs::ACCEPT],
        Reach::At(home()),
    );
    let rewrite = rewrite_args(head.entity, "the egret", None);
    let fork = vault.done_by(Some(opener.key), verbs::REWRITE, &rewrite, home());
    let accept = proposal(&fork);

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
            send.send(child.core.call_verb(&verbs::ACCEPT, &input))
                .unwrap();
            Ok(Answer::default())
        });
        let child = EnqueueWork {
            kind: step,
            key: b"child".to_vec(),
            bytes: vec![],
        };
        Ok(Answer {
            work: vec![child],
            ..Answer::default()
        })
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
    let result = received
        .try_recv()
        .unwrap_or_else(|_| panic!("no child: {refusals:?}"));
    let InnerCall::Refused(why) = result else {
        panic!("child verdict: {result:?}")
    };
    assert_eq!(why.word, words::OWN_PROPOSAL);
    assert_eq!(read(&mut vault, head).text, TEXT);
    let settled: Settled = vault.owner(verbs::ACCEPT, &accept, home());
    assert_eq!(settled.forks[0].state, ForkState::Merged);
    assert_eq!(read(&mut vault, head).text, "the egret");
}

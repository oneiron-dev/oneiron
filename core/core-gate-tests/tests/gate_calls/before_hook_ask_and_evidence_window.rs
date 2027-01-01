use crate::laboratory::*;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_checkin::Reply;
use core_decls::grant::powers;
use core_gate::call::{read_held, read_hook_asks, read_measurement};
use core_gate::core_body::part_a::memory::ERASE;
use core_gate::types::ReceiptEnd;
use core_pack_api::run_evidence::{
    AttemptRef, EvidenceRef, ProducerFact, RunFact, RunPage, RunWindow, TaskFact,
};
use core_pack_api::{ActInput, Answer, HookAt, HookOutcome, OutcomeKind};
use core_rows::memory::{EntityBody, TABLE_ENTITY, entity_draft};
use core_rows::readers::Readers;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

fn key(kind: Name, tag: &str) -> RowKey {
    RowKey::new(kind, tag.as_bytes().to_vec())
}

fn writer(pack: Name, verb: Name, kind: Name, runs: Arc<AtomicUsize>) -> Pack {
    let mut d = declared(pack.clone(), &[]);
    d.verbs.push(writes(&pack, &verb));
    d.kinds.push(table(&kind));
    pack_of(d, move |run| {
        assert_eq!(run.verb, &verb);
        runs.fetch_add(1, Ordering::SeqCst);
        let tag: String = run.args();
        let row = Draft::of(key(kind.clone(), &tag), kind.clone(), run.cx.place, &tag);
        Ok(Answer {
            output: encode(&tag),
            batch: Batch::new().put(row),
            ..Answer::default()
        })
    })
}

#[test]
fn before_hook_ask_holds_act_and_resumes_on_owner_approval() {
    const POST: Name = Name::new("ledger.post");
    const ENTRY: Name = Name::new("ledger.entry");
    const ASK: Name = Name::new("warden.ask_gate");
    const QUESTION: &str = "Approve posting this entry to the ledger?";
    let body_runs = Arc::new(AtomicUsize::new(0));
    let ledger = writer(Name::new("ledger"), POST, ENTRY, body_runs.clone());
    let mut warden = declared(Name::new("warden"), &[]);
    warden.grant_asked.powers.insert(POST);
    warden.hooks.push(hook_decl(
        ASK.as_str(),
        HookAt::Before(on_verb(POST)),
        &[OutcomeKind::Continue, OutcomeKind::Ask],
    ));
    let hook_runs = Arc::new(AtomicUsize::new(0));
    let runs = hook_runs.clone();
    let warden = pack_with_hooks(
        warden,
        |_| unreachable!("no verbs"),
        move |hook, _, _, point| {
            assert_eq!((hook, &point.verb), (&ASK, &POST));
            runs.fetch_add(1, Ordering::SeqCst);
            Ok(vec![HookOutcome::Ask {
                question: QUESTION.into(),
            }])
        },
    );
    let mut lab = Lab::with_packs(vec![ledger, warden]);
    let bob = lab.let_in("Bob", &[POST, powers::READ]);
    lab.asks_first(bob.person, false);
    let mut committed = 0;
    for (n, (caller, tag, reply, end)) in [
        (
            Some(&bob),
            "approved-item",
            Reply::ApproveOnce,
            ReceiptEnd::Applied,
        ),
        (Some(&bob), "denied-item", Reply::Deny, ReceiptEnd::Dropped),
        (OWNER, "owner-item", Reply::ApproveOnce, ReceiptEnd::Applied),
    ]
    .into_iter()
    .enumerate()
    {
        let key = key(ENTRY, tag);
        let (waiting, receipt) = held(lab.call_at(caller, POST, &tag, world("ledger-world")));
        assert_eq!(body_runs.load(Ordering::SeqCst), committed);
        assert_eq!(hook_runs.load(Ordering::SeqCst), n + 1);
        assert!(lab.rows().get(&key).is_none());
        let row = lab.pending(waiting);
        assert!(
            lab.asks(OWNER)
                .iter()
                .any(|a| a.ask == row.ask && a.verb == Some(POST))
        );
        let questions = read_hook_asks(&lab.rows(), &waiting);
        assert_eq!(questions.len(), 1);
        assert_eq!(questions[0].hook, ASK);
        assert_eq!(questions[0].question, QUESTION);
        let measured = read_measurement(&lab.rows(), &receipt.call).unwrap();
        assert!(
            measured
                .hooks
                .iter()
                .any(|note| note.hook == ASK && note.note == QUESTION)
        );

        done(lab.answer(OWNER, waiting, reply));
        let report = lab.tick_ok();
        assert!(
            report
                .receipts
                .iter()
                .any(|r| r.call == receipt.call && r.end == end)
        );
        let applied = end == ReceiptEnd::Applied;
        committed += usize::from(applied);
        let entry = lab
            .rows()
            .get(&key)
            .map(|row| row.read::<String>().unwrap());
        assert_eq!(entry.as_deref(), applied.then_some(tag));
        assert!(read_held(&lab.rows(), &waiting).is_none());
        assert!(read_hook_asks(&lab.rows(), &waiting).is_empty());
        assert_eq!(
            refused(lab.resume(waiting)).word,
            core_gate::words::HELD_ACT_GONE
        );
        assert_eq!(body_runs.load(Ordering::SeqCst), committed);
        assert_eq!(hook_runs.load(Ordering::SeqCst), n + 1);
    }
}

#[test]
fn after_hook_propose_commits_authorized_and_refuses_unauthorized() {
    const DOC: Name = Name::new("vault_doc.row");
    const WRITE: Name = Name::new("vault_doc.write");
    const LOG: Name = Name::new("auditor.log");
    const ROGUE: Name = Name::new("rogue.log");
    const HOOK: Name = Name::new("auditor.after_write");
    let place = world("propose-world-a");
    let doc = writer(Name::new("vault_doc"), WRITE, DOC, Arc::default());
    let proposer = |name: Name, kind: Name, hook: Name| {
        let mut d = declared(name, &[]);
        d.kinds.push(table(&kind));
        d.hooks.push(hook_decl(
            hook.as_str(),
            HookAt::After(on_verb(WRITE)),
            &[OutcomeKind::Continue, OutcomeKind::Propose],
        ));
        d
    };
    let mut auditor = proposer(Name::new("auditor"), LOG, HOOK);
    auditor.grant_asked.powers.insert(WRITE);
    let auditor = pack_with_hooks(
        auditor,
        |_| unreachable!("no verbs"),
        |hook, cx, _, point| {
            assert_eq!(hook, &HOOK);
            let tag: String = decode(&decode::<ActInput>(&point.args).args);
            let (kind, label, at, value) = match tag.as_str() {
                "ok" => (LOG, "ok", cx.place, "audited:ok".to_string()),
                "wrong-kind" => (DOC, "forged", cx.place, "forged-write".to_string()),
                "wrong-place" => (
                    LOG,
                    "wrong-place",
                    world("propose-world-b"),
                    "out-of-reach".to_string(),
                ),
                "secret" => (LOG, "secret", cx.place, format!("AKIA{}", "Q".repeat(16))),
                other => panic!("unexpected tag {other}"),
            };
            let row = Draft::of(key(kind.clone(), label), kind, at, &value);
            Ok(vec![HookOutcome::Propose(Batch::new().put(row))])
        },
    );
    let rogue = proposer(Name::new("rogue"), ROGUE, Name::new("rogue.after_write"));
    let rogue = pack_with_hooks(
        rogue,
        |_| unreachable!("no verbs"),
        |_, cx, _, _| {
            let row = Draft::of(key(ROGUE, "sneaky"), ROGUE, cx.place, &"unauthorized-pack");
            Ok(vec![HookOutcome::Propose(Batch::new().put(row))])
        },
    );
    let mut lab = Lab::with_packs(vec![doc, auditor, rogue]);
    for tag in ["ok", "wrong-kind", "wrong-place", "secret"] {
        let (_, receipt) = done(lab.call_at(OWNER, WRITE, &tag, place));
        let rows = lab.rows();
        assert_eq!(rows.get(&key(DOC, tag)).unwrap().stamp.basis, receipt.id.0);
        assert!(rows.scan(&ROGUE, b"").is_empty());
        assert!(rows.get(&key(DOC, "forged")).is_none());
        let proposed = rows.get(&key(LOG, tag));
        if tag == "ok" {
            let row = proposed.unwrap();
            assert_eq!(row.read::<String>().unwrap(), "audited:ok");
            assert_eq!(row.stamp.basis, receipt.id.0);
        } else {
            assert!(proposed.is_none(), "{tag}");
            let notes = read_measurement(&rows, &receipt.call).unwrap().hooks;
            assert!(
                notes
                    .iter()
                    .any(|n| n.hook == HOOK && n.note.contains("proposal was not taken")),
                "{tag}"
            );
            assert!(notes.iter().all(|n| !n.note.contains("AKIA")));
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct EmitTaskArgs {
    task: Id,
    attempt: Id,
    result: Id,
    read_record: Option<RowKey>,
}

fn entity(kind: Name, id: Id, place: Place, label: &str) -> Answer {
    let key = RowKey::by_id(TABLE_ENTITY, id);
    let row = Draft::of(
        key.clone(),
        kind.clone(),
        place,
        &EntityBody::new(kind, label),
    );
    Answer {
        batch: Batch::new().put(row),
        output: encode(&key),
        ..Answer::default()
    }
}

fn observer(run: Run) -> Result<Answer, core_base::register::Refusal> {
    match run.verb.as_str() {
        "observer.scan" | "unpriv.scan" => Ok(says(&run.core.run_evidence(&run.args())?)),
        "observer.make_card" => Ok(entity(
            Name::new("observer.card"),
            run.args(),
            run.cx.place,
            "evidence-card",
        )),
        "observer.bind_card" | "unpriv.bind" => {
            let (anchor, refs): (RowKey, Vec<EvidenceRef>) = run.args();
            let batch = run.core.bind_run_source(&anchor, &refs)?;
            Ok(Answer {
                batch,
                ..says(&true)
            })
        }
        other => panic!("unexpected observation {other}"),
    }
}

#[test]
fn core_calls_run_evidence_reads_facts_and_bind_run_source_cascades_erase() {
    let place_a = world("ev-world-a");
    let place_b = world("ev-world-b");

    let producer_pack = Name::new("producer");
    let producer_task_kind = Name::new("producer.task");
    let emit_task = Name::new("producer.emit_task");
    let mut producer_decl = declared(producer_pack.clone(), &[]);
    producer_decl.kinds = vec![KindDecl::new(
        producer_task_kind,
        TABLE_ENTITY,
        Shape::Entity { document: None },
    )];
    producer_decl.verbs = vec![writes(&producer_pack, &emit_task)];
    producer_decl.grant_asked.powers.insert(powers::READ);
    let producer = pack_of(producer_decl, |run| {
        let args: EmitTaskArgs = run.args();
        if let Some(key) = args.read_record {
            assert!(run.view.get(&key).is_some());
        }
        run.core.note_run_fact(ProducerFact::Task(TaskFact {
            task: args.task,
            attempt: Some(AttemptRef {
                attempt: args.attempt,
                work: None,
                generation: 1,
            }),
            result: Some(args.result),
        }));
        Ok(entity(
            Name::new("producer.task"),
            args.task,
            run.cx.place,
            "task",
        ))
    });

    let observer_pack = Name::new("observer");
    let observer_card_kind = Name::new("observer.card");
    let scan_verb = Name::new("observer.scan");
    let make_card = Name::new("observer.make_card");
    let bind_card = Name::new("observer.bind_card");
    let mut observer_decl = declared(observer_pack.clone(), std::slice::from_ref(&scan_verb));
    observer_decl.kinds = vec![KindDecl::new(
        observer_card_kind,
        TABLE_ENTITY,
        Shape::Entity { document: None },
    )];
    observer_decl.verbs.push(writes(&observer_pack, &make_card));
    observer_decl.verbs.push(writes(&observer_pack, &bind_card));
    observer_decl.grant_asked.powers.extend([
        powers::READ_RUN_EVIDENCE,
        powers::READ,
        powers::WORK,
    ]);
    let unpriv_pack = Name::new("unpriv");
    let unpriv_scan = Name::new("unpriv.scan");
    let unpriv_bind = Name::new("unpriv.bind");
    let mut unpriv_decl = declared(unpriv_pack.clone(), std::slice::from_ref(&unpriv_scan));
    unpriv_decl.verbs.push(writes(&unpriv_pack, &unpriv_bind));
    let mut lab = Lab::with_packs(vec![
        producer,
        pack_of(observer_decl, observer),
        pack_of(unpriv_decl, observer),
    ]);
    let emit = |lab: &mut Lab, label: &str, place, read_record| {
        let task = id(&format!("task-{label}"));
        let args = EmitTaskArgs {
            task,
            attempt: id(&format!("att-{label}")),
            result: id(&format!("res-{label}")),
            read_record,
        };
        let (output, receipt) = done(lab.call_at(OWNER, emit_task.clone(), &args, place));
        (task, decode::<RowKey>(&output), receipt.id.0)
    };
    let (task_a, ent_a, rec_a) = emit(&mut lab, "a", place_a, None);
    let (task_b, _, rec_b) = emit(&mut lab, "b", place_b, None);
    let held_key = lab.keep_entity(OWNER, core_memory::KIND_CONTACT, "Owner Secret", place_a);
    let held_body = EntityBody::new(core_memory::KIND_CONTACT, "Owner Secret");
    let held_draft = entity_draft(entity_of(&held_key), place_a, &held_body)
        .with_readers(Some(Readers::named([lab.owner.0])));
    lab.plant(Batch::new().put(held_draft));

    let (task_priv, _, rec_priv) = emit(&mut lab, "priv", place_a, Some(held_key));
    let all_window = RunWindow {
        from: Moment(0),
        to: Moment(u64::MAX),
        after: None,
    };

    // 2. Pack without gate.read_run_evidence is refused pack.no_receipt_read on both calls.
    let err_scan = refused(lab.call_at(OWNER, unpriv_scan, &all_window, place_a));
    assert_eq!(err_scan.word, core_pack_api::words::NO_RECEIPT_READ);
    let err_bind = refused(lab.call_at(
        OWNER,
        unpriv_bind,
        &(ent_a.clone(), vec![EvidenceRef::new(id("fake"))]),
        place_a,
    ));
    assert_eq!(err_bind.word, core_pack_api::words::NO_RECEIPT_READ);

    // 3. Owner sees all three receipt-grouped task facts across place_a, place_b, and Private row.
    let scan = |lab: &mut Lab, who: Option<&Device>| {
        decode::<RunPage>(&done(lab.call_at(who, scan_verb.clone(), &all_window, place_a)).0)
    };
    let owner = scan(&mut lab, OWNER);
    let item = owner.items.iter().find(|it| it.receipt == rec_a).unwrap();
    assert_eq!(item.attempt.map(|a| a.attempt), Some(id("att-a")));
    assert!(
        item.facts
            .iter()
            .any(|f| matches!(f, RunFact::Call(c) if c.verb == emit_task))
    );
    assert!(!item.evidence_refs.is_empty());

    let bob = lab.let_in("Bob", &[]);
    lab.give_at(
        bob.holder(),
        &[scan_verb.clone(), powers::READ, powers::READ_RUN_EVIDENCE],
        place_a,
    );
    let bob_page = scan(&mut lab, Some(&bob));
    for (receipt, task, visible) in [
        (rec_a, task_a, true),
        (rec_b, task_b, false),
        (rec_priv, task_priv, false),
    ] {
        assert!(
            owner
                .items
                .iter()
                .any(|it| it.receipt == receipt && it.task == Some(task))
        );
        let observed = bob_page.items.iter().find(|it| it.receipt == receipt);
        assert_eq!(observed.map(|it| it.task), visible.then_some(Some(task)));
    }

    let carol = lab.let_in("Carol", &[scan_verb.clone(), powers::READ]);
    let err_carol = refused(lab.call_at(&carol, scan_verb.clone(), &all_window, place_a));
    assert_eq!(err_carol.word, core_pack_api::words::NO_RECEIPT_READ);

    // 5. bind_run_source binds derived anchor to the opaque evidence refs so erasing ent_a
    //    cascades erase directly to anchor.
    let (anchor_raw, _) = done(lab.call_at(OWNER, make_card, &id("card-1"), place_a));
    let anchor: RowKey = decode(&anchor_raw);
    done(lab.call_at(
        OWNER,
        bind_card,
        &(anchor.clone(), item.evidence_refs.clone()),
        place_a,
    ));
    assert!(lab.rows().get(&ent_a).is_some());
    assert!(lab.rows().get(&anchor).is_some());

    let (erase_held, erase_rec) = held(lab.call_at(OWNER, ERASE, &ent_a, place_a));
    done(lab.answer(OWNER, erase_held, Reply::ApproveOnce));
    let erase_report = lab.tick();
    assert!(
        erase_report
            .receipts
            .iter()
            .any(|r| r.call == erase_rec.call && r.end == ReceiptEnd::Applied),
        "erase must commit: {:?}",
        erase_report.receipts
    );

    assert!(
        lab.rows().get(&ent_a).is_none(),
        "backing source entity must be erased"
    );
    assert!(
        lab.rows().get(&anchor).is_none(),
        "bind_run_source must cascade erase from backing source to anchor"
    );

    // Erased backing source also drops the dependent receipt from subsequent run_evidence reads.
    let after_erase = scan(&mut lab, OWNER);
    assert!(
        after_erase.items.iter().all(|it| it.receipt != rec_a),
        "erased receipt must leave run_evidence"
    );
}

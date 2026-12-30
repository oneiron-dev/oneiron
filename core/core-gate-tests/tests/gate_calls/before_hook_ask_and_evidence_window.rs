//! Integration tests for `Phase::Before` `HookOutcome::Ask` (C-01), `Phase::After`
//! `HookOutcome::Propose` (C-13), and `CoreCalls::run_evidence` / `CoreCalls::bind_run_source`
//! (C-02).

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::Reply;
use core_decls::grant::{GrantKind, Reach, powers};
use core_gate::call::{read_held, read_hook_asks, read_measurement};
use core_gate::core_body::part_a::memory::ERASE;
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::types::ReceiptEnd;
use core_grant::fold::Give;
use core_pack_api::run_evidence::{
    AttemptRef, EvidenceRef, ProducerFact, RunFact, RunPage, RunWindow, TaskFact,
};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, HookAt, HookDecl, HookOutcome,
    HookPoint, OutcomeKind, Pin, VerbPattern, VerbSelector,
};
use core_rows::memory::{EntityBody, TABLE_ENTITY, entity_draft};
use core_rows::readers::Readers;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use laboratory::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

fn hook_decl(name: &str, at: HookAt, outcomes: &[OutcomeKind]) -> HookDecl {
    HookDecl {
        name: Name::parse(name).expect("valid hook name"),
        at,
        actors: Vec::new(),
        priority: 0,
        outcomes: outcomes.to_vec(),
    }
}

fn on_verb(verb: Name) -> VerbSelector {
    VerbSelector {
        verbs: vec![VerbPattern::Exact(verb)],
        keys: Vec::new(),
    }
}

// =========================================================================
// Test 1 (C-01): Phase::Before HookOutcome::Ask
// =========================================================================

struct LedgerBody {
    pin: Pin,
    runs: Arc<AtomicUsize>,
}

impl CompiledBody for LedgerBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = decode(input);
        let tag: String = decode(&frame.args);
        if verb.as_str() == "ledger.post" {
            self.runs.fetch_add(1, Ordering::SeqCst);
            let kind = Name::new("ledger.entry");
            let key = RowKey::new(kind.clone(), tag.as_bytes().to_vec());
            return Ok(Answer {
                output: encode(&tag),
                batch: Batch::new().put(Draft::of(key, kind, cx.place, &tag)),
                ..Answer::default()
            });
        }
        Err(Refusal::new(Name::new("ledger.unknown"), "unknown verb"))
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Continue])
    }
}

struct AskHookBody {
    pin: Pin,
    hook_runs: Arc<AtomicUsize>,
    question: String,
}

impl CompiledBody for AskHookBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        _verb: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Err(Refusal::new(Name::new("warden.no_verbs"), "no verbs"))
    }

    fn hook(
        &self,
        hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        if hook.as_str() == "warden.ask_gate" && point.verb.as_str() == "ledger.post" {
            self.hook_runs.fetch_add(1, Ordering::SeqCst);
            return Ok(vec![HookOutcome::Ask {
                question: self.question.clone(),
            }]);
        }
        Ok(vec![HookOutcome::Continue])
    }
}

#[test]
fn before_hook_ask_holds_act_and_resumes_on_owner_approval() {
    let ledger_pack = Name::new("ledger");
    let ledger_entry = Name::new("ledger.entry");
    let ledger_post = Name::new("ledger.post");
    let mut ledger_decl = declared(ledger_pack.clone(), &[]);
    ledger_decl.kinds = vec![table(&ledger_entry)];
    ledger_decl.verbs = vec![writes(&ledger_pack, &ledger_post)];
    let body_runs = Arc::new(AtomicUsize::new(0));
    let ledger = Pack(
        ledger_decl.clone(),
        Arc::new(LedgerBody {
            pin: ledger_decl.pin(),
            runs: body_runs.clone(),
        }),
    );

    let warden_pack = Name::new("warden");
    let mut warden_decl = declared(warden_pack, &[]);
    warden_decl.grant_asked.powers.insert(ledger_post.clone());
    warden_decl.hooks = vec![hook_decl(
        "warden.ask_gate",
        HookAt::Before(on_verb(ledger_post.clone())),
        &[OutcomeKind::Continue, OutcomeKind::Ask],
    )];
    let hook_runs = Arc::new(AtomicUsize::new(0));
    let question = "Approve posting this entry to the ledger?".to_string();
    let warden = Pack(
        warden_decl.clone(),
        Arc::new(AskHookBody {
            pin: warden_decl.pin(),
            hook_runs: hook_runs.clone(),
            question: question.clone(),
        }),
    );

    let mut lab = Lab::with_packs(vec![ledger, warden]);
    let place = world("ledger-world");
    let bob = lab.let_in("Bob", &[ledger_post.clone(), powers::READ]);
    lab.asks_first(bob.person, false);

    // 1. Bob's call is parked by the before-hook's Ask with its question context attached.
    let approved_tag = "approved-item".to_string();
    let approved_key = RowKey::new(ledger_entry.clone(), approved_tag.as_bytes().to_vec());
    let (held_ok, rec_held) = held(lab.call_at(&bob, ledger_post.clone(), &approved_tag, place));
    assert_eq!(
        body_runs.load(Ordering::SeqCst),
        0,
        "body must not run while held"
    );
    assert_eq!(
        hook_runs.load(Ordering::SeqCst),
        1,
        "before-hook runs once before hold"
    );
    assert!(
        lab.rows().get(&approved_key).is_none(),
        "no write before approval"
    );

    let (held_row, _) = read_held(&lab.rows(), &held_ok).expect("held act stored");
    let open_asks = lab.asks(OWNER);
    assert!(
        open_asks
            .iter()
            .any(|a| a.ask == held_row.ask && a.verb == Some(ledger_post.clone())),
        "Owner must see the open Check-in ask: {open_asks:?}"
    );
    let hook_asks = read_hook_asks(&lab.rows(), &held_ok);
    assert_eq!(hook_asks.len(), 1);
    assert_eq!(hook_asks[0].hook, Name::new("warden.ask_gate"));
    assert_eq!(hook_asks[0].question, question);
    let held_measured =
        read_measurement(&lab.rows(), &rec_held.call).expect("measurement carries hook ask note");
    assert!(
        held_measured
            .hooks
            .iter()
            .any(|n| n.hook == Name::new("warden.ask_gate") && n.note == question),
        "measurement notes should carry hook question: {held_measured:?}"
    );

    // 2. Owner approves -> resumes and commits ONCE without re-asking the before-hook.
    done(lab.answer(OWNER, held_ok, Reply::ApproveOnce));
    let report = lab.tick();
    assert!(
        report.refused.is_empty(),
        "resume must not refuse: {:?}",
        report.refused
    );
    assert!(
        report
            .receipts
            .iter()
            .any(|r| r.call == rec_held.call && r.end == ReceiptEnd::Applied),
        "resumed act must commit as Applied: {:?}",
        report.receipts
    );
    assert_eq!(
        body_runs.load(Ordering::SeqCst),
        1,
        "verb body must commit once"
    );
    assert_eq!(
        hook_runs.load(Ordering::SeqCst),
        1,
        "before-hook must NOT re-run or re-ask on resume"
    );
    assert_eq!(
        lab.rows()
            .get(&approved_key)
            .and_then(|row| row.read::<String>()),
        Some(approved_tag),
        "approved write must land"
    );
    assert!(read_held(&lab.rows(), &held_ok).is_none());
    assert!(read_hook_asks(&lab.rows(), &held_ok).is_empty());
    let second_resume = refused(lab.resume(held_ok));
    assert_eq!(second_resume.word, core_gate::words::HELD_ACT_GONE);
    assert_eq!(body_runs.load(Ordering::SeqCst), 1);

    // 3. Owner denial -> aborts cleanly with zero writes applied.
    let denied_tag = "denied-item".to_string();
    let denied_key = RowKey::new(ledger_entry.clone(), denied_tag.as_bytes().to_vec());
    let (held_deny, rec_deny) = held(lab.call_at(&bob, ledger_post.clone(), &denied_tag, place));
    assert_eq!(body_runs.load(Ordering::SeqCst), 1);
    assert_eq!(hook_runs.load(Ordering::SeqCst), 2);
    done(lab.answer(OWNER, held_deny, Reply::Deny));
    let deny_report = lab.tick();
    assert!(
        deny_report
            .receipts
            .iter()
            .any(|r| r.call == rec_deny.call && r.end == ReceiptEnd::Dropped),
        "denied act must drop cleanly: {:?}",
        deny_report.receipts
    );
    assert_eq!(
        body_runs.load(Ordering::SeqCst),
        1,
        "verb body must never run on denial"
    );
    assert!(
        lab.rows().get(&denied_key).is_none(),
        "denied act must apply zero writes"
    );
    assert!(read_held(&lab.rows(), &held_deny).is_none());
    assert!(read_hook_asks(&lab.rows(), &held_deny).is_empty());

    // 4. Owner calling directly also parks cleanly and approves via OwnProof without CK-2 conflict.
    let owner_tag = "owner-item".to_string();
    let owner_key = RowKey::new(ledger_entry, owner_tag.as_bytes().to_vec());
    let (held_own, rec_own) = held(lab.call_at(OWNER, ledger_post, &owner_tag, place));
    done(lab.answer(OWNER, held_own, Reply::ApproveOnce));
    let own_report = lab.tick();
    assert!(own_report.refused.is_empty(), "{:?}", own_report.refused);
    assert!(
        own_report
            .receipts
            .iter()
            .any(|r| r.call == rec_own.call && r.end == ReceiptEnd::Applied)
    );
    assert_eq!(body_runs.load(Ordering::SeqCst), 2);
    assert_eq!(
        lab.rows()
            .get(&owner_key)
            .and_then(|row| row.read::<String>()),
        Some(owner_tag)
    );
}

// =========================================================================
// Test 2 (C-13): Phase::After HookOutcome::Propose
// =========================================================================

struct VaultDocBody(Pin);

impl CompiledBody for VaultDocBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = decode(input);
        let tag: String = decode(&frame.args);
        if verb.as_str() == "vault_doc.write" {
            let kind = Name::new("vault_doc.row");
            let key = RowKey::new(kind.clone(), tag.as_bytes().to_vec());
            return Ok(Answer {
                output: encode(&tag),
                batch: Batch::new().put(Draft::of(key, kind, cx.place, &tag)),
                ..Answer::default()
            });
        }
        Err(Refusal::new(Name::new("vault_doc.unknown"), "unknown verb"))
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Continue])
    }
}

struct AuditorBody {
    pin: Pin,
    other_place: Place,
}

impl CompiledBody for AuditorBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        _verb: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Err(Refusal::new(Name::new("auditor.no_verbs"), "no verbs"))
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        _view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        if hook.as_str() != "auditor.after_write" {
            return Ok(vec![HookOutcome::Continue]);
        }
        let frame: ActInput = decode(&point.args);
        let tag: String = decode(&frame.args);
        let own_kind = Name::new("auditor.log");
        let proposed = match tag.as_str() {
            "ok" => {
                let key = RowKey::new(own_kind.clone(), b"ok".to_vec());
                Batch::new().put(Draft::of(
                    key,
                    own_kind,
                    cx.place,
                    &"audited:ok".to_string(),
                ))
            }
            "wrong-kind" => {
                // Unauthorized: targets another pack's kind and table.
                let other_kind = Name::new("vault_doc.row");
                let key = RowKey::new(other_kind.clone(), b"forged".to_vec());
                Batch::new().put(Draft::of(
                    key,
                    other_kind,
                    cx.place,
                    &"forged-write".to_string(),
                ))
            }
            "wrong-place" => {
                // Unauthorized: writes outside the act's judged place reach.
                let key = RowKey::new(own_kind.clone(), b"wrong-place".to_vec());
                Batch::new().put(Draft::of(
                    key,
                    own_kind,
                    self.other_place,
                    &"out-of-reach".to_string(),
                ))
            }
            "secret" => {
                // Unauthorized: carries a secret pattern that SKILL-N4 must block.
                let key = RowKey::new(own_kind.clone(), b"secret".to_vec());
                let leak = format!("AKIA{}", "Q".repeat(16));
                Batch::new().put(Draft::of(key, own_kind, cx.place, &leak))
            }
            _ => return Ok(vec![HookOutcome::Continue]),
        };
        Ok(vec![HookOutcome::Propose(proposed)])
    }
}

struct RogueProposerBody(Pin);

impl CompiledBody for RogueProposerBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        _verb: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Err(Refusal::new(Name::new("rogue.no_verbs"), "no verbs"))
    }

    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        if hook.as_str() == "rogue.after_write" {
            let own_kind = Name::new("rogue.log");
            let key = RowKey::new(own_kind.clone(), b"sneaky".to_vec());
            return Ok(vec![HookOutcome::Propose(Batch::new().put(Draft::of(
                key,
                own_kind,
                cx.place,
                &"unauthorized-pack".to_string(),
            )))]);
        }
        Ok(vec![HookOutcome::Continue])
    }
}

#[test]
fn after_hook_propose_commits_authorized_and_refuses_unauthorized() {
    let place_a = world("propose-world-a");
    let place_b = world("propose-world-b");

    let doc_pack = Name::new("vault_doc");
    let doc_row = Name::new("vault_doc.row");
    let doc_write = Name::new("vault_doc.write");
    let mut doc_decl = declared(doc_pack.clone(), &[]);
    doc_decl.kinds = vec![table(&doc_row)];
    doc_decl.verbs = vec![writes(&doc_pack, &doc_write)];
    let doc = Pack(doc_decl.clone(), Arc::new(VaultDocBody(doc_decl.pin())));

    let auditor_pack = Name::new("auditor");
    let auditor_log = Name::new("auditor.log");
    let mut auditor_decl = declared(auditor_pack, &[]);
    auditor_decl.kinds = vec![table(&auditor_log)];
    auditor_decl.grant_asked.powers.insert(doc_write.clone());
    auditor_decl.hooks = vec![hook_decl(
        "auditor.after_write",
        HookAt::After(on_verb(doc_write.clone())),
        &[OutcomeKind::Continue, OutcomeKind::Propose],
    )];
    let auditor = Pack(
        auditor_decl.clone(),
        Arc::new(AuditorBody {
            pin: auditor_decl.pin(),
            other_place: place_b,
        }),
    );

    // Rogue pack holds NO Grant for vault_doc.write at all.
    let rogue_pack = Name::new("rogue");
    let rogue_log = Name::new("rogue.log");
    let mut rogue_decl = declared(rogue_pack, &[]);
    rogue_decl.kinds = vec![table(&rogue_log)];
    rogue_decl.hooks = vec![hook_decl(
        "rogue.after_write",
        HookAt::After(on_verb(doc_write.clone())),
        &[OutcomeKind::Continue, OutcomeKind::Propose],
    )];
    let rogue = Pack(
        rogue_decl.clone(),
        Arc::new(RogueProposerBody(rogue_decl.pin())),
    );

    let mut lab = Lab::with_packs(vec![doc, auditor, rogue]);

    // 1. Authorized after-hook proposal commits atomically in the act's own commit.
    let (_, rec_ok) = done(lab.call_at(OWNER, doc_write.clone(), &"ok".to_string(), place_a));
    let doc_ok_row = lab
        .rows()
        .get(&RowKey::new(doc_row.clone(), b"ok".to_vec()))
        .expect("outer write committed");
    let aud_ok_row = lab
        .rows()
        .get(&RowKey::new(auditor_log.clone(), b"ok".to_vec()))
        .expect("authorized after-hook proposal must commit");
    assert_eq!(aud_ok_row.read::<String>(), Some("audited:ok".to_string()));
    assert_eq!(
        aud_ok_row.stamp.basis, rec_ok.id.0,
        "after-hook proposal must commit atomically under the same receipt"
    );
    assert_eq!(doc_ok_row.stamp.basis, rec_ok.id.0);
    // Unprivileged rogue pack must never write.
    assert!(
        lab.rows().scan(&rogue_log, b"").is_empty(),
        "pack without owning Grant must not write via after-hook proposal"
    );

    // 2. Unauthorized kind/table ownership: refused/noted, not written; outer act still stands (PK21).
    let (_, rec_kind) =
        done(lab.call_at(OWNER, doc_write.clone(), &"wrong-kind".to_string(), place_a));
    assert!(
        lab.rows()
            .get(&RowKey::new(doc_row.clone(), b"wrong-kind".to_vec()))
            .is_some(),
        "outer act still lands under PK21"
    );
    assert!(
        lab.rows()
            .get(&RowKey::new(doc_row.clone(), b"forged".to_vec()))
            .is_none(),
        "unauthorized cross-pack write must not land"
    );
    let m_kind = read_measurement(&lab.rows(), &rec_kind.call).expect("refusal noted");
    assert!(
        m_kind.hooks.iter().any(|n| {
            n.hook == Name::new("auditor.after_write") && n.note.contains("proposal was not taken")
        }),
        "unauthorized kind proposal must be recorded as a note: {m_kind:?}"
    );

    // 3. Unauthorized place reach: refused/noted, not written.
    let (_, rec_place) = done(lab.call_at(
        OWNER,
        doc_write.clone(),
        &"wrong-place".to_string(),
        place_a,
    ));
    assert!(
        lab.rows()
            .get(&RowKey::new(auditor_log.clone(), b"wrong-place".to_vec()))
            .is_none(),
        "out-of-place after-hook proposal must not land"
    );
    let m_place = read_measurement(&lab.rows(), &rec_place.call).expect("place refusal noted");
    assert!(
        m_place.hooks.iter().any(|n| {
            n.hook == Name::new("auditor.after_write") && n.note.contains("proposal was not taken")
        }),
        "out-of-place proposal must be recorded as a note: {m_place:?}"
    );

    // 4. Secret pattern in proposed row: refused/noted without leaking a byte of the secret.
    let (_, rec_secret) = done(lab.call_at(OWNER, doc_write, &"secret".to_string(), place_a));
    assert!(
        lab.rows()
            .get(&RowKey::new(auditor_log, b"secret".to_vec()))
            .is_none(),
        "secret-bearing proposal must not land"
    );
    let m_secret = read_measurement(&lab.rows(), &rec_secret.call).expect("secret refusal noted");
    assert!(
        m_secret.hooks.iter().any(|n| {
            n.hook == Name::new("auditor.after_write")
                && n.note.contains("proposal was not taken")
                && !n.note.contains("AKIA")
        }),
        "secret refusal must be noted without leaking the secret: {m_secret:?}"
    );
}

// =========================================================================
// Test 3 (C-02): CoreCalls::run_evidence & CoreCalls::bind_run_source
// =========================================================================

#[derive(Clone, Debug, Serialize, Deserialize)]
struct EmitTaskArgs {
    task: Id,
    attempt: Id,
    result: Id,
    read_record: Option<RowKey>,
}

struct ProducerBody(Pin);

impl CompiledBody for ProducerBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = decode(input);
        if verb.as_str() == "producer.emit_task" {
            let args: EmitTaskArgs = decode(&frame.args);
            if let Some(rec_key) = &args.read_record {
                let _ = view.get(rec_key);
            }
            let ent_kind = Name::new("producer.task");
            let ent_key = RowKey::by_id(TABLE_ENTITY, args.task);
            let batch = Batch::new().put(Draft::of(
                ent_key.clone(),
                ent_kind.clone(),
                cx.place,
                &EntityBody::new(ent_kind, "task"),
            ));
            core.note_run_fact(ProducerFact::Task(TaskFact {
                task: args.task,
                attempt: Some(AttemptRef {
                    attempt: args.attempt,
                    work: None,
                    generation: 1,
                }),
                result: Some(args.result),
            }));
            return Ok(Answer {
                output: encode(&ent_key),
                batch,
                ..Answer::default()
            });
        }
        Err(Refusal::new(Name::new("producer.unknown"), "unknown verb"))
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Continue])
    }
}

struct ObserverBody(Pin);

impl CompiledBody for ObserverBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = decode(input);
        match verb.as_str() {
            "observer.scan" => {
                let ask: RunWindow = decode(&frame.args);
                let page = core.run_evidence(&ask)?;
                Ok(says(&page))
            }
            "observer.make_card" => {
                let card_id: Id = decode(&frame.args);
                let kind = Name::new("observer.card");
                let key = RowKey::by_id(TABLE_ENTITY, card_id);
                Ok(Answer {
                    output: encode(&key),
                    batch: Batch::new().put(Draft::of(
                        key,
                        kind.clone(),
                        cx.place,
                        &EntityBody::new(kind, "evidence-card"),
                    )),
                    ..Answer::default()
                })
            }
            "observer.bind_card" => {
                let (anchor, refs): (RowKey, Vec<EvidenceRef>) = decode(&frame.args);
                let batch = core.bind_run_source(&anchor, &refs)?;
                Ok(Answer {
                    output: encode(&true),
                    batch,
                    ..Answer::default()
                })
            }
            _ => Err(Refusal::new(Name::new("observer.unknown"), "unknown verb")),
        }
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Continue])
    }
}

struct UnprivObserverBody(Pin);

impl CompiledBody for UnprivObserverBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        verb: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = decode(input);
        match verb.as_str() {
            "unpriv.scan" => {
                let ask: RunWindow = decode(&frame.args);
                let page = core.run_evidence(&ask)?;
                Ok(says(&page))
            }
            "unpriv.bind" => {
                let (anchor, refs): (RowKey, Vec<EvidenceRef>) = decode(&frame.args);
                let batch = core.bind_run_source(&anchor, &refs)?;
                Ok(Answer {
                    output: encode(&true),
                    batch,
                    ..Answer::default()
                })
            }
            _ => Err(Refusal::new(Name::new("unpriv.unknown"), "unknown verb")),
        }
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Continue])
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
    let producer = Pack(
        producer_decl.clone(),
        Arc::new(ProducerBody(producer_decl.pin())),
    );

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
    let observer = Pack(
        observer_decl.clone(),
        Arc::new(ObserverBody(observer_decl.pin())),
    );

    // Pack lacking gate.read_run_evidence must be refused pack.no_receipt_read.
    let unpriv_pack = Name::new("unpriv");
    let unpriv_scan = Name::new("unpriv.scan");
    let unpriv_bind = Name::new("unpriv.bind");
    let mut unpriv_decl = declared(unpriv_pack.clone(), std::slice::from_ref(&unpriv_scan));
    unpriv_decl.verbs.push(writes(&unpriv_pack, &unpriv_bind));
    let unpriv = Pack(
        unpriv_decl.clone(),
        Arc::new(UnprivObserverBody(unpriv_decl.pin())),
    );

    let mut lab = Lab::with_packs(vec![producer, observer, unpriv]);

    // 1. Produce task evidence at place_a, place_b, and at place_a reading Owner's Private record.
    let task_a = id("task-a");
    let task_b = id("task-b");
    let task_priv = id("task-priv");

    let (ent_a_raw, rec_a) = done(lab.call_at(
        OWNER,
        emit_task.clone(),
        &EmitTaskArgs {
            task: task_a,
            attempt: id("att-a"),
            result: id("res-a"),
            read_record: None,
        },
        place_a,
    ));
    let ent_a: RowKey = decode(&ent_a_raw);

    let (_, rec_b) = done(lab.call_at(
        OWNER,
        emit_task.clone(),
        &EmitTaskArgs {
            task: task_b,
            attempt: id("att-b"),
            result: id("res-b"),
            read_record: None,
        },
        place_b,
    ));

    let held_key = lab.keep_entity(OWNER, core_memory::KIND_CONTACT, "Owner Secret", place_a);
    let held_body = EntityBody::new(core_memory::KIND_CONTACT, "Owner Secret");
    let held_draft = entity_draft(entity_of(&held_key), place_a, &held_body)
        .with_readers(Some(Readers::named([lab.owner.0])));
    lab.plant(Batch::new().put(held_draft));

    let (_, rec_priv) = done(lab.call_at(
        OWNER,
        emit_task,
        &EmitTaskArgs {
            task: task_priv,
            attempt: id("att-priv"),
            result: id("res-priv"),
            read_record: Some(held_key),
        },
        place_a,
    ));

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
    let (owner_page_raw, _) = done(lab.call_at(OWNER, scan_verb.clone(), &all_window, place_a));
    let owner_page: RunPage = decode(&owner_page_raw);
    let item_a = owner_page
        .items
        .iter()
        .find(|it| it.receipt == rec_a.id.0)
        .expect("Owner sees place_a task receipt")
        .clone();
    assert_eq!(item_a.task, Some(task_a));
    assert_eq!(item_a.attempt.map(|a| a.attempt), Some(id("att-a")));
    assert!(
        item_a
            .facts
            .iter()
            .any(|f| matches!(f, RunFact::Call(c) if c.verb == Name::new("producer.emit_task"))),
        "RunItem must include CallFact: {:?}",
        item_a.facts
    );
    assert!(
        !item_a.evidence_refs.is_empty(),
        "RunItem must carry opaque EvidenceRef handles for backing sources"
    );
    assert!(
        owner_page
            .items
            .iter()
            .any(|it| it.receipt == rec_b.id.0 && it.task == Some(task_b)),
        "Owner sees place_b task receipt"
    );
    assert!(
        owner_page
            .items
            .iter()
            .any(|it| it.receipt == rec_priv.id.0 && it.task == Some(task_priv)),
        "Owner sees Owner-held-backed task receipt"
    );

    // 4. Caller sight & narrowing: Bob holds sight + gate.read_run_evidence ONLY at place_a,
    //    so Bob sees place_a public/shared evidence, NEVER place_b and NEVER Owner's Private row.
    let bob = lab.let_in("Bob", &[]);
    let bob_powers = [scan_verb.clone(), powers::READ, powers::READ_RUN_EVIDENCE]
        .into_iter()
        .collect();
    lab.owner(
        GIVE,
        &Give::new(
            bob.holder(),
            None,
            bob_powers,
            Reach::At(place_a),
            GrantKind::Ordinary,
        ),
    );
    let (bob_page_raw, _) = done(lab.call_at(&bob, scan_verb.clone(), &all_window, place_a));
    let bob_page: RunPage = decode(&bob_page_raw);
    assert!(
        bob_page
            .items
            .iter()
            .any(|it| it.receipt == rec_a.id.0 && it.task == Some(task_a)),
        "Bob must see visible place_a task evidence"
    );
    assert!(
        bob_page.items.iter().all(|it| it.receipt != rec_b.id.0),
        "Bob must NOT see place_b evidence outside caller sight"
    );
    assert!(
        bob_page.items.iter().all(|it| it.receipt != rec_priv.id.0),
        "Bob must NOT see evidence backed by Owner-held row"
    );

    // Caller lacking gate.read_run_evidence is refused pack.no_receipt_read.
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
        &(anchor.clone(), item_a.evidence_refs),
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
    let (after_erase_raw, _) = done(lab.call_at(OWNER, scan_verb, &all_window, place_a));
    let after_erase: RunPage = decode(&after_erase_raw);
    assert!(
        after_erase.items.iter().all(|it| it.receipt != rec_a.id.0),
        "erased receipt must leave run_evidence"
    );
}

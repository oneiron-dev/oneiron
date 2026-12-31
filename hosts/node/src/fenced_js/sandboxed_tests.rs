//! A pack delivered as a declaration and a file, with no linked Rust body.

use super::GUEST_TRAPPED;
use core_base::register::Name;
use core_gate::types::CallAnswer;
use core_pack_api::decls::grant::powers;
use core_pack_api::runner::{GuestStep, IMPORT_NOT_NAMED};
use core_pack_api::{ActInput, BodyForm, ContentHash, Declaration, VerbDecl, Version};
use core_vault::log::log_place;
use proofs_host::{Build, Vault, done, large_files::filing, refused};

const READ: Name = Name::new("example.inspect");

fn install_sandboxed(build: Build, pinned: &str, stored: &str) -> Vault {
    let (files, body) = filing();
    let mut vault = Vault::open(build.with_pack(files.clone(), body));
    vault.install(&files);
    vault.file("example.ts", stored.as_bytes(), log_place());
    let mut pack = Declaration::new(Name::new("example"), Version::new(1, 0, 0));
    pack.body = BodyForm::Sandboxed {
        code: ContentHash::of(pinned.as_bytes()),
    };
    pack.verbs.push(VerbDecl::read(
        READ,
        Name::new("example.input"),
        Name::new("example.output"),
    ));
    pack.grant_asked.powers.insert(powers::READ);
    vault.install(&pack);
    vault
}

fn invoke(build: Build, pinned: &str, stored: &str) -> CallAnswer {
    let mut vault = install_sandboxed(build, pinned, stored);
    let frame = ActInput {
        args: br#"{"n":21}"#.to_vec(),
        ..ActInput::default()
    };
    vault.owner_frame(READ, frame, log_place())
}

fn javascript() -> Build {
    Build::default().with_javascript(core_machine::CODE_GUEST_BUDGET_DEFAULT as u64)
}

#[test]
fn a_pinned_typescript_verb_reads_the_vault_through_its_grant() {
    let source = r#"
        interface Listed { name: string; owner: string }
        const rows = await oneiron.call<Listed[]>("pack.list_verbs", null);
        const own = rows.find(row => row.name === verb);
        const { n }: { n: number } = JSON.parse(input);
        finish({ owner: own?.owner, answer: n * 2 });
    "#;
    let (output, _) = done(invoke(javascript(), source, source), &READ);
    let answer: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(answer["owner"], "example");
    assert_eq!(answer["answer"], 42);
}

#[test]
fn another_source_under_the_same_file_name_cannot_supply_a_missing_pin() {
    let answer = invoke(javascript(), "finish('pinned')", "finish('substituted')");
    assert_eq!(refused(answer).word, core_pack::words::FILE_BYTES_MISSING);
}

#[test]
fn a_pack_cannot_borrow_the_owners_ungranted_import() {
    let source = r#"try { await oneiron.call("filing.read", "example.ts"); } catch {} finish(1);"#;
    assert_eq!(
        refused(invoke(javascript(), source, source)).word,
        IMPORT_NOT_NAMED
    );
}

#[test]
fn malformed_source_is_a_refused_call() {
    let source = "const broken: number = ;";
    assert_eq!(
        refused(invoke(javascript(), source, source)).word,
        GUEST_TRAPPED
    );
}

#[test]
fn without_a_runner_an_installed_verb_is_not_here() {
    let source = "finish(1)";
    let answer = invoke(Build::default(), source, source);
    assert_eq!(refused(answer).word, core_gate::words::NOT_AVAILABLE_HERE);
}

#[test]
fn the_js_fence_also_accepts_a_typed_snippet() {
    let mut fuel = core_machine::CODE_GUEST_BUDGET_DEFAULT as u64;
    let fence = proofs_host::javascript::fence(fuel);
    let source = b"const length: number = input.length; finish(length);";
    let mut guest = fence.load(source, b"hello", &mut fuel).unwrap();
    assert!(matches!(guest.step(None, &mut fuel), GuestStep::Done { output } if output == b"5"));
}

#[test]
fn sandboxed_ts_pack_verb_with_top_level_return_runs() {
    let source = r#"
        interface Args { n?: number }
        interface Listed { name: string; owner: string }
        const parsed: Args = JSON.parse(input);
        if (parsed.n === undefined) {
            finish({ early: true });
            return;
        }
        const rows = await oneiron.call<Listed[]>("pack.list_verbs", null);
        const own = rows.find(row => row.name === verb);
        finish({ early: false, owner: own?.owner, answer: parsed.n * 2 });
    "#;
    let mut vault = install_sandboxed(javascript(), source, source);

    let early_frame = ActInput {
        args: br#"{}"#.to_vec(),
        ..ActInput::default()
    };
    let (early_out, _) = done(vault.owner_frame(READ, early_frame, log_place()), &READ);
    let early_answer: serde_json::Value = serde_json::from_slice(&early_out).unwrap();
    assert_eq!(early_answer["early"], true);

    let fallthrough_frame = ActInput {
        args: br#"{"n":21}"#.to_vec(),
        ..ActInput::default()
    };
    let (fallthrough_out, _) = done(
        vault.owner_frame(READ, fallthrough_frame, log_place()),
        &READ,
    );
    let fallthrough_answer: serde_json::Value = serde_json::from_slice(&fallthrough_out).unwrap();
    assert_eq!(fallthrough_answer["early"], false);
    assert_eq!(fallthrough_answer["owner"], "example");
    assert_eq!(fallthrough_answer["answer"], 42);
}

#[test]
fn b8_typescript_verb_hook_skips_verb_and_leaves_receipt() {
    use core_gate::call::read_measurement;
    use core_gate::call::words::SKIPPED_BY_HOOK;
    use core_pack_api::{HookAt, HookDecl, OutcomeKind, VerbPattern, VerbSelector};

    let blocked_verb = Name::new("example.blocked");
    let import_verb = Name::new("example.import_test");

    let target_src = r#"
        const { n }: { n: number } = JSON.parse(input);
        finish({ verb, answer: n * 2 });
    "#;
    let guard_src = r#"
        if (event.phase === "before" && event.verb === "pack.list_verbs") {
            finish({ kind: "skip", reason: "must-never-stop-pack" });
            return;
        }
        if (event.phase === "before" && event.verb === "example.blocked") {
            finish([
                { kind: "add_note", text: "ts-before-blocked:" + hook },
                { kind: "skip", reason: "ts-hook-blocked-verb" },
            ]);
            return;
        }
        if (event.phase === "after" && event.verb === "example.inspect") {
            finish({
                kind: "annotate",
                text: "ts-after-annotated:" + String(event.result?.answer),
            });
            return;
        }
        finish({ kind: "continue" });
    "#;
    let ungranted_src = r#"
        finish({ kind: "add_note", text: "SHOULD-NEVER-RUN-UNGRANTED" });
    "#;
    let importer_src = r#"
        await oneiron.call("pack.list_verbs", null);
        finish({ kind: "continue" });
    "#;

    let (files, body) = filing();
    let mut vault = Vault::open(javascript().with_pack(files.clone(), body));
    vault.install(&files);
    vault.file("example.ts", target_src.as_bytes(), log_place());
    vault.file("guard.ts", guard_src.as_bytes(), log_place());
    vault.file("ungranted.ts", ungranted_src.as_bytes(), log_place());
    vault.file("importer.ts", importer_src.as_bytes(), log_place());

    let mut target_pack = Declaration::new(Name::new("example"), Version::new(1, 0, 0));
    target_pack.body = BodyForm::Sandboxed {
        code: ContentHash::of(target_src.as_bytes()),
    };
    target_pack.verbs = vec![
        VerbDecl::read(READ, Name::new("example.in"), Name::new("example.out")),
        VerbDecl::read(
            blocked_verb.clone(),
            Name::new("example.in"),
            Name::new("example.out"),
        ),
        VerbDecl::read(
            import_verb.clone(),
            Name::new("example.in"),
            Name::new("example.out"),
        ),
    ];
    target_pack.grant_asked.powers.insert(powers::READ);
    vault.install(&target_pack);

    // Hook-only sandboxed TS pack (zero verbs!) with Before Skip/AddNote, After Annotate,
    // and a Before hook targeting pack.list_verbs (which never_stopped must block from stopping).
    let before_hook_name = Name::new("guard_ts.before_verb");
    let after_hook_name = Name::new("guard_ts.after_verb");
    let pack_hook_name = Name::new("guard_ts.try_stop_pack");
    let mut guard_pack = Declaration::new(Name::new("guard_ts"), Version::new(1, 0, 0));
    guard_pack.body = BodyForm::Sandboxed {
        code: ContentHash::of(guard_src.as_bytes()),
    };
    guard_pack
        .grant_asked
        .powers
        .extend([READ, blocked_verb.clone(), powers::READ]);
    guard_pack.hooks = vec![
        HookDecl {
            name: before_hook_name.clone(),
            at: HookAt::Before(VerbSelector {
                verbs: vec![
                    VerbPattern::Exact(READ),
                    VerbPattern::Exact(blocked_verb.clone()),
                ],
                keys: Vec::new(),
            }),
            actors: Vec::new(),
            priority: 10,
            outcomes: vec![
                OutcomeKind::Continue,
                OutcomeKind::Skip,
                OutcomeKind::AddNote,
            ],
        },
        HookDecl {
            name: after_hook_name.clone(),
            at: HookAt::After(VerbSelector {
                verbs: vec![VerbPattern::Exact(READ)],
                keys: Vec::new(),
            }),
            actors: Vec::new(),
            priority: 0,
            outcomes: vec![OutcomeKind::Continue, OutcomeKind::Annotate],
        },
        HookDecl {
            name: pack_hook_name,
            at: HookAt::Before(VerbSelector {
                verbs: vec![VerbPattern::Exact(Name::new("pack.list_verbs"))],
                keys: Vec::new(),
            }),
            actors: Vec::new(),
            priority: 10,
            outcomes: vec![OutcomeKind::Continue, OutcomeKind::Skip],
        },
    ];
    vault.install(&guard_pack);

    // Ungranted hook-only TS pack: holds no Grant for READ, so it must NEVER be invoked.
    let ungranted_hook_name = Name::new("ungranted_ts.watch");
    let mut ungranted_pack = Declaration::new(Name::new("ungranted_ts"), Version::new(1, 0, 0));
    ungranted_pack.body = BodyForm::Sandboxed {
        code: ContentHash::of(ungranted_src.as_bytes()),
    };
    ungranted_pack.hooks = vec![HookDecl {
        name: ungranted_hook_name.clone(),
        at: HookAt::Before(VerbSelector {
            verbs: vec![VerbPattern::Exact(READ)],
            keys: Vec::new(),
        }),
        actors: Vec::new(),
        priority: 5,
        outcomes: vec![OutcomeKind::Continue, OutcomeKind::AddNote],
    }];
    vault.install(&ungranted_pack);

    // Zero-import enforcement pack: a blocking TS hook calling oneiron.call must fail.
    let mut importer_pack = Declaration::new(Name::new("importer_ts"), Version::new(1, 0, 0));
    importer_pack.body = BodyForm::Sandboxed {
        code: ContentHash::of(importer_src.as_bytes()),
    };
    importer_pack
        .grant_asked
        .powers
        .extend([import_verb.clone(), powers::READ]);
    importer_pack.hooks = vec![HookDecl {
        name: Name::new("importer_ts.call_import"),
        at: HookAt::Before(VerbSelector {
            verbs: vec![VerbPattern::Exact(import_verb.clone())],
            keys: Vec::new(),
        }),
        actors: Vec::new(),
        priority: 10,
        outcomes: vec![OutcomeKind::Continue, OutcomeKind::Skip],
    }];
    vault.install(&importer_pack);

    // 1. Before blocking TS hook skips `example.blocked` with receipt + measurement note.
    let skip_ans = vault.owner_frame(
        blocked_verb,
        ActInput {
            args: br#"{"n":7}"#.to_vec(),
            ..ActInput::default()
        },
        log_place(),
    );
    let (skip_refusal, skip_receipt) = match skip_ans {
        CallAnswer::Refused { refusal, receipt } => (refusal, receipt),
        other => panic!("expected SKIPPED_BY_HOOK refusal, got {other:?}"),
    };
    assert_eq!(skip_refusal.word, SKIPPED_BY_HOOK);
    assert!(
        skip_refusal.why.contains("ts-hook-blocked-verb"),
        "expected TS reason in refusal: {}",
        skip_refusal.why
    );
    let skip_receipt = skip_receipt.expect("skipped verb must leave a durable Gate receipt");
    let snap = vault.host().gate().store_snapshot();
    let skip_measured = read_measurement(&snap, &skip_receipt.call)
        .expect("skipped verb must record measurement hook note");
    assert!(
        skip_measured
            .hooks
            .iter()
            .any(|n| n.hook == before_hook_name
                && n.note == "ts-before-blocked:guard_ts.before_verb"),
        "unexpected skip notes: {:?}",
        skip_measured.hooks
    );

    // 2. Allowed verb runs; After TS hook annotates; ungranted TS hook is NOT called.
    let (ok_out, ok_rcpt) = done(
        vault.owner_frame(
            READ,
            ActInput {
                args: br#"{"n":21}"#.to_vec(),
                ..ActInput::default()
            },
            log_place(),
        ),
        &READ,
    );
    let parsed: serde_json::Value = serde_json::from_slice(&ok_out).unwrap();
    assert_eq!(parsed["answer"], 42);
    let snap = vault.host().gate().store_snapshot();
    let ok_measured =
        read_measurement(&snap, &ok_rcpt.call).expect("allowed verb records after-hook annotation");
    assert!(
        ok_measured
            .hooks
            .iter()
            .any(|n| n.hook == after_hook_name && n.note == "ts-after-annotated:42"),
        "missing TS after-hook annotation: {:?}",
        ok_measured.hooks
    );
    assert!(
        ok_measured
            .hooks
            .iter()
            .any(|n| n.hook == ungranted_hook_name && n.note.contains("Grant")),
        "ungranted TS hook must record not_reached note: {:?}",
        ok_measured.hooks
    );
    assert!(
        !ok_measured
            .hooks
            .iter()
            .any(|n| n.note.contains("SHOULD-NEVER-RUN")),
        "ungranted TS hook must never execute"
    );

    // 3. TS hook cannot call oneiron.call (zero imports -> IMPORT_NOT_NAMED).
    let import_ans = vault.owner_frame(
        import_verb,
        ActInput {
            args: br#"{"n":1}"#.to_vec(),
            ..ActInput::default()
        },
        log_place(),
    );
    assert_eq!(refused(import_ans).word, IMPORT_NOT_NAMED);

    // 4. TS hook cannot stop pack.* / grant.* (never_stopped invariant).
    let list_verb = Name::new("pack.list_verbs");
    let _ = done(
        vault.owner_frame(list_verb.clone(), ActInput::default(), log_place()),
        &list_verb,
    );
}

#[test]
fn b8_typescript_hearing_pack_hears_committed_claim_and_leaves_receipt() {
    use base64::Engine as _;
    use core_base::fingerprint::Id;
    use core_base::register::Refusal;
    use core_gate::commit::every_receipt;
    use core_gate::core_body::part_a::memory::{
        PUT_ENTITY, PutEntityInput, STATE_CLAIM, StateClaimInput,
    };
    use core_gate::types::ReceiptEnd;
    use core_pack_api::decls::schedule::JobDecl;
    use core_pack_api::rows::memory::{EntityId, Source as MemorySource, Stake, TABLE_CLAIM};
    use core_pack_api::rows::scope::{Window, level};
    use core_pack_api::rows::store::{RowKey, View};
    use core_pack_api::{
        ActContext, Answer, Callers, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin,
    };
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    let recorder_pack_name = Name::new("recorder");
    let recorder_verb = Name::new("recorder.note");
    let mut recorder_decl = Declaration::new(recorder_pack_name, Version::new(1, 0, 0));
    recorder_decl.body = BodyForm::Compiled;
    recorder_decl.verbs = vec![VerbDecl::read(
        recorder_verb.clone(),
        Name::new("recorder.in"),
        Name::new("recorder.out"),
    )];

    let observed: Arc<Mutex<Vec<serde_json::Value>>> = Arc::new(Mutex::new(Vec::new()));
    struct RecorderBody {
        pin: Pin,
        observed: Arc<Mutex<Vec<serde_json::Value>>>,
    }
    impl CompiledBody for RecorderBody {
        fn pin(&self) -> Pin {
            self.pin.clone()
        }
        fn call(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            input: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let frame: ActInput = postcard::from_bytes(input).expect("recorder frame");
            let val: serde_json::Value =
                serde_json::from_slice(&frame.args).expect("recorder receives JSON");
            self.observed.lock().unwrap().push(val);
            Ok(Answer {
                output: br#"{"ok":true}"#.to_vec(),
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    let hear_verb = Name::new("ear_ts.heard");
    let ear_src = r#"
        interface HeardKey {
            table: string;
            key_hex: string;
            key_b64: string;
        }
        interface HeardChange {
            key: HeardKey;
            kind: string;
            how: string;
        }
        interface HeardChanges {
            changes: HeardChange[];
            more: boolean;
        }
        const heard: HeardChanges = JSON.parse(input);
        const verbs = await oneiron.call<Array<{ name: string }>>("pack.list_verbs", null);
        await oneiron.call("recorder.note", {
            heard,
            saw_verbs: verbs.length > 0,
        });
        finish({ heard_count: heard.changes.length });
    "#;

    let (files, files_body) = filing();
    let recorder_body = RecorderBody {
        pin: recorder_decl.pin(),
        observed: observed.clone(),
    };
    let mut vault = Vault::open(
        javascript()
            .with_pack(files.clone(), files_body)
            .with_pack(recorder_decl.clone(), recorder_body),
    );
    vault.install(&files);
    vault.install(&recorder_decl);
    vault.file("ear.ts", ear_src.as_bytes(), log_place());

    let mut ear_pack = Declaration::new(Name::new("ear_ts"), Version::new(1, 0, 0));
    ear_pack.body = BodyForm::Sandboxed {
        code: ContentHash::of(ear_src.as_bytes()),
    };
    ear_pack.hears = vec![TABLE_CLAIM];
    ear_pack.jobs = vec![JobDecl::hearing(hear_verb.clone()).under_power(powers::WORK)];
    ear_pack.verbs = vec![VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::read(
            hear_verb.clone(),
            Name::new("ear_ts.in"),
            Name::new("ear_ts.out"),
        )
    }];
    ear_pack
        .grant_asked
        .powers
        .extend([powers::WORK, powers::READ, recorder_verb]);
    vault.install(&ear_pack);

    // First tick initializes the pack's durable hearing cursor.
    vault.tick_after(100);

    // Write a real memory.entity + memory.claim at log_place().
    let ent_in = PutEntityInput {
        kind: Name::new("memory.contact"),
        origin: b"b8-hearing-entity".to_vec(),
        label: "Sky".into(),
        fields: BTreeMap::new(),
        level: level::PUBLIC,
        written_from: Vec::new(),
    };
    let ent_frame = ActInput {
        place: Some(log_place()),
        args: postcard::to_allocvec(&ent_in).unwrap(),
        ..ActInput::default()
    };
    let (ent_bytes, _) = done(
        vault.owner_frame(PUT_ENTITY, ent_frame, log_place()),
        &PUT_ENTITY,
    );
    let ent_key: RowKey = postcard::from_bytes(&ent_bytes).expect("entity row key");
    let subject = EntityId(Id::from_stored(&ent_key.key).expect("entity id"));

    let claim_in = StateClaimInput {
        kind: TABLE_CLAIM,
        subject,
        predicate: Name::new("memory.status"),
        value: "clear".into(),
        holds: Window::ALWAYS,
        source: MemorySource::UserStated,
        stake: Stake::Ordinary,
        level: level::PUBLIC,
        written_from: Vec::new(),
        origin: b"b8-hearing-claim".to_vec(),
    };
    let claim_frame = ActInput {
        place: Some(log_place()),
        args: postcard::to_allocvec(&claim_in).unwrap(),
        ..ActInput::default()
    };
    let (claim_bytes, _) = done(
        vault.owner_frame(STATE_CLAIM, claim_frame, log_place()),
        &STATE_CLAIM,
    );
    let claim_key: RowKey = postcard::from_bytes(&claim_bytes).expect("claim row key");

    // Tick the Gate: arms and fires the TS hearing job, advancing its durable cursor.
    let _ = vault.ticks(3);

    let seen = observed.lock().unwrap().clone();
    assert_eq!(seen.len(), 1, "TS hearing pack must run once: {seen:?}");
    assert_eq!(seen[0]["saw_verbs"], true);
    let changes = seen[0]["heard"]["changes"]
        .as_array()
        .expect("changes array");
    assert_eq!(changes.len(), 1, "expected 1 heard claim change: {seen:?}");
    assert_eq!(changes[0]["kind"], "memory.claim");
    assert_eq!(changes[0]["how"], "written");
    assert_eq!(changes[0]["key"]["table"], "memory.claim");
    assert_eq!(
        changes[0]["key"]["key_hex"],
        core_base::hex::encode(&claim_key.key)
    );
    assert_eq!(
        changes[0]["key"]["key_b64"],
        base64::engine::general_purpose::STANDARD.encode(&claim_key.key)
    );
    assert_eq!(seen[0]["heard"]["more"], false);

    let ear_holder = core_pack_api::decls::grant::pack_holder(&Name::new("ear_ts"));
    let snap = vault.host().gate().store_snapshot();
    let all_hearing_receipts: Vec<_> = every_receipt(&snap)
        .into_iter()
        .filter(|r| r.verb == hear_verb && r.end == ReceiptEnd::Applied)
        .collect();
    let exec_receipts: Vec<_> = all_hearing_receipts
        .iter()
        .filter(|r| r.actor == ear_holder)
        .collect();
    assert_eq!(
        exec_receipts.len(),
        1,
        "durable applied Gate receipt expected for hearing verb execution"
    );
    let receipt_count_before = all_hearing_receipts.len();

    // Subsequent ticks must NOT re-fire on the same committed claim (cursor advanced).
    let _ = vault.ticks(3);
    assert_eq!(
        observed.lock().unwrap().len(),
        1,
        "hearing pack must not re-fire after cursor advance"
    );
    let snap_after = vault.host().gate().store_snapshot();
    let all_hearing_receipts_after: Vec<_> = every_receipt(&snap_after)
        .into_iter()
        .filter(|r| r.verb == hear_verb && r.end == ReceiptEnd::Applied)
        .collect();
    assert_eq!(
        all_hearing_receipts_after.len(),
        receipt_count_before,
        "no new hearing receipts should be written on subsequent ticks"
    );
}

#[test]
fn b8_typescript_host_moments_session_open_close_compact_and_wake_fire() {
    use core_gate::commit::read_receipt;
    use core_gate::{HostMomentReq, host_moment_verb};
    use core_pack_api::decls::grant::Holder;
    use core_pack_api::{HookAt, HookDecl, HostMoment, OutcomeKind, Phase};

    let moment_src = r#"
        if (event.verb === "host.session.open") {
            finish({ kind: "add_note", text: "ts-open:" + String(event.args?.session) });
            return;
        }
        if (event.verb === "host.session.close") {
            finish({ kind: "annotate", text: "ts-close:" + String(event.args?.session) });
            return;
        }
        if (event.verb === "host.compact") {
            finish({ kind: "add_note", text: "ts-compact:" + event.phase });
            return;
        }
        if (event.verb === "host.wake" && event.phase === "before") {
            if (event.args?.block === true) {
                finish([
                    { kind: "add_note", text: "ts-wake-blocking" },
                    { kind: "skip", reason: "ts-wake-denied" },
                ]);
                return;
            }
            finish({ kind: "add_note", text: "ts-wake-allowed" });
            return;
        }
        finish({ kind: "continue" });
    "#;

    let (files, files_body) = filing();
    let mut vault = Vault::open(javascript().with_pack(files.clone(), files_body));
    vault.install(&files);
    vault.file("moments.ts", moment_src.as_bytes(), log_place());

    let mut pack = Declaration::new(Name::new("moments_ts"), Version::new(1, 0, 0));
    pack.body = BodyForm::Sandboxed {
        code: ContentHash::of(moment_src.as_bytes()),
    };
    pack.grant_asked.powers.insert(powers::READ);
    pack.hooks = vec![
        HookDecl {
            name: Name::new("moments_ts.session_open"),
            at: HookAt::Host {
                moment: HostMoment::SessionOpen,
                phase: Phase::After,
            },
            actors: Vec::new(),
            priority: 0,
            outcomes: vec![OutcomeKind::Continue, OutcomeKind::AddNote],
        },
        HookDecl {
            name: Name::new("moments_ts.session_close"),
            at: HookAt::Host {
                moment: HostMoment::SessionClose,
                phase: Phase::After,
            },
            actors: Vec::new(),
            priority: 0,
            outcomes: vec![OutcomeKind::Continue, OutcomeKind::Annotate],
        },
        HookDecl {
            name: Name::new("moments_ts.compact_before"),
            at: HookAt::Host {
                moment: HostMoment::Compact,
                phase: Phase::Before,
            },
            actors: Vec::new(),
            priority: 0,
            outcomes: vec![OutcomeKind::Continue, OutcomeKind::AddNote],
        },
        HookDecl {
            name: Name::new("moments_ts.compact_after"),
            at: HookAt::Host {
                moment: HostMoment::Compact,
                phase: Phase::After,
            },
            actors: Vec::new(),
            priority: 0,
            outcomes: vec![OutcomeKind::Continue, OutcomeKind::AddNote],
        },
        HookDecl {
            name: Name::new("moments_ts.wake_before"),
            at: HookAt::Host {
                moment: HostMoment::Wake,
                phase: Phase::Before,
            },
            actors: Vec::new(),
            priority: 0,
            outcomes: vec![
                OutcomeKind::Continue,
                OutcomeKind::Skip,
                OutcomeKind::AddNote,
            ],
        },
    ];
    vault.install(&pack);

    let owner = Holder::person(vault.owner_person());
    let fire = |vault: &mut Vault, moment, phase, tag: &[u8], args: &[u8]| {
        vault
            .host()
            .fire_host_moment(HostMomentReq {
                moment,
                phase,
                place: log_place(),
                actor: owner,
                for_whom: owner,
                call_tag: tag.to_vec(),
                args: args.to_vec(),
                result: None,
            })
            .expect("host moment succeeds")
    };

    let open = fire(
        &mut vault,
        HostMoment::SessionOpen,
        Phase::After,
        b"ts-open",
        br#"{"session":"sess-42"}"#,
    );
    assert!(open.notes.iter().any(|n| n.note == "ts-open:sess-42"));
    let open_rcpt = read_receipt(
        &vault.host().gate().store_snapshot(),
        &open.receipt.unwrap(),
    )
    .expect("SessionOpen receipt stored");
    assert_eq!(open_rcpt.verb, host_moment_verb(HostMoment::SessionOpen));

    let close = fire(
        &mut vault,
        HostMoment::SessionClose,
        Phase::After,
        b"ts-close",
        br#"{"session":"sess-42"}"#,
    );
    assert!(close.notes.iter().any(|n| n.note == "ts-close:sess-42"));
    let close_rcpt = read_receipt(
        &vault.host().gate().store_snapshot(),
        &close.receipt.unwrap(),
    )
    .expect("SessionClose receipt stored");
    assert_eq!(close_rcpt.verb, host_moment_verb(HostMoment::SessionClose));

    let compact_b = fire(
        &mut vault,
        HostMoment::Compact,
        Phase::Before,
        b"ts-compact-b",
        b"{}",
    );
    assert_eq!(compact_b.skipped, None);
    assert!(
        compact_b
            .notes
            .iter()
            .any(|n| n.note == "ts-compact:before")
    );
    let compact_a = fire(
        &mut vault,
        HostMoment::Compact,
        Phase::After,
        b"ts-compact-a",
        b"{}",
    );
    assert!(compact_a.notes.iter().any(|n| n.note == "ts-compact:after"));
    let compact_rcpt = read_receipt(
        &vault.host().gate().store_snapshot(),
        &compact_a.receipt.unwrap(),
    )
    .expect("Compact receipt stored");
    assert_eq!(compact_rcpt.verb, host_moment_verb(HostMoment::Compact));

    let wake = fire(
        &mut vault,
        HostMoment::Wake,
        Phase::Before,
        b"ts-wake",
        br#"{"block":true}"#,
    );
    assert_eq!(wake.skipped.as_deref(), Some("ts-wake-denied"));
    assert!(wake.notes.iter().any(|n| n.note == "ts-wake-blocking"));
    let wake_rcpt = read_receipt(
        &vault.host().gate().store_snapshot(),
        &wake.receipt.unwrap(),
    )
    .expect("Wake receipt stored");
    assert_eq!(wake_rcpt.verb, host_moment_verb(HostMoment::Wake));
}

#[test]
fn b8_ts_verb_hook_reads_decoded_args_and_rewrites_act_input() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use core_gate::call::read_measurement;
    use core_pack_api::rows::scope::{Axis, Place};
    use core_pack_api::{HookAt, HookDecl, OutcomeKind, PlaceFrom, VerbPattern, VerbSelector};
    use serde_json::{Value, json};

    let verb_src = r#"finish({ answer: JSON.parse(input).n * 2 });"#;
    let hook_src = r#"
        const { args, args_b64, result, place } = event;
        const text = JSON.stringify({ args, args_b64, result });
        if (event.phase === "before") {
            const change = args === null
                ? { args_b64: "eyJuIjoyMX0=" } // {"n":21}
                : { args: { n: args.n + 1 } };
            finish([
                { kind: "add_note", text },
                { kind: "rewrite", ...change, place: { ...place, facet: "Whole" } },
            ]);
            return;
        }
        finish({ kind: "annotate", text });
    "#;
    let (files, body) = filing();
    let mut vault = Vault::open(javascript().with_pack(files.clone(), body));
    vault.install(&files);
    vault.file("example.ts", verb_src.as_bytes(), log_place());
    vault.file("change.ts", hook_src.as_bytes(), log_place());

    let mut target = Declaration::new(Name::new("example"), Version::new(1, 0, 0));
    target.body = BodyForm::Sandboxed {
        code: ContentHash::of(verb_src.as_bytes()),
    };
    target.verbs.push(VerbDecl {
        place: PlaceFrom::Input,
        ..VerbDecl::read(READ, Name::new("example.in"), Name::new("example.out"))
    });
    vault.install(&target);

    let mut change = Declaration::new(Name::new("change"), Version::new(1, 0, 0));
    change.body = BodyForm::Sandboxed {
        code: ContentHash::of(hook_src.as_bytes()),
    };
    change.grant_asked.powers.insert(READ);
    let selector = VerbSelector {
        verbs: vec![VerbPattern::Exact(READ)],
        keys: Vec::new(),
    };
    change.hooks = vec![
        HookDecl {
            name: Name::new("change.before"),
            at: HookAt::Before(selector.clone()),
            actors: Vec::new(),
            priority: 0,
            outcomes: vec![OutcomeKind::AddNote, OutcomeKind::Rewrite],
        },
        HookDecl {
            name: Name::new("change.after"),
            at: HookAt::After(selector),
            actors: Vec::new(),
            priority: 0,
            outcomes: vec![OutcomeKind::Annotate],
        },
    ];
    vault.install(&change);

    let place = Place {
        facet: Axis::One(proofs_host::models::id("one facet")),
        ..log_place()
    };
    for (args, original, n) in [
        (br#"{"n":7}"#.as_slice(), json!({"n": 7}), 8),
        (b"\xff\x00".as_slice(), Value::Null, 21),
    ] {
        let frame = ActInput {
            place: Some(place),
            args: args.to_vec(),
            ..ActInput::default()
        };
        let (output, receipt) = done(vault.owner_frame(READ, frame, log_place()), &READ);
        assert_eq!(
            receipt.place, place,
            "the hook cannot widen the act's place"
        );
        let result: Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(result["answer"], n * 2);
        let snap = vault.host().gate().store_snapshot();
        let notes = read_measurement(&snap, &receipt.call).unwrap().hooks;
        let observed = |hook: &str| {
            let note = notes
                .iter()
                .find(|note| note.hook.as_str() == hook)
                .unwrap();
            serde_json::from_str::<Value>(&note.note).unwrap()
        };
        let before = observed("change.before");
        assert_eq!(before["args"], original);
        assert_eq!(before["args_b64"], STANDARD.encode(args));
        let after = observed("change.after");
        let rewritten = json!({"n": n});
        assert_eq!(after["args"], rewritten);
        assert_eq!(after["args_b64"], STANDARD.encode(rewritten.to_string()));
        assert_eq!(after["result"], result);
    }
}

#[test]
fn b8_ts_budget_hit_hook_fires_only_on_first_hit_with_json_args() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use core_gate::call::Measurement;
    use core_gate::kinds::TABLE_MEASUREMENT;
    use core_pack_api::body::BudgetHit;
    use core_pack_api::decls::checkin::classes;
    use core_pack_api::decls::setting::{Loss, Value};
    use core_pack_api::rows::store::View;
    use core_pack_api::{
        EffectDecl, HookAt, HookDecl, HostMoment, MoneyOut, OutcomeKind, PayerLine, Phase, Quote,
        Undo,
    };
    use proofs_host::{Unit, UnitClass};

    const BUY: Name = Name::new("charge.buy");
    const HIT: Name = Name::new("charge.hit");
    const UNIT: Name = Name::new("charge.cents");
    const EFFECT: Name = Name::new("charge.consume");
    const FORM: Name = Name::new("charge.payload");
    let source = r#"
        if (typeof verb !== "undefined") {
            finish(null);
            return;
        }
        finish({ kind: "add_note", text: JSON.stringify({
            args: event.args, args_b64: event.args_b64,
        }) });
    "#;
    let (files, body) = filing();
    let mut vault = Vault::open(javascript().with_pack(files.clone(), body));
    vault.install(&files);
    vault.file("charge.ts", source.as_bytes(), log_place());
    let mut pack = Declaration::new(Name::new("charge"), Version::new(1, 0, 0));
    pack.body = BodyForm::Sandboxed {
        code: ContentHash::of(source.as_bytes()),
    };
    pack.effects.push(EffectDecl {
        name: EFFECT,
        guarded: false,
    });
    let mut buy = VerbDecl::write(
        BUY,
        FORM,
        FORM,
        classes::REVERSIBLE_WORK,
        Undo::ByVerb { verb: BUY },
        &[EFFECT],
    );
    buy.losses = vec![Loss::MoneyLeaving];
    buy.money = Some(MoneyOut {
        quote: Quote::Input { unit: UNIT },
        payer: PayerLine::Input,
    });
    pack.verbs.push(buy);
    pack.grant_asked.powers.insert(powers::BILLING);
    pack.hooks.push(HookDecl {
        name: HIT,
        at: HookAt::Host {
            moment: HostMoment::BudgetHit,
            phase: Phase::After,
        },
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::AddNote],
    });
    vault.install(&pack);

    let owner = vault.owner_person();
    let line = vault.open_line_with_cap(owner, Unit::new(UnitClass::Cash, UNIT), log_place(), 100);
    let charge = |vault: &mut Vault, amount| {
        let frame = ActInput {
            payer: Some(line.0),
            amount: Some(amount),
            ..ActInput::default()
        };
        done(vault.owner_frame(BUY, frame, log_place()), &BUY);
        let receipts = vault.ticks(3);
        assert!(
            receipts
                .iter()
                .any(|r| r.verb.as_str() == "gate.budget_observed")
        );
        vault
            .host()
            .gate()
            .store_snapshot()
            .scan(&TABLE_MEASUREMENT, b"")
            .into_iter()
            .flat_map(|(_, row)| row.read::<Measurement>().unwrap().hooks)
            .filter(|note| note.hook == HIT)
            .map(|note| note.note)
            .collect::<Vec<_>>()
    };
    assert!(charge(&mut vault, 40).is_empty());
    let notes = charge(&mut vault, 60);
    assert_eq!(notes.len(), 1, "{notes:?}");
    let event: serde_json::Value = serde_json::from_str(&notes[0]).unwrap();
    let hit = BudgetHit {
        line: line.0.to_stored().to_vec(),
        period: 0,
        held: 60,
        spent: 40,
        cap: 100,
    };
    assert_eq!(event["args"]["line"], core_base::hex::encode(&hit.line));
    assert_eq!(event["args"]["period"], hit.period);
    assert_eq!(event["args"]["held"], hit.held);
    assert_eq!(event["args"]["spent"], hit.spent);
    assert_eq!(event["args"]["cap"], hit.cap);
    assert_eq!(
        event["args_b64"],
        STANDARD.encode(postcard::to_allocvec(&hit).unwrap())
    );

    // Fill the line again in the same period, with a real charge rather than a refused draw.
    vault.put_setting_at(
        core_line::KEY_CAP,
        core_line::cap_place(&line),
        Value::Int(125),
    );
    assert_eq!(charge(&mut vault, 25), notes);
}

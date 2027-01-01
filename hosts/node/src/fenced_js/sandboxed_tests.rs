//! File-pinned TypeScript packs run through the Gate, including hook and hearing dispatch.

use super::GUEST_TRAPPED;
use crate::guest_tests::{call, open, sandbox};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use core_base::register::Name;
use core_gate::call::{HookNote, read_measurement};
use core_gate::types::{CallAnswer, CallId};
use core_pack_api::decls::grant::powers;
use core_pack_api::runner::{GuestStep, IMPORT_NOT_NAMED};
use core_pack_api::{
    ActInput, Declaration, HookAt, HookDecl, HostMoment, OutcomeKind, OutcomeKind::*, Phase,
    VerbDecl, VerbPattern, VerbSelector,
};
use core_vault::log::log_place;
use proofs_host::{Build, Vault, done, refused};
use serde_json::{Value, json};

const READ: Name = Name::new("example.inspect");
const LIST: Name = Name::new("pack.list_verbs");

fn javascript() -> Build {
    Build::default().with_javascript(core_machine::CODE_GUEST_BUDGET_DEFAULT as u64)
}

fn publish(vault: &mut Vault, pack: Declaration, stored: &str) {
    vault.file(&format!("{}.ts", pack.name), stored.as_bytes(), log_place());
    vault.install(&pack);
}

fn read(verb: Name) -> VerbDecl {
    VerbDecl::read(verb, Name::new("example.in"), Name::new("example.out"))
}

fn notes(vault: &mut Vault, call: &CallId) -> Vec<HookNote> {
    read_measurement(&vault.host().gate().store_snapshot(), call)
        .unwrap()
        .hooks
}

fn hook(name: &'static str, at: HookAt, priority: i32, outcomes: Vec<OutcomeKind>) -> HookDecl {
    HookDecl {
        name: Name::new(name),
        at,
        actors: vec![],
        priority,
        outcomes,
    }
}

fn select(verbs: impl IntoIterator<Item = Name>) -> VerbSelector {
    VerbSelector {
        verbs: verbs.into_iter().map(VerbPattern::Exact).collect(),
        keys: vec![],
    }
}

fn example(build: Build, pin: &str, file: &str) -> Vault {
    let mut vault = open(build);
    let mut pack = sandbox("example", pin, [powers::READ]);
    pack.verbs.push(read(READ));
    publish(&mut vault, pack, file);
    vault
}

#[test]
fn a_typed_verb_returns_early_or_reads_the_vault_under_its_grant() {
    let source = r#"
        interface Listed { name: string; owner: string }
        const {n}: {n?: number} = JSON.parse(input);
        if (n === undefined) { finish({early: true}); return; }
        const rows = await oneiron.call<Listed[]>("pack.list_verbs", null);
        finish({owner: rows.find(row => row.name === verb)?.owner, answer: n * 2});
    "#;
    let mut vault = example(javascript(), source, source);
    for (args, expected) in [
        ("{}", json!({"early":true})),
        (r#"{"n":21}"#, json!({"owner":"example","answer":42})),
    ] {
        let (bytes, _) = done(call(&mut vault, READ, args.as_bytes()), &READ);
        assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), expected);
    }
}

#[test]
fn a_file_name_cannot_replace_a_pin_or_confer_imports_or_a_runner() {
    let borrow = r#"try { await oneiron.call("filing.read", "example.ts"); } catch {} finish(1);"#;
    let broken = "const broken: number = ;";
    let run = |build, pin, file| {
        let mut vault = example(build, pin, file);
        refused(call(&mut vault, READ, br#"{"n":21}"#)).word
    };
    assert_eq!(
        run(javascript(), "finish(1)", "finish(2)"),
        core_pack::words::FILE_BYTES_MISSING
    );
    assert_eq!(run(javascript(), borrow, borrow), IMPORT_NOT_NAMED);
    assert_eq!(run(javascript(), broken, broken), GUEST_TRAPPED);
    assert_eq!(
        run(Build::default(), "finish(1)", "finish(1)"),
        core_gate::words::NOT_AVAILABLE_HERE
    );
}

#[test]
fn the_js_fence_also_accepts_a_typed_snippet() {
    let mut fuel = core_machine::CODE_GUEST_BUDGET_DEFAULT as u64;
    let fence = proofs_host::javascript::fence(fuel);
    let source = b"const length: number = input.length; finish(length);";
    let mut guest = fence.load(source, b"hello", &mut fuel).unwrap();
    assert_eq!(
        guest.step(None, &mut fuel),
        GuestStep::Done {
            output: b"5".to_vec()
        }
    );
}

#[test]
fn verb_hooks_leave_receipts_without_gaining_imports_or_stopping_pack_management() {
    use HookAt::{After, Before};
    use core_gate::call::words::SKIPPED_BY_HOOK;

    const BLOCK: Name = Name::new("example.blocked");
    const IMPORT: Name = Name::new("example.import_test");
    let mut vault = open(javascript());
    let source = "const {n}: {n:number} = JSON.parse(input); finish({verb, answer:n*2});";
    let mut target = sandbox("example", source, [powers::READ]);
    target.verbs = [READ, BLOCK, IMPORT].map(read).into();
    publish(&mut vault, target, source);

    let source = r#"
        if (event.verb === "pack.list_verbs") finish({kind:"skip",reason:"must-never-stop-pack"});
        else if (event.phase === "before" && event.verb === "example.blocked") finish([
            {kind:"add_note", text:"blocked:" + hook}, {kind:"skip", reason:"ts-hook-blocked-verb"}
        ]);
        else if (event.phase === "after" && event.verb === "example.inspect")
            finish({kind:"annotate", text:"answer:" + event.result.answer});
        else finish({kind:"continue"});
    "#;
    let mut guard = sandbox("guard_ts", source, [READ, BLOCK, powers::READ]);
    let before = Before(select([READ, BLOCK]));
    guard.hooks = vec![
        hook("guard_ts.before", before, 10, vec![Continue, Skip, AddNote]),
        hook(
            "guard_ts.after",
            After(select([READ])),
            0,
            vec![Continue, Annotate],
        ),
        hook(
            "guard_ts.pack",
            Before(select([LIST])),
            10,
            vec![Continue, Skip],
        ),
    ];
    publish(&mut vault, guard, source);

    let source = r#"finish({ kind: "add_note", text: "ungranted hook executed" });"#;
    let mut ungranted = sandbox("ungranted_ts", source, []);
    let before = Before(select([READ]));
    ungranted.hooks.push(hook(
        "ungranted_ts.watch",
        before,
        5,
        vec![Continue, AddNote],
    ));
    publish(&mut vault, ungranted, source);

    let source = r#"await oneiron.call("pack.list_verbs", null); finish({kind:"continue"});"#;
    let mut importer = sandbox("importer_ts", source, [IMPORT, powers::READ]);
    let before = Before(select([IMPORT]));
    importer
        .hooks
        .push(hook("importer_ts.call", before, 10, vec![Continue, Skip]));
    publish(&mut vault, importer, source);

    let CallAnswer::Refused {
        refusal,
        receipt: Some(skipped),
    } = call(&mut vault, BLOCK, br#"{"n":7}"#)
    else {
        panic!("a skipped call must leave a receipt")
    };
    assert_eq!(refusal.word, SKIPPED_BY_HOOK);
    assert!(refusal.why.contains("ts-hook-blocked-verb"));
    assert!(
        notes(&mut vault, &skipped.call)
            .iter()
            .any(|n| n.hook.as_str() == "guard_ts.before" && n.note == "blocked:guard_ts.before")
    );

    let (out, allowed) = done(call(&mut vault, READ, br#"{"n":21}"#), &READ);
    assert_eq!(serde_json::from_slice::<Value>(&out).unwrap()["answer"], 42);
    let recorded = notes(&mut vault, &allowed.call);
    assert!(
        recorded
            .iter()
            .any(|n| n.hook.as_str() == "guard_ts.after" && n.note == "answer:42")
    );
    assert!(
        recorded
            .iter()
            .any(|n| n.hook.as_str() == "ungranted_ts.watch" && n.note.contains("Grant"))
    );
    assert!(
        !recorded
            .iter()
            .any(|n| n.note.contains("ungranted hook executed"))
    );
    assert_eq!(
        refused(call(&mut vault, IMPORT, br#"{"n":1}"#)).word,
        IMPORT_NOT_NAMED
    );
    done(
        vault.owner_frame(LIST, ActInput::default(), log_place()),
        &LIST,
    );
}

#[test]
fn a_hearing_pack_sees_each_committed_claim_once_under_its_own_grant() {
    use core_base::Id;
    use core_gate::commit::every_receipt;
    use core_gate::core_body::part_a::memory::{
        PUT_ENTITY, PutEntityInput, STATE_CLAIM, StateClaimInput,
    };
    use core_gate::types::ReceiptEnd;
    use core_pack_api::decls::{grant::pack_holder, schedule::JobDecl};
    use core_pack_api::rows::memory::{EntityId, Source, Stake, TABLE_CLAIM};
    use core_pack_api::rows::scope::{Window, level};
    use core_pack_api::rows::store::RowKey;
    use core_pack_api::{Answer, Callers};
    use proofs_host::{large_files::filing, openings::overlaid};

    const RECORD: Name = Name::new("filing.note");
    const HEAR: Name = Name::new("ear_ts.heard");
    let (mut files, body) = filing();
    files.verbs.push(VerbDecl::read(
        RECORD,
        Name::new("filing.in"),
        Name::new("filing.out"),
    ));
    let (send, seen) = std::sync::mpsc::channel::<Value>();
    let body = overlaid(&files, body, move |_, verb, _, _, input, _| {
        if verb != &RECORD {
            return None;
        }
        let frame: ActInput = postcard::from_bytes(input).unwrap();
        send.send(serde_json::from_slice(&frame.args).unwrap())
            .unwrap();
        Some(Ok(Answer {
            output: br#"{"ok":true}"#.to_vec(),
            ..Default::default()
        }))
    });
    let mut vault = Vault::open(javascript().with_pack(files.clone(), body));
    vault.install(&files);

    let source = r#"
        const heard: {changes: unknown[],more:boolean} = JSON.parse(input);
        const verbs = await oneiron.call<Array<{name:string}>>("pack.list_verbs", null);
        await oneiron.call("filing.note", {heard, saw_verbs: verbs.length > 0});
        finish({heard_count: heard.changes.length});
    "#;
    let mut ear = sandbox("ear_ts", source, [powers::WORK, powers::READ, RECORD]);
    ear.hears.push(TABLE_CLAIM);
    ear.jobs
        .push(JobDecl::hearing(HEAR).under_power(powers::WORK));
    ear.verbs.push(VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::read(HEAR, Name::new("ear_ts.in"), Name::new("ear_ts.out"))
    });
    let actor = pack_holder(&ear.name);
    publish(&mut vault, ear, source);
    vault.tick_after(100);

    let entity = PutEntityInput {
        kind: Name::new("memory.contact"),
        origin: b"entity".to_vec(),
        label: "Sky".into(),
        fields: Default::default(),
        level: level::PUBLIC,
        written_from: vec![],
    };
    let subject: RowKey = vault.owner_at(PUT_ENTITY, &entity, log_place());
    let claim = StateClaimInput {
        kind: TABLE_CLAIM,
        subject: EntityId(Id::from_stored(&subject.key).unwrap()),
        predicate: Name::new("memory.status"),
        value: "clear".into(),
        holds: Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::PUBLIC,
        written_from: vec![],
        origin: b"claim".to_vec(),
    };
    let RowKey { key, .. } = vault.owner_at(STATE_CLAIM, &claim, log_place());
    let receipts = |vault: &mut Vault| {
        every_receipt(&vault.host().gate().store_snapshot())
            .into_iter()
            .filter(|r| r.verb == HEAR && r.end == ReceiptEnd::Applied)
            .collect::<Vec<_>>()
    };
    vault.ticks(3);
    let heard = json!({"saw_verbs":true,"heard":{"more":false,"changes":[{
        "how":"written","kind":"memory.claim","key":{"table":"memory.claim",
            "key_hex":core_base::hex::encode(&key),"key_b64":STANDARD.encode(&key)}
    }]}});
    assert_eq!(seen.try_iter().collect::<Vec<_>>(), [heard]);
    let first = receipts(&mut vault);
    assert_eq!(first.iter().filter(|r| r.actor == actor).count(), 1);
    vault.ticks(3);
    assert!(seen.try_recv().is_err());
    assert_eq!(receipts(&mut vault), first);
}

#[test]
fn host_moments_record_their_phase_and_allow_a_wake_veto() {
    use HostMoment::{Compact, SessionClose, SessionOpen, Wake};
    use Phase::{After, Before};
    use core_gate::{HostMomentReq, commit::read_receipt, host_moment_verb};
    use core_pack_api::decls::grant::Holder;

    let source = r#"
        const {verb, phase, args} = event;
        if (verb === "host.session.open") finish({kind:"add_note", text:"open:"+args.session});
        else if (verb === "host.session.close") finish({kind:"annotate", text:"close:"+args.session});
        else if (verb === "host.compact") finish({kind:"add_note", text:"compact:"+phase});
        else if (verb === "host.wake" && phase === "before")
          finish(args.block ? [{kind:"add_note", text:"blocking"}, {kind:"skip", reason:"denied"}]
                            : {kind:"add_note", text:"allowed"});
        else finish({kind:"continue"});
    "#;
    let mut vault = open(javascript());
    let mut pack = sandbox("moments_ts", source, [powers::READ]);
    let add = vec![Continue, AddNote];
    let annotate = vec![Continue, Annotate];
    let veto = vec![Continue, Skip, AddNote];
    for (name, moment, phase, outcomes) in [
        ("moments_ts.open", SessionOpen, After, add.clone()),
        ("moments_ts.close", SessionClose, After, annotate),
        ("moments_ts.before", Compact, Before, add.clone()),
        ("moments_ts.after", Compact, After, add),
        ("moments_ts.wake", Wake, Before, veto),
    ] {
        pack.hooks
            .push(hook(name, HookAt::Host { moment, phase }, 0, outcomes));
    }
    publish(&mut vault, pack, source);

    let owner = Holder::person(vault.owner_person());
    let session = json!({"session":"sess-42"});
    for (moment, phase, input, expected, skipped) in [
        (SessionOpen, After, session.clone(), "open:sess-42", None),
        (SessionClose, After, session, "close:sess-42", None),
        (Compact, Before, json!({}), "compact:before", None),
        (Compact, After, json!({}), "compact:after", None),
        (Wake, Before, json!({"block":false}), "allowed", None),
        (
            Wake,
            Before,
            json!({"block":true}),
            "blocking",
            Some("denied"),
        ),
    ] {
        let request = HostMomentReq {
            moment,
            phase,
            place: log_place(),
            actor: owner,
            for_whom: owner,
            call_tag: expected.as_bytes().to_vec(),
            args: serde_json::to_vec(&input).unwrap(),
            result: None,
        };
        let out = vault.host().fire_host_moment(request).unwrap();
        assert_eq!(out.skipped.as_deref(), skipped);
        assert!(out.notes.iter().any(|n| n.note == expected), "{out:?}");
        let snap = vault.host().gate().store_snapshot();
        let receipt = read_receipt(&snap, &out.receipt.unwrap()).unwrap();
        assert_eq!(receipt.verb, host_moment_verb(moment));
    }
}

#[test]
fn a_hook_rewrites_json_or_binary_input_without_widening_its_place() {
    use core_pack_api::{
        PlaceFrom,
        rows::scope::{Axis, Place},
    };
    let mut vault = open(javascript());
    let source = "finish({answer: JSON.parse(input).n * 2});";
    let mut target = sandbox("example", source, []);
    target.verbs.push(VerbDecl {
        place: PlaceFrom::Input,
        ..read(READ)
    });
    publish(&mut vault, target, source);

    let source = r#"
        const {args, args_b64, result, place} = event;
        const text=JSON.stringify({args,args_b64,result});
        if (event.phase === "before") {
            const change = args === null ? {args_b64:"eyJuIjoyMX0="} : {args:{n:args.n+1}};
            finish([{kind:"add_note",text},
                    {kind:"rewrite",...change,place:{...place,facet:"Whole"}}]);
        } else finish({kind:"annotate",text});
    "#;
    let mut change = sandbox("change", source, [READ]);
    let before = HookAt::Before(select([READ]));
    let after = HookAt::After(select([READ]));
    change.hooks = vec![
        hook("change.before", before, 0, vec![AddNote, Rewrite]),
        hook("change.after", after, 0, vec![Annotate]),
    ];
    publish(&mut vault, change, source);

    let place = Place {
        facet: Axis::One(proofs_host::models::id("one facet")),
        ..log_place()
    };
    for (args, original, n) in [
        (br#"{"n":7}"#.as_slice(), json!({"n":7}), 8),
        (b"\xff\x00", Value::Null, 21),
    ] {
        let frame = ActInput {
            place: Some(place),
            args: args.to_vec(),
            ..Default::default()
        };
        let (output, receipt) = done(vault.owner_frame(READ, frame, log_place()), &READ);
        assert_eq!(receipt.place, place);
        let result: Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(result["answer"], n * 2);
        let all = notes(&mut vault, &receipt.call);
        let observed = |hook: &str| {
            let note = all.iter().find(|note| note.hook.as_str() == hook).unwrap();
            serde_json::from_str::<Value>(&note.note).unwrap()
        };
        let before = observed("change.before");
        assert_eq!(before["args"], original);
        assert_eq!(before["args_b64"], STANDARD.encode(args));
        let after = observed("change.after");
        let rewritten = json!({"n":n});
        assert_eq!(after["args"], rewritten);
        assert_eq!(after["args_b64"], STANDARD.encode(rewritten.to_string()));
        assert_eq!(after["result"], result);
    }
}

#[test]
fn a_budget_hook_fires_only_on_first_hit_with_json_args() {
    use core_gate::call::Measurement;
    use core_gate::kinds::TABLE_MEASUREMENT;
    use core_pack_api::body::BudgetHit;
    use core_pack_api::decls::checkin::classes;
    use core_pack_api::decls::setting::{Loss, Value};
    use core_pack_api::rows::store::View;
    use core_pack_api::{EffectDecl, MoneyOut, PayerLine, Quote, Undo};
    use proofs_host::{Unit, UnitClass};

    const BUY: Name = Name::new("charge.buy");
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
    let mut vault = open(javascript());
    let mut pack = sandbox("charge", source, [powers::BILLING]);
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
    let at = HookAt::Host {
        moment: HostMoment::BudgetHit,
        phase: Phase::After,
    };
    pack.hooks.push(hook("charge.hit", at, 0, vec![AddNote]));
    publish(&mut vault, pack, source);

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
            .filter(|note| note.hook.as_str() == "charge.hit")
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
    assert_eq!(
        event,
        json!({
            "args":{"line":core_base::hex::encode(&hit.line),"period":0,"held":60,"spent":40,"cap":100},
            "args_b64":STANDARD.encode(postcard::to_allocvec(&hit).unwrap())
        })
    );

    // Fill the line again in the same period, with a real charge rather than a refused draw.
    vault.put_setting_at(
        core_line::KEY_CAP,
        core_line::cap_place(&line),
        Value::Int(125),
    );
    assert_eq!(charge(&mut vault, 25), notes);
}

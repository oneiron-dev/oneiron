//! Fold plans must preserve the source positions a seat actually saw.
use crate::seat_window_support;
use core_gate::tick::TickBudget;
use core_memory::lineage_of;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::memory::{EntityBody, TABLE_ENTITY};
use core_pack_api::rows::scope::{Axis, Place, level};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{FormNames, named_by};
use host_node::Host;
use host_node::forms::Forms;
use pack_agent_dispatch::forms::{Advance, Advanced, SeatEnd};
use pack_agent_dispatch::verbs as dispatch_verbs;
use pack_agent_loop::kinds as loop_kinds;
use pack_agent_loop::outside as loop_outside;
use pack_agent_loop::steps::{Half, step_key};
use pack_context_folding::forms::{
    ClosedStepEnd, CompactArgs, CompactAsked, FoldDescription, FoldKind, FoldList, FoldRef,
    FoldedTurn, KeyframeBody, ListArgs, MarkArgs, Marked, Mode, PrefixCutKind, RawItem, StubArgs,
    StubPut, UnfoldArgs, Unfolded, Window, WindowArgs, WindowWithPlan,
};
use pack_context_folding::{keys as fold_keys, kinds as fold_kinds, verbs as fold};
use pack_model_routing::forms::{Role as ModelRole, Season};
use pack_talk::forms::Posted as TalkPosted;
use pack_talk::kept_forms::{message_row_key, turn_row_key};
use pack_tasks::forms::ReviseArgs;
use proofs_host::kit::list;
use proofs_host::program::read;
use seat_window_support::{
    AgentSeat, DoorSession, SCRIPTED_OFFER, SEAT_PACKS, SeatWindowVault, room::Room, scan_table,
    test_id, verified_forms,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::ops::RangeInclusive;

const BRIEF_SENTINEL: &str = "cobalt-compass-brief-8421";
const TASK_TITLE: &str = "Inspect cobalt compass calibration";

fn verify_forms() {
    let declaration = pack_context_folding::declaration();
    assert!(declaration.hears.contains(&loop_kinds::STEP));
    let mut names = FormNames::default();
    pack_context_folding::forms(&mut names);
    names.against(&declaration).unwrap();

    let forms = verified_forms(&[pack_context_folding::PACK]);
    let schema = forms
        .schema(&pack_context_folding::forms::names::WINDOW)
        .unwrap();
    let props = schema["properties"].as_object().unwrap();
    assert!(
        props.contains_key("window") && props.contains_key("plan"),
        "{schema}"
    );
    let board = Forms::walked(&[pack_context_board::forms]);
    for name in named_by(&pack_context_board::declaration()) {
        assert_eq!(forms.schema(&name), board.schema(&name), "{name}");
    }
}

fn install(door: &DoorSession<'_>, place: Place) {
    door.install(SEAT_PACKS);
    door.configure_scripted_model(place);
    let season = Season {
        name: "latest".into(),
        roles: BTreeMap::from(
            [loop_outside::MODEL_ROLE, "compaction"]
                .map(|role| (role.to_owned(), vec![SCRIPTED_OFFER.to_owned()])),
        ),
        replaced: None,
    };
    use pack_model_routing::verbs::{HERE_REPORT, SEASON_PUT};
    door.owner_call_done(SEASON_PUT.as_str(), Some(place), json!(season));
    door.owner_call_done(HERE_REPORT.as_str(), Some(place), Value::Null);
    // Agent holders otherwise wait a full day before Owner approval is possible.
    door.owner_call_done(
        "setting.set",
        None,
        json!({
            "key": "checkin.agent_rung_wait_ms", "place": "Vault",
            "value": SettingValue::Int(60_000)
        }),
    );
}

fn settle(vault: &SeatWindowVault, host: &mut Host, rounds: usize) {
    let idle = |host: &mut Host| {
        let report = host.tick(TickBudget::default());
        let approved = vault.serve(host, |door| door.approve_all_open_asks());
        report.receipts.is_empty() && approved == 0
    };
    for _ in 0..rounds {
        if idle(host) {
            // Recheck beyond the writer's retry delay and the holder wait.
            vault.machine.later(3_600_000);
            if idle(host) {
                break;
            }
        }
    }
}

struct Log {
    place: Place,
    run: Id,
    turns: Vec<RowKey>,
}

impl Log {
    fn owner<T: DeserializeOwned>(
        &self,
        door: &DoorSession<'_>,
        verb: Name,
        args: impl Serialize,
    ) -> T {
        let reply = door.owner_call_done(verb.as_str(), Some(self.place), json!(args));
        read(&reply["output"])
    }

    fn unreadable(&self, door: &DoorSession<'_>, verb: Name, args: impl Serialize) {
        let reply = door.owner_call_raw(verb.as_str(), Some(self.place), json!(args));
        let error = &reply["error"]["data"];
        assert_eq!(error["receipt"]["end"], "Refused", "{verb}: {reply}");
        assert_eq!(error["word"], "fold.input_unreadable", "{verb}: {reply}");
    }

    fn window_args(&self, used: u16) -> WindowArgs {
        WindowArgs {
            run: self.run,
            turns: self.turns.clone(),
            step: self.turns.len() as u64,
            used_tokens: used.into(),
            window_tokens: 1000,
        }
    }

    fn window(&self, door: &DoorSession<'_>, used: u16) -> WindowWithPlan {
        let args = self.window_args(used);
        let reply = door.owner_call_done(fold::WINDOW.as_str(), Some(self.place), json!(args));
        let bytes = hex::decode_vec(reply["output_raw"].as_str().unwrap()).unwrap();
        // Legacy readers still deserialize only the Window prefix.
        let legacy: Window = postcard::from_bytes(&bytes).unwrap();
        let full: WindowWithPlan = postcard::from_bytes(&bytes).unwrap();
        assert_eq!(legacy, full.window);
        assert_eq!(read::<WindowWithPlan>(&reply["output"]), full);
        full
    }

    fn mark(
        &self,
        span: RangeInclusive<u64>,
        kind: Option<FoldKind>,
        note: Option<&str>,
    ) -> MarkArgs {
        MarkArgs {
            run: self.run,
            turns: self.turns.clone(),
            from: *span.start(),
            through: *span.end(),
            kind,
            note: note.map(str::to_owned),
            step: self.turns.len() as u64 - 1,
            fence_generation: None,
        }
    }

    fn stub(
        &self,
        door: &DoorSession<'_>,
        mark: MarkArgs,
        outputs: Vec<FoldedTurn>,
    ) -> (u64, RowKey) {
        let marked: Marked = self.owner(door, fold::MARK, &mark);
        assert_eq!((marked.from, marked.through), (mark.from, mark.through));
        let args = StubArgs {
            run: self.run,
            fold: marked.fold,
            turns: self.turns.clone(),
            outputs,
            fence_generation: None,
        };
        let put: StubPut = self.owner(door, fold::STUB_PUT, args);
        (marked.fold, put.key)
    }

    fn unfold(&self, door: &DoorSession<'_>, fold: u64, step: u64) -> Unfolded {
        let args = UnfoldArgs {
            run: self.run,
            fold,
            step,
            fence_generation: None,
        };
        let u: Unfolded = self.owner(door, fold::UNFOLD, args);
        assert_eq!((u.fold, u.at), (fold, step + 1));
        u
    }

    fn request(&self, note: Option<&str>) -> CompactArgs {
        CompactArgs {
            run: self.run,
            turns: self.turns.clone(),
            note: note.map(str::to_owned),
            fence_generation: None,
        }
    }

    fn compact(&self, door: &DoorSession<'_>, note: Option<&str>) -> CompactAsked {
        self.owner(door, fold::COMPACT, self.request(note))
    }
}

struct Talk {
    place: Place,
    header: RowKey,
    messages: Vec<RowKey>,
}

// Only the first turn in a fresh room can stay PUBLIC without a head or roster read.
fn post(
    door: &DoorSession<'_>,
    world: Place,
    name: &str,
    member: Option<Id>,
    band: u8,
    parts: &[&str],
) -> Talk {
    let place = Place {
        relationship: Axis::One(test_id(name)),
        ..world
    };
    let room = Room::new(door, place).id;
    let writer = pack_holder(&pack_context_folding::PACK).id;
    for who in std::iter::once(writer).chain(member) {
        door.owner_call_done(
            "scope.add_to_room",
            Some(place),
            json!({
                "room": room, "who": who, "history": "Full", "role": null
            }),
        );
    }
    let parts: Vec<_> = parts.iter().map(|text| json!({"text": text})).collect();
    let args = json!({
        "placing": {"room": room, "addressed": []},
        "parts": parts, "end": "Complete", "level": band,
    });
    let reply = door.owner_call_done("talk.turn.post", Some(place), args);
    let posted: TalkPosted = read(&reply["output"]);
    let messages = posted
        .messages
        .iter()
        .map(|msg| message_row_key(room, posted.turn, *msg))
        .collect();
    Talk {
        place,
        header: turn_row_key(room, posted.turn),
        messages,
    }
}

fn tables_holding_bytes(host: &Host, needle: &[u8]) -> Vec<String> {
    let snap = host.gate().store_snapshot();
    let mut found = Vec::new();
    for table in [
        "memory.document",
        "memory.entity",
        "memory.record",
        "memory.turn",
        "memory.message",
        "fold.stub",
        "fold.pending",
        "fold.run_state",
        "loop.step",
        "run.work",
    ] {
        let tname = Name::new(table);
        for (_, row) in snap.scan(&tname, &[]) {
            if row.body.windows(needle.len()).any(|w| w == needle) {
                found.push(format!("{} ({})", table, row.kind));
            }
        }
    }
    found
}

fn issued_steps(
    vault: &SeatWindowVault,
    host: &mut Host,
    holder: &AgentSeat,
    task: Id,
    attempt: Id,
) -> (Log, RowKey) {
    let place = vault.place;
    let cause = vault.wake_task(host, holder, place, task, attempt);
    let run = pack_agent_dispatch::holder_run_id(&holder.person, &place, &attempt);
    let open = |door: &DoorSession<'_>, expected| {
        let name = format!("seat-adv-{expected}");
        let advanced = door.advance_task(holder, place, &cause, expected, &name);
        assert_eq!(advanced.run, run);
    };
    let close = |door: &DoorSession<'_>, expected| {
        let args = Advance {
            cause: cause.clone(),
            expected,
        };
        let name = format!("seat-adv-{expected}");
        let reply = door.approve_and_finish_advance(holder, place, &args, &name);
        assert!(reply.is_done(), "{name}: {reply:?}");
        match reply.decode_output::<Advanced>().seat.end {
            SeatEnd::Parked { after_ms, .. } => after_ms,
            other => panic!("{name}: {other:?}"),
        }
    };
    vault.slot.push_text_reply("```");
    let wait = vault.serve(host, |door| {
        open(door, 0);
        close(door, 1)
    });
    vault.serve(host, |door| {
        door.advance_time_ms(wait);
        open(door, 2);
        let revise = ReviseArgs {
            line: Some(format!("{TASK_TITLE} (revised)")),
            ..ReviseArgs::of(task)
        };
        door.owner_call_done("tasks.revise", Some(place), json!(revise));
        assert_eq!(close(door, 3), 0);
    });
    vault
        .slot
        .push_text_reply("```ts\nconst reading = 42;\n```\nCobalt compass verified.");
    vault.serve(host, |door| {
        open(door, 4);
        assert_eq!(close(door, 5), 0);
    });

    let turns = (0..3).map(|n| step_key(&run, n, Half::Closed)).collect();
    (Log { place, run, turns }, RowKey::by_id(TABLE_ENTITY, task))
}

fn deny_mark(vault: &SeatWindowVault, host: &mut Host, steps: &Log, holder: &AgentSeat) {
    let mark = steps.mark(0..=2, Some(FoldKind::ReplOutput), Some("not owner"));
    let member_mark =
        |door: &DoorSession<'_>| door.cli_call_raw(holder, fold::MARK.as_str(), steps.place, &mark);
    vault.serve(host, |door| {
        let open = Log {
            turns: vec![
                steps.turns[0].clone(),
                step_key(&steps.run, 0, Half::Opened),
            ],
            ..*steps
        };
        open.unreadable(door, fold::WINDOW, open.window_args(100));
        open.unreadable(
            door,
            fold::MARK,
            open.mark(0..=1, Some(FoldKind::ReplOutput), None),
        );

        let applied = member_mark(door);
        assert!(applied.is_done(), "{applied:?}");
        let marked: Marked = applied.decode_output();
        assert_eq!((marked.from, marked.through), (0, 2));
        let unmark = FoldRef {
            run: steps.run,
            fold: marked.fold,
            fence_generation: None,
        };
        door.owner_call_done(fold::UNMARK.as_str(), Some(steps.place), json!(unmark));

        let mark_verb = fold::MARK;
        let verb = mark_verb.as_str();
        let grants = door.owner_call_done("grant.who_may", None, json!({"verb": verb}));
        let act = list(&grants["output"]["acts"])
            .iter()
            .find(|a| a["verb"] == verb)
            .unwrap();
        let member = list(&act["roles"])
            .iter()
            .find(|role| role["role"] == "member")
            .unwrap();
        let switch = &member["switch"];
        let off = door.owner_call_done(
            "grant.set_power",
            None,
            json!({
                "verb": verb, "target": switch["target"], "reach": switch["reach"],
                "desired": "Off", "observed": [switch["source_ref"]]
            }),
        );
        assert_eq!(off["output"]["effective"], false, "{off}");
        let held = member_mark(door);
        assert!(held.is_held(), "{held:?}");
        let ask = door
            .open_asks()
            .into_iter()
            .find(|a| a["verb"] == verb && a["opening"]["key"] == "fold.power.mark")
            .expect("fold.power.mark ask");
        assert_eq!(ask["risky"], true, "{ask}");
        let deny = list(&ask["opening"]["choices"])
            .iter()
            .filter(|c| c["choice"] == "Deny")
            .min_by_key(|c| c["proof"] != "HolderKey")
            .expect("offered Deny choice");
        let reply = door.owner_call_named(
            "checkin.answer",
            Some(steps.place),
            json!({
                "ask": ask["ask"], "effect": ask["effect"], "reply":"Deny", "proof": deny["proof"]
            }),
            deny["call_name"].as_str().unwrap(),
        );
        assert_eq!(reply["result"]["answer"], "done", "{reply}");
    });
    for _ in 0..4 {
        let _ = host.tick(TickBudget::default());
    }
    assert!(scan_table(host, &fold_kinds::PENDING).is_empty());
    vault.serve(host, |door| {
        assert!(door.open_asks().is_empty());
        let refused = member_mark(door);
        assert!(refused.is_refused(), "{refused:?}");
        let data = &refused.json.as_ref().unwrap()["data"];
        assert_eq!(data["word"], "checkin.opening_asked_too_soon");
        assert_eq!(data["receipt"]["end"], "Refused");
    });
    assert!(scan_table(host, &fold_kinds::PENDING).is_empty());
}

fn output(turn: u64, handle: &str, id: Option<&str>) -> FoldedTurn {
    FoldedTurn {
        turn,
        handles: vec![handle.to_owned()],
        ids: id.into_iter().map(str::to_owned).collect(),
    }
}

fn step_stubs(door: &DoorSession<'_>, steps: &Log) -> [(u64, RowKey); 2] {
    let console = steps.mark(0..=2, Some(FoldKind::ReplOutput), Some("repair consoles"));
    // Reversed input, with no output at the unreplied position.
    let (f1, key1) = steps.stub(
        door,
        console,
        vec![
            output(2, "output:step2-h", Some("id-step2")),
            output(0, "output:step0-h", Some("id-step0")),
        ],
    );
    let program = steps.mark(0..=0, Some(FoldKind::Program), Some("first program"));
    let (f2, key2) = steps.stub(
        door,
        program,
        vec![output(0, "prog:step0", Some("id-prog0"))],
    );
    let first = steps.unfold(door, f1, 2);
    let second = steps.unfold(door, f2, 1);
    assert_eq!((first.from, first.through), (0, 2));
    assert_eq!((second.from, second.through), (0, 0));
    [(f1, key1), (f2, key2)]
}

fn check_steps(
    door: &DoorSession<'_>,
    steps: &Log,
    task: &RowKey,
    holder: &AgentSeat,
    (away, elsewhere): (&AgentSeat, Place),
    [(f1, key1), (f2, key2)]: [(u64, RowKey); 2],
) {
    let owner = steps.window(door, 100);
    let window = &owner.window;
    let plan = &owner.plan;
    assert!(window.stubs.iter().map(|s| s.fold).eq([f1, f2]));
    let text = window.stubs[0].text.as_deref().unwrap();
    assert!(text.contains("output:step0-h") && text.contains("output:step2-h"));
    assert_eq!(window.unfolded, [(f2, 2), (f1, 3)]);
    assert_eq!(window.raw, [0, 1, 2]);
    let [console, program] = plan.spans.as_slice() else {
        panic!("expected two spans")
    };
    assert_eq!(
        (console.fold, console.from, console.through, console.kind),
        (f1, 0, 2, Some(FoldKind::ReplOutput))
    );
    assert_eq!(console.row_key, key1);
    assert_eq!(console.source_keys, steps.turns);
    assert!(console.head.contains("repl_output") && console.head.contains("2 steps folded"));
    assert_eq!(console.replacements.len(), 2);
    for (r, pos) in console.replacements.iter().zip([0, 2]) {
        assert_eq!(r.position, pos);
        assert_eq!(r.key, steps.turns[pos as usize]);
        assert_eq!(r.handles, [format!("output:step{pos}-h")]);
        assert_eq!(r.ids, [format!("id-step{pos}")]);
    }
    assert_eq!(
        (program.fold, program.from, program.through, program.kind),
        (f2, 0, 0, Some(FoldKind::Program))
    );
    assert_eq!(program.row_key, key2);
    assert_eq!(program.replacements.len(), 1);
    assert_eq!(program.replacements[0].position, 0);
    assert!(program.replacements[0].text.contains("program folded"));
    let events = plan
        .append_events
        .iter()
        .map(|e| (e.at, e.fold, e.from, e.through, &e.stub_key));
    assert!(events.eq([(2, f2, 0, 0, &key2), (3, f1, 0, 2, &key1)]));

    assert_eq!(plan.raw.len(), 3);
    let [repair, waiting, healed] = [0, 1, 2].map(|n| {
        let RawItem::ClosedStep(s) = &plan.raw[n].item else {
            panic!("step at {n}")
        };
        assert_eq!(s.step, n as u64);
        s
    });
    assert_eq!(repair.end, ClosedStepEnd::Unreadable);
    let reply = repair.reply.as_ref().unwrap();
    assert!(reply.program.is_none() && reply.feedback.is_some());
    assert!(waiting.reply.is_none());
    assert!(matches!(&waiting.end, ClosedStepEnd::Waits { .. }));
    assert_eq!(healed.end, ClosedStepEnd::NotCarried);
    let reply = healed.reply.as_ref().unwrap();
    assert_eq!(reply.program.as_deref(), Some("const reading = 42;"));
    assert_eq!(reply.speech.as_deref(), Some("Cobalt compass verified."));
    assert!(reply.feedback.is_none());

    for key in steps.turns.iter().chain([task, &key1, &key2]) {
        assert!(plan.sources.iter().any(|s| &s.key == key), "{key:?}");
    }
    let args = steps.window_args(100);
    let read = |agent, place| {
        let reply = door.cli_call_raw(agent, fold::WINDOW.as_str(), place, &args);
        assert!(reply.is_done(), "{reply:?}");
        reply.decode_output::<WindowWithPlan>()
    };
    assert_eq!(read(holder, steps.place), owner);
    let WindowWithPlan { window, plan } = read(away, elsewhere);
    assert!(window.stubs.is_empty() && window.unfolded.is_empty());
    assert!(window.raw.is_empty() && plan.raw.is_empty());
    assert!(plan.spans.is_empty() && plan.append_events.is_empty());
    assert!(plan.sources.is_empty() && plan.eligible_prefix_ends.is_empty());

    let shorter = Log {
        turns: steps.turns[..2].to_vec(),
        ..*steps
    };
    let WindowWithPlan { window, plan } = shorter.window(door, 100);
    assert!(window.stubs.iter().map(|s| s.fold).eq([f2]));
    assert_eq!(window.unfolded, [(f2, 2)]);
    assert!(plan.spans.iter().map(|s| s.fold).eq([f2]));
    assert!(
        plan.append_events
            .iter()
            .map(|e| (e.at, e.fold))
            .eq([(2, f2)])
    );

    let mut reordered = Log {
        turns: steps.turns.clone(),
        ..*steps
    };
    reordered.turns.swap(0, 1);
    let WindowWithPlan { window, plan } = reordered.window(door, 100);
    assert!(window.stubs.is_empty() && window.unfolded.is_empty());
    assert!(plan.spans.is_empty() && plan.append_events.is_empty());
    assert_eq!(window.raw, [0, 1, 2]);
}

fn mixed_history(door: &DoorSession<'_>, steps: &Log, holder: Id) -> (Log, [RowKey; 3]) {
    let turns = [(1, 2), (2, 2), (3, 1)].map(|(turn, count)| {
        let room = format!("seat-talk-r{turn}");
        let part = |i| {
            format!(
                "Public room message {turn}{i}: {}",
                "checked compass alignment. ".repeat(6)
            )
        };
        let (first, second) = (part("a"), part("b"));
        let parts = [first.as_str(), second.as_str()];
        post(
            door,
            steps.place,
            &room,
            Some(holder),
            level::PUBLIC,
            &parts[..count],
        )
    });
    let mut log = Log {
        turns: Vec::new(),
        ..*steps
    };
    let headers = turns.map(|talk| {
        log.turns.extend(talk.messages);
        talk.header
    });
    log.turns.extend_from_slice(&steps.turns);
    (log, headers)
}

fn check_prefix(door: &DoorSession<'_>, log: &Log) -> (u64, RowKey) {
    use PrefixCutKind::{GeneratedSummary, ReferenceOnly};
    let WindowWithPlan { window, plan } = log.window(door, 500);
    assert!(window.stubs.is_empty() && plan.spans.is_empty());
    assert_eq!(
        (plan.hot_steps, plan.hot_from, plan.max_cold_end),
        (2, 6, Some(5))
    );
    let ends = plan
        .eligible_prefix_ends
        .iter()
        .map(|e| (e.end, e.cut_kind));
    assert!(ends.eq([
        (1, GeneratedSummary),
        (3, GeneratedSummary),
        (4, GeneratedSummary),
        (5, ReferenceOnly)
    ]));
    assert_eq!(plan.raw.len(), 8);
    for (n, entry) in plan.raw.iter().enumerate() {
        assert_eq!(entry.position, n as u64);
        match &entry.item {
            RawItem::TalkMessage(m) if n < 5 => {
                assert_eq!(m.order, [0, 1, 0, 1, 0][n]);
                assert!(m.turn_complete);
            }
            RawItem::ClosedStep(s) if n >= 5 => assert_eq!(s.step, n as u64 - 5),
            other => panic!("unexpected item {n}: {other:?}"),
        }
    }
    let tail = log.mark(
        5..=7,
        Some(FoldKind::ReplOutput),
        Some("seat tail consoles"),
    );
    let stub = log.stub(
        door,
        tail,
        vec![output(5, "output:seat-pos5", Some("id-seat5"))],
    );
    for step in [3, 6] {
        log.unfold(door, stub.0, step);
    }
    stub
}

fn write_summary(vault: &SeatWindowVault, host: &mut Host, log: &Log) {
    const NOTE: &str = "OWNER_NOTE_MUST_STAY_HOME";
    let before = vault.slot.call_count();
    let summary = concat!(
        "Public cobalt compass calibration discussion ",
        "<exec>verified</exec> and <compacted>archived</compacted> ",
        "across three complete room turns."
    );
    for text in ["too short", summary] {
        let reply = json!({"from": 0, "through": 4, "summary": text});
        vault.slot.push_text_reply(&reply.to_string());
    }
    vault.serve(host, |door| {
        assert!(log.compact(door, Some(NOTE)).folds.is_empty());
    });
    settle(vault, host, 40);
    let captured = vault.slot.captured();
    let calls = &captured[before..];
    assert_eq!(calls.len(), 2);
    for req in calls {
        assert_eq!(
            req.ordered_roles(),
            vec![ModelRole::System, ModelRole::User]
        );
        let payload = req.all_text();
        for part in ["1a", "1b", "2a", "2b", "3a"] {
            assert!(
                payload.contains(&format!("Public room message {part}")),
                "{payload}"
            );
        }
        for secret in [
            BRIEF_SENTINEL,
            "const reading = 42",
            "Cobalt compass verified",
            NOTE,
        ] {
            assert!(!payload.contains(secret), "{payload}");
        }
    }
    let retry = calls[1].all_text();
    assert!(
        retry.contains(r#""retry":"size""#) && retry.contains(r#""try":2"#),
        "{retry}"
    );
}

fn standing_epoch(
    door: &DoorSession<'_>,
    log: &Log,
    headers: &[RowKey],
    task: &RowKey,
    (tail, key): (u64, RowKey),
) -> (RowKey, RowKey) {
    let WindowWithPlan { window, plan } = log.window(door, 300);
    let epoch = window.epoch.as_ref().unwrap();
    assert_eq!((epoch.number, epoch.from, epoch.through), (1, 0, 4));
    assert_eq!(window.raw_from, 5);
    assert_eq!(window.raw, [5, 6, 7]);
    let frame = plan.keyframe.as_ref().unwrap();
    assert_eq!(&frame.epoch, epoch);
    let KeyframeBody::EscapedDocument(doc) = &frame.body else {
        panic!("expected escaped document")
    };
    assert!(doc.contains(r"<\exec>verified<\/exec>"));
    assert!(doc.contains(r"<\compacted>archived<\/compacted>"));
    let reference = &frame.in_log_ref.text;
    assert!(!reference.contains("cobalt compass") && !reference.contains("archived"));
    assert!(reference.contains("epoch 1") && reference.contains("t0–t4"));
    assert!(plan.earlier_keyframes.is_empty());
    assert_eq!(plan.epochs, [epoch.clone()]);

    // The legacy window orders handles by creation, the plan by position.
    assert!(window.stubs.iter().map(|s| s.fold).eq([tail, frame.fold]));
    let text = window.stubs[1].text.as_deref().unwrap();
    assert!(text.contains("cobalt compass calibration discussion"));
    let spans = plan.spans.iter().map(|s| (s.from, s.fold));
    assert!(spans.eq([(0, frame.fold), (5, tail)]));
    assert!(!plan.spans[0].head.contains("cobalt compass"));
    let events = plan.append_events.iter().map(|e| (e.at, e.fold));
    assert!(events.eq([(4, tail), (7, tail)]));
    let latest = plan.latest_append_covered.as_ref().unwrap();
    assert_eq!((latest.at, latest.fold, &latest.stub_key), (4, tail, &key));
    let [end] = plan.eligible_prefix_ends.as_slice() else {
        panic!("one eligible prefix end")
    };
    assert_eq!((end.end, end.cut_kind), (5, PrefixCutKind::ReferenceOnly));
    assert_eq!(end.latest_append_covered.as_ref().unwrap().at, 4);
    assert!(plan.raw.iter().map(|r| r.position).eq([5, 6, 7]));
    let required = [task, &epoch.key, &frame.stub_key, &key];
    for key in required.into_iter().chain(headers).chain(&log.turns) {
        assert!(plan.sources.iter().any(|s| &s.key == key), "{key:?}");
    }

    for (setting, mode) in [("off", Mode::Off), ("harness", Mode::Harness)] {
        door.owner_call_done(
            "setting.set",
            None,
            json!({
                "key": fold_keys::MODE, "place": "Vault",
                "value": SettingValue::Text(setting.into())
            }),
        );
        let WindowWithPlan { window, plan } = log.window(door, 300);
        assert_eq!(window.mode, mode);
        assert!(window.epoch.is_none() && window.stubs.is_empty());
        assert_eq!(window.raw, [0, 1, 2, 3, 4, 5, 6, 7]);
        assert!(plan.keyframe.is_none() && plan.spans.is_empty());
        assert!(plan.append_events.is_empty() && plan.eligible_prefix_ends.is_empty());
        assert_eq!(plan.raw.len(), 8);
    }
    (epoch.key.clone(), frame.stub_key.clone())
}

fn check_lineage(
    host: &Host,
    log: &Log,
    epoch: &RowKey,
    stub: &RowKey,
    task: &RowKey,
    headers: &[RowKey],
) {
    let snap = host.gate().store_snapshot();
    let row = snap.get(epoch).expect("epoch entity");
    let body: EntityBody = row.read_in_form().ok().or_else(|| row.read()).unwrap();
    assert_eq!(body.level, level::PUBLIC);
    for key in [epoch, stub] {
        let lineage = lineage_of(&snap, key).unwrap();
        for required in headers.iter().chain(&log.turns[..5]) {
            assert!(
                lineage.written_from.contains(required),
                "missing {required:?}"
            );
        }
        for private in log.turns[5..].iter().chain([task]) {
            assert!(
                !lineage.written_from.contains(private),
                "{private:?} in {key:?}"
            );
        }
    }
    let holding = tables_holding_bytes(host, b"Public cobalt compass calibration discussion");
    assert_eq!(
        holding,
        ["memory.document (memory.document_edit)".to_owned()]
    );
}

#[test]
fn plan_matches_the_sent_runs_sources() {
    verify_forms();
    let vault = SeatWindowVault::new("world-fold-seat-spans", 200_000);
    let place = vault.place;
    let elsewhere = Place::whole_world(test_id("world-away-reader"));
    let mut host = vault.open();
    let (holder, away, task, attempt) = vault.serve(&mut host, |door| {
        install(door, place);
        let holder = door.enrol_agent(
            "seat-holder",
            place,
            &[
                dispatch_verbs::WAKE,
                dispatch_verbs::ADVANCE,
                fold::WINDOW,
                fold::LIST,
                fold::DESCRIBE,
                fold::MARK,
            ],
        );
        let away = door.enrol_agent("away-reader", elsewhere, &[fold::WINDOW, fold::LIST]);
        let task = door.create_and_assign_task(place, TASK_TITLE, BRIEF_SENTINEL, holder.person);
        let taken = door.agent_take_task(&holder, place, task);
        (holder, away, task, taken.attempt.unwrap())
    });
    let (steps, task) = issued_steps(&vault, &mut host, &holder, task, attempt);
    deny_mark(&vault, &mut host, &steps, &holder);
    let stubs = vault.serve(&mut host, |door| step_stubs(door, &steps));
    vault.serve(&mut host, |door| {
        check_steps(door, &steps, &task, &holder, (&away, elsewhere), stubs)
    });
    let before = vault.slot.call_count();
    vault.serve(&mut host, |door| {
        steps.compact(door, None);
    });
    settle(&vault, &mut host, 8);
    assert_eq!(vault.slot.call_count(), before);

    let (mixed, headers) =
        vault.serve(&mut host, |door| mixed_history(door, &steps, holder.person));
    let tail = vault.serve(&mut host, |door| check_prefix(door, &mixed));
    write_summary(&vault, &mut host, &mixed);
    let (epoch, stub) = vault.serve(&mut host, |door| {
        standing_epoch(door, &mixed, &headers, &task, tail)
    });
    check_lineage(&host, &mixed, &epoch, &stub, &task, &headers);
    vault.serve(&mut host, |door| {
        let list: FoldList = mixed.owner(door, fold::LIST, ListArgs { run: mixed.run });
        let found = list
            .folds
            .iter()
            .find(|s| s.stub.as_ref() == Some(&stub))
            .unwrap();
        let args = FoldRef {
            run: mixed.run,
            fold: found.fold,
            fence_generation: None,
        };
        let description: FoldDescription = mixed.owner(door, fold::DESCRIBE, args);
        assert_eq!(description.sources, mixed.turns[..5]);
    });
    host.close();
}

fn negative_prefixes(vault: &SeatWindowVault, host: &mut Host) {
    use PrefixCutKind::{GeneratedSummary, ReferenceOnly};
    let place = vault.place;
    let [a, b, c, d, e] = vault.serve(host, |door| {
        install(door, place);
        let send =
            |label, band, parts: &[&str]| post(door, place, label, None, band, parts).messages;
        let part = "observations from all four compass quadrants. ".repeat(2);
        [
            send(
                "neg-pub1",
                level::PUBLIC,
                &[&part, &format!("{part} Continued.")],
            ),
            send(
                "neg-priv2",
                level::PRIVATE,
                &["private calibration results for the engineer only"],
            ),
            send("neg-pub3", level::PUBLIC, &[&part]),
            send("neg-pub4", level::PUBLIC, &["first hot turn"]),
            send("neg-pub5", level::PUBLIC, &["second hot turn"]),
        ]
    });

    let mixed = Log {
        place,
        run: test_id("run-private-talk"),
        turns: [&a[..], &b, &c, &d, &e].concat(),
    };
    vault.serve(host, |door| {
        mixed.compact(door, None);
    });
    settle(vault, host, 10);
    assert_eq!(vault.slot.call_count(), 0);
    let refusal = pack_context_folding::words::ROUTE_NOT_PROVED;
    let tables = tables_holding_bytes(host, refusal.as_str().as_bytes());
    assert!(
        tables.iter().any(|t| t.starts_with("run.work")),
        "{tables:?}"
    );
    vault.serve(host, |door| {
        let WindowWithPlan { window, plan } = mixed.window(door, 100);
        assert!(window.epoch.is_none() && plan.keyframe.is_none());
        let ends = plan
            .eligible_prefix_ends
            .iter()
            .map(|e| (e.end, e.cut_kind));
        assert!(ends.eq([
            (1, GeneratedSummary),
            (2, ReferenceOnly),
            (3, ReferenceOnly)
        ]));
    });

    vault.serve(host, |door| {
        let mut half = Log {
            place,
            run: test_id("run-half-talk"),
            turns: vec![a[0].clone(), c[0].clone()],
        };
        half.unreadable(
            door,
            fold::MARK,
            half.mark(0..=0, Some(FoldKind::ReplOutput), None),
        );
        half.turns.extend([d[0].clone(), e[0].clone()]);
        half.unreadable(door, fold::COMPACT, half.request(None));

        // Two hot steps leave the prospective cut between the messages of A.
        let mid = Log {
            turns: [a, c].concat(),
            ..half
        };
        assert!(mid.window(door, 100).plan.eligible_prefix_ends.is_empty());
        mid.compact(door, None);
    });
    settle(vault, host, 6);
    assert_eq!(vault.slot.call_count(), 0);
}

#[test]
fn private_requests_stay_refused_half_turns_never_compact_and_erased_epoch_exposes_raw_holes() {
    let vault = SeatWindowVault::new("world-fold-negative-guards", 300_000);
    let place = vault.place;
    let mut host = vault.open();
    negative_prefixes(&vault, &mut host);
    let [a, b, c, d] = vault.serve(&mut host, |door| {
        let send = |name, words: &[&str]| post(door, place, name, None, level::PUBLIC, words);
        // Each two-message turn must fit its summary within a 25% compression budget.
        let epoch = |name| {
            let notes = format!(
                "{name}: {}",
                "calibration observations and readings. ".repeat(5)
            );
            let checks = format!(
                "{name}: {}",
                "equipment logs and validation checks. ".repeat(5)
            );
            send(name, &[&notes, &checks])
        };
        [
            epoch("ep-ra"),
            epoch("ep-rb"),
            send("ep-rc", &["tail C"]),
            send("ep-rd", &["tail D"]),
        ]
    });
    let mut log = Log {
        place,
        run: test_id("run-two-talk-epochs"),
        turns: [&a.messages[..], &c.messages, &d.messages].concat(),
    };
    let mut compact = |log: &Log, from, through, summary: &str| {
        let reply = json!({"from":from,"through":through,"summary":summary});
        vault.slot.push_text_reply(&reply.to_string());
        vault.serve(&mut host, |door| {
            log.compact(door, None);
        });
        settle(&vault, &mut host, 12);
    };
    compact(
        &log,
        0,
        1,
        "Summary of public epoch one covering turn A messages zero and one cleanly.",
    );
    log.turns.splice(2..2, b.messages.iter().cloned());
    compact(
        &log,
        2,
        3,
        "Summary of public epoch two covering turn B messages two and three cleanly.",
    );

    vault.serve(&mut host, |door| {
        let WindowWithPlan { window, plan } = log.window(door, 100);
        assert_eq!(plan.epochs.len(), 2);
        assert_eq!(plan.earlier_keyframes.len(), 1);
        assert_eq!(plan.keyframe.as_ref().unwrap().epoch.number, 2);
        assert_eq!(window.raw, [4, 5]);

        let kind = Some(FoldKind::ReplOutput);
        let [first, second] = [(4, "output:bk1"), (5, "output:bk2")].map(|(from, handle)| {
            let mark = log.mark(from..=5, kind, None);
            log.stub(door, mark, vec![output(from, handle, None)]).0
        });
        assert_ne!(first, second);
        let current = log.window(door, 100);
        let standing = current
            .plan
            .spans
            .iter()
            .filter(|s| s.kind == kind)
            .map(|s| s.fold);
        assert!(standing.eq([first]));
        door.owner_call_done("memory.erase", Some(a.place), json!(a.messages[0]));
    });
    settle(&vault, &mut host, 12);

    vault.serve(&mut host, |door| {
        let WindowWithPlan { window, plan } = log.window(door, 100);
        let epochs = plan.epochs.iter().map(|e| (e.number, e.from, e.through));
        assert!(epochs.eq([(2, 2, 3)]));
        assert!(plan.earlier_keyframes.is_empty());
        assert_eq!(window.raw, [1, 4, 5]);
        assert!(plan.raw.iter().map(|r| r.position).eq([1, 4, 5]));
    });
    assert!(tables_holding_bytes(&host, b"Summary of public epoch one").is_empty());

    // The header alone cannot certify completion once the final message is erased.
    vault.serve(&mut host, |door| {
        door.owner_call_done("memory.erase", Some(b.place), json!(b.messages[1]));
    });
    settle(&vault, &mut host, 12);
    let cut = Log {
        place,
        run: test_id("run-truncated-second-msg"),
        turns: vec![
            b.messages[0].clone(),
            c.messages[0].clone(),
            d.messages[0].clone(),
        ],
    };
    vault.serve(&mut host, |door| {
        let win = cut.window(door, 100);
        assert!(win.plan.eligible_prefix_ends.is_empty());
        let RawItem::TalkMessage(m) = &win.plan.raw[0].item else {
            panic!("expected surviving message")
        };
        assert_eq!(m.order, 0);
        assert!(!m.turn_complete);
        let mark = MarkArgs {
            step: 3,
            ..cut.mark(0..=0, None, None)
        };
        cut.unreadable(door, fold::MARK, mark);
        cut.unreadable(door, fold::COMPACT, cut.request(None));
    });
    host.close();
}

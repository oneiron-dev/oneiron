use super::{
    ArtifactVersions, ClusterKind, EdgeKind, EventKind, Marker, RunInput, TimelineEdge,
    TimelineEvent, TimelineInputs, TimelineSnapshot, TurnInput, WakeInput, artifact_heads_at,
    event_from_turn_seen, experiment_heads_at, fork_restore_target, project,
};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::{Holder, HolderKind};
use core_gate::types::{CallId, Receipt, ReceiptEnd, ReceiptId};
use core_rows::scope::{Moment, Place};
use core_rows::store::{BlobHash, RowKey};
use forms_artifacts::{VersionAsked, VersionSeen};
use forms_dispatch::{Cause, ChildStart, MessageClass, RunRef, SeatRun, WakeShown};
use forms_experiment_loop::{AxisKind, AxisMeasured, Scorer, Target, VerdictShown, VerdictWord};
use forms_talk::{
    End, ExchangeKind, ExchangePart, ExchangeRole, ExchangeRun, Turn, TurnMark, TurnSeen,
};
use serde_json::{Value, json};

fn tid(n: u8) -> Id {
    Id::of(Purpose::new("swarm.history.test"), &[&[n]])
}

fn tid_hex(n: u8) -> String {
    tid(n).to_hex()
}

fn rowkey(table: &'static str, key: &[u8]) -> RowKey {
    RowKey {
        table: Name::new(table),
        key: key.to_vec(),
    }
}

fn place_world(id: u8) -> Place {
    Place::whole_world(tid(id))
}

fn receipt(id: u8, call: u8, verb: &'static str, end: ReceiptEnd, at: u64) -> Receipt {
    Receipt {
        id: ReceiptId(tid(id)),
        call: CallId(tid(call)),
        verb: Name::new(verb),
        actor: Holder {
            kind: HolderKind::Person,
            id: tid(90),
        },
        for_whom: Holder {
            kind: HolderKind::Person,
            id: tid(91),
        },
        place: place_world(92),
        at: Moment(at),
        machine: tid(93),
        under: vec![],
        end,
        word: None,
        changed: vec![],
        acts: vec![],
        outer: None,
        proved: None,
        made_with: None,
        carried: None,
        cost: None,
        partial: false,
        versions_beside: vec![],
    }
}

fn turn_seen(turn: u8, room: u8, author: u8, at: u64) -> TurnSeen {
    TurnSeen {
        turn: tid(turn),
        row: Turn {
            room: tid(room),
            session: tid(50),
            author: tid(author),
            at: Moment(at),
            follows: None,
            thread: None,
            answers: None,
            addressed_to: vec![],
            once_for: None,
            regenerates: None,
            asks_again: None,
            started_session: None,
            end: End::Complete,
            mark: None,
        },
        messages: vec![],
        end: End::Complete,
        answered: None,
        reactions: vec![],
    }
}

fn version_seen(number: u64, written: u64, name: &str) -> VersionSeen {
    VersionSeen {
        number,
        hash: BlobHash([number as u8; 32]),
        bytes: 100 + number,
        before: if number > 1 { Some(number - 1) } else { None },
        made_from: None,
        name: name.to_owned(),
        media_type: "text/plain".to_owned(),
        archived: false,
        writer: tid(95),
        written: Moment(written),
    }
}

fn verdict_shown(
    id: u8,
    campaign: u8,
    word: VerdictWord,
    at: u64,
    voided: bool,
    candidate: u8,
    incumbent: u8,
) -> VerdictShown {
    VerdictShown {
        verdict: tid(id),
        campaign: tid(campaign),
        target: Target {
            filler: Name::new("skills"),
            thing: rowkey("skills.skill", b"thing"),
        },
        candidate: [candidate; 32],
        incumbent: [incumbent; 32],
        goal: rowkey("experiment.goal", b"goal"),
        goal_revision: 1,
        word,
        axes: vec![AxisMeasured {
            name: "quality".to_owned(),
            kind: AxisKind::Primary,
            before: 100,
            after: 200,
        }],
        cases: 10,
        families: 2,
        cohort: tid(96),
        exposure: tid(97),
        scorer: Scorer::Digest,
        at: Moment(at),
        voided,
        scored: 10,
        asked: None,
    }
}

fn wake_shown(wake: u8, at: u64) -> WakeShown {
    WakeShown {
        wake: tid(wake),
        cause: Cause {
            kind: Name::new("talk.turn"),
            row: rowkey("talk.turn", b"cause"),
        },
        class: MessageClass::FollowUp,
        from: None,
        at: Moment(at),
        place: place_world(98),
        job: None,
    }
}

fn seat_run_agent(n: u64) -> SeatRun {
    SeatRun {
        run: RunRef::OfAgent { agent: tid(77), n },
        id: tid(78),
        agent: tid(77),
        landed: 0,
        wakes: vec![],
        line: None,
        recipe: None,
        wrap_at: None,
        child: None,
        left: None,
    }
}

// EventRefs is an untagged wire object consumed by clients outside Rust.
fn refs(event: &TimelineEvent) -> Value {
    serde_json::to_value(&event.refs).unwrap()
}

fn find_event<'a>(snapshot: &'a TimelineSnapshot, id: &str) -> &'a TimelineEvent {
    snapshot
        .events
        .iter()
        .find(|event| event.id == id)
        .expect("event present")
}

fn edges_of_kind(snapshot: &TimelineSnapshot, kind: EdgeKind) -> Vec<&TimelineEdge> {
    snapshot
        .edges
        .iter()
        .filter(|edge| edge.kind == kind)
        .collect()
}

#[test]
fn empty_inputs_give_empty_snapshot() {
    let snapshot = project(&TimelineInputs::empty());
    let expected = json!({
        "wire_version": 1, "range":{"from":null, "through":null},
        "input_counts":{"receipts":0, "turns":0, "wakes":0, "runs":0, "artifact_versions":0, "verdicts":0},
        "events":[], "clusters":[], "edges":[], "markers":[]
    });
    assert_eq!(serde_json::to_value(snapshot).unwrap(), expected);
}

fn only_edge(snapshot: &TimelineSnapshot, kind: EdgeKind) -> &TimelineEdge {
    let edges = edges_of_kind(snapshot, kind);
    assert_eq!(edges.len(), 1, "{kind:?}");
    edges[0]
}

#[test]
fn promotion_marker_only_for_actual_promote_verbs() {
    let cases = [
        ("lane.arm.promote", Some(Marker::Promotion)),
        ("asr.adapter.promote", Some(Marker::Promotion)),
        ("asr.adapter.back", Some(Marker::Rollback)),
        ("pack.rollback", Some(Marker::Rollback)),
        ("artifacts.publish", None),
        ("agentdef.save", None),
        ("experiment.advance", None),
        ("notes.promote", None),
        ("x.rollback_now", None),
        ("artifacts.version.restore", None),
        ("artifacts.unpublish", None),
        ("notes.create", None),
    ];
    let mut turn = turn_seen(90, 1, 9, 100);
    turn.row.mark = Some(TurnMark::JobEnd);
    let turns = [TurnInput {
        seen: &turn,
        exchange: &[],
    }];
    let mut receipts = Vec::new();
    for (verb, _) in &cases {
        for end in [ReceiptEnd::Applied, ReceiptEnd::Refused, ReceiptEnd::Held] {
            let id = receipts.len() as u8 + 1;
            receipts.push(receipt(id, id, verb, end, id.into()));
        }
    }
    let snapshot = project(&TimelineInputs {
        receipts: &receipts,
        turns: &turns,
        ..TimelineInputs::empty()
    });
    assert_eq!(snapshot.events.len(), receipts.len() + 1);
    for ((verb, applied), row) in cases.into_iter().zip(snapshot.events.chunks_exact(3)) {
        assert_eq!(row[0].title, verb);
        assert_eq!(row[0].markers, applied.as_slice(), "{verb}");
        assert_eq!(row[1].markers, [Marker::Refused], "{verb}");
        assert_eq!(row[2].markers, [Marker::Held], "{verb}");
    }
    let refused = snapshot
        .markers
        .iter()
        .find(|mark| mark.kind == Marker::Refused)
        .unwrap();
    assert_eq!((refused.at, refused.label.as_str()), (2, "refused"));
    assert_eq!(
        find_event(&snapshot, &format!("talk_turn:{}", tid_hex(90))).markers,
        [Marker::JobEnd]
    );
}

#[test]
fn talk_keeps_first_sighting_and_resolves_only_visible_targets() {
    let mut first = turn_seen(1, 1, 9, 10);
    first.row.addressed_to = vec![tid(31)];
    first.row.answers = Some(tid(77));
    first.row.started_session = Some(tid(78));
    let mut duplicate = turn_seen(1, 2, 8, 10);
    duplicate.row.addressed_to = vec![tid(32)];
    let mut reply = turn_seen(2, 1, 9, 20);
    reply.row.follows = Some(tid(1));
    reply.row.thread = Some(tid(1));
    reply.row.mark = Some(TurnMark::JobEnd);
    reply.end = End::Incomplete;
    let mut regen = turn_seen(3, 1, 9, 30);
    regen.row.regenerates = Some(tid(1));
    regen.row.mark = Some(TurnMark::Carried);
    let mut root = turn_seen(4, 1, 9, 40);
    root.row.thread = Some(tid(4));
    root.row.mark = Some(TurnMark::HostEnded);
    let turns = [&reply, &first, &root, &regen, &duplicate].map(|seen| TurnInput {
        seen,
        exchange: &[],
    });
    let snapshot = project(&TimelineInputs {
        turns: &turns,
        receipts: &[receipt(5, 6, "notes.create", ReceiptEnd::Applied, 10)],
        ..TimelineInputs::empty()
    });
    assert_eq!(snapshot.input_counts.turns, 5);
    assert_eq!(
        (snapshot.range.from, snapshot.range.through),
        (Some(10), Some(40))
    );
    let [gate, first, reply, regen, root] = snapshot.events.as_slice() else {
        panic!("expected four unique turns and one receipt")
    };
    assert_eq!(
        (gate.kind, first.kind),
        (EventKind::GateReceipt, EventKind::TalkTurn)
    );
    assert_eq!(gate.id, format!("gate_receipt:{}", tid_hex(5)));
    assert_eq!(gate.summary.as_deref(), Some("applied"));
    for (n, event) in [(1, first), (2, reply), (3, regen), (4, root)] {
        assert_eq!(event.id, format!("talk_turn:{}", tid_hex(n)));
        assert_eq!(event.title, format!("turn {:.12}", tid_hex(n)));
    }
    assert_eq!(first.summary.as_deref(), Some("complete"));
    assert_eq!(
        refs(first),
        json!({
            "room":tid_hex(1), "turn":tid_hex(1), "session":tid_hex(50), "author":tid_hex(9),
            "answers":tid_hex(77), "addressed_to":[tid_hex(31)], "started_session":tid_hex(78),
            "thread":null, "follows":null, "regenerates":null,
            "end":"complete", "mark":null, "exchange":[]
        })
    );
    assert_eq!(reply.markers, [Marker::Incomplete, Marker::JobEnd]);
    assert_eq!(regen.markers, [Marker::Carried]);
    assert_eq!(refs(regen)["mark"], "carried");
    assert_eq!(root.markers, [Marker::HostEnded]);
    let marks: Vec<_> = snapshot
        .markers
        .iter()
        .map(|m| (m.at, m.label.as_str()))
        .collect();
    assert_eq!(
        marks,
        [
            (20, "incomplete"),
            (20, "job_end"),
            (30, "carried"),
            (40, "host_ended")
        ]
    );

    for (kind, to) in [
        (EdgeKind::Follows, reply),
        (EdgeKind::Thread, reply),
        (EdgeKind::Regenerates, regen),
    ] {
        let edge = only_edge(&snapshot, kind);
        assert_eq!(edge.from_event.as_ref(), Some(&first.id));
        assert_eq!(edge.to_event.as_ref(), Some(&to.id));
    }
    for (kind, key) in [(EdgeKind::Answers, 77), (EdgeKind::StartedSession, 78)] {
        let edge = only_edge(&snapshot, kind);
        assert_eq!(edge.to_event, None);
        assert!(edge.id.ends_with(&format!("ext:{}", tid_hex(key))));
    }
    let at = snapshot.at(20);
    assert_eq!(at.events.len(), 3);
    let room = at
        .clusters
        .iter()
        .find(|c| c.kind == ClusterKind::Room)
        .unwrap();
    assert_eq!(
        (room.event_count, room.first_at, room.last_at),
        (2, Some(10), Some(20))
    );
    assert!(at.edges.iter().any(|e| e.kind == EdgeKind::Follows));
    assert_eq!(
        fork_restore_target(&snapshot, &first.id).unwrap().artifact,
        None
    );
    assert_eq!(fork_restore_target(&snapshot, "talk_turn:missing"), None);
}

#[test]
fn exchange_preview_caps_scalars_and_preserves_tool_fields() {
    for len in [0, 199, 200, 201, 250] {
        let exchange = ExchangeRun {
            role: ExchangeRole::Lead,
            parts: vec![
                ExchangePart {
                    kind: ExchangeKind::Text,
                    payload: "日".repeat(len),
                    call_id: Some("c1".into()),
                    name: None,
                },
                ExchangePart {
                    kind: ExchangeKind::ToolCall,
                    payload: r#"{"x":1}"#.into(),
                    call_id: Some("c2".into()),
                    name: Some("notes.create".into()),
                },
            ],
        };
        let event = event_from_turn_seen(&turn_seen(1, 1, 9, 10), &[exchange]);
        let expected = json!([{"role":"lead", "parts":[
            {"kind":"text", "name":null, "call_id":"c1", "payload_preview":"日".repeat(len.min(200))},
            {"kind":"tool_call", "name":"notes.create", "call_id":"c2", "payload_preview":r#"{"x":1}"#}
        ]}]);
        assert_eq!(refs(&event)["exchange"], expected);
    }
}

#[test]
fn receipts_and_wakes_resolve_only_the_artifacts_in_view() {
    let artifact = rowkey("artifacts.file", b"a");
    let other = rowkey("artifacts.file", b"b");
    let mut third = version_seen(3, 30, "new.txt");
    third.archived = true;
    third.made_from = Some(VersionAsked {
        artifact: other.clone(),
        version: 1,
    });
    let versions = [
        version_seen(1, 10, "old.txt"),
        version_seen(2, 20, "a2.txt"),
        third,
    ];
    let mut outer = receipt(1, 21, "notes.create", ReceiptEnd::Applied, 35);
    outer.actor = Holder {
        kind: HolderKind::Machine,
        id: tid(31),
    };
    outer.for_whom = Holder {
        kind: HolderKind::Pack,
        id: tid(32),
    };
    outer.place = place_world(33);
    outer.word = Some(Name::new("notes.created"));
    outer.changed = vec![rowkey("notes.note", b"key"), artifact.clone()];
    let mut child = receipt(2, 22, "inner.call", ReceiptEnd::Applied, 40);
    child.outer = Some(CallId(tid(21)));
    let mut orphan = receipt(3, 23, "inner.call", ReceiptEnd::Applied, 50);
    orphan.outer = Some(CallId(tid(99)));
    let mut wake = wake_shown(7, 60);
    wake.cause.row = artifact.clone();
    let s = project(&TimelineInputs {
        artifacts: &[
            ArtifactVersions {
                artifact: &artifact,
                versions: &versions,
            },
            ArtifactVersions {
                artifact: &other,
                versions: &[version_seen(1, 5, "b1.txt")],
            },
        ],
        receipts: &[outer, child, orphan],
        wakes: &[WakeInput {
            shown: &wake,
            agent: tid(7),
        }],
        ..TimelineInputs::empty()
    });
    let gate = |n| format!("gate_receipt:{}", tid_hex(n));
    let event = find_event(&s, &gate(1));
    assert_eq!(event.actor, Some(tid_hex(31)));
    assert_eq!(event.title, "notes.create");
    assert_eq!(event.summary.as_deref(), Some("notes.created"));
    let expected = json!({
        "receipt":tid_hex(1), "call":tid_hex(21), "outer_call":null,
        "verb":"notes.create", "word":"notes.created", "end":"applied",
        "actor_kind":"machine", "for_whom":tid_hex(32), "for_whom_kind":"pack",
        "machine":tid_hex(93), "place_world":tid_hex(33),
        "changed":[
            {"table":"notes.note","key_hex":"6b6579"},
            {"table":"artifacts.file","key_hex":"61"}
        ]
    });
    assert_eq!(refs(event), expected);
    let outer = edges_of_kind(&s, EdgeKind::ReceiptOuter);
    assert_eq!(outer.len(), 2);
    assert_eq!(outer[0].from_event, Some(gate(1)));
    assert_eq!(outer[0].to_event, Some(gate(2)));
    assert_eq!(outer[1].from_event, None);
    assert_eq!(outer[1].to_event, Some(gate(3)));
    assert!(outer[1].id.contains(&format!("ext:{}", tid_hex(99))));
    let changed = edges_of_kind(&s, EdgeKind::ReceiptChanged);
    assert_eq!(changed.len(), 2);
    assert!(changed.iter().all(|e| e.from_cluster.starts_with("gate:")));
    assert!(
        changed
            .iter()
            .any(|e| e.to_cluster.starts_with("gate:") && e.id.contains("row:notes.note:6b6579"))
    );
    let wake = only_edge(&s, EdgeKind::WakeCause);
    assert_eq!(wake.from_cluster, "artifact:artifacts.file:61");
    assert!(wake.to_cluster.starts_with("agent:"));
    assert!(changed.iter().any(|e| e.to_cluster == wake.from_cluster));
    assert_eq!(edges_of_kind(&s, EdgeKind::BeforeVersion).len(), 2);
    let made = only_edge(&s, EdgeKind::MadeFrom);
    assert_eq!(made.from_cluster, "artifact:artifacts.file:62");
    assert_eq!(
        made.to_event.as_deref(),
        Some("artifact_version:artifacts.file:61:v3")
    );
    let target = fork_restore_target(&s, "artifact_version:artifacts.file:61:v2").unwrap();
    assert_eq!(target.at, 20);
    let file = target.artifact.unwrap();
    assert_eq!(file.version, 2);
    assert_eq!(file.hash, "02".repeat(32));
    for (at, version) in [(9, 0), (10, 1), (20, 2), (25, 2), (30, 3), (35, 3)] {
        let view = s.at(at);
        let head = view
            .artifact_heads
            .iter()
            .find(|h| h.artifact.key_hex == "61");
        assert_eq!(head.map_or(0, |h| h.version), version);
        assert_eq!(head.is_some_and(|h| h.archived), version == 3);
        assert_eq!(
            view.edges
                .iter()
                .any(|e| e.kind == EdgeKind::ReceiptChanged),
            at >= 35
        );
    }
}

#[test]
fn carried_wake_links_only_after_the_run() {
    let wake = wake_shown(1, 100);
    let mut run = seat_run_agent(3);
    run.wakes.push(forms_dispatch::WakeCarried {
        wake: wake.wake,
        cause: wake.cause.clone(),
        class: wake.class,
        caused_by: tid(99),
    });
    let mut child = seat_run_agent(4);
    child.id = tid(79);
    child.run = RunRef::Child {
        asker: tid(1),
        child: tid(2),
    };
    child.child = Some(ChildStart {
        definition: tid(60),
        version: 1,
        need: Name::new("worker"),
        prompt: rowkey("skills.skill", b"prompt"),
        narrowing: None,
        parent: None,
    });
    let s = project(&TimelineInputs {
        wakes: &[WakeInput {
            shown: &wake,
            agent: run.agent,
        }],
        runs: &[
            RunInput {
                run: &run,
                at: Moment(150),
            },
            RunInput {
                run: &child,
                at: Moment(160),
            },
        ],
        ..TimelineInputs::empty()
    });
    let [wake, run, child] = s.events.as_slice() else {
        panic!("wake and two runs")
    };
    assert_eq!(wake.title, "talk.turn");
    assert_eq!(wake.summary.as_deref(), Some("follow_up"));
    let expected = json!({
        "wake":tid_hex(1), "agent":tid_hex(77), "cause_kind":"talk.turn",
        "cause_row":{"table":"talk.turn","key_hex":"6361757365"}, "cls":"follow_up",
        "run_label":null, "session":null, "definition":null,
        "run_id":null, "child":null, "carried_wakes":[]
    });
    assert_eq!(refs(wake), expected);
    let cause = only_edge(&s, EdgeKind::WakeCause);
    assert_eq!(cause.from_event, None);
    assert_eq!(cause.to_event.as_ref(), Some(&wake.id));
    assert!(cause.id.contains("row:talk.turn:"));
    assert_eq!(cause.from_cluster, wake.cluster_id);
    assert_eq!(run.id, format!("dispatch_run:{}", tid_hex(78)));
    assert_eq!(run.title, "run agent-3");
    let agent = refs(run);
    assert_eq!(agent["run_label"], "agent-3");
    assert_eq!(agent["carried_wakes"], json!([tid_hex(1)]));
    assert_eq!(agent.get("definition"), Some(&Value::Null));
    assert_eq!(agent.get("wake"), Some(&Value::Null));
    assert_eq!(child.title, format!("run child-{:.12}", tid_hex(2)));
    assert_eq!(refs(child)["definition"], tid_hex(60));
    let carried = only_edge(&s, EdgeKind::CarriedWake);
    assert_eq!(carried.from_event.as_ref(), Some(&wake.id));
    assert_eq!(carried.to_event.as_ref(), Some(&run.id));
    assert!(
        s.at(120)
            .edges
            .iter()
            .all(|e| e.kind != EdgeKind::CarriedWake)
    );
}

#[test]
fn comparisons_link_prior_candidates_in_the_same_campaign_only() {
    use VerdictWord::{Better, NotBetter, Tradeoff, Unknown};
    let verdicts = [
        verdict_shown(1, 8, Better, 10, false, 7, 9),
        verdict_shown(2, 9, Tradeoff, 20, false, 8, 7),
        verdict_shown(3, 9, NotBetter, 30, false, 7, 9),
        verdict_shown(6, 9, Better, 35, false, 7, 9),
        verdict_shown(4, 9, Unknown, 40, false, 3, 7),
        verdict_shown(5, 9, Better, 50, true, 2, 9),
    ];
    let s = project(&TimelineInputs {
        verdicts: &verdicts,
        ..TimelineInputs::empty()
    });
    let edges = edges_of_kind(&s, EdgeKind::CandidateVsIncumbent);
    assert_eq!(edges.len(), 6);
    assert!(edges[..4].iter().all(|e| e.to_event.is_none()));
    assert!(edges[0].id.contains(&format!("ext:{}", "09".repeat(32))));
    assert_eq!(
        edges[4].from_event,
        Some(format!("experiment_verdict:{}", tid_hex(4)))
    );
    assert_eq!(
        edges[4].to_event,
        Some(format!("experiment_verdict:{}", tid_hex(6)))
    );
    use Marker::{ExperimentLoser as Loser, ExperimentWinner as Winner, Voided};
    for (event, mark) in s
        .events
        .iter()
        .zip([Winner, Loser, Loser, Winner, Loser, Voided])
    {
        assert_eq!(event.markers, [mark]);
        assert_eq!(event.actor, None);
    }
    assert_eq!(s.events[0].title, "verdict better");
    assert_eq!(s.events[2].title, "verdict not_better");
    let expected = json!({
        "campaign":tid_hex(9), "verdict":tid_hex(3), "word":"not_better", "voided":false,
        "candidate":"07".repeat(32), "incumbent":"09".repeat(32), "target_filler":"skills",
        "target_thing":{"table":"skills.skill", "key_hex":"7468696e67"},
        "goal":{"table":"experiment.goal","key_hex":"676f616c"}, "goal_revision":1,
        "axes":[{"name":"quality","kind":"primary","before_ppm":100,"after_ppm":200}],
        "cases":10, "scored":10
    });
    assert_eq!(refs(&s.events[2]), expected);
    let heads = experiment_heads_at(&s.events, 55);
    assert_eq!(heads.len(), 2);
    assert!(heads.iter().any(|h| h.voided && h.at == 50));
    let tied = [
        verdict_shown(2, 9, NotBetter, 10, false, 2, 9),
        verdict_shown(1, 9, Better, 10, false, 1, 9),
    ];
    let s = project(&TimelineInputs {
        verdicts: &tied,
        ..TimelineInputs::empty()
    });
    let expected = s.events.iter().map(|e| &e.id).max().unwrap();
    assert_eq!(&s.at(10).experiment_heads[0].event_id, expected);
}

#[test]
fn wire_and_heads_are_independent_of_the_order_of_distinct_inputs() {
    let mut seen = turn_seen(1, 1, 9, 10);
    seen.row.mark = Some(TurnMark::JobEnd);
    let wake = wake_shown(1, 20);
    let run = seat_run_agent(3);
    let artifact = rowkey("artifacts.file", b"a");
    let mut versions = [
        version_seen(1, 30, "old.txt"),
        version_seen(2, 40, "new.txt"),
        version_seen(3, 40, "latest.txt"),
    ];
    let mut snapshots = Vec::new();
    for _ in 0..3 {
        snapshots.push(project(&TimelineInputs {
            receipts: &[receipt(2, 3, "lane.arm.promote", ReceiptEnd::Applied, 60)],
            turns: &[TurnInput {
                seen: &seen,
                exchange: &[],
            }],
            wakes: &[WakeInput {
                shown: &wake,
                agent: run.agent,
            }],
            runs: &[RunInput {
                run: &run,
                at: Moment(40),
            }],
            artifacts: &[ArtifactVersions {
                artifact: &artifact,
                versions: &versions,
            }],
            verdicts: &[verdict_shown(5, 9, VerdictWord::NotBetter, 50, false, 1, 9)],
        }));
        versions.rotate_left(1);
    }
    assert!(snapshots.windows(2).all(|pair| pair[0] == pair[1]));
    let snapshot = &snapshots[0];
    assert_eq!(snapshot.clusters.len(), 5);
    let cluster = |kind| snapshot.clusters.iter().find(|c| c.kind == kind).unwrap();
    assert_eq!(cluster(ClusterKind::Room).event_count, 1);
    assert_eq!(cluster(ClusterKind::Room).room, Some(tid_hex(1)));
    assert_eq!(cluster(ClusterKind::Agent).agent, Some(tid_hex(77)));
    assert_eq!(cluster(ClusterKind::Campaign).campaign, Some(tid_hex(9)));
    assert_eq!(cluster(ClusterKind::Gate).machine, Some(tid_hex(93)));
    let file = cluster(ClusterKind::Artifact);
    assert_eq!(file.label, "latest.txt");
    assert_eq!(
        (file.event_count, file.first_at, file.last_at),
        (3, Some(30), Some(40))
    );
    let mut events = snapshot.events.clone();
    events.reverse();
    for at in 0..=61 {
        let view = snapshot.at(at);
        let expected = match at {
            0..30 => None,
            30..40 => Some(1),
            _ => Some(3),
        };
        let versions: Vec<_> = view.artifact_heads.iter().map(|h| h.version).collect();
        assert_eq!(versions, expected.as_slice());
        assert_eq!(view.experiment_heads.len(), usize::from(at >= 50));
        assert_eq!(view.artifact_heads, artifact_heads_at(&events, at));
        assert_eq!(view.experiment_heads, experiment_heads_at(&events, at));
        let end = snapshot.events.partition_point(|e| e.at <= at);
        assert_eq!(view.events, snapshot.events[..end]);
    }
    let wire = serde_json::to_value(snapshot).unwrap();
    assert_eq!(wire["wire_version"], 1);
    let events = wire["events"].as_array().unwrap();
    let kinds: Vec<_> = events.iter().map(|e| e["kind"].as_str().unwrap()).collect();
    assert_eq!(
        kinds,
        [
            "talk_turn",
            "dispatch_wake",
            "artifact_version",
            "artifact_version",
            "artifact_version",
            "dispatch_run",
            "experiment_verdict",
            "gate_receipt"
        ]
    );
    assert_eq!(events[0]["refs"]["turn"], tid_hex(1));
    assert_eq!(events[0]["refs"]["mark"], "job_end");
    assert_eq!(events[1]["refs"]["cls"], "follow_up");
    for file in &events[2..5] {
        assert_eq!(file["refs"]["artifact"]["table"], "artifacts.file");
        assert!(file["refs"]["hash"].is_string());
    }
    assert_eq!(events[6]["refs"]["word"], "not_better");
    assert_eq!(events[7]["markers"], json!(["promotion"]));
    assert_eq!(
        &serde_json::from_value::<TimelineSnapshot>(wire).unwrap(),
        snapshot
    );
}

// The test clock and words-only plans keep wall time out of real verdicts.
fn compare_plans(
    vault: &mut proofs_host::Vault,
    place: Place,
    writer: proofs_host::LetIn,
    goal: RowKey,
) -> Vec<VerdictShown> {
    use core_decls::grant::powers;
    use pack_experiment_loop::{forms as xp, verbs};
    use pack_recall_ranking::{self as recall, forms as ranking};
    use proofs_host::{Reach, seats::id};

    let mut save = |plan_id, rows: u32| {
        let plan = serde_json::from_value(json!({
            "name": format!("first {rows}"),
            "rounds": [{
                "gather": [{"read": recall::arms::WORDS}],
                "process": {"Fixed": {"operations": [{"Cut": {"rows": rows}}], "next": "Return"}}
            }]
        }))
        .unwrap();
        let args = ranking::PlanSaveArgs { id: plan_id, plan };
        let saved: ranking::PlanSaved = vault.owner_at(recall::verbs::PLAN_SAVE, &args, place);
        saved.saved
    };
    let first = save(None, 1);
    let next = save(Some(first.plan), 2);
    let mut cases = |topic: &str, purpose| {
        let record = vault.keep_record(topic, place);
        let args = ranking::QuestionPutArgs {
            question: topic.into(),
            rows: vec![record],
        };
        let kept: ranking::QuestionKept = vault.owner_at(recall::verbs::QUESTION_PUT, &args, place);
        let args = xp::AuthorArgs {
            thing: first.row.clone(),
            purpose,
            cases: vec![xp::CaseDraft {
                source: kept.question,
                family: id(topic),
                label: None,
            }],
        };
        let cut: xp::CohortState = vault.owner(verbs::CASES_AUTHOR, &args, place);
        cut.cohort
    };
    let development = cases("kingfisher", xp::CasePurpose::Development);
    let held = cases("kestrel", xp::CasePurpose::HeldOut);
    let seal = vault.owner_answer(verbs::CASES_SEAL, &xp::CohortRef { cohort: held }, place);
    vault.done_or_confirmed(seal, &verbs::CASES_SEAL);
    let open = xp::OpenArgs {
        target: Target {
            filler: recall::PACK,
            thing: first.row,
        },
        goal,
        goal_revision: 1,
        axes: vec![xp::GoalAxis {
            name: ranking::axes::FOUND.into(),
            kind: AxisKind::Primary,
            from: xp::AxisFrom::Run,
        }],
        incumbent: first.hash,
        scorer: Scorer::Digest,
        axis_filler: None,
        replaces: None,
    };
    let campaign: xp::CampaignState = vault.owner(verbs::OPEN, &open, place);
    // The candidate writer must be distinct from the person judging the cases.
    vault.give(
        Holder::person(writer.person),
        None,
        &[verbs::FORK, powers::READ],
        Reach::Vault,
    );
    let fork = xp::ForkArgs {
        campaign: campaign.campaign,
        parent: first.hash,
        change: Some(next.row),
    };
    let made: xp::CandidateState = vault.done_by(Some(writer.key), verbs::FORK, &fork, place);
    let candidate = made.candidate;
    let _: xp::Measured = vault.owner(
        verbs::MEASURE,
        &xp::ScoreArgs {
            candidate,
            cohort: development,
        },
        place,
    );
    let _: xp::CandidateState = vault.owner(verbs::READY, &candidate, place);
    let score = xp::ScoreArgs {
        candidate,
        cohort: held,
    };
    let _: xp::Exposed = vault.owner(verbs::EXPOSE, &score, place);
    let confirmed: xp::Confirmed = vault.owner(verbs::CONFIRM, &score, place);
    let shown: xp::Verdicts = vault.owner(
        verbs::VERDICT_GET,
        &xp::VerdictAsk::OfCandidate(candidate),
        place,
    );
    assert_eq!(shown.verdicts.len(), 1);
    assert_eq!(shown.verdicts[0].verdict, confirmed.verdict);
    shown.verdicts
}

fn sighted_turns(read: &forms_talk::TurnRead) -> Vec<TurnInput<'_>> {
    read.turn
        .iter()
        .map(|seen| TurnInput {
            seen,
            exchange: read.exchange.as_ref().map_or(&[], |pair| pair.as_slice()),
        })
        .collect()
}

#[test]
fn real_vault_read_check_sighted_history_and_withheld_room() {
    use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, RoomAdd};
    use core_rows::{form, memory::TABLE_ENTITY};
    use forms_artifacts::ArtifactAsked;
    use forms_dispatch::{InboxArgs, InboxShown, WakeArgs};
    use forms_talk::{PartArgs, PostArgs, Posted, ReadTurnArgs, TurnPlacing, TurnRead};
    use pack_agent_dispatch::{forms::Woken, verbs as dispatch};
    use pack_artifacts::{
        forms::{Upload, Uploaded},
        verbs as files,
    };
    use pack_talk::verbs::{READ_TURN, TURN_POST};
    use pack_tasks::{
        forms::{CreateArgs, Created, TaskRef, TaskSeen},
        verbs as tasks,
    };
    use proofs_host::{Build, Vault, decode, done, seats::id};

    let build = Build::default()
        .with_pack(pack_talk::declaration(), pack_talk::body())
        .with_pack(
            pack_agent_dispatch::declaration(),
            pack_agent_dispatch::body(),
        )
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(pack_artifacts::declaration(), pack_artifacts::body())
        .with_pack(
            pack_experiment_loop::declaration(),
            pack_experiment_loop::body(),
        )
        .with_pack(
            pack_recall_ranking::declaration(),
            pack_recall_ranking::body(),
        );
    let mut vault = Vault::open(build.clone());
    for pack in &build.compiled {
        vault.install(pack);
    }
    vault.never_ask_for_reversible_work();
    let place = Place::whole_world(id("history"));
    let room = vault.make_room(place, &[]);
    let post = PostArgs {
        placing: TurnPlacing {
            room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        parts: vec![PartArgs {
            text: "Early discussion".into(),
            quote: None,
        }],
        end: End::Complete,
        level: None,
    };
    let posted: Posted = vault.owner_at(TURN_POST, &post, place);
    let ask = ReadTurnArgs {
        room,
        turn: posted.turn,
    };
    let read: TurnRead = vault.owner(READ_TURN, &ask, place);
    let turns = sighted_turns(&read);
    assert_eq!(turns[0].seen.turn, posted.turn);

    // A late member may read the room, but not what happened before joining.
    vault.machine.later(1_000);
    let late = vault.let_in("Reader", Some(place));
    let add = RoomAdd {
        room,
        who: late.person.0,
        history: History::FromNow,
        role: None,
    };
    let join = vault.call_at(None, ADD_TO_ROOM, &add, place);
    vault.done_or_confirmed(join, &ADD_TO_ROOM);
    let (bytes, allowed) = done(vault.call_as(&late.key, READ_TURN, &ask, place), &READ_TURN);
    let withheld: TurnRead = decode(&bytes);
    assert!(withheld.turn.is_none() && withheld.exchange.is_none());

    // Pack responses are postcard; receipts use the engine's named storage form.
    let create = CreateArgs::line("Compare retrieval plans");
    let (bytes, receipt) = done(
        vault.owner_answer(tasks::CREATE, &create, place),
        &tasks::CREATE,
    );
    let created: Created = decode(&bytes);
    let receipt: Receipt = form::decode(&form::encode(&receipt).unwrap()).unwrap();
    let task: TaskSeen = vault.owner(tasks::GET, &TaskRef { task: created.task }, place);
    let key = RowKey::by_id(TABLE_ENTITY, task.task);
    assert!(receipt.changed.contains(&key));
    let agent = vault.owner_person().0;
    let wake = WakeArgs {
        agent,
        cause: Cause {
            kind: pack_tasks::kinds::TASK,
            row: key.clone(),
        },
        line: None,
        class: None,
        job: None,
        from: None,
    };
    let woken: Woken = vault.owner(dispatch::WAKE, &wake, place);
    let inbox = InboxArgs {
        agent,
        cursor: Vec::new(),
        size: None,
    };
    let page: InboxShown = vault.owner(dispatch::INBOX, &inbox, place);
    let [shown] = page.wakes.as_slice() else {
        panic!("one task wake")
    };
    assert_eq!(shown.wake, woken.wake);

    let upload = Upload {
        file: None,
        name: "results.txt".into(),
        media_type: "text/plain".into(),
        bytes: b"first".to_vec(),
        fork_from: None,
        made_from: None,
    };
    let first: Uploaded = vault.owner(files::UPLOAD, &upload, place);
    let cut = vault.now();
    vault.machine.later(1_000);
    let revise = Upload {
        file: Some(first.file),
        bytes: b"revised".to_vec(),
        ..upload
    };
    let last: Uploaded = vault.owner(files::UPLOAD, &revise, place);
    let file = pack_artifacts::file_key(first.file);
    let versions: Vec<VersionSeen> = vault.owner(
        files::VERSIONS,
        &ArtifactAsked {
            artifact: file.clone(),
        },
        place,
    );
    let verdicts = compare_plans(&mut vault, place, late, key.clone());

    let inputs = TimelineInputs {
        receipts: &[receipt],
        turns: &turns,
        wakes: &[WakeInput {
            shown,
            agent: inbox.agent,
        }],
        artifacts: &[ArtifactVersions {
            artifact: &file,
            versions: &versions,
        }],
        verdicts: &verdicts,
        runs: &[],
    };
    let history = project(&inputs);
    let json = serde_json::to_string(&history).unwrap();
    assert_eq!(json, serde_json::to_string(&project(&inputs)).unwrap());
    assert!(!json.contains("Early discussion"));
    assert_eq!(history.events.len(), 6);
    assert!(
        history
            .events
            .windows(2)
            .all(|pair| (pair[0].at, &pair[0].id) < (pair[1].at, &pair[1].id))
    );
    let turn_id = format!("talk_turn:{}", posted.turn.to_hex());
    assert_eq!(find_event(&history, &turn_id).at, turns[0].seen.row.at.0);

    // v1 represents a task by the shared external row key.
    let row = format!("ext:row:{}:{}", key.table, core_base::hex::encode(&key.key));
    let receipt_id = inputs.receipts[0].id.id().to_hex();
    assert!(
        history
            .edges
            .iter()
            .any(|e| e.id == format!("receipt_changed:gate_receipt:{receipt_id}->{row}"))
    );
    assert_eq!(
        only_edge(&history, EdgeKind::WakeCause).id,
        format!("wake_cause:{row}->dispatch_wake:{}", woken.wake.to_hex())
    );
    let before = history.at(cut);
    assert_eq!(before.artifact_heads[0].hash, first.hash.to_hex());
    assert!(before.experiment_heads.is_empty());
    let after = history.at(verdicts[0].at.0);
    assert_eq!(after.artifact_heads[0].hash, last.hash.to_hex());
    let chain = only_edge(&history, EdgeKind::BeforeVersion);
    assert_eq!(
        chain.from_event.as_ref(),
        Some(&before.artifact_heads[0].event_id)
    );
    assert_eq!(
        chain.to_event.as_ref(),
        Some(&after.artifact_heads[0].event_id)
    );
    assert_eq!(
        after.experiment_heads[0].verdict,
        verdicts[0].verdict.to_hex()
    );
    assert_eq!(
        after.experiment_heads[0].candidate,
        core_base::hex::encode(&verdicts[0].candidate)
    );

    // Only the member's own read receipt survives.
    let partial = project(&TimelineInputs {
        receipts: &[allowed],
        turns: &sighted_turns(&withheld),
        ..TimelineInputs::empty()
    });
    assert_eq!(partial.events.len(), 1);
    assert_eq!(partial.events[0].kind, EventKind::GateReceipt);
    assert_eq!(partial.clusters.len(), 1);
    assert!(partial.edges.is_empty());
    assert!(fork_restore_target(&partial, &turn_id).is_none());
    let now = partial.at(vault.now());
    assert!(now.artifact_heads.is_empty() && now.experiment_heads.is_empty());
    let json = serde_json::to_string(&partial).unwrap();
    for hidden in [
        posted.turn.to_hex(),
        room.to_hex(),
        woken.wake.to_hex(),
        last.hash.to_hex(),
        verdicts[0].verdict.to_hex(),
    ] {
        assert!(!json.contains(&hidden));
    }
}

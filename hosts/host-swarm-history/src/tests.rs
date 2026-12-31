//! Unit tests for the projector: adapters on the actual engine read types, marker rules,
//! causal edges, heads at T, dedup, clustering and the exact wire JSON shape.

use super::*;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_decls::grant::{Holder, HolderKind};
use core_gate::types::{CallId, Receipt, ReceiptEnd, ReceiptId};
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{BlobHash, RowKey};
use forms_artifacts::{VersionAsked, VersionSeen};
use forms_dispatch::{Cause, ChildStart, MessageClass, RunRef, SeatRun, WakeShown};
use forms_experiment_loop::{AxisKind, AxisMeasured, Scorer, Target, VerdictShown, VerdictWord};
use forms_talk::{
    End, ExchangeKind, ExchangePart, ExchangeRole, ExchangeRun, Turn, TurnMark, TurnSeen,
};

fn tid(n: u8) -> Id {
    let part: &[u8] = &[n];
    Id::of(Purpose::new("swarm.history.test"), &[part])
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
    Place {
        world: tid(id),
        facet: Axis::Whole,
        relationship: Axis::Whole,
        project: Axis::Whole,
    }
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

fn project_turns(turns: &[TurnSeen]) -> TimelineSnapshot {
    let inputs: Vec<TurnInput> = turns
        .iter()
        .map(|seen| TurnInput {
            seen,
            exchange: &[],
        })
        .collect();
    project(&TimelineInputs {
        turns: &inputs,
        ..TimelineInputs::empty()
    })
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
    assert_eq!(snapshot.wire_version, TIMELINE_WIRE_VERSION);
    assert_eq!(snapshot.range.from, None);
    assert_eq!(snapshot.range.through, None);
    assert_eq!(snapshot.input_counts, InputCounts::default());
    assert!(snapshot.events.is_empty());
    assert!(snapshot.clusters.is_empty());
    assert!(snapshot.edges.is_empty());
    assert!(snapshot.markers.is_empty());
}

#[test]
fn project_sorts_events_by_at_then_id() {
    let turns = [turn_seen(2, 1, 9, 200), turn_seen(1, 1, 9, 100)];
    let receipts = [receipt(5, 6, "notes.create", ReceiptEnd::Applied, 100)];
    let turn_inputs: Vec<TurnInput> = turns
        .iter()
        .map(|seen| TurnInput {
            seen,
            exchange: &[],
        })
        .collect();
    let snapshot = project(&TimelineInputs {
        receipts: &receipts,
        turns: &turn_inputs,
        ..TimelineInputs::empty()
    });
    assert_eq!(snapshot.events.len(), 3);
    // Same moment: gate_receipt id sorts before talk_turn id.
    assert_eq!(snapshot.events[0].kind, EventKind::GateReceipt);
    assert_eq!(snapshot.events[1].kind, EventKind::TalkTurn);
    assert_eq!(snapshot.events[2].at, 200);
    assert_eq!(snapshot.range.from, Some(100));
    assert_eq!(snapshot.range.through, Some(200));
}

#[test]
fn duplicate_turn_ids_keep_first_and_count_inputs() {
    let mut first = turn_seen(1, 1, 9, 100);
    first.row.addressed_to = vec![tid(31)];
    let mut second = turn_seen(1, 2, 8, 100);
    second.row.addressed_to = vec![tid(32)];
    let snapshot = project_turns(&[first, second]);
    assert_eq!(snapshot.input_counts.turns, 2);
    assert_eq!(snapshot.events.len(), 1);
    match &snapshot.events[0].refs {
        EventRefs::Talk(refs) => {
            assert_eq!(refs.room, tid_hex(1));
            assert_eq!(refs.addressed_to, vec![tid_hex(31)]);
        }
        other => panic!("expected talk refs, got {other:?}"),
    }
}

#[test]
fn talk_markers_from_mark_and_end_only() {
    let mut seen = turn_seen(1, 1, 9, 100);
    seen.row.mark = Some(TurnMark::JobEnd);
    seen.end = End::Incomplete;
    let snapshot = project_turns(&[seen]);
    assert_eq!(
        snapshot.events[0].markers,
        vec![Marker::Incomplete, Marker::JobEnd]
    );
    assert!(!snapshot.events[0].markers.contains(&Marker::Promotion));

    let mut carried = turn_seen(2, 1, 9, 110);
    carried.row.mark = Some(TurnMark::Carried);
    let snapshot = project_turns(&[carried]);
    assert_eq!(snapshot.events[0].markers, vec![Marker::Carried]);
    match &snapshot.events[0].refs {
        EventRefs::Talk(refs) => assert_eq!(refs.mark, Some(TalkMark::Carried)),
        other => panic!("expected talk refs, got {other:?}"),
    }
}

#[test]
fn promotion_marker_only_for_actual_promote_verbs() {
    let receipts = [
        receipt(1, 1, "lane.arm.promote", ReceiptEnd::Applied, 10),
        receipt(2, 2, "asr.adapter.promote", ReceiptEnd::Applied, 20),
        receipt(3, 3, "artifacts.publish", ReceiptEnd::Applied, 30),
        receipt(4, 4, "agentdef.save", ReceiptEnd::Applied, 40),
        receipt(5, 5, "experiment.advance", ReceiptEnd::Applied, 50),
        receipt(6, 6, "notes.promote", ReceiptEnd::Applied, 60),
    ];
    let mut job_end_turn = turn_seen(7, 1, 9, 70);
    job_end_turn.row.mark = Some(TurnMark::JobEnd);
    let turn_inputs = [TurnInput {
        seen: &job_end_turn,
        exchange: &[],
    }];
    let snapshot = project(&TimelineInputs {
        receipts: &receipts,
        turns: &turn_inputs,
        ..TimelineInputs::empty()
    });
    let promoted: Vec<&TimelineEvent> = snapshot
        .events
        .iter()
        .filter(|e| e.markers.contains(&Marker::Promotion))
        .collect();
    assert_eq!(promoted.len(), 2);
    assert_eq!(promoted[0].title, "lane.arm.promote");
    assert_eq!(promoted[1].title, "asr.adapter.promote");
    let job_end = find_event(&snapshot, &format!("talk_turn:{}", tid_hex(7)));
    assert!(!job_end.markers.contains(&Marker::Promotion));
    assert!(job_end.markers.contains(&Marker::JobEnd));
}

#[test]
fn rollback_marker_only_for_actual_rollback_verbs() {
    let receipts = [
        receipt(1, 1, "asr.adapter.back", ReceiptEnd::Applied, 10),
        receipt(2, 2, "pack.rollback", ReceiptEnd::Applied, 20),
        receipt(3, 3, "x.rollback_now", ReceiptEnd::Applied, 30),
        receipt(4, 4, "artifacts.version.restore", ReceiptEnd::Applied, 40),
        receipt(5, 5, "artifacts.unpublish", ReceiptEnd::Applied, 50),
    ];
    let snapshot = project(&TimelineInputs {
        receipts: &receipts,
        ..TimelineInputs::empty()
    });
    let rolled: Vec<&str> = snapshot
        .events
        .iter()
        .filter(|e| e.markers.contains(&Marker::Rollback))
        .map(|e| e.title.as_str())
        .collect();
    assert_eq!(rolled, vec!["asr.adapter.back", "pack.rollback"]);
}

#[test]
fn refused_and_held_receipt_markers() {
    let receipts = [
        receipt(1, 1, "notes.create", ReceiptEnd::Refused, 10),
        receipt(2, 2, "notes.create", ReceiptEnd::Held, 20),
        receipt(3, 3, "notes.create", ReceiptEnd::Applied, 30),
    ];
    let snapshot = project(&TimelineInputs {
        receipts: &receipts,
        ..TimelineInputs::empty()
    });
    assert_eq!(snapshot.events[0].markers, vec![Marker::Refused]);
    assert_eq!(snapshot.events[1].markers, vec![Marker::Held]);
    assert!(snapshot.events[2].markers.is_empty());
}

#[test]
fn receipt_refs_map_actual_receipt_fields() {
    let mut seen = receipt(1, 2, "notes.create", ReceiptEnd::Applied, 100);
    seen.actor = Holder {
        kind: HolderKind::Machine,
        id: tid(31),
    };
    seen.for_whom = Holder {
        kind: HolderKind::Pack,
        id: tid(32),
    };
    seen.place = place_world(33);
    seen.word = Some(Name::new("notes.created"));
    seen.changed = vec![rowkey("notes.note", b"key")];
    let event = event_from_receipt(&seen);
    assert_eq!(event.actor, Some(tid_hex(31)));
    assert_eq!(event.title, "notes.create");
    assert_eq!(event.summary, Some("notes.created".to_owned()));
    match &event.refs {
        EventRefs::Gate(refs) => {
            assert_eq!(refs.receipt, tid_hex(1));
            assert_eq!(refs.call, tid_hex(2));
            assert_eq!(refs.actor_kind, HolderKindWire::Machine);
            assert_eq!(refs.for_whom, tid_hex(32));
            assert_eq!(refs.for_whom_kind, HolderKindWire::Pack);
            assert_eq!(refs.machine, tid_hex(93));
            assert_eq!(refs.place_world, tid_hex(33));
            assert_eq!(refs.changed.len(), 1);
            assert_eq!(refs.changed[0].table, "notes.note");
            assert_eq!(refs.changed[0].key_hex, "6b6579");
            assert_eq!(refs.outer_call, None);
        }
        other => panic!("expected gate refs, got {other:?}"),
    }
}

#[test]
fn receipt_outer_edge_links_by_call_and_dangles() {
    let mut child = receipt(2, 22, "inner.call", ReceiptEnd::Applied, 20);
    child.outer = Some(CallId(tid(21)));
    let mut orphan = receipt(3, 23, "inner.call", ReceiptEnd::Applied, 30);
    orphan.outer = Some(CallId(tid(99)));
    let receipts = [
        receipt(1, 21, "outer.call", ReceiptEnd::Applied, 10),
        child,
        orphan,
    ];
    let snapshot = project(&TimelineInputs {
        receipts: &receipts,
        ..TimelineInputs::empty()
    });
    let edges = edges_of_kind(&snapshot, EdgeKind::ReceiptOuter);
    assert_eq!(edges.len(), 2);
    let linked = edges
        .iter()
        .find(|e| e.to_event.as_deref() == Some(format!("gate_receipt:{}", tid_hex(2)).as_str()))
        .expect("linked edge");
    assert_eq!(
        linked.from_event,
        Some(format!("gate_receipt:{}", tid_hex(1)))
    );
    let dangling = edges
        .iter()
        .find(|e| e.to_event.is_some() && e.from_event.is_none())
        .expect("dangling edge");
    assert!(dangling.id.contains(&format!("ext:{}", tid_hex(99))));
}

#[test]
fn receipt_changed_edges_resolve_artifact_cluster() {
    let artifact = rowkey("artifacts.file", b"a1");
    let versions = [version_seen(1, 10, "a.txt")];
    let groups = [ArtifactVersions {
        artifact: &artifact,
        versions: &versions,
    }];
    let mut seen = receipt(1, 1, "artifacts.revise", ReceiptEnd::Applied, 50);
    seen.changed = vec![rowkey("artifacts.file", b"a1"), rowkey("notes.note", b"n1")];
    let snapshot = project(&TimelineInputs {
        receipts: &[seen],
        artifacts: &groups,
        ..TimelineInputs::empty()
    });
    let edges = edges_of_kind(&snapshot, EdgeKind::ReceiptChanged);
    assert_eq!(edges.len(), 2);
    let to_artifact = edges
        .iter()
        .find(|e| e.to_cluster.starts_with("artifact:artifacts.file:"))
        .expect("artifact edge");
    assert!(to_artifact.from_cluster.starts_with("gate:"));
    let to_gate = edges
        .iter()
        .find(|e| e.to_cluster.starts_with("gate:"))
        .expect("gate edge");
    assert!(to_gate.id.contains("row:notes.note:6e31"));
}

#[test]
fn talk_follows_thread_regenerates_edges_link_turns() {
    let first = turn_seen(1, 1, 9, 10);
    let mut reply = turn_seen(2, 1, 9, 20);
    reply.row.follows = Some(tid(1));
    reply.row.thread = Some(tid(1));
    let mut regen = turn_seen(3, 1, 9, 30);
    regen.row.regenerates = Some(tid(1));
    let mut self_thread = turn_seen(4, 1, 9, 40);
    self_thread.row.thread = Some(tid(4));
    let snapshot = project_turns(&[first, reply, regen, self_thread]);
    let id1 = format!("talk_turn:{}", tid_hex(1));
    let id2 = format!("talk_turn:{}", tid_hex(2));
    let follows = edges_of_kind(&snapshot, EdgeKind::Follows);
    assert_eq!(follows.len(), 1);
    assert_eq!(follows[0].from_event, Some(id1.clone()));
    assert_eq!(follows[0].to_event, Some(id2.clone()));
    let thread = edges_of_kind(&snapshot, EdgeKind::Thread);
    assert_eq!(thread.len(), 1);
    assert_eq!(thread[0].from_event, Some(id1));
    let regen_edges = edges_of_kind(&snapshot, EdgeKind::Regenerates);
    assert_eq!(regen_edges.len(), 1);
    assert_eq!(
        regen_edges[0].to_event,
        Some(format!("talk_turn:{}", tid_hex(3)))
    );
}

#[test]
fn talk_answers_and_started_session_are_dangling_refs() {
    let mut seen = turn_seen(1, 1, 9, 10);
    seen.row.answers = Some(tid(77));
    seen.row.started_session = Some(tid(78));
    let snapshot = project_turns(&[seen]);
    let answers = edges_of_kind(&snapshot, EdgeKind::Answers);
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0].to_event, None);
    assert!(answers[0].id.contains(&format!("ext:{}", tid_hex(77))));
    let started = edges_of_kind(&snapshot, EdgeKind::StartedSession);
    assert_eq!(started.len(), 1);
    assert!(started[0].id.contains(&format!("ext:{}", tid_hex(78))));
    match &snapshot.events[0].refs {
        EventRefs::Talk(refs) => assert_eq!(refs.answers, Some(tid_hex(77))),
        other => panic!("expected talk refs, got {other:?}"),
    }
}

#[test]
fn exchange_preview_truncates_at_200_chars() {
    let seen = turn_seen(1, 1, 9, 10);
    let exchange = [ExchangeRun {
        role: ExchangeRole::Lead,
        parts: vec![
            ExchangePart {
                kind: ExchangeKind::Text,
                payload: "a".repeat(250),
                call_id: Some("c1".to_owned()),
                name: None,
            },
            ExchangePart {
                kind: ExchangeKind::ToolCall,
                payload: "{\"x\":1}".to_owned(),
                call_id: Some("c2".to_owned()),
                name: Some("notes.create".to_owned()),
            },
        ],
    }];
    let event = event_from_turn_seen(&seen, &exchange);
    match &event.refs {
        EventRefs::Talk(refs) => {
            assert_eq!(refs.exchange.len(), 1);
            assert_eq!(refs.exchange[0].role, ExchangeRoleWire::Lead);
            let text = &refs.exchange[0].parts[0];
            assert_eq!(text.kind, ExchangeKindWire::Text);
            assert_eq!(text.call_id.as_deref(), Some("c1"));
            assert_eq!(
                text.payload_preview.as_ref().map(|p| p.chars().count()),
                Some(200)
            );
            let tool = &refs.exchange[0].parts[1];
            assert_eq!(tool.kind, ExchangeKindWire::ToolCall);
            assert_eq!(tool.name.as_deref(), Some("notes.create"));
            assert_eq!(tool.payload_preview.as_deref(), Some("{\"x\":1}"));
        }
        other => panic!("expected talk refs, got {other:?}"),
    }
}

#[test]
fn wake_event_maps_class_cause_and_cause_edge() {
    let wake = wake_shown(1, 100);
    let wakes = [WakeInput {
        shown: &wake,
        agent: tid(7),
    }];
    let snapshot = project(&TimelineInputs {
        wakes: &wakes,
        ..TimelineInputs::empty()
    });
    let event = &snapshot.events[0];
    assert_eq!(event.summary, Some("follow_up".to_owned()));
    match &event.refs {
        EventRefs::Dispatch(refs) => {
            assert_eq!(refs.wake, Some(tid_hex(1)));
            assert_eq!(refs.agent, tid_hex(7));
            assert_eq!(refs.cause_kind, "talk.turn");
            assert_eq!(
                refs.cause_row.as_ref().map(|r| r.table.as_str()),
                Some("talk.turn")
            );
            assert_eq!(refs.cls, Some(MessageClassWire::FollowUp));
        }
        other => panic!("expected dispatch refs, got {other:?}"),
    }
    let edges = edges_of_kind(&snapshot, EdgeKind::WakeCause);
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].from_event, None);
    assert_eq!(edges[0].to_event, Some(event.id.clone()));
    assert!(edges[0].id.contains("row:talk.turn:"));
    assert_eq!(edges[0].from_cluster, event.cluster_id);
}

#[test]
fn wake_cause_edge_resolves_artifact_cluster_when_cause_is_artifact() {
    let artifact = rowkey("artifacts.file", b"a1");
    let versions = [version_seen(1, 10, "a.txt")];
    let groups = [ArtifactVersions {
        artifact: &artifact,
        versions: &versions,
    }];
    let mut wake = wake_shown(1, 100);
    wake.cause.row = rowkey("artifacts.file", b"a1");
    let snapshot = project(&TimelineInputs {
        wakes: &[WakeInput {
            shown: &wake,
            agent: tid(7),
        }],
        artifacts: &groups,
        ..TimelineInputs::empty()
    });
    let edges = edges_of_kind(&snapshot, EdgeKind::WakeCause);
    assert_eq!(edges.len(), 1);
    assert!(
        edges[0]
            .from_cluster
            .starts_with("artifact:artifacts.file:")
    );
    assert!(edges[0].to_cluster.starts_with("agent:"));
}

#[test]
fn run_events_label_agent_and_child_runs() {
    let plain = seat_run_agent(3);
    let event = event_from_run(&plain, Moment(500));
    assert_eq!(event.id, format!("dispatch_run:{}", tid_hex(78)));
    assert_eq!(event.title, "run agent-3");
    match &event.refs {
        EventRefs::Dispatch(refs) => {
            assert_eq!(refs.run_label.as_deref(), Some("agent-3"));
            assert_eq!(refs.definition, None);
            assert_eq!(refs.wake, None);
        }
        other => panic!("expected dispatch refs, got {other:?}"),
    }

    let mut child_run = seat_run_agent(4);
    child_run.run = RunRef::Child {
        asker: tid(1),
        child: tid(2),
    };
    child_run.child = Some(ChildStart {
        definition: tid(60),
        version: 1,
        need: Name::new("worker"),
        prompt: rowkey("skills.skill", b"prompt"),
        narrowing: None,
        parent: None,
    });
    let child_event = event_from_run(&child_run, Moment(600));
    let expected_label = format!("child-{}", tid_hex(2).chars().take(12).collect::<String>());
    assert_eq!(child_event.title, format!("run {expected_label}"));
    match &child_event.refs {
        EventRefs::Dispatch(refs) => assert_eq!(refs.definition, Some(tid_hex(60))),
        other => panic!("expected dispatch refs, got {other:?}"),
    }
}

#[test]
fn artifact_version_chain_edges_before_and_made_from() {
    let artifact_a = rowkey("artifacts.file", b"a");
    let artifact_b = rowkey("artifacts.file", b"b");
    let mut v3 = version_seen(3, 30, "a3.txt");
    v3.before = Some(2);
    v3.made_from = Some(VersionAsked {
        artifact: rowkey("artifacts.file", b"b"),
        version: 1,
    });
    let versions_a = [
        version_seen(1, 10, "a1.txt"),
        version_seen(2, 20, "a2.txt"),
        v3,
    ];
    let versions_b = [version_seen(1, 5, "b1.txt")];
    let groups = [
        ArtifactVersions {
            artifact: &artifact_a,
            versions: &versions_a,
        },
        ArtifactVersions {
            artifact: &artifact_b,
            versions: &versions_b,
        },
    ];
    let snapshot = project(&TimelineInputs {
        artifacts: &groups,
        ..TimelineInputs::empty()
    });
    let before_edges = edges_of_kind(&snapshot, EdgeKind::BeforeVersion);
    assert_eq!(before_edges.len(), 2);
    let made = edges_of_kind(&snapshot, EdgeKind::MadeFrom);
    assert_eq!(made.len(), 1);
    assert!(
        made[0]
            .from_cluster
            .starts_with("artifact:artifacts.file:62")
    );
    assert!(made[0].to_event.as_deref().unwrap_or("").ends_with(":v3"));
}

#[test]
fn artifact_heads_at_picks_greatest_written_then_version() {
    let artifact = rowkey("artifacts.file", b"a");
    let mut v3 = version_seen(3, 30, "a3.txt");
    v3.archived = true;
    let versions = [
        version_seen(1, 10, "a1.txt"),
        version_seen(2, 20, "a2.txt"),
        v3,
    ];
    let groups = [ArtifactVersions {
        artifact: &artifact,
        versions: &versions,
    }];
    let snapshot = project(&TimelineInputs {
        artifacts: &groups,
        ..TimelineInputs::empty()
    });
    let at25 = artifact_heads_at(&snapshot.events, 25);
    assert_eq!(at25.len(), 1);
    assert_eq!(at25[0].version, 2);
    assert!(!at25[0].archived);
    let at30 = snapshot.at(30).artifact_heads;
    assert_eq!(at30[0].version, 3);
    assert!(at30[0].archived);
    assert!(artifact_heads_at(&snapshot.events, 9).is_empty());
    assert_eq!(artifact_heads_at(&snapshot.events, 10)[0].version, 1);
}

#[test]
fn experiment_markers_winner_loser_voided() {
    let verdicts = [
        verdict_shown(1, 9, VerdictWord::Better, 10, false, 1, 9),
        verdict_shown(2, 9, VerdictWord::Tradeoff, 20, false, 2, 9),
        verdict_shown(3, 9, VerdictWord::Better, 30, true, 3, 9),
        verdict_shown(4, 9, VerdictWord::Unknown, 40, false, 4, 9),
    ];
    let snapshot = project(&TimelineInputs {
        verdicts: &verdicts,
        ..TimelineInputs::empty()
    });
    assert_eq!(snapshot.events[0].markers, vec![Marker::ExperimentWinner]);
    assert_eq!(snapshot.events[1].markers, vec![Marker::ExperimentLoser]);
    assert_eq!(snapshot.events[2].markers, vec![Marker::Voided]);
    assert_eq!(snapshot.events[3].markers, vec![Marker::ExperimentLoser]);
    assert_eq!(snapshot.events[0].actor, None);
}

#[test]
fn experiment_heads_at_latest_including_voided_tie_breaks_by_event_id() {
    let verdicts = [
        verdict_shown(1, 9, VerdictWord::Better, 10, false, 1, 9),
        verdict_shown(2, 9, VerdictWord::Better, 20, true, 2, 9),
    ];
    let snapshot = project(&TimelineInputs {
        verdicts: &verdicts,
        ..TimelineInputs::empty()
    });
    let heads = experiment_heads_at(&snapshot.events, 25);
    assert_eq!(heads.len(), 1);
    assert!(heads[0].voided);
    assert_eq!(heads[0].at, 20);

    let tied = [
        verdict_shown(1, 9, VerdictWord::Better, 10, false, 1, 9),
        verdict_shown(2, 9, VerdictWord::NotBetter, 10, false, 2, 9),
    ];
    let tied_snapshot = project(&TimelineInputs {
        verdicts: &tied,
        ..TimelineInputs::empty()
    });
    let expected = tied_snapshot
        .events
        .iter()
        .map(|e| e.id.clone())
        .max()
        .unwrap();
    let tied_heads = experiment_heads_at(&tied_snapshot.events, 10);
    assert_eq!(tied_heads[0].event_id, expected);
}

#[test]
fn experiment_refs_map_actual_verdict_fields() {
    let seen = verdict_shown(1, 9, VerdictWord::NotBetter, 100, false, 7, 9);
    let event = event_from_verdict(&seen);
    assert_eq!(event.title, "verdict not_better");
    match &event.refs {
        EventRefs::Experiment(refs) => {
            assert_eq!(refs.campaign, tid_hex(9));
            assert_eq!(refs.verdict, tid_hex(1));
            assert_eq!(refs.candidate, core_base::hex::encode(&[7u8; 32]));
            assert_eq!(refs.incumbent, core_base::hex::encode(&[9u8; 32]));
            assert_eq!(refs.target_filler, "skills");
            assert_eq!(refs.target_thing.table, "skills.skill");
            assert_eq!(refs.goal.table, "experiment.goal");
            assert_eq!(refs.goal_revision, 1);
            assert_eq!(refs.axes.len(), 1);
            assert_eq!(refs.axes[0].before_ppm, 100);
            assert_eq!(refs.axes[0].after_ppm, 200);
            assert_eq!(refs.axes[0].kind, AxisKindWire::Primary);
            assert_eq!(refs.cases, 10);
            assert_eq!(refs.scored, 10);
        }
        other => panic!("expected experiment refs, got {other:?}"),
    }
}

#[test]
fn candidate_vs_incumbent_edge_links_source_verdict() {
    let verdicts = [
        verdict_shown(1, 9, VerdictWord::Better, 10, false, 7, 9),
        verdict_shown(2, 9, VerdictWord::Better, 20, false, 8, 7),
    ];
    let snapshot = project(&TimelineInputs {
        verdicts: &verdicts,
        ..TimelineInputs::empty()
    });
    let edges = edges_of_kind(&snapshot, EdgeKind::CandidateVsIncumbent);
    assert_eq!(edges.len(), 2);
    let linked = edges
        .iter()
        .find(|e| e.to_event.is_some())
        .expect("linked edge");
    assert_eq!(
        linked.from_event,
        Some(format!("experiment_verdict:{}", tid_hex(2)))
    );
    assert_eq!(
        linked.to_event,
        Some(format!("experiment_verdict:{}", tid_hex(1)))
    );
    let dangling = edges
        .iter()
        .find(|e| e.to_event.is_none())
        .expect("dangling edge");
    assert!(
        dangling
            .id
            .contains(&format!("ext:{}", core_base::hex::encode(&[9u8; 32])))
    );
}

#[test]
fn runs_link_only_the_wakes_they_carried() {
    let wake = wake_shown(1, 100);
    let mut run = seat_run_agent(1);
    run.wakes.push(forms_dispatch::WakeCarried {
        wake: wake.wake,
        cause: wake.cause.clone(),
        class: wake.class,
        caused_by: tid(99),
    });
    let snapshot = project(&TimelineInputs {
        wakes: &[WakeInput {
            shown: &wake,
            agent: run.agent,
        }],
        runs: &[RunInput {
            run: &run,
            at: Moment(150),
        }],
        ..TimelineInputs::empty()
    });
    assert_eq!(edges_of_kind(&snapshot, EdgeKind::CarriedWake).len(), 1);
    assert!(
        snapshot
            .at(120)
            .edges
            .iter()
            .all(|e| e.kind != EdgeKind::CarriedWake)
    );
    let edges = edges_of_kind(&snapshot, EdgeKind::CarriedWake);
    assert_eq!(edges[0].from_event.as_ref(), Some(&snapshot.events[0].id));
    assert_eq!(edges[0].to_event.as_ref(), Some(&snapshot.events[1].id));
}

#[test]
fn incumbent_never_links_a_different_campaign_or_a_later_verdict() {
    let verdicts = [
        verdict_shown(1, 8, VerdictWord::Better, 10, false, 7, 9),
        verdict_shown(2, 9, VerdictWord::Better, 20, false, 8, 7),
        verdict_shown(3, 9, VerdictWord::Better, 30, false, 7, 9),
    ];
    let snapshot = project(&TimelineInputs {
        verdicts: &verdicts,
        ..TimelineInputs::empty()
    });
    assert_eq!(snapshot.edges.len(), 3);
    assert!(snapshot.edges.iter().all(|edge| edge.to_event.is_none()));
}

#[test]
fn snapshot_at_recomputes_clusters_edges_and_heads() {
    let mut second = turn_seen(2, 1, 9, 20);
    second.row.follows = Some(tid(1));
    let turns = [turn_seen(1, 1, 9, 10), second];
    let turn_inputs: Vec<TurnInput> = turns
        .iter()
        .map(|seen| TurnInput {
            seen,
            exchange: &[],
        })
        .collect();
    let artifact = rowkey("artifacts.file", b"a");
    let versions = [version_seen(1, 15, "a1.txt"), version_seen(2, 25, "a2.txt")];
    let groups = [ArtifactVersions {
        artifact: &artifact,
        versions: &versions,
    }];
    let mut seen_receipt = receipt(1, 1, "artifacts.revise", ReceiptEnd::Applied, 30);
    seen_receipt.changed = vec![rowkey("artifacts.file", b"a")];
    let snapshot = project(&TimelineInputs {
        receipts: &[seen_receipt],
        turns: &turn_inputs,
        artifacts: &groups,
        ..TimelineInputs::empty()
    });
    let at20 = snapshot.at(20);
    assert_eq!(at20.events.len(), 3);
    let room = at20
        .clusters
        .iter()
        .find(|c| c.kind == ClusterKind::Room)
        .expect("room cluster");
    assert_eq!(room.event_count, 2);
    assert_eq!(room.first_at, Some(10));
    assert_eq!(room.last_at, Some(20));
    assert_eq!(at20.artifact_heads.len(), 1);
    assert_eq!(at20.artifact_heads[0].version, 1);
    assert!(at20.edges.iter().any(|e| e.kind == EdgeKind::Follows));
    assert!(
        !at20
            .edges
            .iter()
            .any(|e| e.kind == EdgeKind::ReceiptChanged)
    );
    assert!(
        snapshot
            .at(30)
            .edges
            .iter()
            .any(|e| e.kind == EdgeKind::ReceiptChanged)
    );
}

#[test]
fn clusters_group_events_by_room_agent_artifact_campaign_gate() {
    let turns = [turn_seen(1, 1, 9, 10)];
    let turn_inputs: Vec<TurnInput> = turns
        .iter()
        .map(|seen| TurnInput {
            seen,
            exchange: &[],
        })
        .collect();
    let wake = wake_shown(1, 20);
    let wakes = [WakeInput {
        shown: &wake,
        agent: tid(7),
    }];
    let artifact = rowkey("artifacts.file", b"a");
    let versions = [
        version_seen(1, 30, "old.txt"),
        version_seen(2, 40, "new.txt"),
    ];
    let groups = [ArtifactVersions {
        artifact: &artifact,
        versions: &versions,
    }];
    let verdicts = [verdict_shown(1, 9, VerdictWord::Better, 50, false, 1, 9)];
    let receipts = [receipt(1, 1, "notes.create", ReceiptEnd::Applied, 60)];
    let snapshot = project(&TimelineInputs {
        receipts: &receipts,
        turns: &turn_inputs,
        wakes: &wakes,
        artifacts: &groups,
        verdicts: &verdicts,
        ..TimelineInputs::empty()
    });
    assert_eq!(snapshot.clusters.len(), 5);
    let by_kind = |kind: ClusterKind| {
        snapshot
            .clusters
            .iter()
            .find(|c| c.kind == kind)
            .expect("cluster")
            .clone()
    };
    let room = by_kind(ClusterKind::Room);
    assert_eq!(room.room, Some(tid_hex(1)));
    assert_eq!(room.event_count, 1);
    let agent = by_kind(ClusterKind::Agent);
    assert_eq!(agent.agent, Some(tid_hex(7)));
    let artifact_cluster = by_kind(ClusterKind::Artifact);
    assert_eq!(artifact_cluster.event_count, 2);
    assert_eq!(artifact_cluster.label, "new.txt");
    assert_eq!(artifact_cluster.first_at, Some(30));
    assert_eq!(artifact_cluster.last_at, Some(40));
    let campaign = by_kind(ClusterKind::Campaign);
    assert_eq!(campaign.campaign, Some(tid_hex(9)));
    let cluster = by_kind(ClusterKind::Gate);
    assert_eq!(cluster.machine, Some(tid_hex(93)));
}

#[test]
fn fork_restore_target_names_event_and_artifact_only() {
    let artifact = rowkey("artifacts.file", b"a");
    let versions = [version_seen(2, 20, "a2.txt")];
    let groups = [ArtifactVersions {
        artifact: &artifact,
        versions: &versions,
    }];
    let turns = [turn_seen(1, 1, 9, 10)];
    let turn_inputs: Vec<TurnInput> = turns
        .iter()
        .map(|seen| TurnInput {
            seen,
            exchange: &[],
        })
        .collect();
    let snapshot = project(&TimelineInputs {
        turns: &turn_inputs,
        artifacts: &groups,
        ..TimelineInputs::empty()
    });
    let artifact_event_id = "artifact_version:artifacts.file:61:v2".to_owned();
    let target = fork_restore_target(&snapshot, &artifact_event_id).expect("artifact target");
    assert_eq!(target.at, 20);
    let artifact_target = target.artifact.expect("artifact named");
    assert_eq!(artifact_target.version, 2);
    assert_eq!(artifact_target.hash, core_base::hex::encode(&[2u8; 32]));
    let talk_target =
        fork_restore_target(&snapshot, &format!("talk_turn:{}", tid_hex(1))).expect("talk target");
    assert_eq!(talk_target.artifact, None);
    assert_eq!(fork_restore_target(&snapshot, "talk_turn:missing"), None);
}

#[test]
fn snapshot_markers_list_matches_event_markers() {
    let receipts = [receipt(1, 1, "lane.arm.promote", ReceiptEnd::Refused, 10)];
    let mut seen = turn_seen(2, 1, 9, 20);
    seen.row.mark = Some(TurnMark::JobEnd);
    let snapshot = project(&TimelineInputs {
        receipts: &receipts,
        ..TimelineInputs::empty()
    });
    assert_eq!(snapshot.markers.len(), 1);
    assert_eq!(snapshot.markers[0].kind, Marker::Refused);
    assert_eq!(snapshot.markers[0].label, "refused");
    assert_eq!(snapshot.markers[0].at, 10);

    let with_turn = project_turns(&[seen]);
    assert_eq!(with_turn.markers.len(), 1);
    assert_eq!(with_turn.markers[0].kind, Marker::JobEnd);
    assert_eq!(with_turn.markers[0].label, "job_end");
}

#[test]
fn titles_and_ids_are_deterministic_templates() {
    let receipt_event =
        event_from_receipt(&receipt(5, 6, "notes.create", ReceiptEnd::Applied, 100));
    assert_eq!(receipt_event.id, format!("gate_receipt:{}", tid_hex(5)));
    assert_eq!(receipt_event.title, "notes.create");
    assert_eq!(receipt_event.summary, Some("applied".to_owned()));
    let turn_event = event_from_turn_seen(&turn_seen(7, 1, 9, 100), &[]);
    assert_eq!(turn_event.id, format!("talk_turn:{}", tid_hex(7)));
    assert_eq!(
        turn_event.title,
        format!("turn {}", tid_hex(7).chars().take(12).collect::<String>())
    );
    assert_eq!(turn_event.summary, Some("complete".to_owned()));
    let verdict_event =
        event_from_verdict(&verdict_shown(3, 9, VerdictWord::Better, 100, false, 1, 9));
    assert_eq!(verdict_event.title, "verdict better");
    let wake_event = event_from_wake(&wake_shown(4, 100), tid(7));
    assert_eq!(wake_event.title, "talk.turn");
}

#[test]
fn wire_json_is_snake_case_hex_and_round_trips() {
    let mut seen = turn_seen(1, 1, 9, 10);
    seen.row.mark = Some(TurnMark::JobEnd);
    let turn_inputs = [TurnInput {
        seen: &seen,
        exchange: &[],
    }];
    let receipts = [receipt(2, 3, "lane.arm.promote", ReceiptEnd::Applied, 20)];
    let wake = wake_shown(4, 30);
    let wakes = [WakeInput {
        shown: &wake,
        agent: tid(7),
    }];
    let run_owned = seat_run_agent(3);
    let runs_owned = [RunInput {
        run: &run_owned,
        at: Moment(40),
    }];
    let artifact = rowkey("artifacts.file", b"a");
    let versions = [version_seen(1, 50, "a.txt")];
    let groups = [ArtifactVersions {
        artifact: &artifact,
        versions: &versions,
    }];
    let verdicts = [verdict_shown(5, 9, VerdictWord::NotBetter, 60, false, 1, 9)];
    let snapshot = project(&TimelineInputs {
        receipts: &receipts,
        turns: &turn_inputs,
        wakes: &wakes,
        runs: &runs_owned,
        artifacts: &groups,
        verdicts: &verdicts,
    });
    let text = serde_json::to_string(&snapshot).expect("serialize");
    assert!(text.contains("\"wire_version\":1"), "{text}");
    assert!(text.contains("\"kind\":\"gate_receipt\""), "{text}");
    assert!(text.contains("\"kind\":\"talk_turn\""), "{text}");
    assert!(text.contains("\"mark\":\"job_end\""), "{text}");
    assert!(text.contains("\"cls\":\"follow_up\""), "{text}");
    assert!(text.contains("\"word\":\"not_better\""), "{text}");
    assert!(text.contains("\"promotion\""), "{text}");
    assert!(
        text.contains(&format!("\"turn\":\"{}\"", tid_hex(1))),
        "{text}"
    );
    assert!(text.contains("\"table\":\"artifacts.file\""), "{text}");
    assert!(!text.contains("\"hash\":["), "{text}");
    let back: TimelineSnapshot = serde_json::from_str(&text).expect("deserialize");
    assert_eq!(back, snapshot);
}

// Exercise the real target port, not a locally constructed VerdictShown. The
// test clock and the words-only plans keep wall time out of the comparison.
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
    use serde_json::json;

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
            exchange: read
                .exchange
                .as_ref()
                .map_or(&[][..], |runs| runs.as_slice()),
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

    // v1 represents a task by the shared external row key, not a synthetic event.
    let row = format!("ext:row:{}:{}", key.table, core_base::hex::encode(&key.key));
    let receipt_id = inputs.receipts[0].id.id().to_hex();
    assert!(
        history
            .edges
            .iter()
            .any(|e| e.id == format!("receipt_changed:gate_receipt:{receipt_id}->{row}"))
    );
    assert_eq!(
        edges_of_kind(&history, EdgeKind::WakeCause)[0].id,
        format!("wake_cause:{row}->dispatch_wake:{}", woken.wake.to_hex())
    );
    let before = history.at(cut);
    assert_eq!(before.artifact_heads[0].hash, first.hash.to_hex());
    assert!(before.experiment_heads.is_empty());
    let after = history.at(verdicts[0].at.0);
    assert_eq!(after.artifact_heads[0].hash, last.hash.to_hex());
    let chain = edges_of_kind(&history, EdgeKind::BeforeVersion);
    assert_eq!(
        chain[0].from_event.as_ref(),
        Some(&before.artifact_heads[0].event_id)
    );
    assert_eq!(
        chain[0].to_event.as_ref(),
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

    // Only the member's own read receipt survives, not a turn, inferred
    // activity, or heads from another reader's inputs.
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

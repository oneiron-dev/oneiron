//! Only a complete, visible head can open a room run. The send must use that
//! same turn after a later post, a held request, and a reopen.
use crate::seat_window_support::room::Room;
use crate::seat_window_support::{
    AgentSeat, CliReply, DoorSession, SEAT_PACKS, SeatWindowVault, count_table, linked, scan_table,
    test_id, text_joined,
};
use core_memory::lineage_of;
use core_pack_api::base::{fingerprint::Id, register::Name};
use core_pack_api::rows::{
    conversation::{TABLE_MESSAGE, TABLE_TURN},
    scope::{Axis, Place},
    store::RowKey,
};
use core_pack_api::{FormNames, named_by};
use host_node::forms::Forms;
use pack_agent_dispatch::forms::{Advance, AdvanceRequest, AdvanceWake, Advanced, Cause, SeatEnd};
use pack_agent_dispatch::{
    kinds::CURSOR,
    room_run_id,
    verbs::{ADVANCE, WAKE},
};
use pack_agent_loop::forms::{
    Cause as LoopCause, MessageClass, Part, RunRef, SeatRun, StepEnd, StepPart, StepRow,
    WakeCarried, Window, WindowAsked, WindowPartName,
};
use pack_agent_loop::{kinds::STEP, verbs::WINDOW};
use pack_model_routing::forms::Role::{System, User};
use pack_talk::forms::{
    End::{Complete, Incomplete},
    Posted,
};
use pack_talk::kept_forms::{message_row_key, turn_row_key};
use proofs_host::{Host, program::read};
use serde_json::json;
use std::collections::BTreeSet;

const PARTS: [&str; 3] = [
    "Amber-part-one-",
    "cobalt-part-two-",
    "vermilion-part-three-8419.",
];
const ROOT: &str = "root-branch-anchor-1101";
const EARLIER: &str = "earlier-main-turn-2202";
const SIBLING: &str = "old-fork-sibling-3303";
const THREAD: &str = "unrelated-thread-reply-4404";
const INTERRUPTED: &str = "incomplete-interrupted-5505";
const LATER: &str = "unrelated-later-post-9999";

fn verify_forms_and_declarations() {
    let home = linked::linked();
    let core = core_gate::tables::core_decl().unwrap();
    let forms = Forms::of(&core, &home.compiled, &home.forms);
    let dispatch = pack_agent_dispatch::declaration();
    let mut names = FormNames::default();
    pack_agent_dispatch::forms(&mut names);
    names.against(&dispatch).unwrap();
    let schema = forms
        .schema(&pack_agent_dispatch::forms::names::ADVANCE)
        .unwrap()
        .to_string();
    assert!(
        schema.contains("\"Room\"") && schema.contains("\"wake\""),
        "{schema}"
    );
    let talk = Forms::walked(&[pack_talk::forms]);
    for name in named_by(&pack_talk::declaration()) {
        assert_eq!(forms.schema(&name), talk.schema(&name));
    }
    for decl in [dispatch, pack_agent_loop::declaration()] {
        let actual: BTreeSet<_> = decl
            .grant_asked
            .powers
            .iter()
            .map(Name::as_str)
            .filter(|power| power.starts_with("talk."))
            .collect();
        assert_eq!(
            actual,
            [
                "talk.read.room",
                "talk.read.turn",
                "talk.read.span",
                "talk.turn.post"
            ]
            .into(),
            "{}",
            decl.name
        );
    }

    let (room, turn) = (test_id("schema-room"), test_id("schema-turn"));
    let body = json!({"wake":{"Room":{"room":room,"turn":turn}},"expected":0});
    let request = AdvanceRequest {
        wake: AdvanceWake::Room { room, turn },
        expected: 0,
        facet_id: None,
    };
    assert_eq!(read::<AdvanceRequest>(&body), request);
    assert_eq!(json!(request), body);
    let kind = Name::new("tasks.fact");
    let row = RowKey::by_id(kind.clone(), test_id("fact-legacy"));
    let legacy = Advance {
        cause: Cause { kind, row },
        expected: 2,
    };
    assert_eq!(
        read::<AdvanceRequest>(&json!(legacy)),
        AdvanceRequest::from(legacy)
    );
    assert!(serde_json::from_value::<AdvanceRequest>(json!({"expected":0})).is_err());
}

fn refused(label: &str, reply: CliReply) {
    assert!(reply.is_refused(), "{label}: {reply:?}");
}

fn landed(reply: CliReply, run: Id, count: u64) -> u64 {
    assert!(reply.is_done(), "{reply:?}");
    let done: Advanced = reply.decode_output();
    assert_eq!((done.run, done.landed), (run, count));
    let SeatEnd::Parked { after_ms, .. } = done.seat.end else {
        panic!("{:?}", done.seat)
    };
    after_ms
}

fn counts(host: &Host) -> [usize; 2] {
    [TABLE_TURN, TABLE_MESSAGE].map(|table| count_table(host, &table))
}

fn check_steps(host: &Host, run: Id, sources: &BTreeSet<RowKey>, closed: bool) {
    let snap = host.gate().store_snapshot();
    let steps = scan_table(host, &STEP);
    assert_eq!(steps.len(), if closed { 2 } else { 1 });
    let mut opened = 0;
    for (key, row) in steps {
        let step: StepRow = row.read_in_form().unwrap();
        assert_eq!(step.run, run);
        let key = RowKey::new(STEP, key);
        assert_eq!(&lineage_of(&snap, &key).unwrap().written_from, sources);
        match step.part {
            StepPart::Opened(_) => opened += 1,
            StepPart::Closed(part) => assert_eq!(part.end, StepEnd::Unreadable),
            other => panic!("unexpected part {other:?}"),
        }
    }
    assert_eq!(opened, 1);
}

// A follow-up addressed to the final fragment must still resolve the containing turn.
fn message_window(
    door: &DoorSession<'_>,
    seat: &AgentSeat,
    owner: Id,
    room: Room,
    wake: &Posted,
    sources: &BTreeSet<RowKey>,
) {
    let row = message_row_key(room.id, wake.turn, *wake.messages.last().unwrap());
    let run = SeatRun {
        run: RunRef::OfAgent {
            agent: seat.person,
            n: 0,
        },
        id: test_id("window-msg-cause-run"),
        agent: seat.person,
        landed: 0,
        wakes: vec![WakeCarried {
            wake: test_id("window-msg-cause-wake"),
            cause: LoopCause {
                kind: TABLE_MESSAGE,
                row,
            },
            class: MessageClass::FollowUp,
            caused_by: owner,
        }],
        line: None,
        recipe: None,
        wrap_at: None,
        child: None,
        left: None,
        facet_id: None,
        model_slot: None,
    };
    let reply = door.cli_call_raw(seat, WINDOW.as_str(), room.place, &WindowAsked { run });
    assert!(reply.is_done(), "{reply:?}");
    let window: Window = reply.decode_output();
    let turn = window
        .parts
        .iter()
        .find(|p| p.part == WindowPartName::NewTurn)
        .unwrap();
    assert_eq!(&turn.rows.iter().cloned().collect::<BTreeSet<_>>(), sources);
    let text: String = window
        .messages
        .into_iter()
        .flat_map(|message| message.parts)
        .filter_map(|part| match part {
            Part::Text { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert!(text.contains(&PARTS.concat()), "{text}");
}

#[test]
fn room_wake_reads_the_committed_turn() {
    verify_forms_and_declarations();
    let vault = SeatWindowVault::new("world-room-wake-seat", 200_000);
    let place = vault.place;
    let mut host = vault.open();
    let (seat, outsider, room, stale, wake) = vault.serve(&mut host, |door| {
        door.install(SEAT_PACKS);
        door.configure_scripted_model(place);
        let seat = door.enrol_agent("room-seat", place, &[WAKE, ADVANCE, WINDOW]);
        let outsider = door.enrol_agent("room-outsider", place, &[WAKE, ADVANCE]);
        let room = Room::new(door, place);
        room.add(door, &seat, "Full");
        let root = room.post(door, None, None, Complete, &[ROOT]).turn;
        let earlier = room.post(door, Some(root), None, Complete, &[EARLIER]).turn;
        let sibling = room.post(door, Some(root), None, Complete, &[SIBLING]);
        let thread = room.post(door, Some(root), Some(root), Complete, &[THREAD]);
        assert!(!sibling.head_moved && !thread.head_moved);
        let inc = room.post(door, Some(earlier), None, Incomplete, &[INTERRUPTED]);
        assert_eq!(inc.head, Some(inc.turn));
        let label = "refuse-incomplete-head";
        refused(label, room.advance(door, &seat, inc.turn, 0, label));
        let wake = room.post(door, Some(inc.turn), None, Complete, &PARTS);
        assert_eq!(wake.head, Some(wake.turn));
        assert_eq!(wake.messages.len(), 3);
        let stale = [
            ("old-branch", sibling.turn),
            ("earlier-root", root),
            ("unrelated-thread", thread.turn),
            ("incomplete-turn", inc.turn),
        ];
        (seat, outsider, room, stale, wake)
    });
    let unopened = |host: &Host| {
        assert_eq!(count_table(host, &CURSOR), 0);
        assert_eq!(count_table(host, &STEP), 0);
        assert_eq!(vault.slot.call_count(), 0);
    };
    unopened(&host);
    let before = counts(&host);
    let turn = wake.turn;
    let run = room_run_id(&seat.person, &place, &room.id, &turn);
    let mut sources = BTreeSet::from([turn_row_key(room.id, turn)]);
    sources.extend(
        wake.messages
            .iter()
            .map(|msg| message_row_key(room.id, turn, *msg)),
    );
    assert_eq!(sources.len(), 4);

    vault.serve(&mut host, |door| {
        for (label, id) in stale {
            refused(label, room.advance(door, &seat, id, 0, label));
        }
        let elsewhere = Room {
            place: Place::whole_world(test_id("other-world-place")),
            ..room
        };
        for (label, at, who, n) in [
            ("outsider-room", room, &outsider, 0),
            ("wrong-place", elsewhere, &seat, 0),
            ("nonzero-start", room, &seat, 1),
        ] {
            refused(label, at.advance(door, who, turn, n, label));
        }
        for (field, value) in [
            ("words", json!("caller-injected-words")),
            ("history", json!(["caller-injected-history"])),
        ] {
            let mut body = json!(room.request(turn, 0));
            body[field] = value;
            assert!(serde_json::from_value::<AdvanceRequest>(body.clone()).is_err());
            let reply =
                door.cli_advance_stdin(&seat, place, &body, Some(&format!("injected-{field}")));
            assert_eq!(reply.status_code, Some(1), "{field}: {reply:?}");
        }
    });
    unopened(&host);

    vault.serve(&mut host, |door| {
        let first = room.advance(door, &seat, turn, 0, "room-try-0");
        assert_eq!(landed(first, run, 1), 0);
        assert_eq!(vault.slot.call_count(), 0);
        refused(
            "replay",
            room.advance(door, &seat, turn, 0, "room-try-0-replay"),
        );
    });
    assert_eq!(counts(&host), before);
    let cursors = scan_table(&host, &CURSOR);
    let [(key, row)] = cursors.as_slice() else {
        panic!("expected a single cursor")
    };
    let text = String::from_utf8_lossy(&row.body);
    assert!(PARTS.iter().all(|part| !text.contains(*part)));
    let cursor = RowKey::new(CURSOR, key.clone());
    let snap = host.gate().store_snapshot();
    assert_eq!(lineage_of(&snap, &cursor).unwrap().written_from, sources);
    check_steps(&host, run, &sources, false);

    vault.serve(&mut host, |door| {
        let later = room.post(door, Some(turn), None, Complete, &[LATER]);
        assert_eq!(later.head, Some(later.turn));
        assert_ne!(later.turn, turn);
        let label = "different-cause-continuation";
        refused(label, room.advance(door, &seat, later.turn, 1, label));
    });
    let before = counts(&host);
    vault.slot.push_text_reply("```");
    let send = "room-try-1-send";
    let policy = test_id("hold-room-model-request");
    vault.serve(&mut host, |door| {
        door.owner_call_done(
            "checkin.write_mode_row",
            None,
            json!({"Put":{
                "id":policy, "about":{"Effect":"model.request_sent"}, "at":"Vault",
                "whom":"Everyone","mode":"AlwaysAsk","author":{"PolicyHolder":vault.owner_person}
            }}),
        );
        let held = room.advance(door, &seat, turn, 1, send);
        assert!(held.is_held(), "{held:?}");
        assert_eq!(vault.slot.call_count(), 0);
    });
    host.close();
    let mut host = vault.open();
    vault.serve(&mut host, |door| {
        let done = door.approve_and_finish_advance(&seat, place, &room.request(turn, 1), send);
        assert!(landed(done, run, 2) > 0);
        refused(
            "replay",
            room.advance(door, &seat, turn, 1, "room-try-1-replay"),
        );
    });
    assert_eq!(counts(&host), before);
    check_steps(&host, run, &sources, true);
    let sent = vault.slot.captured();
    let [request] = sent.as_slice() else {
        panic!("expected one send")
    };
    assert_eq!(request.ordered_roles(), [System, User, User, User]);
    assert_eq!(
        text_joined(&request.messages[1]),
        format!("Task:\n{}", PARTS.concat())
    );
    assert_eq!(
        text_joined(&request.messages[3]),
        r#"<turn wake="room" response="optional"/>"#
    );
    let text = request.all_text();
    for forbidden in [LATER, SIBLING, THREAD, INTERRUPTED, ROOT, EARLIER] {
        assert!(!text.contains(forbidden), "{forbidden} in {text}");
    }
    for id in [room.id, turn].iter().chain(&wake.messages) {
        assert!(!text.contains(&id.to_hex()), "raw id in {text}");
    }
    vault.serve(&mut host, |door| {
        message_window(door, &seat, vault.owner_person, room, &wake, &sources)
    });

    let at = |label| Place {
        relationship: Axis::One(test_id(label)),
        ..place
    };
    vault.serve(&mut host, |door| {
        door.owner_call_done("checkin.write_mode_row", None, json!({"Clear":policy}));
        let room = Room::new(door, at("withdraw-room"));
        room.add(door, &seat, "Full");
        let post = room.post(
            door,
            None,
            None,
            Complete,
            &["withdraw-part-A-", "withdraw-part-B"],
        );
        let opened = room.advance(door, &seat, post.turn, 0, "withdraw-try-0");
        assert!(opened.is_done(), "{opened:?}");
        assert_eq!(vault.slot.call_count(), 1);
        let erased = message_row_key(room.id, post.turn, post.messages[1]);
        door.owner_call_done("memory.erase", Some(room.place), json!(erased));
        refused(
            "erased",
            room.advance(door, &seat, post.turn, 1, "withdraw-try-1"),
        );
        assert_eq!(vault.slot.call_count(), 1);
    });

    const HIDDEN: &str = "hidden-before-join-6606";
    const VISIBLE: &str = "visible-after-join-7707";
    const HEAD: &str = "visible-head-after-join-8808";
    vault.slot.push_text_reply("```");
    vault.serve(&mut host, |door| {
        let room = Room::new(door, at("from-now-room"));
        let hidden = room.post(door, None, None, Complete, &[HIDDEN]);
        door.advance_time_ms(1_000);
        room.add(door, &seat, "FromNow");
        door.advance_time_ms(1_000);
        let prior = room.post(door, None, None, Complete, &[VISIBLE]);
        let head = room.post(door, Some(prior.turn), None, Complete, &[HEAD]);
        for post in [&prior, &head] {
            for message in [None, Some(post.messages[0])] {
                let mark =
                    json!({"room": room.id, "turn": post.turn, "message": message, "mark": "👍"});
                let reply = door.owner_call_done("talk.reaction.put", Some(room.place), mark);
                assert_eq!(reply["output"], json!({"stands":true,"written":true}));
            }
        }
        refused(
            "pre-join",
            room.advance(door, &seat, hidden.turn, 0, "hidden-pre-join"),
        );
        for n in [0, 1] {
            let reply =
                door.cli_advance_stdin(&seat, room.place, &room.request(head.turn, n), None);
            assert!(reply.is_done(), "{reply:?}");
        }
    });
    let sent = vault.slot.captured();
    assert_eq!(sent.len(), 2);
    assert_eq!(text_joined(&sent[1].messages[1]), format!("Task:\n{HEAD}"));
    let text = sent[1].all_text();
    assert!(text.contains(HEAD) && !text.contains(HIDDEN) && !text.contains(VISIBLE));
    host.close();
}

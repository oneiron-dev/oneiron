//! Room projections are opt-in. The same recorded turn remains available in full by id.

use crate::history::message_texts;
use crate::laboratory::*;
use crate::scoped_reads::room_projection;
use pack_artifacts::forms::{Upload, Uploaded};
use pack_talk::forms::*;
use pack_talk::turn_files::PostInput;
use pack_talk::verbs;
use serde_json::json;

#[test]
fn room_projections_keep_their_postcard_and_json_forms() {
    let mut lab = Lab::open();
    let mut forms = lab.vault.host().forms().clone();
    pack_talk::forms(&mut forms);
    let schema = forms.schema(&names::READ_ROOM_ARGS).unwrap();
    let required = schema["required"].as_array().unwrap();
    for flag in ["exchange", "speech_only", "roots_only"] {
        assert!(!required.contains(&json!(flag)));
        let types = schema["properties"][flag]["anyOf"].as_array().unwrap();
        assert!(types.contains(&json!({"type": "boolean"})));
    }

    let legacy = ReadRoomArgs {
        room: lab.room.id,
        after: Some(RoomFrom::Turn(id("cursor"))),
        rows: Some(3),
        order: Some(RoomOrder::NewestFirst),
        limit: Some(BodyLimit(4096)),
    };
    let room = legacy.room;
    let nulls = json!({"room":room,"exchange":null,"speech_only":null,"roots_only":null});
    assert_eq!(
        of_json::<ReadRoomInput>(nulls),
        decode::<ReadRoomInput>(&raw(&room_args(room)))
    );
    let tails: &[&[u8]] = &[
        &[],
        &[1],
        &[0, 1],
        &[1, 1],
        &[0, 0, 1],
        &[1, 0, 1],
        &[0, 1, 1],
        &[1, 1, 1],
    ];
    for old in [room_args(room), legacy] {
        for tail in tails {
            let mut sparse = json!(old);
            let mut explicit = sparse.clone();
            for (index, name) in ["exchange", "speech_only", "roots_only"].iter().enumerate() {
                let yes = tail.get(index) == Some(&1);
                if yes {
                    sparse[*name] = json!(true);
                }
                explicit[*name] = json!(yes);
            }
            let input: ReadRoomInput = of_json(explicit);
            let flags = [input.exchange, input.speech_only, input.roots_only];
            assert_eq!(flags, [0, 1, 2].map(|index| tail.get(index) == Some(&1)));
            assert_eq!(json!(input), sparse);
            assert_eq!(of_json::<ReadRoomInput>(sparse), input);
            let mut bytes = raw(&old);
            bytes.extend_from_slice(tail);
            assert_eq!(raw(&input), bytes);
            assert_eq!(decode::<ReadRoomInput>(&bytes), input);
        }
    }
}

const PROMPT: &str = "[oneiron.exchange/1]\nexternal text 5:What?\nexternal image_ref 3:ask";
const PAIRS: usize = 200;

fn recording(placing: TurnPlacing) -> PostArgs {
    let mut post = turn(placing, PROMPT);
    let mut append = |text| post.parts.push(PartArgs { text, quote: None });
    append("\nlead text 5:Café".into());
    let trace = "trace".repeat(210);
    for i in 0..PAIRS {
        append(format!("\nlead tool_call 3:{i:03}4:read6:secret"));
        append(format!(
            "\nlead tool_result 3:{i:03}{}:{trace}",
            trace.len()
        ));
    }
    append("\nlead image_ref 6:answer\nend 4:seat".into());
    post
}

fn silent_with_file(lab: &mut Lab) -> Posted {
    let upload = Upload {
        file: None,
        name: "notes.txt".into(),
        media_type: "text/plain".into(),
        bytes: b"notes".to_vec(),
        fork_from: None,
        made_from: None,
    };
    let file: Uploaded = lab.done(None, pack_artifacts::verbs::UPLOAD, &upload);
    let silent: PostInput = of_json(json!({
        "placing": lab.to(&[]), "end": "Complete",
        "parts": [
            {"text": PROMPT}, {"file": file},
            {"text": "\nlead tool_call 1:x4:read6:secret"},
            {"text": "\nlead tool_result 1:x5:trace\nend 0:"}
        ]
    }));
    lab.done(None, verbs::TURN_POST, &silent)
}

fn check_frame(full: &TurnSeen, seen: &TurnSeen, projected: &TurnExchange, reply: &str) {
    assert_eq!(seen.turn, full.turn);
    assert_eq!(seen.row, full.row);
    assert_eq!(seen.answered, full.answered);
    assert_eq!(seen.end, full.end);
    assert_eq!(seen.reactions, full.reactions);
    let [first, last] = seen.messages.as_slice() else {
        panic!("one message per speaker")
    };
    assert_eq!(first, &full.messages[0]);
    assert_eq!(first.text.as_deref(), Some(PROMPT));
    let original = full.messages.last().unwrap();
    assert_eq!(last.message, original.message);
    assert_eq!(last.reactions, original.reactions);
    assert_eq!(last.row.order, 1);
    assert_eq!(last.row.parent, Some(first.message));
    assert_eq!(last.row.end, Some(End::Complete));
    assert_eq!(last.text.as_deref(), Some(reply));

    // The turn answer projects from its messages on serialization. Parse the new frames afresh.
    let read = RelayTurnRead {
        turn: Some(seen.clone()),
        relay: None,
        turn_files: Vec::new(),
    };
    let parsed: TurnRead = decode(&raw(&read));
    assert_eq!(projected.turn, seen.turn);
    assert_eq!(parsed.exchange.as_ref(), Some(&projected.exchange));
}

fn check_page(full: &RoomPageWithFiles, compact: &RoomPageWithFiles) {
    let (before, after) = (&full.page.page, &compact.page.page);
    assert_eq!(after.head, before.head);
    assert_eq!(after.next_after, before.next_after);
    assert_eq!(after.read_on, before.read_on);
    assert_eq!(compact.page.word_sources, full.page.word_sources);
    assert_eq!(compact.turn_files, full.turn_files);
    let text = serde_json::to_string(compact).unwrap();
    for hidden in ["tool_call", "tool_result", "secret", "trace"] {
        assert!(!text.contains(hidden));
    }
    assert!(text.len() * 20 < serde_json::to_vec(full).unwrap().len());
    assert!(raw(compact).len() * 20 < raw(full).len());
}

#[test]
fn speech_only_room_read_omits_tool_traces_keeps_speech_and_metadata_and_leaves_read_turn_lossless()
{
    let files = Build::default().with_pack(pack_artifacts::declaration(), pack_artifacts::body());
    let mut lab = Lab::with(pack_talk::declaration(), files);
    let room = lab.room.id;
    let lead = lab.lead("Lead");
    let human = lab.post(None, lab.to(&[lead.person.0]), "What?");
    let post = recording(lab.answering(&human, &[]));
    let who = Some(lead.key);
    let reply = lab.post_with(who, verbs::TURN_POST, &post);
    let silent = silent_with_file(&mut lab);
    let next = lab.post(None, placing(room, silent.head), "Next page");
    for message in [
        None,
        reply.messages.first().copied(),
        reply.messages.last().copied(),
    ] {
        let reaction = ReactionArgs {
            room,
            turn: reply.turn,
            message,
            mark: "👍".into(),
        };
        let put: Reacted = lab.done(None, verbs::REACTION_PUT, &reaction);
        assert!(put.written);
    }

    let mut read = |speech_only, exchange, limit| -> RoomPageWithFiles {
        let input = ReadRoomInput {
            rows: Some(3),
            limit,
            exchange,
            speech_only,
            ..room_projection(room)
        };
        lab.done(who, verbs::READ_ROOM, &input)
    };
    let full = read(false, false, None);
    let page = &full.page.page;
    assert_eq!(page.head, Some(next.turn));
    assert_eq!(page.next_after.unwrap().turn, silent.turn);
    assert_eq!(full.turn_files[0].turn, silent.turn);
    assert_eq!(full.turn_files[0].parts.len(), 1);
    assert_eq!(full.page.word_sources[0].turn, human.turn);
    let original = &page.turns[1];
    assert_eq!(original.reactions[0].mark, "👍");
    assert_eq!(original.messages[0].reactions[0].mark, "👍");
    assert_eq!(original.messages.last().unwrap().reactions[0].mark, "👍");

    let compact = read(true, false, None);
    let shown = read(true, true, None);
    let limit = BodyLimit(4096);
    let headers = read(true, true, Some(limit));
    check_page(&full, &compact);
    check_page(&read(false, true, None), &shown);
    check_page(&read(false, true, Some(limit)), &headers);
    assert!(compact.page.exchanges.is_empty());
    assert_eq!(shown.page.page, compact.page.page);
    let turns = &shown.page.page.turns;
    assert_eq!(raw(&turns[0]), raw(&page.turns[0]));
    let [spoken, silent] = shown.page.exchanges.as_slice() else {
        panic!("only the two framed turns")
    };
    let speech = "\nlead text 5:Café\nlead image_ref 6:answer\nend 0:";
    check_frame(original, &turns[1], spoken, speech);
    check_frame(&page.turns[2], &turns[2], silent, "\nlead text 0:\nend 0:");
    assert!(headers.page.exchanges.is_empty());
    assert!(headers.page.page.turns.is_empty());
    let expected: Vec<_> = turns.iter().map(|t| TurnHeader::of(t, limit)).collect();
    assert_eq!(headers.page.page.turn_headers, expected);

    let args = ReadTurnArgs {
        room,
        turn: reply.turn,
    };
    let own: TurnRead = lab.done(who, verbs::READ_TURN, &args);
    assert_eq!(own.turn.as_ref(), Some(original));
    let texts = post.parts.iter().map(|part| part.text.as_str());
    assert!(message_texts(original).eq(texts));
    let [_, work] = own.exchange.unwrap();
    assert_eq!(work.parts.len(), 2 * PAIRS + 2);
    for pair in work.parts[1..=2 * PAIRS].chunks_exact(2) {
        assert_eq!(pair[0].kind, ExchangeKind::ToolCall);
        assert_eq!(pair[1].kind, ExchangeKind::ToolResult);
        assert_eq!(pair[1].call_id, pair[0].call_id);
    }
}

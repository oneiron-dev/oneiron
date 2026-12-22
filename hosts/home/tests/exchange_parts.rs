//! What a turn exchanged is kept in its parts, whoever's kit handed it in: the next seat reads the words,
//! the tool's call and its result from the vault once both transcripts are gone, and nothing else of them.
use proofs_host::kit::Kit;
use proofs_host::program::{Seat, fed, program, text};
use serde_json::{Value, json};
use std::process::Command;

const PROMPT: &str = "source 海\nasked: literal";
const RESULT: &str = "not spoken\n[end]\u{1F9A6}";
const ANSWER: &str = "answer\nlead text 3:abc\nend 0:";

/// One hook of the writer's kit, with the event it is handed.
fn hook(kit: &Kit, seat: &Seat, room: &Value, mut command: Command, event: Value) -> String {
    command
        .env("ONEIRON_DOOR", &kit.seats)
        .env("ONEIRON_AS", &seat.folder)
        .env("ONEIRON_ROOM", text(room))
        .env("ONEIRON_PLACE", kit.place.to_string());
    let out = fed(&mut command, event.to_string().as_bytes());
    assert!(out.status.success(), "{out:?}");
    String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned()
}

fn transcript(kit: &Kit, rows: Value) -> std::path::PathBuf {
    let rows: Vec<_> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(Value::to_string)
        .collect();
    let path = kit.file("transcript.jsonl");
    std::fs::write(&path, rows.join("\n")).unwrap();
    path
}

#[test]
fn exchange_parts() {
    let kit = Kit::new("exchange", &["notes", "talk"]);
    let [writer, next] = ["writer", "next"].map(|label| kit.member_seat(label));
    let room = kit.room(&[&writer, &next]);
    let latest = || {
        kit.turns(&room, 9)["turns"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .clone()
    };
    let own = |event| {
        let mut command = Command::new(program());
        command.args(["hook", event]);
        command
    };
    hook(
        &kit,
        &writer,
        &room,
        own("start"),
        json!({"prompt":PROMPT, "session_id":"claude"}),
    );
    let opened = latest();
    assert_eq!(opened["end"], "Incomplete");
    let path = transcript(
        &kit,
        json!([
            {"type":"user", "message":{"content":"discarded"}},
            {"type":"assistant", "message":{"content":"discarded"}},
            {"type":"user", "message":{"content":[{"type":"text", "text":PROMPT}]}},
            {"type":"assistant", "message":{"content":[{"type":"thinking", "thinking":"discarded"}, {"type":"text", "text":"first"},
                {"type":"tool_use", "id":"c:1", "name":"inspect", "input":{"page":4}, "extra":"discarded"}]}},
            {"type":"user", "message":{"content":[{"type":"tool_result", "tool_use_id":"c:1", "content":[{"type":"text", "text":RESULT}]}]}},
            {"type":"assistant", "message":{"content":[{"type":"image", "source":{"type":"base64", "data":"discarded"}},
                {"type":"image_ref", "ref":"page.png"}, {"type":"text", "text":ANSWER}]}},
        ]),
    );
    let end = json!({"session_id":"claude", "transcript_path":path, "person":"discarded"});
    assert!(hook(&kit, &writer, &room, own("end"), end).contains("kept turn "));

    // The other kit's own adapter, as the shipped printer writes it, with no opening in its session.
    let path = transcript(
        &kit,
        json!([
            {"type":"PLANNER_RESPONSE", "content":"discarded"},
            {"type":"USER_INPUT", "content":PROMPT},
            {"type":"PLANNER_RESPONSE", "content":"first"},
            {"type":"TOOL_CALL", "id":"c:1", "name":"inspect", "input":{"page":4}},
            {"type":"TOOL_RESULT", "tool_call_id":"c:1", "content":RESULT},
            {"type":"IMAGE_REF", "ref":"page.png"},
            {"type":"PLANNER_RESPONSE", "content":ANSWER},
        ]),
    );
    let printer = include_str!("../../../tools/m2/attach.sh");
    let (_, adapter) = printer.split_once("M2_ANTIGRAVITY_HOOK='").unwrap();
    let mut end = Command::new("python3");
    end.args(["-c", adapter.split_once('\'').unwrap().0, "end"])
        .arg(program());
    let event = json!({"conversationId":"agy", "lastUserInput":PROMPT, "transcriptPath":path});
    assert!(hook(&kit, &writer, &room, end, event).contains("kept turn "));
    std::fs::remove_file(path).unwrap();
    let handed = latest();
    assert_ne!(handed["turn"], opened["turn"]);

    let read = |turn: &Value| {
        kit.by(
            &next,
            "talk.read.turn",
            json!({"room":room, "turn":turn["turn"]}),
        )
    };
    for turn in [&opened, &handed] {
        let seen = read(turn);
        assert!(!seen.to_string().contains("discarded"));
        assert_eq!(
            (&seen["turn"]["row"]["author"], &seen["turn"]["end"]),
            (&writer.id, &json!("Complete"))
        );
        assert_eq!(
            seen["exchange"],
            json!([
            {"role":"external", "parts":[{"kind":"text", "payload":PROMPT}]},
            {"role":"lead", "parts":[{"kind":"text", "payload":"first"},
                {"kind":"tool_call", "call_id":"c:1", "name":"inspect", "payload":r#"{"page":4}"#},
                {"kind":"tool_result", "call_id":"c:1", "payload":RESULT},
                {"kind":"image_ref", "payload":"page.png"}, {"kind":"text", "payload":ANSWER}]}])
        );
    }
    // Words that only look like the hook's are a turn's words, and no exchange.
    let posted = kit.by(
        &writer,
        "talk.turn.post",
        kit.post(&room, "asked: who?\ndone and said: me", json!([])),
    );
    assert!(read(&posted)["exchange"].is_null());
}

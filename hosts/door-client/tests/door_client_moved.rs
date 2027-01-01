mod unix;
use host_door_client::{ask, ask_raw};
use serde_json::json;
use std::process::Command;

#[test]
fn normal_dependencies_stay_light() {
    // Include every platform. A package listed as both normal and dev still counts.
    let tree = Command::new(env!("CARGO"))
        .args([
            "tree",
            "--offline",
            "--locked",
            "--target=all",
            "--package=host-door-client",
            "--edges=normal",
            "--prefix=none",
            "--format={p}",
        ])
        .output()
        .unwrap();
    assert!(
        tree.status.success(),
        "{}",
        String::from_utf8_lossy(&tree.stderr)
    );
    let text = String::from_utf8(tree.stdout).unwrap();
    let packages: Vec<_> = text
        .lines()
        .filter_map(|s| s.split_whitespace().next())
        .collect();
    assert_eq!(packages.first(), Some(&"host-door-client"));
    assert!(packages.contains(&"core-base"));
    for name in packages {
        let heavy = matches!(
            name,
            "core-store" | "core-gate" | "core-gate-read" | "core-gate-bodies" | "host-node"
        );
        assert!(
            !heavy && !name.starts_with("pack-"),
            "heavy normal dependency: {name}"
        );
    }
}

#[test]
fn call_frames_and_answers_match_the_door() {
    const BEAT: &str = "{\"id\":0,\"jsonrpc\":\"2.0\",\"method\":\"beat\"}\n";
    for (raw, params, reply) in [
        (
            None,
            r#"{"verb":"people.read"}"#,
            json!({"jsonrpc":"2.0","id":1,"result":{"output":{"ok":true}}}),
        ),
        (
            Some("{\"verb\":\"people.read\",\n\"args\":{\"z\":1,\"a\":2}}"),
            r#"{"verb":"people.read", "args":{"z":1,"a":2}}"#,
            json!({"jsonrpc":"2.0","id":1,"error":{"code":1,"message":"refused"}}),
        ),
    ] {
        let (answer, requests) = unix::exchange(
            |door| match raw {
                Some(text) => ask_raw(door, "call", text),
                None => ask(door, "call", &json!({"verb":"people.read"})),
            },
            |line| {
                Some(if line == BEAT {
                    json!({"jsonrpc":"2.0","id":0,"result":{"beat":true}}).to_string()
                } else {
                    reply.to_string()
                })
            },
        );
        assert_eq!(answer.unwrap(), reply);
        let call =
            format!("{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"call\",\"params\":{params}}}\n");
        assert_eq!(requests, [BEAT, &call]);
    }
}

#[test]
fn cold_room_open_builder_collapses_15_ops_into_one_ws_and_one_unix_batch() {
    use host_door_client::ws::batch::*;

    let place = json!({"World": "03".repeat(32)});
    let builder = ColdRoomOpenBuilder::new("01".repeat(32), place.clone())
        .with_person("02".repeat(32))
        .with_sub_id_base(100)
        .with_coalesce(16, 50);
    let ws = builder.build_ws();
    let unix = builder.build_unix_batch();
    assert_eq!(ws.calls.len(), COLD_ROOM_OPEN_CALL_COUNT);
    assert_eq!(ws.subscriptions.len(), COLD_ROOM_OPEN_SUB_COUNT);
    assert_eq!(ws.total_items(), COLD_ROOM_OPEN_TOTAL_OPS);
    assert_eq!(unix.len(), 15);
    assert_eq!(ws.calls[0].verb, "scope.read_rooms");
    assert_eq!(ws.calls[4].verb, "talk.room.standing");
    assert_eq!(ws.subscriptions[0].verb, "talk.read.room");
    assert_eq!(ws.subscriptions[8].verb, "timers.list");
    for (id, sub) in (100..).zip(&ws.subscriptions) {
        assert_eq!(sub.id, id);
        assert_eq!((sub.coalesce_ms, sub.max_wait_ms), (Some(16), Some(50)));
    }
    let calls = ws.calls.iter().map(|c| (&c.verb, &c.args));
    let subs = ws.subscriptions.iter().map(|s| (&s.verb, &s.args));
    for (pos, (verb, args)) in calls.chain(subs).enumerate() {
        assert_eq!(
            unix[pos],
            json!({
                "jsonrpc":"2.0", "id":pos + 1, "method":"call",
                "params":{"verb":verb, "args":args, "place":place}
            })
        );
    }

    let done = json!({"jsonrpc":"2.0","id":1,"result":{"answer":"done"}});
    let mut data = done.clone();
    data["commit"] = json!(77);
    let wire = json!({"jsonrpc":"2.0","id":1,"commit":77,"result":{
        "results":[done], "subscriptions":[{"id":100,"open":true,"commit":77,"data":data}],
        "aborted":false
    }});
    let decoded = parse_batch_response(wire.to_string().as_bytes()).unwrap();
    assert_eq!(decoded.commit, 77);
    assert_eq!(decoded.results, [done]);
    assert_eq!(
        decoded.subscriptions,
        [SubBatchSnapshot {
            id: 100,
            open: true,
            commit: 77,
            data
        }]
    );
    assert!(!decoded.aborted);
}

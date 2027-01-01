//! Public channels include the entire workspace (IMPORT-PUBLIC = D).
//! An unmapped member's name remains on file as a contact (L2-18-CONTACT = A).
use super::slack::{
    self, SlackExport, SlackExportFile, SlackMemberCounts, SlackMemberMapping, SlackWorkspace,
};
use super::{HistoryConversation, HistoryRole, MAX_RECORD_BYTES};
use crate::ingest_error::IngestError;
use serde_json::{Value, json};

fn users() -> Value {
    json!([
        {"id":"U0","team_id":"T1","name":"owen",
            "profile":{"display_name":"owen","email":"owen@example.com"}},
        {"id":"U1","team_id":"T1","name":"yuki",
            "profile":{"display_name":"","real_name":"Yuki","email":"yuki@example.com"}},
        {"id":"U2","team_id":"T1","name":"sam","profile":{}}
    ])
}

fn decode(files: &[(&str, Value)]) -> Result<SlackWorkspace, IngestError> {
    let files = files
        .iter()
        .map(|(path, data)| SlackExportFile {
            path: (*path).into(),
            text: data.to_string(),
        })
        .collect();
    slack::decode(
        &SlackExport {
            workspace: "Example".into(),
            files,
        },
        MAX_RECORD_BYTES,
    )
}

fn workspace() -> SlackWorkspace {
    decode(&[
        ("users.json", users()),
        ("channels.json", json!([{"id":"C1","name":"general","created":1761955000,"members":["U0","U1"]}])),
        ("groups.json", json!([{"id":"G1","name":"board","created":1761955100,"members":["U0","U2"]}])),
        ("dms.json", json!([{"id":"D1","created":1761955200,"members":["U0","U1"]}])),
        ("general/2026-11-02.json", json!([
            {"type":"message","user":"U1","text":"booked","ts":"1762041600.000200"},
            {"type":"message","subtype":"channel_join","user":"U2","text":"joined","ts":"1762041700.000100"}
        ])),
        ("general/2026-11-01.json", json!([
            {"type":"message","user":"U0","text":"who books?","ts":"1761955300.000100"},
            {"type":"message","user":"U1","text":"I can","ts":"1761955400.000100","thread_ts":"1761955300.000100"}
        ])),
        ("board/2026-11-01.json", json!([
            {"type":"message","user":"U2","text":"budget set","ts":"1761955500.000100"},
            {"type":"message","user":"U0","text":"thanks","ts":"1761955600.000100"}
        ])),
        ("D1/2026-11-01.json", json!([
            {"type":"message","user":"U1","text":"lunch?","ts":"1761955700.000100"}
        ])),
        ("integration_logs.json", json!([]))
    ]).unwrap()
}

fn speakers(c: &HistoryConversation) -> Vec<(&str, Option<&str>)> {
    c.messages
        .iter()
        .map(|m| (m.text.as_str(), m.said_by.as_deref()))
        .collect()
}

#[test]
fn slack_scope_threads_and_member_mapping() {
    let mut ws = workspace();
    assert_eq!(ws.key, "T1");
    assert_eq!(ws.name, "Example");
    assert_eq!(ws.passed, ["integration_logs.json"]);
    let people = [
        ("U0", "owen", Some("owen@example.com"), None),
        ("U1", "Yuki", Some("yuki@example.com"), Some([0x5a; 16])),
        ("U2", "sam", None, None),
    ];
    assert_eq!(ws.members.len(), people.len());
    for (member, (id, name, email, _)) in ws.members.iter().zip(people) {
        assert_eq!(
            (
                member.id.as_str(),
                member.name.as_str(),
                member.email.as_deref()
            ),
            (id, name, email)
        );
    }

    let [general, board, dm] = ws.conversations.as_slice() else {
        panic!("three channels")
    };
    for (c, id, expected) in [
        (general, "T1:C1", &["U0", "U1", "U2"][..]),
        (board, "T1:G1", &["U0", "U2"]),
        (dm, "T1:D1", &["U0", "U1"]),
    ] {
        let share = c.sharing.as_ref().unwrap();
        assert_eq!(c.native_id, id);
        assert_eq!(share.container, id);
        let members = share.members.iter().map(|m| m.provider_id.as_str());
        assert!(members.eq(expected.iter().copied()), "{id}");
    }
    let [owner, yuki, sam] = ["slack:U0", "slack:U1", "slack:U2"].map(Some);
    assert_eq!(general.title.as_deref(), Some("general"));
    assert_eq!(dm.title.as_deref(), Some("owen, Yuki"));
    let mut public = [("who books?", owner), ("I can", yuki), ("booked", yuki)];
    assert_eq!(speakers(general), public);
    assert_eq!(speakers(board), [("budget set", sam), ("thanks", owner)]);
    assert_eq!(speakers(dm), [("lunch?", yuki)]);
    let first = &general.messages[0];
    assert_eq!(first.native_id, "T1:C1:1761955300.000100");
    assert_eq!(first.at_ms, Some(1_761_955_300_000));
    assert_eq!(
        general.messages[1].parent_id.as_ref(),
        Some(&first.native_id)
    );
    assert!(general.messages.iter().all(|m| m.role == HistoryRole::User));
    assert_eq!(general.skipped.system, 1);
    assert_eq!(general.started_at_ms, Some(1_761_955_000_000));

    let map = json!({"U0":"owner","U1":"5a".repeat(16),"U2":null});
    let map = slack::parse_member_map(&map.to_string()).unwrap();
    assert_eq!(map["U0"], SlackMemberMapping::Owner);
    assert_eq!(map["U1"], SlackMemberMapping::Person([0x5a; 16]));
    assert_eq!(map["U2"], SlackMemberMapping::Contact);
    assert_eq!(
        ws.map_members(&map).unwrap(),
        SlackMemberCounts {
            members: 2,
            matched: 1,
            contacts: 1
        }
    );
    let general = &ws.conversations[0];
    public[0].1 = None;
    assert_eq!(speakers(general), public);
    let channel = &general.sharing.as_ref().unwrap().members;
    for roster in [channel, &ws.mapped_members(&map)] {
        assert_eq!(roster.len(), people.len());
        for (m, (id, name, _, person)) in roster.iter().zip(people) {
            assert_eq!(m.provider_id, id);
            assert_eq!(m.person, person);
            assert_eq!(m.importer, id == "U0");
            assert_eq!(m.name.as_deref(), Some(name));
        }
    }
}

#[test]
fn unknown_members_ambiguous_owners_and_malformed_maps_fail() {
    let mut ws = workspace();
    for input in [r#"{"U9":null}"#, r#"{"U0":"owner","U1":"owner"}"#] {
        assert!(
            ws.map_members(&slack::parse_member_map(input).unwrap())
                .is_err()
        );
    }
    for bad in ["[]", r#"{"U1":7}"#, r#"{"U1":"not hex"}"#] {
        assert!(slack::parse_member_map(bad).is_err());
    }
}

#[test]
fn ambiguous_or_oversized_ids_refuse_the_whole_export() {
    let refused = |files: &[(&str, Value)]| match decode(files) {
        Err(IngestError::InvalidDocumentField { path, .. }) => path,
        other => panic!("{other:?}"),
    };
    for (field, bad) in [
        ("team_id", "T1:C1"),
        ("id", "U0:x"),
        ("id", &"U".repeat(129)),
    ] {
        let mut list = users();
        list[0][field] = json!(bad);
        assert_eq!(
            refused(&[("users.json", list)]),
            format!("users.json[0].{field}")
        );
    }
    for (id, member, field) in [("C1:board", "U1", "id"), ("G1", "U1:x", "members")] {
        let groups = json!([{"id":id,"name":"board","members":["U0",member]}]);
        let path = refused(&[("users.json", users()), ("groups.json", groups)]);
        assert_eq!(path, format!("groups.json[0].{field}"));
    }
    let day = json!([{"type":"message","user":"U0","text":"hi","ts":"1761955600.000100"}]);
    let path = refused(&[("users.json", users()), ("C1:board/2026-11-01.json", day)]);
    assert!(path.starts_with("C1:board/"));
}

#[test]
fn malformed_speakers_timestamps_and_thread_ids_skip_only_the_affected_messages() {
    let messages = json!([
        {"type":"message","user":"U1:x","text":"speaker","ts":"1761955300.000100"},
        {"type":"message","user":"U1","text":"time","ts":"1761955400.000100:x"},
        {"type":"message","user":"U1","text":"thread","ts":"1761955500.000100","thread_ts":"1761955300.000100:x"},
        {"type":"message","user":"U1","text":"precision","ts":"1761955550.0001001"},
        {"type":"message","user":"U1","text":"kept","ts":"1761955600.000100"}
    ]);
    let ws = decode(&[
        ("users.json", users()),
        ("general/2026-11-01.json", messages),
    ])
    .unwrap();
    let general = &ws.conversations[0];
    assert_eq!(speakers(general), [("kept", Some("slack:U1"))]);
    assert_eq!(general.skipped.unreadable, 4);
}

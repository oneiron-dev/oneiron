// PORTED FROM crates/oneiron/tests/history_import_slack_decode.rs and history_import_slack_refusals.rs @ fc850abbb26
//! L2-18 PR 2 (ARCH-0027 #import-audience): a Slack workspace export decodes
//! into one conversation per channel, private channel, group DM or DM, each
//! with the members Slack shares it with. A public channel names every member
//! of the workspace, so it reads to every vault person matched to that
//! workspace (owner ruling IMPORT-PUBLIC = D, 15 Nov 00:43). Every message
//! names its speaker as `slack:<member id>` until the owner's member map says
//! which member is the owner, whose words then land as the owner's; every
//! member the map gives no person stays a contact (Engine ruling
//! L2-18-CONTACT = A).

use super::slack::{
    self, SlackExport, SlackExportFile, SlackMemberCounts, SlackMemberMapping, SlackWorkspace,
};
use super::{HistoryConversation, HistoryRole, MAX_RECORD_BYTES};
use crate::ingest_error::IngestError;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// A workspace of three members: owen (U0), yuki (U1) and sam (U2). The
/// public channel `general` lists owen and yuki, the private channel `board`
/// owen and sam, and the DM D1 owen and yuki.
fn export() -> SlackExport {
    let file = |path: &str, text: &str| SlackExportFile {
        path: path.to_owned(),
        text: text.to_owned(),
    };
    SlackExport {
        workspace: "Example".to_owned(),
        files: vec![
            file(
                "users.json",
                r#"[
                  {"id": "U0", "team_id": "T1", "name": "owen",
                   "profile": {"display_name": "owen", "email": "owen@example.com"}},
                  {"id": "U1", "team_id": "T1", "name": "yuki",
                   "profile": {"display_name": "", "real_name": "Yuki", "email": "yuki@example.com"}},
                  {"id": "U2", "team_id": "T1", "name": "sam", "profile": {}}
                ]"#,
            ),
            file(
                "channels.json",
                r#"[{"id": "C1", "name": "general", "created": 1761955000, "members": ["U0", "U1"]}]"#,
            ),
            file(
                "groups.json",
                r#"[{"id": "G1", "name": "board", "created": 1761955100, "members": ["U0", "U2"]}]"#,
            ),
            file(
                "dms.json",
                r#"[{"id": "D1", "created": 1761955200, "members": ["U0", "U1"]}]"#,
            ),
            // The later day first: the reader orders by Slack time.
            file(
                "general/2026-11-02.json",
                r#"[
                  {"type": "message", "user": "U1", "text": "the venue is booked", "ts": "1762041600.000200"},
                  {"type": "message", "subtype": "channel_join", "user": "U2", "text": "<@U2> has joined", "ts": "1762041700.000100"}
                ]"#,
            ),
            file(
                "general/2026-11-01.json",
                r#"[
                  {"type": "message", "user": "U0", "text": "who books the venue?", "ts": "1761955300.000100"},
                  {"type": "message", "user": "U1", "text": "I can", "ts": "1761955400.000100", "thread_ts": "1761955300.000100"}
                ]"#,
            ),
            file(
                "board/2026-11-01.json",
                r#"[
                  {"type": "message", "user": "U2", "text": "budget is set", "ts": "1761955500.000100"},
                  {"type": "message", "user": "U0", "text": "thanks", "ts": "1761955600.000100"}
                ]"#,
            ),
            file(
                "D1/2026-11-01.json",
                r#"[{"type": "message", "user": "U1", "text": "lunch friday?", "ts": "1761955700.000100"}]"#,
            ),
            file("integration_logs.json", "[]"),
        ],
    }
}

fn find<'w>(workspace: &'w SlackWorkspace, native_id: &str) -> &'w HistoryConversation {
    workspace
        .conversations
        .iter()
        .find(|conversation| conversation.native_id == native_id)
        .unwrap_or_else(|| panic!("conversation {native_id} decoded"))
}

fn member_ids(conversation: &HistoryConversation) -> Vec<&str> {
    conversation
        .sharing
        .as_ref()
        .expect("a Slack conversation carries its sharing")
        .members
        .iter()
        .map(|member| member.provider_id.as_str())
        .collect()
}

fn texts(conversation: &HistoryConversation) -> Vec<(&str, Option<&str>)> {
    conversation
        .messages
        .iter()
        .map(|message| (message.text.as_str(), message.said_by.as_deref()))
        .collect()
}

#[test]
fn a_slack_export_decodes_one_conversation_per_channel_with_its_members() -> TestResult {
    let workspace = slack::decode(&export(), MAX_RECORD_BYTES)?;
    assert_eq!(workspace.key, "T1");
    assert_eq!(workspace.name, "Example");
    let members: Vec<(&str, &str, Option<&str>)> = workspace
        .members
        .iter()
        .map(|member| {
            (
                member.id.as_str(),
                member.name.as_str(),
                member.email.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        members,
        vec![
            ("U0", "owen", Some("owen@example.com")),
            ("U1", "Yuki", Some("yuki@example.com")),
            ("U2", "sam", None),
        ]
    );
    assert_eq!(workspace.passed, vec!["integration_logs.json".to_owned()]);
    let ids: Vec<&str> = workspace
        .conversations
        .iter()
        .map(|conversation| conversation.native_id.as_str())
        .collect();
    assert_eq!(ids, vec!["T1:C1", "T1:G1", "T1:D1"]);

    let general = find(&workspace, "T1:C1");
    assert_eq!(general.title.as_deref(), Some("general"));
    let sharing = general.sharing.as_ref().expect("general is shared");
    assert_eq!(sharing.container, "T1:C1");
    // A public channel reads to the whole workspace, not only its listed
    // members (IMPORT-PUBLIC = D).
    assert_eq!(member_ids(general), vec!["U0", "U1", "U2"]);
    assert_eq!(
        texts(general),
        vec![
            ("who books the venue?", Some("slack:U0")),
            ("I can", Some("slack:U1")),
            ("the venue is booked", Some("slack:U1")),
        ]
    );
    assert_eq!(general.messages[0].native_id, "T1:C1:1761955300.000100");
    assert_eq!(general.messages[0].at_ms, Some(1_761_955_300_000));
    assert_eq!(
        general.messages[1].parent_id.as_deref(),
        Some("T1:C1:1761955300.000100"),
        "a thread reply names the message that began its thread"
    );
    assert!(
        general
            .messages
            .iter()
            .all(|message| message.role == HistoryRole::User)
    );
    assert_eq!(general.skipped.system, 1, "the join is not kept");
    assert_eq!(general.started_at_ms, Some(1_761_955_000_000));

    let board = find(&workspace, "T1:G1");
    assert_eq!(member_ids(board), vec!["U0", "U2"]);
    assert_eq!(
        texts(board),
        vec![
            ("budget is set", Some("slack:U2")),
            ("thanks", Some("slack:U0"))
        ]
    );

    let dm = find(&workspace, "T1:D1");
    assert_eq!(member_ids(dm), vec!["U0", "U1"]);
    assert_eq!(dm.title.as_deref(), Some("owen, Yuki"));
    assert_eq!(texts(dm), vec![("lunch friday?", Some("slack:U1"))]);
    Ok(())
}

#[test]
fn the_member_map_lands_the_owners_words_as_the_owners_and_keeps_contacts() -> TestResult {
    let yuki = [0x5a_u8; 16];
    let map = slack::parse_member_map(&format!(
        r#"{{"U0": "owner", "U1": "{}", "U2": null}}"#,
        "5a".repeat(16)
    ))?;
    assert_eq!(map.get("U0"), Some(&SlackMemberMapping::Owner));
    assert_eq!(map.get("U1"), Some(&SlackMemberMapping::Person(yuki)));
    assert_eq!(map.get("U2"), Some(&SlackMemberMapping::Contact));

    let mut workspace = slack::decode(&export(), MAX_RECORD_BYTES)?;
    let counts = workspace.map_members(&map)?;
    assert_eq!(
        counts,
        SlackMemberCounts {
            members: 2,
            matched: 1,
            contacts: 1,
        },
        "the owner's own member is not counted"
    );
    let general = find(&workspace, "T1:C1");
    let members: Vec<(&str, Option<[u8; 16]>, bool)> = general
        .sharing
        .as_ref()
        .expect("general is shared")
        .members
        .iter()
        .map(|member| (member.provider_id.as_str(), member.person, member.importer))
        .collect();
    assert_eq!(
        members,
        vec![
            ("U0", None, true),
            ("U1", Some(yuki), false),
            ("U2", None, false)
        ]
    );
    assert_eq!(
        texts(general),
        vec![
            ("who books the venue?", None),
            ("I can", Some("slack:U1")),
            ("the venue is booked", Some("slack:U1")),
        ],
        "the owner's own words carry no other speaker"
    );

    let roster = workspace.mapped_members(&map);
    let names: Vec<(&str, Option<&str>, Option<[u8; 16]>)> = roster
        .iter()
        .map(|member| {
            (
                member.provider_id.as_str(),
                member.name.as_deref(),
                member.person,
            )
        })
        .collect();
    assert_eq!(
        names,
        vec![
            ("U0", Some("owen"), None),
            ("U1", Some("Yuki"), Some(yuki)),
            ("U2", Some("sam"), None),
        ],
        "a contact keeps its name"
    );
    Ok(())
}

#[test]
fn a_member_map_naming_no_member_or_two_owners_is_refused() -> TestResult {
    let mut workspace = slack::decode(&export(), MAX_RECORD_BYTES)?;
    let stranger = slack::parse_member_map(r#"{"U9": null}"#)?;
    assert!(
        workspace.map_members(&stranger).is_err(),
        "a member id the workspace does not list is refused, not ignored"
    );
    let two_owners = slack::parse_member_map(r#"{"U0": "owner", "U1": "owner"}"#)?;
    assert!(workspace.map_members(&two_owners).is_err());
    assert!(slack::parse_member_map("[]").is_err());
    assert!(slack::parse_member_map(r#"{"U1": 7}"#).is_err());
    assert!(slack::parse_member_map(r#"{"U1": "not hex"}"#).is_err());
    Ok(())
}

// The refusals of an export that does not read one way only.



const USERS: &str = r#"[
  {"id": "U0", "team_id": "T1", "name": "owen", "profile": {}},
  {"id": "U1", "team_id": "T1", "name": "yuki", "profile": {}},
  {"id": "U2", "team_id": "T1", "name": "sam", "profile": {}}
]"#;

const DAY: &str =
    r#"[{"type": "message", "user": "U0", "text": "budget is set", "ts": "1761955600.000100"}]"#;

/// An export named `Example` of the files `files` (by path under the
/// export's folder).
fn refusal_export(files: &[(&str, &str)]) -> SlackExport {
    SlackExport {
        workspace: "Example".to_owned(),
        files: files
            .iter()
            .map(|(path, text)| SlackExportFile {
                path: (*path).to_owned(),
                text: (*text).to_owned(),
            })
            .collect(),
    }
}

fn refusal_decode(files: &[(&str, &str)]) -> Result<SlackWorkspace, IngestError> {
    slack::decode(&refusal_export(files), MAX_RECORD_BYTES)
}

/// The duplicate `decode` refused, as `(kind, id)`.
fn refusal_duplicate(files: &[(&str, &str)]) -> Result<(&'static str, String), Box<dyn std::error::Error>> {
    match refusal_decode(files) {
        Err(IngestError::DuplicateId { kind, id, .. }) => Ok((kind, id)),
        Err(other) => Err(format!("refused for another reason: {other}").into()),
        Ok(_) => Err("the export decodes".into()),
    }
}

/// The field `decode` refused.
fn refusal_refused_field(files: &[(&str, &str)]) -> Result<String, Box<dyn std::error::Error>> {
    match refusal_decode(files) {
        Err(IngestError::InvalidDocumentField { path, .. }) => Ok(path),
        Err(other) => Err(format!("refused for another reason: {other}").into()),
        Ok(_) => Err("the export decodes".into()),
    }
}

#[test]
fn a_conversation_id_listed_twice_is_refused() -> TestResult {
    // The public entry names yuki; the private one with the same id does not.
    let public = (
        "channels.json",
        r#"[{"id": "C1", "name": "board", "created": 1761955100, "members": ["U0", "U1"]}]"#,
    );
    let private = (
        "groups.json",
        r#"[{"id": "C1", "name": "board", "created": 1761955100, "members": ["U0"]}]"#,
    );
    let day = ("board/2026-11-01.json", DAY);
    assert_eq!(
        refusal_duplicate(&[("users.json", USERS), public, private, day])?,
        ("conversation", "C1".to_owned()),
        "an id in two lists"
    );
    let twice = (
        "groups.json",
        r#"[{"id": "G1", "name": "board", "members": ["U0"]},
            {"id": "G1", "name": "plans", "members": ["U0", "U1"]}]"#,
    );
    assert_eq!(
        refusal_duplicate(&[("users.json", USERS), twice])?,
        ("conversation", "G1".to_owned()),
        "an id twice in one list"
    );
    Ok(())
}

#[test]
fn a_folder_two_conversations_would_claim_is_refused() -> TestResult {
    let groups = (
        "groups.json",
        r#"[{"id": "G1", "name": "board", "members": ["U0", "U2"]},
            {"id": "G2", "name": "board", "members": ["U0", "U1"]}]"#,
    );
    let day = ("board/2026-11-01.json", DAY);
    assert_eq!(
        refusal_duplicate(&[("users.json", USERS), groups, day])?,
        ("conversation folder", "board".to_owned()),
        "two conversations of one name"
    );
    // A channel named as a DM's id: the DM's days are found by its id.
    let channels = (
        "channels.json",
        r#"[{"id": "C1", "name": "D1", "members": ["U0", "U1"]}]"#,
    );
    let dms = ("dms.json", r#"[{"id": "D1", "members": ["U0", "U2"]}]"#);
    let dm_day = ("D1/2026-11-01.json", DAY);
    assert_eq!(
        refusal_duplicate(&[("users.json", USERS), channels, dms, dm_day])?,
        ("conversation folder", "D1".to_owned()),
        "a name that is another conversation's id"
    );
    Ok(())
}

#[test]
fn a_conversation_named_by_its_own_id_still_decodes() -> TestResult {
    let groups = (
        "groups.json",
        r#"[{"id": "G1", "name": "G1", "members": ["U0", "U2"]}]"#,
    );
    let workspace = refusal_decode(&[("users.json", USERS), groups, ("G1/2026-11-01.json", DAY)])?;
    assert_eq!(workspace.conversations.len(), 1);
    assert_eq!(workspace.conversations[0].messages.len(), 1);
    Ok(())
}

#[test]
fn members_of_two_workspaces_are_refused() -> TestResult {
    let users = r#"[
      {"id": "U0", "team_id": "T1", "name": "owen", "profile": {}},
      {"id": "UX", "team_id": "T9", "name": "outsider", "profile": {}},
      {"id": "U1", "team_id": "T1", "name": "yuki", "profile": {}}
    ]"#;
    let channels = (
        "channels.json",
        r#"[{"id": "C1", "name": "general", "members": ["U0", "U1"]}]"#,
    );
    let field = refusal_refused_field(&[("users.json", users), channels])?;
    assert!(
        field.starts_with("users.json[1].team_id"),
        "the second workspace's member is named: {field}"
    );
    Ok(())
}

#[test]
fn a_member_naming_no_workspace_beside_one_that_does_still_decodes() -> TestResult {
    let users = r#"[
      {"id": "USLACKBOT", "name": "slackbot", "profile": {}},
      {"id": "U0", "team_id": "T1", "name": "owen", "profile": {}}
    ]"#;
    let workspace = refusal_decode(&[("users.json", users)])?;
    assert_eq!(workspace.key, "T1");
    Ok(())
}

#[test]
fn two_files_at_one_path_are_refused() -> TestResult {
    let owner_only = (
        "groups.json",
        r#"[{"id": "G1", "name": "board", "members": ["U0"]}]"#,
    );
    let widened = (
        "groups.json",
        r#"[{"id": "G1", "name": "board", "members": ["U0", "U1"]}]"#,
    );
    assert_eq!(
        refusal_duplicate(&[("users.json", USERS), owner_only, widened])?,
        ("file", "groups.json".to_owned())
    );
    let day = ("board/2026-11-01.json", DAY);
    assert_eq!(
        refusal_duplicate(&[("users.json", USERS), owner_only, day, day])?,
        ("file", "board/2026-11-01.json".to_owned()),
        "a day file twice"
    );
    Ok(())
}

#[test]
fn an_id_that_is_not_a_slack_id_is_refused() -> TestResult {
    let team = r#"[{"id": "U0", "team_id": "T1:C1", "name": "owen", "profile": {}}]"#;
    assert_eq!(
        refusal_refused_field(&[("users.json", team)])?,
        "users.json[0].team_id",
        "a workspace id holding the separator"
    );
    let member = r#"[{"id": "U0:x", "team_id": "T1", "name": "owen", "profile": {}}]"#;
    assert_eq!(
        refusal_refused_field(&[("users.json", member)])?,
        "users.json[0].id",
        "a member id holding the separator"
    );
    let conversation = (
        "groups.json",
        r#"[{"id": "C1:board", "name": "board", "members": ["U0"]}]"#,
    );
    assert_eq!(
        refusal_refused_field(&[("users.json", USERS), conversation])?,
        "groups.json[0].id",
        "a conversation id holding the separator"
    );
    let listed = (
        "groups.json",
        r#"[{"id": "G1", "name": "board", "members": ["U0", "U1:x"]}]"#,
    );
    assert_eq!(
        refusal_refused_field(&[("users.json", USERS), listed])?,
        "groups.json[0].members",
        "a listed member id holding the separator"
    );
    let long = format!(
        r#"[{{"id": "U{}", "team_id": "T1", "name": "owen", "profile": {{}}}}]"#,
        "0".repeat(128)
    );
    assert_eq!(
        refusal_refused_field(&[("users.json", long.as_str())])?,
        "users.json[0].id",
        "an id longer than a Slack id may be"
    );
    let folder = ("C1:board/2026-11-01.json", DAY);
    let field = refusal_refused_field(&[("users.json", USERS), folder])?;
    assert!(
        field.starts_with("C1:board/"),
        "a folder no list names, holding the separator: {field}"
    );
    Ok(())
}

#[test]
fn a_workspace_keyed_by_its_name_never_keys_as_a_workspace_id() -> TestResult {
    let named = r#"[{"id": "U0", "name": "owen", "profile": {}}]"#;
    let by_name = slack::decode(&SlackExport {
        workspace: "T1".to_owned(),
        files: refusal_export(&[("users.json", named), ("general/2026-11-01.json", DAY)]).files,
    }, MAX_RECORD_BYTES)?;
    let by_id = refusal_decode(&[("users.json", USERS), ("general/2026-11-01.json", DAY)])?;
    assert_eq!(by_id.key, "T1");
    assert_ne!(
        by_name.key, by_id.key,
        "a workspace named T1 keys apart from the workspace whose id is T1"
    );
    assert_ne!(
        by_name.conversations[0].native_id,
        by_id.conversations[0].native_id
    );
    Ok(())
}

#[test]
fn a_message_whose_speaker_or_time_is_not_slacks_does_not_read() -> TestResult {
    let day = (
        "general/2026-11-01.json",
        r#"[
          {"type": "message", "user": "U1:x", "text": "a speaker with the separator", "ts": "1761955300.000100"},
          {"type": "message", "user": "U1", "text": "a time with the separator", "ts": "1761955400.000100:x"},
          {"type": "message", "user": "U1", "text": "a thread with the separator", "ts": "1761955500.000100", "thread_ts": "1761955300.000100:x"},
          {"type": "message", "user": "U1", "text": "a time of seven digits", "ts": "1761955550.0001001"},
          {"type": "message", "user": "U1", "text": "kept", "ts": "1761955600.000100"}
        ]"#,
    );
    let workspace = refusal_decode(&[("users.json", USERS), day])?;
    let general = &workspace.conversations[0];
    let texts: Vec<&str> = general
        .messages
        .iter()
        .map(|message| message.text.as_str())
        .collect();
    assert_eq!(texts, ["kept"]);
    assert_eq!(general.skipped.unreadable, 4);
    Ok(())
}

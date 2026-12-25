//! What holds of every log, whoever wrote it: its pieces make it again to the byte, whatever the door says of how far
//! it came, and it is told whose it is by the rules the import of a folder has.
use super::*;
use proptest::prelude::*;

proptest! {
    /// The door may have the first bytes of this version from a hook that was cut off, and takes as much of each piece
    /// as it likes: it ends with the identical bytes. No piece is longer than the most, leaves a gap or is told twice.
    #[test]
    fn the_pieces_of_a_log_make_it_again(
        bytes in prop::collection::vec(any::<u8>(), 1..400),
        whole in 1_usize..400,
        most in 1_usize..80,
        had in 0_usize..400,
        takes in prop::collection::vec(1_usize..100, 1..8),
    ) {
        let mut got = bytes[..had.min(bytes.len() - 1)].to_vec();
        let mut takes = takes.into_iter().cycle();
        let mut before = None;
        let last = pieces(&bytes, (whole, most), |sent, piece| {
            assert_eq!(piece.is_none(), bytes.len() <= whole);
            match piece {
                None => got = sent.to_vec(),
                Some(piece) => {
                    assert!(!sent.is_empty() && sent.len() <= most);
                    assert_eq!(piece.total, bytes.len());
                    assert_eq!(piece.snapshot, hex::encode(&file_hash(&bytes)));
                    assert!(before.replace(piece.offset) < Some(piece.offset));
                    assert!(piece.offset <= got.len());
                    let end = piece.offset + sent.len();
                    let end = end.min(got.len() + takes.next().unwrap());
                    if got.len() < end {
                        got.extend_from_slice(&sent[got.len() - piece.offset..end - piece.offset]);
                    }
                }
            }
            Ok(json!({"output": if got.len() < bytes.len() {
                json!({"next": got.len()})
            } else {
                json!({"session": "s", "added": 1})
            }}))
        });
        prop_assert!(last.is_ok_and(|last| last["output"]["session"] == "s"));
        prop_assert_eq!(got, bytes);
    }
}

/// An answer that goes no further acknowledges nothing, though it names a session, and is not asked for ever.
#[test]
fn a_door_that_stays_at_a_byte_has_not_taken_the_log() {
    for (stays, asks) in [(0, 1), (4, 2)] {
        let mut asked = 0;
        let last = pieces(&[7; 10], (4, 4), |_, _| {
            asked += 1;
            Ok(json!({"output": {"next": stays, "session": "s", "added": 0}}))
        });
        assert!(matches!(last, Err(Miss::This(_))));
        assert_eq!(asked, asks);
    }
}

#[test]
fn a_log_says_whose_it_is() {
    const OWN: &str = "11111111-aaaa-4aaa-8aaa-000000000001";
    const OTHER: &str = "22222222-bbbb-4bbb-8bbb-000000000002";
    let claude = |of: &str| json!({"type": "user", "sessionId": of}).to_string();
    let codex = |meta: Value| json!({"type": "session_meta", "payload": meta}).to_string();
    let spawned = json!({"subagent": {"thread_spawn": {"parent_thread_id": OWN}}});
    let own = |ends: &str| ends.replace("OWN", OWN).replace("OTHER", OTHER);
    let of = |root: Option<&str>, path: &str, bytes: &str| {
        let mark = Mark {
            session: root.map_or(OWN, |_| "brain-7").into(),
            root: root.map(str::to_owned),
            ..Mark::default()
        };
        whose(&mark, Path::new(&own(path)), bytes.as_bytes())
    };
    let brain = "/b/brain-7/.system_generated/logs/transcript_full.jsonl";
    let rollout = "/s/2026/12/22/rollout-2026-12-22T10-00-00-OWN.jsonl";
    let whole = "/s/2026/12/22/rollout-2026-12-22T10-00-00-OWN";
    let cases = [
        // Claude Code's file is named after its session, also when the session goes on in the file of another.
        (
            of(None, "/p/OWN.jsonl", &claude(OWN)),
            Harness::ClaudeCode,
            OWN,
            None,
        ),
        (
            of(None, "/p/OTHER.jsonl", &claude(OWN)),
            Harness::ClaudeCode,
            OTHER,
            None,
        ),
        // A name that is no session's says nothing against the event.
        (
            of(None, "/p/transcript.jsonl", &claude(OWN)),
            Harness::ClaudeCode,
            OWN,
            None,
        ),
        // A helper lies under its session's folder, or beside the session its lines name.
        (
            of(None, "/p/OTHER/subagents/w/agent-7.jsonl", "{}"),
            Harness::ClaudeCode,
            "agent-7",
            Some(OTHER),
        ),
        (
            of(None, "/p/agent-7.jsonl", &claude(OTHER)),
            Harness::ClaudeCode,
            "agent-7",
            Some(OTHER),
        ),
        (
            of(None, "/p/agent-7.jsonl", "{}"),
            Harness::ClaudeCode,
            "agent-7",
            Some(OWN),
        ),
        // Codex's rollout says its thread, and which one spawned it or was forked for it.
        (
            of(None, rollout, &codex(json!({"id": OWN}))),
            Harness::Codex,
            OWN,
            None,
        ),
        (
            of(None, "/s/kept.jsonl", &codex(json!({"id": OWN}))),
            Harness::Codex,
            OWN,
            None,
        ),
        (
            of(
                None,
                rollout,
                &codex(json!({"id": OWN, "forked_from_id": OTHER})),
            ),
            Harness::Codex,
            OWN,
            Some(OTHER),
        ),
        (
            of(
                None,
                rollout,
                &codex(json!({"id": OTHER, "source": spawned})),
            ),
            Harness::Codex,
            OTHER,
            Some(OWN),
        ),
        (
            of(None, rollout, &json!({"id": OWN}).to_string()),
            Harness::Codex,
            OWN,
            None,
        ),
        // Antigravity's lies under its conversation's own folder; its event names the one it is a helper of.
        (
            of(Some("brain-7"), brain, "{}"),
            Harness::Antigravity,
            "brain-7",
            None,
        ),
        (
            of(Some("brain-1"), brain, "{}"),
            Harness::Antigravity,
            "brain-7",
            Some("brain-1"),
        ),
    ];
    for (n, (told, harness, native, parent)) in cases.into_iter().enumerate() {
        let told = told.unwrap_or_else(|why| panic!("case {n}: {why}"));
        assert_eq!(
            told,
            (harness, native.into(), parent.map(str::to_owned)),
            "case {n}"
        );
    }
    let unsaid = of(None, rollout, "no JSON").unwrap();
    assert_eq!(
        unsaid,
        (
            Harness::Codex,
            own(whole).rsplit('/').next().unwrap().into(),
            None
        )
    );
    // Another session's rollout, that this one did not spawn, is not handed over under this one's event.
    assert!(of(None, rollout, &codex(json!({"id": OTHER}))).is_err());
}

/// A log that the vault does not take is tried less and less often, and never left.
#[test]
fn a_log_that_is_not_taken_waits_longer_each_time() {
    let waits = |misses: u32, seconds: u64| {
        let tried = nanos(SystemTime::now()) - seconds * 1_000_000_000;
        let mark = Mark {
            misses,
            tried,
            ..Mark::default()
        };
        mark.waits()
    };
    assert!(!waits(0, 0) && !waits(TRIED_AT_ONCE - 1, 0));
    assert!(waits(TRIED_AT_ONCE, 30) && !waits(TRIED_AT_ONCE, 90));
    assert!(waits(TRIED_AT_ONCE + 1, 90) && !waits(TRIED_AT_ONCE + 1, 150));
    assert!(waits(u32::MAX, 4 * 3_600) && !waits(u32::MAX, 5 * 3_600));
}

/// A turn is owed until the session names it, once, and what names it is not owed again by a later hook.
#[test]
fn a_turn_is_owed_once() {
    let mut mark = Mark::default();
    mark.owe("r", "t1");
    mark.owe("r", "t1");
    mark.owe("r", "");
    assert_eq!(mark.links.len(), 1);
    mark.bound.push(mark.links.remove(0));
    mark.owe("r", "t1");
    assert!(!mark.owes());
    mark.owe("r", "t2");
    assert!(mark.owes());
}

/// The project a seat's work is joined by is its place's own, and a place in no one project gives none.
#[test]
fn the_project_is_the_places_own() {
    let one = json!({"world": "01", "project": {"One": "02"}}).to_string();
    let whole = json!({"world": "01", "project": "Whole"}).to_string();
    assert_eq!(project_of(Some(&one)).as_deref(), Some("02"));
    for none in [Some(&*whole), Some("no place"), None] {
        assert_eq!(project_of(none), None);
    }
}

/// Carried session logs validate piece metadata, deferred markers, and base64 strictly (fail closed).
#[test]
fn carried_session_log_validates_pieces_and_rejects_malformed() {
    use base64::Engine;
    let b64 = |s: &str| base64::engine::general_purpose::STANDARD.encode(s.as_bytes());
    let of = |v: Value| SessionLog::of(v.as_object().unwrap());

    // Valid piece, deferred marker, empty mark-only array, and null (codex no-log).
    let piece = of(json!({
        "session_id": "s-1",
        "session_log": [{
            "name": "s-1.jsonl",
            "base64": b64("hello"),
            "snapshot": "abcdef0123456789",
            "offset": 5,
            "total": 10,
            "head": b64("first"),
            "helper": false
        }]
    }));
    assert!(!piece.invalid() && piece.alone() && piece.carried().is_none());

    let deferred = of(json!({
        "hook_event_name": "Stop",
        "session_id": "s-1",
        "session_log": {"deferred": true}
    }));
    assert!(!deferred.invalid() && !deferred.alone());

    let start_mark = of(json!({"session_id": "s-1", "session_log": []}));
    assert!(!start_mark.invalid() && start_mark.alone());

    let codex_null = of(json!({"session_id": "s-1", "session_log": null}));
    assert!(!codex_null.invalid() && !codex_null.alone());

    // Malformed payloads MUST set invalid().
    for bad in [
        json!({"session_id": "s-1", "session_log": [{"name": "s-1.jsonl", "base64": "!!!not-b64!!!"}]}),
        json!({"session_id": "s-1", "session_log": [{"name": "", "base64": b64("x")}]}),
        json!({"session_id": "s-1", "session_log": [{"name": "s.jsonl", "base64": b64("x"), "offset": 0}]}),
        json!({"session_id": "s-1", "session_log": [{"name": "s.jsonl", "base64": b64("xx"), "snapshot": "abc", "offset": 9, "total": 10}]}),
        json!({"session_id": "s-1", "session_log": [{"name": "s.jsonl", "base64": "", "snapshot": "abc", "offset": 0, "total": 10}]}),
        json!({"session_id": "s-1", "session_log": [{"name": "s.jsonl", "base64": b64("x"), "snapshot": "bad space", "offset": 0, "total": 10}]}),
        json!({"session_id": "s-1", "session_log": {"deferred": false}}),
        json!({"session_id": "s-1", "session_log": 42}),
    ] {
        assert!(of(bad.clone()).invalid(), "expected invalid: {bad}");
    }
}

/// Turn digests match concatenated parts byte-for-byte regardless of how Talk splits messages.
#[test]
fn turn_digest_matches_concatenated_parts() {
    let parts = vec![
        "[oneiron.exchange/1]\nexternal text 3:ask".to_string(),
        "\nlead text 4:said\nend 15:\nseat end: c / m".to_string(),
    ];
    let joined = parts.concat();
    assert_eq!(turn_digest(&parts), turn_digest_str(&joined));
    assert_ne!(turn_digest(&parts), turn_digest_str(&format!("{joined}!")));
}

#[test]
fn parse_ask_answer_treats_only_kept_zero_added_as_kept_and_unknown_as_not_kept() {
    assert_eq!(
        parse_ask_answer(
            Ok(json!({
                "output": {"session": "sess-1", "added": 0},
                "receipt": {"actor": {"id": "actor-1"}}
            })),
            10_000,
        ),
        AskOutcome::Kept {
            session: "sess-1".into(),
            actor: Some("actor-1".into()),
        }
    );
    assert_eq!(
        parse_ask_answer(Ok(json!({"output": {"next": 0}})), 10_000),
        AskOutcome::Next(0)
    );
    assert_eq!(
        parse_ask_answer(Ok(json!({"output": {"next": 4096}})), 10_000),
        AskOutcome::Next(4096)
    );
    assert_eq!(
        parse_ask_answer(Ok(json!({"output": {"next": 10_000}})), 10_000),
        AskOutcome::Unknown
    );
    assert_eq!(
        parse_ask_answer(
            Err(Miss::This(
                "import.session is refused (import.input_unreadable)".into()
            )),
            10_000,
        ),
        AskOutcome::Unknown
    );
    assert_eq!(
        parse_ask_answer(Err(Miss::NoAnswer("deadline exceeded".into())), 10_000),
        AskOutcome::Unknown
    );
    assert_eq!(
        parse_ask_answer(Ok(json!({"output": {"status": "maybe"}})), 10_000),
        AskOutcome::Unknown
    );
    assert_eq!(
        parse_ask_answer(
            Ok(json!({"output": {"session": "sess-1", "added": 1}})),
            10_000
        ),
        AskOutcome::Unknown
    );
    assert_eq!(
        parse_ask_answer(Ok(json!({"output": {"session": "", "added": 0}})), 10_000),
        AskOutcome::Unknown
    );
    assert_eq!(
        parse_ask_answer(
            Ok(json!({"output": {"session": "sess-1", "added": 0, "next": 0}})),
            10_000,
        ),
        AskOutcome::Unknown
    );
}

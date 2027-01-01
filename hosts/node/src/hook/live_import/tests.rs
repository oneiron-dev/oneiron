//! What holds of every log, whoever wrote it: its pieces make it again to the byte, whatever the door says of how far
//! it came, and it is told whose it is by the rules the import of a folder has.
use super::*;
use proofs_host::native::StandInDoor;
use proptest::prelude::*;

fn pending_log(door: &StandInDoor) -> Hook {
    let mut hook = Hook::for_test(door.door.clone());
    let folder = door.key_folder();
    let path = folder.join("pending.jsonl");
    fs::write(&path, "{}\n").unwrap();
    Mark {
        session: "pending".into(),
        log: Some(path.to_string_lossy().into_owned()),
        owed: true,
        ..Mark::default()
    }
    .write(&folder);
    hook.folder = Some(folder);
    hook
}

#[test]
fn expired_start_leaves_the_pending_log_untouched_without_calling_the_door() {
    let door = StandInDoor::new(|_, _| Value::Null);
    let mut hook = pending_log(&door);
    let file = Mark::file(hook.folder.as_deref().unwrap(), "pending");
    let before = fs::read(&file).unwrap();
    for limit in [Some(Duration::from_secs(2)), None] {
        hook.known_deadline.set(limit);
        hook.started = Deadline::now() - limit.unwrap_or(USUAL) - Duration::from_secs(1);
        recover(&hook, Some("pending"), false);
        assert!(door.heard().is_empty());
        assert_eq!(fs::read(&file).unwrap(), before);
    }
}

#[test]
fn recovery_can_only_wait_until_the_original_start_deadline() {
    let clock = host_door_client::ManualClock::default();
    let _entered = clock.enter();
    let (send, waits) = std::sync::mpsc::channel();
    let door = StandInDoor::new(move |_, params| {
        if params["verb"] == SESSION_IMPORT {
            send.send(clock.awaited()).unwrap();
        }
        json!({"result": {"answer": "done", "output": {"session": "kept", "added": 1}}})
    });
    let mut hook = pending_log(&door);
    hook.known_deadline.set(Some(Duration::from_secs(5)));
    // Less than recovery's usual 30% share remains.
    hook.started = Deadline::now() - Duration::from_secs(4);
    recover(&hook, Some("pending"), false);
    assert_eq!(waits.try_recv().unwrap(), Some(Duration::from_secs(1)));
}

#[test]
fn live_import_limit_reuses_hooks_resolved_start_deadline() {
    let door = StandInDoor::new(|_, _| Value::Null);
    let hook = Hook::for_test(door.door.clone());
    let resolved = Duration::from_millis(180_000);
    hook.known_deadline.set(Some(resolved));

    assert_eq!(limit(&hook), resolved);
    assert!(door.heard().is_empty());
}

#[test]
fn without_a_start_deadline_the_setting_read_gets_the_full_usual_wait() {
    let clock = host_door_client::ManualClock::default();
    let _entered = clock.enter();
    let door = StandInDoor::new(move |_, params| {
        if params["verb"] == "setting.read" {
            clock.advance(Duration::from_secs(9));
        }
        json!({"result": {"answer": "done", "output": {"value": {"Int": 60_000}}}})
    });
    assert_eq!(
        limit(&Hook::for_test(door.door.clone())),
        Duration::from_secs(60)
    );
}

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
    use Harness::{Antigravity, ClaudeCode, Codex};
    let same = |actual: Result<_, String>, harness, native: &str, parent: Option<&str>| {
        assert_eq!(
            actual.unwrap(),
            (harness, native.to_owned(), parent.map(str::to_owned))
        );
    };
    let claude_file = |path: &str, body: &str, id: &str, parent: Option<&str>| {
        same(of(None, path, body), ClaudeCode, id, parent)
    };
    claude_file("/p/OWN.jsonl", &claude(OWN), OWN, None);
    claude_file("/p/OTHER.jsonl", &claude(OWN), OTHER, None);
    claude_file("/p/transcript.jsonl", &claude(OWN), OWN, None);
    claude_file(
        "/p/OTHER/subagents/w/agent-7.jsonl",
        "{}",
        "agent-7",
        Some(OTHER),
    );
    claude_file("/p/agent-7.jsonl", &claude(OTHER), "agent-7", Some(OTHER));
    claude_file("/p/agent-7.jsonl", "{}", "agent-7", Some(OWN));

    let meta = codex(json!({"id": OWN}));
    let fork = codex(json!({"id":OWN,"forked_from_id":OTHER}));
    let child = codex(json!({"id":OTHER,"source":spawned}));
    let plain = json!({"id":OWN}).to_string();
    for path in [rollout, "/s/kept.jsonl"] {
        same(of(None, path, &meta), Codex, OWN, None);
    }
    same(of(None, rollout, &fork), Codex, OWN, Some(OTHER));
    same(of(None, rollout, &child), Codex, OTHER, Some(OWN));
    same(of(None, rollout, &plain), Codex, OWN, None);
    same(
        of(None, rollout, "no JSON"),
        Codex,
        own(whole).rsplit('/').next().unwrap(),
        None,
    );
    assert!(of(None, rollout, &codex(json!({"id":OTHER}))).is_err());

    for (root, parent) in [("brain-7", None), ("brain-1", Some("brain-1"))] {
        same(of(Some(root), brain, "{}"), Antigravity, "brain-7", parent);
    }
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

#[test]
fn carried_log_accepts_only_valid_pieces_or_explicit_handoff() {
    use base64::Engine;
    let encoded = |s: &str| base64::engine::general_purpose::STANDARD.encode(s);
    let log = |value: Value| {
        let mut event = json!({"session_id": "s-1", "session_log": value});
        if value.is_object() {
            event["hook_event_name"] = json!("Stop");
        }
        SessionLog::of(event.as_object().unwrap())
    };
    let piece = json!({"name":"s-1.jsonl","base64":encoded("hello"),"snapshot":"abcdef0123456789",
                     "offset":5,"total":10,"head":encoded("first"),"helper":false});
    let valid = log(json!([piece]));
    assert!(!valid.invalid() && valid.alone() && valid.carried().is_none());
    for (input, alone) in [
        (json!([]), true),
        (Value::Null, false),
        (json!({"deferred":true}), false),
    ] {
        let valid = log(input);
        assert!(!valid.invalid());
        assert_eq!(valid.alone(), alone);
    }
    for (field, bad) in [
        ("base64", json!("!!!not-b64!!!")),
        ("base64", json!("")),
        ("name", json!("")),
        ("snapshot", json!("bad space")),
        ("offset", json!(9)),
    ] {
        let mut broken = piece.clone();
        broken[field] = bad;
        assert!(log(json!([broken])).invalid(), "{field}");
    }
    for invalid in [
        json!([{"name":"s.jsonl","base64":encoded("x"),"offset":0}]),
        json!({"deferred":false}),
        json!(42),
    ] {
        assert!(log(invalid).invalid());
    }
}

#[test]
fn a_carried_log_acknowledgement_names_a_session_or_a_valid_offset() {
    use AskOutcome::{Kept, Next, Unknown};
    let parse = |output| {
        let answer = json!({"output":output,"receipt":{"actor":{"id":"actor-1"}}});
        parse_ask_answer(Ok(answer), 10_000).unwrap()
    };
    let kept = Kept {
        session: "sess-1".into(),
        actor: Some("actor-1".into()),
    };
    assert_eq!(parse(json!({"session":"sess-1","added":0})), kept);
    for offset in [0, 4096] {
        assert_eq!(parse(json!({"next":offset})), Next(offset));
    }
    for output in [
        json!({"next":10_000}),
        json!({"status":"maybe"}),
        json!({"session":"sess-1","added":1}),
        json!({"session":"","added":0}),
        json!({"session":"sess-1","added":0,"next":0}),
    ] {
        assert_eq!(parse(output), Unknown);
    }
    for (miss, why) in [
        (
            Miss::This as fn(String) -> Miss,
            "import.session is refused (import.input_unreadable)",
        ),
        (Miss::NoAnswer, "deadline exceeded"),
        (
            Miss::NotInForce,
            "import.session is refused (gate.no_such_verb)",
        ),
    ] {
        assert_eq!(
            parse_ask_answer(Err(miss(why.into())), 10_000),
            Err(miss(why.into()))
        );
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

proptest! {
    /// Every mark state obeys back-off, 7-day expiry, settled cleanup, and A3 gating: no carried
    /// or absent mark lives past WAITED_DAYS, no backed-off mark is due, and no open-turn mark is
    /// removed by session-log expiry.
    #[test]
    fn every_mark_state_obeys_expiry_backoff_and_exit_rules(
        location in 0_u8..3,        // 0 = carried, 1 = local absent, 2 = local present
        own in any::<bool>(),
        named in any::<bool>(),
        owed in any::<bool>(),
        has_link in any::<bool>(),
        has_unsure_turn in any::<bool>(),
        has_unsure_version in any::<bool>(),
        harness_kind in 0_u8..3,    // 0 = live local, 1 = gone local, 2 = far unknown
        has_open_turn in any::<bool>(),
        open_gone in any::<bool>(),
        misses in 0_u32..=5,
        tried_recent in any::<bool>(),
        expired in any::<bool>(),
        sent_matches in any::<bool>(),
        from_kit in any::<bool>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let session = "prop-sess";
        let now = nanos(SystemTime::now());
        use crate::hook::{BEAT_BOUND_SECONDS, KEPT_BY};
        let local = cfg!(target_os = "linux");
        // A remote keeper cannot be alive on a seven-day-old beat.
        let harness_kind = if !local && expired && harness_kind == 0 {
            2
        } else {
            harness_kind
        };
        let age_secs = if expired {
            WAITED_DAYS * 86_400 + 60
        } else if !local && harness_kind == 1 {
            BEAT_BOUND_SECONDS + 60
        } else {
            10
        };
        let at = now.saturating_sub(age_secs * 1_000_000_000);
        let tried = now.saturating_sub(if tried_recent { 10 } else { 20_000 } * 1_000_000_000);
        let harness = |kind| {
            if kind == 2 {
                return format!("{MACHINE}remote boot\n{HARNESS}far 10.0.0.7 5");
            }
            if local {
                let pid = if kind == 0 {
                    lineage().remove(0)
                } else {
                    "999999999/1".to_owned()
                };
                format!("{MACHINE}{}\n{HARNESS}{pid}", this_machine())
            } else {
                format!("{MACHINE}remote boot\n{HARNESS}far sshd\n{KEPT_BY}123/1 remote boot")
            }
        };
        let runs = harness(harness_kind);
        let log_path = folder.join("log.jsonl");
        let mut sent = BTreeMap::new();
        let log = (location != 0).then(|| log_path.to_string_lossy().into_owned());
        if location == 2 {
            fs::write(&log_path, "{}\n").unwrap();
            if sent_matches {
                sent.insert(log.clone().unwrap(), Stamp::of(&log_path).unwrap());
            }
        }
        let mark = Mark {
            session: session.into(),
            at,
            log,
            named,
            runs,
            owed,
            sent,
            misses,
            tried,
            links: has_link
                .then(|| Link {
                    room: "r1".into(),
                    turn: "t1".into(),
                })
                .into_iter()
                .collect(),
            unsure_turns: has_unsure_turn
                .then(|| UnsureTurn {
                    room: "r1".into(),
                    digest: None,
                })
                .into_iter()
                .collect(),
            unsure_version: has_unsure_version.then(|| UnsureVersion {
                harness: Harness::ClaudeCode,
                native: session.into(),
                snapshot: "a".repeat(64),
                total: 1024,
                link: None,
            }),
            ..Mark::default()
        };
        prop_assert_eq!(mark.lives(), harness_kind == 0);
        prop_assert_eq!(mark.gone(), harness_kind == 1);
        if has_open_turn {
            let path = open_file(folder, &mark.name());
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let open = harness(u8::from(open_gone));
            fs::write(
                &path,
                format!("{}\n{at}\n1/1\n{open}\nroom r1\nturn t-open\n", mark.name()),
            )
            .unwrap();
            if !local && open_gone {
                let stale = SystemTime::now() - Duration::from_secs(BEAT_BOUND_SECONDS + 60);
                fs::File::open(&path).unwrap().set_modified(stale).unwrap();
            }
            prop_assert_eq!(standing(folder, &mark.name()).unwrap().1, open_gone);
        }
        mark.write(folder);
        let mark_file = Mark::file(folder, session);
        let waits = tried_recent && misses >= 3;
        let owes = owed || has_link || has_unsure_turn || has_unsure_version;
        prop_assert_eq!(mark.waits(), waits);
        prop_assert_eq!(mark.owes(), owes);
        let caller = if own { session } else { "other-sess" };
        let due = mark.due(folder, Some(caller), None, from_kit).is_some();
        let remains = mark_file.exists();

        if waits || (location != 2 && from_kit) {
            prop_assert!(!due);
        }
        if own {
            prop_assert!(remains);
        }
        if has_open_turn {
            prop_assert!(open_file(folder, session).exists());
        }

        let absent_expired = location != 2 && expired && (location == 0 || harness_kind != 0);
        let carried_settled = location == 0 && !owes && harness_kind != 0 && !has_open_turn;
        let local_settled = location == 2
            && !owes
            && !waits
            && sent_matches
            && !has_open_turn
            && (harness_kind == 1 || (harness_kind == 2 && expired));
        if !own && (absent_expired || carried_settled || local_settled) {
            prop_assert!(!due && !remains);
        }
        if has_unsure_version && !waits {
            if location == 0 && !from_kit && (own || (!expired && (named || harness_kind != 1))) {
                prop_assert!(due);
            }
            if location == 2 {
                prop_assert_eq!(due, own || !has_open_turn || open_gone);
            }
        }
    }
}

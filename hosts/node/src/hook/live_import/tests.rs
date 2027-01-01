//! What holds of every log, whoever wrote it: its pieces make it again to the byte, whatever the door says of how far
//! it came, and it is told whose it is by the rules the import of a folder has.
use super::*;
use proofs_host::native::StandInDoor;
use proptest::prelude::*;

fn hook_at(door: &StandInDoor) -> Hook {
    Hook {
        started: Instant::now(),
        count_set: false,
        initial_limit: RefCell::new(None),
        known_deadline: std::cell::Cell::new(None),
        notice: RefCell::new(None),
        silent: Default::default(),
        door: door.door.clone(),
        key: None,
        folder: None,
        place: None,
        room: None,
        placing: Default::default(),
        table: None,
        handoff: Default::default(),
        cwd: None,
        attachments: Default::default(),
    }
}

fn pending_log(door: &StandInDoor) -> Hook {
    let mut hook = hook_at(door);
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
    let hook = hook_at(&door);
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
    assert_eq!(limit(&hook_at(&door)), Duration::from_secs(60));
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
        Ok(AskOutcome::Kept {
            session: "sess-1".into(),
            actor: Some("actor-1".into()),
        })
    );
    assert_eq!(
        parse_ask_answer(Ok(json!({"output": {"next": 0}})), 10_000),
        Ok(AskOutcome::Next(0))
    );
    assert_eq!(
        parse_ask_answer(Ok(json!({"output": {"next": 4096}})), 10_000),
        Ok(AskOutcome::Next(4096))
    );
    assert_eq!(
        parse_ask_answer(Ok(json!({"output": {"next": 10_000}})), 10_000),
        Ok(AskOutcome::Unknown)
    );
    assert_eq!(
        parse_ask_answer(
            Err(Miss::This(
                "import.session is refused (import.input_unreadable)".into()
            )),
            10_000,
        ),
        Err(Miss::This(
            "import.session is refused (import.input_unreadable)".into()
        ))
    );
    assert_eq!(
        parse_ask_answer(Err(Miss::NoAnswer("deadline exceeded".into())), 10_000),
        Err(Miss::NoAnswer("deadline exceeded".into()))
    );
    assert_eq!(
        parse_ask_answer(
            Err(Miss::NotInForce(
                "import.session is refused (gate.no_such_verb)".into()
            )),
            10_000,
        ),
        Err(Miss::NotInForce(
            "import.session is refused (gate.no_such_verb)".into()
        ))
    );
    assert_eq!(
        parse_ask_answer(Ok(json!({"output": {"status": "maybe"}})), 10_000),
        Ok(AskOutcome::Unknown)
    );
    assert_eq!(
        parse_ask_answer(
            Ok(json!({"output": {"session": "sess-1", "added": 1}})),
            10_000
        ),
        Ok(AskOutcome::Unknown)
    );
    assert_eq!(
        parse_ask_answer(Ok(json!({"output": {"session": "", "added": 0}})), 10_000),
        Ok(AskOutcome::Unknown)
    );
    assert_eq!(
        parse_ask_answer(
            Ok(json!({"output": {"session": "sess-1", "added": 0, "next": 0}})),
            10_000,
        ),
        Ok(AskOutcome::Unknown)
    );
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
        let harness_kind = if !local && expired && harness_kind == 0 { 2 } else { harness_kind };
        let age_secs = if expired {
            WAITED_DAYS * 86_400 + 60
        } else if !local && harness_kind == 1 {
            BEAT_BOUND_SECONDS + 60
        } else {
            10
        };
        let at = now.saturating_sub(age_secs * 1_000_000_000);
        let tried = if tried_recent {
            now.saturating_sub(10 * 1_000_000_000)
        } else {
            now.saturating_sub(20_000 * 1_000_000_000)
        };
        let harness = |kind| {
            if kind == 2 {
                return format!("{MACHINE}remote boot\n{HARNESS}far 10.0.0.7 5");
            }
            if local {
                let pid = if kind == 0 { lineage().remove(0) } else { "999999999/1".to_owned() };
                format!("{MACHINE}{}\n{HARNESS}{pid}", this_machine())
            } else {
                format!("{MACHINE}remote boot\n{HARNESS}far sshd\n{KEPT_BY}123/1 remote boot")
            }
        };
        let runs = harness(harness_kind);
        let log_path = folder.join("log.jsonl");
        let mut sent = BTreeMap::new();
        let log = match location {
            0 => None,
            1 => Some(log_path.to_string_lossy().into_owned()),
            _ => {
                fs::write(&log_path, "{}\n").unwrap();
                if sent_matches {
                    sent.insert(
                        log_path.to_string_lossy().into_owned(),
                        Stamp::of(&log_path).unwrap(),
                    );
                }
                Some(log_path.to_string_lossy().into_owned())
            }
        };
        let mut mark = Mark {
            session: session.into(),
            at,
            log,
            named,
            runs,
            owed,
            links: if has_link {
                vec![Link { room: "r1".into(), turn: "t1".into() }]
            } else {
                Vec::new()
            },
            unsure_turns: if has_unsure_turn {
                vec![UnsureTurn { room: "r1".into(), digest: None }]
            } else {
                Vec::new()
            },
            sent,
            misses,
            tried,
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
                &path, format!("{}\n{at}\n1/1\n{open}\nroom r1\nturn t-open\n", mark.name()),
            ).unwrap();
            if !local && open_gone {
                let stale = SystemTime::now() - Duration::from_secs(BEAT_BOUND_SECONDS + 60);
                fs::File::open(&path).unwrap().set_modified(stale).unwrap();
            }
            prop_assert_eq!(standing(folder, &mark.name()).unwrap().1, open_gone);
        }
        mark.write(folder);
        let mark_file = Mark::file(folder, session);
        let waits = mark.waits();
        let owes = mark.owes();
        let caller = if own { Some(session) } else { Some("other-sess") };

        let result = mark.due(folder, caller, None, from_kit);

        // 1. Back-off law: a waiting mark is never due.
        if waits {
            prop_assert!(result.is_none());
        }
        // 2. Kit-start law: A3 never fires for carried/absent marks when from_kit is true.
        if location != 2 && from_kit {
            prop_assert!(result.is_none());
        }
        // 3. Own-mark preservation: own mark is never removed by due.
        if own {
            prop_assert!(mark_file.exists());
        }
        // 4. 7-day expiry law: non-own carried or unlive absent marks older than WAITED_DAYS are always let go.
        if !own && location != 2 && expired && (location == 0 || harness_kind != 0) {
            prop_assert!(result.is_none());
            prop_assert!(!mark_file.exists());
            if has_open_turn {
                prop_assert!(open_file(folder, session).exists());
            }
        }
        // 5. Carried settled cleanup: non-own settled carried mark with no open turn and unlive harness is removed.
        if !own && location == 0 && !owes && harness_kind != 0 && !has_open_turn {
            prop_assert!(result.is_none());
            prop_assert!(!mark_file.exists());
        }
        // 6. Carried A3 activation: non-expired, non-waiting, non-kit unsure carried mark is due (even if an open turn stands).
        if location == 0
            && has_unsure_version
            && !from_kit
            && !waits
            && (own || (!expired && (named || harness_kind != 1)))
        {
            prop_assert!(result.is_some());
        }
        // 7. Local settled cleanup: non-own local mark with nothing owed, not waiting, unchanged file, no open turn, gone or unknown+expired is removed.
        if !own
            && location == 2
            && !owes
            && !waits
            && sent_matches
            && !has_open_turn
            && (harness_kind == 1 || (harness_kind == 2 && expired))
        {
            prop_assert!(result.is_none());
            prop_assert!(!mark_file.exists());
        }
        // 8. Hybrid local present + unsure_version: never silently dropped; due whenever not waiting
        //    and either own, closed, or open turn is gone.
        if location == 2
            && has_unsure_version
            && !waits
            && (own || !has_open_turn || open_gone)
        {
            prop_assert!(result.is_some());
        }
    }
}

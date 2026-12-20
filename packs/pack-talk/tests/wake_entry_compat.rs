//! Wire compatibility, seat-frame layout, upgrade acceptance, and door checks for wake model entries.

use core_pack_api::FormWalker;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::{Declaration, Version};
use pack_talk::forms::{self, WakeArgs, WakeClock, WakeLine};
use pack_talk::placed::{
    Action, Binding, Claim, Finish, GuardedWake, Outcome, OutcomeRef, SEAT_TAG, WakeInput,
    WakeOutput, Win, decode_read_args, decode_take_args, encode_read_args, encode_take_args,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

#[test]
fn wake_entry_compat() {
    check_legacy_and_truncated_plain_frames();
    check_named_plain_and_seat_frames();
    check_registered_forms();
    check_upgrade_and_door_behavior();
}

const P: Purpose = Purpose::new("talk.wake_entry_compat");
const OWNER: &str = "owner";
const LEAD: &str = "lead-birch";
const CARRIER: &str = "carrier-birch";

fn tid(n: u64) -> Id {
    Id::of(P, &[&n.to_be_bytes()])
}

fn sample_clock(due: bool) -> WakeClock {
    WakeClock {
        gap_s: 30,
        per_hour: 6,
        deadline_s: 120,
        stop_revision: tid(50).to_hex(),
        due_token: due.then(|| tid(51).to_hex()),
    }
}

fn sample_win(n: u64) -> Win {
    Win {
        order: tid(n + 1),
        key: tid(n + 2),
        machine: tid(n + 3),
        generation: tid(n + 4),
        session: tid(n + 5),
    }
}

fn sample_binding() -> Binding {
    Binding {
        room: tid(10),
        lead: tid(11),
        carrier: tid(12),
        workload: tid(13),
        authority: tid(14),
    }
}

fn sample_claim() -> Claim {
    Claim {
        place: Place::whole_world(tid(20)),
        prior: 3,
        token: tid(21).to_hex(),
        entry: None,
        control: tid(22).to_hex(),
        revision: tid(23),
        win: sample_win(100),
    }
}

fn check_legacy_and_truncated_plain_frames() {
    let room = tid(1);
    let lead = tid(2);

    // 1. Legacy 3-field WakeArgs (ends at EOF after page).
    for page in [None, Some(64u32)] {
        let old_args = postcard::to_allocvec(&(room, lead, page)).unwrap();
        let expected = WakeArgs {
            room,
            lead,
            page,
            expect_entry: None,
        };
        assert_eq!(
            postcard::from_bytes::<WakeArgs>(&old_args).unwrap(),
            expected
        );
        assert_eq!(
            postcard::from_bytes::<WakeInput>(&old_args).unwrap(),
            WakeInput::Plain(expected.clone())
        );
        assert_eq!(
            decode_read_args(&old_args).unwrap(),
            WakeInput::Plain(expected.clone())
        );
        assert_eq!(
            decode_take_args(&old_args).unwrap(),
            WakeInput::Plain(expected)
        );

        // Truncated or bad expect_entry after page is always an error, never absent.
        for bad_tail in [
            &[0x01u8][..],
            &[0x01, 0x04, b'p', b'l'][..],
            &[0x02][..],
            &[0x01, 0x02, 0xff, 0xfe][..],
        ] {
            let mut cut = old_args.clone();
            cut.extend_from_slice(bad_tail);
            assert!(postcard::from_bytes::<WakeArgs>(&cut).is_err());
            assert!(postcard::from_bytes::<WakeInput>(&cut).is_err());
            assert!(decode_read_args(&cut).is_err());
            assert!(decode_take_args(&cut).is_err());
        }
    }

    // 2. Legacy 4-, 5-, and 6-field WakeLine frames (each ending at EOF).
    let line_text = "due now: the wake the lead set: check totals".to_owned();
    let f4 = postcard::to_allocvec(&(&line_text, false, 7u64, 2u64)).unwrap();
    let want4 = WakeLine {
        line: line_text.clone(),
        taken: false,
        rows: 7,
        takes: 2,
        clock: None,
        watch_ids: vec![],
        entry: None,
    };
    assert_eq!(postcard::from_bytes::<WakeLine>(&f4).unwrap(), want4);
    assert_eq!(
        postcard::from_bytes::<WakeOutput>(&f4).unwrap(),
        WakeOutput::Plain(want4)
    );

    // Cut-off line string is an error.
    assert!(postcard::from_bytes::<WakeLine>(&f4[..8]).is_err());
    assert!(postcard::from_bytes::<WakeOutput>(&f4[..8]).is_err());

    for clock in [None, Some(sample_clock(true))] {
        let f5 = postcard::to_allocvec(&(&line_text, false, 7u64, 2u64, &clock)).unwrap();
        let want5 = WakeLine {
            line: line_text.clone(),
            taken: false,
            rows: 7,
            takes: 2,
            clock: clock.clone(),
            watch_ids: vec![],
            entry: None,
        };
        assert_eq!(postcard::from_bytes::<WakeLine>(&f5).unwrap(), want5);
        assert_eq!(
            postcard::from_bytes::<WakeOutput>(&f5).unwrap(),
            WakeOutput::Plain(want5)
        );

        // Truncated clock (some tag with missing/cut-off WakeClock).
        if clock.is_some() {
            let partial_clock = &f5[..f4.len() + 3];
            assert!(postcard::from_bytes::<WakeLine>(partial_clock).is_err());
            assert!(postcard::from_bytes::<WakeOutput>(partial_clock).is_err());
        }

        for watch_ids in [vec![], vec![tid(80), tid(81)]] {
            let f6 = postcard::to_allocvec(&(&line_text, false, 7u64, 2u64, &clock, &watch_ids))
                .unwrap();
            let want6 = WakeLine {
                line: line_text.clone(),
                taken: false,
                rows: 7,
                takes: 2,
                clock: clock.clone(),
                watch_ids: watch_ids.clone(),
                entry: None,
            };
            assert_eq!(postcard::from_bytes::<WakeLine>(&f6).unwrap(), want6);
            assert_eq!(
                postcard::from_bytes::<WakeOutput>(&f6).unwrap(),
                WakeOutput::Plain(want6)
            );

            // Truncated watch_ids must fail.
            if !watch_ids.is_empty() {
                let partial_watch = &f6[..f5.len() + 5];
                assert!(postcard::from_bytes::<WakeLine>(partial_watch).is_err());
                assert!(postcard::from_bytes::<WakeOutput>(partial_watch).is_err());
            }

            // Truncated entry (field 7) must fail, never read as absent.
            for bad_entry in [
                &[0x01u8][..],
                &[0x01, 0x04, b'p', b'l'][..],
                &[0x02][..],
                &[0x01, 0x02, 0xff, 0xfe][..],
            ] {
                let mut cut = f6.clone();
                cut.extend_from_slice(bad_entry);
                assert!(postcard::from_bytes::<WakeLine>(&cut).is_err());
                assert!(postcard::from_bytes::<WakeOutput>(&cut).is_err());
            }
        }
    }
}

fn check_named_plain_and_seat_frames() {
    let room = tid(1);
    let lead = tid(2);

    // Named plain WakeArgs & WakeLine round-trips (postcard + JSON).
    for expect in [None, Some(String::new()), Some("plan".into())] {
        let args = WakeArgs {
            room,
            lead,
            page: Some(64),
            expect_entry: expect.clone(),
        };
        let wire = postcard::to_allocvec(&args).unwrap();
        let tuple_wire = postcard::to_allocvec(&(room, lead, Some(64u32), &expect)).unwrap();
        assert_eq!(wire, tuple_wire);
        assert_eq!(postcard::from_bytes::<WakeArgs>(&wire).unwrap(), args);
        assert_eq!(
            postcard::from_bytes::<WakeInput>(&wire).unwrap(),
            WakeInput::Plain(args.clone())
        );
        assert_eq!(
            decode_read_args(&wire).unwrap(),
            WakeInput::Plain(args.clone())
        );
        assert_eq!(
            decode_take_args(&wire).unwrap(),
            WakeInput::Plain(args.clone())
        );

        let j_args = serde_json::to_value(&args).unwrap();
        assert_eq!(serde_json::from_value::<WakeArgs>(j_args).unwrap(), args);
        let j_in = serde_json::to_value(WakeInput::Plain(args.clone())).unwrap();
        assert_eq!(
            serde_json::from_value::<WakeInput>(j_in).unwrap(),
            WakeInput::Plain(args.clone())
        );
    }

    // Explicit null and absent expect_entry in JSON both decode as None.
    let absent_json = json!({"room": room, "lead": lead, "page": 64});
    let null_json = json!({"room": room, "lead": lead, "page": 64, "expect_entry": null});
    for val in [absent_json, null_json] {
        let decoded: WakeInput = serde_json::from_value(val).unwrap();
        assert_eq!(
            decoded,
            WakeInput::Plain(WakeArgs {
                room,
                lead,
                page: Some(64),
                expect_entry: None,
            })
        );
    }

    // 7-field WakeLine postcard wire order & JSON always-emitted entry.
    for entry in [None, Some(String::new()), Some("plan".into())] {
        let line = WakeLine {
            line: "taken: the wake the lead set: check totals".into(),
            taken: true,
            rows: 9,
            takes: 4,
            clock: Some(sample_clock(true)),
            watch_ids: vec![tid(90)],
            entry: entry.clone(),
        };
        let wire = postcard::to_allocvec(&line).unwrap();
        let expected_wire = postcard::to_allocvec(&(
            &line.line,
            line.taken,
            line.rows,
            line.takes,
            &line.clock,
            &line.watch_ids,
            &line.entry,
        ))
        .unwrap();
        assert_eq!(wire, expected_wire);
        assert_eq!(postcard::from_bytes::<WakeLine>(&wire).unwrap(), line);
        assert_eq!(
            postcard::from_bytes::<WakeOutput>(&wire).unwrap(),
            WakeOutput::Plain(line.clone())
        );

        let j_line = serde_json::to_value(&line).unwrap();
        assert!(
            j_line.as_object().unwrap().contains_key("entry"),
            "JSON WakeLine must always emit entry"
        );
        assert_eq!(serde_json::from_value::<WakeLine>(j_line).unwrap(), line);

        // New-layout GuardedWake round-trip (postcard + JSON).
        let guarded = GuardedWake {
            line: line.clone(),
            binding: sample_binding(),
            revision: tid(70),
            admitted: true,
            active: Some(sample_win(200)),
            last_complete: Some(OutcomeRef {
                win: sample_win(210),
                outcome: Outcome::NotSent,
                finished_at: Moment(1_700_000_000_000),
            }),
            last_failure: None,
        };
        let g_wire = postcard::to_allocvec(&WakeOutput::Guarded(guarded.clone())).unwrap();
        assert_eq!(
            postcard::from_bytes::<WakeOutput>(&g_wire).unwrap(),
            WakeOutput::Guarded(guarded.clone())
        );
        let g_json = serde_json::to_value(&WakeOutput::Guarded(guarded.clone())).unwrap();
        assert!(
            g_json.as_object().unwrap().contains_key("entry"),
            "JSON GuardedWake must always emit entry among flattened line fields"
        );
        assert_eq!(
            serde_json::from_value::<WakeOutput>(g_json).unwrap(),
            WakeOutput::Guarded(guarded)
        );
    }

    // New-layout seat input frames (SeatRead & SeatTake) round-trip in postcard and JSON.
    let claim = Action::Claim(sample_claim());
    let finish = Action::Finish(Finish {
        win: sample_win(300),
        outcome: Outcome::Unknown,
    });
    for expect in [None, Some(String::new()), Some("plan".into())] {
        let args = WakeArgs {
            room,
            lead,
            page: Some(64),
            expect_entry: expect,
        };
        let read_bytes = encode_read_args(&args);
        let mut expected_read = postcard::to_allocvec(&args).unwrap();
        expected_read.extend_from_slice(SEAT_TAG);
        assert_eq!(read_bytes, expected_read);
        assert_eq!(
            decode_read_args(&read_bytes).unwrap(),
            WakeInput::SeatRead(args.clone())
        );
        assert_eq!(
            postcard::from_bytes::<WakeInput>(&read_bytes).unwrap(),
            WakeInput::SeatRead(args.clone())
        );
        let sr_json = serde_json::to_value(WakeInput::SeatRead(args.clone())).unwrap();
        assert_eq!(
            serde_json::from_value::<WakeInput>(sr_json).unwrap(),
            WakeInput::SeatRead(args.clone())
        );

        for action in [claim.clone(), finish.clone()] {
            let take_bytes = encode_take_args(&args, &action);
            let mut expected_take = postcard::to_allocvec(&args).unwrap();
            expected_take.extend_from_slice(SEAT_TAG);
            expected_take.extend_from_slice(&postcard::to_allocvec(&action).unwrap());
            assert_eq!(take_bytes, expected_take);
            assert_eq!(
                decode_take_args(&take_bytes).unwrap(),
                WakeInput::SeatTake {
                    args: args.clone(),
                    action: action.clone(),
                }
            );
            assert_eq!(
                postcard::from_bytes::<WakeInput>(&take_bytes).unwrap(),
                WakeInput::SeatTake {
                    args: args.clone(),
                    action: action.clone(),
                }
            );
            let st_json = serde_json::to_value(WakeInput::SeatTake {
                args: args.clone(),
                action: action.clone(),
            })
            .unwrap();
            assert_eq!(
                serde_json::from_value::<WakeInput>(st_json).unwrap(),
                WakeInput::SeatTake {
                    args: args.clone(),
                    action,
                }
            );
        }
    }

    // Old seat input MUST be refused as unreadable, NEVER decoded as WakeInput::Plain.
    for page in [None, Some(64u32)] {
        let old_prefix = postcard::to_allocvec(&(room, lead, page)).unwrap();

        let mut old_seat_read = old_prefix.clone();
        old_seat_read.extend_from_slice(SEAT_TAG);
        assert!(decode_read_args(&old_seat_read).is_err());
        assert!(decode_take_args(&old_seat_read).is_err());
        assert!(postcard::from_bytes::<WakeInput>(&old_seat_read).is_err());

        for action in [claim.clone(), finish.clone()] {
            let mut old_seat_take = old_prefix.clone();
            old_seat_take.extend_from_slice(SEAT_TAG);
            old_seat_take.extend_from_slice(&postcard::to_allocvec(&action).unwrap());
            assert!(decode_read_args(&old_seat_take).is_err());
            assert!(decode_take_args(&old_seat_take).is_err());
            assert!(postcard::from_bytes::<WakeInput>(&old_seat_take).is_err());
        }
    }
}

fn check_registered_forms() {
    struct Collect(BTreeSet<Name>);
    impl FormWalker for Collect {
        fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
            assert!(self.0.insert(name), "duplicate form name");
        }
        fn bytes(&mut self, name: Name) {
            assert!(self.0.insert(name), "duplicate bytes form name");
        }
    }
    let mut walked = Collect(BTreeSet::new());
    pack_talk::forms(&mut walked);
    assert!(walked.0.contains(&forms::names::WAKE_ARGS));
    assert!(walked.0.contains(&forms::names::WAKE_LINE));
}

const HOST: &str = concat!(
    "umask 077\n",
    ". tools/m3/carrier.sh\n",
    ". tools/m2/seat.sh\n",
    "m1_config\n",
    "trap 'stop_b; stop_a' EXIT\n",
    "attach_seats() {\n",
    "    need_pack notes && need_b || return 1\n",
    "    PA=$M1_PROGRAM\n",
    "    DOOR_A=$T/a.keys/door\n",
    "    PB=$TB/o\n",
    "    DOOR_B=$TB/b.keys/door\n",
    "    FA=$T\n",
    "    SEAT_A=$T/a.seat\n",
    "    SEAT_B=$TB/b.seat\n",
    "    move_company_in birch \"$T/NEW\" && carrier_make birch\n",
    "}\n",
    "need_a >/dev/null || exit 1\n",
    "echo ready\n",
    "while read -r step; do\n",
    "    case $step in\n",
    "        reopen) stop_a && start_a >/dev/null || exit 2 ;;\n",
    "        seats) attach_seats </dev/null >/dev/null || exit 3 ;;\n",
    "        *) exit 5 ;;\n",
    "    esac\n",
    "    echo \"$step\"\n",
    "done\n",
);

struct Vault {
    root: PathBuf,
    repo: PathBuf,
    program: PathBuf,
    host: Child,
}

impl Drop for Vault {
    fn drop(&mut self) {
        drop(self.host.stdin.take());
        let _ = self.host.wait();
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn workspace_program() -> PathBuf {
    let exe = env::current_exe().unwrap();
    let program = exe.parent().unwrap().parent().unwrap().join("oneiron");
    if !program
        .metadata()
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    {
        let out = Command::new(env!("CARGO"))
            .args([
                "build",
                "--offline",
                "--locked",
                "-j",
                "2",
                "-p",
                "host-home",
                "--bin",
                "oneiron",
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "building oneiron failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    program
}

impl Vault {
    fn new() -> Self {
        let tmp = Command::new("/usr/bin/mktemp")
            .args(["-d", "/tmp/wake-entry.XXXXXXXXXX"])
            .output()
            .unwrap();
        assert!(tmp.status.success());
        let root = PathBuf::from(String::from_utf8(tmp.stdout).unwrap().trim());
        for dir in [OWNER, CARRIER, LEAD] {
            fs::create_dir(root.join(format!("home-{dir}"))).unwrap();
        }
        fs::create_dir(root.join("NEW")).unwrap();
        fs::write(
            root.join("NEW/HANDOVER.md"),
            "# Birch Handover\nNEXT: check the totals.\n",
        )
        .unwrap();
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let program = env::var_os("M1_PROGRAM")
            .map(PathBuf::from)
            .unwrap_or_else(workspace_program);
        assert!(program.is_file());
        let host = Command::new("/bin/bash")
            .current_dir(&repo)
            .args(["-c", HOST])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("M1_PROGRAM", &program)
            .env("M1_CONFIG", "/dev/null")
            .env("HOME", root.join("home-owner"))
            .env("T", &root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut vault = Self {
            root,
            repo,
            program,
            host,
        };
        vault.stage("ready");
        vault
    }

    fn stage(&mut self, step: &str) {
        if step != "ready" {
            writeln!(self.host.stdin.as_mut().unwrap(), "{step}").unwrap();
        }
        let mut line = String::new();
        BufReader::new(self.host.stdout.as_mut().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert_eq!(line.trim(), step, "local vault stage");
    }

    fn run(&self, who: &str, args: &[&str]) -> Value {
        let mut cmd = Command::new(&self.program);
        let door = if who == OWNER {
            "a.keys/door"
        } else {
            cmd.arg("--as").arg(self.root.join(who));
            "a.seat"
        };
        let out = cmd
            .current_dir(self.root.join("NEW"))
            .env_clear()
            .env("HOME", self.root.join(format!("home-{who}")))
            .env("ONEIRON_DOOR", self.root.join(door))
            .args(args)
            .output()
            .unwrap();
        serde_json::from_slice(&out.stdout).expect("door JSON response")
    }

    fn call(&self, who: &str, at: &Value, verb: &str, args: Value) -> Value {
        self.run(
            who,
            &["call", verb, "--place", &at.to_string(), &args.to_string()],
        )
    }

    fn call_raw(&self, who: &str, at: &Value, verb: &str, raw: &[u8]) -> Value {
        self.run(
            who,
            &[
                "call",
                verb,
                "--place",
                &at.to_string(),
                "--args-raw",
                &hex::encode(raw),
            ],
        )
    }

    fn done(&self, who: &str, at: &Value, verb: &str, args: Value) -> Value {
        let answer = self.call(who, at, verb, args);
        assert_eq!(answer["answer"], "done", "{verb}: {answer}");
        answer["output"].clone()
    }

    fn field(&self, seat: &str, field: &str) -> String {
        let record = fs::read_to_string(self.root.join(format!("{seat}.made"))).unwrap();
        record
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{field}=")))
            .unwrap()
            .to_owned()
    }

    fn wake_script(&self, who: &str, args: &[&str]) -> std::process::Output {
        let door = if who == OWNER {
            self.root.join("a.keys/door")
        } else {
            self.root.join("a.seat")
        };
        let mut cmd = Command::new("/bin/bash");
        cmd.arg(self.repo.join("tools/m3/company_wake.sh"))
            .args(args)
            .current_dir(&self.root)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.root.join(format!("home-{who}")))
            .env("ONEIRON_PROGRAM", &self.program)
            .env("ONEIRON_DOOR", door);
        if who != OWNER {
            cmd.env("ONEIRON_AS", self.root.join(who));
        }
        cmd.output().unwrap()
    }
}

fn note_payload(kind: &str, title: &str, reason: &str, tags: &[&str]) -> Value {
    json!({
        "kind": kind,
        "title": title,
        "text": format!("the next wake's reason: {reason}"),
        "tags": tags,
        "about": [],
        "overrides": {"extraction": null, "level": null, "retention": null, "archive_after_days": null},
        "source": "Observed",
        "written_from": [],
        "origin": null
    })
}

fn post_turn(room: &str, head: &Value, text: &str) -> Value {
    json!({
        "placing": {
            "room": room, "thread": null, "head": head, "answers": null,
            "addressed": [], "once_for": null, "continues": null, "regenerates": null,
            "started_session": null
        },
        "parts": [{"text": text, "quote": null}],
        "end": "Complete"
    })
}

fn check_upgrade_and_door_behavior() {
    // 1. Demonstrate Owner `accept-upgrade talk` on a copy from real talk 0.8.0.
    let mut old = Declaration::decode(include_bytes!("talk-0.8.0.bin"))
        .expect("canonical talk 0.8.0 declaration");
    assert!(
        pack_talk::VERSION > old.version || old.version == Version::new(0, 8, 0),
        "talk-0.8.0 fixture sanity"
    );
    let mut v = Vault::new();
    let old_bytes = hex::encode(&old.encode());
    let installed = v.run(OWNER, &["call", "pack.install", "--args-raw", &old_bytes]);
    assert_eq!(installed["answer"], "done");
    v.stage("reopen");
    let status = v.run(OWNER, &["status"]);
    let changes = status["packs_changed"].as_array().unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0]["pack"], "talk");
    assert_eq!(changes[0]["act"], "pack.accept_upgrade");
    if pack_talk::VERSION == old.version {
        old.version = Version::new(0, 7, 0);
        let downgraded = hex::encode(&old.encode());
        assert_eq!(
            v.run(OWNER, &["call", "pack.install", "--args-raw", &downgraded])["answer"],
            "done"
        );
        v.stage("reopen");
    }
    assert_eq!(v.run(OWNER, &["accept-upgrade", "talk"])["answer"], "done");
    v.stage("reopen");
    assert_eq!(v.run(OWNER, &["status"])["packs_changed"], json!([]));
    v.stage("seats");

    let place_str = v.field(LEAD, "place");
    let place: Value = serde_json::from_str(&place_str).unwrap();
    let room_hex = v.field(LEAD, "room");
    let lead_hex = v.field(LEAD, "person");
    let room_id = Id::from_stored(&hex::decode_vec_any_case(&room_hex).unwrap()).unwrap();
    let lead_id = Id::from_stored(&hex::decode_vec_any_case(&lead_hex).unwrap()).unwrap();

    // 2. Real legacy 3-field WakeArgs bytes work through the door; old seat inputs are refused.
    let legacy_raw = postcard::to_allocvec(&(room_id, lead_id, Some(64u32))).unwrap();
    let legacy_reply = v.call_raw(CARRIER, &place, "talk.wake.read", &legacy_raw);
    assert_eq!(legacy_reply["answer"], "done");
    assert!(
        legacy_reply["output"]
            .as_object()
            .unwrap()
            .contains_key("entry")
    );
    assert_eq!(legacy_reply["output"]["entry"], Value::Null);

    let mut old_seat_read = legacy_raw.clone();
    old_seat_read.extend_from_slice(SEAT_TAG);
    let refused_read = v.call_raw(CARRIER, &place, "talk.wake.read", &old_seat_read);
    assert_eq!(refused_read["data"]["word"], "talk.input_unreadable");

    let mut old_seat_take = old_seat_read.clone();
    old_seat_take
        .extend_from_slice(&postcard::to_allocvec(&Action::Claim(sample_claim())).unwrap());
    let refused_take = v.call_raw(CARRIER, &place, "talk.wake.take", &old_seat_take);
    assert_eq!(refused_take["data"]["word"], "talk.input_unreadable");

    // 3. Stale expect_entry when nothing is due does NO cursor-only mark write.
    let page1 = json!({"room": room_hex, "after": null, "rows": 1});
    for i in 0..3 {
        let head = v.done(LEAD, &place, "talk.read.room", page1.clone());
        v.done(
            LEAD,
            &place,
            "talk.turn.post",
            post_turn(&room_hex, &head["head"], &format!("lead note {i}")),
        );
    }
    let before_rows = v.done(
        CARRIER,
        &place,
        "talk.wake.read",
        json!({"room": room_hex, "lead": lead_hex, "page": 1}),
    )["rows"]
        .as_u64()
        .unwrap();
    let stale_empty = v.done(
        CARRIER,
        &place,
        "talk.wake.take",
        json!({"room": room_hex, "lead": lead_hex, "page": 1, "expect_entry": "plan"}),
    );
    assert_eq!(stale_empty["taken"], false);
    assert_eq!(stale_empty["entry"], Value::Null);
    let after_stale_rows = v.done(
        CARRIER,
        &place,
        "talk.wake.read",
        json!({"room": room_hex, "lead": lead_hex, "page": 1}),
    )["rows"]
        .as_u64()
        .unwrap();
    assert_eq!(
        before_rows, after_stale_rows,
        "stale expect_entry must not write a cursor-only mark"
    );
    // Matching None expectation allows the cursor-only advance.
    let adv = v.done(
        CARRIER,
        &place,
        "talk.wake.take",
        json!({"room": room_hex, "lead": lead_hex, "page": 1}),
    );
    assert_eq!(adv["taken"], false);
    let after_adv_rows = v.done(
        CARRIER,
        &place,
        "talk.wake.read",
        json!({"room": room_hex, "lead": lead_hex, "page": 1}),
    )["rows"]
        .as_u64()
        .unwrap();
    assert!(
        after_adv_rows < before_rows,
        "cursor should advance on matching None"
    );

    // 4. Helper usage rejections exit 2 before any write.
    for bad in [
        vec!["set", &place_str, "-", "why", "--entry", "plan"],
        vec!["set", &place_str, "1", "why", "--entry", "-bad"],
        vec!["set", &place_str, "1", "why", "--entry", ""],
        vec![
            "set", &place_str, "1", "why", "--entry", "plan", "--entry", "run",
        ],
        vec!["set", &place_str, "not-a-num", "why", "--entry", "plan"],
        vec!["take", &place_str, &room_hex, &lead_hex, "--entry", ""],
    ] {
        let out = v.wake_script(LEAD, &bad);
        assert_eq!(out.status.code(), Some(2), "expected exit 2 for {bad:?}");
    }
    let after_bad = v.done(
        CARRIER,
        &place,
        "talk.wake.read",
        json!({"room": room_hex, "lead": lead_hex, "page": 64}),
    );
    assert_eq!(after_bad["line"], "nothing due");

    // 5. Named timed wake via company_wake.sh (observation kind) + read/take raw compare.
    let set_ok = v.wake_script(
        LEAD,
        &["set", &place_str, "1", "check slate", "--entry", "plan"],
    );
    assert!(set_ok.status.success());
    assert!(
        String::from_utf8(set_ok.stdout)
            .unwrap()
            .starts_with("wake set: ")
    );

    // Read does not enforce expect_entry and returns raw entry.
    let r = v.done(
        CARRIER,
        &place,
        "talk.wake.read",
        json!({"room": room_hex, "lead": lead_hex, "page": 64, "expect_entry": "other"}),
    );
    assert_eq!(r["line"], "due now: the wake the lead set: check slate");
    assert_eq!(r["entry"], "plan");
    assert_eq!(r["taken"], false);
    let prior_takes = r["takes"].as_u64().unwrap();

    // Mismatched expectations (absent/null, wrong name, wrong case, "") return Done, taken:false, no change.
    for mismatch in [
        json!({"room": room_hex, "lead": lead_hex, "page": 64}),
        json!({"room": room_hex, "lead": lead_hex, "page": 64, "expect_entry": null}),
        json!({"room": room_hex, "lead": lead_hex, "page": 64, "expect_entry": "run"}),
        json!({"room": room_hex, "lead": lead_hex, "page": 64, "expect_entry": "PLAN"}),
        json!({"room": room_hex, "lead": lead_hex, "page": 64, "expect_entry": ""}),
    ] {
        let miss = v.done(CARRIER, &place, "talk.wake.take", mismatch);
        assert_eq!(miss["taken"], false);
        assert_eq!(miss["entry"], "plan");
        assert_eq!(miss["takes"], prior_takes);
    }

    // Matching take via helper succeeds and returns just the line.
    let take_ok = v.wake_script(
        CARRIER,
        &["take", &place_str, &room_hex, &lead_hex, "--entry", "plan"],
    );
    assert!(take_ok.status.success());
    assert_eq!(
        String::from_utf8(take_ok.stdout).unwrap(),
        "taken: the wake the lead set: check slate\n"
    );
    let spent = v.done(
        CARRIER,
        &place,
        "talk.wake.read",
        json!({"room": room_hex, "lead": lead_hex, "page": 64}),
    );
    assert_eq!(spent["line"], "nothing due");
    assert_eq!(spent["entry"], Value::Null);
    assert_eq!(spent["takes"], prior_takes + 1);

    // 6. Malformed and duplicate wake-entry: tags produce "" (distinct from null), taken only by "".
    for tags in [
        vec!["wake", "wake-entry:"],
        vec!["wake", "wake-entry:-bad"],
        vec!["wake", "wake-entry:run", "wake-entry:plan"],
    ] {
        v.done(
            LEAD,
            &place,
            "notes.create",
            note_payload("observation", "wake not before 1", "bad tag test", &tags),
        );
        let r = v.done(
            CARRIER,
            &place,
            "talk.wake.read",
            json!({"room": room_hex, "lead": lead_hex, "page": 64}),
        );
        assert_eq!(r["entry"], "");
        let miss = v.done(
            CARRIER,
            &place,
            "talk.wake.take",
            json!({"room": room_hex, "lead": lead_hex, "page": 64}),
        );
        assert_eq!(miss["taken"], false);
        assert_eq!(miss["entry"], "");
        let hit = v.done(
            CARRIER,
            &place,
            "talk.wake.take",
            json!({"room": room_hex, "lead": lead_hex, "page": 64, "expect_entry": ""}),
        );
        assert_eq!(hit["taken"], true);
        assert_eq!(hit["entry"], "");
    }

    // 7. Plan-kind wake notes are also recognized.
    v.done(
        LEAD,
        &place,
        "notes.create",
        note_payload(
            "plan",
            "wake not before 1",
            "plan kind check",
            &["wake", "wake-entry:amber"],
        ),
    );
    let plan_read = v.done(
        CARRIER,
        &place,
        "talk.wake.read",
        json!({"room": room_hex, "lead": lead_hex, "page": 64}),
    );
    assert_eq!(plan_read["entry"], "amber");
    let plan_take = v.done(
        CARRIER,
        &place,
        "talk.wake.take",
        json!({"room": room_hex, "lead": lead_hex, "page": 64, "expect_entry": "amber"}),
    );
    assert_eq!(plan_take["taken"], true);
    assert_eq!(plan_take["entry"], "amber");

    // 8. Co-due room event + due timer: event supplies line, entry is timer's, take consumes both.
    v.done(
        LEAD,
        &place,
        "notes.create",
        note_payload(
            "observation",
            "wake not before 1",
            "co-due timer",
            &["wake", "wake-entry:plan"],
        ),
    );
    assert!(
        v.wake_script(CARRIER, &["end", &place_str, &room_hex, "job complete"])
            .status
            .success()
    );
    let co_read = v.done(
        CARRIER,
        &place,
        "talk.wake.read",
        json!({"room": room_hex, "lead": lead_hex, "page": 64}),
    );
    assert_eq!(co_read["line"], "due now: a job's end in the room");
    assert_eq!(co_read["entry"], "plan");
    let co_take = v.done(
        CARRIER,
        &place,
        "talk.wake.take",
        json!({"room": room_hex, "lead": lead_hex, "page": 64, "expect_entry": "plan"}),
    );
    assert_eq!(co_take["taken"], true);
    assert_eq!(co_take["entry"], "plan");
    let after_co = v.done(
        CARRIER,
        &place,
        "talk.wake.read",
        json!({"room": room_hex, "lead": lead_hex, "page": 64}),
    );
    assert_eq!(after_co["line"], "nothing due");
    assert_eq!(after_co["entry"], Value::Null);

    // 9. Room event + future timer: entry is null; take does not spend future timer.
    v.done(
        LEAD,
        &place,
        "notes.create",
        note_payload(
            "observation",
            "wake not before 4102444800",
            "far future",
            &["wake", "wake-entry:plan"],
        ),
    );
    assert!(
        v.wake_script(CARRIER, &["end", &place_str, &room_hex, "early event"])
            .status
            .success()
    );
    let fut_read = v.done(
        CARRIER,
        &place,
        "talk.wake.read",
        json!({"room": room_hex, "lead": lead_hex, "page": 64}),
    );
    assert_eq!(fut_read["line"], "due now: a job's end in the room");
    assert_eq!(fut_read["entry"], Value::Null);
    let fut_take = v.done(
        CARRIER,
        &place,
        "talk.wake.take",
        json!({"room": room_hex, "lead": lead_hex, "page": 64}),
    );
    assert_eq!(fut_take["taken"], true);
    assert_eq!(fut_take["entry"], Value::Null);
    let still_later = v.done(
        CARRIER,
        &place,
        "talk.wake.read",
        json!({"room": room_hex, "lead": lead_hex, "page": 64}),
    );
    assert_eq!(still_later["line"], "not before 4102444800: far future");
    assert_eq!(still_later["entry"], Value::Null);

    // 10. Paused with a due named timer returns "paused" and entry: null.
    v.done(
        LEAD,
        &place,
        "notes.create",
        note_payload(
            "observation",
            "wake not before 1",
            "while paused",
            &["wake", "wake-entry:plan"],
        ),
    );
    assert!(
        v.wake_script(OWNER, &["pause", &place_str])
            .status
            .success()
    );
    let paused = v.done(
        CARRIER,
        &place,
        "talk.wake.read",
        json!({"room": room_hex, "lead": lead_hex, "page": 64}),
    );
    assert_eq!(paused["line"], "paused");
    assert_eq!(paused["entry"], Value::Null);

    // 11. Untimed wake ("-") keeps old behavior and entry: null.
    assert!(
        v.wake_script(OWNER, &["resume", &place_str])
            .status
            .success()
    );
    assert!(
        v.wake_script(LEAD, &["set", &place_str, "-", "wait for reply"])
            .status
            .success()
    );
    let waiting = v.done(
        CARRIER,
        &place,
        "talk.wake.read",
        json!({"room": room_hex, "lead": lead_hex, "page": 64}),
    );
    assert_eq!(waiting["line"], "on a turn in the room: wait for reply");
    assert_eq!(waiting["entry"], Value::Null);

    // 12. Ordinary permissions preserved.
    let carrier_denied = v.call(CARRIER, &place, "talk.read.room", page1);
    assert_eq!(carrier_denied["data"]["word"], "grant.missing_power");
    let lead_denied = v.call(
        LEAD,
        &place,
        "talk.wake.take",
        json!({"room": room_hex, "lead": lead_hex, "page": 64}),
    );
    assert_eq!(lead_denied["data"]["word"], "grant.missing_power");
}

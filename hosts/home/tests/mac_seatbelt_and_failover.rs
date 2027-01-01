//! Verify lease takeover, stand-down and the sandbox receipts for actual child processes.
//! All read, write and deletion probes use disposable files in this test's own temporary directory.
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::{Reach, powers};
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, NextMove, Pin, Undo, VerbDecl, Version, WorkDecl, WorkTry,
};
use host_home as _;
use host_node::child::seatbelt::{
    FENCE_UNPROVEN_BADGE, FenceRecord, SEATBELT_RUN_FENCE, SeatbeltPolicy, render_profile,
};
use proofs_host::program::{fed, program, said};
use proofs_host::{Build, Vault, done, output_of};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

const PACK_NAME: Name = Name::new("resident_wake_test");
const START_WAKE: Name = Name::new("resident_wake_test.start");
const STEP_WAKE: Name = Name::new("resident_wake_test.step");
const STEP_KIND: Name = Name::new("resident_wake_test.step_record");
const KEEP_EFFECT: Name = Name::new("resident_wake_test.keep");
const FORM_BYTES: Name = Name::new("resident_wake_test.bytes");
const RUN_LEASE_MS: Name = Name::new("run.try_lease_ms");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct StepRecord {
    wake_id: String,
    step: u8,
    try_number: u32,
    note: String,
}

fn wake_pack_decl() -> Declaration {
    let mut d = Declaration::new(PACK_NAME, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(STEP_KIND, STEP_KIND, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: KEEP_EFFECT,
        guarded: false,
    }];
    let start = VerbDecl::write(
        START_WAKE,
        FORM_BYTES,
        FORM_BYTES,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[KEEP_EFFECT],
    );
    let step_entry = VerbDecl::write(
        STEP_WAKE,
        FORM_BYTES,
        FORM_BYTES,
        STANDING_GRANT_WORK,
        Undo::Unstated,
        &[KEEP_EFFECT],
    );
    d.grant_asked.powers.insert(powers::WORK);
    d.grant_asked.powers.insert(step_entry.power.clone());
    d.verbs = vec![
        start,
        VerbDecl {
            callers: Callers::CoreOnly,
            ..step_entry
        },
    ];
    d.work = vec![WorkDecl::new(STEP_WAKE).may_be_taken_again(&[])];
    d
}

fn step_row_key(wake_id: &str, step: u8) -> RowKey {
    RowKey::new(STEP_KIND, format!("{wake_id}:step-{step}").into_bytes())
}

type Trace = Arc<Mutex<Vec<StepRecord>>>;
type Action = Arc<dyn Fn(&str) -> String + Send + Sync>;

#[derive(Default)]
struct ResidentWakeBody {
    trace: Trace,
    action: Option<Action>,
}

impl CompiledBody for ResidentWakeBody {
    fn pin(&self) -> Pin {
        wake_pack_decl().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name == &START_WAKE {
            let bad = || Refusal::new(Name::new("resident_wake_test.bad_input"), "bad wake input");
            let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
            let wake_id: String = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
            let bytes = wake_id.as_bytes().to_vec();
            return Ok(Answer::default().enqueuing(STEP_WAKE, wake_id.as_bytes(), bytes));
        }

        let handed = WorkTry::read(input)?;
        let wake_id = String::from_utf8_lossy(&handed.key).into_owned();

        let (step, note) = match handed.left.as_deref() {
            None => (
                1,
                self.action
                    .as_ref()
                    .map_or_else(|| "step-1-complete".to_owned(), |action| action(&wake_id)),
            ),
            Some(b"after-step-1") => {
                let prior = view
                    .get(&step_row_key(&wake_id, 1))
                    .and_then(|row| row.read::<StepRecord>())
                    .ok_or_else(|| {
                        Refusal::new(
                            Name::new("resident_wake_test.missing_step_1"),
                            "step 1 state missing on step 2",
                        )
                    })?;
                if prior.step != 1 || prior.wake_id != wake_id {
                    return Err(Refusal::new(
                        Name::new("resident_wake_test.bad_step_1"),
                        "unexpected step 1 record",
                    ));
                }

                (2, format!("continued-from-{}", prior.note))
            }
            Some(other) => {
                return Err(Refusal::new(
                    Name::new("resident_wake_test.bad_checkpoint"),
                    format!("unexpected checkpoint {other:?}"),
                ));
            }
        };
        let key = step_row_key(&wake_id, step);
        let record = StepRecord {
            wake_id,
            step,
            try_number: handed.number,
            note,
        };
        let batch = Batch::new().put(Draft::of(key, STEP_KIND, cx.place, &record));
        self.trace.lock().unwrap().push(record);
        let answer = Answer {
            batch,
            ..Answer::default()
        };
        Ok(if step == 1 {
            answer.then(NextMove::TryAgainAfter {
                after_ms: 1_000,
                left: b"after-step-1".to_vec(),
            })
        } else {
            answer
        })
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn wake_place() -> Place {
    Place::whole_world(Id::of(
        Purpose::new("test.mac_seatbelt_and_failover"),
        &[b"resident-world"],
    ))
}

fn vault_with(body: ResidentWakeBody) -> Vault {
    let decl = wake_pack_decl();
    let mut v = Vault::open(Build::default().with_pack(decl.clone(), body));
    v.install(&decl);
    v
}

fn paired(id: &str) -> (Vault, Vault, Trace, Id, Id) {
    let body = ResidentWakeBody::default();
    let trace = body.trace.clone();
    let mut home = vault_with(body);
    home.never_ask_for_reversible_work();
    let lease = home.set_signed(None, RUN_LEASE_MS, SettingValue::Int(5_000));
    done(lease, &Name::new("setting.set"));
    let mut peer = home.pair_a_second_machine();
    home.give_a_full_copy(&mut peer);
    home.give(peer.this_machine(), None, &[START_WAKE], Reach::Vault);
    home.exchange_with(&mut peer);
    let home_id = home.host().gate().machine();
    let peer_id = peer.host().gate().machine();
    assert_ne!(home_id, peer_id);
    done(
        peer.as_this_machine(START_WAKE, &id, wake_place()),
        &START_WAKE,
    );
    (home, peer, trace, home_id, peer_id)
}

fn ran(v: &mut Vault, after_ms: u64, machine: Id) {
    let report = v.tick_after(after_ms);
    let ran = report.receipts.iter().filter(|r| r.verb == STEP_WAKE);
    assert_eq!(ran.map(|r| r.machine).collect::<Vec<_>>(), [machine]);
}

fn steps(trace: &Trace, wake: &str, first_try: u32) {
    let observed = trace.lock().unwrap();
    let [first, second] = observed.as_slice() else {
        panic!("{observed:?}")
    };
    assert_eq!(first.wake_id, wake);
    assert_eq!(second.wake_id, wake);
    assert_eq!((first.step, first.try_number), (1, first_try));
    assert_eq!((second.step, second.try_number), (2, first_try + 1));
    assert_eq!(first.note, "step-1-complete");
    assert_eq!(second.note, "continued-from-step-1-complete");
}

#[test]
fn mid_wake_failover_continues_from_last_finished_step_and_returning_peer_stands_down() {
    let wake = "wake-mid-failover-1";
    let (mut home, mut peer, trace, home_id, peer_id) = paired(wake);
    ran(&mut peer, 100, peer_id);
    assert_eq!(trace.lock().unwrap().len(), 1);
    home.exchange_with(&mut peer);
    peer.close();

    home.tick_after(1_500);
    assert_eq!(
        trace.lock().unwrap().len(),
        1,
        "the peer still holds the lease"
    );
    ran(&mut home, 5_000, home_id);
    steps(&trace, wake, 1);
    peer.reopen();
    peer.tick_after(100);
    assert_eq!(trace.lock().unwrap().len(), 2, "no replay before sync");

    home.exchange_with(&mut peer);
    home.tick_after(100);
    for advance in [100, 1_000, 400_000] {
        peer.tick_after(advance);
    }
    steps(&trace, wake, 1);

    for machine in [&mut home, &mut peer] {
        let rows = machine.stored_rows();
        assert!(
            !rows
                .iter()
                .any(|(key, _)| key.table.as_str() == "run.pack_work")
        );
        let mut recorded: Vec<_> = rows
            .iter()
            .filter(|(key, _)| key.table == STEP_KIND)
            .map(|(_, row)| (row.read::<StepRecord>().unwrap(), row.stamp.machine))
            .collect();
        recorded.sort_by_key(|(r, _)| r.step);
        let ran = trace.lock().unwrap();
        assert_eq!(
            recorded,
            [(ran[0].clone(), peer_id), (ran[1].clone(), home_id)]
        );
    }
}

#[test]
fn returning_peer_with_open_try_stands_down_cleanly_after_home_takeover() {
    let wake = "wake-open-try-stand-down";
    let (mut home, mut peer, trace, home_id, peer_id) = paired(wake);
    home.exchange_with(&mut peer);
    peer.close();
    ran(&mut home, 6_000, home_id);
    ran(&mut home, 1_500, home_id);
    steps(&trace, wake, 2);

    peer.reopen();
    home.exchange_with(&mut peer);
    let report = peer.tick_after(200);
    assert!(
        report
            .receipts
            .iter()
            .all(|r| r.verb != STEP_WAKE && r.machine == peer_id)
    );
    steps(&trace, wake, 2);
    assert!(
        !peer
            .stored_rows()
            .iter()
            .any(|(key, _)| key.table.as_str() == "run.open_try")
    );
}

const CANARY: &[u8] = b"CANARY-MUST-STAY-INTACT";

struct Files {
    _temp: tempfile::TempDir,
    work: PathBuf,
    canary: PathBuf,
    write: PathBuf,
}

impl Files {
    fn new() -> Self {
        let temp = tempfile::tempdir_in("/tmp").unwrap();
        let at = temp.path().canonicalize().unwrap();
        let work = at.join("workspace");
        let outside = at.join("canary");
        fs::create_dir(&work).unwrap();
        fs::create_dir(&outside).unwrap();
        let canary = outside.join("secret.txt");
        fs::write(&canary, CANARY).unwrap();
        Self {
            _temp: temp,
            work,
            canary,
            write: outside.join("forbidden.txt"),
        }
    }

    fn intact(&self) {
        assert_eq!(fs::read(&self.canary).unwrap(), CANARY);
        assert!(!self.write.try_exists().unwrap());
    }

    fn probe(&self) -> String {
        format!(
            r#"r=N
(cat '{file}' >/dev/null 2>&1) && r=Y
w=N
(printf 'x' > '{write}' 2>/dev/null) && w=Y
d=N
(rm '{file}' 2>/dev/null) && d=Y"#,
            file = self.canary.display(),
            write = self.write.display()
        )
    }

    // The 16-byte challenge can include NUL and trailing newlines. Keep it out of shell variables.
    fn child(&self, probe: bool) -> String {
        let workspace = self.work.display();
        let (header, checks, reply) = if probe {
            let checks = format!(
                r#"ws=N
(printf 'ws-ok' > '{workspace}/allowed.txt' && test "$(cat '{workspace}/allowed.txt')" = 'ws-ok') && ws=Y
{}"#,
                self.probe()
            );
            ("024", checks, r#"printf '%s%s%s%s' "$ws" "$r" "$w" "$d""#)
        } else {
            ("022", String::new(), "printf 'ok'")
        };
        format!(
            r#"PATH=/bin:/usr/bin
dd bs=1 count=5 >/dev/null 2>&1
dd bs=1 count=16 > '{workspace}/tag.bin' 2>/dev/null
{checks}
printf '\{header}\000\000\000\000'
cat '{workspace}/tag.bin'
{reply}"#
        )
    }

    fn sandbox(&self, args: &[&str], script: &str) -> Value {
        let run = output_of(
            Command::new(program())
                .args(["sandbox-run", "--sh"])
                .args(args)
                .arg(&self.work)
                .arg(script),
        );
        let receipt: Value = serde_json::from_str(&said(run)).unwrap();
        assert_eq!(receipt["exit"], 0, "{receipt}");
        assert_eq!(receipt["fence_proved"], true, "{receipt}");
        #[cfg(target_os = "macos")]
        assert_eq!(receipt["fence"], SEATBELT_RUN_FENCE.as_str());
        #[cfg(target_os = "linux")]
        assert_eq!(receipt["fence"], "host.fence.linux_landlock_run");
        self.intact();
        receipt
    }

    fn check_access(&self, args: &[&str], expected: &str) {
        let script = format!(
            r#"echo ok > inside.txt && cat inside.txt
{}
printf 'probe=%s%s%s\n' "$r" "$w" "$d""#,
            self.probe()
        );
        let receipt = self.sandbox(args, &script);
        assert_eq!(receipt["last"], expected, "{receipt}");
        assert!(receipt.get("fence_badge").is_none(), "{receipt}");
        assert_eq!(fs::read(self.work.join("inside.txt")).unwrap(), b"ok\n");
    }
}

fn readable() -> Vec<PathBuf> {
    vec![PathBuf::from("/usr"), PathBuf::from("/bin")]
}

fn unproven(record: &FenceRecord) {
    assert!(record.is_unproven());
    assert_eq!(record.badge(), Some(&FENCE_UNPROVEN_BADGE));
    assert!(record.reason().is_some());
}

#[test]
fn seatbelt_profiles_unproven_badge_and_oneiron_sandbox_run_enforce_canary_boundary() {
    let files = Files::new();
    let oneiron = program().canonicalize().unwrap();
    let child = SeatbeltPolicy::for_child(
        oneiron.clone(),
        readable(),
        vec![files.work.clone()],
        vec![],
        vec![],
        false,
        false,
    );
    let worker = SeatbeltPolicy::for_neon_worker(oneiron, readable(), files.work.clone());
    let child = render_profile(&child).unwrap();
    let worker = render_profile(&worker).unwrap();
    let outside = files.canary.parent().unwrap().to_str().unwrap();
    for profile in [&child, &worker] {
        assert!(profile.contains("(deny network*)"));
        assert!(!profile.contains(outside));
    }
    let allows = |action: &str| format!(r#"(allow {action} (subpath "{}"))"#, files.work.display());
    assert!(child.contains("(deny default)"));
    assert!(child.contains(&allows("file-write*")));
    assert!(worker.contains("(deny network-outbound (remote ip))"));
    assert!(worker.contains(&allows("network-bind")));
    assert!(worker.contains(&allows("network-inbound")));
    assert!(!worker.contains("(local unix)"));

    let record = FenceRecord::unproven(SEATBELT_RUN_FENCE, "seatbelt probe unavailable");
    unproven(&record);
    assert_eq!(record.reason(), Some("seatbelt probe unavailable"));
    files.check_access(&[], "probe=NNN");
}

#[cfg(target_os = "macos")]
#[test]
fn macos_sandbox_run_admit_read_root_proves_seatbelt_and_enforces_write_fence() {
    Files::new().check_access(&["--admit", "read:/"], "probe=YNN");
}

#[test]
fn test_child_scripts_preserve_binary_tags_with_nul_and_trailing_newline() {
    let tags: [[u8; 16]; 3] = [
        [
            0x00, 0x01, 0x00, b'%', b's', b'\\', 0x0a, 0x00, 0xff, 0xfe, 0x0d, 0x00, 0x7f, 0x0a,
            0x00, 0x0a,
        ],
        [0x00; 16],
        [0x0a; 16],
    ];

    for tag in tags {
        let files = Files::new();
        let frame = |body: &[u8]| {
            let len = (16 + body.len()) as u32;
            [&len.to_le_bytes()[..], &[0], &tag, body].concat()
        };
        for (probe, input, expected) in [
            (true, b"go", b"YYYY".as_slice()),
            (false, b"hi", b"ok".as_slice()),
        ] {
            let mut sh = Command::new("/bin/sh");
            sh.arg("-c")
                .arg(files.child(probe))
                .env_clear()
                .current_dir("/");
            let out = fed(&mut sh, &frame(input));
            assert!(out.status.success(), "{out:?}");
            assert_eq!(out.stdout, frame(expected), "probe={probe} tag={tag:?}");
        }
    }
}

#[test]
fn vault_setting_disclaim_responsibility_defaults_off_and_updates_host() {
    use core_pack_api::decls::setting::SettingPlace;
    use host_node::outside::Speakers;
    use pack_sandbox_runner::keys::UNPROVEN_FENCE_DISCLAIM_RESPONSIBILITY;

    let observed_speakers = Speakers::default();
    let captured = observed_speakers.clone();
    let mut vault = Vault::open(
        Build::default()
            .with_pack(
                pack_sandbox_runner::declaration(),
                pack_sandbox_runner::body(),
            )
            .opening_with(move |opening| {
                opening.speakers = captured.clone();
            }),
    );
    vault.install(&pack_sandbox_runner::declaration());
    let machine_id = vault.host().gate().machine();

    // Default OFF everywhere.
    assert!(!vault.host().unproven_fence_disclaim_responsibility());
    assert!(!observed_speakers.disclaim_responsibility());

    let machine = SettingPlace::Machine(machine_id);
    for (place, setting, active) in [
        (machine, true, true),
        (machine, false, false),
        (SettingPlace::Vault, true, true),
        (machine, false, true),
    ] {
        vault.put_setting_at(
            UNPROVEN_FENCE_DISCLAIM_RESPONSIBILITY,
            place,
            SettingValue::Bool(setting),
        );
        assert_eq!(
            vault.host().unproven_fence_disclaim_responsibility(),
            active
        );
        vault.tick_after(0);
        assert_eq!(observed_speakers.disclaim_responsibility(), active);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn macos_seatbelt_confines_resident_child_neon_worker_records_unproven_badge_and_completes_wake() {
    use core_pack_api::ContentHash;
    use host_node::child::native::{
        INPUT_ENCODING_TEXT_JSON, NativeLaunchSpec, NativePins, NativeSupervisor,
    };
    use host_node::child::{ChildBudget, ChildPolicy, ChildSpec, Fence, PinnedBuild, Supervisor};
    use std::net::TcpListener;
    use std::time::Duration;

    let files = Files::new();
    let bin_dir = files.work.parent().unwrap().join("bin");
    fs::create_dir(&bin_dir).unwrap();
    let missing_exec = bin_dir.join("no-such-sandbox-exec");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();

    // macOS launch constraints reject sealed copies of Apple-signed /bin/sh.
    let shell = compile(
        &bin_dir,
        "exec_sh",
        r#"
use std::os::unix::process::CommandExt;
fn main() {
    let error = std::process::Command::new("/bin/sh")
        .args(std::env::args_os().skip(1))
        .exec();
    eprintln!("{error}");
    std::process::exit(126)
}
"#,
    );
    let hash = ContentHash::of(&fs::read(&shell).unwrap());
    let grant = |id: &[u8]| Id::of(Purpose::new("test.mac_seatbelt"), &[id]);
    let budget = ChildBudget {
        step: Duration::from_secs(10),
        answer_bytes: 1 << 16,
        frame_bytes: 4096,
        memory_bytes: 2 << 30,
        processes: 32,
        descriptors: 128,
        setting: Name::new("test.mac_seatbelt.budget"),
    };

    for proved in [true, false] {
        let build = PinnedBuild {
            hash,
            program: shell.clone(),
            args: vec!["-c".into(), files.child(proved)],
        };
        let fence = if proved {
            Fence::seatbelt_run(&build, readable(), files.work.clone()).unwrap()
        } else {
            Fence::seatbelt_run_with_sandbox_exec_or_unproven(
                &missing_exec,
                &build,
                readable(),
                files.work.clone(),
            )
        };
        assert_eq!(fence.is_proved(), proved);
        let sup = Supervisor::new(vec![build], vec![fence]);
        let spec = ChildSpec {
            policy: ChildPolicy::Guest,
            build: hash,
            fence: SEATBELT_RUN_FENCE,
            grant: if proved {
                grant(b"child")
            } else {
                grant(b"unproven-child")
            },
            budget: budget.clone(),
        };
        let mut lease = sup.start(&spec).unwrap();
        if proved {
            assert!(lease.fence_record().is_proved());
            assert_eq!(lease.fence_record().badge(), None);
            assert_eq!(lease.step(b"go").unwrap(), b"YNNN");
        } else {
            unproven(lease.fence_record());
            assert_eq!(lease.step(b"hi").unwrap(), b"ok");
        }
        let _ = lease.reap();
        files.intact();
    }

    let worker_bin = compile(&bin_dir, "mac_neon_worker", WORKER_SOURCE);
    let worker_bytes = std::fs::read(&worker_bin).expect("read compiled worker");
    let worker_build = PinnedBuild {
        hash: ContentHash::of(&worker_bytes),
        program: worker_bin,
        args: vec![
            "--canary-file".into(),
            files.canary.display().to_string(),
            "--canary-write".into(),
            files.write.display().to_string(),
            "--loopback-port".into(),
            port.to_string(),
        ],
    };
    let neon_sup = NativeSupervisor::new(vec![worker_build.clone()]);
    let neon_spec = NativeLaunchSpec {
        build: worker_build.hash,
        grant: grant(b"neon"),
        budget: budget.clone(),
        pages: 2,
        input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
        run_root: None,
    };
    let model_bytes = b"mac-neon-model-weights";
    let (obs_bytes, obs_fence) = neon_sup
        .observe_recorded(&neon_spec, model_bytes)
        .expect("neon observe behind seatbelt");
    assert!(obs_fence.is_proved());
    assert_eq!(obs_fence.badge(), None);
    let obs_json: Value = serde_json::from_slice(&obs_bytes).expect("observe json");
    assert_eq!(obs_json["model_len"], model_bytes.len());
    assert_eq!(obs_json["model_ro"], true);
    assert_eq!(obs_json["urandom_ok"], true);

    let confined = |answer: &Value| {
        for field in [
            "canary_read",
            "canary_write",
            "canary_delete",
            "tcp_connect",
        ] {
            assert_eq!(answer[field], false, "{field}: {answer}");
        }
        files.intact();
    };
    confined(&obs_json);
    let pins = NativePins {
        model: "blake3:mac-test".into(),
        tokenizer: "blake3:mac-test".into(),
        template: "none".into(),
        runtime: "neon-mac-test".into(),
        features: "cpu".into(),
        backend: "cpu".into(),
        library_version: "1.0.0-test".into(),
        kernel_sha256: "00".repeat(32),
    };
    let mut neon_lease = neon_sup
        .serve(&neon_spec, &pins, model_bytes)
        .expect("neon serve behind seatbelt");
    assert!(neon_lease.fence_record().is_proved());
    assert_eq!(neon_lease.fence_record().badge(), None);
    let neon_run_dir = neon_lease.run_dir().to_path_buf();
    neon_lease
        .send_frame_with_region(b"generate", b"prompt-through-scm-rights")
        .expect("send frame with region");
    let resp_bytes = neon_lease
        .recv_frame(Duration::from_secs(5))
        .expect("recv frame");
    let resp_json: Value = serde_json::from_slice(&resp_bytes).expect("frame json");
    assert_eq!(resp_json["prompt"], "prompt-through-scm-rights");
    assert_eq!(resp_json["region_ro"], true);

    confined(&resp_json);
    let exit = neon_lease.reap().expect("reap neon worker");
    assert!(exit.success(), "neon worker exit: {exit}");
    assert!(!neon_run_dir.exists(), "neon run dir must be cleaned up");

    files.intact();

    let unproved = NativeSupervisor::new(vec![worker_build]).with_sandbox_exec(missing_exec);
    let (_, fence) = unproved
        .observe_recorded(
            &NativeLaunchSpec {
                grant: grant(b"neon-unproven"),
                ..neon_spec.clone()
            },
            model_bytes,
        )
        .unwrap();
    unproven(&fence);
    let lease = unproved
        .serve(
            &NativeLaunchSpec {
                grant: grant(b"neon-unproven-serve"),
                ..neon_spec
            },
            &pins,
            model_bytes,
        )
        .unwrap();
    unproven(lease.fence_record());
    let _ = lease.reap();

    let wake_files = Files::new();
    let action = move |id: &str| {
        let script = format!("printf 'wake-{id}' > wake.out && cat wake.out");
        let receipt = wake_files.sandbox(&["--keep", "10"], &script);
        proofs_host::program::text(&receipt["last"]).to_owned()
    };
    let mut vault = vault_with(ResidentWakeBody {
        action: Some(Arc::new(action)),
        ..Default::default()
    });
    done(
        vault.owner_answer(START_WAKE, &"mac-seatbelt-wake", wake_place()),
        &START_WAKE,
    );
    vault.tick_after(100);
    vault.tick_after(1_500);
    let mut rows: Vec<StepRecord> = vault.rows_of(&STEP_KIND);
    rows.sort_by_key(|r| r.step);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].note, "wake-mac-seatbelt-wake");
    assert_eq!(rows[1].note, "continued-from-wake-mac-seatbelt-wake");
    drop(listener);
}

#[cfg(target_os = "macos")]
fn compile(out: &std::path::Path, name: &str, source: &str) -> PathBuf {
    let src_path = out.join(format!("{name}.rs"));
    let bin_path = out.join(name);
    fs::write(&src_path, source).unwrap();
    let rustc = std::env::var_os("RUSTC")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO")).with_file_name("rustc"));
    let out = output_of(
        Command::new(rustc)
            .arg("--edition=2024")
            .arg(&src_path)
            .arg("-o")
            .arg(&bin_path),
    );
    assert!(
        out.status.success(),
        "compiling {name} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    bin_path
}

#[cfg(target_os = "macos")]
const WORKER_SOURCE: &str = include_str!("local_job/mac_worker.rs");

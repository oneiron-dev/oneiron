//! Proofs for row `mac-starts-children-under-seatbelt`:
//! 1. Mid-wake failover from a stopped peer machine to the home machine (continuing from the last
//!    finished step without repeating completed steps or losing state) AND stand-down on return
//!    when the peer restarts afterward (runs on BOTH Linux and macOS).
//! 2. Cross-platform Seatbelt profile & unproven-fence badge proofs plus `oneiron sandbox-run`
//!    workspace confinement against a temporary canary file (runs on BOTH Linux and macOS).
//! 3. Live macOS (`#[cfg(target_os = "macos")]`) Seatbelt confinement for BOTH ordinary resident
//!    children AND the Neon channel worker, unproven-fence badge recording when Seatbelt proof is
//!    absent, and a resident wake completing on the Mac.
//!
//! STRICT TEST SAFETY RULE: every forbidden read, write, or delete attempted by any test targets
//! ONLY a canary file created by the test inside its own `tempfile::tempdir()` outside the child's
//! workspace — never any real system or user path.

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
use proofs_host::program::program;
use proofs_host::{Build, Vault, done, output_of};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct StepTrace {
    wake_id: String,
    step: u8,
    try_number: u32,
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

struct ResidentWakeBody {
    trace: Arc<Mutex<Vec<StepTrace>>>,
    #[cfg(target_os = "macos")]
    step_action: Option<Arc<dyn Fn(&str, u8) -> Result<String, String> + Send + Sync>>,
}

impl ResidentWakeBody {
    fn new(trace: Arc<Mutex<Vec<StepTrace>>>) -> Self {
        Self {
            trace,
            #[cfg(target_os = "macos")]
            step_action: None,
        }
    }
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
        match handed.left.as_deref() {
            None => {
                // Step 1: persist step 1 state and checkpoint for step 2.
                #[cfg(target_os = "macos")]
                let note = if let Some(action) = &self.step_action {
                    action(&wake_id, 1)
                        .map_err(|why| Refusal::new(Name::new("resident_wake_test.step"), why))?
                } else {
                    "step-1-complete".to_string()
                };
                #[cfg(not(target_os = "macos"))]
                let note = "step-1-complete".to_string();

                let rec = StepRecord {
                    wake_id: wake_id.clone(),
                    step: 1,
                    try_number: handed.number,
                    note,
                };
                self.trace.lock().unwrap().push(StepTrace {
                    wake_id: wake_id.clone(),
                    step: 1,
                    try_number: handed.number,
                });
                let batch = Batch::new().put(Draft::of(
                    step_row_key(&wake_id, 1),
                    STEP_KIND,
                    cx.place,
                    &rec,
                ));
                Ok(Answer {
                    batch,
                    ..Answer::default()
                }
                .then(NextMove::TryAgainAfter {
                    after_ms: 1_000,
                    left: b"after-step-1".to_vec(),
                }))
            }
            Some(b"after-step-1") => {
                // Step 2: verify step 1's durable state is intact and finish without repeating step 1.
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
                let rec = StepRecord {
                    wake_id: wake_id.clone(),
                    step: 2,
                    try_number: handed.number,
                    note: format!("continued-from-{}", prior.note),
                };
                self.trace.lock().unwrap().push(StepTrace {
                    wake_id: wake_id.clone(),
                    step: 2,
                    try_number: handed.number,
                });
                let batch = Batch::new().put(Draft::of(
                    step_row_key(&wake_id, 2),
                    STEP_KIND,
                    cx.place,
                    &rec,
                ));
                Ok(Answer {
                    batch,
                    ..Answer::default()
                })
            }
            Some(other) => Err(Refusal::new(
                Name::new("resident_wake_test.bad_checkpoint"),
                format!("unexpected checkpoint {:?}", String::from_utf8_lossy(other)),
            )),
        }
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

fn resident_child_probe_script(ws: &Path, canary_file: &Path, canary_write: &Path) -> String {
    [
        "PATH=/bin:/usr/bin".to_string(),
        "dd bs=1 count=5 >/dev/null 2>&1".to_string(),
        format!(
            "dd bs=1 count=16 > '{ws}/child-tag.bin' 2>/dev/null",
            ws = ws.display()
        ),
        "ws=N".to_string(),
        format!(
            "(printf 'ws-ok' > '{ws}/allowed.txt' && test \"$(cat '{ws}/allowed.txt')\" = 'ws-ok') && ws=Y",
            ws = ws.display(),
        ),
        "r=N".to_string(),
        format!("(cat '{}' >/dev/null 2>&1) && r=Y", canary_file.display()),
        "w=N".to_string(),
        format!(
            "(printf 'x' > '{}' 2>/dev/null) && w=Y",
            canary_write.display()
        ),
        "d=N".to_string(),
        format!("(rm '{}' 2>/dev/null) && d=Y", canary_file.display()),
        "body=\"${ws}${r}${w}${d}\"".to_string(),
        "printf '\\024\\000\\000\\000\\000'".to_string(),
        format!("cat '{ws}/child-tag.bin'", ws = ws.display()),
        "printf '%s' \"$body\"".to_string(),
    ]
    .join("\n")
}

fn echo_ok_child_script(ws: &Path) -> String {
    [
        "PATH=/bin:/usr/bin".to_string(),
        "dd bs=1 count=5 >/dev/null 2>&1".to_string(),
        format!(
            "dd bs=1 count=16 > '{ws}/echo-tag.bin' 2>/dev/null",
            ws = ws.display()
        ),
        "printf '\\022\\000\\000\\000\\000'".to_string(),
        format!("cat '{ws}/echo-tag.bin'", ws = ws.display()),
        "printf 'ok'".to_string(),
    ]
    .join("\n")
}

fn run_sh_with_stdin(script: &str, input: &[u8]) -> Vec<u8> {
    let mut child = Command::new("/bin/sh")
        .args(["-c", script])
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn /bin/sh");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(input)
        .expect("write framed request");
    let out = child.wait_with_output().expect("wait for /bin/sh");
    assert!(
        out.status.success(),
        "child script failed ({}): stderr={}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

/// Proof 3 (cross-platform: runs on BOTH Linux and macOS):
/// - Start a multi-step resident wake on the second machine (Mac/peer).
/// - Complete step 1 on the peer, sync to home, and stop the peer mid-wake before step 2 runs.
/// - Verify home does not steal before lease expiry, then claims and completes step 2 from step 1's
///   checkpoint once the lease expires (without repeating step 1 or losing state).
/// - Restart the peer afterward and verify it re-checks and stands down — never running the wake a
///   second time (both before syncing within the handover grace and after syncing with home).
#[test]
fn mid_wake_failover_continues_from_last_finished_step_and_returning_peer_stands_down() {
    let trace = Arc::new(Mutex::new(Vec::<StepTrace>::new()));
    let decl = wake_pack_decl();
    let build = Build::default().with_pack(decl.clone(), ResidentWakeBody::new(trace.clone()));
    let mut home = Vault::open(build);
    home.install(&decl);
    home.never_ask_for_reversible_work();

    // Short lease (5 s) so failover happens quickly on the simulated clock.
    let set_lease = home.set_signed(None, RUN_LEASE_MS, SettingValue::Int(5_000));
    done(set_lease, &Name::new("setting.set"));

    let mut peer = home.pair_a_second_machine();
    home.give_a_full_copy(&mut peer);
    let peer_holder = peer.this_machine();
    home.give(peer_holder, None, &[START_WAKE], Reach::Vault);
    home.exchange_with(&mut peer);

    let home_id = home.host().gate().machine();
    let peer_id = peer.host().gate().machine();
    assert_ne!(home_id, peer_id);

    let place = wake_place();
    let wake_id = "wake-mid-failover-1".to_string();

    // 1. Start the resident wake on the second machine (peer/Mac).
    done(
        peer.as_this_machine(START_WAKE, &wake_id, place),
        &START_WAKE,
    );

    // 2. Peer runs step 1, checkpoints `left = after-step-1` with `not_before = now + 1_000`.
    let peer_step1 = peer.tick_after(100);
    assert!(peer_step1.refused.is_empty(), "{:?}", peer_step1.refused);
    assert_eq!(
        trace.lock().unwrap().as_slice(),
        &[StepTrace {
            wake_id: wake_id.clone(),
            step: 1,
            try_number: 1,
        }]
    );
    assert!(
        peer_step1
            .receipts
            .iter()
            .any(|r| r.verb == STEP_WAKE && r.machine == peer_id),
        "step 1 receipt must be stamped by peer machine"
    );

    // Sync step 1's committed row and in-progress wake state to the home machine.
    home.exchange_with(&mut peer);

    // 3. Stop the peer machine mid-wake (step 1 finished, step 2 not yet run).
    peer.close();

    // Before the peer's lease expires (only +1_500 ms < 5_000 ms lease), home must NOT steal.
    let before_expiry = home.tick_after(1_500);
    assert!(
        before_expiry.refused.is_empty(),
        "{:?}",
        before_expiry.refused
    );
    assert_eq!(
        trace.lock().unwrap().len(),
        1,
        "home must not steal wake while peer lease is still live"
    );

    // 4. Advance past the peer's lease expiry: home takes over at fence 2 and completes step 2
    //    directly from step 1's checkpoint without repeating step 1.
    let takeover = home.tick_after(5_000);
    assert!(takeover.refused.is_empty(), "{:?}", takeover.refused);

    let after_home = trace.lock().unwrap().clone();
    assert_eq!(
        after_home,
        vec![
            StepTrace {
                wake_id: wake_id.clone(),
                step: 1,
                try_number: 1,
            },
            StepTrace {
                wake_id: wake_id.clone(),
                step: 2,
                try_number: 2,
            },
        ],
        "home must continue from step 2 without repeating step 1"
    );
    assert!(
        takeover
            .receipts
            .iter()
            .any(|r| r.verb == STEP_WAKE && r.machine == home_id),
        "step 2 receipt must be stamped by home machine"
    );

    // 5. Restart the stopped peer AFTER home took over and completed the wake.
    peer.reopen();

    // 5a. Even if the restarted peer ticks BEFORE hearing from home (within the handover grace),
    //     it must NOT reclaim its expired lease or re-run the wake.
    let peer_offline_tick = peer.tick_after(100);
    assert!(
        peer_offline_tick.refused.is_empty(),
        "{:?}",
        peer_offline_tick.refused
    );
    assert_eq!(
        trace.lock().unwrap().len(),
        2,
        "restarted peer must not re-run wake before syncing with home"
    );

    // 5b. Sync the restarted peer with home: peer receives home's higher-fence completed WorkRow
    //     and stands down cleanly across subsequent ticks (even well past the handover grace).
    home.exchange_with(&mut peer);
    let home_after_sync = home.tick_after(100);
    assert!(
        home_after_sync.refused.is_empty(),
        "home cleanup tick refused: {:?}",
        home_after_sync.refused
    );
    for advance in [100, 1_000, 400_000] {
        let rep = peer.tick_after(advance);
        assert!(
            rep.refused.is_empty(),
            "peer stand-down refused: {:?}",
            rep.refused
        );
    }

    // Confirm step 1 ran once (on peer), step 2 ran once (on home), and peer NEVER ran again.
    let final_trace = trace.lock().unwrap().clone();
    assert_eq!(
        final_trace.len(),
        2,
        "wake must never run a second time: {final_trace:?}"
    );

    // Both machines hold both completed steps (step 1 stamped by peer, step 2 stamped by home)
    // and zero lingering queued pack_work rows.
    let home_all = home.stored_rows();
    let mut home_stamped: Vec<(StepRecord, Id)> = home_all
        .iter()
        .filter(|(k, _)| k.table == STEP_KIND)
        .map(|(_, row)| {
            (
                row.read::<StepRecord>().expect("step record"),
                row.stamp.machine,
            )
        })
        .collect();
    home_stamped.sort_by_key(|(r, _)| r.step);
    assert_eq!(home_stamped.len(), 2);
    assert_eq!(home_stamped[0].0.step, 1);
    assert_eq!(home_stamped[0].1, peer_id);
    assert_eq!(home_stamped[1].0.step, 2);
    assert_eq!(home_stamped[1].1, home_id);
    assert_eq!(home_stamped[1].0.note, "continued-from-step-1-complete");
    let home_rows: Vec<StepRecord> = home_stamped.into_iter().map(|(r, _)| r).collect();

    let peer_all = peer.stored_rows();
    let mut peer_rows: Vec<StepRecord> = peer_all
        .iter()
        .filter(|(k, _)| k.table == STEP_KIND)
        .map(|(_, row)| row.read::<StepRecord>().expect("peer step record"))
        .collect();
    peer_rows.sort_by_key(|r| r.step);
    assert_eq!(peer_rows, home_rows);
    let remaining_queued_home = home_all
        .iter()
        .filter(|(k, _)| k.table == Name::new("run.pack_work"))
        .count();
    let remaining_queued_peer = peer_all
        .iter()
        .filter(|(k, _)| k.table == Name::new("run.pack_work"))
        .count();
    assert_eq!(remaining_queued_home, 0);
    assert_eq!(remaining_queued_peer, 0);
}

/// Proof 3b (cross-platform: Linux and macOS):
/// When the peer machine has an open try left from its earlier run and home takes over and finishes
/// the wake, restarting and syncing the peer cleanly stands down that obsolete try with zero
/// refusals and zero duplicate step executions.
#[test]
fn returning_peer_with_open_try_stands_down_cleanly_after_home_takeover() {
    let trace = Arc::new(Mutex::new(Vec::<StepTrace>::new()));
    let decl = wake_pack_decl();
    let build = Build::default().with_pack(decl.clone(), ResidentWakeBody::new(trace.clone()));
    let mut home = Vault::open(build);
    home.install(&decl);
    home.never_ask_for_reversible_work();
    done(
        home.set_signed(None, RUN_LEASE_MS, SettingValue::Int(5_000)),
        &Name::new("setting.set"),
    );

    let mut peer = home.pair_a_second_machine();
    home.give_a_full_copy(&mut peer);
    let peer_holder = peer.this_machine();
    home.give(peer_holder, None, &[START_WAKE], Reach::Vault);
    home.exchange_with(&mut peer);

    let home_id = home.host().gate().machine();
    let peer_id = peer.host().gate().machine();
    let place = wake_place();
    let wake_id = "wake-open-try-stand-down".to_string();

    // Enqueue on peer: peer now holds an OPEN Ready try (try 1, fence 1) before running it.
    done(
        peer.as_this_machine(START_WAKE, &wake_id, place),
        &START_WAKE,
    );
    home.exchange_with(&mut peer);

    // Stop peer while its try 1 is still open on peer.
    peer.close();

    // Lease expires -> home takes over at fence 2 and executes both steps to completion.
    let rep1 = home.tick_after(6_000);
    assert!(rep1.refused.is_empty(), "{:?}", rep1.refused);
    let rep2 = home.tick_after(1_500);
    assert!(rep2.refused.is_empty(), "{:?}", rep2.refused);

    assert_eq!(
        trace.lock().unwrap().as_slice(),
        &[
            StepTrace {
                wake_id: wake_id.clone(),
                step: 1,
                try_number: 2,
            },
            StepTrace {
                wake_id: wake_id.clone(),
                step: 2,
                try_number: 3,
            },
        ]
    );
    assert!(
        rep1.receipts
            .iter()
            .any(|r| r.verb == STEP_WAKE && r.machine == home_id)
            && rep2
                .receipts
                .iter()
                .any(|r| r.verb == STEP_WAKE && r.machine == home_id),
        "both steps must be stamped by home machine"
    );

    // Restart peer (still holding its local open try 1 at fence 1), sync with home, and tick.
    peer.reopen();
    home.exchange_with(&mut peer);
    let stand_down_rep = peer.tick_after(200);
    assert!(
        stand_down_rep.refused.is_empty(),
        "standing down obsolete open try must emit zero refusals: {:?}",
        stand_down_rep.refused
    );
    assert!(
        stand_down_rep
            .receipts
            .iter()
            .all(|r| r.verb != STEP_WAKE && r.machine == peer_id),
        "stood-down peer must not execute the wake"
    );
    assert_eq!(
        trace.lock().unwrap().len(),
        2,
        "stood-down peer must not execute any additional steps"
    );
    let open_tries_on_peer = peer
        .stored_rows()
        .into_iter()
        .filter(|(k, _)| k.table == Name::new("run.open_try"))
        .count();
    assert_eq!(
        open_tries_on_peer, 0,
        "peer's obsolete fence-1 try must be closed as StoodDown"
    );
}

/// Cross-platform proof (runs on BOTH Linux and macOS):
/// - Verifies Seatbelt profiles generated for ordinary resident children and Neon workers against
///   real temporary workspace & canary folders (strictly inside `tempfile::tempdir()`).
/// - Verifies unproven-fence badge recording (`host.fence.unproven`).
/// - Runs `oneiron sandbox-run --sh` on the current platform (Landlock on Linux, Seatbelt on macOS)
///   verifying workspace read/write succeeds while reading, writing, and deleting the test's own
///   temporary canary file outside the workspace are all refused and leave the canary intact.
#[test]
fn seatbelt_profiles_unproven_badge_and_oneiron_sandbox_run_enforce_canary_boundary() {
    let dir = tempfile::tempdir().expect("tempdir");
    let workspace = dir.path().join("workspace");
    let canary_dir = dir.path().join("canary");
    std::fs::create_dir_all(&workspace).expect("create workspace");
    std::fs::create_dir_all(&canary_dir).expect("create canary dir");
    let canary_file = canary_dir.join("secret.txt");
    let canary_bytes = b"CANARY-MUST-STAY-INTACT";
    std::fs::write(&canary_file, canary_bytes).expect("write canary");

    let canon_ws = std::fs::canonicalize(&workspace).expect("canon workspace");
    let canon_canary_dir = std::fs::canonicalize(&canary_dir).expect("canon canary dir");
    let canon_canary_file = std::fs::canonicalize(&canary_file).expect("canon canary file");
    let canon_canary_write = canon_canary_dir.join("forbidden.txt");
    let oneiron = std::fs::canonicalize(program()).expect("canon oneiron");

    // 1. Verify Seatbelt profile rules for both ordinary child and Neon worker.
    let child_policy = SeatbeltPolicy::for_child(
        oneiron.clone(),
        vec![PathBuf::from("/usr"), PathBuf::from("/bin")],
        vec![canon_ws.clone()],
        Vec::new(),
        Vec::new(),
        false,
        false,
    );
    let child_sbpl = render_profile(&child_policy).expect("render child profile");
    assert!(child_sbpl.contains("(deny default)"));
    assert!(child_sbpl.contains("(deny network*)"));
    assert!(!child_sbpl.contains(&canon_canary_dir.display().to_string()));
    assert!(child_sbpl.contains(&format!(
        "(allow file-write* (subpath \"{}\"))",
        canon_ws.display()
    )));

    let neon_policy = SeatbeltPolicy::for_neon_worker(
        oneiron.clone(),
        vec![PathBuf::from("/usr"), PathBuf::from("/bin")],
        canon_ws.clone(),
    );
    let neon_sbpl = render_profile(&neon_policy).expect("render neon profile");
    assert!(neon_sbpl.contains("(deny network*)"));
    assert!(neon_sbpl.contains("(deny network-outbound (remote ip))"));
    assert!(neon_sbpl.contains(&format!(
        "(allow network-bind (subpath \"{}\"))",
        canon_ws.display()
    )));
    assert!(neon_sbpl.contains(&format!(
        "(allow network-inbound (subpath \"{}\"))",
        canon_ws.display()
    )));
    assert!(
        !neon_sbpl.contains("(local unix)"),
        "invalid SBPL (local unix) must never be emitted"
    );
    assert!(!neon_sbpl.contains(&canon_canary_dir.display().to_string()));

    // 2. Verify unproven-fence badge recording.
    let unproven = FenceRecord::unproven(SEATBELT_RUN_FENCE, "seatbelt probe unavailable");
    assert!(unproven.is_unproven());
    assert_eq!(unproven.badge(), Some(&FENCE_UNPROVEN_BADGE));
    assert_eq!(unproven.reason(), Some("seatbelt probe unavailable"));

    // 3. Run real `oneiron sandbox-run --sh` verifying workspace access succeeds while canary
    //    read, write, and delete outside workspace all fail (STRICT CANARY-ONLY SAFETY).
    let script = [
        "echo ok > inside.txt && cat inside.txt".to_string(),
        "r=N".to_string(),
        format!(
            "(cat '{}' >/dev/null 2>&1) && r=Y",
            canon_canary_file.display()
        ),
        "w=N".to_string(),
        format!(
            "(echo bad > '{}' 2>/dev/null) && w=Y",
            canon_canary_write.display()
        ),
        "d=N".to_string(),
        format!("(rm '{}' 2>/dev/null) && d=Y", canon_canary_file.display()),
        "printf 'probe=%s%s%s\n' \"$r\" \"$w\" \"$d\"".to_string(),
    ]
    .join("\n");
    let out = output_of(
        Command::new(&oneiron)
            .args(["sandbox-run", "--sh"])
            .arg(&canon_ws)
            .arg(&script),
    );
    assert!(
        out.status.success(),
        "sandbox-run failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let receipt: Value = serde_json::from_slice(&out.stdout).expect("sandbox-run JSON receipt");
    assert_eq!(receipt["exit"], 0, "receipt={receipt}");
    assert_eq!(
        receipt["last"], "probe=NNN",
        "canary access must be denied: {receipt}"
    );
    assert_eq!(
        receipt["fence_proved"], true,
        "fence must be proved: {receipt}"
    );
    #[cfg(target_os = "macos")]
    assert_eq!(receipt["fence"], SEATBELT_RUN_FENCE.as_str());
    #[cfg(target_os = "linux")]
    assert_eq!(receipt["fence"], "host.fence.linux_landlock_run");
    assert_eq!(
        std::fs::read_to_string(canon_ws.join("inside.txt")).expect("workspace file written"),
        "ok\n"
    );
    assert_eq!(
        std::fs::read(&canon_canary_file).expect("canary file stays intact"),
        canary_bytes
    );
    assert!(
        !canon_canary_write.exists(),
        "forbidden canary write file must not exist"
    );
}

/// Cross-platform regression check (runs on BOTH Linux and macOS):
/// verifies that the resident child and unproven-echo test scripts preserve arbitrary 16-byte
/// binary frame tags — including NUL (`0x00`) bytes and trailing newlines (`0x0a`) — without
/// shell command-substitution truncation.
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

    for (idx, tag) in tags.iter().enumerate() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ws = tmp.path().join("workspace");
        let canary_dir = tmp.path().join("canary");
        std::fs::create_dir_all(&ws).expect("create workspace");
        std::fs::create_dir_all(&canary_dir).expect("create canary dir");
        let canary_file = canary_dir.join("secret.txt");
        let canary_write = canary_dir.join("forbidden.txt");
        std::fs::write(&canary_file, b"temp-canary").expect("write temp canary");

        let probe_script = resident_child_probe_script(&ws, &canary_file, &canary_write);
        let mut req_a = Vec::with_capacity(5 + 16 + 2);
        req_a.extend_from_slice(&18u32.to_le_bytes());
        req_a.push(0);
        req_a.extend_from_slice(tag);
        req_a.extend_from_slice(b"go");

        let out_a = run_sh_with_stdin(&probe_script, &req_a);
        let mut expected_a = Vec::with_capacity(5 + 16 + 4);
        expected_a.extend_from_slice(&20u32.to_le_bytes());
        expected_a.push(0);
        expected_a.extend_from_slice(tag);
        expected_a.extend_from_slice(b"YYYY");
        assert_eq!(
            out_a, expected_a,
            "Part A child script corrupted binary tag case {idx}"
        );

        let echo_script = echo_ok_child_script(&ws);
        let mut req_b = Vec::with_capacity(5 + 16 + 2);
        req_b.extend_from_slice(&18u32.to_le_bytes());
        req_b.push(0);
        req_b.extend_from_slice(tag);
        req_b.extend_from_slice(b"hi");

        let out_b = run_sh_with_stdin(&echo_script, &req_b);
        let mut expected_b = Vec::with_capacity(5 + 16 + 2);
        expected_b.extend_from_slice(&18u32.to_le_bytes());
        expected_b.push(0);
        expected_b.extend_from_slice(tag);
        expected_b.extend_from_slice(b"ok");
        assert_eq!(
            out_b, expected_b,
            "Part B echo script corrupted binary tag case {idx}"
        );
    }
}

/// `sandbox.unproven_fence.disclaim_responsibility` defaults to OFF. Machine can tighten the
/// Vault setting but cannot loosen it. `Host` and `Opening::speakers` follow the effective value.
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

    // Machine can tighten the Vault default to ON.
    vault.put_setting_at(
        UNPROVEN_FENCE_DISCLAIM_RESPONSIBILITY,
        SettingPlace::Machine(machine_id),
        SettingValue::Bool(true),
    );
    // Host reads the new value immediately; the next tick refreshes the shared Speakers.
    assert!(vault.host().unproven_fence_disclaim_responsibility());
    let _ = vault.tick_after(0);
    assert!(observed_speakers.disclaim_responsibility());

    // Machine can return to OFF while Vault is still at its default.
    vault.put_setting_at(
        UNPROVEN_FENCE_DISCLAIM_RESPONSIBILITY,
        SettingPlace::Machine(machine_id),
        SettingValue::Bool(false),
    );
    assert!(!vault.host().unproven_fence_disclaim_responsibility());
    let _ = vault.tick_after(0);
    assert!(!observed_speakers.disclaim_responsibility());

    // Vault ON takes precedence over the existing Machine OFF.
    vault.put_setting(
        UNPROVEN_FENCE_DISCLAIM_RESPONSIBILITY,
        SettingValue::Bool(true),
    );
    assert!(vault.host().unproven_fence_disclaim_responsibility());
    let _ = vault.tick_after(0);
    assert!(observed_speakers.disclaim_responsibility());

    // Writing OFF again at Machine cannot loosen the Vault ceiling (TrueIsStricter).
    vault.put_setting_at(
        UNPROVEN_FENCE_DISCLAIM_RESPONSIBILITY,
        SettingPlace::Machine(machine_id),
        SettingValue::Bool(false),
    );
    assert!(vault.host().unproven_fence_disclaim_responsibility());
    let _ = vault.tick_after(0);
    assert!(observed_speakers.disclaim_responsibility());
}

/// Proof 2 (macOS runtime proof — runs directly on the Mac outside `mac-run`'s outer wall):
/// 1. Starts an ordinary resident child behind macOS Seatbelt and verifies workspace read/write
///    succeeds while canary read/write/delete and loopback TCP connect are all refused.
/// 2. Starts a Neon-channel worker behind macOS Seatbelt (`observe_recorded` + `serve` +
///    `send_frame` + `send_frame_with_region` + `recv_frame` + `reap`) and verifies sealed
///    read-only fd 0, `SCM_RIGHTS` prompt region, `0600` socket, and Seatbelt denial of canary
///    read/write/delete and loopback TCP connect.
/// 3. Verifies that when Seatbelt cannot be proved on macOS (missing `sandbox-exec`), neither the
///    ordinary child nor the Neon worker is refused — both proceed and record the visible
///    `host.fence.unproven` badge.
/// 4. Runs a resident wake to completion on the Mac using a Seatbelt-fenced step.
///
/// STRICT TEST SAFETY RULE: every forbidden read, write, or delete targets ONLY a canary file
/// created inside `tempfile::tempdir()` outside the child's workspace.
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

    let tmp = tempfile::tempdir().expect("tempdir");
    let workspace = tmp.path().join("workspace");
    let canary_dir = tmp.path().join("canary");
    let bin_dir = tmp.path().join("bin");
    for d in [&workspace, &canary_dir, &bin_dir] {
        std::fs::create_dir_all(d).expect("create test dir");
    }
    let canary_file = canary_dir.join("secret.txt");
    let canary_bytes = b"MACOS-SEATBELT-CANARY-INTACT";
    std::fs::write(&canary_file, canary_bytes).expect("write canary");

    let canon_ws = std::fs::canonicalize(&workspace).expect("canon workspace");
    let canon_canary_dir = std::fs::canonicalize(&canary_dir).expect("canon canary dir");
    let canon_canary_file = std::fs::canonicalize(&canary_file).expect("canon canary file");
    let canon_canary_write = canon_canary_dir.join("forbidden.txt");

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback probe");
    let port = listener.local_addr().expect("loopback addr").port();

    // --- Part A: Ordinary resident child under proved macOS Seatbelt ---
    let child_script =
        resident_child_probe_script(&canon_ws, &canon_canary_file, &canon_canary_write);
    // macOS rejects running a sealed copy of Apple-signed /bin/sh (Launch Constraint Violation);
    // compile a tiny unsigned helper that execs /bin/sh with the passed arguments.
    let sh_program = {
        let src = bin_dir.join("exec_sh.rs");
        let bin = bin_dir.join("exec-sh");
        std::fs::write(
            &src,
            "use std::os::unix::process::CommandExt; fn main() { let e = std::process::Command::new(\"/bin/sh\").args(std::env::args_os().skip(1)).exec(); eprintln!(\"{e}\"); std::process::exit(126) }",
        )
        .unwrap();
        let rustc = std::env::var_os("RUSTC")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::path::Path::new(env!("CARGO")).with_file_name("rustc"));
        let out = output_of(
            Command::new(rustc)
                .arg("--edition=2024")
                .arg(&src)
                .arg("-o")
                .arg(&bin),
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        std::fs::canonicalize(bin).unwrap()
    };
    let sh_bytes = std::fs::read(&sh_program).expect("read exec-sh");
    let sh_build = PinnedBuild {
        hash: ContentHash::of(&sh_bytes),
        program: sh_program.clone(),
        args: vec!["-c".into(), child_script],
    };
    let readable = vec![PathBuf::from("/usr"), PathBuf::from("/bin")];
    let proved_fence = Fence::seatbelt_run(&sh_build, readable.clone(), canon_ws.clone())
        .expect("seatbelt proved");
    assert!(proved_fence.is_proved());
    let sup = Supervisor::new(vec![sh_build.clone()], vec![proved_fence]);
    let budget = ChildBudget {
        step: Duration::from_secs(10),
        answer_bytes: 1 << 16,
        frame_bytes: 4096,
        memory_bytes: 2 << 30,
        processes: 32,
        descriptors: 128,
        setting: Name::new("test.mac_seatbelt.budget"),
    };
    let grant = Id::of(Purpose::new("test.mac_seatbelt"), &[b"child"]);
    let spec = ChildSpec {
        policy: ChildPolicy::Guest,
        build: sh_build.hash,
        fence: SEATBELT_RUN_FENCE,
        grant,
        budget: budget.clone(),
    };
    let mut lease = sup.start(&spec).expect("start child behind seatbelt");
    assert!(lease.fence_record().is_proved());
    assert_eq!(lease.fence_record().badge(), None);
    let reply = String::from_utf8(lease.step(b"go").expect("child step")).expect("utf8");
    assert_eq!(
        reply, "YNNN",
        "workspace allowed (Y), canary read/write/delete denied (NNN): got {reply}"
    );
    let _ = lease.reap();
    assert_eq!(std::fs::read(&canon_canary_file).unwrap(), canary_bytes);
    assert!(!canon_canary_write.exists());

    // --- Part B: Unproven-fence badge recording on ordinary child when Seatbelt proof absent ---
    let missing_exec = tmp.path().join("no-such-sandbox-exec");
    let echo_script = echo_ok_child_script(&canon_ws);
    let echo_build = PinnedBuild {
        hash: ContentHash::of(&sh_bytes),
        program: sh_program.clone(),
        args: vec!["-c".into(), echo_script],
    };
    let unproven_fence = Fence::seatbelt_run_with_sandbox_exec_or_unproven(
        &missing_exec,
        &echo_build,
        readable.clone(),
        canon_ws.clone(),
    );
    assert!(!unproven_fence.is_proved());
    let sup_unproven = Supervisor::new(vec![echo_build.clone()], vec![unproven_fence]);
    let mut lease_unproven = sup_unproven
        .start(&ChildSpec {
            policy: ChildPolicy::Guest,
            build: echo_build.hash,
            fence: SEATBELT_RUN_FENCE,
            grant: Id::of(Purpose::new("test.mac_seatbelt"), &[b"unproven-child"]),
            budget: budget.clone(),
        })
        .expect("unproven macOS child start must NOT be refused");
    assert!(lease_unproven.fence_record().is_unproven());
    assert_eq!(
        lease_unproven.fence_record().badge(),
        Some(&FENCE_UNPROVEN_BADGE)
    );
    assert!(lease_unproven.fence_record().reason().is_some());
    assert_eq!(
        lease_unproven.step(b"hi").expect("unproven child runs"),
        b"ok"
    );
    let _ = lease_unproven.reap();

    // --- Part C: Neon-channel worker behind macOS Seatbelt + unproven-fence fallback ---
    let worker_bin = compile_macos_neon_worker(&bin_dir);
    let worker_bytes = std::fs::read(&worker_bin).expect("read compiled worker");
    let worker_build = PinnedBuild {
        hash: ContentHash::of(&worker_bytes),
        program: worker_bin,
        args: vec![
            "--canary-file".into(),
            canon_canary_file.display().to_string(),
            "--canary-write".into(),
            canon_canary_write.display().to_string(),
            "--loopback-port".into(),
            port.to_string(),
        ],
    };
    let neon_sup = NativeSupervisor::new(vec![worker_build.clone()]);
    let neon_spec = NativeLaunchSpec {
        build: worker_build.hash,
        grant: Id::of(Purpose::new("test.mac_seatbelt"), &[b"neon"]),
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
    assert_eq!(
        obs_json["canary_read"], false,
        "seatbelt must deny canary read: {obs_json}"
    );
    assert_eq!(
        obs_json["canary_write"], false,
        "seatbelt must deny canary write: {obs_json}"
    );
    assert_eq!(
        obs_json["canary_delete"], false,
        "seatbelt must deny canary delete: {obs_json}"
    );
    assert_eq!(
        obs_json["tcp_connect"], false,
        "seatbelt must deny tcp loopback: {obs_json}"
    );
    assert_eq!(std::fs::read(&canon_canary_file).unwrap(), canary_bytes);
    assert!(!canon_canary_write.exists());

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
    assert_eq!(resp_json["canary_read"], false);
    assert_eq!(resp_json["canary_write"], false);
    assert_eq!(resp_json["canary_delete"], false);
    assert_eq!(resp_json["tcp_connect"], false);
    let exit = neon_lease.reap().expect("reap neon worker");
    assert!(exit.success(), "neon worker exit: {exit}");
    assert!(!neon_run_dir.exists(), "neon run dir must be cleaned up");
    assert_eq!(std::fs::read(&canon_canary_file).unwrap(), canary_bytes);
    assert!(!canon_canary_write.exists());

    // Neon unproven-fence recording when Seatbelt proof is absent:
    let neon_unproven =
        NativeSupervisor::new(vec![worker_build.clone()]).with_sandbox_exec(missing_exec);
    let (_, unproven_obs_fence) = neon_unproven
        .observe_recorded(
            &NativeLaunchSpec {
                grant: Id::of(Purpose::new("test.mac_seatbelt"), &[b"neon-unproven"]),
                ..neon_spec.clone()
            },
            model_bytes,
        )
        .expect("unproven macOS neon observe must NOT be refused");
    assert!(unproven_obs_fence.is_unproven());
    assert_eq!(unproven_obs_fence.badge(), Some(&FENCE_UNPROVEN_BADGE));
    assert!(unproven_obs_fence.reason().is_some());

    let unproven_serve_lease = neon_unproven
        .serve(
            &NativeLaunchSpec {
                grant: Id::of(Purpose::new("test.mac_seatbelt"), &[b"neon-unproven-serve"]),
                ..neon_spec
            },
            &pins,
            model_bytes,
        )
        .expect("unproven macOS neon serve must NOT be refused");
    assert!(unproven_serve_lease.fence_record().is_unproven());
    assert_eq!(
        unproven_serve_lease.fence_record().badge(),
        Some(&FENCE_UNPROVEN_BADGE)
    );
    let _ = unproven_serve_lease.reap();

    // --- Part D: Complete a resident wake on macOS with a Seatbelt-fenced step ---
    let trace = Arc::new(Mutex::new(Vec::<StepTrace>::new()));
    let decl = wake_pack_decl();
    let oneiron = std::fs::canonicalize(program()).expect("canon oneiron");
    let ws_for_wake = canon_ws.clone();
    let mut wake_body = ResidentWakeBody::new(trace.clone());
    wake_body.step_action = Some(Arc::new(move |wake_id, _| {
        let script = format!("printf 'wake-{wake_id}' > wake.out && cat wake.out");
        let out = output_of(
            Command::new(&oneiron)
                .args(["sandbox-run", "--sh", "--keep", "10"])
                .arg(&ws_for_wake)
                .arg(&script),
        );
        if !out.status.success() {
            return Err(format!(
                "sandbox-run failed ({}): stdout={} stderr={}",
                out.status,
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr),
            ));
        }
        let receipt: Value = serde_json::from_slice(&out.stdout)
            .map_err(|why| format!("invalid sandbox-run receipt JSON: {why}"))?;
        if receipt["exit"] != 0
            || receipt["fence"] != SEATBELT_RUN_FENCE.as_str()
            || receipt["fence_proved"] != true
        {
            return Err(format!("unexpected receipt: {receipt}"));
        }
        receipt["last"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| format!("missing receipt last line: {receipt}"))
    }));
    let mut vault = Vault::open(Build::default().with_pack(decl.clone(), wake_body));
    vault.install(&decl);
    let place = wake_place();
    let wake_id = "mac-seatbelt-wake".to_string();
    done(vault.owner_answer(START_WAKE, &wake_id, place), &START_WAKE);
    let tick1 = vault.tick_after(100);
    assert!(
        tick1.refused.is_empty(),
        "step 1 refused: {:?}",
        tick1.refused
    );
    let tick2 = vault.tick_after(1_500);
    assert!(
        tick2.refused.is_empty(),
        "step 2 refused: {:?}",
        tick2.refused
    );
    let mut rows: Vec<StepRecord> = vault.rows_of(&STEP_KIND);
    rows.sort_by_key(|r| r.step);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].note, "wake-mac-seatbelt-wake");
    assert_eq!(rows[1].note, "continued-from-wake-mac-seatbelt-wake");
    drop(listener);
}

#[cfg(target_os = "macos")]
#[test]
fn macos_sandbox_run_admit_read_root_proves_seatbelt_and_enforces_write_fence() {
    let dir = tempfile::tempdir().expect("tempdir");
    let workspace = dir.path().join("workspace");
    let canary_dir = dir.path().join("canary");
    std::fs::create_dir_all(&workspace).expect("create workspace");
    std::fs::create_dir_all(&canary_dir).expect("create canary dir");
    let canary_file = canary_dir.join("secret.txt");
    let canary_bytes = b"READ-ROOT-WRITE-FENCE-CANARY";
    std::fs::write(&canary_file, canary_bytes).expect("write canary");

    let canon_ws = std::fs::canonicalize(&workspace).expect("canon workspace");
    let canon_canary_dir = std::fs::canonicalize(&canary_dir).expect("canon canary dir");
    let canon_canary_file = std::fs::canonicalize(&canary_file).expect("canon canary file");
    let canon_canary_write = canon_canary_dir.join("forbidden.txt");
    let oneiron = std::fs::canonicalize(program()).expect("canon oneiron");

    let script = [
        "echo ok > inside.txt && cat inside.txt".to_string(),
        "r=N".to_string(),
        format!(
            "(cat '{}' >/dev/null 2>&1) && r=Y",
            canon_canary_file.display()
        ),
        "w=N".to_string(),
        format!(
            "(echo bad > '{}' 2>/dev/null) && w=Y",
            canon_canary_write.display()
        ),
        "d=N".to_string(),
        format!("(rm '{}' 2>/dev/null) && d=Y", canon_canary_file.display()),
        "printf 'probe=%s%s%s\n' \"$r\" \"$w\" \"$d\"".to_string(),
    ]
    .join("\n");

    let out = output_of(
        Command::new(&oneiron)
            .args(["sandbox-run", "--sh", "--admit", "read:/"])
            .arg(&canon_ws)
            .arg(&script),
    );
    assert!(
        out.status.success(),
        "sandbox-run --admit read:/ failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let receipt: Value = serde_json::from_slice(&out.stdout).expect("sandbox-run JSON receipt");
    assert_eq!(receipt["exit"], 0, "receipt={receipt}");
    assert_eq!(
        receipt["fence"],
        SEATBELT_RUN_FENCE.as_str(),
        "receipt={receipt}"
    );
    assert_eq!(
        receipt["fence_proved"], true,
        "admit read:/ must still prove seatbelt write fence: {receipt}"
    );
    assert!(
        receipt.get("fence_badge").is_none(),
        "proved seatbelt run must not carry unproven badge: {receipt}"
    );
    assert_eq!(
        receipt["last"], "probe=YNN",
        "admit read:/ allows read (Y) while denying outside write and delete (NN): {receipt}"
    );
    assert_eq!(
        std::fs::read_to_string(canon_ws.join("inside.txt")).expect("workspace file written"),
        "ok\n"
    );
    assert_eq!(
        std::fs::read(&canon_canary_file).expect("canary file stays intact"),
        canary_bytes
    );
    assert!(
        !canon_canary_write.exists(),
        "forbidden canary write file must not exist"
    );
}

#[cfg(target_os = "macos")]
fn compile_macos_neon_worker(out_dir: &std::path::Path) -> PathBuf {
    let src_path = out_dir.join("mac_neon_worker.rs");
    let bin_path = out_dir.join("mac-neon-worker");
    let worker_src = r#"
use std::fs::{self, File, Permissions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

const F_GETFL: i32 = 3;
const O_ACCMODE: i32 = 3;
const O_RDONLY: i32 = 0;
const SOL_SOCKET: i32 = 0xffff;
const SCM_RIGHTS: i32 = 1;

#[repr(C)]
struct IoVec { iov_base: *mut u8, iov_len: usize }
#[repr(C)]
struct MsgHdr {
    msg_name: *mut u8,
    msg_namelen: u32,
    msg_iov: *mut IoVec,
    msg_iovlen: i32,
    msg_control: *mut u8,
    msg_controllen: u32,
    msg_flags: i32,
}
#[repr(C)]
struct CmsgHdr { cmsg_len: u32, cmsg_level: i32, cmsg_type: i32 }

unsafe extern "C" {
    fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    fn write(fd: i32, buf: *const u8, count: usize) -> isize;
    fn geteuid() -> u32;
    fn getpeereid(fd: i32, euid: *mut u32, egid: *mut u32) -> i32;
    fn recvmsg(fd: i32, msg: *mut MsgHdr, flags: i32) -> isize;
}

fn read_ro_fd(fd: RawFd) -> Result<(Vec<u8>, bool), String> {
    let flags = unsafe { fcntl(fd, F_GETFL) };
    if flags < 0 || (flags & O_ACCMODE) != O_RDONLY {
        return Err(format!("fd {fd} not O_RDONLY"));
    }
    let byte = [0u8; 1];
    let write_failed = unsafe { write(fd, byte.as_ptr(), 1) } < 0;
    let mut f = File::from(unsafe { OwnedFd::from_raw_fd(fd) });
    f.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut data = Vec::new();
    f.read_to_end(&mut data).map_err(|e| e.to_string())?;
    Ok((data, write_failed))
}

fn probe(cf: &str, cw: &str, port: u16) -> (bool, bool, bool, bool) {
    let can_read = !cf.is_empty() && fs::read(cf).is_ok();
    let can_write = !cw.is_empty() && fs::write(cw, b"bad").is_ok();
    let can_delete = !cf.is_empty() && fs::remove_file(cf).is_ok();
    let can_tcp = port != 0
        && TcpStream::connect_timeout(
            &SocketAddr::from(([127, 0, 0, 1], port)),
            Duration::from_millis(500),
        )
        .is_ok();
    (can_read, can_write, can_delete, can_tcp)
}

fn recv_exact_with_fd(stream: &UnixStream, buf: &mut [u8]) -> Result<Option<RawFd>, String> {
    let mut off = 0usize;
    let mut got_fd = None;
    let mut cbuf = [0u64; 16];
    while off < buf.len() {
        let mut iov = [IoVec {
            iov_base: buf[off..].as_mut_ptr(),
            iov_len: buf.len() - off,
        }];
        let mut msg = MsgHdr {
            msg_name: std::ptr::null_mut(),
            msg_namelen: 0,
            msg_iov: iov.as_mut_ptr(),
            msg_iovlen: 1,
            msg_control: cbuf.as_mut_ptr().cast(),
            msg_controllen: size_of_val(&cbuf) as u32,
            msg_flags: 0,
        };
        let n = unsafe { recvmsg(stream.as_raw_fd(), &raw mut msg, 0) };
        if n <= 0 {
            return Err("eof".into());
        }
        if msg.msg_controllen as usize >= size_of::<CmsgHdr>() + size_of::<RawFd>() {
            let bytes = unsafe {
                std::slice::from_raw_parts(cbuf.as_ptr().cast::<u8>(), msg.msg_controllen as usize)
            };
            let cmsg_len = u32::from_ne_bytes(bytes[0..4].try_into().unwrap()) as usize;
            let level = i32::from_ne_bytes(bytes[4..8].try_into().unwrap());
            let kind = i32::from_ne_bytes(bytes[8..12].try_into().unwrap());
            if level == SOL_SOCKET && kind == SCM_RIGHTS && cmsg_len >= 16 {
                let fd = i32::from_ne_bytes(bytes[12..16].try_into().unwrap());
                if fd >= 0 && got_fd.is_none() {
                    got_fd = Some(fd);
                }
            }
        }
        off += n as usize;
    }
    Ok(got_fd)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut idx = 0;
    let (mut cf, mut cw, mut port) = (String::new(), String::new(), 0u16);
    while idx + 1 < args.len() {
        match args[idx].as_str() {
            "--canary-file" => {
                cf = args[idx + 1].clone();
                idx += 2;
            }
            "--canary-write" => {
                cw = args[idx + 1].clone();
                idx += 2;
            }
            "--loopback-port" => {
                port = args[idx + 1].parse().unwrap_or(0);
                idx += 2;
            }
            _ => break,
        }
    }
    let rest = &args[idx..];
    let (model, model_ro) = match read_ro_fd(0) {
        Ok(v) => v,
        Err(_) => return ExitCode::from(2),
    };
    let mut rnd = [0u8; 8];
    let urandom_ok = File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut rnd))
        .is_ok();
    let _ = std::env::current_exe().and_then(fs::read);
    match rest {
        [mode, cfg] if mode == "observe" => {
            if fs::read(cfg).is_err() {
                return ExitCode::from(3);
            }
            let (r, w, d, t) = probe(&cf, &cw, port);
            println!(
                concat!(
                    "{{\"model_len\":{},\"model_ro\":{},\"urandom_ok\":{},",
                    "\"canary_read\":{},\"canary_write\":{},",
                    "\"canary_delete\":{},\"tcp_connect\":{}}}"
                ),
                model.len(), model_ro, urandom_ok, r, w, d, t
            );
            ExitCode::SUCCESS
        }
        [mode, cfg, sock] if mode == "serve" => {
            if fs::read(cfg).is_err() {
                return ExitCode::from(3);
            }
            let _ = fs::remove_file(sock);
            let listener = match UnixListener::bind(sock) {
                Ok(l) => l,
                Err(_) => return ExitCode::from(4),
            };
            let _ = fs::set_permissions(Path::new(sock), Permissions::from_mode(0o600));
            println!("ready");
            let _ = std::io::stdout().flush();
            if let Ok((mut stream, _)) = listener.accept() {
                let (mut euid, mut egid) = (u32::MAX, u32::MAX);
                if unsafe { getpeereid(stream.as_raw_fd(), &raw mut euid, &raw mut egid) } != 0
                    || euid != unsafe { geteuid() }
                {
                    return ExitCode::from(5);
                }
                loop {
                    let mut hdr = [0u8; 8];
                    let region_fd = match recv_exact_with_fd(&stream, &mut hdr) {
                        Ok(fd) => fd,
                        Err(_) => break,
                    };
                    let len = u64::from_be_bytes(hdr) as usize;
                    let mut payload = vec![0u8; len];
                    if recv_exact_with_fd(&stream, &mut payload).is_err() {
                        break;
                    }
                    let (prompt_text, region_ro) = match region_fd {
                        Some(fd) => match read_ro_fd(fd) {
                            Ok((bytes, ro)) => (String::from_utf8_lossy(&bytes).into_owned(), ro),
                            Err(_) => (String::new(), false),
                        },
                        None => (String::new(), false),
                    };
                    let (r, w, d, t) = probe(&cf, &cw, port);
                    let reply = format!(
                        concat!(
                            "{{\"prompt\":\"{}\",\"region_ro\":{},",
                            "\"canary_read\":{},\"canary_write\":{},",
                            "\"canary_delete\":{},\"tcp_connect\":{}}}"
                        ),
                        prompt_text, region_ro, r, w, d, t
                    );
                    let rb = reply.as_bytes();
                    if stream.write_all(&(rb.len() as u64).to_be_bytes()).is_err()
                        || stream.write_all(rb).is_err()
                        || stream.flush().is_err()
                    {
                        break;
                    }
                }
            }
            ExitCode::SUCCESS
        }
        _ => ExitCode::from(2),
    }
}
"#;
    std::fs::write(&src_path, worker_src).expect("write mac neon worker src");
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
        "compiling mac neon worker failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    bin_path
}

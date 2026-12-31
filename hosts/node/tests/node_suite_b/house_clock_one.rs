//! The installed clock (`oneiron host clock`) in the house of a resident lead: what wakes the lead, what holds it
//! back, and how a turn ends when it must.

use proofs_host::native::{Clock, House, STOPPED_BEFORE_RUN_MESSAGE, protected};
use proofs_host::program::{now_ms, wait_for, with};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

const ANSWER: &str = "an answer in the room";
const JOB: &str = "a job's end in the room";
const TIMER: &str = "the wake the lead set: check the ledger";
/// Longer than the clock's own beat.
const A_BEAT: Duration = Duration::from_millis(4_300);

fn profile(h: &House, name: &str, more: Value) -> PathBuf {
    let runs = json!({"program": proofs_host::program::program(), "harness": h.harness(), "resume": "local-fixed"});
    let path = h.file(name);
    protected(&path, &with(&with(&h.profile(), runs), more).to_string());
    path
}

/// The `n`-th attempt ran whole for `reason`: one take, one harness as the lead in its folder, one turn kept.
fn ran(h: &House, n: usize, reason: &str, nonce: &str) {
    let end = h.taken_end(n);
    assert_ne!(
        end["outcome"], "stopped-before-run",
        "attempt {n} ended with {STOPPED_BEFORE_RUN_MESSAGE}"
    );
    let (won, start) = (&h.events("won")[n - 1], &h.trace("start")[n - 1]);
    let session = start["session"].as_str().unwrap();
    assert_eq!(
        (&won["takes"], &won["reason"], &won["session"]),
        (&json!(n), &json!(reason), &json!(session))
    );
    assert_eq!(
        (&start["nonce"], &start["argv"]),
        (&json!(nonce), &json!(["-p", "--resume", "local-fixed"]))
    );
    assert_eq!(start["cwd"], json!(h.file("NEW")));
    assert!(
        start["stdin"]
            .as_str()
            .unwrap()
            .ends_with(&format!("\n\n{reason}"))
    );
    assert_eq!(h.trace("mcp")[n - 1]["actor"], h.p.lead.id);
    assert_eq!(
        (&end["session"], &end["outcome"], &end["code"]),
        (&json!(session), &json!("complete"), &json!(0))
    );
    let room = h.room(&h.p);
    let turn = room["turns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["turn"] == end["turn"])
        .unwrap();
    assert_eq!(
        (&turn["row"]["author"], &turn["end"]),
        (&json!(h.p.lead.id), &json!("Complete"))
    );
    assert!(
        turn["messages"]
            .to_string()
            .contains(&format!("said {nonce}"))
    );
    assert_eq!(h.wake()["takes"], n);
}

fn plan(h: &House, mode: &str) -> String {
    h.plan(mode, |nonce| format!("said {nonce}"))
}

fn quiet(h: &House, n: usize) {
    let intents = h.events("intent").len();
    if n == 0 {
        assert_eq!(intents, 0);
    }
    sleep(A_BEAT);
    assert_eq!(
        (
            h.events("intent").len(),
            h.events("won").len(),
            h.trace("start").len(),
        ),
        (intents, n, n)
    );
    assert_eq!(h.wake()["takes"], n);
}

/// A timer, an answer and a job's end wake the lead, once each; the Owner's pause holds all of it, also over a restart.
#[test]
fn house_clock_one() {
    let h = House::new();
    let other = h.room(&h.q);
    h.limits(1, 10, 60);
    h.control("resumed");
    let good = profile(&h, "profile", json!({}));
    let owners = profile(&h, "owners", json!({"seats": h.vault.door}));
    assert_eq!(
        h.clock_refuses(&owners),
        (Some(2), "clock.invalid_profile\n".into())
    );
    let first = plan(&h, "normal");
    let due = now_ms() / 1000 + 6;
    h.timer(due, &[]);
    let clock = Clock::start(&h, &good);
    h.next_look();
    assert_eq!(h.clock_refuses(&good), (Some(1), "clock.busy\n".into()));
    assert_eq!(h.wake()["takes"], 0);
    ran(&h, 1, TIMER, &first);
    assert!(now_ms() / 1000 >= due);
    // The lead's own turn wakes nobody; the Owner's answer and a job's end do, before the timer.
    h.timer(due + 600, &[]);
    h.post(
        Some(&h.p.lead),
        &h.p,
        "talk.turn.post",
        "job end",
        "Complete",
    );
    quiet(&h, 1);
    for (n, seat, verb, reason) in [
        (2, None, "talk.turn.post", ANSWER),
        (3, Some(&h.carrier), "talk.turn.job_end", JOB),
    ] {
        let nonce = plan(&h, "normal");
        h.post(seat, &h.p, verb, "go on", "Complete");
        ran(&h, n, reason, &nonce);
    }
    h.control("paused");
    h.timer(1, &[]);
    clock.stop("-TERM");
    let clock = Clock::start(&h, &good);
    quiet(&h, 3);
    let nonce = plan(&h, "normal");
    h.control("resumed");
    ran(&h, 4, TIMER, &nonce);
    clock.stop("-INT");
    let carrier = |r: &&Value| r["verb"] == "talk.wake.take" && r["actor"]["id"] == h.carrier.id;
    let takes: Vec<Value> = h
        .receipts()
        .iter()
        .filter(carrier)
        .map(|r| r["receipt"].clone())
        .collect();
    let won: Vec<Value> = h
        .events("won")
        .iter()
        .map(|w| w["receipt"].clone())
        .collect();
    assert_eq!(
        takes, won,
        "every take of the vault is one of the journal's"
    );
    assert_eq!(h.room(&h.q), other);
}

/// The Owner's limits: no second turn beside the first, none inside the gap or above the cap, and an end for a tree
/// that ignores TERM, by his pause and by the deadline.
#[test]
fn limits_and_deadline() {
    let h = House::new();
    h.limits(20, 1, 60);
    h.control("resumed");
    let nonce = plan(&h, "hold");
    h.timer(1, &[]);
    let clock = Clock::start(&h, &profile(&h, "profile", json!({})));
    h.wait_for_trace("the harness", "start", 0);
    h.timer(1, &[]);
    let refused = |rule: &str| {
        wait_for(rule, || {
            h.events("refused").into_iter().find(|e| e["rule"] == rule)
        })
    };
    refused("busy");
    fs::write(h.file("finish"), "").unwrap();
    ran(&h, 1, TIMER, &nonce);
    let admitted = h.events("start")[0]["elapsed_ms"].as_u64().unwrap();
    assert_eq!(refused("gap")["eligible_ms"], admitted + 20_000);
    h.limits(1, 1, 60);
    assert_eq!(refused("cap")["bound"], 1);
    // The clock is paused while a round is set up: it can take no timer that is left over and start no turn under the
    // last limits. Round 2 ends with the pause that round 3 is set up in.
    h.control("paused");
    // Round 3's deadline counts from the clock's own start: a loaded machine has 18 s to bring the harness up.
    for (n, by_pause, deadline) in [(2, true, 60), (3, false, 20)] {
        plan(&h, "tree");
        h.limits(1, 10, deadline);
        h.timer(1, &[]);
        h.control("resumed");
        let tree = h.wait_for_trace("the tree", "detached", n - 2);
        let pid = tree["pid"].as_str().unwrap();
        let procfs = Path::new("/proc");
        let alive = || {
            if procfs.is_dir() {
                procfs.join(pid).exists()
            } else {
                Command::new("kill")
                    .args(["-0", pid])
                    .output()
                    .expect("check the tree with kill -0")
                    .status
                    .success()
            }
        };
        assert!(alive());
        let start = h.events("start")[n - 1]["elapsed_ms"].as_u64().unwrap();
        let asked = Instant::now();
        if by_pause {
            h.control("paused");
        }
        let told = wait_for("TERM for both", || {
            h.trace("term").into_iter().nth(2 * n - 3)
        });
        wait_for("the tree's end", || (!alive()).then_some(()));
        if by_pause {
            assert!((2..5).contains(&asked.elapsed().as_secs()));
        } else {
            let after = told["at"].as_u64().unwrap() - start;
            assert!(
                (17_900..20_000).contains(&after),
                "told {after} ms after the start"
            );
        }
        let end = h.taken_end(n);
        assert_eq!(
            end["outcome"],
            if by_pause { "stopped" } else { "deadline" }
        );
        assert!(end["turn"].is_null());
    }
    clock.stop("-TERM");
}

/// The turns of the room that were opened for this session.
fn opened(h: &House, session: &str) -> Vec<Value> {
    let all = h.room(&h.p)["turns"].take();
    all.as_array()
        .unwrap()
        .iter()
        .filter(|t| {
            t["messages"][0]["text"]
                .as_str()
                .is_some_and(|x| x.contains(&format!("session: {session}")))
        })
        .cloned()
        .collect()
}

/// A clock that was killed in a turn: the next one ends the attempt as unknown, and the next turn closes the opening
/// the dead one left.
#[test]
fn sigkill_restart_closes_stale_opening() {
    let h = House::new();
    let path = profile(&h, "profile", json!({}));
    h.limits(1, 10, 60);
    h.control("resumed");
    plan(&h, "hold");
    h.timer(1, &[]);
    let clock = Clock::start(&h, &path);
    let start = h.wait_for_trace("the harness", "start", 0);
    let session = start["session"].as_str().unwrap();
    assert_eq!(opened(&h, session)[0]["end"], "Incomplete");
    clock.kill();
    let harness = Path::new("/proc").join(start["pid"].as_str().unwrap());
    wait_for("the harness's end", || (!harness.exists()).then_some(()));
    let nonce = plan(&h, "normal");
    // The dead turn's own guard may hold the slot a moment longer.
    let clock = wait_for("a clock", || {
        let clock = Clock::start(&h, &path);
        sleep(Duration::from_millis(300));
        h.events("end")
            .iter()
            .any(|e| e["outcome"] != "no-take")
            .then_some(clock)
    });
    let first = h.taken_end(1);
    assert_eq!(
        (&first["outcome"], &first["session"]),
        (&json!("unknown"), &json!(session))
    );
    h.timer(1, &[]);
    let end = h.taken_end(2);
    assert_eq!(end["outcome"], "complete");
    clock.stop("-TERM");
    let [stale] = opened(&h, session).try_into().unwrap();
    assert_eq!(stale["end"], "Complete");
    assert!(
        stale["messages"]
            .to_string()
            .contains("ENDED WITHOUT AN END:")
    );
    let [last] = opened(&h, end["session"].as_str().unwrap())
        .try_into()
        .unwrap();
    assert!(last["turn"] == end["turn"] && last["messages"].to_string().contains(&nonce));
}

/// Without the record of how a seat was made no clock arms, and an armed one takes nothing.
#[test]
fn missing_provisioning_record_blocks_admission_and_take() {
    let h = House::new();
    let path = profile(&h, "profile", json!({}));
    h.limits(1, 10, 60);
    h.control("resumed");
    let record = h.file("carrier-P.made");
    let saved = fs::read(&record).unwrap();
    fs::remove_file(&record).unwrap();
    assert_eq!(
        h.clock_refuses(&path),
        (Some(2), "clock.invalid_profile\n".into())
    );
    fs::write(&record, saved).unwrap();
    let clock = Clock::start(&h, &path);
    h.next_look();
    fs::remove_file(&record).unwrap();
    h.timer(1, &[]);
    quiet(&h, 0);
    clock.stop("-TERM");
}

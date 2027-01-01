//! A wake delivered to a native host (`clock::main_with_native`): what a delivery says and may do, whose grants and
//! files keep the clock from arming, and that a take is never delivered twice or after the Owner's no.

use host_node::clock::native::{Delivery, NativeHost, Outcome};
use host_node::clock::{ClockError, main, main_with_native, read_profile};
use proofs_host::between::Between;
use proofs_host::native::{House, delivered, in_a_house, protected};
use proofs_host::program::{PATIENCE, Seat, wait_for, with};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

// An idle clock polls every four seconds.
const A_BEAT: Duration = Duration::from_millis(4_300);
const FREE: [&str; 5] = [
    "memory.read",
    "memory.write",
    "talk.read.room",
    "talk.turn.post",
    "notes.create",
];

fn profile(h: &House, seats: &Path) -> PathBuf {
    let dir = h.file("native");
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    let of = with(&h.profile(), json!({"seats": seats}));
    let pick = |names: &[&str]| -> Value {
        names
            .iter()
            .map(|n| (n.to_string(), of[*n].clone()))
            .collect()
    };
    let ticket = with(
        &pick(&["vault", "place", "room", "lead", "carrier"]),
        json!({"role": "native", "entries": ["run", "plan"]}),
    );
    protected(&dir.join("ticket"), &ticket.to_string());
    let definition = json!({"person": of["lead"], "definition": h.q.room, "version": 1, "digest": "a".repeat(64)});
    protected(
        &dir.join("resident"),
        &with(&pick(&["vault", "place"]), definition).to_string(),
    );
    let entry = |name: &str, when: &str| json!({"name": name, "when": when, "args": ["--model", format!("model-{name}")]});
    let native = json!({"entries": [entry("run", "fast"), entry("plan", "careful")], "native": {"ticket": dir.join("ticket"), "resident": dir.join("resident")}});
    let path = dir.join("profile");
    protected(&path, &with(&of, native).to_string());
    path
}

fn holds_only(h: &House, seat: &Seat, powers: &[&str]) {
    let shown = h.vault.owner("grant.show", Value::Null);
    for pair in shown["grants"].as_array().unwrap() {
        if pair[1] == "Standing" && pair[0]["holder"] == seat.holder() {
            h.vault.take_back(pair[0]["id"].as_str().unwrap());
        }
    }
    if !powers.is_empty() {
        h.vault.give(seat.holder(), powers);
    }
}

fn armed(test: &str) -> Option<House> {
    let h = in_a_house(module_path!(), test, &[])?;
    holds_only(&h, &h.p.lead, &FREE);
    h.limits(1, 20, 60);
    h.control("resumed");
    Some(h)
}

struct Until<'a>(&'a AtomicBool);

impl Drop for Until<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

fn deliver(path: &Path, turn: impl FnOnce(&Delivery) -> Outcome) -> Delivery {
    delivered(path, |d| (turn(&d), d))
}

fn no_delivery(profile: &Path, body: impl FnOnce()) {
    let stop = Arc::new(AtomicBool::new(false));
    let mut calls = 0;
    thread::scope(|scope| {
        let clock = scope.spawn(|| {
            let mut host = |_: Delivery| {
                calls += 1;
                Outcome::Success
            };
            main_with_native(
                &[profile.to_str().unwrap()],
                Some(NativeHost::with_stop(&mut host, stop.clone())),
            )
        });
        let until = Until(&stop);
        body();
        drop(until);
        assert_eq!(clock.join().unwrap(), ExitCode::SUCCESS);
    });
    assert_eq!(calls, 0);
}

fn does_not_arm(profile: &Path) {
    let mut host = |_: Delivery| panic!("nothing is delivered");
    let code = main_with_native(
        &[profile.to_str().unwrap()],
        Some(NativeHost::new(&mut host)),
    );
    assert_eq!(code, ExitCode::from(2));
}

#[test]
fn native_wake() {
    let Some(h) = armed("native_wake") else {
        return;
    };
    let path = profile(&h, &h.vault.seats);
    let began = Instant::now();
    no_delivery(&path, || h.next_look());
    assert!(began.elapsed() < PATIENCE);
    assert!(h.events("intent").is_empty());

    let not_listed = |name: &str| {
        Some(format!(
            "Wake entry {name} is not on your list; running \"run\"."
        ))
    };
    let cases = [
        (&["wake-entry:plan"][..], Some("plan"), "plan", None, None),
        (&[], None, "run", None, None),
        (
            &["wake-entry:plam"],
            Some("plam"),
            "run",
            Some("entry-not-listed"),
            not_listed("\"plam\""),
        ),
        (
            &["wake-entry:-bad"],
            Some(""),
            "run",
            Some("invalid-entry"),
            not_listed("<invalid>"),
        ),
    ];
    for (n, (tags, requested, entry, reason, notice)) in cases.into_iter().enumerate() {
        h.timer(1, tags);
        let mut kept = None;
        let got = deliver(&path, |d| {
            assert!(d.permission.is_live() && d.permission.remaining() <= d.deadline);
            assert_eq!(
                h.events("start").len(),
                n + 1,
                "the start is on disk before the host runs"
            );
            let turn = h.post(
                Some(&h.p.lead),
                &h.p,
                "talk.turn.post",
                "worked",
                "Complete",
            );
            kept = Some(turn.clone());
            if n == 0 {
                Outcome::Complete { turn }
            } else {
                Outcome::Failed { code: Some(7) }
            }
        });
        assert_eq!(
            (got.requested.as_deref(), &*got.entry, got.model),
            (requested, entry, format!("model-{entry}"))
        );
        assert_eq!(
            (got.default_reason.as_deref(), got.default_notice),
            (reason, notice)
        );
        assert_eq!(
            (got.takes, &*got.task, got.deadline),
            (
                n as u64 + 1,
                "the wake the lead set: check the ledger",
                Duration::from_secs(60)
            )
        );
        assert_eq!(
            got.when_lines,
            ["Wake entry run: fast", "Wake entry plan: careful"]
        );
        assert!(got.permission.revoked() && !got.permission.is_live());
        let end = h.taken_end(n + 1);
        let (outcome, turn) = if n == 0 {
            ("complete", json!(kept))
        } else {
            ("failed", Value::Null)
        };
        assert_eq!((&end["outcome"], &end["turn"]), (&json!(outcome), &turn));
    }
    h.limits(1, 4, 60);
    h.post(None, &h.p, "talk.turn.post", "go on", "Complete");
    no_delivery(&path, || {
        drop(wait_for("the cap", || {
            h.events("refused").into_iter().find(|e| e["rule"] == "cap")
        }))
    });
    h.limits(1, 20, 60);
    let got = deliver(&path, |d| {
        h.control("paused");
        h.control("resumed");
        wait_for("the permission's end", || {
            d.permission.revoked().then_some(())
        });
        Outcome::Stopped
    });
    assert_eq!(got.task, "an answer in the room");
    assert!(got.carried_holds[0].starts_with("Carrying held: cap ("));
    h.timer(1, &[]);
    let got = deliver(&path, |_| Outcome::Complete {
        turn: h.post(
            Some(&h.p.lead),
            &h.p,
            "talk.turn.post",
            "cleared",
            "Complete",
        ),
    });
    assert_eq!(got.carried_holds.len(), 1);
    h.timer(1, &[]);
    assert!(
        deliver(&path, |_| Outcome::Success)
            .carried_holds
            .is_empty()
    );
}

#[test]
fn preflight_and_contract_refusals() {
    let Some(h) = in_a_house(module_path!(), "preflight_and_contract_refusals", &[]) else {
        return;
    };
    h.limits(1, 20, 60);
    h.control("resumed");
    h.timer(1, &[]);
    let path = profile(&h, &h.vault.seats);
    let good: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let ticket = fs::read_to_string(h.file("native/ticket")).unwrap();
    read_profile(&path).unwrap();
    assert_eq!(
        main(&[path.to_str().unwrap()]),
        ExitCode::from(2),
        "the installed clock runs no native profile"
    );
    assert_eq!(
        main_with_native(&[path.to_str().unwrap()], None),
        ExitCode::from(2)
    );

    let at = |name: &str| h.file("native").join(name);
    fs::write(at("open"), &ticket).unwrap();
    fs::set_permissions(at("open"), fs::Permissions::from_mode(0o620)).unwrap();
    std::os::unix::fs::symlink(at("ticket"), at("link")).unwrap();
    protected(&at("first"), &ticket);
    fs::hard_link(at("first"), at("second")).unwrap();
    protected(&h.file("NEW/ticket"), &ticket);
    protected(
        &at("twice"),
        &ticket.replacen('{', "{\"role\":\"native\",", 1),
    );
    protected(
        &at("order"),
        &ticket.replace("\"run\",\"plan\"", "\"plan\",\"run\""),
    );
    let tickets = [
        "open",
        "link",
        "first",
        "../NEW/ticket",
        "../native/ticket",
        "resident",
        "twice",
        "order",
    ];
    let altered =
        tickets.map(|name| json!({"native": {"ticket": at(name), "resident": at("resident")}}));
    for change in altered.into_iter().chain([
        json!({"native": null}),
        json!({"entries": null}),
        json!({"lead_key": good["carrier_key"], "carrier_key": good["lead_key"]}),
    ]) {
        protected(&at("bad"), &with(&good, change.clone()).to_string());
        assert_eq!(
            read_profile(&at("bad")),
            Err(ClockError::InvalidProfile),
            "{change}"
        );
    }

    // Grants: a role for the lead or the carrier, or a reach beyond the place.
    let (lead, carrier) = (&h.p.lead, &h.carrier);
    does_not_arm(&path);
    holds_only(&h, lead, &FREE);
    let give = |who: &Seat, role: Value, powers: Value, reach: Value| {
        let give = json!({"holder": who.holder(), "role": role, "powers": powers, "reach": reach, "kind": "Ordinary", "line_maxima": {}, "widens": null});
        h.vault.owner_act(&Value::Null, "grant.give", give);
    };
    give(lead, Value::Null, json!(["memory.read"]), json!("Vault"));
    does_not_arm(&path);
    holds_only(&h, lead, &FREE);
    for reach in [json!({"At": h.p.place}), json!("Vault")] {
        give(carrier, json!("member"), json!([]), reach);
        does_not_arm(&path);
        holds_only(&h, carrier, &["talk.wake.read", "talk.wake.take"]);
    }
    assert_eq!(h.wake()["takes"], 0);

    // A ticket changed under an armed clock: it stays, and takes nothing.
    h.control("paused");
    no_delivery(&path, || {
        h.next_look();
        protected(&at("ticket"), &format!("{ticket}\n"));
        h.control("resumed");
        thread::sleep(A_BEAT);
    });
    assert_eq!(
        (h.wake()["takes"].as_u64(), h.events("intent").len()),
        (Some(0), 0)
    );
}

#[test]
fn a_leads_ticket_names_what_its_turns_run_on() {
    let name = "a_leads_ticket_names_what_its_turns_run_on";
    let Some(h) = in_a_house(module_path!(), name, &[]) else {
        return;
    };
    let path = profile(&h, &h.vault.seats);
    let at = |name: &str| h.file("native").join(name);
    let ticket: Value = serde_json::from_slice(&fs::read(at("ticket")).unwrap()).unwrap();
    let lead = json!({
        "scope": at("scope"), "role": "lead", "difficulty": "Hard", "need": "source",
        "effort": null, "orders": {}, "state": at("orders"),
    });
    let taken = |of_ticket: Value, of_lead: &Value| {
        protected(&at("lead"), &with(&lead, of_lead.clone()).to_string());
        let ticket = with(&ticket, json!({"turns": at("lead")}));
        protected(&at("ticket"), &with(&ticket, of_ticket).to_string());
        read_profile(&path).is_ok()
    };
    for bad in [
        json!({"role": " "}),
        json!({"need": ""}),
        json!({"difficulty": "Any"}),
        json!({"scope": "scope"}),
        json!({"state": "orders"}),
        json!({"task": h.p.room}),
    ] {
        assert!(!taken(json!({}), &bad), "{bad}");
    }
    assert!(!taken(json!({"order": at("resident")}), &json!({})));
    assert!(taken(json!({}), &json!({})));
    fs::set_permissions(at("lead"), fs::Permissions::from_mode(0o620)).unwrap();
    assert_eq!(read_profile(&path), Err(ClockError::InvalidProfile));
}

#[derive(Clone, Copy, Debug)]
enum Interruption {
    ChangeEntry,
    LoseReply,
    Pause,
    Revoke,
}

fn interrupted(h: &House, at_take: Interruption, check: impl FnOnce()) {
    // Change the entry before the first take lands. Every other interruption
    // comes after it lands, while the clock is still waiting for its answer.
    let (first, request) = mpsc::channel();
    let once = Mutex::new(Some(first));
    let interrupt = move |call: &Value| {
        if call["verb"] == "talk.wake.take"
            && let Some(first) = once.lock().unwrap().take()
        {
            let (resume, wait) = mpsc::channel();
            first.send((call.clone(), resume)).unwrap();
            wait.recv_timeout(PATIENCE).unwrap();
            return matches!(at_take, Interruption::LoseReply);
        }
        false
    };
    let real = &h.vault.seats;
    let relay = match at_take {
        Interruption::ChangeEntry => Between::stopping(real, interrupt),
        _ => Between::losing(real, move |call, _| interrupt(call)),
    };
    no_delivery(&profile(h, &relay.door), || {
        let (call, resume) = request.recv_timeout(PATIENCE).unwrap();
        match at_take {
            Interruption::ChangeEntry => {
                assert_eq!(call["args"]["expect_entry"], "first");
                h.timer(1, &["wake-entry:second"]);
            }
            Interruption::Pause => {
                h.control("paused");
                h.control("resumed");
            }
            Interruption::Revoke => holds_only(h, &h.p.lead, &[]),
            Interruption::LoseReply => {}
        }
        resume.send(()).unwrap();
        check();
    });
}

#[test]
fn between_the_take_and_the_host() {
    let Some(h) = armed("between_the_take_and_the_host") else {
        return;
    };
    let ended = |n: usize, outcome: &str| {
        assert_eq!(h.end(n)["outcome"], outcome);
        assert!(h.events("start").is_empty());
    };
    h.timer(1, &["wake-entry:first"]);
    interrupted(&h, Interruption::ChangeEntry, || ended(1, "no-take"));
    assert_eq!(
        (&h.wake()["takes"], &h.wake()["entry"]),
        (&json!(0), &json!("second"))
    );

    let unsure = |resolved: bool| {
        wait_for("the doubt", || {
            h.events("uncertain")
                .into_iter()
                .find(|e| e["resolved"] == resolved)
        })
    };
    interrupted(&h, Interruption::LoseReply, || drop(unsure(false)));
    assert_eq!(
        (h.wake()["takes"].as_u64(), h.events("won").len()),
        (Some(1), 0)
    );
    no_delivery(&profile(&h, &h.vault.seats), || {
        assert_eq!(unsure(true)["observed_takes"], 1)
    });

    for (attempt, event) in [(2, Interruption::Pause), (3, Interruption::Revoke)] {
        h.timer(1, &[]);
        interrupted(&h, event, || ended(attempt, "stopped-before-run"));
    }
    let path = profile(&h, &h.vault.seats);
    does_not_arm(&path);
    holds_only(&h, &h.p.lead, &FREE);
    no_delivery(&path, || h.next_look());
    assert_eq!(h.wake()["takes"], 3);
    h.timer(1, &[]);
    assert_eq!(deliver(&path, |_| Outcome::Success).takes, 4);
}

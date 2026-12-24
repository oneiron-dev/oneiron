//! A wake delivered to a native host (`clock::main_with_native`): what a delivery says and may do, whose grants and
//! files keep the clock from arming, and that a take is never delivered twice or after the Owner's no.

use host_node::clock::native::{Delivery, NativeHost, Outcome};
use host_node::clock::{ClockError, main, main_with_native, read_profile};
use proofs_host::native::{House, in_a_house, protected};
use proofs_host::program::{PATIENCE, wait_for, with};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::thread;
use std::time::{Duration, Instant};

const A_BEAT: Duration = Duration::from_millis(4_300);
const FREE: [&str; 5] = [
    "memory.read",
    "memory.write",
    "talk.read.room",
    "talk.turn.post",
    "notes.create",
];

/// The files a native host runs by, in a folder of their own; `seats` is the door the clock uses.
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

/// The Owner takes back what a person holds here, and gives these powers instead.
fn holds_only(h: &House, person: &Value, powers: &[&str]) {
    let shown = h.vault.owner("grant.show", Value::Null);
    for pair in shown["grants"].as_array().unwrap() {
        if pair[1] == "Standing" && &pair[0]["holder"]["id"] == person {
            h.vault.take_back(pair[0]["id"].as_str().unwrap());
        }
    }
    if !powers.is_empty() {
        h.vault
            .give(json!({"kind": "Person", "id": person}), powers);
    }
}

fn armed(module: &str, test: &str) -> Option<House> {
    let h = in_a_house(module, test, &[])?;
    holds_only(&h, &h.p.lead.id, &FREE);
    h.limits(1, 20, 60);
    h.control("resumed");
    Some(h)
}

/// Sets the flag when it goes, also when a check failed: whoever runs until then ends.
struct Until<'a>(&'a AtomicBool);

impl Drop for Until<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// Runs the clock until it delivered once.
fn deliver(profile: &Path, on: impl FnMut(&Delivery) -> Outcome) -> Delivery {
    deliver_within(profile, PATIENCE, on)
}

/// The same, but a clock that delivered nothing within `patience` is stopped: one that gave up the wake it took looks on
/// for ever. Once a wake came it is left alone: this stop ends the wake's permission too, and would hide a clock that
/// does not.
fn deliver_within(
    profile: &Path,
    patience: Duration,
    mut on: impl FnMut(&Delivery) -> Outcome,
) -> Delivery {
    let stop = Arc::new(AtomicBool::new(false));
    let mut got = vec![];
    let code = thread::scope(|scope| {
        let (woken, no_wake) = channel::<()>();
        let ends = stop.clone();
        scope.spawn(move || {
            if no_wake.recv_timeout(patience) == Err(RecvTimeoutError::Timeout) {
                ends.store(true, Ordering::Release);
            }
        });
        let mut host = |d: Delivery| {
            let _ = woken.send(());
            let outcome = on(&d);
            stop.store(true, Ordering::Release);
            got.push(d);
            outcome
        };
        main_with_native(
            &[profile.to_str().unwrap()],
            Some(NativeHost::with_stop(&mut host, stop.clone())),
        )
    });
    assert_eq!(
        (code, got.len()),
        (ExitCode::SUCCESS, 1),
        "one wake is delivered within {patience:?}"
    );
    got.pop().unwrap()
}

/// Runs the clock while `body` runs: nothing may be delivered in that time.
fn no_delivery(profile: &Path, body: impl FnOnce()) {
    let (stop, calls) = (Arc::new(AtomicBool::new(false)), AtomicUsize::new(0));
    thread::scope(|scope| {
        let clock = scope.spawn(|| {
            let mut host = |_: Delivery| {
                calls.fetch_add(1, Ordering::AcqRel);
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
    assert_eq!(calls.into_inner(), 0);
}

fn does_not_arm(profile: &Path) {
    let mut host = |_: Delivery| panic!("nothing is delivered");
    let code = main_with_native(
        &[profile.to_str().unwrap()],
        Some(NativeHost::new(&mut host)),
    );
    assert_eq!(code, ExitCode::from(2));
}

/// How the `n`-th attempt that took a wake ended. One whose second ran out before its take took none and is told
/// again.
fn taken_end(h: &House, n: usize) -> Value {
    wait_for("the end of an attempt that took a wake", || {
        let mut ends = h.events("end");
        ends.retain(|e| e["outcome"] != "no-take");
        ends.into_iter().nth(n - 1)
    })
}

/// The entry the wake names is delivered, or the first one with a notice why; the permission ends with the callback,
/// and at once when the Owner pauses.
#[test]
fn native_wake() {
    let Some(h) = armed(module_path!(), "native_wake") else {
        return;
    };
    let path = profile(&h, &h.vault.seats);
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
        let end = taken_end(&h, n + 1);
        let (outcome, turn) = if n == 0 {
            ("complete", json!(kept))
        } else {
            ("failed", Value::Null)
        };
        assert_eq!((&end["outcome"], &end["turn"]), (&json!(outcome), &turn));
    }
    // The cap holds the next one back, and the delivery after it says so.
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

/// A clock that has nothing to deliver is stopped when the patience is over, and the failure says what it got.
#[test]
fn a_delivery_that_never_comes_fails_within_its_patience() {
    let name = "a_delivery_that_never_comes_fails_within_its_patience";
    let Some(h) = armed(module_path!(), name) else {
        return;
    };
    let path = profile(&h, &h.vault.seats);
    let began = Instant::now();
    let failed = catch_unwind(AssertUnwindSafe(|| {
        deliver_within(&path, A_BEAT, |_| panic!("no wake is due"))
    }));
    let took = began.elapsed();
    let why = failed.expect_err("nothing is delivered");
    let why = why.downcast_ref::<String>().expect("what it got");
    let got = format!("{:?}", (ExitCode::SUCCESS, 0));
    assert!(why.contains(&got) && took < PATIENCE, "{took:?}: {why}");
}

/// Whose files are not protected, or whose grants reach further than this place, gets no clock.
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
    let mut bad: Vec<Value> = tickets
        .iter()
        .map(|name| json!({"native": {"ticket": at(name), "resident": at("resident")}}))
        .collect();
    bad.push(json!({"native": null}));
    bad.push(json!({"entries": null}));
    bad.push(json!({"lead_key": good["carrier_key"], "carrier_key": good["lead_key"]}));
    for change in bad {
        protected(&at("bad"), &with(&good, change.clone()).to_string());
        assert_eq!(
            read_profile(&at("bad")),
            Err(ClockError::InvalidProfile),
            "{change}"
        );
    }

    // Grants: a role for the lead or the carrier, or a reach beyond the place.
    let (lead, carrier) = (&h.p.lead.id, &h.carrier.id);
    does_not_arm(&path);
    holds_only(&h, lead, &FREE);
    let give = |who: &Value, role: Value, powers: Value, reach: Value| {
        let give = json!({"holder": {"kind": "Person", "id": who}, "role": role, "powers": powers, "reach": reach, "kind": "Ordinary", "line_maxima": {}, "widens": null});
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

/// What a lead's turns run on is one more protected file of the lead's own ticket: it says all of it, and a ticket that
/// names one names no builder's order beside it.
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

/// Runs `body` with a door that carries every line to the seats' door. `on_take(false, request)` is told before the
/// first take, `on_take(true, reply)` after it, and says whether the clock gets the reply.
fn through_a_relay(
    h: &House,
    on_take: &(dyn Fn(bool, &Value) -> bool + Sync),
    body: impl FnOnce(&Path),
) {
    let at = h.file("relay");
    let _ = fs::remove_file(&at);
    let door = UnixListener::bind(&at).unwrap();
    door.set_nonblocking(true).unwrap();
    let (stop, taken) = (AtomicBool::new(false), AtomicBool::new(false));
    let carry = |client: UnixStream| -> std::io::Result<()> {
        client.set_nonblocking(false)?;
        client.set_read_timeout(Some(PATIENCE))?;
        let mut line = String::new();
        BufReader::new(&client).read_line(&mut line)?;
        let request: Value = serde_json::from_str(&line)?;
        let first =
            request["params"]["verb"] == "talk.wake.take" && !taken.swap(true, Ordering::AcqRel);
        if first {
            on_take(false, &request["params"]);
        }
        let mut vault = UnixStream::connect(&h.vault.seats)?;
        vault.write_all(line.as_bytes())?;
        line.clear();
        BufReader::new(vault).read_line(&mut line)?;
        if !first || on_take(true, &serde_json::from_str(&line)?) {
            (&client).write_all(line.as_bytes())?;
        }
        Ok(())
    };
    thread::scope(|scope| {
        scope.spawn(|| {
            while !stop.load(Ordering::Acquire) {
                match door.accept() {
                    Ok((client, _)) => drop(scope.spawn(|| carry(client))),
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => panic!("{e}"),
                }
            }
        });
        let _until = Until(&stop);
        body(&at);
    });
}

/// What happens between the clock's look and its host: another wish of the lead, a lost reply, the Owner's pause, and
/// his withdrawal. The host runs in none of them, and a spent take is not made up for.
#[test]
fn between_the_take_and_the_host() {
    let Some(h) = armed(module_path!(), "between_the_take_and_the_host") else {
        return;
    };
    let ended = |n: usize, outcome: &str| {
        assert_eq!(h.end(n)["outcome"], outcome);
        assert!(h.events("start").is_empty());
    };
    h.timer(1, &["wake-entry:first"]);
    let changed = |after: bool, seen: &Value| {
        if !after {
            assert_eq!(seen["args"]["expect_entry"], "first");
            h.timer(1, &["wake-entry:second"]);
        }
        true
    };
    through_a_relay(&h, &changed, |door| {
        no_delivery(&profile(&h, door), || ended(1, "no-take"))
    });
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
    through_a_relay(&h, &|after, _| !after, |door| {
        no_delivery(&profile(&h, door), || drop(unsure(false)))
    });
    assert_eq!(
        (h.wake()["takes"].as_u64(), h.events("won").len()),
        (Some(1), 0)
    );
    no_delivery(&profile(&h, &h.vault.seats), || {
        assert_eq!(unsure(true)["observed_takes"], 1)
    });

    h.timer(1, &[]);
    let paused = |after: bool, _: &Value| {
        if after {
            for word in ["paused", "resumed"] {
                h.control(word);
            }
        }
        true
    };
    through_a_relay(&h, &paused, |door| {
        no_delivery(&profile(&h, door), || ended(2, "stopped-before-run"))
    });
    h.timer(1, &[]);
    let withdrawn = |after: bool, _: &Value| {
        if after {
            holds_only(&h, &h.p.lead.id, &[]);
        }
        true
    };
    through_a_relay(&h, &withdrawn, |door| {
        no_delivery(&profile(&h, door), || ended(3, "stopped-before-run"))
    });
    let path = profile(&h, &h.vault.seats);
    does_not_arm(&path);
    holds_only(&h, &h.p.lead.id, &FREE);
    no_delivery(&path, || h.next_look());
    assert_eq!(h.wake()["takes"], 3);
    h.timer(1, &[]);
    assert_eq!(deliver(&path, |_| Outcome::Success).takes, 4);
}

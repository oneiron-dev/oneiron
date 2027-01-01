//! Stock installs through the linked program and the Gate, including the owner's signed receipts.
use core_base::hex;
use core_base::register::Name;
use core_pack_api::decls::schedule::When;
use core_pack_api::{Declaration, Pin, Version};
use pack_talk::kept_forms::turn_row_key;
use proofs_host::Service;
use proofs_host::program::{Home, read, said, text, wait_for};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// The stock packs in install order, as linked before `rest_of_the_tree`.
const STOCK_PACKS: &[&str] = &[
    "talk",
    "notes",
    "recall",
    "consolidate",
    "model",
    "wire_chat",
    "extract",
    "agentdef",
    "loop",
    "tasks",
    "program",
    "codemode",
    "board",
    "lens",
    "artifacts",
    "wire_responses",
    "wire_messages",
    "library",
    "budget",
    "gpu",
    "linux-scope",
    "dispatch",
    "seatattach",
    "fold",
    "themes",
    "room",
];

const NAMED_VERBS: &[&str] = &["lens.render", "gpu.box.quote"];

/// Every periodic job (`When::Every` or `When::Setting`) declared by the stock packs.
const PERIODIC_STOCK_JOBS: &[&str] = &[
    "notes.age",
    "notes.tombstone.review",
    "consolidate.upkeep",
    "model.here.report",
    "gpu.loop.place",
    "gpu.loop.serve",
    "gpu.machine.observe",
    "gpu.box.retire.pass",
    "gpu.pool.watch",
    "gpu.cache.maintain",
    "fold.idle.rebuild",
];

const INSTALL: [&str; 2] = ["install", "--stock"];

fn missing(home: &Home) -> Value {
    home.ask("status", json!({}))["result"]["stock_packs_not_in_force"].take()
}

fn stock(home: &Home, active: bool) {
    let verbs = home.owner("pack.list_verbs", Value::Null);
    let verbs = verbs.as_array().unwrap();
    for &name in NAMED_VERBS {
        assert_eq!(verbs.iter().any(|v| v["name"] == name), active, "{name}");
    }
    for &pack in STOCK_PACKS {
        assert_eq!(verbs.iter().any(|v| v["owner"] == pack), active, "{pack}");
    }
    for pack in ["timers", "documents", "skills", "storage"] {
        assert!(!verbs.iter().any(|v| v["owner"] == pack), "{pack}");
    }
    let absent = if active {
        json!([])
    } else {
        json!(STOCK_PACKS)
    };
    assert_eq!(missing(home), absent);
}

fn installs(home: &Home) -> usize {
    let owner = json!({"kind":"Person","id":home.first_person()});
    let applied = home
        .receipts()
        .into_iter()
        .filter(|r| r["verb"] == "pack.install" && r["end"] == "Applied");
    applied.inspect(|r| assert_eq!(r["actor"], owner)).count()
}

fn declarations(home: &Home) -> Vec<Declaration> {
    let packs = home.ask("linked", json!({}))["result"]["packs"].take();
    packs
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            let raw = hex::decode_vec_any_case(text(&p["declaration_raw"])).unwrap();
            Declaration::decode(&raw).unwrap()
        })
        .collect()
}

#[test]
fn a_vault_made_by_a_persons_word_lists_a_verb_of_every_stock_pack() {
    let (home, made) = Home::of_a_making(&["--stock"]);
    assert!(
        made.starts_with("made vault ") && made.lines().count() == 1,
        "{made}"
    );
    let linked = declarations(&home);
    let names: Vec<_> = linked.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(&names[..STOCK_PACKS.len()], STOCK_PACKS);
    assert_eq!(names[STOCK_PACKS.len()], "documents");
    stock(&home, true);
    assert_eq!(installs(&home), STOCK_PACKS.len());
    assert_eq!(
        home.owner("setting.read", json!("lens.live.filler"))["value"],
        json!({"Text":""})
    );
    // On macOS host init registers a real launchd service.
    #[cfg(not(target_os = "macos"))]
    stock(&Home::of_host_init(&[]), true);
}

fn check_pins(home: &Home, fold: &Pin) {
    let packs = home.owner("pack.list_catalogue", Value::Null)["packs"].take();
    let packs = packs.as_array().unwrap();
    for &pack in STOCK_PACKS {
        let item = packs.iter().find(|p| p["name"] == pack).unwrap();
        assert_eq!(item["state"], "Active", "{pack}");
        let pin: Pin = read(&item["pin_in_force"]);
        if pack == "fold" {
            assert_eq!(&pin, fold);
        }
    }
}

#[test]
fn the_one_word_brings_the_stock_packs_to_a_bare_vault_once_and_leaves_another_version_named() {
    let home = Home::of_its_own(&[]);
    stock(&home, false);
    let seat = home.seat("member-seat");
    home.member(&seat);
    let refused = home.run_as(&seat, INSTALL);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let refusal = String::from_utf8(refused.stdout).unwrap();
    assert_eq!(refusal.lines().count(), STOCK_PACKS.len());
    for (line, pack) in refusal.lines().zip(STOCK_PACKS) {
        assert!(line.starts_with(&format!("{pack}: refused (")), "{line}");
    }
    assert_eq!(installs(&home), 0);
    stock(&home, false);
    let old = Home::of_its_own(&[]);
    let fold = Declaration::new(Name::new("fold"), Version::new(0, 0, 1));
    let raw = hex::encode(&fold.encode());
    let installed = said(old.run(["call", "pack.install", "--args-raw", &raw]));
    let answer: Value = serde_json::from_str(&installed).unwrap();
    assert_eq!(answer["answer"], "done", "{installed}");
    for (vault, prior) in [(&home, false), (&old, true)] {
        let first = said(vault.run(INSTALL));
        assert_eq!(first.lines().count(), STOCK_PACKS.len(), "{first}");
        for (line, &pack) in first.lines().zip(STOCK_PACKS) {
            if prior && pack == "fold" {
                assert!(line.contains("accept-upgrade fold"), "{line}");
            } else {
                assert_eq!(line, format!("{pack}: installed"));
            }
        }
        if prior {
            check_pins(vault, &fold.pin());
        } else {
            stock(vault, true);
        }
        assert_eq!(installs(vault), STOCK_PACKS.len());
        let repeat = said(vault.run(INSTALL));
        if prior {
            assert_eq!(repeat.lines().count(), 1, "{repeat}");
            assert!(repeat.contains("accept-upgrade fold"), "{repeat}");
            check_pins(vault, &fold.pin());
        } else {
            assert!(repeat.is_empty(), "{repeat}");
        }
        assert_eq!(installs(vault), STOCK_PACKS.len());
    }
}

#[test]
fn status_names_the_stock_packs_not_in_force_then_none() {
    let home = Home::of_its_own(&[]);
    assert_eq!(missing(&home), json!(STOCK_PACKS));
    home.install("notes");
    let rest: Vec<_> = STOCK_PACKS
        .iter()
        .copied()
        .filter(|p| *p != "notes")
        .collect();
    assert_eq!(missing(&home), json!(rest));
    said(home.run(INSTALL));
    assert_eq!(missing(&home), json!([]));
    let status: Value = serde_json::from_str(&said(home.run(["status"]))).unwrap();
    assert_eq!(status["stock_packs_not_in_force"], json!([]));
}

#[test]
fn a_joining_copy_is_made_with_nothing_in_force() {
    // `--joining` and `--stock` together are refused before anything is written.
    let tmp = tempfile::tempdir().expect("tempdir");
    let (data, keys) = (tmp.path().join("data"), tmp.path().join("keys"));
    let bad = proofs_host::output_of(
        std::process::Command::new(proofs_host::program::program())
            .arg("make")
            .arg(&data)
            .arg(&keys)
            .args(["--joining", "--stock"]),
    );
    assert_eq!(bad.status.code(), Some(2), "{bad:?}");
    assert!(!data.exists() && !keys.exists());

    // `make --joining` installs nothing; `status` reports all stock packs missing and unrooted.
    let (mut home, made) = Home::joining_with_output();
    assert!(made.contains("made a copy to join a vault"), "{made}");
    let status = home.ask("status", json!({}))["result"].take();
    assert_eq!(status["rooted"], json!(false), "{status}");

    assert_eq!(missing(&home), json!(STOCK_PACKS));
    assert_eq!(home.run(INSTALL).status.code(), Some(1));
    home.stop();
    for (row, _) in home.machine.stored_rows() {
        for &pack in STOCK_PACKS {
            let catalogue =
                row.table.as_str() == "pack.catalogue" && row.key.starts_with(pack.as_bytes());
            assert!(
                !catalogue && !row.table.as_str().starts_with(&format!("{pack}.")),
                "{row:?}"
            );
        }
    }
}

#[test]
fn a_fresh_stock_vault_runs_its_jobs_turns_and_no_request_leaves() {
    let service = Service::start(vec![]);
    let external = ["api.openai.com", "openrouter.ai", "api.anthropic.com"];
    let hosts = external.map(|h| format!("{h}={}", service.address()));
    let flags: Vec<_> = hosts.iter().flat_map(|h| ["--reach", h.as_str()]).collect();
    let (mut home, _) = Home::of_a_making_with_flags(&["--stock"], &flags);
    let mut jobs = BTreeSet::new();
    for d in declarations(&home) {
        if !STOCK_PACKS.contains(&d.name.as_str()) {
            continue;
        }
        for shape in &d.requests.shapes {
            let host = shape.host.as_str();
            assert!(
                host.starts_with('@') || host == "linux-scope.host" || external.contains(&host),
                "uncaptured {host}"
            );
        }
        for job in &d.jobs {
            if matches!(job.when, When::Every { .. } | When::Setting(_)) {
                jobs.insert(job.name.as_str().to_owned());
            }
        }
    }
    assert_eq!(
        jobs,
        PERIODIC_STOCK_JOBS
            .iter()
            .copied()
            .map(String::from)
            .collect()
    );
    wait_for("every periodic stock job runs", || {
        let receipts = home.receipts();
        jobs.iter()
            .all(|j| {
                receipts
                    .iter()
                    .any(|r| r["end"] == "Applied" && r["verb"] == j.as_str())
            })
            .then_some(())
    });
    assert_eq!(home.owner("checkin.open_asks", Value::Null), json!([]));
    home.stop();
    assert!(service.seen().is_empty(), "{:?}", service.seen());
    for (row, _) in home.machine.stored_rows() {
        assert!(!row.table.as_str().starts_with("gate.intent"), "{row:?}");
    }
}

#[test]
fn a_stock_vault_has_room_pack_in_force_and_wakes_addressed_agent() {
    let (home, _) = Home::of_a_making(&["--stock"]);
    stock(&home, true);
    let verbs = home.owner("pack.list_verbs", Value::Null);
    for verb in ["room.who", "room.claim", "room.threads"] {
        assert!(
            verbs.as_array().unwrap().iter().any(|v| v["name"] == verb),
            "{verb}"
        );
    }
    assert_eq!(
        home.owner("setting.read", json!("room.claim_before_speaking"))["value"],
        json!({"Bool":false})
    );
    home.never_ask();
    let ada = home.seat("ada");
    let bo = home.seat("bo");
    for seat in [&ada, &bo] {
        home.member(seat);
    }
    let room = home.room(&[&ada, &bo]);
    let request = |turns: Value| json!({"room":room,"thread":null,"turns":turns});
    assert_eq!(
        home.owner("room.who", request(json!([])))["awaiting"],
        json!([])
    );
    let post = home.post(
        &room,
        "Can you inspect the valve?",
        json!([{"Person":ada.id}]),
    );
    let turn = home.owner("talk.turn.post", post)["turn"].take();
    let row = json!(turn_row_key(read(&room), read(&turn)));
    let who = home.by(&ada, "room.who", request(json!([row])));
    assert_eq!(who["awaiting"], json!([{"turn":turn,"holder":null}]));
    let inbox = |id: &Value| home.owner("dispatch.inbox", json!({"agent":id}))["wakes"].take();
    let wakes = wait_for("addressed agent wake", || {
        let wakes = inbox(&ada.id);
        let addressed = wakes
            .as_array()
            .unwrap()
            .iter()
            .any(|wake| wake["cause"]["kind"] == "memory.turn" && wake["cause"]["row"] == row);
        let heard = home
            .receipts()
            .iter()
            .any(|r| r["verb"] == "room.heard" && r["end"] == "Applied");
        (addressed && heard).then_some(wakes)
    });
    assert_eq!(wakes.as_array().unwrap().len(), 1);
    assert_eq!(inbox(&bo.id), json!([]));
    let reply = home.post(&room, "Valve looks clear.", json!([]));
    assert!(home.by(&ada, "talk.turn.post", reply)["turn"].is_string());
}

//! A vault made on a person's path has the stock packs in force (row
//! `a-vault-is-made-with-the-stock-packs-in-force`): through the built `oneiron` program as a
//! person runs it.

use core_base::hex;
use core_base::register::Name;
use core_pack_api::decls::schedule::When;
use core_pack_api::{Declaration, Pin, Version};
use pack_talk::kept_forms::turn_row_key;
use proofs_host::Service;
use proofs_host::program::{Home, read, said, text, wait_for};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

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

/// Verbs named explicitly by Design's proof list (a).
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

fn listed_verbs(home: &Home) -> (BTreeSet<String>, BTreeSet<String>) {
    let verbs = home.owner("pack.list_verbs", Value::Null);
    let list = verbs.as_array().expect("pack.list_verbs returns an array");
    let mut names = BTreeSet::new();
    let mut owners = BTreeSet::new();
    for entry in list {
        names.insert(text(&entry["name"]).to_string());
        owners.insert(text(&entry["owner"]).to_string());
    }
    (names, owners)
}

fn assert_stock_verbs_present(home: &Home) {
    let (verbs, owners) = listed_verbs(home);
    for &verb in NAMED_VERBS {
        assert!(verbs.contains(verb), "missing verb {verb}");
    }
    for &pack in STOCK_PACKS {
        assert!(
            owners.contains(pack),
            "stock pack {pack} has no verb in pack.list_verbs"
        );
    }
}

fn status_not_in_force(home: &Home) -> Vec<String> {
    let status = home.ask("status", json!({}))["result"].take();
    status["stock_packs_not_in_force"]
        .as_array()
        .expect("status.stock_packs_not_in_force array")
        .iter()
        .map(|v| text(v).to_string())
        .collect()
}

fn all_receipts(home: &Home) -> Vec<Value> {
    let mut receipts = Vec::new();
    let mut after: Option<Value> = None;
    loop {
        let ask = json!({"from": 0_u64, "to": 9_999_999_999_999_u64, "after": after});
        let page = home.owner_at(&Value::Null, "vault.receipts", ask);
        if let Some(items) = page["receipts"].as_array() {
            receipts.extend(items.iter().cloned());
        }
        if page["next"].is_null() {
            break;
        }
        after = Some(page["next"].clone());
    }
    receipts
}

fn install_receipt_count(home: &Home) -> usize {
    all_receipts(home)
        .into_iter()
        .filter(|r| r["verb"] == "pack.install" && r["end"] == "Applied")
        .count()
}

fn catalogue_pins(home: &Home) -> BTreeMap<String, (String, Option<Pin>)> {
    let packs = home.owner("pack.list_catalogue", Value::Null)["packs"].take();
    let mut out = BTreeMap::new();
    for pack in packs.as_array().expect("packs array") {
        let name = text(&pack["name"]).to_string();
        let state = text(&pack["state"]).to_string();
        let pin = if pack["pin_in_force"].is_null() {
            None
        } else {
            Some(serde_json::from_value::<Pin>(pack["pin_in_force"].clone()).expect("Pin"))
        };
        out.insert(name, (state, pin));
    }
    out
}

fn decoded_linked(home: &Home) -> Vec<Declaration> {
    let linked = home.ask("linked", json!({}))["result"]["packs"].take();
    linked
        .as_array()
        .expect("linked packs")
        .iter()
        .map(|p| {
            let bytes =
                hex::decode_vec_any_case(text(&p["declaration_raw"])).expect("hex declaration");
            Declaration::decode(&bytes).expect("decode declaration")
        })
        .collect()
}

#[test]
fn a_vault_made_by_a_persons_word_lists_a_verb_of_every_stock_pack() {
    // 1. `oneiron make <data> <keys> --stock` (no install call in the test).
    let (home, made) = Home::of_a_making(&["--stock"]);
    assert!(
        made.starts_with("made vault ") && made.lines().count() == 1,
        "{made}"
    );
    let linked = decoded_linked(&home);
    let before_rest = linked
        .iter()
        .position(|d| d.name.as_str() == "documents")
        .expect("rest_of_the_tree starts at documents");
    let expected_stock: Vec<&str> = linked[..before_rest]
        .iter()
        .map(|d| d.name.as_str())
        .collect();
    assert_eq!(STOCK_PACKS, expected_stock.as_slice());

    assert_stock_verbs_present(&home);
    assert!(status_not_in_force(&home).is_empty());

    // L1: every stock pack came into force by the first Owner's own signed `pack.install`.
    let first_person = home.ask("status", json!({}))["result"]["first_person"].take();
    let owner_installs = all_receipts(&home)
        .into_iter()
        .filter(|r| {
            r["verb"] == "pack.install"
                && r["end"] == "Applied"
                && r["actor"] == json!({"kind": "Person", "id": first_person})
        })
        .count();
    assert_eq!(owner_installs, STOCK_PACKS.len());

    // Non-stock linked packs stay inert, and Settings (such as `lens.live.filler`) stay unchanged.
    let (_, owners) = listed_verbs(&home);
    for non_stock in ["timers", "documents", "skills", "storage"] {
        assert!(
            !owners.contains(non_stock),
            "non-stock pack {non_stock} must stay inert"
        );
    }
    let filler = home.owner("setting.read", json!("lens.live.filler"));
    assert_eq!(filler["value"], json!({"Text": ""}), "{filler}");

    // 2. `oneiron host init` (the person's setup path; skipped on macOS where it calls launchctl).
    #[cfg(not(target_os = "macos"))]
    {
        let init_home = Home::of_host_init(&[]);
        assert_stock_verbs_present(&init_home);
        assert!(status_not_in_force(&init_home).is_empty());
    }
}

#[test]
fn the_one_word_brings_the_stock_packs_to_a_bare_vault_once_and_leaves_another_version_named() {
    // Part 1: bare vault -> non-Owner refused (L1) -> Owner `install --stock` -> second run installs nothing.
    let home = Home::of_its_own(&[]);
    let (before_verbs, before_owners) = listed_verbs(&home);
    for &verb in NAMED_VERBS {
        assert!(!before_verbs.contains(verb), "bare vault has {verb}");
    }
    for &pack in STOCK_PACKS {
        assert!(!before_owners.contains(pack), "bare vault has {pack}");
    }

    // L1: a non-Owner seat cannot install stock packs; every pack is refused with the Gate's word
    // and nothing comes into force.
    let seat = home.seat("member-seat");
    home.member(&seat);
    let non_owner = home.run_as(&seat, ["install", "--stock"]);
    assert_eq!(non_owner.status.code(), Some(1), "{non_owner:?}");
    let non_owner_out = String::from_utf8(non_owner.stdout).expect("utf8");
    let non_owner_lines: Vec<&str> = non_owner_out.lines().collect();
    assert_eq!(non_owner_lines.len(), STOCK_PACKS.len(), "{non_owner_out}");
    for (line, &pack) in non_owner_lines.iter().zip(STOCK_PACKS) {
        assert!(
            line.starts_with(&format!("{pack}: refused (")),
            "expected refusal line for {pack}, got: {line}"
        );
    }
    assert_eq!(install_receipt_count(&home), 0);

    // Owner runs `oneiron install --stock`: every stock pack comes into force, one line per pack.
    let first = home.run(["install", "--stock"]);
    assert!(
        first.status.success(),
        "install --stock failed: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    let first_out = String::from_utf8(first.stdout).expect("utf8");
    let first_lines: Vec<&str> = first_out.lines().collect();
    assert_eq!(first_lines.len(), STOCK_PACKS.len(), "{first_out}");
    for (line, &pack) in first_lines.iter().zip(STOCK_PACKS) {
        assert_eq!(*line, format!("{pack}: installed"));
    }
    assert_stock_verbs_present(&home);

    // Running `oneiron install --stock` again installs nothing and exits 0.
    let installs_after_first = install_receipt_count(&home);
    assert_eq!(installs_after_first, STOCK_PACKS.len());
    let second = home.run(["install", "--stock"]);
    assert!(
        second.status.success(),
        "second install --stock failed: {}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert!(
        second.stdout.is_empty(),
        "second run should print nothing, got: {}",
        String::from_utf8_lossy(&second.stdout)
    );
    assert_eq!(install_receipt_count(&home), installs_after_first);

    // Part 2 (L3): bare vault with one stock pack in force in another version before `install --stock`.
    let other_home = Home::of_its_own(&[]);
    let older = Declaration::new(Name::new("fold"), Version::new(0, 0, 1));
    let older_pin = older.pin();
    let older_hex = hex::encode(&older.encode());
    let installed_older = said(other_home.run(["call", "pack.install", "--args-raw", &older_hex]));
    let parsed_older: Value = serde_json::from_str(&installed_older).expect("json");
    assert_eq!(parsed_older["answer"], "done", "{installed_older}");

    let bring = other_home.run(["install", "--stock"]);
    assert!(
        bring.status.success(),
        "install --stock with older version failed: {}",
        String::from_utf8_lossy(&bring.stderr)
    );
    let bring_out = String::from_utf8(bring.stdout).expect("utf8");
    let bring_lines: Vec<&str> = bring_out.lines().collect();
    assert_eq!(bring_lines.len(), STOCK_PACKS.len(), "{bring_out}");
    for (line, &pack) in bring_lines.iter().zip(STOCK_PACKS) {
        if pack == "fold" {
            assert!(
                line.contains("fold") && line.contains("accept-upgrade fold"),
                "expected accept-upgrade line for fold, got: {line}"
            );
        } else {
            assert_eq!(*line, format!("{pack}: installed"));
        }
    }

    // `fold` stayed at 0.0.1 (never replaced or upgraded), while every other stock pack is Active.
    let catalogue = catalogue_pins(&other_home);
    assert_eq!(
        catalogue.get("fold"),
        Some(&("Active".to_string(), Some(older_pin.clone()))),
        "fold must remain at 0.0.1"
    );
    for &pack in STOCK_PACKS {
        if pack != "fold" {
            let (state, pin) = catalogue
                .get(pack)
                .unwrap_or_else(|| panic!("missing {pack} in catalogue"));
            assert_eq!(state, "Active", "{pack}");
            assert!(pin.is_some(), "{pack}");
        }
    }

    // Running `install --stock` again installs nothing and still leaves `fold` named at 0.0.1.
    let installs_before_repeat = install_receipt_count(&other_home);
    let repeat = other_home.run(["install", "--stock"]);
    assert!(repeat.status.success());
    let repeat_out = String::from_utf8(repeat.stdout).expect("utf8");
    let repeat_lines: Vec<&str> = repeat_out.lines().collect();
    assert_eq!(repeat_lines.len(), 1, "{repeat_out}");
    assert!(repeat_lines[0].contains("accept-upgrade fold"));
    assert_eq!(install_receipt_count(&other_home), installs_before_repeat);
    assert_eq!(
        catalogue_pins(&other_home).get("fold"),
        Some(&("Active".to_string(), Some(older_pin)))
    );
}

#[test]
fn status_names_the_stock_packs_not_in_force_then_none() {
    let home = Home::of_its_own(&[]);
    let expected: Vec<String> = STOCK_PACKS.iter().map(|s| (*s).to_string()).collect();
    assert_eq!(status_not_in_force(&home), expected);

    // Installing one stock pack removes only that pack from `stock_packs_not_in_force`.
    home.install("notes");
    let without_notes: Vec<String> = STOCK_PACKS
        .iter()
        .copied()
        .filter(|p| *p != "notes")
        .map(str::to_string)
        .collect();
    assert_eq!(status_not_in_force(&home), without_notes);

    // `install --stock` brings the rest in force, and `status` then names none.
    let out = home.run(["install", "--stock"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(status_not_in_force(&home).is_empty());

    // The CLI `oneiron status` prints the same empty member.
    let cli_status: Value = serde_json::from_str(&said(home.run(["status"]))).expect("status json");
    assert_eq!(cli_status["stock_packs_not_in_force"], json!([]));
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
    let expected: Vec<String> = STOCK_PACKS.iter().map(|s| (*s).to_string()).collect();
    assert_eq!(status_not_in_force(&home), expected);

    // L1: `install --stock` at a joining copy's door is refused and installs nothing.
    let tried = home.run(["install", "--stock"]);
    assert_eq!(tried.status.code(), Some(1), "{tried:?}");

    home.stop();
    let rows = home.machine.stored_rows();
    assert!(
        !rows
            .iter()
            .any(|(key, _)| key.table.as_str() == "pack.catalogue"
                && STOCK_PACKS
                    .iter()
                    .any(|p| key.key == p.as_bytes() || key.key.starts_with(p.as_bytes()))),
        "joining copy must hold no stock pack catalogue row"
    );
    for &pack in STOCK_PACKS {
        let prefix = format!("{pack}.");
        assert!(
            !rows
                .iter()
                .any(|(key, _)| key.table.as_str().starts_with(&prefix)),
            "joining copy must hold no row under {prefix}"
        );
    }
}

#[test]
fn a_fresh_stock_vault_runs_its_jobs_turns_and_no_request_leaves() {
    let service = Service::start(vec![]);
    let addr = service.address();
    let external_hosts = ["api.openai.com", "openrouter.ai", "api.anthropic.com"];
    let mut flags = Vec::new();
    for host in external_hosts {
        flags.push("--reach".to_string());
        flags.push(format!("{host}={addr}"));
    }
    let flag_refs: Vec<&str> = flags.iter().map(String::as_str).collect();

    let (mut home, _) = Home::of_a_making_with_flags(&["--stock"], &flag_refs);

    // Confirm every external host declared by any stock pack is routed to our recording stand-in,
    // and every periodic job declared by any stock pack is in `PERIODIC_STOCK_JOBS`.
    let stock_set: BTreeSet<&str> = STOCK_PACKS.iter().copied().collect();
    let reached_set: BTreeSet<&str> = external_hosts.into_iter().collect();
    let mut found_periodic_jobs = BTreeSet::new();
    for decl in decoded_linked(&home) {
        if !stock_set.contains(decl.name.as_str()) {
            continue;
        }
        for shape in &decl.requests.shapes {
            if !shape.host.starts_with('@') && shape.host != "linux-scope.host" {
                assert!(
                    reached_set.contains(shape.host.as_str()),
                    "stock pack {} declares uncaptured external host {}",
                    decl.name,
                    shape.host
                );
            }
        }
        for job in &decl.jobs {
            if matches!(job.when, When::Every { .. } | When::Setting(_)) {
                found_periodic_jobs.insert(job.name.as_str().to_string());
            }
        }
    }
    let expected_jobs: BTreeSet<String> = PERIODIC_STOCK_JOBS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    assert_eq!(found_periodic_jobs, expected_jobs);

    // Wait deterministically until every periodic stock job has run and landed `Applied`.
    wait_for("every periodic stock job runs its turn", || {
        let ran: BTreeSet<String> = all_receipts(&home)
            .into_iter()
            .filter(|r| r["end"] == "Applied")
            .filter_map(|r| r["verb"].as_str().map(str::to_string))
            .collect();
        expected_jobs.is_subset(&ran).then_some(())
    });

    // No job opened an approval ask.
    assert_eq!(home.owner("checkin.open_asks", Value::Null), json!([]));

    home.stop();

    // No HTTP request reached the network stand-in, and no outside intent was journalled.
    assert!(
        service.seen().is_empty(),
        "fresh stock vault sent outside requests: {:?}",
        service.seen()
    );
    let intents: Vec<_> = home
        .machine
        .stored_rows()
        .into_iter()
        .filter(|(key, _)| key.table.as_str().starts_with("gate.intent"))
        .collect();
    assert!(
        intents.is_empty(),
        "fresh stock vault journalled outside intents: {intents:?}"
    );
}

#[test]
fn a_stock_vault_has_room_pack_in_force_and_wakes_addressed_agent() {
    let (home, _) = Home::of_a_making(&["--stock"]);
    let (verbs, owners) = listed_verbs(&home);
    assert!(owners.contains("room"), "stock vault missing room pack");
    for verb in ["room.who", "room.claim", "room.threads"] {
        assert!(verbs.contains(verb), "stock vault missing {verb}");
    }
    assert!(status_not_in_force(&home).is_empty());
    assert_eq!(
        home.owner("setting.read", json!("room.claim_before_speaking"))["value"],
        json!({"Bool": false})
    );

    // Let pack-initiated `dispatch.wake` and agent reversible work apply without a Check-in ask.
    home.never_ask();
    let ada = home.seat("ada");
    let bo = home.seat("bo");
    home.member(&ada);
    home.member(&bo);
    let room = home.room(&[&ada, &bo]);

    // `room.who` works cleanly out of the box with no extra `pack.install room` step.
    let who = home.owner(
        "room.who",
        json!({"room": room, "thread": null, "turns": []}),
    );
    assert_eq!(who["awaiting"], json!([]));

    // Addressing `ada` in a room turn wakes `ada` via `room.heard` -> `dispatch.wake` and not `bo`.
    let opening = home.post(
        &room,
        "Can you inspect the valve?",
        json!([{"Person": ada.id}]),
    );
    let turn = home.owner("talk.turn.post", opening)["turn"].take();
    let turn_key = turn_row_key(read(&room), read(&turn));
    let expected_row = serde_json::to_value(&turn_key).expect("turn RowKey json");

    let ada_who = home.by(
        &ada,
        "room.who",
        json!({"room": room, "thread": null, "turns": [expected_row]}),
    );
    assert_eq!(
        ada_who["awaiting"],
        json!([{"turn": turn, "holder": null}]),
        "{ada_who}"
    );

    let ada_wakes = wait_for("addressed agent wake in dispatch.inbox", || {
        let wakes = home.owner("dispatch.inbox", json!({"agent": ada.id}))["wakes"]
            .as_array()
            .expect("wakes array")
            .clone();
        let woken = wakes
            .iter()
            .any(|w| w["cause"]["kind"] == "memory.turn" && w["cause"]["row"] == expected_row);
        if !woken {
            return None;
        }
        let heard_done = all_receipts(&home)
            .into_iter()
            .any(|r| r["verb"] == "room.heard" && r["end"] == "Applied");
        heard_done.then_some(wakes)
    });
    assert_eq!(ada_wakes.len(), 1, "{ada_wakes:?}");
    let bo_wakes = home.owner("dispatch.inbox", json!({"agent": bo.id}))["wakes"].take();
    assert_eq!(
        bo_wakes,
        json!([]),
        "unaddressed agent bo was woken: {bo_wakes}"
    );

    // With `room.claim_before_speaking` defaulting to `false`, an ordinary agent's
    // `talk.turn.post` succeeds without calling `room.claim` or carrying `once_for`.
    let reply = home.post(&room, "Valve looks clear.", json!([]));
    let posted = home.by(&ada, "talk.turn.post", reply);
    assert!(
        posted["turn"].is_string(),
        "expected ordinary agent talk.turn.post to succeed: {posted}"
    );
}

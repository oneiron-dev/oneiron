//! A lead leaves a detached builder behind with `oneiron job authorize`: the offer is chosen and frozen, the worker
//! runs boxed after the lead's turn ended, its verified product comes back once, and is read by its lead alone.
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::rows::scope::Place;
use host_home::linked::linked;
use host_node::detached::Selection;
use pack_model_routing::forms::{CallKind, OfferRow, PaidBy};
use pack_model_routing::keys;
use proofs_host::program::{now_ms, read, text, with, world};
use proofs_host::seats::{Company, id, key_of, raw, shows};
use proofs_host::shows;
use proofs_host::{decode, holds};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// A company whose Owner put offers of every kind in his house order; two of them can carry a detached job.
fn company() -> (Company, Value) {
    let c = Company::open(linked);
    c.ample();
    for (name, paid, account) in [
        ("use", "Use", false),
        ("outside", "Plan", true),
        ("noacct", "Plan", false),
        ("beta", "Plan", true),
    ] {
        c.offers(name, paid, account);
    }
    // An offer an agent outside this engine answers at: the mark is a field of the row.
    let outside = OfferRow {
        name: "outside".into(),
        model: "fam/outside-1".into(),
        provider: "prov-outside".into(),
        wire_model: "outside".into(),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Plan,
        outside_agent: true,
        question_prefix: String::new(),
        document_prefix: String::new(),
        question_fields: BTreeMap::new(),
        document_fields: BTreeMap::new(),
    };
    let put = c.ask(
        "call",
        json!({"verb": "model.offer.put", "place": c.place, "args_raw": raw(&outside)}),
    );
    assert_eq!(put["result"]["answer"], "done", "{put}");
    let rule = c.house_order(&["use", "outside", "noacct", "alpha", "beta"]);
    (c, rule)
}

/// `core_setting::store_place(SettingPlace::Vault)`: where the nested read of `model.roles`
/// was served. Reading there is narrower than giving the lead `memory.read` over the vault.
pub(super) fn settings_place() -> Place {
    Place::whole_world(Id::of(Purpose::new("setting.vault_place"), &[b"vault"]))
}

/// SC17: a repeat needs sight of the rows the authorization read, not just `setting.read`.
fn allow_replay(c: &Company) {
    c.give_at(
        &json!(settings_place()),
        c.team.lead.holder(),
        &["memory.read"],
        json!("Ordinary"),
    );
}

/// The frozen choice a ticket's rule holds.
fn choice(ticket: &Value) -> Selection {
    let words = text(&ticket["rule"]).strip_prefix("plan-v1:").unwrap();
    decode(&hex::decode_vec(words).unwrap())
}

/// The carrier hands the kept result to the lead's room, twice under one name: the turn it stands as.
fn deliver(c: &Company, order: &Value) -> Value {
    let (carrier, named) = (&c.team.carrier, json!({"order": order}));
    let report = c.by(carrier, "gpu.result.delivery", named.clone());
    let bytes = hex::encode(&read::<Vec<u8>>(&report["args"]));
    let post = json!({"verb": "talk.turn.job_end", "place": c.place, "args_raw": bytes, "call": report["call"]});
    for _ in 0..2 {
        let told = c.tell_as(carrier, post.clone());
        assert_eq!(told["result"]["answer"], "done", "{told}");
    }
    c.by(carrier, "gpu.result.reconcile", named)["Applied"]["turn"].take()
}

/// The ticket names the offer, its route, the effort, the account and the most it may run, and why each better
/// offer was passed over; the same words give the same ticket, other words or a forged choice are refused.
#[test]
fn selection_record_names_offer_route_effort_account_maximum() {
    let (c, rule) = company();
    allow_replay(&c);
    let words = c.dispatch(&c.team, "selection", "Result", json!({}));
    let made = c.chosen(&c.team, &words);
    shows!(made, {"deliverable": "RESULT", "verdict_file": "VERDICT", "budget": 8, "model": "fam/alpha-1"});
    let mut chosen = choice(&made);
    let passed =
        |offer: &str, why: &str| json!([offer, {"Catalogue": {"offer": offer, "why": why}}]);
    shows!(json!(chosen), {
        "rule_revision": rule, "revision": made["revision"], "person": c.team.lead.id, "effort": "high", "account": id("alpha"), "maximum_ms": 8_000,
        "selected": {"offer": "alpha", "provider": "prov-alpha", "paid": "Plan"}, "route": {"route_name": "model.route.alpha", "host": "alpha.invalid"},
        "skips": [["use", "Cost"], passed("outside", "OutsideAgent"), ["noacct", "Account"]],
    });

    assert_eq!(c.chosen(&c.team, &words), made);
    let changed = with(&words, json!({"offer": "alpha"}));
    let bogus = c.dispatch(&c.team, "effort", "Result", json!({"effort": "bogus"}));
    let unable = c.dispatch(&c.team, "offer", "Result", json!({"offer": "noacct"}));
    let elsewhere = c.dispatch(&c.team, "place", "Result", json!({}));
    for (place, words, error) in [
        (&c.place, changed, "Conflict"),
        (&c.place, bogus, "Invalid"),
        (&c.place, unable, "Ineligible"),
        (&world(), elsewhere, "Denied"),
    ] {
        let out = c.authorize(&c.team, place, &words.to_string());
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert_eq!(out.stdout, format!("\"{error}\"\n").into_bytes());
    }
    for unread in ["{\"ticket\":".to_owned(), format!("{words} {{}}")] {
        let out = c.authorize(&c.team, &c.place, &unread);
        assert_eq!(
            (out.status.code(), out.stdout.len()),
            (Some(2), 0),
            "{unread}"
        );
    }
    chosen.account = "another".into();
    let rule = format!("plan-v1:{}", raw(&chosen));
    let own = c.ticket(&c.team, "forged", 8_000, |_, _| ());
    let forged = with(
        &own,
        json!({"rule": rule, "model": made["model"], "revision": made["revision"]}),
    );
    let refused = c.refused(&c.team.lead, "gpu.order.authorize", forged);
    assert_eq!(refused, "gpu.invalid_binding");
}

/// Without sight of the settings rows even the lead gets an applied receipt but no ticket id.
/// Granting just that read lets the same call confirm the original ticket.
#[test]
fn a_repeat_without_the_settings_read_is_denied() {
    let (c, _) = company();
    let words = c.dispatch(&c.team, "withheld", "Result", json!({}));
    let ticket = c.chosen(&c.team, &words);
    let call = format!("job-authorize/{}", text(&ticket["ticket"]));
    let params =
        json!({"verb": "gpu.order.authorize", "call": call, "place": c.place, "args": ticket});
    let replay = c.tell_as(&c.team.lead, params);
    shows!(replay["result"], {"answer": "done", "receipt": {"end": "Applied"}, "output_raw": ""});
    let out = c.authorize(&c.team, &c.place, &words.to_string());
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert_eq!(out.stdout, b"\"Denied\"\n");

    allow_replay(&c);
    assert_eq!(c.chosen(&c.team, &words), ticket);
}

/// A later house order is for later tickets: an earlier one keeps its offer, and a ticket whose offer left the order
/// is refused, never given another.
#[test]
fn later_house_order_change_keeps_dispatched_choice() {
    let (c, _) = company();
    allow_replay(&c);
    let first = c.dispatch(&c.team, "first", "Result", json!({}));
    let kept = c.chosen(&c.team, &first);
    let later = c.house_order(&["use", "outside", "noacct", "beta", "alpha"]);
    let second = c.chosen(&c.team, &c.dispatch(&c.team, "second", "Result", json!({})));
    let beta =
        json!({"selected": {"offer": "beta"}, "account": id("beta"), "rule_revision": later});
    shows(&json!(choice(&second)), beta);
    assert_eq!(c.chosen(&c.team, &first), kept);
    let order = c.placed(&c.team, &kept);
    let bound = c.by(&c.team.lead, "gpu.order.bound", json!({"order": order}));
    assert_eq!(bound["ticket"], kept);
    c.house_order(&["alpha"]);
    let redeem = json!({"ticket": second["ticket"], "request": second["target"]["request"], "expected": null});
    let refused = c.refused(&c.team.carrier, "gpu.order.place_bound", redeem);
    assert_eq!(refused, "gpu.invalid_binding");
}

/// A role kept on this machine since its ticket was frozen: the job placed for an offer elsewhere is given up and
/// never started, and the job of a role the Setting does not name runs.
#[test]
fn a_role_kept_on_this_machine_starts_no_job_that_was_placed_for_an_offer_elsewhere() {
    let (c, _) = company();
    c.execution("off");
    let build = c.chosen(&c.team, &c.dispatch(&c.team, "kept", "Result", json!({})));
    let review = c.dispatch(&c.team, "not kept", "Review", json!({"role": "review"}));
    let review = c.chosen(&c.team, &review);
    let (kept, free) = (c.placed(&c.team, &build), c.placed(&c.team, &review));
    let roles = json!({"List": [{"Text": "build.hard"}]});
    c.set_at(keys::LOCAL_ONLY.as_str(), "Vault", roles);
    c.execution("on");
    let started = c.running(&free);
    let why = c.until("the end of the kept role's job", || {
        let state = c.read(&kept)["state"]["state"].take();
        (!state["GivenUp"].is_null()).then(|| state["GivenUp"]["why"].clone())
    });
    assert_eq!(why, "gpu.invalid_binding");
    let launched = c.unit.launches().into_iter().map(|plan| plan.request.key);
    assert_eq!(launched.collect::<Vec<_>>(), [started]);
}

/// The carrier can only redeem the very ticket. The worker's word "complete" ends nothing while it lives, and a
/// product that is not the one it named is refused.
#[test]
fn builder_runs_boxed_after_parent_turn_ends() {
    let (c, _) = company();
    let made = c.chosen(&c.team, &c.dispatch(&c.team, "boxed", "Result", json!({})));
    let left = c.post(&c.team.room, "Left a builder behind.", json!([]));
    c.by(&c.team.lead, "talk.turn.post", left);
    let altered = with(&made, json!({"prompt": "altered"}));
    let altered = json!({"ticket": made["ticket"], "request": made["target"]["request"], "expected": altered});
    c.refused_each(
        &c.team.carrier,
        json!([
            ["gpu.order.authorize", made, "grant.missing_power"],
            ["gpu.order.place", made["order"], "grant.missing_power"],
            ["gpu.order.place_bound", altered, "gpu.invalid_binding"]
        ]),
    );
    let order = c.placed(&c.team, &made);
    let attempt = c.running(&order);
    let request = c.unit.launches().remove(0).request;
    assert_eq!(
        (request.account.as_str(), request.entry.to_str()),
        ("worker-acct", Some("bin/worker"))
    );
    assert!((1..=8_000).contains(&request.bounds.maximum_ms));
    c.hands_in(attempt, &made, "payload\n", "fine");
    c.passes(3);
    assert_eq!(c.attempt(&order, "Running"), Some(attempt));
    std::fs::write(request.scratch.join("RESULT"), "another payload\n").unwrap();
    c.finish(attempt, 0, 1_800);
    let mismatch = json!({"state": {"GivenUp": {"why": "gpu.output_mismatch"}}, "verdict": "gpu.output_mismatch"});
    shows(&c.result(&order)["result"], mismatch);
}

/// After a reopen the lead finds the job by its request and reads the verified bytes with the one cost of the run;
/// its end stands in the room once and finishes no task, and another lead and the carrier read nothing.
#[test]
fn fresh_session_reads_verified_bounded_result() {
    let (mut c, _) = company();
    let made = c.chosen(&c.team, &c.dispatch(&c.team, "fresh", "Ideas", json!({})));
    let order = c.placed(&c.team, &made);
    c.done(&made, &order, "Three ideas.\n", "three ideas ready\n");
    c.home.reopen();
    let (lead, carrier, named) = (&c.team.lead, &c.team.carrier, json!({"order": order}));
    let found = c.by(lead, "gpu.order.by_key", key_of(&made["target"]["request"]));
    shows!(found, {"order": order, "state": {"state": "Done"}});
    let observed = json!({"evaluated_model": "fam/alpha-1", "worker_model": "fam/alpha-1@rev", "charge": {"line": c.line}});
    let seen = json!({"result": {"state": "Done", "verdict": "three ideas ready"}, "costs": [{"seconds": 2, "cash": 0, "observed": observed}]});
    shows(&c.by(lead, "gpu.result.read", named.clone()), seen);
    assert_eq!(c.line(), (0, 2));
    let ask = json!({"order": order, "n": 1, "name": "IDEAS", "from": 0, "len": 13});
    let bytes = c.by(lead, "gpu.output.read", ask)["bytes"].take();
    assert_eq!(read::<Vec<u8>>(&bytes), b"Three ideas.\n");
    let denied = |who| c.refused(who, "gpu.result.read", named.clone());
    assert_eq!(denied(&c.rival.lead), "gpu.result_denied");
    assert_eq!(denied(carrier), "grant.missing_power");
    let end = deliver(&c, &order);
    let turn = json!({"turn": end, "end": "Complete", "row": {"mark": "JobEnd", "author": carrier.id, "addressed_to": [lead.id]}});
    shows!(c.turns(&c.team.room, 20), {"turns": [turn]});
    let task = c.owner("tasks.get", json!({"task": made["target"]["task"]}));
    assert_ne!(task["state"], "Done");
}

/// The words that wake the lead are the review's verdict alone: what must be fixed, or that nothing must.
#[test]
fn review_wake_summary_lists_only_must_fix() {
    let (c, _) = company();
    for (label, verdict) in [
        ("found", "must-fix: the empty slice"),
        ("clean", "no must-fix"),
    ] {
        let made = c.chosen(
            &c.team,
            &c.dispatch(&c.team, label, "Review", json!({"role": "review"})),
        );
        let order = c.placed(&c.team, &made);
        let review = format!("{verdict}\nNit: rename a variable.\n");
        let result = c.done(&made, &order, &review, verdict);
        assert_eq!(result["result"]["verdict"], verdict);
        let ask = json!({"room": c.team.room, "turn": deliver(&c, &order)});
        let turn = c.by(&c.team.lead, "talk.read.turn", ask);
        let words = text(&turn["turn"]["messages"][0]["text"]);
        assert!(
            words.ends_with(&format!("\n{verdict}")) && !words.contains("Nit:"),
            "{words}"
        );
    }
}

/// A receipts file of the form before detached jobs opens, its answers and attempts kept, and holds a running
/// detached job over the next opening, which ends it as any other.
#[test]
fn legacy_seven_field_receipts_bin_opens_and_round_trips_with_detached() {
    let (mut c, _) = company();
    let (old, act) = (id("old attempt"), id("old act"));
    let receipts = BTreeMap::from([((old, "launch", act), b"an old answer".to_vec())]);
    let by_request = BTreeMap::<(Id, u32), Vec<u8>>::new();
    // Order, attempt, cutoff, outputs, the observed end, the settlement, forgotten: no word of a detached worker.
    let none: Option<()> = None;
    let attempt = (
        id("old order"),
        1_u16,
        now_ms(),
        vec!["OUT"],
        none,
        none,
        true,
    );
    let state = (
        1_u32,
        receipts,
        by_request,
        BTreeMap::from([(old, attempt)]),
    );
    let body = postcard::to_allocvec(&state).unwrap();
    c.home.close();
    let path = c.file("state/receipts.bin");
    std::fs::write(&path, [&ContentHash::of(&body).0[..], &body].concat()).unwrap();
    c.home.open();
    let made = c.chosen(
        &c.team,
        &c.dispatch(&c.team, "after the old form", "Result", json!({})),
    );
    let order = c.placed(&c.team, &made);
    let attempt = c.running(&order);
    c.home.reopen();
    let kept = std::fs::read(&path).unwrap();
    assert!(holds(&kept, b"an old answer") && holds(&kept, &old.to_stored()));
    c.hands_in(attempt, &made, "payload\n", "passed\n");
    c.finish(attempt, 0, 1_100);
    assert_eq!(c.result(&order)["result"]["verdict"], "passed");
}

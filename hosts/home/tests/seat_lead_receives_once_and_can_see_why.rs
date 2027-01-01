//! What a lead sees of its detached job: why it waits, what is held for it, its result after a reopen, one wake and
//! one unread report until its own complete turn took it in; and what no other seat sees.
use core_pack_api::decls::schedule::Trigger;
use host_home::linked::linked;
use host_node::door;
use host_node::hook::REPLY_VIEW_VAR;
use proofs_host::program::{Seat, read, said, text, wait_for, with};
use proofs_host::seats::{Company, id, key_of, shows};
use proofs_host::{output_of, refuses, shows};
#[cfg(target_os = "linux")]
use proofs_host::{program::now_ms, seats::clock::Clock};
use serde_json::{Value, json};

fn status(c: &Company, order: &Value) -> Value {
    c.by(&c.team.lead, "gpu.order.status", json!({"order": order}))
}

fn page(c: &Company, who: &Seat, after: Value, limit: u64) -> Value {
    c.by(
        who,
        "gpu.report.page",
        json!({"after": after, "limit": limit}),
    )
}

/// An order no machine takes, called off before it ran, and its kept result.
fn called_off(c: &Company, label: &str) -> (Value, Value) {
    let order = c.waiting_order(&c.team, label, 8_000);
    let record = c.called_off(&c.team, &order);
    (order, record)
}

/// The line an opening shows of an unread report.
fn owed(order: &Value, record: &Value) -> String {
    let [report, result] = ["report", "handle"].map(|field| text(&record[field]));
    format!("job report {report} order {} result {result}", text(order))
}

/// A turn of the lead's that took the report in: the arguments of its intake.
fn taken_in(c: &Company, report: &Value, opening: Option<&Value>, end: &str) -> Value {
    let mut post = c.post(&c.team.room, "taken in", json!([]));
    post["end"] = json!(end);
    if let Some(opening) = opening {
        let placing = json!({"head": null, "continues": opening});
        post["placing"] = with(&post["placing"], placing);
    }
    let act = c.act(&c.team.lead, "talk.turn.post", post);
    let opening = opening.unwrap_or(&act["output"]["turn"]);
    json!({"report": report, "lead": c.team.lead.id, "opening": opening, "receipt": act["receipt"]["id"]})
}

fn ack(report: &Value, intake: &Value) -> Value {
    json!({"report": report, "intake": intake, "key": key_of(report)})
}

/// Each wait names its reason, the machine and the time left, for the lead and the Owner alike; a hold and its most
/// are named once they stand, and stay named after the end. What was observed is a kept moment, never the query's.
#[test]
fn waiting_reads_show_machine_reason_time_and_reservation() {
    let c = Company::open(linked);
    c.ample();
    c.execution("off");
    let (ticket, order) = c.detached(&c.team, "wait and run");
    let when = |field: &'static str, value: &'static str| {
        let seen = || Some(status(&c, &order)).filter(|seen| seen[field] == value);
        c.until(value, seen)
    };
    let machine = &c.status["machine"];
    let waits = when("reason", "gpu.execution_off");
    shows!(waits, {"phase": "Waiting", "blocker": {"machine": machine}, "reservation": null, "maximum": null, "result": null, "delivery": null, "report": "None"});
    assert!(waits["remaining_ms"].as_u64() > Some(0));
    let named = json!({"order": order});
    let owner = c.owner("gpu.order.status", named.clone());
    shows!(owner, {"reason": waits["reason"], "observed": waits["observed"]});
    refuses!(c.owner_refused("gpu.result.read", named) => "gpu.result_denied");
    refuses!(c.refused(&c.team.lead, "gpu.machine.list", Value::Null) => "gpu.report_denied");
    shows!(c.owner("gpu.machine.list", Value::Null), [{"machine": machine}]);

    c.cap(1);
    c.execution("on");
    let short = when("phase", "PlacedNoAttempt");
    shows!(short, {"reason": "gpu.cap_full", "machine": machine, "latest": null, "reservation": null});
    c.cap(200);
    let attempt = c.running(&order);
    let runs = status(&c, &order);
    shows!(runs, {"phase": "Running", "reason": null, "maximum": 8});
    assert!(runs["reservation"].is_string());
    c.machine.later(1_000);
    let observed: u64 = read(&status(&c, &order)["observed"]);
    assert!(observed < c.machine.now());
    c.hands_in(attempt, &ticket, "payload\n", "fine");
    c.finish(attempt, 0, 200);
    let ended = when("delivery", "Due");
    shows!(ended, {"phase": "Ended", "remaining_ms": 0, "reservation": runs["reservation"], "maximum": 8});
}

/// After a reopen the lead finds the job by its own key, with its result, its hold and its unread report; an opening
/// shows the report and does not take it in.
#[test]
fn result_readable_by_order_after_reopen() {
    let mut c = Company::open(linked);
    c.ample();
    let (ticket, order) = c.detached(&c.team, "reopen");
    let before = c.done(&ticket, &order, "payload\n", "fine");
    let (seen, record) = (status(&c, &order), &before["result"]);
    shows!(seen, {"result": record["handle"], "report": {"Unread": record["report"]}, "maximum": 8});
    c.home.reopen();
    let (lead, room) = (&c.team.lead, &c.team.room);
    let key = key_of(&ticket["target"]["request"]);
    assert_eq!(c.by(lead, "gpu.order.by_key", key)["order"], order);
    let briefing = c.briefing(lead, room, "fresh", "");
    assert!(briefing.contains(&owed(&order, record)), "{briefing}");
    let after = c.by(lead, "gpu.result.read", json!({"order": order}));
    assert_eq!((&after, &after["unread"]), (&before, &json!(true)));
    assert_eq!(status(&c, &order), seen);
}

/// The whole chain with the clock: a job authorized in the lead's turn runs after it; its end wakes the lead once;
/// the report is unread until that turn is complete and is then acknowledged; a second clock does none of it again.
#[test]
fn one_counted_wake_and_one_unread_until_intake() {
    let c = Company::open(linked);
    let (lead, room) = (&c.team.lead, &c.team.room);
    c.ample();
    let to = |who: &Value| json!([{"Person": who}]);
    let ask = c.post(room, "Shall it run?", to(c.first_person()));
    let ask = c.by(lead, "talk.turn.post", ask);
    let mut answer = c.post(room, "Check every artifact.", to(&lead.id));
    answer["placing"]["answers"] = ask["messages"][0].clone();
    c.owner("talk.turn.post", answer);
    // Each turn keeps its opening and ends when the test lets it.
    let harness = "turn=$(ls .. | grep -c '^turn-' || true); cat > ../turn-$turn
while ! test -f ../leave-$turn; do sleep .05; done; echo 'A turn.'\n";
    let profile = c.profile(&c.team, harness, &[]);
    #[cfg(target_os = "macos")]
    {
        let before = c.turns(room, 32)["turns"].take();
        assert_eq!(before[0]["messages"][0]["text"], "Check every artifact.");
        assert_eq!(before[1]["messages"][0]["text"], "Shall it run?");
        crate::home::house_clock_refused(&c, &c.team, &profile);
        assert_eq!(c.turns(room, 32)["turns"], before);
        assert!(!c.file("turn-0").exists());
        assert!(c.unit.launches().is_empty());
    }
    #[cfg(target_os = "linux")]
    {
        let mut clock = Clock::start(&c, &profile);
        let mut wait = |what: &str, there: &dyn Fn() -> bool| {
            clock.until(what, || {
                c.machine.at(now_ms().max(c.machine.now()));
                there().then_some(())
            })
        };
        wait("the first turn", &|| c.file("turn-0").exists());
        let words = c.dispatch(&c.team, "whole chain", "Result", json!({}));
        let ticket = c.chosen(&c.team, &words);
        std::fs::write(c.file("leave-0"), "").unwrap();
        wait("the launch", &|| !c.unit.launches().is_empty());
        let attempt = c.unit.launches()[0].request.key;
        c.hands_in(attempt, &ticket, "payload\n", "green");
        c.finish(attempt, 0, 100);
        wait("the second turn", &|| c.file("turn-1").exists());
        let shown = |turn: &str| std::fs::read_to_string(c.file(turn)).unwrap();
        assert!(shown("turn-0").contains("Check every artifact."));
        let open = page(&c, lead, Value::Null, 16);
        shows!(open, {"unread_total": 1});
        shows!(c.wake(&c.team), {"takes": 2});
        let [order, report] = ["order", "report"].map(|field| open["items"][0][field].clone());
        let line = format!("job report {} order {}", text(&report), text(&order));
        assert!(shown("turn-1").contains(&line));
        let early = ack(&report, &json!(id("no intake")));
        refuses!(c.refused(lead, "gpu.report.ack", early) => "gpu.report_not_ready");
        std::fs::write(c.file("leave-1"), "").unwrap();
        let acked = json!({"Acked": report});
        wait("the acknowledgement", &|| {
            page(&c, lead, Value::Null, 16)["items"][0]["state"] == acked
        });
        clock.stop();
        let mut again = Clock::start(&c, &profile);
        again.idles();
        again.stop();
        let turns = c.turns(room, 32)["turns"].to_string();
        assert_eq!(turns.matches("JobEnd").count(), 1);
        assert_eq!(c.unit.launches().len(), 1);
        shows!(c.wake(&c.team), {"takes": 2});
    }
}

/// Only this machine takes a report in, over a complete turn of the lead's; only then the lead's keyed word clears
/// it, once.
#[test]
fn keyed_ack_clears_unread_to_zero() {
    let c = Company::open(linked);
    let (lead, machine) = (&c.team.lead, c.machine_seat());
    let (order, record) = called_off(&c, "acknowledged");
    let report = &record["report"];
    const INTAKE: &str = "gpu.report.intake";
    let early = taken_in(&c, report, None, "Incomplete");
    refuses!(c.refused(lead, INTAKE, early.clone()) => "grant.missing_power");
    refuses!(c.owner_refused(INTAKE, early.clone()) => "gpu.report_denied");
    refuses!(c.refused(&machine, INTAKE, early.clone()) => "gpu.report_not_ready");
    let args = taken_in(&c, report, Some(&early["opening"]), "Complete");
    let taken = c.by(&machine, INTAKE, args.clone());
    let again = c.act(&machine, INTAKE, args.clone());
    shows!(again, {"output": taken, "receipt": {"changed": []}});
    let other = with(&args, json!({"opening": id("another")}));
    refuses!(c.refused(&machine, INTAKE, other) => "gpu.report_conflict");
    shows!(status(&c, &order), {"report": {"Received": report}});
    assert_eq!(page(&c, lead, Value::Null, 16)["unread_total"], 1);
    let wrong_key = with(&ack(report, &taken), json!({"key": [1]}));
    for wrong in [ack(report, &json!(id("another"))), wrong_key] {
        refuses!(c.refused(lead, "gpu.report.ack", wrong) => "gpu.report_conflict");
    }
    for _ in 0..2 {
        assert_eq!(&c.by(lead, "gpu.report.ack", ack(report, &taken)), report);
    }
    let after_ack = page(&c, lead, Value::Null, 16);
    shows!(after_ack, {"unread_total": 0, "items": [{"state": {"Acked": report}}]});
    let revision = c.carries(&c.team.room, lead, &[]);
    let hand =
        json!({"report": report, "from": lead.id, "to": c.rival.lead.id, "revision": revision});
    refuses!(c.owner_refused("gpu.report.handover", hand) => "gpu.report_conflict");
}

/// Who wrote the words an opening ends with says nothing of whether it is complete: one that the host ended for a session
/// that was gone takes the report in too.
#[test]
fn an_opening_the_host_ended_takes_the_report_in_as_any_other() {
    let c = Company::open(linked);
    let (lead, room) = (&c.team.lead, &c.team.room);
    let (order, record) = called_off(&c, "its session is gone");
    let briefing = c.briefing(lead, room, "gone", "review");
    assert!(briefing.contains(&owed(&order, &record)), "{briefing}");
    let end = ["end", "--session", "gone", "--host-ended"];
    let said = json!({"asked": "review", "said": "its server ended"});
    c.hooked(lead, room, &end, said);
    let taken = json!({"Received": record["report"]});
    c.until("the report taken in", || {
        (status(&c, &order)["report"] == taken).then_some(())
    });
}

/// Reports are paged newest first, ids breaking a tie; an acknowledged one stays in the pages, not in the count and
/// not in an opening.
#[test]
fn pages_newest_first_with_id_tiebreak() {
    let c = Company::open(linked);
    let (lead, room) = (&c.team.lead, &c.team.room);
    let mut made: Vec<(u64, String, String)> = Vec::new();
    for (label, later) in [("old", 1_000), ("same", 1_000), ("too", 0), ("new", 1_000)] {
        c.machine.later(later);
        let (order, record) = called_off(&c, label);
        let report = read(&record["report"]);
        made.push((c.machine.now(), report, owed(&order, &record)));
    }
    let old = json!(made[0].1);
    let args = taken_in(&c, &old, None, "Complete");
    let taken = c.by(&c.machine_seat(), "gpu.report.intake", args);
    c.by(lead, "gpu.report.ack", ack(&old, &taken));
    made.sort_by(|a, b| b.cmp(a));
    let items = |from: usize| [0, 1].map(|n| json!({"report": made[from + n].1}));
    let first = page(&c, lead, Value::Null, 2);
    shows!(first, {"unread_total": 3, "items": items(0)});
    let second = page(&c, lead, first["next"].clone(), 2);
    shows!(second, {"next": null, "items": items(2)});
    let made_up = json!([made[0].0, id("no report")]);
    c.refused_each(
        lead,
        json!([
            ["gpu.report.page", {"after": null, "limit": 0}, "gpu.input_unreadable"],
            ["gpu.report.page", {"after": null, "limit": 65}, "gpu.input_unreadable"],
            ["gpu.report.page", {"after": made_up, "limit": 2}, "gpu.report_denied"]
        ]),
    );
    let briefing = c.briefing(lead, room, "fresh", "");
    let at: Vec<_> = made.iter().map(|made| briefing.find(&made.2)).collect();
    let in_order = at[0].is_some() && at[0] < at[1] && at[1] < at[2];
    assert!(in_order && at[3].is_none(), "{briefing}");
}

/// Another lead's order, result, report, hold and machine are to a seat what an unknown id is: the same word, an
/// empty list, and nothing in its opening.
#[test]
fn other_seat_sees_no_ids_amounts_or_handles() {
    let c = Company::open(linked);
    c.ample();
    let (ticket, order) = c.detached(&c.team, "secret");
    c.done(&ticket, &order, "private\n", "private");
    let hold = status(&c, &order)["reservation"].take();
    let item = page(&c, &c.team.lead, Value::Null, 16)["items"][0].take();
    let (other, unknown) = (&c.rival.lead, json!(id("unknown")));
    let request = &ticket["target"]["request"];
    assert_eq!(c.by(other, "gpu.order.list", Value::Null), json!([]));
    assert!(c.by(other, "gpu.order.by_key", key_of(request)).is_null());
    shows!(page(&c, other, Value::Null, 16), {"items": [], "next": null, "unread_total": 0});
    for (order, report) in [(&order, &item["report"]), (&unknown, &unknown)] {
        c.refused_each(other, json!([
            ["gpu.order.read", {"order": order}, "gpu.no_such_order"],
            ["gpu.order.status", {"order": order}, "gpu.report_denied"],
            ["gpu.output.read", {"order": order, "n": 1, "name": null, "from": 0, "len": 0}, "gpu.no_such_order"],
            ["gpu.report.page", {"after": [item["at"], report], "limit": 16}, "gpu.report_denied"],
            ["gpu.report.ack", ack(report, &unknown), "gpu.report_denied"]
        ]));
    }
    let result = json!({"order": order});
    refuses!(c.refused(other, "gpu.result.read", result) => "gpu.result_denied");
    // Asked for full ids: what leaked would stand in it as it is looked for here.
    let args = ["start", "--session", "other", "--query", ""];
    let mut start = c.hook(other, &c.team.room, &args);
    let briefing = said(output_of(start.env(REPLY_VIEW_VAR, "whole")));
    for hidden in [&order, &item["report"], &item["handle"], request, &hold] {
        assert!(!briefing.contains(text(hidden)), "{briefing}");
    }
}

/// An unread report goes once, by the Owner's hand, to the lead his new rule names, and is then sealed to the first.
/// One that a complete turn took in just before the rule changed stays taken: no handover, and the next lead never
/// sees it. A stale entry of the intake journal is dropped when the host opens.
#[test]
fn handover_after_completed_intake_before_tick_refuses_conflict() {
    let mut c = Company::open(linked);
    let [lead, next] = [&c.team, &c.rival].map(|team| team.lead.clone());
    let room = c.team.room.clone();
    let hand = |report: &Value, revision: &Value| json!({"report": report, "from": lead.id, "to": next.id, "revision": revision});
    const HAND: &str = "gpu.report.handover";
    let (order, record) = called_off(&c, "taken in");
    let kept = record["report"].clone();
    let briefing = c.briefing(&lead, &room, "first", "review");
    assert!(briefing.contains(&owed(&order, &record)), "{briefing}");
    let opening = c.turns(&room, 1)["turns"][0]["turn"].take();
    // The turn, the rule and the room change in one line at the door: no turn of the host comes between them.
    let proofs = door::fresh_proofs_as(&c.door, &lead.key(), 1);
    let (name, proof) = proofs.unwrap().remove(0);
    let mut post = c.post(&room, "taken in", json!([]));
    let continues = json!({"head": null, "continues": opening});
    post["placing"] = with(&post["placing"], continues);
    let rule = c.owner("setting.read", json!("talk.carry"))["value"].to_string();
    let rule: Value = serde_json::from_str(&rule.replace(text(&lead.id), text(&next.id))).unwrap();
    let calls = json!({"calls": [
        {"verb": "talk.turn.post", "place": c.place, "args": post, "call": name, "as": proof},
        {"verb": "setting.set", "place": c.place, "args": {"key": "talk.carry", "place": "Vault", "value": rule}, "call": door::fresh_name()},
        {"verb": "scope.remove_from_room", "place": c.place, "args": {"room": room, "who": lead.id}, "call": door::fresh_name()},
    ]});
    let answers = c.ask("calls", calls)["result"]["answers"].take();
    let done = json!({"result": {"answer": "done"}});
    shows!(answers, [done, done, done]);
    let revision = &answers[1]["result"]["receipt"]["acts"][0];
    refuses!(c.owner_refused(HAND, hand(&kept, revision)) => "gpu.report_conflict");
    let seen = c.owner("gpu.order.status", json!({"order": order}));
    shows!(seen, {"report": {"Received": kept}});
    assert_eq!(page(&c, &next, Value::Null, 16)["items"], json!([]));

    c.enters(&room, &lead);
    let first = c.carries(&room, &lead, &[]);
    let (order, record) = called_off(&c, "handed over");
    let report = record["report"].clone();
    refuses!(c.refused(&lead, HAND, hand(&report, &first)) => "grant.missing_power");
    let revision = c.carries(&room, &next, &[]);
    refuses!(c.owner_refused(HAND, hand(&report, &first)) => "gpu.report_denied");
    for sealed in [&lead, &next] {
        assert_eq!(page(&c, sealed, Value::Null, 16)["items"], json!([]));
    }
    for _ in 0..2 {
        assert_eq!(c.owner(HAND, hand(&report, &revision)), report);
    }
    let back = json!({"from": next.id, "to": lead.id});
    let back = with(&hand(&report, &revision), back);
    refuses!(c.owner_refused(HAND, back) => "gpu.report_conflict");
    let named = json!({"order": order});
    refuses!(c.refused(&lead, "gpu.order.status", named.clone()) => "gpu.report_denied");
    refuses!(c.refused(&lead, "gpu.result.read", named) => "gpu.result_denied");

    c.home.close();
    let path = c.machine.keys().join("report-intake.json");
    let journal = || -> Value { serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap() };
    let mut stale = journal();
    stale["entries"][text(&report)] = json!({"report": report, "order": order, "place": c.place, "lead": lead.id, "opening": opening, "receipt": id("stale"), "intake_act": null});
    std::fs::write(&path, stale.to_string()).unwrap();
    c.home.open();
    shows!(page(&c, &next, Value::Null, 16), {"items": [{"report": report}]});
    let entries = wait_for("the journal", || {
        let entries = journal()["entries"].take();
        entries.get(text(&report)).is_none().then_some(entries)
    });
    assert!(entries[text(&kept)]["intake_act"].is_string());
    let leaves = json!({"room": room, "who": next.id});
    c.owner("scope.remove_from_room", leaves);
    assert_eq!(page(&c, &next, Value::Null, 16)["items"], json!([]));
}

/// A retry that finds no room says so, though the first attempt's settled hold is still shown; it is the line's cap
/// or the person's own that is short.
#[test]
fn retry_placement_reports_cap_full_despite_prior_settled_booking() {
    let c = Company::open(linked);
    c.ample();
    let ticket = c.ticket(&c.team, "retried", 8_000, |pin, order| {
        pin["retry_safe"] = json!(true);
        order["retry_on"] = json!(["gpu.exited"]);
    });
    let order = c.order_of(&c.team, &ticket);
    let attempt = c.running(&order);
    let hold = status(&c, &order)["reservation"].take();
    c.finish(attempt, 1, 200);
    let is = |field: &str, value: &str| (status(&c, &order)[field] == value).then_some(());
    c.until("the wait", || is("reason", "gpu.retry_not_before"));
    c.set("gpu.offer.stale_after_ms", json!({"Int": 600_000}));
    let (period_ms, first) = (900_000, None);
    let seldom = Trigger::Every { period_ms, first }.to_value();
    c.set("gpu.loop.serve_every", json!(seldom));
    c.passes(2);
    c.cap(1);
    c.machine.later(35_000);
    c.until("the second placement", || is("phase", "PlacedNoAttempt"));
    let expect = |reason: Value| {
        let seen = json!({"reason": reason, "reservation": hold, "maximum": 8, "latest": null});
        shows(&status(&c, &order), seen);
    };
    expect(json!("gpu.cap_full"));
    c.cap(9);
    expect(Value::Null);
    c.sign("short", vec![c.limit(Some(&c.team.lead), 3)]);
    expect(json!("gpu.cap_full"));
    assert_eq!(c.unit.launches().len(), 1);
}

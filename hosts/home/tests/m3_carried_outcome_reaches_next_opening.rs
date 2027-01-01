//! What became of a lead's requests, jobs and asks wakes that lead and stands in its next opening, once: carried
//! into the room by the carrier, never as the Owner's word, and shown again until a turn of the lead's is complete.
// Carrying runs a shell turn under the Linux clock's private PID namespace.
#![cfg(target_os = "linux")]
use host_node::clock::handoff::{Outcome, Request, Status};
use proofs_host::program::{kit_env, text};
use proofs_host::seats::clock::{Carrying, Clock};
use proofs_host::seats::key_of;
use proofs_host::shows;
use serde_json::{Value, json};

const KINDS: [&str; 3] = ["fetch", "queue-order", "picture"];
const ANSWER: &str = "an answer in the room";
/// A lead that keeps its opening and ends its turn, or breaks off while the test says so.
const HARNESS: &str = "cat > \"../prompt-$ONEIRON_SESSION\"
if test -f ../interrupt; then exit 1; fi; echo 'Read the outcome.'\n";

/// The lead's kit asks for full ids, and so do the starts the clock runs with it: an opening is held against the ids
/// of the items and of the turns.
fn carrying(kinds: &[&str]) -> Carrying {
    let l = Carrying::to(kinds, HARNESS);
    kit_env(&l.home.file("new/.mcp.json"), "ONEIRON_REPLY_VIEW", "whole");
    l
}

/// One that works on until the test lets it go.
const BUSY: &str =
    "cat > /dev/null; touch ../at-work; until test -f ../leave; do sleep 0.1; done; echo Done.\n";

/// The clock runs, and each receiver has accepted the request of its kind.
fn accepted(l: &Carrying) -> (Clock, Vec<Value>) {
    let request = |kind| {
        l.home
            .asks_for(&l.team.lead, kind, &format!("The words of {kind}"))
    };
    let requests = KINDS.iter().map(|kind| request(kind)).collect();
    l.home.wakes("resumed");
    let mut clock = l.start();
    clock.until("every request", || l.all_accepted());
    assert_eq!(l.home.wake(&l.team)["takes"], 0);
    (clock, requests)
}

/// The `n`th turn of the lead's, woken for this reason and ended so: what it was shown.
fn opening(l: &Carrying, clock: &mut Clock, n: usize, reason: &str, complete: bool) -> String {
    let end = clock.until("a turn's end", || {
        l.home.clock_taken_ends().into_iter().nth(n - 1)
    });
    let won = &l.home.clock_events("won")[n - 1];
    shows!(won, {"reason": reason, "takes": n, "session": end["session"]});
    assert_eq!(end["outcome"] == "complete", complete, "{end}");
    let prompt = format!("prompt-{}", text(&end["session"]));
    std::fs::read_to_string(l.home.file(&prompt)).unwrap()
}

fn turns_of_the_carrier(l: &Carrying) -> Vec<Value> {
    let turns: Vec<Value> = proofs_host::program::read(&l.home.turns(&l.team.room, 64)["turns"]);
    let by_carrier = |turn: &Value| turn["row"]["author"] == l.team.carrier.id;
    turns.into_iter().filter(by_carrier).collect()
}

/// The opening shows the item's answer once, whole, as the carrier's turn to the lead: the turn's own words.
fn shown(l: &Carrying, opening: &str, item: &Value, mark: &str) -> String {
    let line = format!("- the answer to your request {}: turn ", text(item));
    assert_eq!(opening.matches(&line).count(), 1, "{opening}");
    let named = |turn: &Value| opening.contains(&format!("{line}{}", text(&turn["turn"])));
    let turn = turns_of_the_carrier(l).into_iter().find(named).unwrap();
    shows!(turn["row"], {"mark": mark, "addressed_to": [l.team.lead.id], "answers": null});
    let parts = turn["messages"].as_array().unwrap().iter();
    let words: String = parts.map(|message| text(&message["text"])).collect();
    let quoted = |line| opening.contains(&format!("  | {line}"));
    assert!(words.lines().all(quoted), "{opening}");
    assert!(!l.is_open(item));
    words
}

/// The same for an outcome of a receiver: its words are carried, and said not to be signed by the Owner.
fn carried(l: &Carrying, opening: &str, outcome: &Outcome) {
    let bound = &outcome.accepted.binding;
    let (item, kind) = (bound.key.item.to_hex(), &bound.key.kind);
    let words = shown(l, opening, &json!(item), "Carried");
    let (head, body) = words.split_once("\n\n").unwrap();
    let says = format!("answer to request {item} ({kind}, carried, not signed by the Owner): ");
    assert!(head.starts_with(&says), "{head}");
    let (from, answer) = (bound.handler.to_hex(), outcome.answer.to_hex());
    let status = &outcome.status;
    let whole = format!(
        "from {from} for {kind} {item} [{status:?}] {answer}\n{}",
        outcome.text
    );
    assert_eq!(body, whole);
}

/// A job that ended comes back by the carrier's one named call, and a second clock brings it no second time.
#[test]
fn job_outcome_returns_once_by_named_h7_call() {
    let l = carrying(&[]);
    let (home, team) = (&l.home, &l.team);
    let machine = json!({"kind": "Machine", "id": home.status["machine"]});
    home.give(machine, &["gpu.result.finish"]);
    // Keep `ticket`'s wait window and wish an absent warm input (as `Company::waiting_order`) so a
    // placement pass neither places nor gives up the order before `called_off` cancels it.
    let ticket = home.ticket(team, "a sum", 1_000, |_, order| {
        order["wishes"]["warm"] = json!([{"name": "held by no machine", "is_cache": false}]);
    });
    home.authorized(team, &ticket);
    let request = &ticket["target"]["request"];
    home.wakes("resumed");
    let mut clock = l.start();
    let order = clock.until("the order", || {
        let found = home.by(&team.lead, "gpu.order.by_key", key_of(request));
        (!found.is_null()).then(|| found["order"].clone())
    });
    let delivery = || {
        home.by(
            &team.carrier,
            "gpu.result.delivery",
            json!({"order": order}),
        )
    };
    assert!(delivery().is_null() && l.is_open(request));
    let record = home.called_off(team, &order);
    shows!(record, {"target": ticket["target"], "costs": []});
    let prompt = opening(&l, &mut clock, 1, "a job's end in the room", true);
    let (item, result) = (text(request), text(&record["handle"]));
    let words = format!("answer to request {item} (job): {result}\ngpu.cancelled");
    assert_eq!(shown(&l, &prompt, request, "JobEnd"), words);
    let report = delivery();
    let call = format!("job-end/{}/{}", text(&home.status["vault"]), text(&order));
    shows!(report, {"id": record["report"], "call": call});
    clock.stop();
    let mut again = l.start();
    again.idles();
    again.stop();
    assert_eq!((delivery(), turns_of_the_carrier(&l).len()), (report, 1));
    assert_eq!(home.wake(team)["takes"], 1);
}

/// Each outcome wakes the lead once and closes its own request alone. Looked up again it is no news; another answer
/// to the same request is.
#[test]
fn carried_answers_return_once_each_to_entry_lead() {
    let l = carrying(&KINDS);
    let (mut clock, requests) = accepted(&l);
    for (i, status) in [Status::Done, Status::Failed].into_iter().enumerate() {
        let words = format!("Result {i}: keep <literal> & $words");
        let outcome = l.peers[i].finishes(&requests[i], status, &words);
        carried(&l, &opening(&l, &mut clock, i + 1, ANSWER, true), &outcome);
        assert!(requests[i + 1..].iter().all(|later| l.is_open(later)));
    }
    clock.stop();
    let before = l.peers[0].heard().len();
    let mut next = l.start();
    next.until("a look-up", || l.peers[0].heard().get(before).cloned());
    assert_eq!(turns_of_the_carrier(&l).len(), 2);
    let more = l.peers[0].finishes(&requests[0], Status::Done, "More of the first");
    carried(&l, &opening(&l, &mut next, 3, ANSWER, true), &more);
    next.stop();
    assert_eq!(turns_of_the_carrier(&l).len(), 3);
}

/// An answer shown to a turn that broke off is shown again; one that could not wake the lead, for the hour's cap,
/// says so once and comes with the next; and what a complete turn read is not shown a third time.
#[test]
fn answer_reappears_until_complete_lead_turn_ends() {
    let l = carrying(&KINDS);
    l.home.wake_limits(1, 1);
    let interrupt = l.home.file("interrupt");
    std::fs::write(&interrupt, "").unwrap();
    let (mut clock, requests) = accepted(&l);
    let first = l.peers[0].finishes(&requests[0], Status::Done, "The first");
    carried(&l, &opening(&l, &mut clock, 1, ANSWER, false), &first);
    std::fs::remove_file(interrupt).unwrap();
    let second = l.peers[1].finishes(&requests[1], Status::Failed, "The second");
    let capped = |event: &Value| event["rule"] == "cap";
    let refused = || l.home.clock_events("refused").into_iter().find(capped);
    let held = clock.until("the cap", refused)["due_token"].take();
    clock.stop();
    let held = format!("Carrying held: cap ({}/", text(&held));
    l.home.wake_limits(1, 4);
    let mut next = l.start();
    let again = opening(&l, &mut next, 2, ANSWER, true);
    assert_eq!(again.matches(&held).count(), 1, "{again}");
    carried(&l, &again, &first);
    carried(&l, &again, &second);
    let third = l.peers[2].finishes(&requests[2], Status::Done, "The third");
    let later = opening(&l, &mut next, 3, ANSWER, true);
    next.stop();
    carried(&l, &later, &third);
    assert_eq!(later.matches("- the answer to your request ").count(), 1);
    assert!(!later.contains(&held), "{later}");
}

/// An ask of the Owner's is handed to nobody. Paused, the clock hands over nothing; resumed, each request once, bound
/// to its words and to the rule; and a carrier whose key is gone hands over nothing more.
#[test]
fn open_items_go_to_the_one_handler_the_rule_names() {
    let l = carrying(&KINDS);
    let (home, team) = (&l.home, &l.team);
    let ask = l.ask_owner();
    let words = "Handle this new request";
    let requests = KINDS.map(|kind| home.asks_for(&team.lead, kind, words));
    home.wakes("paused");
    let mut clock = l.start();
    clock.idles();
    assert!(l.peers.iter().all(|peer| peer.heard().is_empty()));
    home.wakes("resumed");
    clock.until("every request", || l.all_accepted());
    for ((peer, item), kind) in l.peers.iter().zip(&requests).zip(KINDS) {
        let [(accepted, told)] = &peer.accepted()[..] else {
            panic!("one item each")
        };
        let key = json!({"room": team.room, "kind": kind, "item": item});
        shows!(json!(accepted.binding), {"key": key, "asker": team.lead.id, "carrier": team.carrier.id, "handler": peer.seat});
        assert_eq!(told, words);
    }
    let key = json!({"person": team.carrier.id, "key": team.carrier.key().public()});
    home.owner("people.remove_key", key);
    let late = home.asks_for(&team.lead, "fetch", "Nobody carries this one");
    clock.idles();
    clock.stop();
    assert!(l.is_open(&late) && l.is_open(&ask));
    assert_eq!(l.peers[0].accepted().len(), 1);
}

/// What finishes while the clock is paused stays open and wakes nobody; after the resume each outcome comes once.
#[test]
fn outcomes_of_a_pause_come_once_after_the_resume() {
    let l = carrying(&KINDS);
    let (mut clock, requests) = accepted(&l);
    l.home.wakes("paused");
    clock.idles();
    let ends = l.peers.iter().zip(&requests).zip(KINDS);
    let outcomes: Vec<_> = ends
        .map(|((peer, item), kind)| peer.finishes(item, Status::Done, &format!("The {kind}")))
        .collect();
    clock.idles();
    assert!(turns_of_the_carrier(&l).is_empty());
    assert!(requests.iter().all(|item| l.is_open(item)));
    l.home.wakes("resumed");
    // Own the order: wait until every outcome is carried, taken by the clock, and its lead turn has ended,
    // before idling to confirm nothing wakes a second time.
    clock.until("every outcome shown", || {
        if !requests.iter().all(|item| !l.is_open(item)) {
            return None;
        }
        let wake = l.home.wake(&l.team);
        let takes = wake["takes"].as_u64()?;
        (takes > 0
            && wake["line"] == "nothing due"
            && l.home.clock_taken_ends().len() as u64 == takes)
            .then_some(())
    });
    clock.idles();
    clock.stop();
    let ends = l.home.clock_taken_ends();
    assert_eq!(l.home.wake(&l.team)["takes"], ends.len());
    let prompt = |end: &Value| {
        let name = format!("prompt-{}", text(&end["session"]));
        std::fs::read_to_string(l.home.file(&name)).unwrap()
    };
    let shown: String = ends.iter().map(prompt).collect();
    outcomes
        .iter()
        .for_each(|outcome| carried(&l, &shown, outcome));
    assert_eq!(turns_of_the_carrier(&l).len(), KINDS.len());
}

/// Two tickets a lead leaves during one turn are two orders after it, and a second clock makes no third.
#[test]
fn two_tickets_left_during_a_turn_become_two_orders() {
    let l = Carrying::to(&[], BUSY);
    let (home, team) = (&l.home, &l.team);
    home.wakes("resumed");
    let wake = ("observation", "wake not before 1", "Review these two sums");
    home.note_by(&team.lead, wake.0, wake.1, wake.2, &["wake"]);
    let mut clock = l.start();
    let at_work = home.file("at-work");
    clock.until("the turn", || at_work.exists().then_some(()));
    let tickets = ["alpha", "beta"].map(|label| {
        let ticket = home.ticket(team, label, 1_000, |_, order| order["wait"] = json!("No"));
        home.authorized(team, &ticket);
        ticket
    });
    let orders = || home.by(&team.lead, "gpu.order.list", Value::Null);
    let count = || orders().as_array().unwrap().len();
    assert_eq!(count(), 0);
    std::fs::write(home.file("leave"), "").unwrap();
    clock.until("both orders", || (count() == 2).then_some(()));
    clock.stop();
    let of_each = || {
        tickets.each_ref().map(|ticket| {
            let key = key_of(&ticket["target"]["request"]);
            home.by(&team.lead, "gpu.order.by_key", key)["order"].take()
        })
    };
    let made = of_each();
    assert!(made[0].is_string() && made[1].is_string() && made[0] != made[1]);
    let mut again = l.start();
    again.idles();
    again.stop();
    assert_eq!((of_each(), count()), (made, 2));
}

/// A request stays with the one who accepted it when the Owner's rule names another later: it is looked up there, and
/// the other hears nothing of it.
#[test]
fn a_changed_route_keeps_an_earlier_acceptance() {
    let l = Carrying::to(&["fetch", "picture"], HARNESS);
    let (lead, [first, second]) = (&l.team.lead, &l.peers[..]) else {
        panic!("two receivers")
    };
    l.home.asks_for(lead, "fetch", "Look in the archive");
    l.home.wakes("resumed");
    let one = || (!first.accepted().is_empty()).then_some(());
    let mut clock = l.start();
    clock.until("the acceptance", one);
    clock.stop();
    let (accepted, before) = (first.accepted(), first.heard().len());
    let turned = [("fetch", &second.seat), ("picture", &first.seat)];
    l.home.carries(&l.team.room, lead, &turned);
    let mut next = l.start();
    let asked = next.until("a look-up", || first.heard().get(before).cloned());
    next.idles();
    next.stop();
    assert_eq!(asked, Request::Lookup(accepted[0].0.binding.key.clone()));
    assert_eq!(first.accepted(), accepted);
    assert!(second.heard().is_empty());
}

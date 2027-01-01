//! A task attempt can send each step once, even across a held move and a reopen.
use host_home::linked::linked;
use proofs_host::kit::list;
use proofs_host::program::{Seat, output, read, task, text, with, word};
use proofs_host::seats::{Served, id};
use proofs_host::{Answer, Build, Opening, Route, Service, refuses, shows};
use serde_json::{Value, json};

const HOST: &str = "own.invalid";
const BRIEF: &str = "copper lantern brief";
type Run<'a> = (&'a Value, &'a Value);
type Reply = &'static str;
const APPROVE: Reply = "ApproveOnce";

struct Scene {
    home: Served,
    model: Service,
    holder: Seat,
}

/// A home whose one chat model is a local server; `says` answers each request's body.
pub(crate) fn chat_home(
    packs: &str,
    says: impl Fn(&str) -> String + Send + Sync + 'static,
    change: impl Fn(&mut Opening) + Send + 'static,
) -> (Served, Service) {
    let route = Route::new("POST", "/v1/chat/completions", move |request| {
        let content = says(&String::from_utf8_lossy(&request.body));
        let answer = json!({
            "id": "1", "object": "chat.completion", "model": "m",
            "choices": [{"index": 0, "finish_reason": "stop",
                "message": {"role": "assistant", "content": content}}]
        });
        Answer::new(200, answer.to_string())
    });
    let model = Service::start(vec![route]);
    let network = Build::default().reaching(HOST, &model).network;
    let home = Served::changed(linked, packs, move |opening| {
        opening.network = network.clone();
        change(opening);
    });
    home.never_ask();
    home.set("wire_chat.own_server", json!({"Text": HOST}));
    home.offers("own", "Free", false);
    home.owner(
        "model.season.put",
        json!({"name": "latest", "roles": {"chat": ["own"]}, "replaced": null}),
    );
    home.owner("model.here.report", Value::Null);
    (home, model)
}

fn scene(grant: Value) -> Scene {
    let packs = "notes talk tasks model wire_chat agentdef board recall loop dispatch fold";
    let (home, model) = chat_home(packs, |_| "```".into(), |_| ());
    let holder = home.seat("holder");
    home.member(&holder);
    home.give(holder.holder(), &["dispatch.wake"]);
    home.give_at(&home.place, holder.holder(), &["dispatch.advance"], grant);
    Scene {
        home,
        model,
        holder,
    }
}

impl Scene {
    fn taken(&self, place: &Value, line: &str) -> (Value, Value, Value) {
        let brief = with(&task(line)["brief"], json!({"objective": BRIEF}));
        let task = self
            .home
            .task(place, line, Some(&self.holder), json!({"brief": brief}));
        let (attempt, cause) = self.take(place, &task);
        (task, attempt, cause)
    }

    fn take(&self, place: &Value, task: &Value) -> (Value, Value) {
        let args = json!({"task": task});
        let taken = self
            .home
            .call_as(&self.holder, place, "tasks.take", args.clone());
        shows!(taken, {"result": {"answer": "done", "output": {"task": task, "state": "Taken"}}});
        let attempt = &taken["result"]["output"]["attempt"];
        assert!(attempt.is_string(), "{taken}");
        let live = self.home.owner_at(place, "tasks.get", args);
        shows!(live, {"task": task, "holder": self.holder.id, "attempt": attempt});

        // The owner's assignment survives give_back, so even a retake adds only the acceptance.
        let mut facts = list(&taken["result"]["receipt"]["changed"])
            .iter()
            .filter(|key| key["table"] == "tasks.fact");
        let fact = facts.next().expect("an acceptance in the receipt");
        assert!(facts.next().is_none(), "{taken}");
        (attempt.clone(), json!({"kind": "tasks.fact", "row": fact}))
    }

    fn wake(&self, (place, cause): Run) -> Value {
        let args = json!({
            "agent": self.holder.id, "cause": cause,
            "line": null, "class": null, "job": null, "from": null
        });
        self.home
            .call_as(&self.holder, place, "dispatch.wake", args)
    }

    fn advance(&self, who: &Seat, (place, cause): Run, expected: u64, name: &str) -> Value {
        let args = json!({"cause": cause, "expected": expected});
        let call = json!({"verb": "dispatch.advance", "place": place, "args": args, "call": name});
        self.home.tell_as(who, call)
    }

    fn advanced(&self, run: Run, expected: u64, mut answer: impl FnMut(&str) -> Reply) -> Value {
        let home = &self.home;
        let name = format!("{expected} at {}", home.machine.now());
        home.until("the end of the advance", || {
            let told = self.advance(&self.holder, run, expected, &name);
            if told["result"]["answer"] != "held" {
                return Some(told);
            }
            for ask in list(&home.owner("checkin.open_asks", Value::Null)) {
                let reply = answer(text(&ask["verb"]));
                let args = json!({
                    "ask": ask["ask"], "effect": ask["effect"],
                    "reply": reply, "proof": "ConfirmByHand"
                });
                home.owner("checkin.answer", args);
            }
            None
        })
    }

    fn refused(&self, who: &Seat, run: Run, expected: u64) -> String {
        self.home.machine.later(1);
        let name = format!("refused at {}", self.home.machine.now());
        word(&self.advance(who, run, expected, &name)).to_owned()
    }
}

fn landed(told: &Value, landed: u64) -> &Value {
    shows!(told, {"result": {"answer": "done", "output": {"landed": landed}}});
    &told["result"]["output"]
}

#[test]
fn holder_enters_the_real_seat() {
    let mut s = scene(json!("Ordinary"));
    let place = s.home.place.clone();
    let (holder, other) = (&s.holder, s.home.seat("other"));
    s.home.member(&other);
    s.home
        .grant_of(&other, "dispatch.wake dispatch.advance", json!({}));
    let (task, attempt, cause) = s.taken(&place, "copper lantern");
    let run = (&place, &cause);
    refuses!(s.refused(holder, run, 0) => "dispatch.not_woken");
    let woken = output(s.wake(run));
    assert!(woken["wake"].is_string());
    assert_eq!(output(s.wake(run)), woken);
    refuses!(s.refused(&other, run, 0) => "dispatch.not_woken");
    s.home.refused(holder, "dispatch.cursor.move", Value::Null);

    let first = landed(&s.advanced(run, 0, |_| APPROVE), 1)["run"].clone();
    refuses!(s.refused(holder, run, 0) => "dispatch.expected_mismatch");
    assert_eq!(s.model.seen().len(), 0);
    s.home.always_ask_about("model.request_sent");
    let held = s.advance(holder, run, 1, "send");
    assert_eq!(held["result"]["answer"], "held", "{held}");
    refuses!(s.refused(holder, run, 1) => "dispatch.run_busy");
    s.home.reopen();
    refuses!(s.refused(holder, run, 1) => "dispatch.run_busy");
    s.home.confirm_the_open_ask();
    let sent = s.home.until("the send", || {
        let told = s.advance(holder, run, 1, "send");
        (told["result"]["answer"] != "held").then_some(told)
    });
    let wait: u64 = read(&landed(&sent, 2)["seat"]["end"]["Parked"]["after_ms"]);
    let heard = s.model.seen();
    assert_eq!(heard.len(), 1);
    let words = std::str::from_utf8(&heard[0].body).unwrap();
    assert_eq!(words.matches(BRIEF).count(), 1, "{words}");
    refuses!(s.refused(holder, run, 2) => "dispatch.not_due");
    s.home.machine.later(wait);
    landed(&s.advanced(run, 2, |_| APPROVE), 3);
    assert_eq!(s.model.seen().len(), 1);

    let give_back = json!({"task": task, "text": "once more", "attempt": attempt});
    s.home.by(holder, "tasks.give_back", give_back);
    let (_, second) = s.take(&place, &task);
    refuses!(s.refused(holder, run, 3) => "dispatch.stale_attempt");
    output(s.wake((&place, &second)));
    let opened = s.advanced((&place, &second), 0, |_| APPROVE);
    assert_ne!(landed(&opened, 1)["run"], first);
}

#[test]
fn hold_fixes_prepare_settlement_and_enclosing_place() {
    let s = scene(json!({"Proposal": {"end": "Never"}}));
    let place = &s.home.place;
    let (_, _, kept) = s.taken(place, "kept");
    let (lost_task, lost_attempt, lost) = s.taken(place, "lost");
    let (_, _, denied) = s.taken(place, "denied");
    for cause in [&kept, &lost, &denied] {
        output(s.wake((place, cause)));
    }
    s.home.always_ask_about("dispatch.run_rows");
    let mut asked_to_move = false;
    let told = s.advanced((place, &kept), 0, |verb| {
        asked_to_move |= verb == "dispatch.cursor.move";
        APPROVE
    });
    landed(&told, 1);
    assert!(asked_to_move);

    let told = s.advanced((place, &lost), 0, |_| {
        let args = json!({"task": lost_task, "text": "not mine", "attempt": lost_attempt});
        s.home.by(&s.holder, "tasks.give_back", args);
        APPROVE
    });
    assert_eq!(word(&told), "dispatch.stale_attempt");

    s.home.always_ask_about("loop.step_rows");
    let deny = |verb: &str| match verb {
        "loop.seat.run" => "Deny",
        _ => APPROVE,
    };
    for expected in ["gate.ask_denied", "dispatch.run_ended"] {
        let told = s.advanced((place, &denied), 0, deny);
        assert_eq!(word(&told), expected);
    }
    assert_eq!(s.model.seen().len(), 0);

    let s = scene(json!("Ordinary"));
    let wide = &s.home.place;
    let narrow = with(wide, json!({"relationship": {"One": id("a room")}}));
    let (_, _, cause) = s.taken(&narrow, "in the room");
    let outside = (wide, &cause);
    let inside = (&narrow, &cause);
    assert_eq!(word(&s.wake(outside)), "dispatch.not_holder");
    output(s.wake(inside));
    refuses!(s.refused(&s.holder, outside, 0) => "dispatch.not_woken");
    landed(&s.advanced(inside, 0, |_| APPROVE), 1);
    refuses!(s.refused(&s.holder, outside, 1) => "dispatch.not_woken");
}

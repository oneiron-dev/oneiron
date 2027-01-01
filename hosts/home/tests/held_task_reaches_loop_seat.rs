//! A task attempt can send each step once, even across a held move and a reopen.
use core_gate::core_body::part_a::memory::SeenRow;
use core_pack_api::base::hex;
use host_home::linked::linked;
use pack_tasks::facts::Fact;
use pack_tasks::forms::FactRow;
use proofs_host::kit::list;
use proofs_host::program::{Seat, output, read, text, with, word};
use proofs_host::seats::{Served, id};
use proofs_host::{Answer, Build, Route, Service};
use proofs_host::{refuses, shows};
use serde_json::{Value, json};

/// The host of the provider the offer `own` is made at.
const HOST: &str = "own.invalid";
const BRIEF: &str = "copper lantern brief";

struct Scene {
    home: Served,
    model: Service,
    holder: Seat,
}

/// A holder with the powers of the dispatch, and a model whose every answer is one the loop cannot read. A holder who
/// `proposes` has each advance held for the Owner's yes.
fn scene(proposes: bool) -> Scene {
    let answer = json!({"id": "1", "object": "chat.completion", "model": "m", "choices": [{"index": 0, "message": {"role": "assistant", "content": "```"}, "finish_reason": "stop"}]});
    let route = Route::new("POST", "/v1/chat/completions", move |_| {
        Answer::new(200, answer.to_string())
    });
    let model = Service::start(vec![route]);
    let network = Build::default().reaching(HOST, &model).network;
    let packs = "notes talk tasks model wire_chat agentdef board recall loop dispatch fold";
    let home = Served::changed(linked, packs, move |opening| {
        opening.network = network.clone()
    });
    home.never_ask();
    home.set("wire_chat.own_server", json!({"Text": HOST}));
    home.offers("own", "Free", false);
    home.owner(
        "model.season.put",
        json!({"name": "latest", "roles": {"chat": ["own"]}, "replaced": null}),
    );
    home.owner("model.here.report", Value::Null);
    let holder = home.seat("holder");
    home.member(&holder);
    home.give(holder.holder(), &["dispatch.wake"]);
    let kind = if proposes {
        json!({"Proposal": {"end": "Never"}})
    } else {
        json!("Ordinary")
    };
    home.give_at(&home.place, holder.holder(), &["dispatch.advance"], kind);
    Scene {
        home,
        model,
        holder,
    }
}

impl Scene {
    fn taken(&self, place: &Value, line: &str) -> (Value, Value, Value) {
        let brief = json!({"brief": {"objective": BRIEF, "intent": "", "limits": [], "read_first": [], "done_means": [], "ask_when": []}});
        let task = self.home.task(place, line, Some(&self.holder), brief);
        let (attempt, cause) = self.take(place, &task);
        (task, attempt, cause)
    }

    fn take(&self, place: &Value, task: &Value) -> (Value, Value) {
        let taken = self
            .home
            .call_as(&self.holder, place, "tasks.take", json!({"task": task}));
        let changed = list(&taken["result"]["receipt"]["changed"]);
        let attempt = &taken["result"]["output"]["attempt"];
        assert!(attempt.is_string(), "{taken}");
        // A retake can add an assignment as well as the new acceptance.
        let mut accepted = changed
            .iter()
            .filter(|key| key["table"] == "tasks.fact")
            .filter(|key| {
                let row = self
                    .home
                    .owner_act(place, "memory.read_row", (*key).clone());
                let bytes = hex::decode_vec(text(&row["output_raw"])).unwrap();
                let row = proofs_host::decode::<Option<SeenRow>>(&bytes).unwrap().row;
                let fact: FactRow = row.read_in_form().unwrap();
                assert_eq!(fact.task, read(task));
                matches!(fact.fact, Fact::Accepted{attempt:id,..} if id == read(attempt))
            });
        let fact = accepted.next().expect("accepted task receipt");
        assert!(accepted.next().is_none());
        (attempt.clone(), json!({"kind":"tasks.fact","row":fact}))
    }

    fn wake(&self, place: &Value, cause: &Value) -> Value {
        self.home.call_as(&self.holder, place, "dispatch.wake", json!({"agent": self.holder.id, "cause": cause, "line": null, "class": null, "job": null, "from": null}))
    }

    /// One telling, under this name, of the advance of the run that this cause has at this place.
    fn advance(&self, who: &Seat, run: Run, expected: u64, name: &str) -> Value {
        self.home.tell_as(who, json!({"verb": "dispatch.advance", "place": run.0, "args": {"cause": run.1, "expected": expected}, "call": name}))
    }

    /// The holder's, told until it waits no more; `answers` replies to the Owner's open ask of each verb.
    fn advanced(&self, run: Run, expected: u64, mut answers: impl FnMut(&str) -> Reply) -> Value {
        let (home, name) = (
            &self.home,
            format!("{expected} at {}", self.home.machine.now()),
        );
        home.until("the end of the advance", || {
            let told = self.advance(&self.holder, run, expected, &name);
            if told["result"]["answer"] != "held" {
                return Some(told);
            }
            for ask in list(&home.owner("checkin.open_asks", Value::Null)) {
                let reply = answers(text(&ask["verb"]));
                home.owner("checkin.answer", json!({"ask": ask["ask"], "effect": ask["effect"], "reply": reply, "proof": "ConfirmByHand"}));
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

/// A place, and what the holder woke on there.
type Run<'a> = (&'a Value, &'a Value);
type Reply = &'static str;

fn yes(_: &str) -> Reply {
    "ApproveOnce"
}

fn landed(told: &Value, landed: u64) -> &Value {
    shows!(told, {"result": {"answer": "done", "output": {"landed": landed}}});
    &told["result"]["output"]
}

#[test]
fn holder_enters_the_real_seat() {
    let mut s = scene(false);
    let place = s.home.place.clone();
    let (holder, other) = (s.holder.clone(), s.home.seat("other"));
    s.home.member(&other);
    s.home
        .grant_of(&other, "dispatch.wake dispatch.advance", json!({}));
    let (task, attempt, cause) = s.taken(&place, "copper lantern");
    let run = (&place, &cause);
    refuses!(s.refused(&holder, run, 0) => "dispatch.not_woken");
    let woken = s.wake(&place, &cause)["result"]["output"].take();
    assert!(woken["wake"].is_string());
    assert_eq!(s.wake(&place, &cause)["result"]["output"], woken);
    refuses!(s.refused(&other, run, 0) => "dispatch.not_woken");
    s.home.refused(&holder, "dispatch.cursor.move", Value::Null);

    // Opened first, then sent: the send waits for the Owner, over a reopen, and nobody passes it meanwhile.
    let first = landed(&s.advanced(run, 0, yes), 1)["run"].clone();
    refuses!(s.refused(&holder, run, 0) => "dispatch.expected_mismatch");
    assert_eq!(s.model.seen().len(), 0);
    s.home.always_ask_about("model.request_sent");
    let held = s.advance(&holder, run, 1, "send");
    assert_eq!(held["result"]["answer"], "held", "{held}");
    refuses!(s.refused(&holder, run, 1) => "dispatch.run_busy");
    s.home.reopen();
    refuses!(s.refused(&holder, run, 1) => "dispatch.run_busy");
    s.home.confirm_the_open_ask();
    let sent = s.home.until("the send", || {
        let told = s.advance(&holder, run, 1, "send");
        (told["result"]["answer"] != "held").then_some(told)
    });
    let wait: u64 = read(&landed(&sent, 2)["seat"]["end"]["Parked"]["after_ms"]);
    let heard = s.model.seen();
    assert_eq!(heard.len(), 1);
    let words = std::str::from_utf8(&heard[0].body).unwrap();
    assert_eq!(words.matches(BRIEF).count(), 1, "{words}");
    refuses!(s.refused(&holder, run, 2) => "dispatch.not_due");
    s.home.machine.later(wait);
    landed(&s.advanced(run, 2, yes), 3);
    assert_eq!(s.model.seen().len(), 1);

    // Given back and taken again: the first try's cause is stale, the second has a run of its own.
    let give_back = json!({"task": task, "text": "once more", "attempt": attempt});
    s.home.by(&holder, "tasks.give_back", give_back);
    let (_, second) = s.take(&place, &task);
    refuses!(s.refused(&holder, run, 3) => "dispatch.stale_attempt");
    s.wake(&place, &second);
    let opened = s.advanced((&place, &second), 0, yes);
    assert_ne!(landed(&opened, 1)["run"], first);
}

#[test]
fn hold_fixes_prepare_settlement_and_enclosing_place() {
    let s = scene(true);
    let place = s.home.place.clone();
    let holder = &s.holder;
    let (_, _, kept) = s.taken(&place, "kept");
    let (lost_task, lost_attempt, lost) = s.taken(&place, "lost");
    let (_, _, denied) = s.taken(&place, "denied");
    for cause in [&kept, &lost, &denied] {
        assert!(s.wake(&place, cause)["result"].is_object());
    }
    // The act that prepares the step waits for the Owner, and the step is taken when he says yes.
    s.home.always_ask_about("dispatch.run_rows");
    let mut asked = vec![];
    let told = s.advanced((&place, &kept), 0, |verb| {
        asked.push(verb.to_owned());
        "ApproveOnce"
    });
    landed(&told, 1);
    assert!(
        asked.iter().any(|verb| verb == "dispatch.cursor.move"),
        "{asked:?}"
    );
    // Given back while it waits: the yes comes too late.
    let told = s.advanced((&place, &lost), 0, |_| {
        let args = json!({"task": lost_task, "text": "not mine", "attempt": lost_attempt});
        output(s.home.call_as(holder, &place, "tasks.give_back", args));
        "ApproveOnce"
    });
    assert_eq!(word(&told), "dispatch.stale_attempt");
    // The seat itself is refused: that word is the act's, and the run has ended.
    s.home.always_ask_about("loop.step_rows");
    let deny = |verb: &str| match verb {
        "loop.seat.run" => "Deny",
        _ => "ApproveOnce",
    };
    for word in ["gate.ask_denied", "dispatch.run_ended"] {
        let told = s.advanced((&place, &denied), 0, deny);
        assert_eq!(self::word(&told), word);
    }
    assert_eq!(s.model.seen().len(), 0);

    // A task in a room of the place: its holder has no run in the place around it.
    let s = scene(false);
    let wide = s.home.place.clone();
    let narrow = with(&wide, json!({"relationship": {"One": id("a room")}}));
    let (_, _, cause) = s.taken(&narrow, "in the room");
    assert_eq!(word(&s.wake(&wide, &cause)), "dispatch.not_holder");
    assert!(s.wake(&narrow, &cause)["result"].is_object());
    refuses!(s.refused(&s.holder, (&wide, &cause), 0) => "dispatch.not_woken");
    landed(&s.advanced((&narrow, &cause), 0, yes), 1);
    refuses!(s.refused(&s.holder, (&wide, &cause), 1) => "dispatch.not_woken");
}

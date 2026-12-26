//! Since when a timer is in its state, as the app reads it: at the WebSocket door on loopback, under a device key of
//! the Owner's. The home's clock is the test's: a minute passes before each call and none within one, so no two acts
//! have one moment, and each read comes later than the act it tells of.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::rows::form;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::Want;
use host_node::door::ws_client::Wire;
use host_node::program::Linked;
use pack_timers::forms::State;
use pack_timers::{body, declaration, kinds, verbs};
use proofs_host::program::{Seat, program_is};
use proofs_host::seats::Served;
use proofs_host::{Steered, Steps};
use serde::Serialize;
use serde_json::{Value, json};
use std::net::TcpStream;
use std::sync::Arc;

const MINUTE: u64 = 60_000;

/// The first day of 2100: no timer here comes due.
const FAR_OFF: Moment = Moment(4_102_444_800_000);

/// How a timer is set, in the form its row had before it kept the moment of its state.
#[derive(Serialize)]
struct PlanBefore {
    origin: Id,
    armer: Id,
    when: Trigger,
    state: State,
    act: Id,
}

/// The app on its connection, and the home whose timers it calls.
struct App {
    wire: Wire<TcpStream>,
    owner: Seat,
    asked: u64,
    steps: Steps,
    home: Served,
}

impl App {
    fn open() -> App {
        program_is(env!("CARGO_BIN_EXE_host-node"));
        let steps = Steps::default();
        let steered = steps.clone();
        let home = Served::changed(Linked::default, "", move |opening| {
            let body = Steered::new(body(), steered.clone());
            opening.compiled.push(declaration());
            opening.bodies.push(Arc::new(body));
            opening.forms.push(pack_timers::forms);
        });
        home.install("timers");
        let owner = home.owner_key("app");
        // The Gate binds no key on a connection that was asked for no later than it opened.
        home.machine.later(MINUTE);
        let wire = home.connect_ws(&owner, &home.ws_door(), Some("https://app.example"));
        App {
            wire,
            owner,
            asked: 0,
            steps,
            home,
        }
    }

    /// One call, done: its moment and its output.
    fn call(&mut self, verb: Name, args: Value) -> (u64, Value) {
        self.home.machine.later(MINUTE);
        self.asked += 1;
        let call = json!({"verb": verb, "args": args, "place": self.home.place}).to_string();
        let line = self
            .wire
            .call(&self.owner.key(), self.asked, call.as_bytes());
        let mut answer: Value =
            serde_json::from_slice(&line.expect("the door answers")).expect("a line of JSON");
        assert_eq!(answer["result"]["answer"], "done", "{verb}: {answer}");
        let output = answer["result"]["output"].take();
        (self.home.machine.now(), output)
    }

    /// A new timer: the moment it is armed, and its id.
    fn arm(&mut self) -> (u64, Value) {
        let args = json!({"words": "water the lemon tree", "when": {"At": FAR_OFF}});
        let (armed, mut set) = self.call(verbs::ARM, args);
        (armed, set["timer"].take())
    }

    /// The timer paused, resumed or disarmed: the moment of that act.
    fn turn(&mut self, verb: Name, timer: &Value) -> u64 {
        self.call(verb, json!({ "timer": timer })).0
    }

    /// The timer given another `when`, which leaves it in its state.
    fn put_off(&mut self, timer: &Value) {
        let when = json!({"At": FAR_OFF.0 + 1});
        let args = json!({"timer": timer, "words": null, "when": when});
        self.call(verbs::CHANGE, args);
    }

    fn read(&mut self, timer: &Value) -> Value {
        self.call(verbs::READ, json!({ "timer": timer })).1
    }

    /// The timer's own read and the list of its place both hand it in `state` since that moment, or name no moment.
    #[track_caller]
    fn shows(&mut self, timer: &Value, state: &str, since: Option<u64>) {
        let read = self.read(timer);
        assert_eq!(read["state"], state);
        assert_eq!(read.get("since"), Some(&json!(since)));
        let (_, list) = self.call(verbs::LIST, Value::Null);
        assert_eq!(list["timers"], json!([read]));
    }
}

#[test]
fn arm_then_pause_hands_the_pauses_moment_and_resume_hands_the_resumes() {
    let mut app = App::open();
    let (armed, timer) = app.arm();
    app.shows(&timer, "Armed", Some(armed));

    let paused = app.turn(verbs::PAUSE, &timer);
    app.shows(&timer, "Paused", Some(paused));
    // Paused once more and set to another `when`, it is in no other state than before.
    app.turn(verbs::PAUSE, &timer);
    app.put_off(&timer);
    app.shows(&timer, "Paused", Some(paused));

    let resumed = app.turn(verbs::RESUME, &timer);
    app.shows(&timer, "Armed", Some(resumed));

    // A disarmed one is on no list: its own read says since when.
    let disarmed = app.turn(verbs::DISARM, &timer);
    assert_eq!(app.read(&timer)["since"], disarmed);
}

#[test]
fn a_timer_written_before_hands_no_moment() {
    let mut app = App::open();
    app.steps.next(verbs::ARM, |call| {
        let mut answer = call.answer()?;
        let plan = PlanBefore {
            origin: call.cx.act,
            armer: call.cx.actor.id,
            when: Trigger::At(FAR_OFF),
            state: State::Armed,
            act: call.cx.act,
        };
        for want in &mut answer.batch.wants {
            if let Want::Put(row) = want
                && row.kind == kinds::PLAN
            {
                row.body = form::encode(&plan).expect("a plan encodes");
            }
        }
        Ok(answer)
    });
    let (_, timer) = app.arm();
    app.shows(&timer, "Armed", None);
    // Its row is written again, and still nobody knows when it was armed.
    app.put_off(&timer);
    app.shows(&timer, "Armed", None);

    let paused = app.turn(verbs::PAUSE, &timer);
    app.shows(&timer, "Paused", Some(paused));
}

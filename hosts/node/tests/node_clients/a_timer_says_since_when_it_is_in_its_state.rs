use super::socket::Session;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::rows::form;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::Want;
use host_node::program::Linked;
use pack_timers::forms::State;
use pack_timers::{body, declaration, kinds, verbs};
use proofs_host::program::{output, program_is};
use proofs_host::seats::Served;
use proofs_host::{Steered, Steps};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::Arc;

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

fn timers() -> (Served, Steps) {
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

    (home, steps)
}

impl Session<'_> {
    fn timer(&mut self, verb: Name, args: Value) -> (u64, Value) {
        let value = output(self.call(&verb, args));
        (self.home.machine.now(), value)
    }
    fn arm(&mut self) -> (u64, Value) {
        let args = json!({"words": "water the lemon tree", "when": {"At": FAR_OFF}});
        let (armed, mut set) = self.timer(verbs::ARM, args);
        (armed, set["timer"].take())
    }

    fn turn(&mut self, verb: Name, timer: &Value) -> u64 {
        self.timer(verb, json!({ "timer": timer })).0
    }

    fn put_off(&mut self, timer: &Value) {
        let when = json!({"At": FAR_OFF.0 + 1});
        let args = json!({"timer": timer, "words": null, "when": when});
        self.timer(verbs::CHANGE, args);
    }

    fn read(&mut self, timer: &Value) -> Value {
        self.timer(verbs::READ, json!({ "timer": timer })).1
    }

    #[track_caller]
    fn shows(&mut self, timer: &Value, state: &str, since: Option<u64>) {
        let read = self.read(timer);
        assert_eq!(read["state"], state);
        assert_eq!(read.get("since"), Some(&json!(since)));
        let (_, list) = self.timer(verbs::LIST, Value::Null);
        assert_eq!(list["timers"], json!([read]));
    }
}

#[test]
fn arm_then_pause_hands_the_pauses_moment_and_resume_hands_the_resumes() {
    let (home, _) = timers();
    let mut app = Session::connect(&home, &home.owner_key("app"));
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
    assert_eq!(app.timer(verbs::LIST, Value::Null).1["timers"], json!([]));
}

#[test]
fn a_timer_written_before_hands_no_moment() {
    let (home, steps) = timers();
    let mut app = Session::connect(&home, &home.owner_key("app"));
    steps.next(verbs::ARM, |call| {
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

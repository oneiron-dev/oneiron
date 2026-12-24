//! The table of tasks on a [`Home`], and the hand-ins kept beside it: what a checked act names, and the moves that
//! bring a task to the state a test starts from.

use crate::program::{Home, Seat, shown};
use serde_json::{Value, json};

impl Home {
    /// What a checked act expects to stand, read now: the cut of the tasks and of the hand-ins of the home's world,
    /// and of one task its holder, its try and the hand-in that stands for that try.
    pub fn cuts(&self, task: Option<&Value>) -> Value {
        let tasks = self.owner("tasks.list", json!({"stamp_only": true}))["cut"].take();
        let hand_ins = self.owner("program.hand_in_cut", json!({"work": task}));
        let seen = task.map(|task| self.owner("tasks.get", json!({"task": task})));
        let of = |field: &str| seen.as_ref().map(|seen| seen[field].clone());
        let (holder, attempt, current) = (of("holder"), of("attempt"), &hand_ins["current"]);
        let stands = !current.is_null()
            && attempt.as_ref() == Some(&current["attempt"])
            && holder.as_ref() == Some(&current["holder"]);
        let hand_in = stands.then(|| &current["id"]);
        json!({"tasks": tasks, "program": hand_ins["cut"], "holder": holder, "attempt": attempt, "hand_in": hand_in})
    }

    /// A task anyone may take: its id.
    pub fn open_task(&self, line: &str) -> Value {
        self.task(&self.place, line, None, json!({"open_to_take": true}))
    }

    /// The seat takes the task: its try.
    pub fn takes(&self, seat: &Seat, task: &Value) -> Value {
        self.by(seat, "tasks.take", json!({"task": task}))["attempt"].take()
    }

    /// The seat hands in this head for the task: the proof that is kept.
    pub fn submits(&self, seat: &Seat, task: &Value, head: &str) -> Value {
        self.by(seat, "program.hand_in", hand_in(task, head))["proof"].take()
    }

    /// The seat's call is refused with this word, and no task and no hand-in of the home's world is changed.
    #[track_caller]
    pub fn refuses(&self, seat: &Seat, verb: &str, args: Value, word: &str) {
        let before = self.cuts(None);
        assert_eq!(self.refused(seat, verb, args), word, "{verb}");
        assert_eq!(
            self.cuts(None),
            before,
            "{verb} is refused and changes nothing"
        );
    }

    /// The seat's call is held, the Owner is asked for this act power, which the seat lacks, and no task and no hand-in
    /// of the home's world is changed.
    #[track_caller]
    pub fn held_for(&self, seat: &Seat, verb: &str, args: Value, power: &str) {
        let before = self.cuts(None);
        let answer = self.call_as(seat, &self.place, verb, args);
        assert_eq!(
            answer["result"]["answer"],
            "held",
            "{verb}: {}",
            shown(&answer)
        );
        let asks = self.owner("checkin.open_asks", Value::Null);
        let is_its = |ask: &Value| {
            ask["asker"] == seat.id && ask["verb"] == verb && ask["opening"]["key"] == power
        };
        assert!(
            asks.as_array().expect("a list of asks").iter().any(is_its),
            "{verb} asks for {power}: {asks}"
        );
        assert_eq!(
            self.cuts(None),
            before,
            "{verb} is held and changes nothing"
        );
    }
}

/// The arguments of `program.hand_in`.
pub fn hand_in(task: &Value, head: &str) -> Value {
    json!({"work": task, "repo": "repo", "branch": "change", "head": head, "route": null})
}

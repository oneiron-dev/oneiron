//! The kit's blocked: a lead's word that a piece of work waits on something. The task is blocked and one
//! line is held for the receiver once the wait has lasted long enough, once an incident, whatever asks
//! again; at its moment the safe default comes up and the task stays blocked.
use proofs_host::kit::{Kit, Reply};
use proofs_host::program::{Seat, text, with};
use serde_json::{Value, json};
use std::cell::Cell;

struct Desk {
    kit: Kit,
    lead: Seat,
    nyx: Seat,
    room: Value,
    now: Cell<u64>,
}

impl Desk {
    fn task(&self, line: &str) -> Value {
        let task = self.kit.task(&self.lead, line);
        self.kit.by(&self.lead, "tasks.take", json!({"task":task}));
        task
    }

    fn state(&self, task: &Value) -> Value {
        self.kit.by(&self.lead, "tasks.get", json!({"task":task}))["state"].take()
    }

    /// A request of the lead's about one task, `later` than the one before.
    fn frame(&self, later: u64, task: &Value, input: Value) -> Value {
        self.now.set(self.now.get() + later);
        let input = with(&input, json!({"now":self.now.get(), "task":task}));
        let phase = match text(&input["op"]) {
            op @ ("after" | "tick") => op.to_owned(),
            _ => "request".into(),
        };
        let (lead, words) = (&self.lead, input.to_string());
        let source = self
            .kit
            .private_note(lead, "observation", "Lead request", &words, &[]);
        let desk = json!({"enabled":true, "block_minutes":3, "block_turns":2, "repeat_hours":1});
        self.kit.frame(
            lead,
            &self.room,
            &phase,
            &source,
            json!({"desk":desk}),
            input,
        )
    }

    fn told(&self, frame: &Value, answers: &[&str]) -> Reply {
        let (op, profile) = (text(&frame["input"]["op"]), json!({"to":self.nyx.id}));
        self.kit.answered(&self.lead, op, &profile, frame, answers)
    }

    fn run(&self, later: u64, task: &Value, input: Value) -> Reply {
        self.told(&self.frame(later, task, input), &[])
    }

    /// The lines held for the receiver, as she reads them.
    fn held(&self) -> Vec<Value> {
        let all = json!({"kind":null, "tag":null, "about":null, "count":null});
        let notes = self.kit.by(&self.nyx, "notes.list", all);
        let read = |note: &Value| {
            let view = json!({"note":note["note"]});
            let view = self.kit.by(&self.nyx, "notes.brief.view", view);
            let words: Value = serde_json::from_str(view["text"].as_str()?).ok()?;
            let desk = words.get("desk").unwrap_or(&words).clone();
            (desk["to"] == self.nyx.id).then_some(desk)
        };
        notes.as_array().unwrap().iter().filter_map(read).collect()
    }
}

fn block(id: &str, until: u64, on: &Value) -> Value {
    json!({"op":"block", "incident":id, "what":"fit the mast", "need":"dimensions", "from":"yard", "until":until,
        "default":"keep ashore", "blocked_on":[on]})
}

fn after(turn: u32, first: &str) -> Value {
    json!({"op":"after", "turn":turn, "first_line":first})
}

#[test]
fn kit_piece() {
    let kit = Kit::new("blocked", &["notes", "tasks", "talk"]);
    let [lead, nyx] = ["lead", "nyx"].map(|label| kit.member_seat(label));
    let room = kit.room(&[&lead, &nyx]);
    let mut desk = Desk {
        kit,
        lead,
        nyx,
        room,
        now: Cell::new(1_000),
    };
    let [mast, sail, hull] = ["mast", "sail", "hull"].map(|line| desk.task(line));

    // Without the host's release nothing is written; stopped half way, only the rest is left to do.
    let first = desk.frame(1, &mast, block("mast", 9_000_000, &hull));
    let pin = first["revision"].to_string();
    assert_ne!(desk.told(&first, &["stop"]).state, "done");
    assert_eq!(desk.state(&mast), "Taken");
    assert_ne!(desk.told(&first, &[&pin, "stop"]).state, "done");
    assert_eq!(desk.state(&mast), "Blocked");
    assert_eq!(desk.told(&first, &[]).is("done").gos, 1);
    assert_eq!(desk.told(&first, &[]).is("done").gos, 0);

    // The second completed turn still blocked holds one line.
    desk.run(1, &mast, after(1, "sanded the deck"));
    assert!(desk.held().is_empty());
    let second = desk.frame(1, &mast, after(2, "painted the hull"));
    desk.told(&second, &[]).is("done");
    let held = desk.held();
    assert_eq!((held.len(), &held[0]["incident"]), (1, &json!("mast")));
    assert_eq!(
        (&held[0]["since"], &held[0]["from"]),
        (&first["input"]["now"], &desk.lead.id)
    );
    // Whatever asks again, over a restart too, it has its one line; another is held once it is old enough.
    desk.run(1, &sail, block("cloth", 400_000, &hull))
        .is("done");
    desk.kit.home.restart();
    desk.run(1, &mast, json!({"op":"tell", "incident":"mast"}));
    desk.run(1, &mast, after(3, "varnished the oars"));
    assert_eq!(desk.held().len(), 1);
    desk.run(181_000, &sail, json!({"op":"tick"}));
    assert_eq!(desk.held().len(), 2);
    // At its moment the safe default comes up, and silence unblocks nothing.
    let due = desk.run(300_000, &sail, json!({"op":"tick"}));
    assert!(format!("{} {} {:?}", due.reason, due.refs, desk.held()).contains("keep ashore"));
    assert_eq!(desk.state(&sail), "Blocked");

    // Its end gives the task back, and an end before either threshold leaves nothing to tell.
    let end = |id: &str| json!({"op":"unblock", "incident":id, "end":"measured"});
    desk.run(1, &mast, end("mast")).is("done");
    assert_eq!(desk.state(&mast), "Taken");
    let lines = desk.held().len();
    desk.run(1, &mast, block("rudder", 9_000_000, &hull))
        .is("done");
    desk.run(1, &mast, end("rudder")).is("done");
    desk.run(500_000, &mast, json!({"op":"tick"}));
    assert_eq!(desk.held().len(), lines);
    // Two stuck first lines in a row with no block of record tell once; a denial breaks the row.
    let oars = desk.task("oars");
    for (turn, line, more) in [
        (17, "stuck on the blades", 0),
        (18, "no longer blocked", 0),
        (19, "blocked on the yard", 0),
        (20, "Stuck: no answer yet", 1),
        (21, "blocked on the yard", 1),
    ] {
        desk.run(1, &oars, after(turn, line));
        assert_eq!(desk.held().len(), lines + more, "{line}");
    }
    assert!(desk.kit.said_in(&desk.room).is_empty());
}

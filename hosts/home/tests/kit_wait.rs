//! The kit's wait: one tick of a lead's NEXT-WAKE plan. When every card it names has ended, its file
//! has come or its at-most is reached, one turn addressed to the lead says so, once; until then, and
//! for anything stale, replaced, unapproved or not released by the host, nothing is posted.
use proofs_host::kit::{Kit, Reply, cases, put};
use proofs_host::program::{Seat, text, with};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

struct Wait {
    kit: Kit,
    lead: Seat,
    carrier: Seat,
    room: Value,
    file: PathBuf,
}

impl Wait {
    fn new() -> Wait {
        let kit = Kit::new("wait", &["notes", "talk"]);
        kit.kinds(&["plan"]);
        let [lead, carrier] = ["lead", "carrier"].map(|label| kit.member_seat(label));
        let room = kit.room(&[&lead, &carrier]);
        // The piece follows no link on the approved path: give it one with none.
        let folder = fs::canonicalize(kit.machine.folder()).unwrap();
        let file = folder.join("private/arrival");
        Wait {
            kit,
            lead,
            carrier,
            room,
            file,
        }
    }

    /// A plan of the writer's and the frame of its tick: two cards, `cover` ended and `pages` not.
    fn plan(&self, writer: &Seat, unit: &str, body: Value) -> Value {
        let own = json!({"room":self.room, "unit":unit, "expires":5000});
        let words = with(&own, body).to_string();
        let place = &self.kit.place;
        let plan = (self.kit).written(writer, place, "plan", "NEXT-WAKE", &words, &["wait"]);
        let input = json!({"now":1000, "cards":{"cover":true, "pages":false}});
        self.kit
            .frame(&self.lead, &self.room, "tick", &plan, json!({}), input)
    }

    /// The tick; `hear` is the host's answer to its ask, exactly as it is written.
    fn heard(&self, frame: &Value, hear: impl Fn() -> String) -> Reply {
        let profile = json!({"actor":self.carrier.id, "files":{"proof":self.file}});
        let command = self.kit.command(&self.carrier, "tick", &profile);
        self.kit.heard(command, frame, |_| hear())
    }

    fn tick(&self, frame: &Value) -> Reply {
        self.heard(frame, || format!("{}\n", frame["revision"]))
    }

    fn unasked(&self, frame: &Value) {
        assert_eq!(self.tick(frame).is("refused").gos, 0, "{frame}");
    }

    /// The tick posts its one turn for the lead; a retry answers the same and posts nothing.
    fn returns(&self, frame: &Value, why: &str) {
        let before = self.kit.said_in(&self.room).len();
        let reply = self.tick(frame).because("done", why);
        let turns = self.kit.said_in(&self.room);
        let last = &turns[before];
        assert_eq!(
            (&json!([last["turn"]]), &last["row"]["author"]),
            (&reply.refs, &self.carrier.id)
        );
        assert_eq!(last["row"]["addressed_to"], json!([self.lead.id]));
        assert_eq!(self.tick(frame).because("done", why).refs, reply.refs);
        assert_eq!(self.kit.said_in(&self.room), turns);
    }
}

#[test]
fn kit_piece() {
    let mut w = Wait::new();
    let plan = w.plan(&w.lead, "bind", json!({"cards":["cover", "pages"]}));
    w.tick(&plan).because("waiting", "1 of 2 cards ended");
    let ended = put(&plan, "/input/cards/pages", json!(true));
    // Only the wire's own launch and frame are served, and only the host's own revision releases them.
    let mut command = w.kit.command(
        &w.carrier,
        "tick",
        &json!({"actor":w.carrier.id, "files":{}}),
    );
    command.env("PATH", "/usr/bin:/bin");
    assert_eq!(
        w.kit
            .heard(command, &ended, |_| String::new())
            .is("refused")
            .gos,
        0
    );
    for [pointer, value] in cases(
        json!([["/phase", "read"], ["/room", w.lead.id], ["/lead", w.carrier.id],
        ["/settings", {"path":"x"}], ["/input/now", 1.5], ["/input/cards", {"../press":true}]]),
    ) {
        w.unasked(&put(&ended, text(&pointer), value));
    }
    let pin = &ended["revision"];
    for (answer, state, reason) in [
        ("stop".into(), "waiting", "stopped by host"),
        ("".into(), "waiting", "host did not confirm revision"),
        ("null\n".into(), "refused", "stale: host revision changed"),
        (format!("{pin}\nstop"), "waiting", "stopped by host"),
    ] {
        w.heard(&ended, || answer.clone()).because(state, reason);
    }
    let withdrawn = w.heard(&ended, || {
        w.kit
            .by(&w.lead, "notes.archive", json!({"note":plan["source"]}));
        format!("{pin}\n")
    });
    withdrawn.because("refused", "stale: source not current");
    assert!(w.kit.said_in(&w.room).is_empty());
    w.kit
        .by(&w.lead, "notes.restore", json!({"note":plan["source"]}));
    w.returns(&ended, "all cards ended");

    // The lead's newest valid plan for a unit stands; another's, or an invalid one, replaces nothing.
    let old = w.plan(&w.lead, "press", json!({"cards":["cover"]}));
    w.unasked(&w.plan(&w.carrier, "press", json!({"file":"proof"})));
    for [body] in cases(
        json!([[{"file":"unapproved"}], [{"file":"proof", "cards":["cover"]}], [{"cards":[]}],
        [{"cards":["unknown"], "at_most":0}], [{"cards":["cover"], "expires":-1}]]),
    ) {
        w.unasked(&w.plan(&w.lead, "press", body));
    }
    w.heard(&old, || "stop".into())
        .because("waiting", "stopped by host");
    let file = w.plan(&w.lead, "press", json!({"file":"proof"}));
    w.tick(&old)
        .because("refused", "replaced: newer NEXT-WAKE for this unit");
    w.tick(&file).because("waiting", "file not yet present");
    // Only a regular file at the approved path has arrived, and a retry stands when it is gone again.
    fs::create_dir_all(&w.file).unwrap();
    w.tick(&file)
        .because("refused", "unavailable: not a regular file");
    fs::remove_dir(&w.file).unwrap();
    symlink("/etc/passwd", &w.file).unwrap();
    w.tick(&file)
        .because("refused", "unavailable: not a regular file");
    fs::remove_file(&w.file).unwrap();
    fs::write(&w.file, "here").unwrap();
    w.returns(&file, "file arrived");
    fs::remove_file(&w.file).unwrap();
    w.kit.home.restart();
    w.tick(&file).because("done", "file arrived");

    let timed = w.plan(&w.lead, "timed", json!({"cards":["pages"], "at_most":2000}));
    w.returns(&put(&timed, "/input/now", json!(2000)), "at-most reached");
    let edited = w.plan(&w.lead, "edit", json!({"cards":["cover"]}));
    let revoked = w.heard(&edited, || {
        w.kit.revoke(&w.carrier);
        format!("{}\n", edited["revision"])
    });
    revoked.is("refused");
    assert_eq!(w.kit.said_in(&w.room).len(), 3);
}

#[test]
fn replaced_wait_stays_replaced_after_replacement_expires() {
    let w = Wait::new();
    let first = w.plan(&w.lead, "press", json!({"cards":["cover"]}));
    std::thread::sleep(std::time::Duration::from_millis(5));
    let second = w.plan(&w.lead, "press", json!({"file":"proof", "expires":2000}));
    let at = |frame, now| w.tick(&put(frame, "/input/now", json!(now)));
    at(&second, 2000).because("refused", "stale: request expired");
    at(&first, 2000).because("refused", "replaced: newer NEXT-WAKE for this unit");
}

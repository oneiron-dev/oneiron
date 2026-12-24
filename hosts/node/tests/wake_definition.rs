//! The installed clock bound to its lead's own definition: which list a take runs from while the
//! definition is changed, cleared and switched off beside it, what the harness is started with,
//! and what the journal and the room keep of each wake.

use host_node::clock::{ClockError, read_profile};
use proofs_host::native::{Clock, House, protected};
use proofs_host::program::{Called, now_ms, program, text, wait_for, with};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::thread::sleep;
use std::time::Duration;

/// A name, a model id and the line that says when to choose it.
type Entry = [&'static str; 3];

const PLAN: Entry = ["plan", "fixture-ink", "Choose a proof"];
const RUN: Entry = ["run", "fixture-oak", "Write the change"];
const AMBER: Entry = ["amber", "fixture-amber", "Read and answer"];
/// The profile's list: it knows "run" by another model, and one name no definition here has.
const HOUSE: [Entry; 2] = [
    ["run", "house-slate", "The usual work"],
    ["house", "house-pine", "The long work"],
];
const LEGACY: Entry = [
    "legacy-1",
    "fixture-ink",
    "Legacy entry; no guidance saved.",
];
const NAME: &str = "Room lead";
const PRIVATE: &str = "private words of the lead";
const TIMER: &str = "the wake the lead set: check the ledger";
const JOB: &str = "a job's end in the room";
/// How long a turn outlives the last moment that its wake stood, in milliseconds.
const LEASE: u64 = 10_000;

#[test]
fn definition_wins_at_take() {
    let mut w = Wakes::new();
    let own = w.save(None, json!({"model_entries": listed(&[PLAN, RUN])}));
    refuses_what_is_no_definition_id(&w, &own);
    let clock = w.armed(Some(&own), Some(&HOUSE));

    // Both lists know the name; then only the profile does. Neither time is it the profile's row.
    let first = [PLAN, RUN];
    let mut want = Want {
        source: "definition",
        definition: Some((&own, 1)),
        list: &first,
        requested: Some("run"),
        chosen: Some(RUN),
        default_reason: None,
    };
    w.timer_wakes(&["wake-entry:run"], &want);
    want.requested = Some("house");
    want.chosen = Some(PLAN);
    want.default_reason = Some("entry-not-listed");
    w.timer_wakes(&["wake-entry:house"], &want);

    // Another version, saved beside the armed clock: the next take runs from it.
    w.save(
        Some((&own, 1)),
        json!({"model_entries": listed(&[AMBER, PLAN])}),
    );
    let second = [AMBER, PLAN];
    let mut want = Want {
        definition: Some((&own, 2)),
        list: &second,
        requested: None,
        chosen: Some(AMBER),
        default_reason: None,
        ..want
    };
    w.timer_wakes(&[], &want);
    want.requested = Some("");
    want.default_reason = Some("invalid-entry");
    w.timer_wakes(&["wake-entry:plan", "wake-entry:amber"], &want);

    // Off, it is no list to run from, and the profile's is none for it: nothing is taken until the
    // Owner switches it on. The named timer waits, and a room event beside it takes both at once.
    let (asked, tried) = (w.definition_reads().len(), w.h.events("intent").len());
    let switch = |h: &House, verb: &str| h.vault.owner(verb, json!({"definition": own}));
    let set_both = |h: &House| {
        switch(h, "agentdef.set_off");
        h.timer(1, &["wake-entry:plan"]);
        h.post(
            Some(&h.carrier),
            &h.p,
            "talk.turn.job_end",
            "done",
            "Complete",
        );
    };
    set_both(&w.h);
    wait_for("two reads of the definition that is off", || {
        sleep(Duration::from_secs(1));
        (w.definition_reads().len() >= asked + 2).then_some(())
    });
    w.assert_wakes();
    assert_eq!(
        w.h.events("intent").len(),
        tried,
        "nothing is attempted for it"
    );
    switch(&w.h, "agentdef.set_on");
    want.requested = Some("plan");
    want.chosen = Some(PLAN);
    want.default_reason = None;
    let again = |h: &House| {
        set_both(h);
        switch(h, "agentdef.set_on");
    };
    w.woke(again, JOB, &want);
    sleep(Duration::from_secs(5));
    clock.stop("-TERM");
    w.assert_wakes();
    w.assert_each_take_follows_the_leads_read();
}

#[test]
fn empty_list_uses_the_profile() {
    let mut w = Wakes::new();
    let own = w.save(None, json!({"model_entries": []}));
    let clock = w.armed(Some(&own), Some(&HOUSE));
    let mut want = Want {
        source: "profile",
        definition: Some((&own, 1)),
        list: &HOUSE,
        requested: Some("house"),
        chosen: Some(HOUSE[1]),
        default_reason: None,
    };
    w.timer_wakes(&["wake-entry:house"], &want);
    want.requested = Some("plan");
    want.chosen = Some(HOUSE[0]);
    want.default_reason = Some("entry-not-listed");
    w.timer_wakes(&["wake-entry:plan"], &want);

    // Ids alone are a list of the definition's own; cleared again, the profile's is the one.
    w.save(Some((&own, 1)), json!({"models": [LEGACY[1]]}));
    let ids_alone = Want {
        source: "definition",
        definition: Some((&own, 2)),
        list: &[LEGACY],
        requested: None,
        chosen: Some(LEGACY),
        default_reason: None,
    };
    w.timer_wakes(&[], &ids_alone);
    w.save(Some((&own, 2)), json!({"model_entries": []}));
    want = Want {
        definition: Some((&own, 3)),
        requested: None,
        default_reason: None,
        ..want
    };
    w.timer_wakes(&[], &want);
    clock.stop("-TERM");
    w.assert_each_take_follows_the_leads_read();

    // No list anywhere: the old command, which says so when a name was asked for.
    let clock = w.armed(Some(&own), None);
    let none = Want {
        source: "legacy",
        definition: Some((&own, 3)),
        list: &[],
        requested: Some("plan"),
        chosen: None,
        default_reason: Some("entry-not-listed"),
    };
    w.timer_wakes(&["wake-entry:plan"], &none);
    clock.stop("-TERM");

    // Bound to none, the clock asks for no definition and runs from the profile as before.
    let asked = w.definition_reads().len();
    let clock = w.armed(None, Some(&HOUSE));
    want.definition = None;
    want.requested = Some("house");
    want.chosen = Some(HOUSE[1]);
    w.timer_wakes(&["wake-entry:house"], &want);
    clock.stop("-TERM");
    assert_eq!(w.definition_reads().len(), asked);
}

/// Only one full id binds: an operator who writes a name, a version or nothing at all is told so.
fn refuses_what_is_no_definition_id(w: &Wakes, own: &str) {
    let read = |definition: Value| read_profile(&w.profile(Some(definition), Some(&HOUSE)));
    assert!(read(json!(own)).is_ok());
    for bad in [
        Value::Null,
        json!(NAME),
        json!(own[..64]),
        json!(own.to_uppercase()),
        json!(format!("{own}/v1")),
        json!({"definition": own, "version": 1}),
    ] {
        assert_eq!(read(bad), Err(ClockError::InvalidProfile));
    }
}

fn listed(entries: &[Entry]) -> Value {
    let entry = |[name, model, when]: &Entry| json!({"name": name, "model": model, "when": when});
    entries.iter().map(entry).collect()
}

/// What one wake runs from, and what is kept of it.
struct Want<'a> {
    source: &'a str,
    definition: Option<(&'a str, u32)>,
    /// The list chosen from, in its saved order.
    list: &'a [Entry],
    /// The timer's tag as the vault answers it: "" for one that is malformed or doubled.
    requested: Option<&'a str>,
    /// `None`: the old command.
    chosen: Option<Entry>,
    default_reason: Option<&'a str>,
}

impl Want<'_> {
    /// The lines between the recall and the task: the list once, then a notice for a default.
    fn opening(&self) -> Vec<String> {
        let line = |[name, _, when]: &Entry| format!("Wake entry {name}: {when}");
        let mut lines: Vec<_> = self.list.iter().map(line).collect();
        if self.default_reason.is_some() {
            let asked = match self.requested.unwrap() {
                "" => "<invalid>".into(),
                name => format!("\"{name}\""),
            };
            let runs = match self.chosen {
                Some([name, ..]) => format!("\"{name}\""),
                None => "the usual command (no entries)".into(),
            };
            lines.push(format!(
                "Wake entry {asked} is not on your list; running {runs}."
            ));
        }
        lines
    }
}

/// A house whose lead may have a definition, and every wake its clock took so far.
struct Wakes {
    h: House,
    /// What the harness says at each end.
    answer: String,
    taken: usize,
    /// The sessions of the wakes whose attempt the clock let go.
    let_go: Vec<Value>,
}

impl Wakes {
    fn new() -> Wakes {
        let h = House::new();
        h.vault.install("agentdef");
        h.limits(1, 60, 60);
        h.control("resumed");
        let said = |nonce: &str| format!("said {nonce}");
        let answer = said(&h.plan("normal", said));
        Wakes {
            h,
            answer,
            taken: 0,
            let_go: Vec::new(),
        }
    }

    /// The operator's profile: what it binds the lead to, and a list of its own.
    fn profile(&self, definition: Option<Value>, entries: Option<&[Entry]>) -> PathBuf {
        let harness = self.h.harness();
        let mut more = json!({"program": program(), "harness": harness, "resume": "local-fixed"});
        if let Some(definition) = definition {
            more["definition"] = definition;
        }
        if let Some(entries) = entries {
            let entry = |[name, model, when]: &Entry| {
                let args = ["--model", model];
                json!({"name": name, "when": when, "args": args})
            };
            more["entries"] = entries.iter().map(entry).collect();
        }
        let path = self.h.file("profile");
        protected(&path, &with(&self.h.profile(), more).to_string());
        path
    }

    fn armed(&self, definition: Option<&str>, entries: Option<&[Entry]>) -> Clock {
        let profile = self.profile(definition.map(Value::from), entries);
        // This crate's own program is built for its tests, and so has the lease that `woke` counts with.
        Clock::started_by(env!("CARGO_BIN_EXE_host-node"), &self.h, &profile)
    }

    /// The Owner's save of the lead's definition with this list: its id.
    fn save(&self, after: Option<(&str, u32)>, list: Value) -> String {
        let fields = json!({
            "name": NAME, "description": "", "instructions": PRIVATE, "skills": [],
            "connectors": [], "dials": [],
            "bound": {"verbs": [], "places": [], "propose_only": false},
        });
        let (definition, after) = after.unzip();
        let fields = with(&fields, list);
        let args = json!({"definition": definition, "after": after, "fields": fields});
        let saved = self.h.vault.owner("agentdef.save", args);
        assert_eq!(saved["on"], true);
        text(&saved["made"]["definition"]).to_owned()
    }

    /// Only the rows of attempts that the clock did not let go.
    fn kept(&self, mut rows: Vec<Value>) -> Vec<Value> {
        rows.retain(|row| !self.let_go.contains(&row["session"]));
        rows
    }

    /// How the attempts ended that took a wake. One whose second ran out before its take took none
    /// and is told again.
    fn ends(&self) -> Vec<Value> {
        let mut ends = self.h.events("end");
        ends.retain(|e| e["outcome"] != "no-take");
        ends
    }

    /// The lead's own turns as the room keeps them, but for those of attempts let go.
    fn turns(&self) -> Vec<Value> {
        let room = self.h.room(&self.h.p);
        let mut turns = room["turns"].as_array().unwrap().clone();
        turns.retain(|t| t["row"]["author"] == self.h.p.lead.id);
        turns.retain(|t| !self.let_go.iter().any(|session| says(t, text(session))));
        turns
    }

    /// The vault holds as many takes and the journal as many wins and ends as there were wakes.
    /// All but those let go have a start, a child and a turn of the lead's; no other child ran.
    fn assert_wakes(&self) {
        assert_eq!(self.h.wake()["takes"], self.taken);
        for rows in [self.h.events("won"), self.ends()] {
            assert_eq!(rows.len(), self.taken, "{rows:?}");
        }
        let [starts, runs] = [self.h.events("start"), self.h.trace("start")];
        for rows in [self.kept(starts), self.kept(runs), self.turns()] {
            assert_eq!(rows.len(), self.taken - self.let_go.len(), "{rows:?}");
        }
    }

    /// The lead's timer with these tags wakes it, and that wake runs from what is wanted.
    fn timer_wakes(&mut self, tags: &[&str], want: &Want) {
        let set = |h: &House| h.timer(1, tags);
        set(&self.h);
        self.woke(set, TIMER, want);
    }

    /// The journal of the next attempt that took a wake, once it has ended.
    fn attempt(&mut self) -> Vec<Value> {
        let end = wait_for("a wake's end", || self.ends().into_iter().nth(self.taken));
        self.taken += 1;
        let mut attempt = self.h.journal();
        attempt.retain(|e| e["session"] == end["session"]);
        attempt
    }

    /// The next wake ran for `task` from what is wanted, and ended well. The clock lets an attempt
    /// go when it did not hear for a whole lease that the wake stands, and what was taken is not
    /// told again: on a machine as slow as that, `again` sets another wake.
    fn woke(&mut self, again: impl Fn(&House), task: &str, want: &Want) {
        let mut attempt = self.attempt();
        while attempt.last().unwrap()["outcome"] != "complete" {
            let took = now_ms() - attempt[0]["wall_ms"].as_u64().unwrap();
            let outcome = text(&attempt.last().unwrap()["outcome"]);
            let let_go = matches!(outcome, "stopped-before-run" | "stopped") && took >= LEASE;
            assert!(let_go && self.let_go.len() < 20, "{took} ms: {attempt:?}");
            self.let_go.push(attempt[0]["session"].clone());
            again(&self.h);
            attempt = self.attempt();
        }
        self.assert_wakes();
        let run = self.kept(self.h.trace("start")).pop().unwrap();
        let mut argv = vec!["-p", "--resume", "local-fixed"];
        if let Some([_, model, _]) = want.chosen {
            argv.extend(["--model", model]);
        }
        assert_eq!(run["argv"], json!(argv));
        let stdin = text(&run["stdin"]);
        let opening = want.opening();
        let mut end = format!("\n\n{task}");
        if !opening.is_empty() {
            end.insert_str(0, &format!("\n\n{}", opening.join("\n")));
        }
        assert!(stdin.ends_with(&end), "{end:?} does not end {stdin}");
        assert_eq!(stdin.matches("Wake entry ").count(), opening.len());

        let [intent, won, start, end] = attempt.as_slice() else {
            panic!("one attempt has four rows: {attempt:?}");
        };
        let kinds = [intent, won, start, end].map(|e| text(&e["kind"]));
        assert_eq!(kinds, ["intent", "won", "start", "end"]);
        assert_eq!(run["session"], start["session"]);
        assert_eq!(intent["prior_takes"], self.taken - 1);
        assert_eq!(
            (&won["takes"], &won["reason"]),
            (&json!(self.taken), &json!(task))
        );
        let (definition, version) = want.definition.unzip();
        let kept = json!({
            "requested": want.requested, "default_reason": want.default_reason,
            "entry": want.chosen.map(|[name, _, _]| name),
            "model": want.chosen.map(|[_, model, _]| model),
            "source": want.source, "definition": definition, "definition_version": version,
        });
        for (key, value) in kept.as_object().unwrap() {
            assert_eq!(start.get(key), Some(value), "{key} of {start}");
        }
        let released = start["elapsed_ms"].as_u64().unwrap();
        let ran = run["at"].as_u64().unwrap();
        assert!(released <= ran, "kept before the child ran");

        // The room keeps one turn of the lead's for it, and nobody is shown the definition's words.
        let mut turns = self.turns();
        turns.retain(|t| says(t, text(&run["session"])));
        let [turn] = turns.as_slice() else {
            panic!("one turn is kept for one wake: {turns:?}");
        };
        assert_eq!(
            (&turn["turn"], &turn["end"]),
            (&end["turn"], &json!("Complete"))
        );
        assert!(says(turn, &self.answer), "{turn}");
        for shown in [run, json!(self.h.journal()), turn.clone()] {
            let shown = shown.to_string();
            assert!(!shown.contains(PRIVATE) && !shown.contains(NAME));
        }
    }

    /// Every read of a definition so far: all are the lead's, none the carrier's. A plain read
    /// leaves no receipt in the vault: the door's log says it.
    fn definition_reads(&self) -> Vec<Called> {
        let mut reads = self.h.vault.calls();
        reads.retain(|call| call.verb == "agentdef.get");
        assert!(reads.iter().all(|read| read.is_by(&self.h.p.lead.id)));
        reads
    }

    /// One line carries both, the read first: the door says the calls of a line at one moment, and
    /// answers no other line between them.
    fn assert_each_take_follows_the_leads_read(&self) {
        let calls = self.h.vault.calls();
        let mut wins = 0;
        for (n, take) in calls.iter().enumerate() {
            if take.verb != "talk.wake.take" {
                continue;
            }
            assert!(take.is_by(&self.h.carrier.id), "{take:?}");
            let mut line = calls[..n].iter().filter(|call| call.at == take.at);
            let read = line.any(|c| c.verb == "agentdef.get" && c.is_by(&self.h.p.lead.id));
            assert!(read, "no read before {take:?}");
            wins += 1;
        }
        assert_eq!(wins, self.taken);
    }
}

/// These words stand in the messages of the turn.
fn says(turn: &Value, words: &str) -> bool {
    turn["messages"].to_string().contains(words)
}

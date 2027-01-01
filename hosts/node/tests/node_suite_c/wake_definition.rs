//! The installed clock bound to its lead's own definition: which list a take runs from while the
//! definition is changed, cleared and switched off beside it, what the harness is started with,
//! and what the journal and the room keep of each wake.

use crate::definition::{Entry, HOUSE, NAME, PLAN, PRIVATE, RUN, listed, profile, save};
use proofs_host::native::{Clock, House};
use proofs_host::program::{Called, now_ms, text, wait_for};
use serde_json::{Value, json};
use std::thread::sleep;
use std::time::Duration;

const AMBER: Entry = ["amber", "fixture-amber", "Read and answer"];
const LEGACY: Entry = [
    "legacy-1",
    "fixture-ink",
    "Legacy entry; no guidance saved.",
];
const TIMER: &str = "the wake the lead set: check the ledger";
const JOB: &str = "a job's end in the room";
/// How long a turn outlives the last moment that its wake stood, in milliseconds.
const LEASE: u64 = 10_000;

#[test]
fn definition_wins_at_take() {
    let mut w = Wakes::new();
    let own = save(&w.h, None, json!({"model_entries": listed(&[PLAN, RUN])}));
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
    save(
        &w.h,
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
    let own = save(&w.h, None, json!({"model_entries": []}));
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
    save(&w.h, Some((&own, 1)), json!({"models": [LEGACY[1]]}));
    let ids_alone = Want {
        source: "definition",
        definition: Some((&own, 2)),
        list: &[LEGACY],
        requested: None,
        chosen: Some(LEGACY),
        default_reason: None,
    };
    w.timer_wakes(&[], &ids_alone);
    save(&w.h, Some((&own, 2)), json!({"model_entries": []}));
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

struct Want<'a> {
    source: &'a str,
    definition: Option<(&'a str, u32)>,
    list: &'a [Entry],
    /// The timer's tag as the vault answers it: "" for one that is malformed or doubled.
    requested: Option<&'a str>,
    /// `None`: the old command.
    chosen: Option<Entry>,
    default_reason: Option<&'a str>,
}

impl Want<'_> {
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

struct Wakes {
    h: House,
    answer: String,
    taken: usize,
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

    fn armed(&self, definition: Option<&str>, entries: Option<&[Entry]>) -> Clock {
        let profile = profile(&self.h, definition.map(Value::from), entries);
        // This crate's own program is built for its tests, and so has the lease that `woke` counts with.
        Clock::started_by(env!("CARGO_BIN_EXE_host-node"), &self.h, &profile)
    }

    fn kept(&self, mut rows: Vec<Value>) -> Vec<Value> {
        rows.retain(|row| !self.let_go.contains(&row["session"]));
        rows
    }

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

    fn assert_wakes(&self) {
        assert_eq!(self.h.wake()["takes"], self.taken);
        for rows in [self.h.events("won"), self.ends()] {
            assert_eq!(rows.len(), self.taken, "{rows:?}");
        }
        let starts = self.kept(self.h.events("start"));
        let runs = self.kept(self.h.trace("start"));
        for rows in [starts, runs, self.turns()] {
            assert_eq!(rows.len(), self.taken - self.let_go.len(), "{rows:?}");
        }
    }

    fn timer_wakes(&mut self, tags: &[&str], want: &Want) {
        let set = |h: &House| h.timer(1, tags);
        set(&self.h);
        self.woke(set, TIMER, want);
    }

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
            let let_go = matches!(outcome, "stopped-before-run" | "silent") && took >= LEASE;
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

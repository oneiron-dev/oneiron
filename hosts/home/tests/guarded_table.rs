//! A checked act names the state it was decided on: when the table or the hand-ins moved since, by whichever of two
//! acts came first, the later one is refused and changes nothing; named afresh it is done.
use proofs_host::program::{Home, Seat, with};
use proofs_host::seats::id;
use proofs_host::seats::table::hand_in;
use proofs_host::{refuses, shows};
use serde_json::{Value, json};

const HEAD: &str = "abababababababababababababababababababab";
const FINISH: &str = "tasks.finish";
const GIVE_BACK: &str = "tasks.give_back";
const STEER: &str = "tasks.steer";
const HAND_IN: &str = "program.hand_in";

struct Table {
    home: Home,
    builder: Seat,
}

fn table() -> Table {
    let home = Home::with(&["tasks", "program"]);
    home.never_ask();
    let builder = home.seat("builder");
    home.member(&builder);
    Table { home, builder }
}

/// The act as a checked one: it names what it expects to stand.
fn checked(verb: &str, args: &Value, expected: &Value) -> Value {
    if verb == STEER {
        return json!({"Checked": {"expected": expected, "change": args}});
    }
    with(args, json!({"expected": expected}))
}

impl Table {
    fn does(&self, verb: &str, args: &Value, expected: &Value) -> Value {
        self.home.owner(verb, checked(verb, args, expected))
    }

    /// The Owner's checked act is refused, for what it expects has moved, and changes nothing.
    #[track_caller]
    fn moved(&self, verb: &str, args: &Value, expected: &Value) {
        let before = self.home.cuts(None);
        let word = self.home.owner_refused(verb, checked(verb, args, expected));
        let (pack, _) = verb.split_once('.').unwrap();
        assert_eq!(word, format!("{pack}.moved_since_read"), "{verb}");
        assert_eq!(self.home.cuts(None), before, "{verb}");
    }

    /// A task the Owner made and took: the task and its try.
    fn taken(&self) -> (Value, Value) {
        let task = self.home.open_task("check the result");
        let taken = self.does(
            "tasks.take",
            &json!({"task": task}),
            &self.home.cuts(Some(&task)),
        );
        (task, taken["attempt"].clone())
    }

    fn hands_in(&self, task: &Value) -> Value {
        self.does(HAND_IN, &hand_in(task, HEAD), &self.home.cuts(Some(task)))
    }

    fn tries(&self, task: &Value) -> Value {
        self.home.owner("tasks.tries", json!({"task": task}))
    }
}

fn finish(task: &Value, attempt: &Value) -> Value {
    json!({"task": task, "attempt": attempt, "result": "verified", "behind": null, "judged": null})
}

#[test]
fn guarded_table() {
    let t = table();
    let home = &t.home;
    // A take against a change of the task, both ways round.
    for take_first in [true, false] {
        let task = home.open_task("two at once");
        let before = t.home.cuts(Some(&task));
        let take = ("tasks.take", json!({"task": task}));
        let mut forged = before.clone();
        forged["tasks"]["stamp"] = json!(id("a stamp"));
        t.moved(take.0, &take.1, &forged);
        let edit = json!({"Change": {"task": task, "line": "revised", "objective": null, "done_means": null, "waits_on": null, "open_to_take": null}});
        let mut acts = [take, (STEER, edit)];
        acts.rotate_left(usize::from(!take_first));
        t.does(acts[0].0, &acts[0].1, &before);
        t.moved(acts[1].0, &acts[1].1, &before);
    }

    // A hand-in against the end of its try, both ways round.
    for verb in [FINISH, GIVE_BACK] {
        let (task, attempt) = t.taken();
        let (work, mut end) = (hand_in(&task, HEAD), finish(&task, &attempt));
        if verb == GIVE_BACK {
            end = json!({"task": task, "attempt": attempt, "text": "return"});
        }
        let first = t.hands_in(&task);
        let before = t.home.cuts(Some(&task));
        let second = t.hands_in(&task);
        shows!(second, {"proof": {"attempt": attempt}, "delta": {"seq": 2, "previous": {"tasks": before["tasks"], "program": before["program"]}}});
        let now = t.home.cuts(Some(&task));
        let stale = with(&now, json!({"hand_in": first["proof"]["id"]}));
        t.moved(verb, &end, &before);
        t.moved(verb, &end, &stale);
        t.moved(HAND_IN, &work, &stale);
        t.does(verb, &end, &now);
        t.moved(HAND_IN, &work, &now);
    }

    // Any other act of the table moves it for everyone: a question, its answer, a hand-in.
    let (task, attempt) = t.taken();
    let [held, nothing] = [t.home.cuts(Some(&task)), home.cuts(None)];
    let ask = json!({"what": "Continue?", "options": [{"id": "yes", "then": "continue"}], "rec": null, "who": [home.first_person()], "need": 1, "decide": "First", "until": null, "default": "Hold", "consult": false});
    let ask = home.owner("tasks.ask", json!({"task": task, "spec": ask}))["asked"]["ask"].take();
    t.moved(HAND_IN, &hand_in(&task, HEAD), &held);
    let seq = t.hands_in(&task)["delta"]["seq"].take();
    let pause = json!({"task": task, "attempt": attempt, "reason": "needs input", "head": HEAD, "session": "review", "session_id": "one", "via": "kit/pause", "hand_in_seq": seq});
    let answer = json!({"Answer": {"ask": ask, "text": "continue"}});
    t.moved("tasks.pause", &pause, &held);
    t.moved(
        STEER,
        &json!({"Close": {"task": task, "reason": "complete"}}),
        &held,
    );
    t.moved(STEER, &answer, &nothing);
    let another = with(&pause, json!({"hand_in_seq": 2}));
    t.moved("tasks.pause", &another, &t.home.cuts(Some(&task)));
    t.does("tasks.pause", &pause, &t.home.cuts(Some(&task)));
    let paused = t.tries(&task)["pauses"][0]["id"].take();
    let resume = json!({"Resume": {"task": task, "pause": paused}});
    let before = t.home.cuts(Some(&task));
    t.does(STEER, &answer, &t.home.cuts(Some(&ask)));
    t.moved(STEER, &resume, &before);
    t.does(STEER, &resume, &t.home.cuts(Some(&task)));

    // A verdict is kept as what stands behind the result, when it is of the very hand-in.
    let (task, attempt) = t.taken();
    t.hands_in(&task);
    let verdict = json!({"repo": "repo", "branch": "change", "head": HEAD, "hand_in_seq": 1, "commit": "published", "detail": "read twice"});
    let judged = |verdict| with(&finish(&task, &attempt), json!({"verdict": verdict}));
    for wrong in [json!({"head": "another"}), json!({"hand_in_seq": 2})] {
        t.moved(
            FINISH,
            &judged(with(&verdict, wrong)),
            &t.home.cuts(Some(&task)),
        );
    }
    t.does(FINISH, &judged(verdict), &t.home.cuts(Some(&task)));
    let seen = home.owner("tasks.get", json!({"task": task}));
    shows!(seen, {"state": "Done"});
    assert!(seen["result"]["behind"].is_string(), "{seen}");

    // After a restored landing no hand-in stands, and no act may name one that stood.
    let (task, attempt) = t.taken();
    let proof = t.hands_in(&task)["proof"]["id"].take();
    let landing = json!({"work": task, "branch": "change", "commit": "published"});
    home.owner("program.restore_landing", landing);
    let now = t.home.cuts(Some(&task));
    assert!(now["hand_in"].is_null());
    t.moved(HAND_IN, &hand_in(&task, HEAD), &now);
    let stood = with(&now, json!({"hand_in": proof}));
    t.moved(FINISH, &finish(&task, &attempt), &stood);
}

/// A member reads the cut of the hand-ins as the Owner does, and not the table's, so no checked act of a member's is
/// taken. The Owner may dispose of an earlier try while a later one stands open, naming the later.
#[test]
fn member_hand_in_cut_and_prior_dispose_try() {
    let mut t = table();
    let (home, member) = (&t.home, &t.builder);
    let (task, attempt) = t.taken();
    let first = t.home.cuts(Some(&task));
    t.hands_in(&task);
    let work = json!({"work": task});
    let seen = home.by(member, "program.hand_in_cut", work.clone());
    assert_eq!(seen, home.owner("program.hand_in_cut", work));
    let now = t.home.cuts(Some(&task));
    let give_back = json!({"task": task, "attempt": attempt, "text": "return"});
    home.refused_each(
        member,
        json!([
            ["tasks.list", {"cut": true}, "tasks.not_owner"],
            ["tasks.list", {"stamp_only": true}, "tasks.not_owner"],
            [FINISH, checked(FINISH, &finish(&task, &attempt), &now), "tasks.moved_since_read"],
            [GIVE_BACK, checked(GIVE_BACK, &give_back, &now), "tasks.moved_since_read"]
        ]),
    );

    t.does(GIVE_BACK, &give_back, &now);
    let second = t.does(
        "tasks.take",
        &json!({"task": task}),
        &t.home.cuts(Some(&task)),
    );
    let dispose = |attempt: &Value, kind: &str| json!({"DisposeTry": {"task": task, "attempt": attempt, "kind": kind, "reason": kind}});
    let unknown = checked(
        STEER,
        &dispose(&json!(id("a try")), "RowReceipt"),
        &t.home.cuts(Some(&task)),
    );
    refuses!(home.owner_refused(STEER, unknown) => "tasks.closed_try");
    for kind in ["Continued", "RowReceipt", "RefusedStart"] {
        let (now, change) = (t.home.cuts(Some(&task)), dispose(&attempt, kind));
        t.moved(STEER, &change, &with(&now, json!({"attempt": attempt})));
        t.moved(STEER, &change, &first);
        t.does(STEER, &change, &now);
    }
    let kept = t.tries(&task)["dispositions"].take();
    assert_eq!(kept.as_array().unwrap().len(), 3);
    t.home.restart();
    let seen = t.home.owner("tasks.get", json!({"task": task}));
    shows!(seen, {"state": "Taken", "attempt": second["attempt"], "holder": t.home.first_person()});
}

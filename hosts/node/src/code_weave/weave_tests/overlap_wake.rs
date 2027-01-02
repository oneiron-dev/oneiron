//! Overlap, provenance and observation over the real vault and real checkouts. The rules over values are tested where
//! they stand.

use std::collections::VecDeque;
use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use super::roundtrip::peer;
use super::*;
use crate::code_weave::git_object::{GitOid, MODE_FILE, ref_oid};
use crate::code_weave::overlap_wake::observer::*;
use crate::code_weave::overlap_wake::provenance::*;
use crate::code_weave::overlap_wake::queue::{Kind, Ledger};
use crate::code_weave::overlap_wake::ranges::*;
use crate::code_weave::overlap_wake::routing::tell;
use crate::code_weave::read_stack::graph::CodeGraph;

#[test]
fn code_weave_two_agents_on_one_symbol_meet_there_and_the_later_one_is_woken_however_the_lines_move()
 {
    let mut weave = vault();
    let text = "fn one() {\n    1\n}\n\nfn two() {\n    2\n}\n\nfn three() {\n    3\n}\n";
    weave
        .write_file(
            "a.rs",
            MODE_FILE,
            text.as_bytes(),
            &agent("ada", "start", 1),
        )
        .unwrap();
    let at = weave
        .commit("start", None, &agent("ada", "commit", 1))
        .unwrap();
    let graph = CodeGraph::of_frontier(&weave, at).unwrap();
    let file = weave.file_at("a.rs").unwrap();
    let held = |name: &str, since| Held {
        anchor: graph.named("a.rs", name).unwrap().anchor.unwrap(),
        since,
    };
    let (ada, bo) = (
        vec![held("one", 5), held("two", 5)],
        vec![held("two", 9), held("three", 2)],
    );
    let writers = |weave: &CodeWeave, holds: Ranges| {
        let writer = |id: &str, held: &[Held]| Writer {
            id: id.into(),
            change: None,
            lines: Some(lines_of(weave, file, held).unwrap()),
            holds: Ranges::default(),
        };
        [
            writer("ada", &ada),
            Writer {
                holds,
                ..writer("bo", &bo)
            },
        ]
    };
    let met = overlaps(&writers(&weave, Ranges::default()));
    assert_eq!(
        met.iter()
            .map(|one| (one.lines.changed().shown(), one.first))
            .collect::<Vec<_>>(),
        [((5, 7), 0)],
        "one() and three() are nobody else's"
    );

    // Lines typed above move the code; whose it was first does not change, and no edit made it younger.
    let above = format!("// one\n// two\n{text}");
    weave
        .write_file(
            "a.rs",
            MODE_FILE,
            above.as_bytes(),
            &agent("cy", "a head", 2),
        )
        .unwrap();
    weave
        .rename("a.rs", "b.rs", &agent("cy", "a name", 2))
        .unwrap();
    let now = writers(&weave, Ranges::default());
    let met = overlaps(&now);
    assert_eq!(
        (
            met[0].lines.changed().shown(),
            met[0].first,
            met[0].by,
            met.len()
        ),
        ((7, 9), 0, By::FirstThere, 1)
    );

    let tmp = tempfile::tempdir().unwrap();
    let mut ledger = Ledger::open(&tmp.path().join("bo.json")).unwrap();
    ledger
        .take_in(
            tell("two", 1, "r1", &now, &met)
                .into_iter()
                .filter(|(agent, _)| agent == "bo")
                .map(|(_, signal)| signal),
        )
        .unwrap();
    assert!(ledger.nudge(|| Ok::<_, io::Error>(())).unwrap());
    let batch = ledger.received().unwrap();
    assert!(
        batch
            .text()
            .contains("two lines 7-10, ada: was at this code before you. Advice only"),
        "{}",
        batch.text()
    );

    // Bo's symbol hold binds: the same lines, and now Ada is the one told to look.
    let hold = lines_of(&weave, file, &[held("two", 99)]).unwrap();
    let now = writers(&weave, hold);
    let met = overlaps(&now);
    assert_eq!((met.len(), met[0].first, met[0].by), (1, 1, By::Hold));
    let told = tell("two", 2, "r2", &now, &met);
    assert!(
        told.iter()
            .all(|(agent, signal)| (agent == "ada") == (signal.kind == Kind::Changed))
    );
}

fn head(repo: &Path, name: &str) -> GitOid {
    ref_oid(repo, name).unwrap().unwrap()
}

fn commit(repo: &Path, files: &[(&str, &str)], message: &str) -> GitOid {
    for (path, text) in files {
        fs::write(repo.join(path), text).unwrap();
    }
    peer(repo, &["add", "-A"]);
    peer(repo, &["commit", "-q", "--allow-empty", "-m", message]);
    head(repo, "HEAD")
}

#[test]
fn code_weave_a_copy_of_a_commit_is_proved_by_its_trees_and_never_by_its_words() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    peer(repo, &["init", "-q", "-b", "main"]);
    let base = commit(repo, &[("a", "1\n"), ("b", "1\n"), ("c", "1\n")], "base");
    peer(repo, &["checkout", "-qb", "work"]);
    let one = commit(repo, &[("a", "2\n")], "change a");
    let two = commit(repo, &[("b", "2\n")], "change b");
    // Main moves, takes the first commit under another message, and gets a false friend: the same words, other bytes.
    peer(repo, &["checkout", "-q", "main"]);
    let moved = commit(repo, &[("c", "2\n")], "change c");
    peer(repo, &["cherry-pick", &one.to_string()]);
    peer(
        repo,
        &[
            "commit",
            "-q",
            "--amend",
            "-m",
            "nothing alike",
            "--author",
            "Else <else@example.com>",
        ],
    );
    let picked = head(repo, "HEAD");
    let friend = commit(repo, &[("b", "3\n")], "change b");
    // The branch is rebased onto main's first move.
    peer(repo, &["checkout", "-q", "work"]);
    peer(repo, &["branch", "before"]);
    peer(
        repo,
        &[
            "rebase",
            "-q",
            "--onto",
            &moved.to_string(),
            &base.to_string(),
            "work",
        ],
    );
    let branch = head(repo, "work");
    let history = History::read(
        repo,
        &["work", "main", "before"].map(|name| head(repo, name)),
        64,
    )
    .unwrap();
    let first = history.0[&branch].parents[0];
    let tips = Tips {
        branch,
        base: moved,
        before: Some(two),
        target: Some(head(repo, "main")),
        others: &[head(repo, "main")],
    };
    let set = history.provenance(tips);
    assert_eq!(set.rebased, [(first, one), (branch, two)].into());
    assert_eq!(
        set.landed,
        [(first, picked)].into(),
        "its words differ and it is the same change; {friend} has the same words and is not"
    );
    assert_eq!(set.cherry_picks, [(first, picked)].into());
    assert_eq!(
        set.bases,
        [(b"a".to_vec(), base), (b"b".to_vec(), base)].into()
    );
    assert_eq!(
        set.origins,
        [
            (b"a".to_vec(), first),
            (b"b".to_vec(), branch),
            (b"c".to_vec(), moved)
        ]
        .into()
    );
    assert!(
        History::read(repo, &[branch], 2).is_err(),
        "a part of the history is not passed off as all of it"
    );

    // The same change twice in the line it is looked for in: which of the two it came from is not known.
    peer(repo, &["checkout", "-q", "main"]);
    peer(repo, &["checkout", "-qb", "twice", &moved.to_string()]);
    let x = commit(repo, &[("a", "2\n")], "x");
    commit(repo, &[("a", "1\n")], "back");
    let y = commit(repo, &[("a", "2\n")], "y");
    let history = History::read(repo, &[y, branch], 64).unwrap();
    assert_eq!(history.copy_of(first, &[x].into()), Some(x));
    assert_eq!(history.copy_of(first, &[x, y].into()), None);
    // A merge and an empty commit prove nothing.
    let empty = commit(repo, &[], "empty");
    peer(
        repo,
        &["merge", "-q", "--no-ff", "-m", "merge", &branch.to_string()],
    );
    let merge = head(repo, "HEAD");
    let history = History::read(repo, &[merge], 64).unwrap();
    assert_eq!(
        (
            history.copy_of(empty, &[x, y].into()),
            history.copy_of(merge, &[x, y].into())
        ),
        (None, None)
    );
    // `a` came to the merge from both sides, by two commits: none of them is its origin.
    let set = history.provenance(Tips {
        branch: merge,
        base,
        before: None,
        target: None,
        others: &[],
    });
    assert_eq!(
        (set.origins.get(&b"a"[..]), set.origins.get(&b"b"[..])),
        (None, Some(&branch))
    );
}

#[test]
fn code_weave_events_of_any_number_are_one_look_and_a_gap_is_never_forgotten() {
    let events = Invalidations::default();
    assert_eq!(events.take(Duration::ZERO), None);
    events.mark(false);
    events.mark(true);
    events.mark(false);
    assert_eq!(events.take(Duration::ZERO), Some(Due { gap: true }));
    assert_eq!(events.take(Duration::ZERO), None, "one slot, taken once");
    std::thread::scope(|scope| {
        let waits = scope.spawn(|| events.take(Duration::from_secs(30)));
        events.mark(false);
        assert_eq!(waits.join().unwrap(), Some(Due { gap: false }));
    });
}

/// A checkout whose states are written down: each ask for the state takes the next, and the last stays.
struct Written {
    states: VecDeque<&'static str>,
    scans: usize,
}

impl Checkout for Written {
    fn state(&mut self) -> io::Result<CheckoutState> {
        let now = if self.states.len() > 1 {
            self.states.pop_front()
        } else {
            self.states.front().copied()
        };
        Ok(CheckoutState {
            head: now.map(str::to_owned),
            ref_name: None,
            index_dev_ino: None,
        })
    }
    fn scan(&mut self, state: &CheckoutState) -> io::Result<Scan> {
        self.scans += 1;
        // Read in the middle of a move: what it read is no one state's.
        if state.head.as_deref() == Some("broken") {
            return Err(io::Error::other("gone"));
        }
        Ok([(
            state.head.clone().unwrap(),
            vec![Hunk {
                base: Stretch::new(0, 1),
                added: b"x".to_vec(),
            }],
        )]
        .into())
    }
}

#[test]
fn code_weave_a_checkout_that_moves_is_read_again_and_given_up_after_five() {
    let look = |states: &[&'static str]| {
        let mut checkout = Written {
            states: states.iter().copied().collect(),
            scans: 0,
        };
        let seen = Observer::default().look(&mut checkout, Due::default());
        (
            seen.map(|seen| seen.unwrap().state.head.unwrap()),
            checkout.scans,
        )
    };
    assert!(matches!(look(&["a", "a"]), (Ok(head), 1) if head == "a"));
    assert!(
        matches!(look(&["a", "b", "b"]), (Ok(head), 2) if head == "b"),
        "what was read of the first is not shown"
    );
    assert!(matches!(look(&["broken", "b", "b"]), (Ok(head), 2) if head == "b"));
    assert!(matches!(look(&["a", "b", "c", "d", "e", "e"]), (Ok(head), 5) if head == "e"));
    assert!(matches!(
        look(&["a", "b", "c", "d", "e", "f", "f"]),
        (Err(LookError::Moved), MOST_TRIES)
    ));
    assert!(
        matches!(look(&["broken", "broken"]), (Err(LookError::Io(_)), 1)),
        "what fails in a checkout that stands still has failed"
    );
}

#[test]
fn code_weave_a_look_at_a_real_checkout_sees_other_bytes_on_the_same_lines() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    peer(repo, &["init", "-q", "-b", "main"]);
    commit(
        repo,
        &[
            ("a file", "1\n2\n3\n4\n5\n"),
            ("bin", "\0one"),
            ("gone", "x\n"),
        ],
        "base",
    );
    let (mut observer, mut checkout) = (Observer::default(), GitCheckout(repo.to_owned()));
    let mut look = |gap| observer.look(&mut checkout, Due { gap }).unwrap();
    let first = look(false).unwrap();
    assert_eq!(
        (first.state.ref_name.as_deref(), first.files.len()),
        (Some("refs/heads/main"), 0)
    );
    assert_eq!(look(false), None, "an event without a change is no news");

    fs::write(repo.join("a file"), "1\nTWO\n3\n4\n4.5\n5\n").unwrap();
    fs::write(repo.join("bin"), "\0two").unwrap();
    fs::remove_file(repo.join("gone")).unwrap();
    fs::write(repo.join("new"), "n\n").unwrap();
    let seen = look(false).unwrap();
    assert_eq!(
        seen.files["a file"],
        [Stretch::new(1, 2), Stretch::new(4, 4)],
        "one line changed, and something put in after line 4"
    );
    assert_eq!(
        seen.files.keys().collect::<Vec<_>>(),
        ["a file", "bin", "gone", "new"]
    );
    assert_eq!(seen.files["gone"], [Stretch::new(0, 1)]);
    assert_eq!(look(false), None);

    for (path, bytes) in [
        ("a file", "1\nDUO\n3\n4\n4.5\n5\n"),
        ("new", "m\n"),
        ("bin", "\0ten"),
    ] {
        fs::write(repo.join(path), bytes).unwrap();
        let again = look(false).expect("the same lines, other bytes");
        assert_eq!(again.files, seen.files, "{path}");
    }
    assert!(
        look(true).is_some(),
        "after a gap what was known is not trusted"
    );
    assert_eq!(look(false), None);
    peer(repo, &["add", "-A"]);
    assert!(look(false).is_some(), "the index was replaced");
    peer(repo, &["commit", "-qm", "all"]);
    assert!(look(false).unwrap().files.is_empty());
}

//! The steps of a native turn in the clock's journal: an intent is written before its effect, only the effect's own
//! receipt finishes it, and the work goes on after a hold, a crash or a late receipt without being done twice.

use crate::clock_journal::{at, journal, open, request, start};
use crate::record::{Decision, NativeState, NativeStep, Request, Store, read_events};
use std::fs;
use tempfile::TempDir;

fn begin(store: &mut Store, session: &str, prior: u64) {
    start(store, request(session, prior, 1), prior * 3_600_000);
}

fn step(session: &str, ordinal: u64, operation: &str, after: Option<&str>) -> NativeStep {
    NativeStep {
        vault: "v".into(),
        resident: "p".into(),
        session: session.into(),
        turn: Some("u".into()),
        order: Some("order".into()),
        attempt: Some(2),
        ordinal,
        operation: operation.into(),
        tool: (operation == "import").then(|| format!("tool-{ordinal}")),
        input: [1; 32],
        policy: [2; 32],
        call: format!("effect-{session}-{ordinal}"),
        after: after.map(String::from),
    }
}

fn applied(next: &str) -> NativeState {
    NativeState::Applied {
        effect: "patch".into(),
        next: next.into(),
    }
}

fn posted() -> NativeState {
    NativeState::Complete {
        receipt: "posted".into(),
    }
}

/// The far side's receipt of `seen`, told for `step`.
fn observe(
    store: &mut Store,
    step: &NativeStep,
    seen: &NativeStep,
    state: &NativeState,
) -> std::io::Result<()> {
    store.native_step(step, Some(&|_| Some((seen.clone(), state.clone()))))
}

fn done(store: &mut Store, step: &NativeStep, state: NativeState) {
    store.native_step(step, None).unwrap();
    assert_eq!(
        read_events(&store.dir, "v", "w").unwrap(),
        store.events(),
        "the intent is on disk first"
    );
    observe(store, step, step, &state).unwrap();
}

fn bytes(store: &Store) -> Vec<u8> {
    fs::read(store.dir.join("events.jsonl")).unwrap()
}

/// The controller died in `session`: opened again, it is ended once, as unknown.
fn crashed(root: &TempDir, store: Store, session: &str) -> Store {
    drop(store);
    let mut store = open(root).unwrap();
    assert!(store.recover(None).unwrap());
    let saved = bytes(&store);
    assert!(store.recover(None).unwrap());
    assert_eq!(bytes(&store), saved);
    let ends = store
        .events()
        .iter()
        .filter(|e| e["kind"] == "end" && e["session"] == session);
    assert_eq!(ends.map(|e| &e["outcome"]).collect::<Vec<_>>(), ["unknown"]);
    store
}

/// An intent without a receipt lets nothing else of the work go on, also in a later session.
#[test]
fn native_frontier() {
    let (root, mut store) = journal();
    let edit = step("a", 1, "import", None);
    assert!(store.native_step(&edit, None).is_err(), "no session yet");
    begin(&mut store, "a", 0);
    store.native_step(&edit, None).unwrap();
    assert!(store.native_step(&edit, None).is_err());
    assert!(store.close("a", "success", Some(0), None, Some(1)).is_err());
    let busy = Request {
        busy: true,
        ..request("b", 1, 1)
    };
    assert_eq!(store.admit(&busy, at(5)).unwrap(), Decision::Busy);
    let mut store = crashed(&root, store, "a");
    assert_eq!(store.native_fold("p", "a").unwrap(), [(edit.clone(), None)]);
    assert!(store.native_fold("other", "a").unwrap().is_empty());
    begin(&mut store, "b", 1);
    for next in [
        step("b", 1, "import", None),
        step("b", 2, "close", Some("guess")),
    ] {
        assert!(store.native_step(&next, None).is_err());
    }
    // Its late receipt opens the way, once.
    observe(&mut store, &edit, &edit, &applied("post")).unwrap();
    let saved = bytes(&store);
    observe(&mut store, &edit, &edit, &applied("post")).unwrap();
    assert_eq!(bytes(&store), saved);
    done(&mut store, &step("b", 2, "close", Some("post")), posted());
    assert!(
        store
            .finish("b", "complete", Some(0), None, Some(7), Some("other"))
            .is_err()
    );
    store
        .finish("b", "complete", Some(0), None, Some(7), Some("u"))
        .unwrap();
}

/// A held step parks the work until the same hold is cleared; the last step is posted once.
#[test]
fn parked() {
    let (root, mut store) = journal();
    begin(&mut store, "a", 0);
    for (n, after, next) in [(1, None, "inspect"), (2, Some("inspect"), "limit")] {
        done(&mut store, &step("a", n, "import", after), applied(next));
    }
    let cap = step("a", 3, "cap", Some("limit"));
    done(
        &mut store,
        &cap,
        NativeState::Held {
            hold: "park".into(),
            next: "checkpoint".into(),
        },
    );
    let cleared = |hold: &str| NativeState::Cleared {
        hold: hold.into(),
        clearance: "approved".into(),
        next: "checkpoint".into(),
    };
    let saved = bytes(&store);
    assert!(observe(&mut store, &cap, &cap, &cleared("elsewhere")).is_err());
    assert!(
        store
            .native_step(&step("a", 4, "close", Some("checkpoint")), None)
            .is_err()
    );
    assert!(store.close("a", "success", Some(0), None, Some(5)).is_err());
    assert_eq!(saved, bytes(&store));
    store.close("a", "held", None, None, None).unwrap();
    drop(store);

    let mut store = open(&root).unwrap();
    observe(&mut store, &cap, &cap, &cleared("park")).unwrap();
    assert_eq!(
        store.native_fold("p", "a").unwrap()[2],
        (cap, Some(cleared("park")))
    );
    begin(&mut store, "b", 1);
    // The first tool ran already, whatever number its call has now.
    let mut again = step("b", 4, "import", Some("checkpoint"));
    again.tool = Some("tool-1".into());
    for next in [again, step("b", 4, "close", Some("forged"))] {
        assert!(store.native_step(&next, None).is_err());
    }
    let close = step("b", 4, "close", Some("checkpoint"));
    store.native_step(&close, None).unwrap();
    let mut store = crashed(&root, store, "b");
    observe(&mut store, &close, &close, &posted()).unwrap();
    assert_eq!(
        store.native_fold("p", "b").unwrap(),
        [(close, Some(posted()))]
    );
    begin(&mut store, "c", 2);
    assert!(
        store
            .native_step(&step("c", 1, "close", None), None)
            .is_err()
    );
}

#[test]
fn damaged() {
    for torn in [true, false] {
        let (root, mut store) = journal();
        begin(&mut store, "a", 0);
        let edit = step("a", 1, "import", None);
        store.native_step(&edit, None).unwrap();
        let whole = String::from_utf8(bytes(&store)).unwrap();
        let broken = if torn {
            whole.trim_end().to_string()
        } else {
            whole.replace("tool-1", "tool-2")
        };
        let path = store.dir.join("events.jsonl");
        fs::write(&path, &broken).unwrap();
        assert!(observe(&mut store, &edit, &edit, &applied("next")).is_err());
        assert!(store.native_fold("p", "a").is_err() && store.recover(None).is_err());
        drop(store);
        assert!(open(&root).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), broken);
    }
}

#[test]
fn receipt_binds_both_digests() {
    let (_root, mut store) = journal();
    begin(&mut store, "a", 0);
    let edit = step("a", 1, "import", None);
    store.native_step(&edit, None).unwrap();
    for bit in 0..512 {
        let mut proof = edit.clone();
        let digest = if bit < 256 {
            &mut proof.input
        } else {
            &mut proof.policy
        };
        digest[(bit / 8) % 32] ^= 1 << (bit % 8);
        assert!(
            observe(&mut store, &edit, &proof, &applied("next")).is_err(),
            "bit {bit}"
        );
    }
    assert_eq!(store.native_fold("p", "a").unwrap(), [(edit, None)]);
}

//! The steps of a native turn in the clock's journal: an intent is written before its effect, only the effect's own
//! receipt finishes it, and the work goes on after a hold, a crash or a late receipt without being done twice.
#[path = "../../src/clock/record.rs"]
mod record;

use record::{Decision, NativeState, NativeStep, Request, Store, Time, create_dir, read_events};
use std::fs;
use tempfile::TempDir;

const HOUR: u64 = 3_600_000;

fn clock() -> TempDir {
    let root = tempfile::tempdir().unwrap();
    create_dir(&root.path().join("v")).unwrap();
    root
}

fn open(root: &TempDir) -> std::io::Result<Store> {
    Store::open_clock(root.path(), "v", "w", "r")
}

fn at(ms: u64) -> Time {
    Time {
        elapsed_ms: ms,
        wall_ms: ms,
        boot_id: "boot".into(),
    }
}

fn request(session: &str, prior_takes: u64, busy: bool) -> Request {
    Request {
        session: session.into(),
        call: format!("take-{session}"),
        lead: "p".into(),
        carrier: "c".into(),
        due_token: session.into(),
        reason: "due".into(),
        prior_takes,
        gap_s: 60,
        per_hour: 1,
        busy,
    }
}

fn begin(store: &mut Store, session: &str, prior: u64) {
    let now = prior * HOUR;
    assert_eq!(
        store
            .admit(&request(session, prior, false), at(now))
            .unwrap(),
        Decision::Admit
    );
    store
        .won(session, prior + 1, &format!("win-{session}"), "due")
        .unwrap();
    store.start(session, at(now)).unwrap();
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
    let root = clock();
    let mut store = open(&root).unwrap();
    let edit = step("a", 1, "import", None);
    assert!(store.native_step(&edit, None).is_err(), "no session yet");
    begin(&mut store, "a", 0);
    store.native_step(&edit, None).unwrap();
    assert!(store.native_step(&edit, None).is_err());
    assert!(store.close("a", "success", Some(0), None, Some(1)).is_err());
    // Another poll of the clock changes nothing of it.
    assert_eq!(
        store.admit(&request("b", 1, true), at(5)).unwrap(),
        Decision::Busy
    );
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
    let root = clock();
    let mut store = open(&root).unwrap();
    begin(&mut store, "a", 0);
    done(
        &mut store,
        &step("a", 1, "import", None),
        applied("inspect"),
    );
    done(
        &mut store,
        &step("a", 2, "import", Some("inspect")),
        applied("limit"),
    );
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

/// A journal that was cut or changed under the controller is believed by nobody, and is left as it is.
#[test]
fn damaged() {
    for torn in [true, false] {
        let root = clock();
        let mut store = open(&root).unwrap();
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

/// One bit of difference in the receipt's identity leaves the intent open.
#[test]
fn receipt_binds_both_digests() {
    let root = clock();
    let mut store = open(&root).unwrap();
    begin(&mut store, "a", 0);
    let edit = step("a", 1, "import", None);
    store.native_step(&edit, None).unwrap();
    for bit in [0, 9, 255, 256, 300, 511] {
        let mut proof = edit.clone();
        let digest = if bit < 256 {
            &mut proof.input
        } else {
            &mut proof.policy
        };
        digest[(bit / 8) % 32] ^= 1 << (bit % 8);
        assert!(observe(&mut store, &edit, &proof, &applied("next")).is_err());
    }
    assert_eq!(store.native_fold("p", "a").unwrap(), [(edit, None)]);
}

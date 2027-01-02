use crate::record::{self, Decision, Request, Store, Time};
use tempfile::TempDir;

pub fn open(root: &TempDir) -> std::io::Result<Store> {
    Store::open_clock(root.path(), "v", "w", "r")
}

pub fn journal() -> (TempDir, Store) {
    let root = tempfile::tempdir().unwrap();
    record::create_dir(&root.path().join("v")).unwrap();
    let store = open(&root).unwrap();
    (root, store)
}

pub fn at(ms: u64) -> Time {
    Time {
        elapsed_ms: ms,
        wall_ms: ms,
        boot_id: "boot".into(),
    }
}

pub fn request(session: &str, prior_takes: u64, per_hour: u64) -> Request {
    Request {
        session: session.into(),
        call: format!("take-{session}"),
        lead: "p".into(),
        carrier: "c".into(),
        due_token: session.into(),
        reason: "due".into(),
        prior_takes,
        gap_s: 60,
        per_hour,
        busy: false,
        epoch: 0,
    }
}

pub fn start(store: &mut Store, request: Request, ms: u64) {
    let session = &request.session;
    assert_eq!(store.admit(&request, at(ms)).unwrap(), Decision::Admit);
    store
        .won(
            session,
            request.prior_takes + 1,
            &format!("win-{session}"),
            "due",
        )
        .unwrap();
    store.start(session, at(ms)).unwrap();
}

//! The Owner is sovereign in his own vault (the lane's page, point 7): as the Owner, with his own key, he runs a
//! program of his own and moves a branch, each with no confirm, no wait and no guard's refusal.
//!
//! The third act of the row, opening a sealed row, waits for the core to seal a row (the row `policy-seal`); a
//! question row of `owner-sovereign` says so.

use super::*;
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::store::RowKey;
use pack_code_history::forms::{Kept, RegisterArgs, RepositoryNamed};
use pack_code_mode::forms::RunState;
use pack_git_bridge::forms::{OriginMoveArgs, OriginMoved, PushArgs, RefUpdate};

/// A record of `text` the Owner puts at `home()` with his own key, stated by him and written from no row.
fn owners_record(vault: &mut Vault, text: &str) -> Id {
    let put = PutRecordInput {
        kind: Name::new("memory.record"),
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: core_pack_api::rows::scope::level::PRIVATE,
        written_from: Vec::new(),
        origin: b"owner-sovereign-program".to_vec(),
    };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&put).expect("plain data"), ..Default::default() };
    let (bytes, _) = proofs_host::done(vault.call(None, PUT_RECORD, frame, home()), &PUT_RECORD);
    let key: RowKey = proofs_host::decode(&bytes);
    Id::from_stored(&key.key).expect("a record's key is its id")
}

fn owner_call<T: serde::Serialize>(vault: &mut Vault, verb: Name, args: &T) -> CallAnswer {
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(args).expect("plain data"), ..Default::default() };
    vault.owner_frame(verb, frame, home())
}

fn oid(n: u8) -> String {
    format!("{:040x}", u128::from(n) + 0xabc0)
}

#[test]
fn owner_sovereign() {
    // A program of his own: with the review key at its default (on), the Owner's own record runs to its end at
    // once. No run is parked, no guest waits on a reviewer.
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    review_on(&mut vault);
    let record = owners_record(&mut vault, "# list\n");
    let named = Execute { code: String::new(), input: b"marker-input-kestrel".to_vec(), imports: vec![notes::LIST], source: CodeSource::Record { record }, framed: Vec::new() };
    let answer = vault.owner_answer(verbs::EXECUTE, &named, home());
    assert!(!matches!(answer, CallAnswer::Held { .. }), "the Owner's own program is not held for a confirm: {answer:?}");
    let ran = answer_of(answer);
    assert_eq!(ran.state, RunState::Finished, "the Owner's own program runs with no review");
    assert_eq!(script.loaded.load(Ordering::SeqCst), 1, "its guest was started");
    let resumed = vault.owner_answer(verbs::RESUME, &run_named(ran.run), home());
    assert_ne!(proofs_host::refused(resumed).word, pack_code_mode::words::REVIEW_NEEDED, "a resume of it waits on no reviewer either");

    // A branch moved: the Owner's plain `git.push` of a standing ref is neither refused for a forcing verb nor held
    // for his confirm; it reaches the landing rules at once. No ref can stand in this build (a commit's objects come
    // with G32, G3), so the move finds the branch absent: `git.ref_moved`, the data's answer, not a guard's.
    let mut vault = Vault::open(Build::default().with_pack(pack_code_history::declaration(), pack_code_history::body()).with_pack(pack_git_bridge::declaration(), pack_git_bridge::body()));
    vault.install(&pack_code_history::declaration());
    vault.install(&pack_git_bridge::declaration());
    let named: RepositoryNamed = proofs_host::decode(&proofs_host::done(owner_call(&mut vault, pack_code_history::verbs::REPO_REGISTER, &RegisterArgs { name: "his repository".into(), kept: Kept::InVault, came_from: String::new() }), &pack_code_history::verbs::REPO_REGISTER).0);
    let origin = OriginMoveArgs { repository: named.repository, machine: Id::of(TEST, &[b"his machine"]) };
    let moved: OriginMoved = proofs_host::decode(&proofs_host::done(owner_call(&mut vault, pack_git_bridge::verbs::ORIGIN_MOVE, &origin), &pack_git_bridge::verbs::ORIGIN_MOVE).0);
    assert_eq!(moved.number, 1, "the Owner moves his origin with no confirm");
    for (old, new) in [(Some(1), Some(2)), (Some(1), None)] {
        let push = PushArgs { repository: named.repository, expect_origin: 1, moves: vec![RefUpdate { name: "refs/heads/main".into(), old_oid: old.map(oid), new_oid: new.map(oid) }] };
        let answer = owner_call(&mut vault, pack_git_bridge::verbs::PUSH, &push);
        let CallAnswer::Refused { refusal, .. } = &answer else { panic!("the push reached the landing rules: {answer:?}") };
        assert_eq!(refusal.word.as_str(), "git.ref_moved", "the Owner's move is taken as it is, no forcing verb asked: {answer:?}");
    }
}

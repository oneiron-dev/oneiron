//! The build cache in a real, rooted vault through the base host and the Gate (`proofs-host`): one test per sentence
//! of the gate (brief build-cache, section 6), named as the sentence, and the four every pack owes. Every row is
//! written through a verb; nothing is given by hand but the install (the core's verb and one tick).

use core_gate::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use pack_build_cache::forms::*;
use pack_build_cache::{body, declaration, kinds, verbs, words};
use proofs_host::{Build, Vault, decode, done, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;

const TEST: Purpose = Purpose::new("buildcache.gate_test");

fn project() -> Place {
    Place::whole_world(Id::of(TEST, &[b"a repository's project"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another project"]))
}

fn id(text: &str) -> Id {
    Id::of(TEST, &[text.as_bytes()])
}

fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

/// A frame whose place is `place` (every verb of the pack reads its place from the input).
fn frame<T: Serialize>(args: &T, place: Place) -> ActInput {
    ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

fn owner_answer<T: Serialize>(vault: &mut Vault, verb: Name, args: &T, place: Place) -> CallAnswer {
    vault.owner_frame(verb, frame(args, place), place)
}

fn owner<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T, place: Place) -> O {
    decode(&done(owner_answer(vault, verb.clone(), args, place), &verb).0)
}

const OUTPUT_BYTES: &[u8] = b"distinctive-output-bytes-7f3a";
const LOG_BYTES: &[u8] = b"distinctive-log-line-91c2";

fn step(source: &[u8]) -> Step {
    Step {
        argv: vec!["cc".into(), "-c".into(), "main.c".into()],
        env: [("LANG".to_string(), "C".to_string())].into_iter().collect(),
        platform: [("OSFamily".to_string(), "linux".to_string()), ("toolchain".to_string(), "cc-14".to_string())].into_iter().collect(),
        declared_outputs: vec!["out/main.o".into()],
        inputs: vec![NamedInput { name: "source".into(), value: InputValue::Digest(ReapiDigest::of(source)) }],
    }
}

fn store_args(step: Step, output: &[u8], run: &str, tree: &str, proved: bool) -> StoreArgs {
    StoreArgs {
        step,
        outputs: vec![OutputFile { path: "out/main.o".into(), bytes: output.to_vec() }],
        exit_code: 0,
        log: LOG_BYTES.to_vec(),
        run: id(run),
        run_tree: id(tree),
        fence: Fence { name: "sandbox".into(), proved },
    }
}

fn lookup(vault: &mut Vault, key: ReapiDigest, tree: &str) -> LookupOutput {
    owner(vault, verbs::LOOKUP, &LookupArgs { key, run_tree: Some(id(tree)), read: Some(OutputRead { path: "out/main.o".into(), from: 0, len: OUTPUT_BYTES.len() as u64 }) }, project())
}

fn hit(output: LookupOutput) -> ResultSeen {
    match output {
        LookupOutput::Hit(seen) => seen,
        other => panic!("a hit was expected: {other:?}"),
    }
}

/// Sentence 1, and the first of the four every pack owes (installed and used with no step by hand).
#[test]
fn store_then_lookup_with_the_same_key_gives_the_same_paths_and_hashes_and_names_the_run_that_made_it() {
    let mut vault = installed();
    let stored: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let key: KeyOutput = owner(&mut vault, verbs::KEY, &step(b"int main;"), project());
    assert_eq!(stored.key, key.key);
    let seen = hit(lookup(&mut vault, key.key, "tree-1"));
    assert_eq!(seen.result, stored.result);
    assert_eq!(seen.outputs.len(), 1);
    assert_eq!(seen.outputs[0].path, "out/main.o");
    assert_eq!(seen.outputs[0].sha256, ReapiDigest::of(OUTPUT_BYTES).hash);
    assert_eq!(seen.outputs[0].size_bytes, OUTPUT_BYTES.len() as u64);
    assert_eq!(seen.bytes.as_deref(), Some(OUTPUT_BYTES));
    assert_eq!(seen.log, LOG_BYTES);
    assert_eq!(seen.run, id("run-1"));
}

/// Sentence 2.
#[test]
fn one_input_changed_is_a_miss_two_callers_get_one_key_and_another_tool_or_platform_another_key() {
    let mut vault = installed();
    let _: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let changed: KeyOutput = owner(&mut vault, verbs::KEY, &step(b"int main(void);"), project());
    assert_eq!(lookup(&mut vault, changed.key, "tree-1"), LookupOutput::Missed);
    // Two callers (the Owner and a member) of one step: one key.
    let member = vault.let_in("a member", Some(project()));
    let first: KeyOutput = owner(&mut vault, verbs::KEY, &step(b"int main;"), project());
    let second: KeyOutput = decode(&done(vault.call(Some(member.key), verbs::KEY, frame(&step(b"int main;"), project()), project()), &verbs::KEY).0);
    assert_eq!(first, second);
    let mut tool = step(b"int main;");
    tool.platform.insert("toolchain".into(), "cc-15".into());
    let mut platform = step(b"int main;");
    platform.platform.insert("OSFamily".into(), "macos".into());
    for other in [tool, platform] {
        let other: KeyOutput = owner(&mut vault, verbs::KEY, &other, project());
        assert_ne!(other.key, first.key);
    }
}

/// Sentence 3, and the second of the four (close, reopen and tick with the same result once).
#[test]
fn close_reopen_and_tick_the_result_still_hits_nothing_is_recovered_and_no_row_of_a_running_build_exists() {
    let mut vault = installed();
    let stored: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let before = vault.stored_rows().into_iter().filter(|(k, _)| k.table == kinds::RESULT).count();
    vault.reopen();
    vault.tick_after(1_000);
    assert_eq!(hit(lookup(&mut vault, stored.key, "tree-1")).result, stored.result);
    // One result row: none was made again at the open, and the pack keeps no row of a running build.
    let after: Vec<_> = vault.stored_rows().into_iter().filter(|(k, _)| k.table.as_str().starts_with("buildcache")).collect();
    assert_eq!((before, after.len()), (1, 1), "{after:?}");
}

/// Sentence 6, first half: with `buildcache.share` at `vault` no read from another vault is served.
#[test]
fn with_share_at_vault_no_read_from_another_vault_is_served() {
    let mut first = installed();
    let stored: StoreOutput = owner(&mut first, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    assert!(matches!(lookup(&mut first, stored.key, "tree-1"), LookupOutput::Hit(_)));
    let mut other = installed();
    assert_eq!(lookup(&mut other, stored.key, "tree-1"), LookupOutput::Missed);
}

/// Sentence 7, first half (CHOICE[BCACHE-4]).
#[test]
fn two_results_under_one_key_whose_outputs_differ_are_both_kept_the_key_differs_and_neither_is_used_by_another_caller() {
    let mut vault = installed();
    let a: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let b: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), b"other bytes", "run-2", "tree-2", true), project());
    assert_eq!(a.key, b.key);
    assert_ne!(a.result, b.result);
    let kept = vault.stored_rows().into_iter().filter(|(k, _)| k.table == kinds::RESULT).count();
    assert_eq!(kept, 2);
    vault.reopen();
    assert_eq!(lookup(&mut vault, a.key, "tree-3"), LookupOutput::Differs);
    // Each run tree still finds its own.
    assert_eq!(hit(lookup(&mut vault, a.key, "tree-1")).result, a.result);
}

/// Sentence 7, second half: a result whose inputs are not a named commit is used only by the run tree that made it.
#[test]
fn a_result_whose_inputs_are_not_a_named_commit_is_used_only_by_the_run_tree_that_made_it() {
    let mut vault = installed();
    let a: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    assert_eq!(lookup(&mut vault, a.key, "tree-2"), LookupOutput::Missed);
    assert_eq!(hit(lookup(&mut vault, a.key, "tree-1")).result, a.result);
}

/// Sentence 8: every row is derived; after `buildcache.remove`, running the step again makes the same result.
#[test]
fn every_row_is_derived_and_after_remove_running_the_step_again_makes_the_same_result() {
    let d = declaration();
    // Data with no copy, money leaving and the owner locked out are not reached: no verb declares a loss, a guarded
    // effect or money, and every write is reversible work with a true undo.
    assert!(d.verbs.iter().all(|v| v.losses.is_empty() && v.money.is_none()));
    assert!(d.effects.iter().all(|e| !e.guarded));
    let mut vault = installed();
    let args = store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true);
    let first: StoreOutput = owner(&mut vault, verbs::STORE, &args, project());
    let removed: RemoveOutput = owner(&mut vault, verbs::REMOVE, &RemoveArgs { key: first.key, result: first.result }, project());
    assert_eq!(removed.removed, 1);
    assert_eq!(lookup(&mut vault, first.key, "tree-1"), LookupOutput::Missed);
    let again: StoreOutput = owner(&mut vault, verbs::STORE, &args, project());
    assert_eq!(again, first);
    let seen = hit(lookup(&mut vault, first.key, "tree-1"));
    assert_eq!(seen.bytes.as_deref(), Some(OUTPUT_BYTES));
}

/// The third of the four: a second reader who must not see does not see (in the same place without the power, and
/// in another place with it); a member may key and look up, and is not given store or remove.
#[test]
fn a_second_reader_who_must_not_see_does_not_see() {
    let mut vault = installed();
    let stored: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let stranger = vault.let_in("no grant", None);
    let asked = LookupArgs { key: stored.key, run_tree: Some(id("tree-1")), read: None };
    let no_power = refused(vault.call(Some(stranger.key), verbs::LOOKUP, frame(&asked, project()), project()));
    assert_eq!(no_power.word.as_str(), "grant.missing_power", "{no_power:?}");
    let member = vault.let_in("a member elsewhere", Some(elsewhere()));
    let there: LookupOutput = decode(&done(vault.call(Some(member.key), verbs::LOOKUP, frame(&asked, elsewhere()), elsewhere()), &verbs::LOOKUP).0);
    assert_eq!(there, LookupOutput::Missed);
    let store = refused(vault.call(Some(member.key), verbs::STORE, frame(&store_args(step(b"x"), b"y", "r", "t", true), elsewhere()), elsewhere()));
    assert_eq!(store.word.as_str(), "grant.missing_power", "{store:?}");
}

/// A step that cannot be keyed is refused with the pack's word, through the Gate.
#[test]
fn a_step_with_no_command_or_an_undeclared_output_is_refused() {
    let mut vault = installed();
    let mut empty = step(b"int main;");
    empty.argv.clear();
    assert_eq!(refused(owner_answer(&mut vault, verbs::KEY, &empty, project())).word, words::STEP_INVALID);
    let mut undeclared = store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true);
    undeclared.outputs[0].path = "out/other.o".into();
    assert_eq!(refused(owner_answer(&mut vault, verbs::STORE, &undeclared, project())).word, words::OUTPUT_UNDECLARED);
}

/// The fourth of the four: an erase reaches everything, with the body switched off. The Owner erases one result
/// row; no stored row then holds
/// its output's bytes, its log or its path (asserted first where they sit before the erase).
#[test]
fn an_erase_of_a_result_reaches_its_output_bytes_its_log_and_every_row() {
    let mut vault = installed();
    let _: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let before = vault.tables_holding(b"out/main.o");
    assert!(before.iter().any(|t| t.starts_with(kinds::RESULT.as_str())), "{before:?}");
    let (at, _) = vault.stored_rows().into_iter().find(|(k, _)| k.table == kinds::RESULT).expect("one result row");
    // The output's bytes and the log are large bytes beside the rows: two in use.
    assert_eq!(vault.machine.closed_store().blobs_in_use().len(), 2);
    // The body switched off: the erase is the core's alone.
    vault.build.bodies.clear();
    vault.reopen();
    let off = refused(owner_answer(&mut vault, verbs::KEY, &step(b"int main;"), project()));
    assert_eq!(off.word.as_str(), "gate.not_available_here", "the body is off: {off:?}");
    vault.erase(&at, project());
    vault.close();
    assert_eq!(vault.machine.closed_store().blobs_in_use().len(), 0);
    let files = std::fs::read_dir(vault.machine.data().join("blobs")).map(|files| files.count()).unwrap_or(0);
    assert_eq!(files, 0, "the files of the large bytes are freed");
    for distinctive in [OUTPUT_BYTES, LOG_BYTES, b"out/main.o".as_slice()] {
        let left = vault.tables_holding(distinctive);
        assert!(left.is_empty(), "{} stays in {left:?}", String::from_utf8_lossy(distinctive));
    }
}

/// An input named as a commit must be a `code.commit` row the act is shown: a row of another kind is refused.
#[test]
fn an_input_named_as_a_commit_that_is_no_commit_row_is_refused() {
    let mut vault = installed();
    let a: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let (result_row, _) = vault.stored_rows().into_iter().find(|(k, _)| k.table == kinds::RESULT).expect("one result row");
    vault.reopen();
    let mut named = step(b"int main;");
    named.inputs.push(NamedInput { name: "tree".into(), value: InputValue::Commit(result_row) });
    let refusal = refused(owner_answer(&mut vault, verbs::STORE, &store_args(named, OUTPUT_BYTES, "run-2", "tree-2", true), project()));
    assert_eq!(refusal.word, words::STEP_INVALID, "{refusal:?}");
    assert_eq!(hit(lookup(&mut vault, a.key, "tree-1")).result, a.result);
}

/// A result travels (the kind is derived and shared by the machines of the vault): stored on one machine, it hits on a
/// second after an exchange, with its output's bytes.
#[test]
fn a_result_stored_on_one_machine_hits_on_a_second_machine_of_the_vault_with_its_bytes() {
    let mut first = installed();
    let mut second = first.pair_a_second_machine();
    first.give_a_full_copy(&mut second);
    let stored: StoreOutput = owner(&mut first, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    // A member reads on the second machine (the machine's own key holds no Grant; proofs-host ph-8, ph-9).
    let member = first.let_in("a member", Some(project()));
    first.exchange_with(&mut second);
    second.reopen();
    let asked = LookupArgs { key: stored.key, run_tree: Some(id("tree-1")), read: Some(OutputRead { path: "out/main.o".into(), from: 0, len: OUTPUT_BYTES.len() as u64 }) };
    let seen = hit(decode(&done(second.call(Some(member.key), verbs::LOOKUP, frame(&asked, project()), project()), &verbs::LOOKUP).0));
    assert_eq!((seen.result, seen.bytes.as_deref()), (stored.result, Some(OUTPUT_BYTES)));
}

/// The invariant of the dropped reservation (old `build_cache/leg.rs`, FIX 9638 and FIX 9941): two callers of one key
/// both run, and equal outputs are ONE result: the second store answers the result that stands and adds no row; a
/// crashed run leaves nothing to reclaim, since no row of a running build exists.
#[test]
fn two_callers_of_one_key_with_equal_outputs_make_one_result() {
    let mut vault = installed();
    let first: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let second: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-2", "tree-2", true), project());
    assert_eq!(first, second);
    let rows = vault.stored_rows().into_iter().filter(|(k, _)| k.table == kinds::RESULT).count();
    assert_eq!(rows, 1);
}

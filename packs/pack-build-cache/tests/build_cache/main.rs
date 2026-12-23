//! The build cache in a real, rooted vault through the base host and the Gate (`proofs-host`): one test per sentence
//! of the gate (brief build-cache, section 6), named as the sentence, and the four every pack owes. Every row is
//! written through a verb; nothing is given by hand but the install (the core's verb and one tick).

use core_gate::CallAnswer;
use core_gate::types::{Receipt};
use core_grant::{Holder, Reach};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::base::hex;
use core_pack_api::rows::store::{Row, RowKey};
use pack_build_cache::forms::*;
use pack_build_cache::{body, declaration, keys, kinds, values, verbs};
use proofs_host::{Build, Vault, decode, done};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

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

/// The Owner's call, done: its output and the receipt the Gate wrote of it.
fn owner_with_receipt<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T, place: Place) -> (O, Receipt) {
    let (output, receipt) = done(owner_answer(vault, verb.clone(), args, place), &verb);
    (decode(&output), receipt)
}

fn owner<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T, place: Place) -> O {
    owner_with_receipt(vault, verb, args, place).0
}

const OUTPUT_BYTES: &[u8] = b"distinctive-output-bytes-7f3a";
const LOG_BYTES: &[u8] = b"distinctive-log-line-91c2";

fn pair(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

fn step(source: &[u8]) -> Step {
    Step {
        argv: vec!["cc".into(), "-c".into(), "main.c".into()],
        env: vec![pair("LANG", "C")],
        platform: vec![pair("toolchain", "cc-14"), pair("OSFamily", "linux")],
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

/// A lookup that asks for the whole of the one output; `tree` is the caller's word for its run tree.
fn asking(key: ReapiDigest, tree: &str) -> LookupArgs {
    LookupArgs { key, run_tree: Some(id(tree)), read: Some(OutputRead { path: "out/main.o".into(), from: 0, len: OUTPUT_BYTES.len() as u64 }), log: None }
}

fn lookup(vault: &mut Vault, key: ReapiDigest, tree: &str) -> LookupOutput {
    owner(vault, verbs::LOOKUP, &asking(key, tree), project())
}

fn hit(output: LookupOutput) -> ResultSeen {
    match output {
        LookupOutput::Hit(seen) => seen,
        other => panic!("a hit was expected: {other:?}"),
    }
}

/// The result rows on disk (the scan closes the vault: it is opened again).
fn result_rows(vault: &mut Vault) -> usize {
    let rows = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::RESULT).count();
    vault.reopen();
    rows
}

/// The rows of ids on disk, in key order: what each key begins with (the place and the step's key) and the result
/// it lists; every row's body is empty (the scan closes the vault: it is opened again).
fn rows_of_ids(vault: &mut Vault) -> Vec<(Vec<u8>, Id)> {
    let listed = |(at, row): (RowKey, Row)| {
        assert!(row.body.is_empty(), "a row of ids holds nothing but its key");
        let id = hex::decode_vec(std::str::from_utf8(&at.key[34..]).expect("hex")).and_then(|id| Id::from_stored(&id)).expect("a result's id");
        (at.key[..33].to_vec(), id)
    };
    let rows = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::RESULT_IDS).map(listed).collect();
    vault.reopen();
    rows
}

/// The results the rows of ids list.
fn ids_listed(vault: &mut Vault) -> Vec<Id> {
    rows_of_ids(vault).into_iter().map(|(_, id)| id).collect()
}

fn set_reuse_to_any(vault: &mut Vault) {
    done(vault.set(None, keys::REUSE, Value::Name(values::REUSE_ANY)), &Name::new("setting.set"));
}

/// Sentence 3, and the second of the four (close, reopen and tick with the same result once).
#[test]
fn close_reopen_and_tick_the_result_still_hits_nothing_is_recovered_and_no_row_of_a_running_build_exists() {
    let mut vault = installed();
    let stored: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let before = result_rows(&mut vault);
    vault.reopen();
    // Nothing is recovered: the tick after the open leaves its own receipt alone, which changed no row and ran no
    // act; it refused nothing and drained no owed work.
    let report = vault.tick_after(1_000);
    assert!(report.receipts.iter().all(|r| r.verb == Name::new("gate.tick") && r.changed.is_empty() && r.acts.is_empty()), "{:?}", report.receipts);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(report.drained, 0);
    assert_eq!(hit(lookup(&mut vault, stored.key, "tree-1")).result, stored.result);
    // One result: none was made again at the open. The pack's one table of its own holds the result's row of ids
    // and nothing else, so no row of a running build.
    let own_tables: Vec<_> = vault.stored_rows().into_iter().filter(|(k, _)| k.table.as_str().starts_with("buildcache")).map(|(_, row)| row.kind).collect();
    assert_eq!(own_tables, vec![kinds::RESULT_IDS]);
    vault.reopen();
    assert_eq!((before, result_rows(&mut vault)), (1, 1));
    assert_eq!(ids_listed(&mut vault), vec![stored.result]);
}

/// The old rule of a row that does not read, carried exactly: only the record under the key asked is admitted and
/// checked. A record of the kind at the same place that names no key (written past the pack, by the core's own
/// put of a record) fails no lookup and no store of another key.
#[test]
fn a_record_of_the_kind_that_stands_under_no_key_asked_fails_no_lookup_and_no_store() {
    let mut vault = installed();
    let stored: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let stray = (kinds::RESULT, "no result".to_string(), BTreeMap::<String, String>::new(), Source::ToolOutput, level::PRIVATE, Vec::<RowKey>::new(), b"a stray record".to_vec());
    let put = Name::new("memory.put_record");
    done(owner_answer(&mut vault, put.clone(), &stray, project()), &put);
    assert_eq!(result_rows(&mut vault), 2, "the stray record is of the kind and stands at the place");
    assert_eq!(hit(lookup(&mut vault, stored.key, "tree-1")).result, stored.result);
    let repeat: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    assert_eq!((repeat.result, repeat.written), (stored.result, false));
    let other: KeyOutput = owner(&mut vault, verbs::KEY, &step(b"int other;"), project());
    assert_eq!(lookup(&mut vault, other.key, "tree-1"), LookupOutput::Missed);
}

/// A result travels (the kind is derived and shared by the machines of the vault): stored on one machine, it hits on a
/// second after an exchange, with its output's bytes. The reader there is a member (the machine's own key holds no
/// Grant), so the Owner first sets `buildcache.reuse` to `any`.
#[test]
fn a_result_stored_on_one_machine_hits_on_a_second_machine_of_the_vault_with_its_bytes() {
    let mut first = installed();
    let mut second = first.pair_a_second_machine();
    first.give_a_full_copy(&mut second);
    let stored: StoreOutput = owner(&mut first, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    done(first.set(None, keys::REUSE, Value::Name(values::REUSE_ANY)), &Name::new("setting.set"));
    let member = first.let_in("a member", Some(project()));
    first.exchange_with(&mut second);
    second.reopen();
    let seen = hit(decode(&done(second.call(Some(member.key), verbs::LOOKUP, frame(&asking(stored.key, "tree-1"), project()), project()), &verbs::LOOKUP).0));
    assert_eq!((seen.result, seen.bytes.as_deref()), (stored.result, Some(OUTPUT_BYTES)));
}

/// With nothing set a result serves every reader who is shown it; once the Owner keeps results to their storers, another
/// caller runs the step itself.
#[test]
fn another_caller_gets_a_hit_with_nothing_set_and_a_miss_once_the_owner_keeps_results_to_their_storers()
 {
    let mut vault = installed();
    let stored: StoreOutput = owner(
        &mut vault,
        verbs::STORE,
        &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true),
        project(),
    );
    let member = vault.let_in("a member", Some(project()));
    let asked = |vault: &mut Vault| -> LookupOutput {
        decode(
            &done(
                vault.call(
                    Some(member.key),
                    verbs::LOOKUP,
                    frame(&asking(stored.key, "tree-2"), project()),
                    project(),
                ),
                &verbs::LOOKUP,
            )
            .0,
        )
    };
    assert_eq!(hit(asked(&mut vault)).result, stored.result);
    vault.put_setting(
        keys::REUSE,
        Value::Name(values::REUSE_NAMED_COMMIT_AND_PROVED_FENCE),
    );
    assert_eq!(asked(&mut vault), LookupOutput::Missed);
}

/// The invariant of the dropped reservation (old `build_cache/leg.rs`, FIX 9638 and FIX 9941): two callers of one key
/// both run and do not corrupt each other. Equal outputs of two runs are two rows that do not differ, each run keeps
/// a row of its own, and the same run handing in the same outputs again writes nothing: its answer says so, so the
/// undo of that store removes no row. A crashed run leaves nothing to reclaim: no row of a running build exists.
#[test]
fn two_runs_of_one_key_with_equal_outputs_do_not_differ_and_a_repeat_of_one_run_writes_nothing() {
    let mut vault = installed();
    let first: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let second: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-2", "tree-2", true), project());
    assert_ne!(first.result, second.result, "no run is answered another run's row");
    assert!(first.written && second.written);
    assert_eq!(result_rows(&mut vault), 2);
    assert!(matches!(lookup(&mut vault, first.key, "tree-2"), LookupOutput::Hit(_)));
    let repeat: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-2", "tree-2", true), project());
    assert_eq!((repeat.result, repeat.written), (second.result, false));
    assert_eq!(result_rows(&mut vault), 2);
}

mod held_remove;

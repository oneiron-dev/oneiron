//! The build cache in a real, rooted vault through the base host and the Gate (`proofs-host`): one test per sentence
//! of the gate (brief build-cache, section 6), named as the sentence, and the four every pack owes. Every row is
//! written through a verb; nothing is given by hand but the install (the core's verb and one tick).

use core_gate::CallAnswer;
use core_gate::types::{Receipt, ReceiptEnd};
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
use pack_build_cache::{body, declaration, keys, kinds, values, verbs, words};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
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

/// A member's lookup at the project (the role preset gives a member `buildcache.lookup`): another actor than the Owner.
fn lookup_as(vault: &mut Vault, member: &LetIn, args: &LookupArgs) -> LookupOutput {
    decode(&done(vault.call(Some(member.key), verbs::LOOKUP, frame(args, project()), project()), &verbs::LOOKUP).0)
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

/// Sentence 1, and the first of the four every pack owes (installed and used with no step by hand). The receipt
/// half: the receipts end in the pack's words `stored` and `hit`; the run is named in the hit's output (a read's
/// receipt names no id: need BCACHE-N1).
#[test]
fn store_then_lookup_with_the_same_key_gives_the_same_paths_and_hashes_and_names_the_run_that_made_it() {
    let mut vault = installed();
    let (stored, receipt): (StoreOutput, _) = owner_with_receipt(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    assert!(stored.written);
    assert_eq!(receipt.word, Some(words::STORED));
    let key: KeyOutput = owner(&mut vault, verbs::KEY, &step(b"int main;"), project());
    assert_eq!(stored.key, key.key);
    let (seen, receipt): (LookupOutput, _) = owner_with_receipt(&mut vault, verbs::LOOKUP, &asking(key.key, "tree-1"), project());
    assert_eq!(receipt.word, Some(words::HIT));
    let seen = hit(seen);
    assert_eq!(seen.result, stored.result);
    assert_eq!(seen.outputs.len(), 1);
    assert_eq!(seen.outputs[0].path, "out/main.o");
    assert_eq!(seen.outputs[0].sha256, ReapiDigest::of(OUTPUT_BYTES).hash);
    assert_eq!(seen.outputs[0].size_bytes, OUTPUT_BYTES.len() as u64);
    assert_eq!(seen.bytes.as_deref(), Some(OUTPUT_BYTES));
    assert_eq!(seen.run, id("run-1"));
}

/// A lookup hands out no bytes it was not asked for: no output and no log without a stretch named; the log's length
/// is told, and a stretch of the log is read when asked.
#[test]
fn a_lookup_gives_no_bytes_it_was_not_asked_for_and_a_stretch_of_the_log_when_asked() {
    let mut vault = installed();
    let stored: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let bare = LookupArgs { key: stored.key, run_tree: None, read: None, log: None };
    let seen = hit(owner(&mut vault, verbs::LOOKUP, &bare, project()));
    assert_eq!((seen.bytes, seen.log.len(), seen.log_bytes), (None, 0, LOG_BYTES.len() as u64));
    let with_log = LookupArgs { log: Some(Stretch { from: 12, len: 3 }), ..bare.clone() };
    assert_eq!(hit(owner(&mut vault, verbs::LOOKUP, &with_log, project())).log, &LOG_BYTES[12..15]);
    // A caller built against the lookup's form before `log` was added at its end is still read.
    let earlier_form = (stored.key, None::<Id>, None::<OutputRead>);
    assert_eq!(hit(owner(&mut vault, verbs::LOOKUP, &earlier_form, project())).result, stored.result);
    // A stretch past the end is refused with the core's own word, not with one word of the pack's for every refusal.
    let past = LookupArgs { log: Some(Stretch { from: 0, len: 1_000 }), ..bare };
    let refusal = refused(owner_answer(&mut vault, verbs::LOOKUP, &past, project()));
    assert_ne!(refusal.word, words::BYTES_NOT_HERE, "{refusal:?}");
}

/// Sentence 2.
#[test]
fn one_input_changed_is_a_miss_two_callers_get_one_key_and_another_tool_or_platform_another_key() {
    let mut vault = installed();
    let _: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let changed: KeyOutput = owner(&mut vault, verbs::KEY, &step(b"int main(void);"), project());
    let (missed, receipt): (LookupOutput, _) = owner_with_receipt(&mut vault, verbs::LOOKUP, &asking(changed.key, "tree-1"), project());
    assert_eq!((missed, receipt.word), (LookupOutput::Missed, Some(words::MISSED)));
    // Two callers (the Owner and a member) of one step: one key.
    let member = vault.let_in("a member", Some(project()));
    let first: KeyOutput = owner(&mut vault, verbs::KEY, &step(b"int main;"), project());
    let second: KeyOutput = decode(&done(vault.call(Some(member.key), verbs::KEY, frame(&step(b"int main;"), project()), project()), &verbs::KEY).0);
    assert_eq!(first, second);
    let mut tool = step(b"int main;");
    tool.platform[0] = pair("toolchain", "cc-15");
    let mut platform = step(b"int main;");
    platform.platform[1] = pair("OSFamily", "macos");
    // The order the properties are handed in does not change the key; a name handed in twice is refused, on the wire too.
    let mut turned = step(b"int main;");
    turned.platform.reverse();
    let turned: KeyOutput = owner(&mut vault, verbs::KEY, &turned, project());
    assert_eq!(turned, first);
    let mut twice = step(b"int main;");
    twice.env.push(pair("LANG", "en"));
    assert_eq!(refused(owner_answer(&mut vault, verbs::KEY, &twice, project())).word, words::STEP_INVALID);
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

/// Sentence 7, first half (CHOICE[BCACHE-4]): both kept, the key differs for its storer and for another caller, and
/// the ids `Differs` gives are what each storer's `buildcache.remove` takes to clear its own result from the key.
#[test]
fn two_results_under_one_key_whose_outputs_differ_are_both_kept_the_key_differs_and_neither_is_used_by_another_caller() {
    let mut vault = installed();
    let a: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let b: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), b"other bytes", "run-2", "tree-2", true), project());
    assert_eq!(a.key, b.key);
    assert_ne!(a.result, b.result);
    assert_eq!(result_rows(&mut vault), 2);
    vault.reopen();
    let member = vault.let_in("a member", Some(project()));
    let LookupOutput::Differs { results } = lookup_as(&mut vault, &member, &asking(a.key, "tree-3")) else { panic!("another caller is answered differs") };
    assert_eq!(results.len(), 2);
    assert!(results.contains(&a.result) && results.contains(&b.result));
    // Naming a storing run's tree opens nothing: the word is the caller's own.
    assert!(matches!(lookup_as(&mut vault, &member, &asking(a.key, "tree-1")), LookupOutput::Differs { .. }));
    // Neither is used again by another caller, also under the one setting that serves another caller's result.
    set_reuse_to_any(&mut vault);
    let LookupOutput::Differs { results: under_any } = lookup_as(&mut vault, &member, &asking(a.key, "tree-3")) else { panic!("another caller is answered differs under `any`") };
    assert_eq!(under_any, results);
    let (differs, receipt): (LookupOutput, _) = owner_with_receipt(&mut vault, verbs::LOOKUP, &asking(a.key, "tree-1"), project());
    assert!(matches!(differs, LookupOutput::Differs { .. }));
    assert_eq!(receipt.word, Some(words::DIFFERS));
    // The key is cleared with what `Differs` gave: one result removed, the other is served to its storer again.
    let (removed, receipt): (RemoveOutput, _) = owner_with_receipt(&mut vault, verbs::REMOVE, &RemoveArgs { key: a.key, result: b.result }, project());
    assert_eq!((removed.removed, receipt.word), (1, Some(words::REMOVED)));
    assert_eq!(hit(lookup(&mut vault, a.key, "tree-9")).result, a.result);
    // With the differing result gone, the other caller is served the one that stands.
    assert_eq!(hit(lookup_as(&mut vault, &member, &asking(a.key, "tree-3"))).result, a.result);
}

/// Sentence 7, second half, as far as the core proves it today: a result is used only by the one whose act stored it
/// (the row's stamp). The run tree a caller names is its own word and opens nothing (need BCACHE-N4), and neither
/// does the storer's word that its fence was proved.
#[test]
fn a_result_is_served_to_the_one_whose_act_stored_it_and_a_run_tree_named_by_another_caller_opens_nothing() {
    let mut vault = installed();
    let a: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let member = vault.let_in("a member", Some(project()));
    assert_eq!(lookup_as(&mut vault, &member, &asking(a.key, "tree-1")), LookupOutput::Missed);
    // The storer is served whatever tree it names.
    assert_eq!(hit(lookup(&mut vault, a.key, "tree-2")).result, a.result);
}

/// `buildcache.reuse` at `any`: a result is served to another caller who is shown it; under the default it is not.
#[test]
fn with_reuse_at_any_another_caller_gets_a_hit_and_under_the_default_a_miss() {
    let mut vault = installed();
    let a: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", false), project());
    let member = vault.let_in("a member", Some(project()));
    assert_eq!(lookup_as(&mut vault, &member, &asking(a.key, "tree-2")), LookupOutput::Missed);
    set_reuse_to_any(&mut vault);
    let seen = hit(lookup_as(&mut vault, &member, &asking(a.key, "tree-2")));
    assert_eq!((seen.result, seen.bytes.as_deref()), (a.result, Some(OUTPUT_BYTES)));
}

/// Sentence 8: every row is derived; after `buildcache.remove`, running the step again makes the same result: the
/// same paths, hashes and bytes under the same key, stored by the SAME run again and by a NEW run. That is the proof
/// that the remove reaches no data with no copy: its road, the core's `memory.delete_own` (the one power the pack
/// asks for itself), DECLARES `Loss::DataWithNoCopy`, and the pack's own empty list of losses proves nothing beside
/// it; what that delete takes here is made again by the step. The key's row of ids lists what stands.
#[test]
fn every_row_is_derived_and_after_remove_running_the_step_again_makes_the_same_result() {
    let d = declaration();
    // Money leaving and the owner locked out are not reached: no verb declares money or a guarded effect.
    assert!(d.verbs.iter().all(|v| v.money.is_none()));
    assert!(d.effects.iter().all(|e| !e.guarded));
    let mut vault = installed();
    let first: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let before = hit(lookup(&mut vault, first.key, "tree-1"));
    let removed: RemoveOutput = owner(&mut vault, verbs::REMOVE, &RemoveArgs { key: first.key, result: first.result }, project());
    assert_eq!(removed.removed, 1);
    // The record is gone with its large bytes (the output and the log) and its row of ids, by the core's own delete.
    assert_eq!(result_rows(&mut vault), 0);
    assert_eq!(ids_listed(&mut vault), Vec::new());
    vault.close();
    assert_eq!(vault.machine.closed_store().blobs_in_use().len(), 0);
    vault.reopen();
    assert_eq!(lookup(&mut vault, first.key, "tree-1"), LookupOutput::Missed);
    // A result that was removed is not there to remove again.
    let gone = refused(owner_answer(&mut vault, verbs::REMOVE, &RemoveArgs { key: first.key, result: first.result }, project()));
    assert_eq!(gone.word, words::NO_SUCH_RESULT, "{gone:?}");
    // The SAME run hands in the same outputs again: it lands, as a record of its own.
    let same_run: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    assert_eq!((same_run.key, same_run.outputs, same_run.written), (first.key, first.outputs, true));
    assert_ne!(same_run.result, first.result, "the removed record's id is not asked for again");
    let seen = hit(lookup(&mut vault, first.key, "tree-1"));
    assert_eq!((seen.result, &seen.outputs, seen.run), (same_run.result, &before.outputs, id("run-1")));
    // A NEW run hands in the same outputs after a remove: it lands too.
    let _: RemoveOutput = owner(&mut vault, verbs::REMOVE, &RemoveArgs { key: first.key, result: same_run.result }, project());
    let again: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-2", "tree-2", true), project());
    assert_eq!((again.key, again.outputs, again.written), (first.key, first.outputs, true));
    let seen = hit(lookup(&mut vault, first.key, "tree-2"));
    assert_eq!(seen.outputs, before.outputs);
    assert_eq!((seen.bytes.as_deref(), seen.run), (Some(OUTPUT_BYTES), id("run-2")));
    assert_eq!(ids_listed(&mut vault), vec![again.result]);
}

/// A result is found by its key: the rows of ids under the key (one read), then the records they list, and no other
/// result of the place. A row of ids is its key alone: no path, no byte of an output or of the log.
#[test]
fn a_result_is_found_through_the_rows_of_ids_under_its_key_which_hold_no_content() {
    let mut vault = installed();
    let a: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let b: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-2", "tree-2", true), project());
    let other: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int other;"), OUTPUT_BYTES, "run-3", "tree-3", true), project());
    // Three rows: the two results of one step begin alike (the place and the key), the third does not.
    let rows = rows_of_ids(&mut vault);
    let begins = |result: Id| rows.iter().find(|(_, id)| *id == result).map(|(begins, _)| begins.clone()).expect("listed");
    assert_eq!(rows.len(), 3);
    assert_eq!(begins(a.result), begins(b.result));
    assert_ne!(begins(a.result), begins(other.result));
    // The path stands in the record (asserted first, so that the scan is known to find it) and in no row of the pack's.
    let tables = vault.tables_holding(b"out/main.o");
    assert!(tables.iter().any(|t| t.starts_with("memory.record")) && tables.iter().all(|t| !t.starts_with("buildcache")), "{tables:?}");
    for bytes in [OUTPUT_BYTES, LOG_BYTES] {
        assert!(vault.tables_holding(bytes).iter().all(|t| !t.starts_with("buildcache")));
    }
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

/// The third of the four: a second reader who must not see does not see (in the same place without the power, and
/// in another place with it); a member may key and look up, and is not given store or remove. `buildcache.reuse`
/// is at `any`, so a member at the project IS served: what stops the member elsewhere is the place alone.
#[test]
fn a_second_reader_who_must_not_see_does_not_see() {
    let mut vault = installed();
    let stored: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    set_reuse_to_any(&mut vault);
    let stranger = vault.let_in("no grant", None);
    let asked = LookupArgs { key: stored.key, run_tree: Some(id("tree-1")), read: None, log: None };
    let no_power = refused(vault.call(Some(stranger.key), verbs::LOOKUP, frame(&asked, project()), project()));
    assert_eq!(no_power.word.as_str(), "grant.missing_power", "{no_power:?}");
    // The same reader with the same power, where the place is right, is served.
    let here = vault.let_in("a member of the project", Some(project()));
    assert_eq!(hit(lookup_as(&mut vault, &here, &asked)).result, stored.result);
    let member = vault.let_in("a member elsewhere", Some(elsewhere()));
    let there: LookupOutput = decode(&done(vault.call(Some(member.key), verbs::LOOKUP, frame(&asked, elsewhere()), elsewhere()), &verbs::LOOKUP).0);
    assert_eq!(there, LookupOutput::Missed);
    let at_the_project = refused(vault.call(Some(member.key), verbs::LOOKUP, frame(&asked, project()), project()));
    assert_eq!(at_the_project.word.as_str(), "grant.missing_power", "{at_the_project:?}");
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
/// row; no stored row then holds its output's bytes, its log or its path (asserted first where they sit before the
/// erase). This is what erases a result with no commit input: the erase of its own record. What stays is the
/// erased record's row of ids (its id, no content), which reads as no result (need BCACHE-N6 ends the row).
#[test]
fn an_erase_of_a_result_reaches_its_output_bytes_its_log_and_every_row() {
    let mut vault = installed();
    let stored: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let before = vault.tables_holding(b"out/main.o");
    assert!(before.iter().any(|t| t.starts_with("memory.record")), "{before:?}");
    let (at, _) = vault.stored_rows().into_iter().find(|(_, row)| row.kind == kinds::RESULT).expect("one result row");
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
    // No row of the pack stays; with the body on again it is a miss, and a store lands.
    assert!(vault.stored_rows().iter().all(|(at, row)| !at.table.as_str().starts_with("buildcache") && row.kind != kinds::RESULT_IDS));
    assert_eq!(ids_listed(&mut vault), Vec::new());
    vault.build = Build::default().with_pack(declaration(), body());
    vault.reopen();
    assert_eq!(lookup(&mut vault, stored.key, "tree-1"), LookupOutput::Missed);
    let again: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    assert!(again.written);
    assert_eq!(hit(lookup(&mut vault, stored.key, "tree-1")).result, again.result);
    assert_eq!(ids_listed(&mut vault), vec![again.result]);
}

/// An input named as a commit must be a `code.commit` row the act is shown: a row of another kind is refused.
#[test]
fn an_input_named_as_a_commit_that_is_no_commit_row_is_refused() {
    let mut vault = installed();
    let a: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let (result_row, _) = vault.stored_rows().into_iter().find(|(_, row)| row.kind == kinds::RESULT).expect("one result row");
    vault.reopen();
    let mut named = step(b"int main;");
    named.inputs.push(NamedInput { name: "tree".into(), value: InputValue::Commit(result_row) });
    let refusal = refused(owner_answer(&mut vault, verbs::STORE, &store_args(named, OUTPUT_BYTES, "run-2", "tree-2", true), project()));
    assert_eq!(refusal.word, words::STEP_INVALID, "{refusal:?}");
    assert_eq!(hit(lookup(&mut vault, a.key, "tree-1")).result, a.result);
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

/// The second storer's call, held for the Owner's confirm (his row asks before that storer's store; a remove is asked
/// about with no row), confirmed:
/// the receipts of the ticks that took it on and what they refused.
fn confirmed_as(vault: &mut Vault, who: &LetIn, verb: Name, args: &impl Serialize) -> (Vec<Receipt>, Vec<core_pack_api::base::register::Refusal>) {
    let CallAnswer::Held { receipt, .. } = vault.call(Some(who.key), verb.clone(), frame(args, project()), project()) else { panic!("a member's {verb} is held for the Owner's confirm") };
    assert_eq!(receipt.verb, verb);
    vault.confirm_every_open_ask()
}

/// `buildcache.remove` removes the caller's OWN result alone, in ONE act: a second storer (given store and remove by
/// the Owner, through the core's verb) is refused the remove of the Owner's result, `gate.not_own_row`, and takes
/// nothing; the remove of its own result is the one inner `memory.delete_own`, whose one commit takes the record AND
/// its row of ids, while the remove's own act writes no row; a remove asked again finds nothing.
#[test]
fn a_remove_takes_the_callers_own_result_and_its_row_of_ids_in_one_commit_and_refuses_another_storers() {
    let mut vault = installed();
    let owners: StoreOutput = owner(&mut vault, verbs::STORE, &store_args(step(b"int main;"), OUTPUT_BYTES, "run-1", "tree-1", true), project());
    let storer = vault.let_in("a second storer", Some(project()));
    vault.give(Holder::person(storer.person), None, &[verbs::STORE, verbs::REMOVE], Reach::At(project()));
    vault.always_ask_for_reversible_work_of(storer.person);
    let (_, none) = confirmed_as(&mut vault, &storer, verbs::STORE, &store_args(step(b"int main;"), b"other bytes", "run-2", "tree-2", true));
    assert!(none.is_empty(), "{none:?}");
    let theirs = ids_listed(&mut vault).into_iter().find(|r| *r != owners.result).expect("the second storer's result is listed");
    let (_, refusals) = confirmed_as(&mut vault, &storer, verbs::REMOVE, &RemoveArgs { key: owners.key, result: owners.result });
    assert_eq!(refusals.iter().map(|r| r.word.as_str()).collect::<Vec<_>>(), vec!["gate.not_own_row"], "only the storer removes its result");
    assert_eq!(ids_listed(&mut vault).len(), 2);
    let (receipts, refusals) = confirmed_as(&mut vault, &storer, verbs::REMOVE, &RemoveArgs { key: owners.key, result: theirs });
    assert!(refusals.is_empty(), "{refusals:?}");
    let removed = receipts.iter().find(|r| r.verb == verbs::REMOVE && r.end == ReceiptEnd::Applied).expect("the remove is applied");
    assert_eq!(removed.word, Some(words::REMOVED));
    assert!(removed.changed.iter().all(|k| !k.table.as_str().starts_with("buildcache") && !k.table.as_str().starts_with("memory.")), "the remove's own act writes no row: {:?}", removed.changed);
    // The remove's own act wrote no row of the pack's and no record: so the row of ids that is gone went in the one
    // batch of the inner delete, with the record (`KindDecl::erased_with` names the kind of the rows of ids).
    assert_eq!((ids_listed(&mut vault), result_rows(&mut vault)), (vec![owners.result], 1));
    // Asked again, the remove finds nothing and takes nothing.
    let (_, refusals) = confirmed_as(&mut vault, &storer, verbs::REMOVE, &RemoveArgs { key: owners.key, result: theirs });
    assert_eq!(refusals.iter().map(|r| r.word.clone()).collect::<Vec<_>>(), vec![words::NO_SUCH_RESULT]);
    assert_eq!(hit(lookup(&mut vault, owners.key, "tree-1")).result, owners.result);
}
mod held_remove;

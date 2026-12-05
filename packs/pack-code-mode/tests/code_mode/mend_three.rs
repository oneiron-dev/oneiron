//! The doors of the third mend run (a reading of code-mode-3): a coding declaration and a body of another language
//! are refused before anything is written or started, the free lane is closed while the review key is on, and a
//! call row holds no digest of the args a reader could recompute. Each test was seen to fail on the tree before its
//! mend (`before-mend.log` of the run).

use super::*;
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::store::RowKey;
use pack_code_mode::forms::RunState;
use pack_code_mode::kinds;

const SCRIPT_REFUSED: Name = Name::new("codemode.script_refused");

/// A record of `text` the Owner puts at `home()` with the core's own `memory.put_record`, stated by the Owner and
/// written from no row: its id.
fn owners_record(vault: &mut Vault, origin: &str, text: &str) -> Id {
    let put = PutRecordInput {
        kind: Name::new("memory.record"),
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: core_pack_api::rows::scope::level::PRIVATE,
        written_from: Vec::new(),
        origin: origin.as_bytes().to_vec(),
    };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&put).expect("plain data"), ..Default::default() };
    let (bytes, _) = proofs_host::done(vault.call(None, PUT_RECORD, frame, home()), &PUT_RECORD);
    let key: RowKey = proofs_host::decode(&bytes);
    Id::from_stored(&key.key).expect("a record's key is its id")
}

fn outside(code: &str) -> Execute {
    Execute { code: code.into(), source: CodeSource::Outside { origin: "https://pages.example.org/script".into() }, ..program("", &[notes::LIST]) }
}

fn runs_written(vault: &mut Vault) -> usize {
    let runs = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::RUN).count();
    vault.reopen();
    runs
}

/// Ruling 1: a PEP 263 declaration makes the interpreter read the bytes otherwise than the screen parsed them
/// (`unicode_escape` turns a `\n` inside a comment into a line that calls `exec`). The cookie payload is refused
/// `codemode.script_refused` before the parse, with the review key off and on (refused, not parked), from handed
/// bytes and from the Owner's own record alike: no run is written and no guest is started.
#[test]
fn a_coding_cookie_hiding_exec_in_a_comment_is_refused_with_no_run_and_no_guest_key_on_and_off() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let payload = "# -*- coding: unicode_escape -*-\n# list\\nexec(\"x = 1\")\n";
    let record = owners_record(&mut vault, "origin-cookie-0001", payload);
    let named = Execute { source: CodeSource::Record { record }, ..program("", &[notes::LIST]) };
    assert_eq!(word(vault.owner_answer(verbs::EXECUTE, &outside(payload), home())), SCRIPT_REFUSED, "handed bytes, key off");
    assert_eq!(word(vault.owner_answer(verbs::EXECUTE, &named, home())), SCRIPT_REFUSED, "the Owner's record, key off");
    review_on(&mut vault);
    assert_eq!(word(vault.owner_answer(verbs::EXECUTE, &outside(payload), home())), SCRIPT_REFUSED, "handed bytes, key on: refused, not parked");
    assert_eq!(word(vault.owner_answer(verbs::EXECUTE, &named, home())), SCRIPT_REFUSED, "the Owner's record, key on: refused, not parked");
    assert_eq!(script.loaded.load(Ordering::SeqCst), 0, "no guest was started");
    assert_eq!(runs_written(&mut vault), 0, "no run was written");
}

/// Ruling 1: the guest starts only when the screen parsed it as the fence's own language. A body whose first line
/// names another interpreter (all its other lines are comments, so it parses as Python) is refused under the Python
/// name: no guest of another language passes through it.
#[test]
fn a_body_that_names_another_interpreter_is_refused_under_the_python_name() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    assert_eq!(word(vault.owner_answer(verbs::EXECUTE, &outside("#!/usr/bin/env node\n# list\n"), home())), SCRIPT_REFUSED);
    assert_eq!(script.loaded.load(Ordering::SeqCst), 0, "no guest was started");
    assert_eq!(runs_written(&mut vault), 0, "no run was written");
    let python = answer_of(vault.owner_answer(verbs::EXECUTE, &outside("#!/usr/bin/env python3\n# list\n"), home()));
    assert_eq!(python.state, RunState::Finished, "a body that names Python runs");
}

/// Ruling 2 (CMODE-BODY-WROTE): the free lane is closed. With the key on, the Owner's own plain record is parked for
/// review like every program; with the key off it runs only after the screen (a record of the Owner's that calls
/// `exec` is refused).
#[test]
fn the_owners_plain_record_is_parked_while_the_key_is_on_and_screened_while_it_is_off() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let plain = owners_record(&mut vault, "origin-plain-0001", "# list\n");
    let named = Execute { source: CodeSource::Record { record: plain }, ..program("", &[notes::LIST]) };
    let exec = owners_record(&mut vault, "origin-exec-0002", "exec(\"x = 1\")\n");
    let named_exec = Execute { source: CodeSource::Record { record: exec }, ..program("", &[notes::LIST]) };
    assert_eq!(word(vault.owner_answer(verbs::EXECUTE, &named_exec, home())), SCRIPT_REFUSED, "key off: the Owner's record is screened");
    let ran = answer_of(vault.owner_answer(verbs::EXECUTE, &named, home()));
    assert_eq!(ran.state, RunState::Finished, "key off: the Owner's plain record runs after the screen");
    let started = script.loaded.load(Ordering::SeqCst);
    review_on(&mut vault);
    let parked = answer_of(vault.owner_answer(verbs::EXECUTE, &named, home()));
    assert_eq!((parked.state, parked.calls), (RunState::AwaitingReview, 0), "key on: the Owner's own record is parked");
    assert_eq!(script.loaded.load(Ordering::SeqCst), started, "no guest was started while the key is on");
}

/// Ruling 4: a call row holds the verb and the call's number, and no digest of the args a reader of the run could
/// recompute to confirm a guess: the identity the old journal kept of `(verb, args)` stands in no stored row.
#[test]
fn a_call_row_holds_the_verb_and_the_number_and_no_digest_of_the_args() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    give_the_pack(&mut vault, &[notes::FIND]);
    let ran = answer_of(vault.owner_answer(verbs::EXECUTE, &program("find marker-private-words-0001", &[notes::FIND]), home()));
    assert_eq!((ran.state, ran.calls), (RunState::Finished, 1));
    let args = postcard::to_allocvec(&FindArgs { words: "marker-private-words-0001".into(), count: None }).expect("plain data");
    // The old identity: `Id::of("codemode.call_request", [verb, args])`, which any reader can compute again.
    let guessed = Id::of(Purpose::new("codemode.call_request"), &[notes::FIND.as_str().as_bytes(), &args]);
    let holding = vault.tables_holding(&guessed.to_stored());
    assert!(holding.is_empty(), "no row holds a digest of the args: {holding:?}");
    let rows: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::CALL).collect();
    vault.reopen();
    let [(_, row)] = rows.as_slice() else { panic!("one call row: {}", rows.len()) };
    let entry = row.read_in_form::<pack_code_mode::call_journal::JournalEntry>().expect("a call row reads");
    assert_eq!((entry.number, entry.verb.as_str()), (0, notes::FIND.as_str()), "the row names the verb and the number");
    assert!(!holds(&row.body, &args), "the row holds no byte string of the args");
}

fn holds(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

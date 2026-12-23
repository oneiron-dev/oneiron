//! The doors of the third mend run (a reading of code-mode-3): a coding declaration and a body of another language
//! are refused before anything is written or started, the free lane is closed while the review key is on, and a
//! call row holds no digest of the args a reader could recompute. Each test was seen to fail on the tree before its
//! mend (`before-mend.log` of the run).

use super::*;
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::store::RowKey;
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
        occurred: None,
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

fn holds(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

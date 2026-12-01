//! A read that is recorded (`VerbDecl::logged_in`), through a rooted vault in a temporary folder, by `open`,
//! `call` and `tick` only. The pack `ledger` keeps entries and declares one read that is recorded, its search.

use crate::g1::{at, call, call_framed, done, refused};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tick::TickBudget;
use crate::types::{Ports, Times};
use crate::Gate;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, ReadLogged, Undo, VerbDecl, Version};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_secret::Keystore;
use std::sync::Arc;

const LEDGER: Name = Name::new("ledger");
const ENTRY: Name = Name::new("ledger.entry");
const READ_LOG: Name = Name::new("ledger.read_log");
const KEEP: Name = Name::new("ledger.keep");
const SEARCH: Name = Name::new("ledger.search");
const FORM: Name = Name::new("ledger.form");

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.logged_read"), &[b"home world"]))
}

fn ledger() -> Declaration {
    let mut d = Declaration::new(LEDGER, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(ENTRY, ENTRY, Shape::Table), KindDecl::new(READ_LOG, READ_LOG, Shape::Table)];
    d.effects = vec![EffectDecl { name: Name::new("ledger.keep_effect"), guarded: false }];
    d.verbs = vec![
        VerbDecl::write(KEEP, FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: KEEP }, &[Name::new("ledger.keep_effect")]),
        VerbDecl::read(SEARCH, FORM, FORM).logged_in(READ_LOG),
    ];
    d
}

fn text_of(input: &[u8]) -> Result<String, Refusal> {
    let bad = || Refusal::new(Name::new("ledger.bad_input"), "no text");
    let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
    postcard::from_bytes(&frame.args).map_err(|_| bad())
}

struct LedgerBody;

impl CompiledBody for LedgerBody {
    fn pin(&self) -> Pin {
        ledger().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let text = text_of(input)?;
        if name == &KEEP {
            return Ok(Answer { batch: Batch::new().put(Draft::of(RowKey::new(ENTRY, text.clone().into_bytes()), ENTRY, cx.place, &text)), ..Answer::default() });
        }
        // The search: every entry that holds the word. It answers with rows to change in no case.
        if text.is_empty() {
            return Err(Refusal::new(Name::new("ledger.empty_search"), "a search names a word"));
        }
        let found: Vec<String> = view.scan(&ENTRY, b"").into_iter().filter_map(|(_, row)| row.read::<String>()).filter(|entry| entry.contains(&text)).collect();
        Ok(Answer { output: found.join("; ").into_bytes(), ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn installed(dir: &tempfile::TempDir, t: Times) -> Gate {
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled: vec![ledger()],
        bodies: vec![Arc::new(LedgerBody)],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Ann".to_string(),
        times: t,
    };
    let mut gate = Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"));
    assert!(gate.folded.rooted, "the vault is rooted");
    let frame = ActInput { args: ledger().encode(), ..ActInput::default() };
    done(call_framed(&mut gate, "install ledger", &Name::new("pack.install"), frame, vault_place(), at(1_100)));
    let report = gate.tick(at(1_150), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    gate
}

/// The rows of the pack's log of reads, with the bytes each is stored as.
fn log(gate: &Gate) -> Vec<(ReadLogged, Vec<u8>)> {
    gate.store.snapshot().scan(&READ_LOG, b"").into_iter().filter_map(|(_, row)| Some((ReadLogged::read(&row)?, row.body.clone()))).collect()
}

/// The row is there after the read: who read, for whom, when and what was asked, and never the answer. A read
/// that is refused leaves none: one the body refuses, and one refused for the power before any body ran. The
/// read stays a read: it is answered at once and its batch is the Gate's row alone.
#[test]
fn a_read_that_is_recorded_leaves_one_row_of_who_read_and_what_was_asked_and_a_refused_read_leaves_none() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, at(1_000));
    done(call(&mut gate, "keep", KEEP.as_str(), &"the figure for March is forty-two thousand".to_string(), home(), at(2_000)));
    assert!(log(&gate).is_empty(), "a write is not recorded as a read");

    let (answer, receipt) = done(call(&mut gate, "search", SEARCH.as_str(), &"March".to_string(), home(), at(2_100)));
    assert_eq!(String::from_utf8_lossy(&answer), "the figure for March is forty-two thousand");
    let rows = log(&gate);
    assert_eq!(rows.len(), 1, "one row for the one read");
    let (row, stored) = &rows[0];
    assert_eq!((&row.verb, row.actor, row.for_whom, row.at), (&SEARCH, receipt.actor, receipt.actor, at(2_100).recording), "who read, for whom and when, as the receipt has them");
    assert_eq!(postcard::from_bytes::<String>(&row.asked).expect("the caller's own arguments"), "March", "what was asked");
    assert!(!crate::g1::kept::holds(stored, b"forty-two"), "the row holds nothing of the answer");

    // The body refuses: no row.
    let empty = refused(call(&mut gate, "an empty search", SEARCH.as_str(), &String::new(), home(), at(2_200)));
    assert_eq!(empty.word, Name::new("ledger.empty_search"));
    // A person who holds no power to search is refused before the body runs: no row.
    let (_, device, key) = crate::g1::second_person(&mut gate);
    let args = postcard::to_allocvec(&"March".to_string()).expect("a test value encodes");
    let stranger = refused(crate::g1::call_signed_at(&mut gate, &device, &key, "a stranger searches", &SEARCH, ActInput { args, ..ActInput::default() }, home(), at(2_300)));
    assert_eq!(stranger.word, core_grant::words::MISSING_POWER, "{stranger}");
    assert_eq!(log(&gate).len(), 1, "a refused read leaves no row");

    // A second read is a second row; the log is the pack's own kind, so its bodies may list it.
    done(call(&mut gate, "search again", SEARCH.as_str(), &"figure".to_string(), home(), at(2_400)));
    assert_eq!(log(&gate).len(), 2);
}

//! The door of "a pack's body writes only inside the place its act was judged at" (`check::check_side_rows_over`):
//! through a rooted vault in a temporary folder, by `open`, `call` and `tick` only. The pack is installed by
//! `pack.install` and brought into force by the tick's own test run; its Grant comes with the install, and the
//! second person's Grant is the Owner's `grant.give`. Nothing here writes a row by hand.
//!
//! The pack `shelf` keeps books in a plain table of its own. Its verbs put and drop a book at the place their
//! ARGUMENTS name (the fault of a body that takes its target from its input), and its job `shelf.tidy`, declared
//! at the vault's level, writes one row beside every book at that book's place.

use super::words::OUTSIDE_THE_PLACE;
use crate::Gate;
use crate::g1::{at, call, call_framed, call_signed_at, done, refused, second_person};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::tick::TickBudget;
use crate::types::{CallAnswer, Ports, Times};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::powers;
use core_decls::schedule::{JobDecl, When};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use core_rows::scope::{Place};
use core_rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_secret::Keystore;
use std::sync::Arc;

const SHELF: Name = Name::new("shelf");
const BOOK: Name = Name::new("shelf.book");
/// A second plain table of the pack's, which its job never reads: a book named "slip ..." is kept there.
const SLIP: Name = Name::new("shelf.slip");
const PUT_AT: Name = Name::new("shelf.put_at");
const DROP: Name = Name::new("shelf.drop");
const TIDY: Name = Name::new("shelf.tidy");
const FORM: Name = Name::new("shelf.form");
const KEEP: Name = Name::new("shelf.keep");
const P: Purpose = Purpose::new("test.gate.place");

fn home() -> Place {
    Place::whole_world(Id::of(P, &[b"home world"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(P, &[b"another world"]))
}

/// What the tests ask: a book's name, and the place the body writes it at (`None`: the act's own place).
type Ask = (String, Option<Place>);

fn shelf() -> Declaration {
    let mut d = Declaration::new(SHELF, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(BOOK, BOOK, Shape::Table), KindDecl::new(SLIP, SLIP, Shape::Table)];
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }];
    d.verbs = [PUT_AT, DROP, TIDY].into_iter().map(|verb| VerbDecl::write(verb.clone(), FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb }, &[KEEP])).collect();
    d.jobs = vec![JobDecl::new(TIDY, When::Every { period_ms: 3_600_000 }).under_power(powers::WORK)];
    d.grant_asked.powers.insert(powers::WORK);
    d
}

/// The key and the expectation the book "probe" is put with (one test sets it).
static PROBE: std::sync::Mutex<Option<(RowKey, Expected)>> = std::sync::Mutex::new(None);

fn book(name: &str) -> RowKey {
    RowKey::new(if name.starts_with("slip ") { SLIP } else { BOOK }, name.as_bytes().to_vec())
}

struct ShelfBody;

impl CompiledBody for ShelfBody {
    fn pin(&self) -> Pin {
        shelf().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &TIDY {
            // The pack's own job, judged at the vault's level: one row beside every book, at the book's place.
            let books: Vec<_> = view.scan(&BOOK, b"").into_iter().filter(|(key, _)| !key.starts_with(b"tidied ")).collect();
            let mut batch = books.iter().fold(Batch::new(), |batch, (key, row)| batch.put(Draft::of(RowKey::new(BOOK, [b"tidied ", key.as_slice()].concat()), BOOK, row.place, &true)));
            // The fault of a job that takes its target from a row: the book "plant" names another world.
            if books.iter().any(|(key, _)| key.as_slice() == b"plant") {
                batch = batch.put(Draft::of(book("planted"), BOOK, elsewhere(), &true));
            }
            // The same fault with a delete: the book "weed" makes the job take away a slip it read nothing of.
            if books.iter().any(|(key, _)| key.as_slice() == b"weed") {
                batch = batch.delete(book("slip kept"));
            }
            return Ok(Answer { batch, ..Answer::default() });
        }
        let bad = || Refusal::new(Name::new("shelf.bad_input"), "no book and place");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
        let (what, place): Ask = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
        // The fault of a body that asks the commit about a row it was never shown: the book "probe" is put with an
        // expectation at the key the test names, in a table that is not the pack's.
        if let Some((key, expected)) = PROBE.lock().expect("the probe's lock").clone().filter(|_| what == "probe") {
            return Ok(Answer { batch: Batch::new().expect(key, expected).put(Draft::of(book(&what), BOOK, cx.place, &what)), ..Answer::default() });
        }
        // A drop that names a place looks at the book before it takes it away.
        if name == &DROP && place.is_some() {
            let _ = view.get(&book(&what));
        }
        let batch = if name == &DROP { Batch::new().delete(book(&what)) } else { Batch::new().put(Draft::of(book(&what), book(&what).table, place.unwrap_or(cx.place), &what)) };
        Ok(Answer { batch, ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The vault opened, the pack installed by the Owner and brought into force by the tick's own test run.
fn installed(dir: &tempfile::TempDir) -> Gate {
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled: vec![shelf()],
        bodies: vec![Arc::new(ShelfBody)],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Ann".to_string(),
        times: at(1_000),
    };
    let mut gate = Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"));
    assert!(gate.folded.rooted, "the vault is rooted");
    let frame = ActInput { args: shelf().encode(), ..ActInput::default() };
    done(call_framed(&mut gate, "install shelf", &Name::new("pack.install"), frame, vault_place(), at(1_100)));
    let report = gate.tick(at(1_150), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    gate
}

/// Bob, who holds the pack's two verbs in the home world and nowhere else; his reversible work does not ask.
struct Bob {
    device: Keystore,
    key: core_secret::KeyHandle,
}

fn bob_at_home(gate: &mut Gate) -> Bob {
    let (bob, device, key) = second_person(gate);
    let give = core_grant::fold::Give {
        holder: core_decls::grant::Holder::person(bob),
        role: None,
        powers: [PUT_AT, DROP].into_iter().collect(),
        reach: core_grant::Reach::At(home()),
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(call(gate, "give bob", "grant.give", &give, vault_place(), at(1_500)));
    crate::g1::never_asks(gate, bob, core_checkin::classes::REVERSIBLE_WORK, at(1_510));
    Bob { device, key }
}

impl Bob {
    /// One call of Bob's, proved by his own device's key, with the request's place `called_at`.
    fn calls(&self, gate: &mut Gate, id: &str, verb: &Name, ask: &Ask, called_at: Place, t: Times) -> CallAnswer {
        let args = postcard::to_allocvec(ask).expect("a test value encodes");
        call_signed_at(gate, &self.device, &self.key, id, verb, ActInput { args, ..ActInput::default() }, called_at, t)
    }
}

fn place_of(gate: &Gate, name: &str) -> Option<Place> {
    gate.store.snapshot().get(&book(name)).map(|row| row.place)
}

fn ask(name: &str, place: Option<Place>) -> Ask {
    (name.to_string(), place)
}

/// An expectation is a question about a row, and the commit's answer tells whether the row stands. A pack's body
/// asks it only of a key its batch writes, a row its act's view gave, or a key of its own tables: asked of a row
/// of the core's (here a receipt, which stands), the act is refused with one word whatever the expectation says,
/// so the answer tells nothing.
#[test]
fn a_packs_expectation_at_a_key_it_neither_writes_nor_was_shown_tells_nothing() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let bob = bob_at_home(&mut gate);
    let (_, receipt) = done(bob.calls(&mut gate, "atlas at home", &PUT_AT, &ask("atlas", None), home(), at(2_000)));
    let stands = super::receipt_key(&receipt.id);
    assert!(gate.store.snapshot().get(&stands).is_some(), "a row of the core's stands at the key");
    let mut words = Vec::new();
    for (n, expected) in [Expected::Present, Expected::Absent].into_iter().enumerate() {
        *PROBE.lock().expect("the probe's lock") = Some((stands.clone(), expected));
        words.push(refused(bob.calls(&mut gate, &format!("probe {n}"), &PUT_AT, &ask("probe", None), home(), at(2_100 + n as u64))).word);
    }
    *PROBE.lock().expect("the probe's lock") = None;
    assert_eq!(words, vec![crate::words::NOT_YOUR_TABLE, crate::words::NOT_YOUR_TABLE], "one word, whether the row stands or not");
    assert_eq!(place_of(&gate, "probe"), None);
}

// Guards against a vault-level job writing a new row at a place its act read nothing at.
#[test]
fn a_job_at_the_vaults_level_writes_no_new_row_at_a_place_its_view_served_nothing_at() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    let bob = bob_at_home(&mut gate);
    done(bob.calls(&mut gate, "plant at home", &PUT_AT, &ask("plant", None), home(), at(2_000)));
    let mut refusals = Vec::new();
    for ms in [2_500, 3_700_000] {
        refusals.extend(gate.tick(at(ms), TickBudget::default()).refused);
    }
    assert_eq!(place_of(&gate, "planted"), None, "nothing landed in the world nobody was judged in");
    assert!(refusals.iter().any(|r| r.word == OUTSIDE_THE_PLACE), "the job's act was refused with the place rule: {refusals:?}");
}

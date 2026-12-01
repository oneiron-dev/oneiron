//! The notes pack in a real vault (DESIGN.md 4.3 item 16: "A real vault in a temporary folder for
//! its tests, through the same Gate, with the core and itself and nothing else").
//!
//! A host's test. It sees the pack (`declaration()`, `body()`, its names and forms) and the Gate
//! (`Gate::open`, `Gate::call`, `Gate::tick`, a caller's proof) only through their public surfaces,
//! and every row it writes goes through a verb. Each sentence of the brief is a test of its own, in a
//! vault of its own (start A, a store folder and a keystore folder in a temporary directory). The
//! steps the host had to take between the install and the first call are in `NOTES.md`, part
//! "In a real vault".

use core_grant::HolderPerson;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_gate::core_body::part_a::memory::{self as memory_verbs, EraseReport, SearchHit, SearchQuery, SeenRow};
use core_gate::core_body::part_a::pack::{self as pack_verbs, CatalogueAnswer, CatalogueListing};
use core_gate::core_body::part_a::setting::{self as setting_verbs, SlotValue, ValueInForce};
use core_gate::core_body::part_b::checkin::{self as checkin_verbs, AnswerArgs, ModeChange, OpenAskSeen};
use core_checkin::{ProofKind, Reply};
use core_gate::core_body::part_b::grant as grant_verbs;
use core_gate::core_body::part_b::machine as machine_verbs;
use core_gate::core_body::part_b::people::{self as people_verbs, EnrolKeyArgs, InvitationArgs, InviteArgs, Invited};
use core_gate::open::{FORMAT_STAMP, OpenArgs, Start, StoreAt};
use core_gate::tick::{TickBudget, TickReport};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Receipt, ReceiptEnd, Times};
use core_grant::fold::Give;
use core_pack_api::decls::grant::Holder;
use core_grant::{GrantKind, Reach};
use core_pack_api::rows::memory::RecordId;
use core_pack_api::{ActInput, CompiledBody, PlaceFrom};
use core_pack::PackState;
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{PersonId, PersonKind, Presented};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Moment, Place};
use core_secret::{KeyHandle, Keystore};
use core_pack_api::decls::setting::Value;
use core_setting::SettingPlace;
use core_pack_api::rows::store::RowKey;
use core_store::Store;
use pack_notes::forms::{ArchiveArgs, ArchiveOutput, DigestArgs, DigestSeen, FindArgs, ListArgs, NoteFound, NoteSeen, PutArgs, PutOutput};
use pack_notes::{JOB_DIGEST_COUNT, PACK, body, declaration, keys, kinds, verbs};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

const TEST: Purpose = Purpose::new("notes.real_vault_test");

/// The note most tests put.
const SEEDS: &str = "buy seeds for the tomatoes";

/// The two clocks at one moment.
fn at(ms: u64) -> Times {
    Times { recording: Moment(ms), authority: Moment(ms) }
}

/// A world of the vault for content. No notion makes worlds (gate-g6-4); any id names one.
fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

/// The place of the vault's own rows, where the walk calls the core's people, grant, pack and
/// check-in verbs.
fn vault_place() -> Place {
    core_vault::log::log_place()
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a test's form encodes")
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> T {
    postcard::from_bytes(bytes).unwrap_or_else(|e| panic!("the output reads as its form: {e}"))
}

fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("the act was not applied: {other:?}"),
    }
}

fn done_as<T: DeserializeOwned>(answer: CallAnswer) -> T {
    decode(&done(answer).0)
}

fn refused(answer: CallAnswer) -> (Refusal, Option<Receipt>) {
    match answer {
        CallAnswer::Refused { refusal, receipt } => (refusal, receipt),
        other => panic!("the act was not refused: {other:?}"),
    }
}

/// Where a verb of the core reads its place from: Pack's install verbs from their declaration
/// (`core_pack::declaration_part`), the others as `core_gate::core_body` declares them (a host
/// learns it from the code: no verb lists it; TRIAL[gate-j1-13]).
fn place_from(verb: &Name) -> PlaceFrom {
    if let Some(v) = core_pack::declaration_part().verbs.into_iter().find(|v| &v.name == verb) {
        return v.place;
    }
    if [memory_verbs::ERASE, memory_verbs::PUT_RECORD, memory_verbs::ARCHIVE, memory_verbs::DELETE].contains(verb) {
        PlaceFrom::Input
    } else {
        PlaceFrom::Call
    }
}

/// The pack as the holder of its own Grant: an id of its name under the Gate's purpose
/// (TRIAL[gate-g3-5]: no notion says how a pack's name becomes a holder's id).
fn pack_holder() -> Holder {
    Holder::pack(Id::of(core_gate::judge::PURPOSE_PACK_HOLDER, &[PACK.as_str().as_bytes()]))
}

/// Who calls.
#[derive(Clone, Copy, Debug)]
enum Caller {
    /// The Owner of start A: the key `open` made in this machine's keystore signs the proof.
    Owner,
    /// A person whose key is on a device of their own (the host's `device` keystore).
    Device(KeyHandle),
}

/// One host on one machine: a vault of start A in a temporary folder, its build the core and the
/// notes pack and nothing else.
struct Host {
    dir: tempfile::TempDir,
    gate: Option<Gate>,
    /// The keys of the people other than the Owner, on their own devices.
    device: Keystore,
    now: u64,
    calls: u64,
    owner: Option<PersonId>,
}

impl Host {
    fn store_folder(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().join("vault")
    }

    fn keys_folder(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().join("keys")
    }

    /// `open` on an empty folder: the first commit and the rooting commit of start A.
    fn open() -> Host {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let keystore = Keystore::open(&Host::keys_folder(&dir)).expect("the machine's keystore");
        let compiled: Arc<dyn CompiledBody + Send + Sync> = Arc::new(body());
        let gate = OpenArgs::new(StoreAt::Folder(Host::store_folder(&dir)), keystore, at(1_000))
            .compiled(vec![declaration()])
            .bodies(vec![compiled])
            .start(Start::OwnersKey)
            .first_person("Ann")
            .open()
            .unwrap_or_else(|r| panic!("the vault opens: {r}"));
        Host { dir, gate: Some(gate), device: Keystore::in_memory(), now: 1_000, calls: 0, owner: None }
    }

    fn gate(&mut self) -> &mut Gate {
        self.gate.as_mut().expect("the vault is open")
    }

    /// The next moment: every act of a test is later than the one before.
    fn step(&mut self) -> Times {
        self.now += 10;
        at(self.now)
    }

    fn request(&mut self, who: Caller, verb: &Name, input: Vec<u8>, place: Place, t: Times) -> CallReq {
        self.calls += 1;
        let call = CallId::of(&[b"real vault call", &self.calls.to_le_bytes()]);
        let gate = self.gate.as_ref().expect("the vault is open");
        let presented = match who {
            Caller::Owner => gate.present_signing_key(call, t).expect("start A keeps the owner's key on this machine"),
            Caller::Device(key) => Presented::Key {
                key: self.device.public(&key).expect("a key of the device"),
                signature: self
                    .device
                    .sign(&key, core_people::proof::PURPOSE_CALLER_PROOF, &gate.challenge_for(call, t).message())
                    .expect("the device's key signs"),
            },
        };
        CallReq { call, verb: verb.clone(), input, presented, for_whom: None, place }
    }

    /// One call: `args` inside the frame, the place in the frame only for a verb that reads it
    /// from the input.
    fn call_bytes(&mut self, who: Caller, verb: &Name, args: Vec<u8>, place: Place) -> CallAnswer {
        let from = place_from(verb);
        let input = ActInput { place: (from == PlaceFrom::Input).then_some(place), args, ..ActInput::default() }.encode();
        let t = self.step();
        let req = self.request(who, verb, input, place, t);
        self.gate().call(req, t)
    }

    fn call<T: Serialize>(&mut self, who: Caller, verb: &Name, form: &T, place: Place) -> CallAnswer {
        self.call_bytes(who, verb, encode(form), place)
    }

    fn tick_at(&mut self, ms: u64) -> TickReport {
        self.now = self.now.max(ms);
        let t = at(self.now);
        self.gate().tick(t, TickBudget::default())
    }

    /// Ticks one second apart until a tick lands nothing and owes nothing, at most `n` times.
    fn tick_until_quiet(&mut self, n: usize) -> Vec<TickReport> {
        let mut reports = Vec::new();
        for _ in 0..n {
            let ms = self.now + 1_000;
            let report = self.tick_at(ms);
            let quiet = report.receipts.is_empty() && report.drained == 0 && !report.more;
            reports.push(report);
            if quiet && !self.gate().owes_work() {
                break;
            }
        }
        reports
    }

    // -----------------------------------------------------------------------------------------
    // The core's verbs, as the host calls them
    // -----------------------------------------------------------------------------------------

    /// `pack.install` with the pack's declaration; the Owner's person id kept from its receipt.
    fn install(&mut self) -> CatalogueAnswer {
        let (output, receipt) = done(self.call_bytes(Caller::Owner, &core_pack::verbs::INSTALL, declaration().encode(), vault_place()));
        self.owner = receipt.actor.as_person();
        decode(&output)
    }

    fn by_name(&mut self, verb: &Name) -> CallAnswer {
        self.call(Caller::Owner, verb, &PACK, vault_place())
    }

    /// What the host does between the install and the first call of the pack's verbs.
    fn install_and_make_active(&mut self) {
        let installed = self.install();
        assert_eq!(installed.row.map(|r| r.state), Some(PackState::Candidate), "a pack that carries code lands as a candidate");
        // The core's test run of a pack that carries code is no verb (TRIAL[gate-j2-12]): the
        // Owner lifts the candidate's hold.
        let lifted: CatalogueAnswer = done_as(self.by_name(&core_pack::verbs::LIFT_HOLD));
        assert_eq!(lifted.row.map(|r| r.state), Some(PackState::Active));
    }

    fn catalogue_state(&mut self) -> Option<CatalogueListing> {
        match self.call(Caller::Owner, &pack_verbs::LIST_CATALOGUE, &pack_verbs::Nothing, vault_place()) {
            CallAnswer::Done { output, .. } => Some(decode(&output)),
            _ => None,
        }
    }

    fn put(&mut self, who: Caller, text: &str) -> (PutOutput, Receipt) {
        self.put_at(who, home(), text)
    }

    fn put_at(&mut self, who: Caller, place: Place, text: &str) -> (PutOutput, Receipt) {
        let (output, receipt) = done(self.call(who, &verbs::PUT, &PutArgs { text: text.into() }, place));
        (decode(&output), receipt)
    }

    fn list(&mut self, who: Caller, count: Option<u32>) -> Vec<NoteSeen> {
        done_as(self.call(who, &verbs::LIST, &ListArgs { count }, home()))
    }

    fn find(&mut self, who: Caller, words: &str) -> Vec<NoteFound> {
        done_as(self.call(who, &verbs::FIND, &FindArgs { words: words.into(), count: None }, home()))
    }

    /// The core's own plain search, as the Owner.
    fn core_search(&mut self, words: &str) -> Vec<SearchHit> {
        let query = SearchQuery { words: Some(words.into()), vector: None, tables: vec![core_pack_api::rows::memory::TABLE_RECORD], limit: 0 };
        done_as(self.call(Caller::Owner, &memory_verbs::SEARCH, &query, home()))
    }

    /// The core's own read of one row, as the Owner.
    fn core_read_row(&mut self, key: &RowKey) -> Option<SeenRow> {
        done_as(self.call(Caller::Owner, &memory_verbs::READ_ROW, key, home()))
    }

    /// A second person let in by the Owner, with a key on their own device and no Grant.
    /// Invited and accepted by the Owner (the invitee cannot be proved by the invitation,
    /// TRIAL[gate-j1-15]); their key enrolled by the Owner with their proof of possession.
    fn let_in(&mut self, label: &str) -> (PersonId, KeyHandle) {
        let invite = InviteArgs { kind: PersonKind::Human, label: label.into(), lasts: 86_400_000, by_link: false };
        let invited: Invited = done_as(self.call(Caller::Owner, &people_verbs::INVITE, &invite, vault_place()));
        done(self.call(Caller::Owner, &people_verbs::ACCEPT, &InvitationArgs { invitation: invited.invitation }, vault_place()));
        let key = self.device.generate();
        let public = self.device.public(&key).expect("the device keeps the key it made");
        let vault = self.gate().open_report().expect("the vault reports how it stands").vault;
        let possession = self
            .device
            .sign(&key, PURPOSE_KEY_POSSESSION, &possession_message(vault, invited.person, public, KeyClass::Device))
            .expect("the device's key signs");
        let enrol = EnrolKeyArgs { person: invited.person, key: public, class: KeyClass::Device, possession: Some(possession) };
        // Card T10: a change of keys is a guarded act; the Owner's own is held for his one confirm.
        let answer = self.call(Caller::Owner, &people_verbs::ENROL_KEY, &enrol, vault_place());
        let CallAnswer::Held { .. } = answer else { panic!("an Owner's change of keys is held for his own confirm: {answer:?}") };
        let reports = self.confirm_the_one_open_ask();
        assert!(reports.iter().flat_map(|r| &r.receipts).any(|r| r.verb == people_verbs::ENROL_KEY && r.end == ReceiptEnd::Applied), "a tick resumed the enrolment");
        (invited.person, key)
    }

    /// THE confirm of an Owner's own guarded act (card T10), as a host makes it: the Owner lists his open asks and
    /// confirms the one ask by hand through `checkin.answer`, over its exact effect; the ticks resume the held act.
    /// Gives the reports of the ticks.
    fn confirm_the_one_open_ask(&mut self) -> Vec<TickReport> {
        let asks: Vec<OpenAskSeen> = done_as(self.call(Caller::Owner, &checkin_verbs::OPEN_ASKS, &(), vault_place()));
        let [ask] = asks.as_slice() else { panic!("one open ask, the held act's: {asks:?}") };
        let confirm = AnswerArgs { ask: ask.ask, reply: Reply::ApproveOnce, proof: ProofKind::ConfirmByHand, effect: ask.effect };
        done(self.call(Caller::Owner, &checkin_verbs::ANSWER, &confirm, vault_place()));
        self.tick_until_quiet(8)
    }

    /// The Grant the pack asks for itself (DESIGN.md 4.2 item 8), given by the Owner at the whole
    /// vault: the install gives the pack none (TRIAL[gate-j2-13]).
    fn give_the_pack_its_grant(&mut self) -> Receipt {
        let give = Give {
            holder: pack_holder(),
            role: None,
            powers: declaration().grant_asked.powers,
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        done(self.call(Caller::Owner, &grant_verbs::GIVE, &give, vault_place())).1
    }

    /// The Owner's policy row: the pack's reversible work never asks (a pack is no person and has
    /// no role, so with no row the mode in force for it is "always ask": TRIAL[gate-j2-14]).
    fn the_pack_never_asks(&mut self) -> Receipt {
        let owner = self.owner.expect("the Owner's id, kept from the install's receipt");
        let about = core_checkin::Subject::Class(core_checkin::classes::REVERSIBLE_WORK);
        let whom = core_checkin::Whom::Person(PersonId(pack_holder().id));
        let author = core_checkin::Author::PolicyHolder(owner);
        let row = core_checkin::ModeRow {
            id: core_checkin::mode_row_id(&about, &Reach::Vault, &whom, &author),
            about,
            at: Reach::Vault,
            whom,
            mode: core_checkin::Mode::NeverAsk,
            author,
        };
        done(self.call(Caller::Owner, &checkin_verbs::WRITE_MODE_ROW, &ModeChange::Put(row), vault_place())).1
    }

    /// The Owner picks this machine, the vault's only one, as its home. `open` picks none, and with
    /// none picked the tick arms a job of the home machine (`tick/due.rs`, `arm_jobs_in_force`) but
    /// Run never lets it be claimed (`core_run`, `is_home`: no home and a machine in); the tick
    /// drops `run.home_machine_only` without a word.
    fn pick_this_machine_as_home(&mut self) -> Receipt {
        let seen: Vec<machine_verbs::MachineSeen> = done_as(self.call(Caller::Owner, &machine_verbs::READ, &pack_verbs::Nothing, vault_place()));
        assert_eq!(seen.len(), 1, "one machine in the vault");
        assert!(!seen[0].home, "open picked no home");
        let pick = machine_verbs::MachineArgs { machine: seen[0].machine };
        done(self.call(Caller::Owner, &machine_verbs::PICK_HOME, &pick, vault_place())).1
    }

    /// The Owner's `memory.erase` of `key` the way it now goes (Check-in's second pass, item 1: an
    /// Owner's erase is held for his own confirm by hand, over the exact effect): the call is held;
    /// the Owner lists his open asks and confirms the one ask by hand through `checkin.answer`; the
    /// ticks resume the act and take the erase on. Gives the reports of the ticks.
    fn erase_confirmed_by_the_owner(&mut self, key: &RowKey) -> Vec<TickReport> {
        let answer = self.call(Caller::Owner, &memory_verbs::ERASE, key, home());
        let CallAnswer::Held { receipt, .. } = answer else { panic!("an Owner's erase is held for his own confirm: {answer:?}") };
        assert_eq!((receipt.verb.clone(), receipt.end), (memory_verbs::ERASE, ReceiptEnd::Held));
        let reports = self.confirm_the_one_open_ask();
        let resumed = reports.iter().flat_map(|r| &r.receipts).find(|r| r.verb == memory_verbs::ERASE).expect("a tick resumed the erase");
        assert_eq!((resumed.end, resumed.actor), (ReceiptEnd::Applied, Holder::person(self.owner.expect("the Owner's id, kept from the install's receipt"))));
        reports
    }

    /// The store as it is after the Gate is closed: the host opens the folder again with the
    /// machine's keystore, under the same key the Gate asked for (no verb shows every row).
    fn close_and_read_the_store(&mut self) -> Vec<(RowKey, core_pack_api::rows::store::Row)> {
        let snapshot = self.close_and_open_the_store().snapshot();
        snapshot.raw_rows().map(|(k, r)| (k.clone(), r.clone())).collect()
    }

    /// The Gate closed and the store's folder opened again by the host, with the machine's keystore.
    fn close_and_open_the_store(&mut self) -> Store {
        drop(self.gate.take());
        let folder = Host::store_folder(&self.dir);
        let mut keystore = Keystore::open(&Host::keys_folder(&self.dir)).expect("the keystore opens again");
        let (_, key) = keystore.file_key_for_folder(&folder).expect("the store's file key, found by the folder");
        Store::open(&folder, key, FORMAT_STAMP).expect("the store opens again").0
    }
}

fn texts(seen: &[NoteSeen]) -> Vec<&str> {
    seen.iter().map(|n| n.text.as_str()).collect()
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

// ---------------------------------------------------------------------------------------------
// Before the install, and the install
// ---------------------------------------------------------------------------------------------

/// Compiled into the build, the pack is inert until it is installed (PK-4).
#[test]
fn the_packs_verbs_are_not_callable_before_it_is_installed() {
    let mut h = Host::open();
    for verb in [verbs::PUT, verbs::LIST, verbs::FIND, verbs::DIGEST_READ, JOB_DIGEST_COUNT] {
        let (refusal, receipt) = refused(h.call(Caller::Owner, &verb, &ListArgs::default(), home()));
        assert_eq!(refusal.word, core_gate::words::NO_SUCH_VERB, "{verb}: {}", refusal.why);
        assert!(receipt.is_none(), "nothing is written for a verb that is not there");
    }
}

/// `pack.install` lands the pack as a candidate (it carries code), and its verbs do not run yet.
/// The Owner's `pack.lift_hold` makes it active; then they run.
#[test]
fn it_is_installed_with_the_cores_install_verb_and_its_verbs_run_once_the_owner_lifts_the_hold() {
    let mut h = Host::open();
    let installed = h.install();
    let row = installed.row.expect("the catalogue row after the install");
    assert_eq!(row.state, PackState::Candidate);
    assert_eq!(row.pin_in_force(), Some(declaration().pin()), "the pin of the declaration handed in");
    let (refusal, receipt) = refused(h.call(Caller::Owner, &verbs::LIST, &ListArgs::default(), home()));
    assert_eq!(refusal.word, core_gate::words::NO_SUCH_VERB, "a candidate's verbs are not in the table of verbs: {}", refusal.why);
    assert!(receipt.is_none());
    let lifted: CatalogueAnswer = done_as(h.by_name(&core_pack::verbs::LIFT_HOLD));
    assert_eq!(lifted.row.map(|r| r.state), Some(PackState::Active));
    assert!(h.list(Caller::Owner, None).is_empty(), "the list runs, with nothing in it");
}

/// WHAT: DESIGN.md 4.3 item 17: "Code that is installed lands as a candidate and becomes active
/// when its test passes".
/// WHAT HAPPENED: it lands a candidate and stays one through every tick: no verb runs the core's
/// test of a pack's code or records its verdict, so only the Owner's `pack.lift_hold` makes it
/// active (the step every other sentence here takes).
/// WHERE: `crates/gate/src/core_body/pack.rs` (`verbs`: seven install verbs and two reads, no test
/// run); `core_pack::record_verdict` has no verb (TRIAL[gate-j2-12]).
/// KIND: GAP.
#[test]
fn installed_code_becomes_active_when_its_test_passes() {
    let mut h = Host::open();
    h.install();
    h.tick_until_quiet(4);
    let listing = h.catalogue_state().expect("the catalogue is listed");
    let entry = listing.packs.iter().find(|p| p.name == PACK).expect("the pack is in the catalogue");
    assert_eq!(entry.state, PackState::Active, "the core's test run passed and the pack is active");
}

// ---------------------------------------------------------------------------------------------
// As the Owner: put, list, find, the receipt, the hook
// ---------------------------------------------------------------------------------------------

#[test]
fn as_the_owner_put_then_list_gives_the_note_back() {
    let mut h = Host::open();
    h.install_and_make_active();
    let (put, receipt) = h.put(Caller::Owner, SEEDS);
    assert_eq!(put.bytes, SEEDS.len() as u64);
    let listed = h.list(Caller::Owner, None);
    assert_eq!(texts(&listed), [SEEDS]);
    assert_eq!(listed[0].note, put.note);
    assert_eq!(listed[0].writer, receipt.actor.id, "the note's stamp names the Owner");
}

/// WHAT: DESIGN.md 4.3 item 5: "It searches through the core's indexes and ranks what the core
/// hands it"; item 4: a count or a score is narrowed as a row is (A19).
/// WHAT HAPPENED: `notes.note.find` answers no hit. The body searches with
/// `core_memory::narrowed::plain_search` over the index rows its view gives, and the Gate's view
/// gives a pack's body no row of a table under `memory.index`, so there is no posting to read. The
/// same with the stand-in scope the body had before (notes-2): `core_memory::plain_search` reads
/// the index through the same view. The note's index entries ARE in the store (the core's own
/// search finds the note: `the_cores_own_search_finds_the_note_with_the_packs_body_switched_off`).
/// WHERE: `crates/gate/src/view.rs` `NarrowedView::memory_admits` (its last `false`: "The index's
/// rows are never given to a pack's body", TRIAL[gate-g3-27]) x `crates/memory/src/narrowed.rs`
/// `plain_search` (TRIAL[memory-21]).
/// KIND: JOIN. Mend (Memory's notes, third pass, item 6): one arm in `memory_admits` for a table
/// under `memory.index`: `core_memory::index::entry_admitted(&scope, key, row)` for every reader.
/// MENDED (J7-C): the view gives index rows by `core_memory::index::entry_admitted`.
#[test]
fn as_the_owner_put_then_find_gives_the_note_back() {
    let mut h = Host::open();
    h.install_and_make_active();
    let (put, _) = h.put(Caller::Owner, SEEDS);
    let found = h.find(Caller::Owner, "tomatoes");
    assert_eq!(found.iter().map(|f| f.note.note).collect::<Vec<_>>(), [put.note], "find gives the note");
    assert!(found[0].score > 0.0);
}

/// WHAT: DESIGN.md 4.2 item 1 and 4.3 item 5: a pack keeps rows of Memory's shape with what the
/// core indexes of them; 4.3 item 4: it reads through a view narrowed to what the caller may see.
/// WHAT HAPPENED: the second `notes.note.put` at one place is refused `gate.stale` ("the row
/// `memory.index.words.count` is no longer as expected"), and again on every new call. Memory's
/// `put_record` writes the shared word count of the note's partition (table, place, level) and
/// expects it as it read it; the Gate's view withholds every index row from a pack's body, so the
/// body reads the count as absent and expects it absent; after the first note it is there.
/// WHERE: `crates/gate/src/view.rs` `NarrowedView::memory_admits` (index rows never given,
/// TRIAL[gate-g3-27]) x `core_memory::put_record` (`crates/memory/src/index/upkeep.rs`, the
/// shared count read through the view it is handed); refused at the write, `crates/gate/src/call.rs`
/// `write` (`gate.stale`). The pack's own bench (`src/tests.rs`) hands a plain snapshot and never
/// meets it.
/// KIND: JOIN, with a point of the design behind it: memory-21's mend gives a count row only where
/// the reader sees its whole partition, so a writer who may not see every row of its partition
/// still cannot keep the shared count. Who updates a shared count for a body is not said.
/// MENDED (J7-C): the view gives the count to a reader who sees its whole partition (the Owner
/// here), so the upkeep expects the count it writes over. What stays: a writer who sees the
/// partition only through a window is still refused (TRIAL[gate-j7c-1]).
// TRIAL[notes-21]: mended for a writer who sees the partition whole (gate-j7c-1); a writer with a windowed sight of it keeps one note per place and level.
#[test]
fn a_second_note_at_the_same_place_lands() {
    let mut h = Host::open();
    h.install_and_make_active();
    h.put(Caller::Owner, "first");
    h.put(Caller::Owner, "second");
    assert_eq!(texts(&h.list(Caller::Owner, None)), ["second", "first"]);
}

/// WHAT: DESIGN.md 4.2 item 2 (a verb says how it is undone: `put` is undone by
/// `notes.note.archive`) and 4.4 ("Destroy a row except through the core's archive, delete and
/// erase"): the body archives through Memory's own move.
/// WHAT HAPPENED: `notes.note.archive` is refused `gate.not_your_table` ("the pack notes writes only
/// kinds it declared; memory.archive_mark is core's"). Memory's `archive` answers a row of Memory's
/// own kind `memory.archive_mark`; the Gate lets a pack's batch hold Memory's side rows only for a
/// lineage and index entries beside a row of the pack's own. So the declared undo of `put` never runs.
/// WHERE: `crates/gate/src/commit/check.rs` `check_put` (TRIAL[gate-g5-12]) x `core_memory::archive`.
/// KIND: JOIN. The pack's first pass predicted it: a `Batch` does not say which move made a row.
/// MENDED (J7-C): the check lets through the archive mark and the index upkeep Memory's archive
/// makes for a row in a table of the pack's kinds; the row's own kind is not read (gate-j7c-2).
// TRIAL[notes-17]: mended at the check by Memory's keys (gate-j7c-2); the archived row's kind is told only once call.rs hands the check the store.
#[test]
fn archive_the_declared_undo_of_put_takes_the_note_out_of_list() {
    let mut h = Host::open();
    h.install_and_make_active();
    let (put, _) = h.put(Caller::Owner, SEEDS);
    let archived: ArchiveOutput = done_as(h.call(Caller::Owner, &verbs::ARCHIVE, &ArchiveArgs { note: put.note }, home()));
    assert_eq!(archived.note, put.note);
    assert!(h.list(Caller::Owner, None).is_empty(), "an archived note is not listed");
}

#[test]
fn the_receipt_of_the_put_names_the_packs_verb_the_actor_and_the_place() {
    let mut h = Host::open();
    h.install_and_make_active();
    let (put, receipt) = h.put(Caller::Owner, SEEDS);
    assert_eq!(receipt.verb, verbs::PUT);
    assert_eq!(Some(receipt.actor), h.owner.map(Holder::person), "the proved actor is the Owner");
    assert_eq!(receipt.for_whom, receipt.actor);
    assert_eq!(receipt.place, home(), "the call's place");
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert!(!receipt.under.is_empty(), "on the basis of the Owner's Grant");
    assert!(receipt.changed.contains(&core_pack_api::rows::memory::record_key(RecordId(put.note))), "{:?}", receipt.changed);
}

/// DESIGN.md 4.2 item 5: after a verb a hook may "annotate the receipt". By card T13 a hook's note is kept on the
/// act's measurement row (`gate.measurement`, keyed by the act's call), not on the receipt: the put lands with the
/// hook declared and its body here, and the annotation "note of 9 bytes" is the first hook's note on that row.
#[test]
fn the_hook_after_put_annotates_the_receipt() {
    let mut h = Host::open();
    h.install_and_make_active();
    let (_, receipt) = h.put(Caller::Owner, "buy seeds");
    let annotation = format!("note of {} bytes", "buy seeds".len());
    assert!(!format!("{receipt:?}").contains(&annotation), "the receipt carries no note of a hook: {receipt:?}");
    let store = h.close_and_open_the_store();
    let measured = core_gate::call::read_measurement(&store.snapshot(), &receipt.call).expect("the act has a measurement row");
    assert_eq!(measured.hooks.first().map(|hook| hook.note.as_str()), Some(annotation.as_str()), "{measured:?}");
}

// ---------------------------------------------------------------------------------------------
// A person without the power
// ---------------------------------------------------------------------------------------------

/// A second person, Ben, let in by the Owner with a key on his own device and given no Grant.
/// Unlike the walk, the second actor here is a person, not a machine: in start A the Owner can
/// invite, accept for him and enrol his key (NOTES-J1, "Can a second person live in a vault").
#[test]
fn a_call_by_a_person_without_the_power_is_refused_with_grants_word() {
    let mut h = Host::open();
    h.install_and_make_active();
    let (ben, key) = h.let_in("Ben");
    let seq = h.gate().seq();
    let (refusal, receipt) = refused(h.call(Caller::Device(key), &verbs::PUT, &PutArgs { text: "ben's note".into() }, home()));
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "{}", refusal.why);
    let receipt = receipt.expect("a refusal after the proof leaves its receipt");
    assert_eq!((receipt.actor, receipt.end, receipt.verb.clone()), (Holder::person(ben), ReceiptEnd::Refused, verbs::PUT));
    assert_eq!(h.gate().seq(), seq + 1, "one commit: the refusal's receipt alone");
    assert!(h.list(Caller::Owner, None).is_empty(), "no note was written");
    let (refusal, _) = refused(h.call(Caller::Device(key), &verbs::LIST, &ListArgs::default(), home()));
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "a read needs its power too");
}

// ---------------------------------------------------------------------------------------------
// The Setting, the job
// ---------------------------------------------------------------------------------------------

/// `notes.list.default_count` read with `setting.read`, changed with `setting.set` at the vault's
/// slot, and `list` follows it. The three notes sit at one place (the work-around of three facets
/// went with notes-21's mend).
#[test]
fn the_setting_default_count_is_read_and_changed_through_the_cores_verbs_and_list_follows_it() {
    let mut h = Host::open();
    h.install_and_make_active();
    for text in ["first", "second", "third"] {
        h.put(Caller::Owner, text);
    }
    let read: ValueInForce = done_as(h.call(Caller::Owner, &setting_verbs::READ, &keys::DEFAULT_COUNT, home()));
    assert_eq!(read.value, Value::Int(20), "the pack's default");
    assert_eq!(h.list(Caller::Owner, None).len(), 3);

    let set = SlotValue { key: keys::DEFAULT_COUNT, place: SettingPlace::Vault, value: Value::Int(2) };
    let (_, receipt) = done(h.call(Caller::Owner, &setting_verbs::SET, &set, home()));
    assert_eq!((receipt.verb.clone(), receipt.end), (setting_verbs::SET, ReceiptEnd::Applied));
    let read: ValueInForce = done_as(h.call(Caller::Owner, &setting_verbs::READ, &keys::DEFAULT_COUNT, home()));
    assert_eq!(read.value, Value::Int(2));
    assert_eq!(texts(&h.list(Caller::Owner, None)), ["third", "second"], "list gives the newest two");
    assert_eq!(h.list(Caller::Owner, Some(3)).len(), 3, "a count the caller names wins");
}

/// The job `notes.digest.count` fires at the first tick after the install (its cadence has no
/// first moment: due at the arming), as the pack under its own Grant, and writes the digest row.
/// Before it can, the host takes three steps through the core's verbs (each a finding, see
/// `the_job_fires_at_tick_with_no_step_of_the_host_after_the_install`): the Owner gives the pack
/// the Grant it asks for itself (`grant.give`), writes a mode row "never ask" for the pack's
/// reversible work (`checkin.write_mode_row`), and picks this machine as the vault's home
/// (`machine.pick_home`).
#[test]
fn the_job_fires_at_tick_when_due_and_writes_the_digest_row() {
    let mut h = Host::open();
    h.install_and_make_active();
    h.put(Caller::Owner, SEEDS);
    h.give_the_pack_its_grant();
    h.the_pack_never_asks();
    h.pick_this_machine_as_home();
    let ms = h.now + 1_000;
    let report = h.tick_at(ms);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let firing: Vec<&Receipt> = report.receipts.iter().filter(|r| r.verb == JOB_DIGEST_COUNT).collect();
    let act = firing.iter().find(|r| r.actor == pack_holder() && !r.under.is_empty()).expect("the firing's act, under the pack's Grant");
    assert_eq!(act.end, ReceiptEnd::Applied);
    assert!(act.changed.iter().any(|k| k.table == kinds::TABLE_DIGEST), "the act wrote a digest row: {:?}", act.changed);
    let digests: Vec<DigestSeen> = done_as(h.call(Caller::Owner, &verbs::DIGEST_READ, &DigestArgs {}, home()));
    assert_eq!(digests.iter().map(|d| (d.day, d.count)).collect::<Vec<_>>(), [(0, 1)], "one note counted on its day");
    // Not due again until a day later.
    let ms = h.now + 1_000;
    let again = h.tick_at(ms);
    assert!(!again.receipts.iter().any(|r| r.verb == JOB_DIGEST_COUNT), "it fires once per period");
}

/// WHAT: DESIGN.md 4.3 item 7 ("Its jobs run when due ... claimed by one machine") and item 13
/// ("A Grant of its own for jobs and hooks: given at install or later"); 4.2 item 8.
/// WHAT HAPPENED: the job is armed at the rebuild the install owes, and with no further step it
/// never fires and nothing is reported (no refusal, no receipt, `next_wake: None`). Each of three
/// steps was taken away in turn (with the other two taken):
/// (1) no home machine: `open` picks none; the tick arms the job (with no home picked every machine
///     counts as home) but Run lets no machine claim it (`run.home_machine_only`), which the tick
///     drops as "a state, not a fault": the job is silent for good;
/// (2) no Grant: the install gives the pack none; the firing is refused `grant.missing_power`;
/// (3) no mode row: a pack is no person and has no role, so its act is "always ask"; the firing is
///     held, and no verb ever ends the woken try (gate-j2-14).
/// WHERE: (1) `crates/run/src/due.rs` `is_home` (no home picked and a machine in: not home; its
/// comment says "a vault of one machine ... has that machine as its home") x
/// `crates/gate/src/tick/due.rs` `arm_jobs_in_force` (`home().is_none_or(..)`) and `fire_one` (drops
/// `HOME_MACHINE_ONLY`); and `open/rooting.rs` picks no home. (2) `crates/gate/src/core_body/pack.rs`
/// `install` (TRIAL[gate-j2-13]). (3) `core_checkin`'s mode in force for a pack's holder
/// (TRIAL[gate-j2-14]).
/// KIND: (1) JOIN, (2) GAP, (3) a point of the design (who answers for a pack's own act).
// TRIAL[notes-22]: in a vault of one machine with no home picked, a job of the home machine is armed and never claimed, and nothing says so (no refusal, no next wake).
#[test]
fn the_job_fires_at_tick_with_no_step_of_the_host_after_the_install() {
    // The plain path (card T13): the install, then a tick. The tick runs the pack's own test, records the verdict,
    // brings the content hash into force with the pack's Grant and its jobs, and fires the job that is due at once.
    let mut h = Host::open();
    let installed = h.install();
    assert_eq!(installed.row.map(|r| r.state), Some(PackState::Candidate), "a pack that carries code lands as a candidate");
    let reports = h.tick_until_quiet(4);
    let refused: Vec<&Refusal> = reports.iter().flat_map(|r| &r.refused).collect();
    assert!(refused.is_empty(), "{refused:?}");
    assert!(
        reports.iter().flat_map(|r| &r.receipts).any(|r| r.verb == JOB_DIGEST_COUNT && r.actor == pack_holder() && r.end == ReceiptEnd::Applied),
        "the job fired as the pack and its act was applied: {:?}",
        reports.iter().map(|r| (r.receipts.iter().map(|r| (&r.verb, r.end)).collect::<Vec<_>>(), r.next_wake)).collect::<Vec<_>>()
    );
    // That firing found no note and wrote no row. One note, and the next day's firing counts it.
    h.put(Caller::Owner, SEEDS);
    let ms = h.now + 86_400_000;
    let next_day = h.tick_at(ms);
    assert!(next_day.refused.is_empty(), "{:?}", next_day.refused);
    let digests: Vec<DigestSeen> = done_as(h.call(Caller::Owner, &verbs::DIGEST_READ, &DigestArgs {}, home()));
    assert_eq!(digests.len(), 1, "the firing wrote the day's digest row: {digests:?}");
}

// ---------------------------------------------------------------------------------------------
// Switched off, erased, removed
// ---------------------------------------------------------------------------------------------

#[test]
fn switched_off_its_verbs_are_gone_and_its_rows_are_still_there() {
    let mut h = Host::open();
    h.install_and_make_active();
    let (put, _) = h.put(Caller::Owner, SEEDS);
    let off: CatalogueAnswer = done_as(h.by_name(&core_pack::verbs::SWITCH_OFF));
    assert_eq!(off.row.map(|r| r.state), Some(PackState::Off));
    for verb in [verbs::PUT, verbs::LIST, verbs::FIND, verbs::DIGEST_READ, JOB_DIGEST_COUNT] {
        let (refusal, _) = refused(h.call(Caller::Owner, &verb, &ListArgs::default(), home()));
        assert_eq!(refusal.word, core_gate::words::NO_SUCH_VERB, "{verb}: {}", refusal.why);
    }
    let key = core_pack_api::rows::memory::record_key(RecordId(put.note));
    let seen = h.core_read_row(&key).expect("the note's row is still there, read through the core");
    assert_eq!(seen.row.kind, kinds::NOTE);
}

#[test]
fn the_cores_own_search_finds_the_note_with_the_packs_body_switched_off() {
    let mut h = Host::open();
    h.install_and_make_active();
    let (put, _) = h.put(Caller::Owner, SEEDS);
    done(h.by_name(&core_pack::verbs::SWITCH_OFF));
    let hits = h.core_search("tomatoes");
    assert_eq!(hits.iter().map(|hit| hit.key.clone()).collect::<Vec<_>>(), [core_pack_api::rows::memory::record_key(RecordId(put.note))]);
    assert_eq!(hits[0].row.kind, kinds::NOTE);
    assert!(hits[0].score > 0.0);
}

/// The note erased by the core's `memory.erase` with the pack switched off: the erase is held for
/// the Owner's own confirm by hand (Check-in's second pass, item 1), he confirms it through
/// `checkin.answer`, and the ticks resume it and take it to complete on the vault's one machine. Then the store, opened again after the Gate is
/// closed, holds no row of Memory's for it (record, lineage) and no index entry that names it. What
/// still names its key: Memory's erase mark (ME-4: an erased id never comes back), Replica's carry
/// and confirmation, the receipts and the kept calls.
#[test]
fn the_note_is_erased_by_the_cores_erase_with_the_pack_off_and_no_row_or_index_entry_of_it_is_left() {
    let mut h = Host::open();
    h.install_and_make_active();
    let (put, _) = h.put(Caller::Owner, SEEDS);
    let key = core_pack_api::rows::memory::record_key(RecordId(put.note));
    done(h.by_name(&core_pack::verbs::SWITCH_OFF));
    let reports = h.erase_confirmed_by_the_owner(&key);
    let refusals: Vec<String> = reports.iter().flat_map(|r| r.refused.iter().map(|x| x.word.to_string())).collect();
    let report: Option<EraseReport> = done_as(h.call(Caller::Owner, &memory_verbs::READ_ERASE, &key, home()));
    let report = report.expect("the erase's case");
    assert!(report.complete_in_vault, "complete on the one machine of the vault: {:?}; refused at tick: {refusals:?}", report.stage);
    assert!(h.core_search("tomatoes").is_empty(), "the core's search finds nothing");
    assert!(h.core_read_row(&key).is_none(), "the core's read gives nothing");

    let id = put.note.to_stored();
    let rows = h.close_and_read_the_store();
    let of_memory: Vec<String> = rows
        .iter()
        .filter(|(k, row)| k.table.is_under(&Name::new("memory")) && row.kind != core_memory::shapes::KIND_ERASE_MARK)
        .filter(|(k, row)| contains(&k.key, &id) || contains(&row.body, &id) || contains(&row.body, b"tomatoes"))
        .map(|(k, row)| format!("{} ({})", k.table, row.kind))
        .collect();
    assert!(of_memory.is_empty(), "rows of Memory left of the note: {of_memory:?}");
    assert!(rows.iter().any(|(k, _)| k.table == core_memory::shapes::TABLE_MARK && contains(&k.key, &id)), "the erase mark stays (ME-4)");
}

/// WHAT: DESIGN.md 4.3 item 3 ("erased by the core from the kind's declaration") and "What a bare
/// node can do" item 5 (erase); ME-5: an erased row's words are no one's.
/// WHAT HAPPENED: with the erase complete in the vault, two rows of `gate.call` still hold the
/// note's words: the kept first answers (GA-3) of the `notes.note.list` and the `memory.read_row`
/// the Owner called before the erase. A read's answer is kept like a write's, and no step of the
/// erase reaches the Gate's kept answers. (Six receipts and the kept call of the put name the
/// note's key, not its words.)
/// WHERE: `crates/gate/src/call.rs` `write` (`keep_answer` for every verb whose answer is not
/// declared "not kept", reads included) and `crates/gate/src/commit/call_key.rs` x
/// `core_memory::erase_begin` and `purge` (Memory's rows and index entries only); the carriers of
/// an erase (step 3, 1.5) do not name the Gate's tables.
/// KIND: JOIN, and a point of the design: whether a read's answer is kept at all (GA-3 speaks of
/// "the same act"; a read changes nothing a repeat could do twice).
// TRIAL[notes-23]: the kept answers of reads (`gate.call`) keep an erased note's words; no step of the erase reaches them.
#[test]
fn after_the_erase_no_row_of_the_vault_holds_the_notes_words() {
    let mut h = Host::open();
    h.install_and_make_active();
    let (put, _) = h.put(Caller::Owner, SEEDS);
    let key = core_pack_api::rows::memory::record_key(RecordId(put.note));
    assert_eq!(texts(&h.list(Caller::Owner, None)), [SEEDS]);
    let before = h.core_read_row(&key).expect("the note before the erase");
    assert!(contains(&before.row.body, b"tomatoes"), "the check below can see the words");
    done(h.by_name(&core_pack::verbs::SWITCH_OFF));
    h.erase_confirmed_by_the_owner(&key);
    let holding: Vec<String> = h
        .close_and_read_the_store()
        .into_iter()
        .filter(|(_, row)| contains(&row.body, b"tomatoes"))
        .map(|(k, row)| format!("{} ({})", k.table, row.kind))
        .collect();
    assert!(holding.is_empty(), "rows that still hold the erased note's words: {holding:?}");
}

#[test]
fn removed_its_declaration_stays_while_rows_of_its_kinds_remain() {
    let mut h = Host::open();
    h.install_and_make_active();
    let (put, _) = h.put(Caller::Owner, SEEDS);
    let removed: CatalogueAnswer = done_as(h.by_name(&core_pack::verbs::REMOVE));
    assert_eq!(removed.row.as_ref().map(|r| r.state), Some(PackState::Removed));
    let listing = h.catalogue_state().expect("the catalogue is listed");
    let entry = listing.packs.iter().find(|p| p.name == PACK).expect("the removed pack is still in the catalogue");
    assert_eq!(entry.pin_in_force, Some(declaration().pin()), "the declaration that explains its rows is kept");
    let row = removed.row.expect("its row");
    assert!(row.declaration(&declaration().content_hash()).is_ok(), "the declaration itself, not only its pin");
    let seen = h.core_read_row(&core_pack_api::rows::memory::record_key(RecordId(put.note))).expect("its row is still read through the core");
    assert_eq!(seen.row.kind, kinds::NOTE);
    let (refusal, _) = refused(h.call(Caller::Owner, &verbs::LIST, &ListArgs::default(), home()));
    assert_eq!(refusal.word, core_gate::words::NO_SUCH_VERB, "its verbs are gone");
}

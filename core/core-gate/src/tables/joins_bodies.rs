//! The joins the Gate's bodies and its read side owe to Setting and Scope, each through the real Gate (`Gate::open` and
//! `Gate::call`) on a vault of start A in a temporary folder: the mark of a Setting (design chapter 2, "Unsafe switches
//! and the list of changes", where a switch reads "a risky Setting"), the sealed band ("a sealed row is sealed from
//! everyone else, and the Owner opens it"), the undo-send window's key, the role table's stored default, and a private
//! thread's people (design chapter 6).

use crate::Gate;
use crate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use crate::core_body::part_a::scope::{ADD_TO_ROOM, ADD_TO_THREAD, MAKE_ROOM, Nothing as ScopeNothing, RoomAdd, START_THREAD, ThreadAdd};
use crate::core_body::part_a::setting::{CLEAR, Change, MOVE_MARK, MarkMove, READ, SET, Slot, SlotValue, ValueInForce};
use crate::core_body::part_b::{grant as grant_verbs, people as people_verbs};
use crate::open::{OpenArgs, Start, StoreAt};
use crate::types::{ActHeader, CallAnswer, CallId, CallReq, CommitPlan, Origin, Ports, Receipt, ReceiptEnd, Times};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, powers, roles};
use core_decls::setting::{SetBy, Value};
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantKind, Reach};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, PlaceFrom, VerbDecl, Version};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::scope::{Axis, Moment, Place, level};
use core_rows::store::{Batch, Draft, View};
use core_scope::log::History;
use core_secret::{KeyHandle, Keystore};
use core_setting::{MarkRow, SettingPlace};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::sync::Arc;

const P: Purpose = Purpose::new("test.gate.joins_bodies");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn at(ms: u64) -> Times {
    Times { recording: Moment(ms), authority: Moment(ms) }
}
/// The place of the vault's own rows.
fn vault() -> Place {
    crate::open::vault_place()
}
/// A world for content.
fn home() -> Place {
    Place::whole_world(id("home world"))
}

/// A vault of start A in a temporary folder, and the key its Owner signs with.
struct Bench {
    gate: Gate,
    owner: KeyHandle,
    _folder: tempfile::TempDir,
}

fn open_with(compiled: Vec<Declaration>, bodies: Vec<Arc<dyn CompiledBody + Send + Sync>>) -> Bench {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let args = OpenArgs {
        store: StoreAt::Folder(folder.path().join("vault")),
        keystore: Keystore::open(&folder.path().join("keys")).expect("the keystore opens"),
        compiled,
        bodies,
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".to_string(),
        times: at(1_000),
    };
    let gate = Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}"));
    let owner = gate.signing_key.expect("start A signs with the Owner's key");
    Bench { gate, owner, _folder: folder }
}

fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    match answer {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("the act was not applied: {other:?}"),
    }
}
fn done_as<T: DeserializeOwned>(answer: CallAnswer) -> T {
    postcard::from_bytes(&done(answer).0).expect("the output decodes")
}
fn word(answer: CallAnswer) -> Name {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal.word,
        other => panic!("the act was not refused: {other:?}"),
    }
}

impl Bench {
    /// One call through `Gate::call`, proved by `key`'s signature over the Gate's challenge.
    fn call<T: Serialize>(&mut self, key: KeyHandle, name: &str, verb: Name, args: &T, place: Place, ms: u64) -> CallAnswer {
        let (t, call) = (at(ms), CallId::of(&[name.as_bytes()]));
        let message = self.gate.challenge_for(call, t).message();
        let presented = Presented::Key {
            key: self.gate.keystore.public(&key).expect("the caller's key is held here"),
            signature: self.gate.keystore.sign(&key, core_people::proof::PURPOSE_CALLER_PROOF, &message).expect("the caller's key signs"),
        };
        let from_input = self.gate.tables.verbs.get(&verb).is_some_and(|e| e.decl.place == PlaceFrom::Input);
        let args = postcard::to_allocvec(args).expect("a test value encodes");
        let input = ActInput { place: from_input.then_some(place), args, ..ActInput::default() }.encode();
        self.gate.call(CallReq { call, verb, input, presented, for_whom: None, place }, t)
    }

    /// A second person, a human: invited and accepted by the Owner, with a key of their own enrolled.
    fn person(&mut self, label: &str, ms: u64) -> (PersonId, KeyHandle) {
        let me = self.owner;
        let invite = people_verbs::InviteArgs { kind: PersonKind::Human, label: label.into(), lasts: 1_000_000, by_link: false };
        let invited: people_verbs::Invited = done_as(self.call(me, &format!("invite {label}"), people_verbs::INVITE, &invite, vault(), ms));
        done(self.call(me, &format!("accept {label}"), people_verbs::ACCEPT, &people_verbs::InvitationArgs { invitation: invited.invitation }, vault(), ms + 1));
        let key = self.gate.keystore.generate();
        let public = self.gate.keystore.public(&key).expect("the new key");
        let message = possession_message(self.gate.folded.vault.vault(), invited.person, public, KeyClass::Device);
        let possession = self.gate.keystore.sign(&key, PURPOSE_KEY_POSSESSION, &message).expect("the new key signs");
        let enrol = people_verbs::EnrolKeyArgs { person: invited.person, key: public, class: KeyClass::Device, possession: Some(possession) };
        done(self.call(me, &format!("enrol {label}"), people_verbs::ENROL_KEY, &enrol, vault(), ms + 2));
        (invited.person, key)
    }

    /// The Owner gives `holder` a Grant over the whole vault: a role or none, and `powers` named beside it.
    fn give(&mut self, name: &str, holder: Holder, role: Option<Name>, powers: &[Name], ms: u64) {
        let give = Give { holder, role, powers: powers.iter().cloned().collect(), reach: Reach::Vault, kind: GrantKind::Ordinary, line_maxima: BTreeMap::new(), widens: None };
        done(self.call(self.owner, name, grant_verbs::GIVE, &give, vault(), ms));
    }
}

/// THE MARK OF A SETTING. A normal key is changed under the ordinary Grant for Settings. Once the Owner moves the key's
/// mark to risky (a row of `setting.mark`: an entry in the list of changes), a person who is no Owner cannot set or clear
/// it, whatever ordinary power they hold; with a Grant of the Owner's that names the key they can; after that Grant is
/// taken back they cannot; the Owner always can. Nobody but the Owner moves a mark. Both paths: a row (a `sync: install` key)
/// and a signed act (a vault's key in a rooted vault).
#[test]
fn a_risky_setting_is_changed_by_the_owner_or_under_a_grant_of_the_owners_that_names_it_and_the_owner_moves_the_mark() {
    let mut b = open_with(Vec::new(), Vec::new());
    let me = b.owner;
    let (member, member_key) = b.person("Member", 2_000);
    let member = Holder::person(member);
    // A member, whose own work is not asked about, with the ordinary powers over Settings named beside the role.
    b.give("the ordinary powers", member, Some(roles::MEMBER), &[SET, CLEAR, MOVE_MARK], 2_100);

    // The row's path: a key that never travels is a row in a rooted vault too.
    let key = core_machine::settings::KEY_HOME_PICK;
    let slot = SettingPlace::Machine(b.gate.machine);
    let set = SlotValue { key: key.clone(), place: slot, value: Value::Bool(false) };
    done(b.call(member_key, "member sets a normal key", SET, &set, vault(), 2_200));

    let (output, receipt) = done(b.call(me, "the owner marks it risky", MOVE_MARK, &MarkMove { key: key.clone(), to: SetBy::Risky }, vault(), 2_300));
    assert_eq!(postcard::from_bytes::<SetBy>(&output).expect("the mark"), SetBy::Risky);
    assert_eq!((receipt.verb.clone(), receipt.end), (MOVE_MARK, ReceiptEnd::Applied), "the move has its receipt");
    let row = b.gate.store.snapshot().get(&core_setting::mark_row_key(&key)).expect("the move is a row in the list of changes");
    assert_eq!(row.read_in_form::<MarkRow>().expect("the mark's row"), MarkRow { key: key.clone(), set_by: SetBy::Risky });

    // The same move again changes nothing: one entry stays.
    let version = row.version();
    done(b.call(me, "the same move again", MOVE_MARK, &MarkMove { key: key.clone(), to: SetBy::Risky }, vault(), 2_310));
    assert_eq!(b.gate.store.snapshot().get(&core_setting::mark_row_key(&key)).map(|r| r.version()), Some(version));

    let back = MarkMove { key: key.clone(), to: SetBy::Normal };
    assert_eq!(word(b.call(member_key, "member moves the mark", MOVE_MARK, &back, vault(), 2_400)), core_setting::words::MARK_NEEDS_OWNER);
    assert_eq!(word(b.call(member_key, "member sets a risky key", SET, &set, vault(), 2_410)), core_setting::words::RISKY_NEEDS_OWNER);
    let clear = Slot { key: key.clone(), place: slot };
    assert_eq!(word(b.call(member_key, "member clears a risky key", CLEAR, &clear, vault(), 2_420)), core_setting::words::RISKY_NEEDS_OWNER);

    b.give("the owner's grant that names the key", member, None, std::slice::from_ref(&key), 2_500);
    done(b.call(member_key, "member sets it under the grant", SET, &set, vault(), 2_510));
    done(b.call(member_key, "member clears it under the grant", CLEAR, &clear, vault(), 2_520));

    let named = b.gate.folded.grant.standing_of(&member).into_iter().find(|g| g.powers.contains(&key)).expect("the Grant that names the key").id;
    done(b.call(me, "the owner takes it back", grant_verbs::TAKE_BACK, &TakeBack { grant: named }, vault(), 2_600));
    assert_eq!(word(b.call(member_key, "member sets it after the take-back", SET, &set, vault(), 2_610)), core_setting::words::RISKY_NEEDS_OWNER);
    done(b.call(me, "the owner sets it", SET, &set, vault(), 2_620));

    // The signed act's path: a vault's key in a rooted vault.
    let wait = crate::tables::keys::RECOVERY_WAIT_MS;
    done(b.call(me, "the owner marks the wait risky", MOVE_MARK, &MarkMove { key: wait.clone(), to: SetBy::Risky }, vault(), 2_700));
    let longest = SlotValue { key: wait.clone(), place: SettingPlace::Vault, value: Value::Int(crate::tables::RECOVERY_WAIT_LONGEST_MS) };
    assert_eq!(word(b.call(member_key, "member sets the wait", SET, &longest, vault(), 2_710)), core_setting::words::RISKY_NEEDS_OWNER);
    let change: Change = done_as(b.call(me, "the owner sets the wait", SET, &longest, vault(), 2_720));
    assert!(change.signed, "a vault's key in a rooted vault changes by a signed act");
    let now: ValueInForce = done_as(b.call(me, "the wait is read", READ, &wait, vault(), 2_730));
    assert_eq!(now.value, longest.value);
}

/// The undo-send window (design `PQ6`): the key Setting declares is in the Gate's tables, off by default.
#[test]
fn the_undo_send_window_is_a_setting_of_the_vault_and_off_by_default() {
    let mut b = open_with(Vec::new(), Vec::new());
    let window: ValueInForce = done_as(b.call(b.owner, "read the window", READ, &core_setting::KEY_UNDO_SEND_WINDOW_MS, vault(), 2_000));
    assert_eq!(window.value, Value::Int(0));
}

/// THE ROLE TABLE'S DEFAULT. A stored default that names a power twice does not fit the key, and Setting reads it as
/// unreadable. The folded role table is then the strictest (no role holds a power), not the stored value mended in silence.
#[test]
fn a_stored_default_of_the_role_table_that_does_not_fit_the_key_folds_as_the_strictest() {
    let mut b = open_with(Vec::new(), Vec::new());
    assert_eq!(b.gate.folded.role_value(), &core_grant::default_role_table(), "the accepted default is in force");
    let Value::Map(mut rows) = core_grant::default_role_table() else { panic!("the role table is a map") };
    let Some(Value::List(powers)) = rows.values_mut().next() else { panic!("a role's powers are a list") };
    powers.push(powers[0].clone());
    let key = core_grant::KEY_ROLE_TABLE;
    let row = core_setting::DefaultRow { key: key.clone(), value: Value::Map(rows) };
    let draft = Draft::of(core_setting::default_row_key(&key), core_setting::KIND_DEFAULT, core_setting::store_place(&SettingPlace::Vault), &row);
    commit_rows(&mut b.gate, Batch::new().put(draft), at(1_100));
    // The fold reads the role table again after a Setting act.
    let window = SlotValue { key: core_setting::KEY_UNDO_SEND_WINDOW_MS, place: SettingPlace::Vault, value: Value::Int(10_000) };
    done(b.call(b.owner, "a setting act", SET, &window, vault(), 2_000));
    assert_eq!(b.gate.folded.role_value(), &Value::Map(BTreeMap::new()), "no role holds a power");
}

const NOTES: Name = Name::new("joinnotes");
const NOTES_COUNT: Name = Name::new("joinnotes.count");

/// A pack with one read verb: how many of Memory's records its body is given through the narrowed view.
fn notes() -> Declaration {
    let mut d = Declaration::new(NOTES, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![VerbDecl::read(NOTES_COUNT, Name::new("joinnotes.nothing"), Name::new("joinnotes.count"))];
    d
}

struct NotesBody;

impl CompiledBody for NotesBody {
    fn pin(&self) -> Pin {
        notes().pin()
    }
    fn call(&self, _: &Name, _: &ActContext, view: &dyn View, _: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let n = view.scan(&core_rows::memory::TABLE_RECORD, b"").len() as u32;
        Ok(Answer { output: postcard::to_allocvec(&n).expect("a count encodes"), batch: Batch::new(), waits_on: None, ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A commit of rows the test sets up outside any act (the pack's install and its verdict).
fn commit_rows(gate: &mut Gate, batch: Batch, t: Times) {
    let actor = Holder::machine(gate.machine);
    let header = ActHeader { call: CallId::of(&[b"set up", &t.recording.0.to_le_bytes()]), verb: Name::new("test.set_up"), actor, for_whom: actor, place: vault(), under: Vec::new(), origin: Origin::Host };
    let plan = CommitPlan { header, end: ReceiptEnd::Applied, word: None, batch, arrived: Vec::new(), acts: Vec::new(), clear: Vec::new(), keep_answer: None };
    crate::commit::commit_at(gate, plan, t).expect("the set-up rows land");
}

/// THE SEALED BAND. A row at the sealed band is given to a pack's body for the Owner, and for no holder of the read power
/// over the whole vault; that holder is still given the vault's other rows.
#[test]
fn a_sealed_row_is_read_by_the_owner_and_by_no_holder_of_a_vault_wide_read_grant() {
    let mut b = open_with(vec![notes()], vec![Arc::new(NotesBody)]);
    let (_, batch) = core_pack::install(&b.gate.store.snapshot(), &notes(), vault()).expect("the install's rows");
    commit_rows(&mut b.gate, batch, at(1_100));
    let verdict = core_pack::Verdict { hash: notes().content_hash(), passed: true };
    let batch = core_pack::record_verdict(&b.gate.store.snapshot(), &NOTES, verdict, vault()).expect("the verdict's rows");
    commit_rows(&mut b.gate, batch, at(1_101));
    crate::open::rebuild_tables(&mut b.gate, at(1_102)).expect("the tables built again");
    let me = b.owner;
    let (member, member_key) = b.person("Member", 2_000);
    b.give("read over the whole vault", Holder::person(member), None, &[powers::READ, NOTES_COUNT], 2_100);

    let record = |text: &str, origin: &str, level: u8| PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.into(),
        fields: BTreeMap::new(),
        source: core_rows::memory::Source::UserStated,
        level,
        written_from: Vec::new(),
        origin: origin.as_bytes().to_vec(),
    };
    done(b.call(me, "a plain row", PUT_RECORD, &record("a plain word", "origin 1", level::PRIVATE), home(), 2_200));
    done(b.call(me, "a sealed row", PUT_RECORD, &record("a sealed word", "origin 2", core_rows::scope::level::SEALED), home(), 2_201));

    let owner_sees: u32 = done_as(b.call(me, "the owner counts", NOTES_COUNT, &(), home(), 2_300));
    assert_eq!(owner_sees, 2, "the Owner opens the sealed row");
    let holder_sees: u32 = done_as(b.call(member_key, "the holder counts", NOTES_COUNT, &(), home(), 2_301));
    assert_eq!(holder_sees, 1, "the sealed row is sealed from a holder of the read power over the whole vault");
}

/// A PRIVATE THREAD'S PEOPLE (design chapter 6: "anyone in the thread or the Owner or an Admin may add or remove
/// people"). The Owner is not in the thread a member started and is not its starter; the Owner's standing in the vault
/// is enough to add a person to it, with the full history; an Admin's standing is enough to add from now only. (A person
/// with no standing is refused in the body's own test.)
#[test]
fn the_owner_and_an_admin_add_people_to_a_private_thread_they_are_not_in() {
    let mut b = open_with(Vec::new(), Vec::new());
    let me = b.owner;
    let (member, member_key) = b.person("Member", 2_000);
    let (guest, _) = b.person("Guest", 2_010);
    b.give("the member's role", Holder::person(member), Some(roles::MEMBER), &[], 2_100);
    let room_place = Place { relationship: Axis::One(id("a room")), ..home() };
    let room: Id = done_as(b.call(me, "make a room", MAKE_ROOM, &ScopeNothing, room_place, 2_200));
    done(b.call(me, "the member joins the room", ADD_TO_ROOM, &RoomAdd { room, who: member.0, history: History::Full, role: None }, room_place, 2_210));
    let thread_place = Place { facet: Axis::One(id("a private word")), ..room_place };
    let thread: Id = done_as(b.call(member_key, "the member starts a thread", START_THREAD, &room, thread_place, 2_300));

    // An Admin of the vault who is not in the thread may add people, from now only: what an Admin may not read is not
    // theirs to hand on. (A person with no standing would be told `scope.not_a_member`.)
    let (admin, admin_key) = b.person("Admin", 2_320);
    b.give("the admin's role", Holder::person(admin), Some(roles::ADMIN), &[], 2_330);
    let guest_in = ThreadAdd { thread, who: guest.0, history: History::Full };
    assert_eq!(word(b.call(admin_key, "the admin hands on the full history", ADD_TO_THREAD, &guest_in, thread_place, 2_400)), core_scope::words::FULL_HISTORY_FROM_OUTSIDE);
    let roster: core_scope::Roster = done_as(b.call(me, "the owner adds the guest", ADD_TO_THREAD, &guest_in, thread_place, 2_410));
    assert!(roster.member(&guest.0).is_some(), "the Owner, who is not in the thread, added the guest");
}

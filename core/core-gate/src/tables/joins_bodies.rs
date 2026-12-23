//! The joins the Gate's bodies and its read side owe to Setting and Scope, each through the real Gate (`Gate::open` and
//! `Gate::call`) on a vault of start A in a temporary folder: the mark of a Setting (design chapter 2, "Unsafe switches
//! and the list of changes", where a switch reads "a risky Setting"), the sealed band ("a sealed row is sealed from
//! everyone else, and the Owner opens it"), the undo-send window's key, the role table's stored default, and a private
//! thread's people (design chapter 6). Second run: the mark is believed only from the Owner's signed move, a change is an
//! entry in the vault's list of changes, a signed change counts under the Owner's Grant that names the key, one item of a
//! family of keys is read and set, and a mover from outside a private thread is answered five facts and never its roster.

use crate::Gate;
use crate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use crate::core_body::part_a::scope::{
    ADD_TO_ROOM, ADD_TO_THREAD, MAKE_ROOM, Nothing as ScopeNothing, REMOVE_FROM_THREAD, RoomAdd,
    START_THREAD, ThreadAdd, ThreadMember, ThreadSeen,
};
use crate::core_body::part_a::setting::{
    CLEAR, Change, ItemKey, LIST_ITEM, MOVE_MARK, MarkMove, READ, READ_ITEM, SET, Slot, SlotValue,
    ValueInForce,
};
use crate::core_body::part_b::{grant as grant_verbs, people as people_verbs};
use crate::open::{OpenArgs, Start, StoreAt};
use crate::types::{
    ActHeader, CallAnswer, CallId, CallReq, CommitPlan, Origin, Ports, Receipt, ReceiptEnd, Times,
};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, powers, roles};
use core_decls::setting::{SetBy, Value};
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantKind, Reach};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome,
    HookPoint, Pin, PlaceFrom, VerbDecl, Version,
};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::scope::{Axis, Moment, Place, level};
use core_rows::store::{Batch, Draft, View};
use core_scope::log::History;
use core_secret::{KeyHandle, Keystore};
use core_setting::{ChangeOf, ChangeRow, MarkRow, SettingPlace};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::sync::Arc;

mod model_routes;
mod role_presets;

const P: Purpose = Purpose::new("test.gate.joins_bodies");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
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

fn open_started(
    compiled: Vec<Declaration>,
    bodies: Vec<Arc<dyn CompiledBody + Send + Sync>>,
    start: Start,
) -> (Gate, tempfile::TempDir) {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let args = OpenArgs {
        store: StoreAt::Folder(folder.path().join("vault")),
        keystore: Keystore::open(&folder.path().join("keys")).expect("the keystore opens"),
        compiled,
        bodies,
        ports: Ports::default(),
        start,
        first_person: "Owner".to_string(),
        times: at(1_000),
    };
    (
        Gate::open(args).unwrap_or_else(|r| panic!("the vault opens: {r}")),
        folder,
    )
}

fn open_with(
    compiled: Vec<Declaration>,
    bodies: Vec<Arc<dyn CompiledBody + Send + Sync>>,
) -> Bench {
    let (gate, folder) = open_started(compiled, bodies, Start::OwnersKey);
    let owner = gate
        .signing_key
        .expect("start A signs with the Owner's key");
    Bench {
        gate,
        owner,
        _folder: folder,
    }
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
    fn call<T: Serialize>(
        &mut self,
        key: KeyHandle,
        name: &str,
        verb: Name,
        args: &T,
        place: Place,
        ms: u64,
    ) -> CallAnswer {
        self.call_raw(
            key,
            name,
            verb,
            postcard::to_allocvec(args).expect("a test value encodes"),
            place,
            ms,
        )
    }

    /// The same call with its arguments as the bytes they are (a declaration to install).
    fn call_raw(
        &mut self,
        key: KeyHandle,
        name: &str,
        verb: Name,
        args: Vec<u8>,
        place: Place,
        ms: u64,
    ) -> CallAnswer {
        let (t, call) = (at(ms), CallId::of(&[name.as_bytes()]));
        let message = self.gate.challenge_for(call, t).message();
        let presented = Presented::Key {
            key: self
                .gate
                .keystore
                .public(&key)
                .expect("the caller's key is held here"),
            signature: self
                .gate
                .keystore
                .sign(&key, core_people::proof::PURPOSE_CALLER_PROOF, &message)
                .expect("the caller's key signs"),
        };
        let from_input = self
            .gate
            .tables
            .verbs
            .get(&verb)
            .is_some_and(|e| e.decl.place == PlaceFrom::Input);
        let input = ActInput {
            place: from_input.then_some(place),
            args,
            ..ActInput::default()
        }
        .encode();
        self.gate.call(
            CallReq {
                call,
                verb,
                input,
                presented,
                for_whom: None,
                place,
            },
            t,
        )
    }

    /// A second person, a human: invited and accepted by the Owner, with a key of their own enrolled.
    fn person(&mut self, label: &str, ms: u64) -> (PersonId, KeyHandle) {
        let me = self.owner;
        let invite = people_verbs::InviteArgs {
            kind: PersonKind::Human,
            label: label.into(),
            lasts: 1_000_000,
            by_link: false,
            asks_account: false,
        };
        let invited: people_verbs::Invited = done_as(self.call(
            me,
            &format!("invite {label}"),
            people_verbs::INVITE,
            &invite,
            vault(),
            ms,
        ));
        done(self.call(
            me,
            &format!("accept {label}"),
            people_verbs::ACCEPT,
            &people_verbs::InvitationArgs {
                invitation: invited.invitation,
            },
            vault(),
            ms + 1,
        ));
        let key = self.gate.keystore.generate();
        let public = self.gate.keystore.public(&key).expect("the new key");
        let message = possession_message(
            self.gate.folded.vault.vault(),
            invited.person,
            public,
            KeyClass::Device,
        );
        let possession = self
            .gate
            .keystore
            .sign(&key, PURPOSE_KEY_POSSESSION, &message)
            .expect("the new key signs");
        let enrol = people_verbs::EnrolKeyArgs {
            person: invited.person,
            key: public,
            class: KeyClass::Device,
            possession: Some(possession),
        };
        // Card T10: a change of keys is a guarded act; the Owner's own is held for his one confirm.
        let enrolment = match self.call(
            me,
            &format!("enrol {label}"),
            people_verbs::ENROL_KEY,
            &enrol,
            vault(),
            ms + 2,
        ) {
            CallAnswer::Held { held, .. } => held,
            other => {
                panic!("the Owner's own change of keys was not held for his confirm: {other:?}")
            }
        };
        let confirmed = crate::walk::bench::confirm_held(
            &mut self.gate,
            &enrolment,
            at(ms + 2),
            |gate, a, t| {
                let call = CallId::of(&[format!("confirm the key of {label}").as_bytes()]);
                let message = gate.challenge_for(call, t).message();
                let presented = Presented::Key {
                    key: gate
                        .keystore
                        .public(&me)
                        .expect("the Owner's key is held here"),
                    signature: gate
                        .keystore
                        .sign(&me, core_people::proof::PURPOSE_CALLER_PROOF, &message)
                        .expect("the Owner's key signs"),
                };
                let input = ActInput {
                    args: postcard::to_allocvec(a).expect("a test value encodes"),
                    ..ActInput::default()
                }
                .encode();
                gate.call(
                    CallReq {
                        call,
                        verb: Name::new("checkin.answer"),
                        input,
                        presented,
                        for_whom: None,
                        place: vault(),
                    },
                    t,
                )
            },
        );
        assert!(confirmed.refused.is_empty(), "{:?}", confirmed.refused);
        (invited.person, key)
    }

    /// The Owner gives `holder` a Grant over the whole vault: a role or none, and `powers` named beside it.
    fn give(&mut self, name: &str, holder: Holder, role: Option<Name>, powers: &[Name], ms: u64) {
        let give = Give {
            holder,
            role,
            powers: powers.iter().cloned().collect(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        done(self.call(self.owner, name, grant_verbs::GIVE, &give, vault(), ms));
    }

    /// One call by a person whose own key this machine signs acts with for the length of the call (a signed act is
    /// signed by its actor's key; the bench's machine keeps the Owner's).
    fn call_signing<T: Serialize>(
        &mut self,
        key: KeyHandle,
        name: &str,
        verb: Name,
        args: &T,
        place: Place,
        ms: u64,
    ) -> CallAnswer {
        let kept = self.gate.signing_key.replace(key);
        let answer = self.call(key, name, verb, args, place, ms);
        self.gate.signing_key = kept;
        answer
    }

    /// The vault's list of changes of Settings.
    fn changes(&self) -> Vec<ChangeRow> {
        let rows = self
            .gate
            .store
            .snapshot()
            .scan(&core_setting::TABLE_CHANGE, b"");
        rows.into_iter()
            .map(|(_, row)| {
                row.read_in_form::<ChangeRow>()
                    .expect("an entry of the list of changes")
            })
            .collect()
    }

    /// How many asks the vault holds, open or settled: an act that is refused, or that goes under a standing Grant, adds none.
    fn asks(&self) -> usize {
        self.gate
            .store
            .snapshot()
            .scan(&core_checkin::TABLE_ASK, b"")
            .len()
    }

    fn stored_thread(&self, thread: Id) -> core_scope::thread::PrivateThread {
        let row = self
            .gate
            .store
            .snapshot()
            .get(&core_rows::store::RowKey::by_id(
                core_scope::TABLE_THREAD,
                thread,
            ))
            .expect("the thread's row");
        core_scope::thread::PrivateThread::from_bytes(&row.body).expect("the thread's row reads")
    }
}

const NOTES: Name = Name::new("joinnotes");
const NOTES_COUNT: Name = Name::new("joinnotes.count");

/// A pack with one read verb: how many of Memory's records its body is given through the narrowed view.
fn notes() -> Declaration {
    let mut d = Declaration::new(NOTES, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![VerbDecl::read(
        NOTES_COUNT,
        Name::new("joinnotes.nothing"),
        Name::new("joinnotes.count"),
    )];
    d
}

struct NotesBody;

impl CompiledBody for NotesBody {
    fn pin(&self) -> Pin {
        notes().pin()
    }
    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        view: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let n = view.scan(&core_rows::memory::TABLE_RECORD, b"").len() as u32;
        Ok(Answer {
            output: postcard::to_allocvec(&n).expect("a count encodes"),
            batch: Batch::new(),
            waits_on: None,
            ..Answer::default()
        })
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A commit of rows the test sets up outside any act (the pack's install and its verdict).
fn commit_rows(gate: &mut Gate, batch: Batch, t: Times) {
    let actor = Holder::machine(gate.machine);
    let header = ActHeader {
        call: CallId::of(&[b"set up", &t.recording.0.to_le_bytes()]),
        verb: Name::new("test.set_up"),
        actor,
        for_whom: actor,
        place: vault(),
        under: Vec::new(),
        origin: Origin::Host,
        proved: None,
    };
    let plan = CommitPlan {
        header,
        end: ReceiptEnd::Applied,
        word: None,
        batch,
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: Vec::new(),
        keep_answer: None,
    };
    crate::commit::commit_at(gate, plan, t).expect("the set-up rows land");
}

/// THE SEALED BAND. A row at the sealed band is given to a pack's body for the Owner, and for no holder of the read power
/// over the whole vault; that holder is still given the vault's other rows.
#[test]
fn a_sealed_row_is_read_by_the_owner_and_by_no_holder_of_a_vault_wide_read_grant() {
    let mut b = open_with(vec![notes()], vec![Arc::new(NotesBody)]);
    let (_, batch) = core_pack::install(&b.gate.store.snapshot(), &notes(), vault())
        .expect("the install's rows");
    commit_rows(&mut b.gate, batch, at(1_100));
    let verdict = core_pack::Verdict {
        hash: notes().content_hash(),
        passed: true,
    };
    let batch = core_pack::record_verdict(&b.gate.store.snapshot(), &NOTES, verdict, vault())
        .expect("the verdict's rows");
    commit_rows(&mut b.gate, batch, at(1_101));
    crate::open::rebuild_tables(&mut b.gate, at(1_102)).expect("the tables built again");
    let me = b.owner;
    let (member, member_key) = b.person("Member", 2_000);
    b.give(
        "read over the whole vault",
        Holder::person(member),
        None,
        &[powers::READ, NOTES_COUNT],
        2_100,
    );

    let record = |text: &str, origin: &str, level: u8| PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.into(),
        fields: BTreeMap::new(),
        source: core_rows::memory::Source::UserStated,
        level,
        written_from: Vec::new(),
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    };
    done(b.call(
        me,
        "a plain row",
        PUT_RECORD,
        &record("a plain word", "origin 1", level::PRIVATE),
        home(),
        2_200,
    ));
    done(b.call(
        me,
        "a sealed row",
        PUT_RECORD,
        &record("a sealed word", "origin 2", core_rows::scope::level::SEALED),
        home(),
        2_201,
    ));

    let owner_sees: u32 = done_as(b.call(me, "the owner counts", NOTES_COUNT, &(), home(), 2_300));
    assert_eq!(owner_sees, 2, "the Owner opens the sealed row");
    let holder_sees: u32 = done_as(b.call(
        member_key,
        "the holder counts",
        NOTES_COUNT,
        &(),
        home(),
        2_301,
    ));
    assert_eq!(
        holder_sees, 1,
        "the sealed row is sealed from a holder of the read power over the whole vault"
    );
}

/// A PRIVATE THREAD'S PEOPLE (design chapter 6: "anyone in the thread or the Owner or an Admin may add or remove
/// people"). The Owner and an Admin are not in the thread a member started. An Admin adds from now only, the Owner with
/// the full history, and either removes; each is answered the five facts they may see of the thread from outside (design
/// chapter 6, "The releases: a closed list"), never who is in it. A delegate of the Admin is an Admin only while the
/// Admin's own Grant stands: Grant's judgement on use says so.
#[test]
fn the_owner_and_an_admin_add_people_to_a_private_thread_they_are_not_in() {
    let mut b = open_with(Vec::new(), Vec::new());
    let me = b.owner;
    let (member, member_key) = b.person("Member", 2_000);
    let (guest, _) = b.person("Guest", 2_010);
    let (second_guest, _) = b.person("Second guest", 2_020);
    let (third_guest, _) = b.person("Third guest", 2_030);
    b.give(
        "the member's role",
        Holder::person(member),
        Some(roles::MEMBER),
        &[],
        2_100,
    );
    let room_place = Place {
        relationship: Axis::One(id("a room")),
        ..home()
    };
    let room: Id = done_as(b.call(
        me,
        "make a room",
        MAKE_ROOM,
        &ScopeNothing,
        room_place,
        2_200,
    ));
    done(b.call(
        me,
        "the member joins the room",
        ADD_TO_ROOM,
        &RoomAdd {
            room,
            who: member.0,
            history: History::Full,
            role: None,
        },
        room_place,
        2_210,
    ));
    // A thread has a place of its own: one that shares rows with its room's place is refused (Scope's rule), so the
    // thread's people can never be read as the room's.
    let inside_the_room = Place {
        facet: Axis::One(id("a private word")),
        ..room_place
    };
    assert_eq!(
        word(b.call_signing(
            member_key,
            "the member starts a thread inside the room",
            START_THREAD,
            &room,
            inside_the_room,
            2_290
        )),
        core_scope::words::THREAD_PLACE_IN_ROOM
    );
    let thread_place = Place {
        relationship: Axis::One(id("a private word")),
        ..home()
    };
    // A roster's move in a rooted vault is its mover's signed act, counted by the fold: each mover signs with their own key.
    let thread: Id = done_as(b.call_signing(
        member_key,
        "the member starts a thread",
        START_THREAD,
        &room,
        thread_place,
        2_300,
    ));
    let outside = |members: u64, changed: u64| ThreadSeen::FromOutside {
        thread,
        starter: member.0,
        started: Moment(2_300),
        changed: Moment(changed),
        members,
    };

    // An Admin of the vault who is not in the thread adds people, from now only: what an Admin may not read is not
    // theirs to hand on. (A person with no standing is told `scope.not_a_member`: the body's own test.)
    let (admin, admin_key) = b.person("Admin", 2_320);
    b.give(
        "the admin's role",
        Holder::person(admin),
        Some(roles::ADMIN),
        &[],
        2_330,
    );
    let guest_in = |history| ThreadAdd {
        thread,
        who: guest.0,
        history,
    };
    // Under shipped act powers, `admin` holds `scope.power.add_to_thread`; turning it off
    // via `grant.set_power` parks `History::Full` for Owner check-in while `History::FromNow`
    // continues to succeed under ordinary Admin standing.
    {
        use crate::core_body::part_b::act_switch::{
            DesiredPower, SET_POWER, SetPowerArgs, SwitchTarget, WHO_MAY, WhoMayAnswer, WhoMayArgs,
        };
        for (idx, verb) in [ADD_TO_THREAD, REMOVE_FROM_THREAD].into_iter().enumerate() {
            let who: WhoMayAnswer = done_as(b.call(
                me,
                &format!("who may {verb}"),
                WHO_MAY,
                &WhoMayArgs {
                    verb: Some(verb.clone()),
                },
                home(),
                2_340 + idx as u64 * 20,
            ));
            let observed = who
                .acts
                .iter()
                .find(|a| a.verb == verb)
                .and_then(|a| a.roles.iter().find(|r| r.role == roles::ADMIN))
                .map(|r| vec![r.switch.source_ref.clone()])
                .unwrap_or_default();
            done(b.call(
                me,
                &format!("turn off admin {verb} act power"),
                SET_POWER,
                &SetPowerArgs {
                    verb,
                    target: SwitchTarget::Role(roles::ADMIN),
                    reach: Reach::Vault,
                    desired: DesiredPower::Off,
                    observed,
                },
                home(),
                2_350 + idx as u64 * 20,
            ));
        }
    }
    assert!(matches!(
        b.call_signing(
            admin_key,
            "the admin hands on the full history",
            ADD_TO_THREAD,
            &guest_in(History::Full),
            thread_place,
            2_400
        ),
        CallAnswer::Held { .. }
    ));
    let seen: ThreadSeen = done_as(b.call_signing(
        admin_key,
        "the admin adds the guest from now",
        ADD_TO_THREAD,
        &guest_in(History::FromNow),
        thread_place,
        2_410,
    ));
    assert_eq!(
        seen,
        outside(2, 2_410),
        "the Admin is answered the five facts, never the roster"
    );
    let stored = b.stored_thread(thread).roster();
    let window = stored
        .member(&guest.0)
        .expect("the guest is in the stored thread")
        .window;
    assert!(
        !window.contains(Moment(2_409)) && window.contains(Moment(2_410)),
        "from now: nothing from before the add"
    );

    // The Owner, outside the thread too, adds with the full history and removes; the answer is the same five facts.
    let second_in = ThreadAdd {
        thread,
        who: second_guest.0,
        history: History::Full,
    };
    let seen: ThreadSeen = done_as(b.call(
        me,
        "the owner adds with the full history",
        ADD_TO_THREAD,
        &second_in,
        thread_place,
        2_420,
    ));
    assert_eq!(seen, outside(3, 2_420));
    assert!(
        b.stored_thread(thread)
            .roster()
            .member(&second_guest.0)
            .expect("the second guest is in")
            .window
            .contains(Moment(2_300))
    );
    let seen: ThreadSeen = done_as(b.call(
        me,
        "the owner removes the guest",
        REMOVE_FROM_THREAD,
        &ThreadMember {
            thread,
            who: guest.0,
        },
        thread_place,
        2_430,
    ));
    assert_eq!(seen, outside(2, 2_430));
    assert_eq!(
        b.stored_thread(thread).state_of(&guest.0),
        core_scope::thread::ThreadState::Out,
        "the removal is stored"
    );
    // Someone in the thread is answered its roster: the Owner, once the Owner has added themself.
    let owner = b.gate.folded.people.first_person().expect("the Owner");
    let owner_in = ThreadAdd {
        thread,
        who: owner.0,
        history: History::Full,
    };
    let seen: ThreadSeen = done_as(b.call(
        me,
        "the owner joins the thread",
        ADD_TO_THREAD,
        &owner_in,
        thread_place,
        2_440,
    ));
    assert!(matches!(seen, ThreadSeen::Roster(roster) if roster.members.len() == 3));

    // A delegate of the Admin is an Admin while the Admin's Grant stands. The delegate also holds the Admin role over
    // one world by a Grant of their own, which lets their move through the door and makes no Admin of the vault.
    let (helper, helper_key) = b.person("Helper", 2_500);
    let own = Give {
        holder: Holder::person(helper),
        role: Some(roles::ADMIN),
        powers: Default::default(),
        reach: Reach::At(home()),
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    done(b.call(
        me,
        "the helper's own role over one world",
        grant_verbs::GIVE,
        &own,
        vault(),
        2_505,
    ));
    let before = ThreadMember {
        thread,
        who: second_guest.0,
    };
    assert!(matches!(
        b.call_signing(
            helper_key,
            "the helper removes with no standing in the vault",
            REMOVE_FROM_THREAD,
            &before,
            thread_place,
            2_510
        ),
        CallAnswer::Held { .. }
    ));
    let delegate = Give {
        holder: Holder::person(helper),
        role: Some(roles::ADMIN),
        powers: Default::default(),
        reach: Reach::Vault,
        kind: GrantKind::Delegate {
            ends: Moment(1_000_000),
        },
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    done(b.call_signing(
        admin_key,
        "the admin delegates",
        grant_verbs::GIVE,
        &delegate,
        vault(),
        2_520,
    ));
    let third_in = ThreadAdd {
        thread,
        who: third_guest.0,
        history: History::FromNow,
    };
    let seen: ThreadSeen = done_as(b.call_signing(
        helper_key,
        "the delegate adds from now",
        ADD_TO_THREAD,
        &third_in,
        thread_place,
        2_530,
    ));
    assert_eq!(seen, outside(4, 2_530));
    // The Admin's Grant ends: the delegate's stored Grant still stands, and Grant's judgement on use gives it nothing.
    let parent = b
        .gate
        .folded
        .grant
        .standing_of(&Holder::person(admin))
        .into_iter()
        .find(|g| g.role == Some(roles::ADMIN))
        .expect("the Admin's Grant")
        .id;
    done(b.call(
        me,
        "the owner takes the admin's grant back",
        grant_verbs::TAKE_BACK,
        &TakeBack { grant: parent },
        vault(),
        2_600,
    ));
    assert!(
        b.gate
            .folded
            .grant
            .standing_of(&Holder::person(helper))
            .iter()
            .any(|g| g.role == Some(roles::ADMIN)),
        "the delegate's Grant is still stored as standing"
    );
    let removal = ThreadMember {
        thread,
        who: third_guest.0,
    };
    // After the parent ended, neither the delegate nor the former admin holds
    // `scope.power.remove_from_thread`, so each uncovered direct call enters Check-in instead of
    // executing; nothing is removed.
    assert_eq!(
        word(b.call_signing(
            helper_key,
            "the delegate removes after the parent ended",
            REMOVE_FROM_THREAD,
            &removal,
            thread_place,
            2_610
        )),
        crate::core_body::part_b::opening_request::words::OPENING_REQUEST_WAITS
    );
    assert!(matches!(
        b.call_signing(
            admin_key,
            "the former admin removes",
            REMOVE_FROM_THREAD,
            &removal,
            thread_place,
            2_620
        ),
        CallAnswer::Held { .. }
    ));
    assert_eq!(
        b.stored_thread(thread).state_of(&third_guest.0),
        core_scope::thread::ThreadState::In,
        "nothing was removed"
    );
}

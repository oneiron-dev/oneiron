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

/// THE MARK OF A SETTING. A normal key is changed under the ordinary Grant for Settings. Once the Owner moves the key's
/// mark to risky (a row of `setting.mark`: an entry in the list of changes), a person who is no Owner cannot set or clear
/// it, whatever ordinary power they hold; with a Grant of the Owner's that names the key they can; after that Grant is
/// taken back they cannot; the Owner always can. Nobody but the Owner moves a mark. Both paths: a row (a `sync: install` key)
/// and a signed act (a vault's key in a rooted vault).
///
/// AT THE DOOR (card T10, card T15): who may change the key is judged before the wait. The member with no Grant that
/// names the key is refused with `setting.risky_needs_owner` and NO ask is opened; under the Owner's Grant that names
/// the key (the power `setting.key.<key>`) the change is applied and asks nobody: the Grant is the standing yes; the
/// Owner's own change of a risky key is applied at once, with no confirm: "Two of the Owner's own acts take no
/// confirm: switching off the Owner's own guard, and the Owner's own export" (card T10).
/// Old fix GA21: what an act reaches is read through one door at every stage (the first judgement, the hold, the resume), so its effect is classified the same each time.
#[test]
fn a_risky_setting_is_changed_by_the_owner_or_under_a_grant_of_the_owners_that_names_it_and_the_owner_moves_the_mark()
 {
    let mut b = open_with(Vec::new(), Vec::new());
    let me = b.owner;
    let (member, member_key) = b.person("Member", 2_000);
    let member = Holder::person(member);
    // A member, whose own work is not asked about, with the ordinary powers over Settings named beside the role.
    b.give(
        "the ordinary powers",
        member,
        Some(roles::MEMBER),
        &[SET, CLEAR, MOVE_MARK],
        2_100,
    );

    // The row's path: a key that never travels is a row in a rooted vault too. The home pick starts risky (it can end
    // with data that has no other copy), so the Owner first relaxes it into a normal Setting; he turns it back below.
    let key = core_machine::settings::KEY_HOME_PICK;
    done(b.call(
        me,
        "the owner relaxes the mark",
        MOVE_MARK,
        &MarkMove {
            key: key.clone(),
            to: SetBy::Normal,
        },
        vault(),
        2_150,
    ));
    let slot = SettingPlace::Machine(b.gate.machine);
    let set = SlotValue {
        key: key.clone(),
        place: slot,
        value: Value::Bool(false),
    };
    done(b.call(
        member_key,
        "member sets a normal key",
        SET,
        &set,
        vault(),
        2_200,
    ));

    let (output, receipt) = done(b.call(
        me,
        "the owner marks it risky",
        MOVE_MARK,
        &MarkMove {
            key: key.clone(),
            to: SetBy::Risky,
        },
        vault(),
        2_300,
    ));
    assert_eq!(
        postcard::from_bytes::<SetBy>(&output).expect("the mark"),
        SetBy::Risky
    );
    assert_eq!(
        (receipt.verb.clone(), receipt.end),
        (MOVE_MARK, ReceiptEnd::Applied),
        "the move has its receipt"
    );
    // The vault is rooted: the move is the Owner's signed act, held by Setting's fold; the mark's row is the fold's view,
    // and the move is an entry in the list of changes.
    assert_eq!(
        b.gate.folded.setting.mark(&key),
        Some(SetBy::Risky),
        "the fold holds the Owner's signed move"
    );
    let row = b
        .gate
        .store
        .snapshot()
        .get(&core_setting::mark_row_key(&key))
        .expect("the fold wrote the mark's row");
    assert_eq!(
        row.read_in_form::<MarkRow>().expect("the mark's row"),
        MarkRow {
            key: key.clone(),
            set_by: SetBy::Risky
        }
    );
    let moved = ChangeOf::Mark {
        from: SetBy::Normal,
        to: SetBy::Risky,
    };
    assert_eq!(
        b.changes()
            .iter()
            .filter(|c| c.key == key && c.of == moved)
            .count(),
        1,
        "the move is listed once"
    );

    // The same move again changes nothing: one entry stays.
    let version = row.version();
    done(b.call(
        me,
        "the same move again",
        MOVE_MARK,
        &MarkMove {
            key: key.clone(),
            to: SetBy::Risky,
        },
        vault(),
        2_310,
    ));
    assert_eq!(
        b.gate
            .store
            .snapshot()
            .get(&core_setting::mark_row_key(&key))
            .map(|r| r.version()),
        Some(version)
    );
    assert_eq!(
        b.changes()
            .iter()
            .filter(|c| c.key == key && c.of == moved)
            .count(),
        1,
        "and one entry stays in the list"
    );

    let back = MarkMove {
        key: key.clone(),
        to: SetBy::Normal,
    };
    let asks_before = b.asks();
    assert_eq!(
        word(b.call(
            member_key,
            "member moves the mark",
            MOVE_MARK,
            &back,
            vault(),
            2_400
        )),
        core_setting::words::MARK_NEEDS_OWNER
    );
    // The home pick has no order, so every change of it reads as a loosening and reaches the key's guard (card T15);
    // the wait further down has an order, and the member's set of the longest wait, a tightening, is refused the same.
    assert_eq!(
        word(b.call(
            member_key,
            "member sets a risky key",
            SET,
            &set,
            vault(),
            2_410
        )),
        core_setting::words::RISKY_NEEDS_OWNER
    );
    let clear = Slot {
        key: key.clone(),
        place: slot,
    };
    assert_eq!(
        word(b.call(
            member_key,
            "member clears a risky key",
            CLEAR,
            &clear,
            vault(),
            2_420
        )),
        core_setting::words::RISKY_NEEDS_OWNER
    );
    assert_eq!(
        b.asks(),
        asks_before,
        "a change the member may not make is refused at the door: no ask is opened"
    );

    // The Grant names the key by the power `setting.key.<key>` (Grant's `setting_key_power`).
    let names_key =
        core_grant::judge::setting_key_power(&key).expect("the power that names the key");
    b.give(
        "the owner's grant that names the key",
        member,
        None,
        std::slice::from_ref(&names_key),
        2_500,
    );
    let named = b
        .gate
        .folded
        .grant
        .standing_of(&member)
        .into_iter()
        .find(|g| g.powers.contains(&names_key))
        .expect("the Grant that names the key")
        .id;
    done(b.call(
        member_key,
        "member sets it under the grant",
        SET,
        &set,
        vault(),
        2_510,
    ));
    done(b.call(
        member_key,
        "member clears it under the grant",
        CLEAR,
        &clear,
        vault(),
        2_520,
    ));
    assert_eq!(
        b.asks(),
        asks_before,
        "under the Owner's Grant that names the key the change asks nobody"
    );
    // The list of changes names the Grant each of the two was made under; the member's first set, of a normal key, names none.
    let of_values: Vec<Option<Id>> = b
        .changes()
        .iter()
        .filter(|c| c.key == key && matches!(c.of, ChangeOf::Value { .. }))
        .map(|c| c.under)
        .collect();
    assert_eq!(
        of_values.iter().filter(|u| **u == Some(named.0)).count(),
        2,
        "{of_values:?}"
    );
    assert_eq!(
        of_values.iter().filter(|u| u.is_none()).count(),
        1,
        "{of_values:?}"
    );
    done(b.call(
        me,
        "the owner takes it back",
        grant_verbs::TAKE_BACK,
        &TakeBack { grant: named },
        vault(),
        2_600,
    ));
    assert_eq!(
        word(b.call(
            member_key,
            "member sets it after the take-back",
            SET,
            &set,
            vault(),
            2_610
        )),
        core_setting::words::RISKY_NEEDS_OWNER
    );
    // The Owner's own change of a risky key that reaches its guard: applied at once, no confirm, no ask.
    done(b.call(me, "the owner sets it", SET, &set, vault(), 2_620));
    assert_eq!(
        b.asks(),
        asks_before,
        "the Owner's own relaxing of a risky Setting takes no confirm (card T10)"
    );

    // The signed act's path: a vault's key in a rooted vault.
    let wait = crate::tables::keys::RECOVERY_WAIT_MS;
    done(b.call(
        me,
        "the owner marks the wait risky",
        MOVE_MARK,
        &MarkMove {
            key: wait.clone(),
            to: SetBy::Risky,
        },
        vault(),
        2_700,
    ));
    let longest = SlotValue {
        key: wait.clone(),
        place: SettingPlace::Vault,
        value: Value::Int(crate::tables::RECOVERY_WAIT_LONGEST_MS),
    };
    assert_eq!(
        word(b.call(
            member_key,
            "member sets the wait",
            SET,
            &longest,
            vault(),
            2_710
        )),
        core_setting::words::RISKY_NEEDS_OWNER
    );
    assert_eq!(
        b.asks(),
        asks_before,
        "a tightening of a risky key by the member is refused at the door too"
    );
    // A row of `setting.mark` that no signed move of the Owner's stands behind is nobody's word: the key stays risky.
    let planted = MarkRow {
        key: wait.clone(),
        set_by: SetBy::Normal,
    };
    let draft = Draft::in_form(
        core_setting::mark_row_key(&wait),
        core_setting::KIND_MARK,
        core_setting::store_place(&SettingPlace::Vault),
        &planted,
    )
    .expect("a mark's row");
    commit_rows(&mut b.gate, Batch::new().put(draft), at(2_711));
    assert_eq!(
        word(b.call_signing(
            member_key,
            "member sets the wait over a planted row",
            SET,
            &longest,
            vault(),
            2_712
        )),
        core_setting::words::RISKY_NEEDS_OWNER
    );

    // Under the Owner's Grant that names the key, the member's signed change counts in full on the fold: it is in force.
    let names_wait =
        core_grant::judge::setting_key_power(&wait).expect("the power that names the wait");
    b.give(
        "the owner's grant that names the wait",
        member,
        None,
        std::slice::from_ref(&names_wait),
        2_720,
    );
    let named = b
        .gate
        .folded
        .grant
        .standing_of(&member)
        .into_iter()
        .find(|g| g.powers.contains(&names_wait))
        .expect("the Grant that names the wait")
        .id;
    let change: Change = done_as(b.call_signing(
        member_key,
        "member sets the wait under the grant",
        SET,
        &longest,
        vault(),
        2_730,
    ));
    assert!(
        change.signed,
        "a vault's key in a rooted vault changes by a signed act"
    );
    let now: ValueInForce = done_as(b.call(me, "the wait is read", READ, &wait, vault(), 2_740));
    assert_eq!(
        now.value, longest.value,
        "the member's signed change under the Owner's Grant is in force"
    );
    assert!(
        b.changes()
            .iter()
            .any(|c| c.key == wait && c.under == Some(named.0)),
        "and the list names the Grant"
    );
    done(b.call(
        me,
        "the owner takes the wait's grant back",
        grant_verbs::TAKE_BACK,
        &TakeBack { grant: named },
        vault(),
        2_750,
    ));
    let default = SlotValue {
        value: Value::Int(crate::tables::RECOVERY_WAIT_DEFAULT_MS),
        ..longest.clone()
    };
    assert_eq!(
        word(b.call_signing(
            member_key,
            "member sets the wait after the take-back",
            SET,
            &default,
            vault(),
            2_760
        )),
        core_setting::words::RISKY_NEEDS_OWNER
    );
    let change: Change =
        done_as(b.call(me, "the owner sets the wait", SET, &default, vault(), 2_770));
    assert!(change.signed);
    let now: ValueInForce =
        done_as(b.call(me, "the wait is read again", READ, &wait, vault(), 2_780));
    assert_eq!(now.value, default.value);

    // A normal key of the vault: the member's signed change counts under the power to set, as the act knew the Grants.
    let window = SlotValue {
        key: core_setting::KEY_UNDO_SEND_WINDOW_MS,
        place: SettingPlace::Vault,
        value: Value::Int(5_000),
    };
    done(b.call_signing(
        member_key,
        "member sets a normal key of the vault",
        SET,
        &window,
        vault(),
        2_800,
    ));
    let now: ValueInForce =
        done_as(b.call(me, "the window is read", READ, &window.key, vault(), 2_810));
    assert_eq!(now.value, window.value);
}

/// THE ROOTING KEEPS THE MARKS. With no root a mark the Owner moved is a row of the one machine. The rooting signs it as
/// the Owner's move, before the batch of values, so Setting's fold holds it: the key is risky after the rooting as before,
/// and the value set under that mark is in force.
#[test]
fn the_rooting_signs_the_marks_the_vault_holds_as_the_owners_moves() {
    let (mut gate, folder) = open_started(Vec::new(), Vec::new(), Start::NoRootYet);
    // A key that is declared normal: the recovery wait is declared risky since card T24, so the vault would hold no
    // mark row of the Owner's for it. The names below keep the test's first wording.
    let wait = core_setting::KEY_UNDO_SEND_WINDOW_MS;
    let longest = SlotValue {
        key: wait.clone(),
        place: SettingPlace::Vault,
        value: Value::Int(9_000),
    };
    fn one_machine<T: Serialize>(
        gate: &mut Gate,
        name: &str,
        verb: Name,
        args: &T,
        ms: u64,
    ) -> CallAnswer {
        let input = ActInput {
            args: postcard::to_allocvec(args).expect("a test value encodes"),
            ..ActInput::default()
        }
        .encode();
        gate.call(
            CallReq {
                call: CallId::of(&[name.as_bytes()]),
                verb,
                input,
                presented: Presented::OneMachine,
                for_whom: None,
                place: vault(),
            },
            at(ms),
        )
    }
    done(one_machine(
        &mut gate,
        "mark the wait risky",
        MOVE_MARK,
        &MarkMove {
            key: wait.clone(),
            to: SetBy::Risky,
        },
        1_100,
    ));
    let change: Change = done_as(one_machine(&mut gate, "set the wait", SET, &longest, 1_200));
    assert!(
        !change.signed && !gate.folded.rooted,
        "with no root the move and the change are rows"
    );

    gate.root(Start::OwnersKey, at(2_000))
        .expect("the rooting lands");
    assert_eq!(
        gate.folded.setting.mark(&wait),
        Some(SetBy::Risky),
        "the fold holds the mark as the Owner's signed move"
    );
    let owner = gate
        .signing_key
        .expect("the rooting leaves the Owner's key");
    let mut b = Bench {
        gate,
        owner,
        _folder: folder,
    };
    let now: ValueInForce = done_as(b.call(owner, "the wait is read", READ, &wait, vault(), 2_100));
    assert_eq!(
        now.value, longest.value,
        "the value set under the mark is in force after the rooting"
    );
    let (member, member_key) = b.person("Member", 2_200);
    b.give(
        "the ordinary powers",
        Holder::person(member),
        Some(roles::MEMBER),
        &[SET],
        2_300,
    );
    let default = SlotValue {
        value: Value::Int(5_000),
        ..longest
    };
    assert_eq!(
        word(b.call_signing(
            member_key,
            "member sets the wait",
            SET,
            &default,
            vault(),
            2_400
        )),
        core_setting::words::RISKY_NEEDS_OWNER
    );
}

/// ONE ITEM OF A FAMILY OF KEYS (cards T28, T30): a line's cap is a value at the line's item. It is set only for a line
/// that exists, and read for the item; the vault's own value is untouched.
#[test]
fn a_value_at_an_item_is_set_for_an_item_that_exists_and_read_for_that_item() {
    let mut b = open_with(Vec::new(), Vec::new());
    let me = b.owner;
    let owner = b.gate.folded.people.first_person().expect("the Owner");
    let spec = core_line::LineSpec {
        payer: owner.0,
        unit: core_line::Unit::new(core_line::UnitClass::Credit, Name::new("test.credit")),
        place: home(),
        issuer: Some(core_machine::MachineId(b.gate.machine)),
    };
    let line: core_line::LineId = done_as(b.call(
        me,
        "open a line",
        Name::new("line.open"),
        &spec,
        vault(),
        2_000,
    ));
    let key = core_line::KEY_CAP;
    let cap = |item: Id| SlotValue {
        key: core_line::KEY_CAP,
        place: SettingPlace::Item(item),
        value: Value::Int(700),
    };
    assert_eq!(
        word(b.call(
            me,
            "a cap at no line",
            SET,
            &cap(id("no such line")),
            vault(),
            2_100
        )),
        core_line::words::NO_SUCH_LINE
    );
    done(b.call(me, "a cap at the line", SET, &cap(line.0), vault(), 2_110));
    let at_the_line: ValueInForce = done_as(b.call(
        me,
        "read at the line",
        READ_ITEM,
        &ItemKey {
            key: key.clone(),
            item: line.0,
        },
        vault(),
        2_120,
    ));
    assert_eq!(
        (at_the_line.value, at_the_line.source),
        (
            Value::Int(700),
            core_setting::Source::Row(SettingPlace::Item(line.0))
        )
    );
    let listed: Vec<ValueInForce> =
        done_as(b.call(me, "list at the line", LIST_ITEM, &line.0, vault(), 2_125));
    assert!(
        listed
            .iter()
            .any(|v| v.key == key && v.value == Value::Int(700)),
        "the list for the item holds the item's value"
    );
    let at_the_vault: ValueInForce =
        done_as(b.call(me, "read at the vault", READ, &key, vault(), 2_130));
    assert_eq!(
        at_the_vault.value,
        Value::Absent,
        "no line has a cap until one is switched on at its item"
    );
}

/// The undo-send window (design `PQ6`): the key Setting declares is in the Gate's tables, off by default.
#[test]
fn the_undo_send_window_is_a_setting_of_the_vault_and_off_by_default() {
    let mut b = open_with(Vec::new(), Vec::new());
    let window: ValueInForce = done_as(b.call(
        b.owner,
        "read the window",
        READ,
        &core_setting::KEY_UNDO_SEND_WINDOW_MS,
        vault(),
        2_000,
    ));
    assert_eq!(window.value, Value::Int(0));
}

/// THE ROLE TABLE'S DEFAULT. A stored default that names a power twice does not fit the key, and Setting reads it as
/// unreadable. The folded role table is then the strictest (no role holds a power), not the stored value mended in silence.
#[test]
fn a_stored_default_of_the_role_table_that_does_not_fit_the_key_folds_as_the_strictest() {
    let mut b = open_with(Vec::new(), Vec::new());
    assert_eq!(
        b.gate.folded.role_value(),
        &core_grant::default_role_table(),
        "the accepted default is in force"
    );
    let Value::Map(mut rows) = core_grant::default_role_table() else {
        panic!("the role table is a map")
    };
    let Some(Value::List(powers)) = rows.values_mut().next() else {
        panic!("a role's powers are a list")
    };
    powers.push(powers[0].clone());
    let key = core_grant::KEY_ROLE_TABLE;
    let row = core_setting::DefaultRow {
        key: key.clone(),
        value: Value::Map(rows),
    };
    let draft = Draft::of(
        core_setting::default_row_key(&key),
        core_setting::KIND_DEFAULT,
        core_setting::store_place(&SettingPlace::Vault),
        &row,
    );
    commit_rows(&mut b.gate, Batch::new().put(draft), at(1_100));
    // The fold reads the role table again after a Setting act.
    let window = SlotValue {
        key: core_setting::KEY_UNDO_SEND_WINDOW_MS,
        place: SettingPlace::Vault,
        value: Value::Int(10_000),
    };
    done(b.call(b.owner, "a setting act", SET, &window, vault(), 2_000));
    assert_eq!(
        b.gate.folded.role_value(),
        &Value::Map(BTreeMap::new()),
        "no role holds a power"
    );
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
    assert_eq!(
        word(b.call_signing(
            admin_key,
            "the admin hands on the full history",
            ADD_TO_THREAD,
            &guest_in(History::Full),
            thread_place,
            2_400
        )),
        core_scope::words::FULL_HISTORY_FROM_OUTSIDE
    );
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
    assert_eq!(
        word(b.call_signing(
            helper_key,
            "the helper removes with no standing in the vault",
            REMOVE_FROM_THREAD,
            &before,
            thread_place,
            2_510
        )),
        core_scope::words::NOT_A_MEMBER
    );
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
    assert_eq!(
        word(b.call_signing(
            helper_key,
            "the delegate removes after the parent ended",
            REMOVE_FROM_THREAD,
            &removal,
            thread_place,
            2_610
        )),
        core_scope::words::NOT_A_MEMBER
    );
    assert_eq!(
        word(b.call_signing(
            admin_key,
            "the former admin removes",
            REMOVE_FROM_THREAD,
            &removal,
            thread_place,
            2_620
        )),
        core_grant::words::MISSING_POWER
    );
    assert_eq!(
        b.stored_thread(thread).state_of(&third_guest.0),
        core_scope::thread::ThreadState::In,
        "nothing was removed"
    );
}

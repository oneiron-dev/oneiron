//! The care pack in a real, rooted vault through the base host and the real Gate (`proofs-host`): the pack is
//! compiled into the build with no body (`Build::with_declaration`) and installed by the Owner with the core's own
//! verb. One test per sentence of the gate that can pass on the core as it is (the brief's section 6), named as the
//! sentence; the sentences that wait are NOT PASSED in `NOTES.md` with their needs, and have no test here.

use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput, PUT_ENTITY, PutEntityInput, READ_DOCUMENT, READ_ROW, SeenRow};
use core_gate::core_body::part_a::setting::{READ, SET, ValueInForce};
use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, HolderKind, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityBody, EntityId, Source};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::RowKey;
use core_setting::SettingPlace;
use pack_companion_care::{PACK, declaration, fields, keys, kinds};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::Serialize;
use serde::de::DeserializeOwned;

const DAY_MS: i64 = 86_400_000;

/// Every key with its declared default.
fn defaults() -> [(Name, Value); 6] {
    [
        (keys::ON, Value::Bool(false)),
        (keys::EVERY, Value::Int(DAY_MS)),
        (keys::DENSE_AT, Value::Int(50)),
        (keys::SIZE_COMPACT, Value::Int(60)),
        (keys::SIZE_TEXT, Value::Int(200)),
        (keys::SIZE_NARRATIVE, Value::Int(1200)),
    ]
}

/// The pack compiled into the build with no body and installed by the Owner: nothing by hand.
fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_declaration(declaration()));
    vault.install(&declaration());
    vault
}

fn log_place() -> Place {
    core_vault::log::log_place()
}

/// The Owner's read of a key in force for himself.
fn owner_reads(vault: &mut Vault, key: &Name) -> ValueInForce {
    vault.owner(READ, key, log_place())
}

/// A person's read of a key in force for themselves, signed by their own device.
fn person_reads(vault: &mut Vault, person: &LetIn, key: &Name) -> ValueInForce {
    decode(&done(vault.call_signed(&person.key, READ, key, log_place()), &READ).0)
}

/// Two members, each given the ordinary Grant for Settings (`setting.set`, and `memory.read`, the power of
/// `setting.read`; reach the vault) by the Owner with the core's own verb, and the Owner's row that lets reversible
/// work go unasked. The member role alone does not give `setting.set` (need G82): the set-up of the core's own proof
/// of G194, with the read added so that a person reads their own value in force.
fn two_members_who_may_set(vault: &mut Vault) -> (LetIn, LetIn) {
    let (first, second) = (vault.let_in("a first member", None), vault.let_in("a second member", None));
    for person in [first.person, second.person] {
        vault.give(Holder::person(person), None, &[SET, powers::READ], Reach::Vault);
    }
    vault.never_ask_for_reversible_work();
    (first, second)
}

/// The sentence 6.1: the pack is installed with no body; its kind and its six keys are in force, each at its default
/// with the NORMAL mark; no verb, job or hook of the name `care` exists (a call of each name the pack declares is
/// `gate.no_such_verb`, and the tick after the install runs nothing of the pack's).
#[test]
fn the_pack_is_installed_with_no_body_its_kind_and_six_keys_are_in_force_and_no_verb_job_or_hook_of_care_exists() {
    let mut vault = Vault::open(Build::default().with_declaration(declaration()));
    let install = vault.install(&declaration());
    assert!(install.refused.is_empty(), "the install refused nothing: {:?}", install.refused);
    for (key, default) in defaults() {
        let read = owner_reads(&mut vault, &key);
        assert_eq!(read.value, default, "{key} is in force at its default");
        assert_eq!(read.mark.map(|m| m.is_normal()), Some(true), "{key} is NORMAL");
    }
    // The kind is in force: the core's own Memory verb takes an entity of it (a kind not declared is refused there).
    let profile: RowKey = owner_memory(&mut vault, PUT_ENTITY, &put(b"in-force", Default::default()));
    assert_eq!(read_entity(&mut vault, &profile).kind, kinds::PROFILE);
    let undeclared = vault.owner_frame(PUT_ENTITY, memory_frame(&PutEntityInput { kind: Name::new("care.anchor"), ..put(b"x", Default::default()) }), home());
    assert_eq!(refused(undeclared).word, core_gate::core_body::part_a::words::UNKNOWN_KIND, "a kind the pack does not declare is no kind");
    for name in std::iter::once(kinds::PROFILE).chain(defaults().map(|(key, _)| key)) {
        let called = vault.owner_answer(name.clone(), &(), log_place());
        assert_eq!(refused(called).word, core_gate::words::NO_SUCH_VERB, "{name} is no verb");
    }
    let ticks = vault.tick_reports(4);
    assert!(ticks.iter().all(|t| t.refused.is_empty()), "a tick refuses nothing of a pack with no body");
    assert_nothing_of_the_pack(&ticks.into_iter().flat_map(|t| t.receipts).collect::<Vec<_>>());
}

/// No receipt names a verb of the pack's, and none is an act of a pack (the care pack has no act to start).
fn assert_nothing_of_the_pack(receipts: &[core_gate::types::Receipt]) {
    for receipt in receipts {
        assert!(!receipt.verb.as_str().starts_with("care."), "no act of a care verb: {}", receipt.verb);
        assert_ne!(receipt.actor.kind, HolderKind::Pack, "no act of a pack's own: {}", receipt.verb);
    }
}

/// The sentence 6.4, its key part: the person switches `care.profile.on` at their own place, on and then off, and
/// reads it in force for themselves; another member cannot switch it for them, nor the Owner (ruling (a): the
/// person's own choice, the Owner's included); and no value at the vault switches anybody's profile on (the key sits
/// at the person's place alone).
#[test]
fn the_person_switches_care_profile_on_at_their_own_place_and_another_member_cannot_nor_the_owner() {
    let mut vault = vault();
    let (first, second) = two_members_who_may_set(&mut vault);
    let own = SettingPlace::Person(first.person.0);
    let on = vault.set_signed_at(Some(first.key), keys::ON, own, Value::Bool(true));
    assert!(matches!(&on, CallAnswer::Done { receipt, .. } if receipt.verb == SET), "the person's own switch lands: {on:?}");
    assert_eq!(person_reads(&mut vault, &first, &keys::ON).value, Value::Bool(true), "on is in force for the person");
    assert_eq!(person_reads(&mut vault, &second, &keys::ON).value, Value::Bool(false), "and for nobody else");
    assert_eq!(owner_reads(&mut vault, &keys::ON).value, Value::Bool(false), "not for the Owner either");

    let by_another = vault.set_signed_at(Some(second.key), keys::ON, own, Value::Bool(false));
    assert_eq!(refused(by_another).word, core_gate::commit::words::OUTSIDE_THE_PLACE, "another member cannot switch it");
    let by_the_owner = vault.set_signed_at(None, keys::ON, own, Value::Bool(false));
    assert_eq!(refused(by_the_owner).word, core_gate::commit::words::OUTSIDE_THE_PLACE, "nor the Owner");
    assert_eq!(person_reads(&mut vault, &first, &keys::ON).value, Value::Bool(true), "their tries changed nothing");

    let at_the_vault = vault.set_signed_at(None, keys::ON, SettingPlace::Vault, Value::Bool(true));
    assert_eq!(refused(at_the_vault).word, core_setting::words::PLACE_NOT_ADMITTED, "the key takes no value at the vault");
    assert_eq!(person_reads(&mut vault, &second, &keys::ON).value, Value::Bool(false), "nobody's profile is switched on for them");

    let off = vault.set_signed_at(Some(first.key), keys::ON, own, Value::Bool(false));
    assert!(matches!(off, CallAnswer::Done { .. }), "the person switches it off: {off:?}");
    assert_eq!(person_reads(&mut vault, &first, &keys::ON).value, Value::Bool(false));
}

/// CARE-Q1, reading C (the lead's ruling for this build): the declared default is off at every person's place; the
/// Owner's own "on" cannot be said in a declaration, so the Owner sets it once at his own place after the install.
/// It is then in force for him and for nobody else.
#[test]
fn the_owner_sets_his_own_profile_on_once_after_the_install_and_it_is_on_for_him_alone() {
    let mut vault = vault();
    let (member, _) = two_members_who_may_set(&mut vault);
    let owner = vault.owner_person();
    assert_eq!(owner_reads(&mut vault, &keys::ON).value, Value::Bool(false), "off until he sets it");
    let set = vault.set_signed_at(None, keys::ON, SettingPlace::Person(owner.0), Value::Bool(true));
    vault.done_or_confirmed(set, &SET);
    assert_eq!(owner_reads(&mut vault, &keys::ON).value, Value::Bool(true), "on for the Owner");
    assert_eq!(person_reads(&mut vault, &member, &keys::ON).value, Value::Bool(false), "and still off for a member");
}

/// The sentence 6.5, the pack's own part: after values are set (the person's own switch, the Owner's cadence and a
/// size), a close and a reopen, a tick owes nothing of this pack, and every key reads as before.
#[test]
fn after_a_close_and_a_reopen_a_tick_owes_nothing_of_this_pack_and_every_key_reads_as_before() {
    let mut vault = vault();
    let (first, second) = two_members_who_may_set(&mut vault);
    let on = vault.set_signed_at(Some(first.key), keys::ON, SettingPlace::Person(first.person.0), Value::Bool(true));
    assert!(matches!(on, CallAnswer::Done { .. }), "{on:?}");
    for (key, value) in [(keys::EVERY, Value::Int(2 * DAY_MS)), (keys::SIZE_NARRATIVE, Value::Int(800))] {
        let set = vault.set_signed(None, key, value);
        vault.done_or_confirmed(set, &SET);
    }
    let before: Vec<ValueInForce> = defaults().map(|(key, _)| owner_reads(&mut vault, &key)).into();
    assert_eq!((before[1].value.clone(), before[5].value.clone()), (Value::Int(2 * DAY_MS), Value::Int(800)), "the Owner's values are in force");

    vault.reopen();
    let ticks = vault.tick_reports(4);
    assert!(ticks.iter().all(|t| t.refused.is_empty()), "the ticks after the reopen refuse nothing");
    assert_nothing_of_the_pack(&ticks.into_iter().flat_map(|t| t.receipts).collect::<Vec<_>>());
    let after: Vec<ValueInForce> = defaults().map(|(key, _)| owner_reads(&mut vault, &key)).into();
    assert_eq!(after.iter().map(|r| (&r.value, r.mark)).collect::<Vec<_>>(), before.iter().map(|r| (&r.value, r.mark)).collect::<Vec<_>>(), "every key reads as before");
    assert_eq!(person_reads(&mut vault, &first, &keys::ON).value, Value::Bool(true), "the person's own switch holds");
    assert_eq!(person_reads(&mut vault, &second, &keys::ON).value, Value::Bool(false), "and is theirs alone");
}

/// The sentence 6.7: the pack declares no verb, no port and no outside request, so it reaches none of the four
/// losses; through the base host, a call of each name it declares is no verb, and its install asked for no Grant.
#[test]
fn the_pack_declares_no_verb_and_no_outside_request_and_reaches_none_of_the_four() {
    let d = declaration();
    assert!(d.verbs.is_empty() && d.requests.shapes.is_empty() && d.ports_offered.is_empty() && d.ports_filled.is_empty(), "no verb, no request, no port");
    assert!(d.grant_asked.powers.is_empty() && d.hears.is_empty(), "no Grant of its own, nothing heard");
    assert!(d.keys.iter().all(|k| k.set_by.is_normal()), "no key stands before a loss (ruling (a))");
    let mut vault = vault();
    for name in [kinds::PROFILE, Name::new("care.profile.make"), Name::new("care.profile.send")] {
        assert_eq!(refused(vault.owner_answer(name.clone(), &(), log_place())).word, core_gate::words::NO_SUCH_VERB, "{name}");
    }
    assert_eq!(PACK, d.name);
}

// The prototype of what today's core does for the sentence 6.2 (NOT sentence 6.2: two acts are not the one batch the
// sentence asks for, and the writer is the Owner, not the Dreamer; need CORE-WRITES-PACK-ROWS).

/// A place of the vault's for content rows.
fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("care.tests"), &[b"home"]))
}

/// The frame of one of Memory's own verbs: the verb reads its place from the input.
fn memory_frame<T: Serialize>(args: &T) -> ActInput {
    ActInput { place: Some(home()), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

fn owner_memory<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T) -> O {
    decode(&done(vault.owner_frame(verb.clone(), memory_frame(args), home()), &verb).0)
}

fn put(origin: &[u8], fields: std::collections::BTreeMap<String, String>) -> PutEntityInput {
    PutEntityInput { kind: kinds::PROFILE, origin: origin.to_vec(), label: "a profile".into(), fields, level: level::PRIVATE, written_from: Vec::new() }
}

/// The Owner's read of an entity through Memory's own read (a read acts at the call's place).
fn read_entity(vault: &mut Vault, key: &RowKey) -> EntityBody {
    let seen: Option<SeenRow> = vault.owner(READ_ROW, key, home());
    seen.expect("the profile is shown to the Owner").row.read().expect("an entity's row reads as an entity")
}

/// PROTOTYPE of 6.2 (not the sentence): the Owner puts an entity of kind `care.profile` with the two short readings
/// as fields, then writes the long reading as its document, in the core's two Memory verbs (`memory.put_entity`,
/// `memory.edit_document`). The row reads back with its fields and its document; the Owner's erase of it then leaves
/// none of its words in any table of the vault.
#[test]
fn prototype_of_a_profile_put_and_its_reading_written_in_the_cores_two_memory_verbs() {
    let mut vault = vault();
    let readings = [(fields::COMPACT, "kestrel-compact"), (fields::TEXT, "kestrel-text"), (fields::STATE, fields::states::FRESH)];
    let profile: RowKey = owner_memory(&mut vault, PUT_ENTITY, &put(b"person/facet/world", readings.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()));
    let entity = EntityId(Id::from_stored(&profile.key).expect("an entity's key is its id"));
    let edit = EditDocumentInput { entity, offset: 0, remove: 0, insert: "kestrel-narrative reading".into(), source: Source::UserStated, written_from: Vec::new() };
    let edited: RowKey = owner_memory(&mut vault, EDIT_DOCUMENT, &edit);
    assert_eq!(edited, profile, "the edit is of the same row");

    let body = read_entity(&mut vault, &profile);
    assert_eq!((body.kind.clone(), body.fields.get(fields::COMPACT).map(String::as_str), body.fields.get(fields::TEXT).map(String::as_str)), (kinds::PROFILE, Some("kestrel-compact"), Some("kestrel-text")));
    // A read acts at the call's place and names none in its input.
    let document: Option<String> = vault.owner(READ_DOCUMENT, &entity, home());
    assert_eq!(document.as_deref(), Some("kestrel-narrative reading"), "the long reading is its document");

    for word in [&b"kestrel-compact"[..], b"kestrel-narrative"] {
        assert!(!vault.tables_holding(word).is_empty(), "the words are stored before the erase");
        vault.reopen();
    }
    vault.erase(&profile, home());
    vault.ticks(8);
    for word in [&b"kestrel-compact"[..], b"kestrel-text", b"kestrel-narrative"] {
        assert_eq!(vault.tables_holding(word), Vec::<String>::new(), "no table holds a word of the erased profile");
        vault.reopen();
    }
}

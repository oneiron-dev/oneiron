//! The care pack in a real, rooted vault through the base host and the real Gate (`proofs-host`): the pack is
//! compiled into the build with no body (`Build::with_declaration`) and installed by the Owner with the core's own
//! verb. One test per sentence of the gate that can pass on the core as it is (the brief's section 6), named as the
//! sentence; the sentences that wait are NOT PASSED in `NOTES.md` with their needs, and have no test here.

use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput, PUT_ENTITY, PutEntityInput, READ_DOCUMENT, READ_ROW, STATE_CLAIM, SeenRow, StateClaimInput};
use core_gate::core_body::part_a::setting::{READ, SET, ValueInForce};
use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_grant::rows::{GrantRow, TABLE_GRANT};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, HolderKind, pack_holder, powers};
use core_pack_api::decls::people::PersonId;
use core_pack_api::decls::setting::Value;
use core_memory::shapes::TABLE_DOCUMENT;
use core_pack_api::rows::memory::{EntityBody, EntityId, Source, Stake, TABLE_ENTITY};
use core_pack_api::rows::scope::{Place, Window, level};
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

/// SET-UP, a stand-in for G82 (the person's own right to their key): the Owner gives two members `setting.set` and
/// `memory.read` (the power of `setting.read`) over the whole vault with the core's own verb, and writes his row
/// "reversible work never asks". A member holds neither by their role: without this give no person switches their
/// own `care.profile.on` today. The set-up of the core's own proof of G194, with the read added.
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

/// SET-UP, a stand-in for G82 (`two_members_who_may_set`): the Owner gave both members `setting.set` over the vault and
/// wrote "reversible work never asks". The sentence 6.4, its refusal half: with that give, the person's value lands at
/// their own place, on and then off, and is in force for them and nobody else; another member holding the same give
/// and the Owner are refused at the person's place (ruling (a)); no value at the vault switches anybody's profile on.
/// It does NOT prove "the person switches it": that waits for G82.
#[test]
fn with_setting_set_given_by_the_owner_the_persons_value_lands_at_their_own_place_and_another_member_and_the_owner_are_refused() {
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
/// It is then in force for him and for nobody else. SET-UP: the Owner's own set leans on no give; the member is
/// given `memory.read` alone, the power of `setting.read`, so that they read their own value in force.
#[test]
fn the_owner_sets_his_own_profile_on_once_after_the_install_and_it_is_on_for_him_alone() {
    let mut vault = vault();
    let member = vault.let_in("a member", None);
    vault.give(Holder::person(member.person), None, &[powers::READ], Reach::Vault);
    let owner = vault.owner_person();
    assert_eq!(owner_reads(&mut vault, &keys::ON).value, Value::Bool(false), "off until he sets it");
    let set = vault.set_signed_at(None, keys::ON, SettingPlace::Person(owner.0), Value::Bool(true));
    vault.done_or_confirmed(set, &SET);
    assert_eq!(owner_reads(&mut vault, &keys::ON).value, Value::Bool(true), "on for the Owner");
    assert_eq!(person_reads(&mut vault, &member, &keys::ON).value, Value::Bool(false), "and still off for a member");
}

/// The sentence 6.5, its first two clauses: after values are set (the person's own switch, the Owner's cadence and a
/// size) and a profile is written as the writer owes it (the writer is the Owner, not the Dreamer:
/// CORE-WRITES-PACK-ROWS), a close and a reopen, a tick owes nothing of this pack, every key reads as before, and the
/// profile's row and its document read equal to what they were. The replay clause waits for the Dreamer.
#[test]
fn after_a_close_and_a_reopen_a_tick_owes_nothing_of_this_pack_and_every_key_and_the_profile_read_as_before() {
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
    let claim = owner_states_claim(&mut vault, first.person, (b"claim/7", "avocet-claim"), home());
    let (profile, entity) = owner_writes_profile(&mut vault, b"read-as-before", "avocet", vec![claim]);
    let row_before = read_entity(&mut vault, &profile);
    let document_before: Option<String> = vault.owner(READ_DOCUMENT, &entity, home());
    assert_eq!(document_before.as_deref(), Some("avocet-narrative reading"), "the profile is written before the close");

    vault.reopen();
    let ticks = vault.tick_reports(4);
    assert!(ticks.iter().all(|t| t.refused.is_empty()), "the ticks after the reopen refuse nothing");
    assert_nothing_of_the_pack(&ticks.into_iter().flat_map(|t| t.receipts).collect::<Vec<_>>());
    let after: Vec<ValueInForce> = defaults().map(|(key, _)| owner_reads(&mut vault, &key)).into();
    assert_eq!(after.iter().map(|r| (&r.value, r.mark)).collect::<Vec<_>>(), before.iter().map(|r| (&r.value, r.mark)).collect::<Vec<_>>(), "every key reads as before");
    assert_eq!(person_reads(&mut vault, &first, &keys::ON).value, Value::Bool(true), "the person's own switch holds");
    assert_eq!(person_reads(&mut vault, &second, &keys::ON).value, Value::Bool(false), "and is theirs alone");
    assert_eq!(read_entity(&mut vault, &profile), row_before, "the profile's row reads as before");
    let document_after: Option<String> = vault.owner(READ_DOCUMENT, &entity, home());
    assert_eq!(document_after, document_before, "and its document");
}

/// The sentence 6.7: the pack declares no verb, no port and no outside request, so it reaches none of the four
/// losses; after its install through the base host, no Grant of the vault is held by the pack.
#[test]
fn the_pack_declares_no_verb_and_no_outside_request_and_its_install_leaves_it_holding_no_grant() {
    let d = declaration();
    assert!(d.verbs.is_empty() && d.requests.shapes.is_empty() && d.ports_offered.is_empty() && d.ports_filled.is_empty(), "no verb, no request, no port");
    assert!(d.keys.iter().all(|k| k.set_by.is_normal()), "no key stands before a loss (ruling (a))");
    let mut vault = vault();
    let grants: Vec<GrantRow> = vault.rows_of(&TABLE_GRANT);
    vault.reopen();
    assert!(!grants.is_empty(), "the vault's grants are read (the Owner's own stands)");
    let of_the_pack = pack_holder(&PACK);
    let held: Vec<&GrantRow> = grants.iter().filter(|row| matches!(row, GrantRow::Vault { grant, .. } if grant.holder == of_the_pack)).collect();
    assert_eq!(held, Vec::<&GrantRow>::new(), "the install gave the pack no Grant");
    assert!(vault.tables_holding(&of_the_pack.id.to_stored()).iter().all(|table| !table.starts_with("grant.")), "no row of Grant's names the pack as a holder");
}

// A profile written as the writer owes it, through the core's Memory verbs: the prototype of the sentence 6.2 (NOT
// the sentence: two acts are not the one batch it asks for, and the writer is the Owner, not the Dreamer; need
// CORE-WRITES-PACK-ROWS), and the halves of the sentences 3 and 6 that pass on the core as it is.

/// A place of the vault's for content rows.
fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("care.tests"), &[b"home"]))
}

/// Another place of the vault's, which a member given a reach at `home` does not reach.
fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("care.tests"), &[b"elsewhere"]))
}

/// The frame of one of Memory's own verbs: the verb reads its place from the input.
fn memory_frame<T: Serialize>(args: &T) -> ActInput {
    memory_frame_at(home(), args)
}

fn memory_frame_at<T: Serialize>(place: Place, args: &T) -> ActInput {
    ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

/// Memory's own kind of claim.
const CLAIM: Name = Name::new("memory.claim");

/// The Owner states one claim about `about` at `place` with the core's own verb: a source a profile is written from.
/// Its id is made from `origin`, never from its words.
fn owner_states_claim(vault: &mut Vault, about: PersonId, (origin, value): (&[u8], &str), place: Place) -> RowKey {
    let claim = StateClaimInput {
        kind: CLAIM,
        subject: EntityId(about.0),
        predicate: Name::new("care.tests_noted"),
        value: value.into(),
        holds: Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: origin.to_vec(),
    };
    decode(&done(vault.owner_frame(STATE_CLAIM, memory_frame_at(place, &claim), place), &STATE_CLAIM).0)
}

/// A person's row: Memory's entity under the person's id (People's `people.person`).
fn person_row(person: PersonId) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, person.0)
}

/// A profile as its writer owes it, written by the Owner at `home` in the core's two Memory verbs: an entity of
/// `care.profile` with the two short readings as fields, then the long reading as its document, a DERIVED reading
/// (`Source::Inferred`); both acts name `sources` in `written_from`. Each reading holds `words`.
fn owner_writes_profile(vault: &mut Vault, origin: &[u8], words: &str, sources: Vec<RowKey>) -> (RowKey, EntityId) {
    owner_writes_profile_at(vault, home(), origin, words, sources)
}

/// [`owner_writes_profile`] at `place`.
fn owner_writes_profile_at(vault: &mut Vault, place: Place, origin: &[u8], words: &str, sources: Vec<RowKey>) -> (RowKey, EntityId) {
    let readings = [(fields::COMPACT, format!("{words}-compact")), (fields::TEXT, format!("{words}-text")), (fields::STATE, fields::states::FRESH.into())];
    let input = PutEntityInput { written_from: sources.clone(), ..put(origin, readings.into_iter().map(|(k, v)| (k.to_string(), v)).collect()) };
    let profile: RowKey = owner_memory_at(vault, place, PUT_ENTITY, &input);
    let entity = EntityId(Id::from_stored(&profile.key).expect("an entity's key is its id"));
    let edit = EditDocumentInput { entity, offset: 0, remove: 0, insert: format!("{words}-narrative reading"), source: Source::Inferred, written_from: sources };
    let edited: RowKey = owner_memory_at(vault, place, EDIT_DOCUMENT, &edit);
    assert_eq!(edited, profile, "the edit is of the same row");
    (profile, entity)
}

/// What the Owner is shown of a row at `home` through Memory's own read.
fn owner_sees(vault: &mut Vault, key: &RowKey) -> Option<SeenRow> {
    vault.owner(READ_ROW, key, home())
}

/// What a member, signed by their own device, is shown of a row at `home` through Memory's own read.
fn member_sees(vault: &mut Vault, member: &LetIn, key: &RowKey) -> Option<SeenRow> {
    decode(&done(vault.call_signed(&member.key, READ_ROW, key, home()), &READ_ROW).0)
}

/// Where the three readings written with `words` sit before an erase (the guide's part 6: assert first where the
/// bytes sit, so that the scan after it is not blind): the two short readings in the profile's entity row, the long
/// one in its document's row.
fn assert_words_sit(vault: &mut Vault, words: &str) {
    for (reading, table) in [("compact", TABLE_ENTITY), ("text", TABLE_ENTITY), ("narrative", TABLE_DOCUMENT)] {
        let word = format!("{words}-{reading}");
        let tables = vault.tables_holding(word.as_bytes());
        vault.reopen();
        assert!(!tables.is_empty() && tables.iter().all(|t| t.starts_with(&format!("{table} "))), "{word} sits in {table} alone before the erase: {tables:?}");
    }
}

/// No table holds any of the three readings written with `words`: the scan of every stored row (the guide's part 6).
fn assert_no_word_of(vault: &mut Vault, words: &str) {
    for reading in ["compact", "text", "narrative"] {
        let word = format!("{words}-{reading}");
        assert_eq!(vault.tables_holding(word.as_bytes()), Vec::<String>::new(), "no table holds {word}");
        vault.reopen();
    }
}

fn owner_memory<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T) -> O {
    owner_memory_at(vault, home(), verb, args)
}

fn owner_memory_at<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, place: Place, verb: Name, args: &T) -> O {
    decode(&done(vault.owner_frame(verb.clone(), memory_frame_at(place, args), place), &verb).0)
}

fn put(origin: &[u8], fields: std::collections::BTreeMap<String, String>) -> PutEntityInput {
    PutEntityInput { kind: kinds::PROFILE, origin: origin.to_vec(), label: "a profile".into(), fields, level: level::PRIVATE, written_from: Vec::new() }
}

/// The Owner's read of an entity through Memory's own read (a read acts at the call's place).
fn read_entity(vault: &mut Vault, key: &RowKey) -> EntityBody {
    let seen: Option<SeenRow> = vault.owner(READ_ROW, key, home());
    seen.expect("the profile is shown to the Owner").row.read().expect("an entity's row reads as an entity")
}

/// PROTOTYPE of 6.2 (not the sentence): the Owner states a claim about a member and writes a profile from it as the
/// writer owes it (`owner_writes_profile`: the long reading is a derived document naming the claim). The row reads
/// back with its fields and its document; the Owner's erase of it then leaves none of its words in any table.
#[test]
fn prototype_of_a_profile_put_and_its_reading_written_in_the_cores_two_memory_verbs() {
    let mut vault = vault();
    let about = vault.let_in("a member", None);
    let claim = owner_states_claim(&mut vault, about.person, (b"claim/1", "kestrel-claim"), home());
    let (profile, entity) = owner_writes_profile(&mut vault, b"person/facet/world", "kestrel", vec![claim]);

    let body = read_entity(&mut vault, &profile);
    assert_eq!((body.kind.clone(), body.fields.get(fields::COMPACT).map(String::as_str), body.fields.get(fields::TEXT).map(String::as_str)), (kinds::PROFILE, Some("kestrel-compact"), Some("kestrel-text")));
    // A read acts at the call's place and names none in its input.
    let document: Option<String> = vault.owner(READ_DOCUMENT, &entity, home());
    assert_eq!(document.as_deref(), Some("kestrel-narrative reading"), "the long reading is its document");

    assert_words_sit(&mut vault, "kestrel");
    vault.erase(&profile, home());
    assert_no_word_of(&mut vault, "kestrel");
}

/// The sentence 6, its seal half, for a profile written through the core's Memory verbs (the writer is the Owner,
/// not the Dreamer: CORE-WRITES-PACK-ROWS): the profile names the claim it was made from; the Owner erases the claim;
/// the profile then reads as nothing to every reader, the Owner and a member who holds `memory.read` at its place
/// included, its document too, and no stored row holds a word of it.
#[test]
fn an_erase_of_a_claim_a_profile_was_written_from_leaves_the_profile_read_by_no_one_the_owner_included() {
    let mut vault = vault();
    let (about, reader) = (vault.let_in("a person", None), vault.let_in("a reader", None));
    vault.give(Holder::person(reader.person), None, &[powers::READ], Reach::At(home()));
    let claim = owner_states_claim(&mut vault, about.person, (b"claim/2", "plover-claim"), home());
    let (profile, entity) = owner_writes_profile(&mut vault, b"seal", "plover", vec![claim.clone()]);
    assert!(owner_sees(&mut vault, &profile).is_some() && member_sees(&mut vault, &reader, &profile).is_some(), "both read it before the erase");
    assert_words_sit(&mut vault, "plover");

    vault.erase(&claim, home());
    assert!(owner_sees(&mut vault, &profile).is_none(), "the Owner reads no profile");
    let document: Option<String> = vault.owner(READ_DOCUMENT, &entity, home());
    assert_eq!(document, None, "nor its document");
    assert!(member_sees(&mut vault, &reader, &profile).is_none(), "nor a member who holds memory.read at its place");
    assert_no_word_of(&mut vault, "plover");
}

/// The sentence 6, its person half, split into the cases that tell the claims about the person from the person's row
/// (Memory's entity under the person's id; the writer is the Owner, not the Dreamer: CORE-WRITES-PACK-ROWS). Four
/// profiles of one person each cite ONE kind of source: only a claim about the person, or only the person's row, each
/// at the vault's place and at a content place (`home`). A fifth names the person in its `person` field alone; a
/// sixth is another person's, citing a claim about them. Before the erase every reading sits in a stored row, and the
/// profile citing only the person's row at `home` is read by no one, at its place or at the vault's. The Owner erases
/// the person: the four citing profiles go (no row at their keys, no word of them in any table), whichever source
/// and place; the fifth and the sixth stand. So citing the claims about the person is enough, at any place; citing
/// the person's row adds nothing to the erase and, away from the vault's place, hides the profile from every reader.
#[test]
fn an_erase_of_the_person_takes_every_profile_citing_a_claim_about_them_at_any_place_and_leaves_the_rest() {
    let mut vault = vault();
    let (about, other) = (vault.let_in("a person", None), vault.let_in("another person", None));
    let at_the_vault = log_place();
    let sees = |vault: &mut Vault, key: &RowKey, place: Place| -> bool { vault.owner::<_, Option<SeenRow>>(READ_ROW, key, place).is_some() };
    let mut citing: Vec<(RowKey, &str)> = Vec::new();
    for (place, words) in [(at_the_vault, "heron"), (home(), "curlew")] {
        let claim = owner_states_claim(&mut vault, about.person, (format!("claim/{words}").as_bytes(), &format!("{words}-claim")), place);
        let (profile, _) = owner_writes_profile_at(&mut vault, place, format!("claims-only/{words}").as_bytes(), words, vec![claim]);
        assert!(sees(&mut vault, &profile, place), "{words}: a profile citing a claim about the person is read at its place");
        citing.push((profile, words));
    }
    for (place, words) in [(at_the_vault, "dunlin"), (home(), "stilt")] {
        let (profile, _) = owner_writes_profile_at(&mut vault, place, format!("row-only/{words}").as_bytes(), words, vec![person_row(about.person)]);
        let shown = (sees(&mut vault, &profile, place), sees(&mut vault, &profile, at_the_vault));
        assert_eq!(shown, if place == at_the_vault { (true, true) } else { (false, false) }, "{words}: the person's row alone is shown where that row is shown, and away from it to no one");
        citing.push((profile, words));
    }
    let other_claim = owner_states_claim(&mut vault, other.person, (b"claim/ibis", "ibis-claim"), home());
    let (kept, _) = owner_writes_profile(&mut vault, b"of-another", "ibis", vec![other_claim]);
    let named_in_a_field = PutEntityInput { written_from: Vec::new(), ..put(b"named-in-a-field", [(fields::PERSON.to_string(), about.person.0.to_string()), (fields::COMPACT.into(), "egret-compact".into())].into()) };
    let unsourced: RowKey = owner_memory_at(&mut vault, at_the_vault, PUT_ENTITY, &named_in_a_field);
    assert!(sees(&mut vault, &kept, home()) && sees(&mut vault, &unsourced, at_the_vault), "the two others read before the erase");
    for (_, words) in &citing {
        assert_words_sit(&mut vault, words);
    }

    vault.erase(&person_row(about.person), at_the_vault);
    let stored = vault.stored_rows();
    vault.reopen();
    for (profile, words) in &citing {
        assert!(!stored.iter().any(|(key, row)| key == profile && !row.body.is_empty()), "{words}: no row stands at the profile's key");
        assert_no_word_of(&mut vault, words);
    }
    assert!(sees(&mut vault, &kept, home()), "another person's profile stands");
    assert!(sees(&mut vault, &unsourced, at_the_vault), "a profile naming the person in a field alone outlives the erase");
}

/// The sentence 3, its second half: a member who holds `memory.read` at a profile's place reads a profile whose every
/// source they are shown, and NO profile one of whose sources stands where they do not reach; the same for a member
/// whose role at the place carries the read; a person without the power is refused at the same place
/// (`grant.missing_power`). The first half (a reader the person gave no power, the Owner included) waits for G82:
/// the Owner and the member by role both read the profile whose sources they are shown.
#[test]
fn a_member_who_holds_memory_read_at_the_place_and_is_not_shown_one_of_the_sources_reads_no_profile() {
    let mut vault = vault();
    let about = vault.let_in("a person", None);
    let (reader, by_role, without) = (vault.let_in("a reader", None), vault.let_in("a member by role", Some(home())), vault.let_in("a person without the power", None));
    vault.give(Holder::person(reader.person), None, &[powers::READ], Reach::At(home()));
    let shown = owner_states_claim(&mut vault, about.person, (b"claim/5", "wren-shown"), home());
    let hidden = owner_states_claim(&mut vault, about.person, (b"claim/6", "wren-hidden"), elsewhere());
    let (open, _) = owner_writes_profile(&mut vault, b"every-source-shown", "wren", vec![shown.clone()]);
    let (narrowed, narrowed_entity) = owner_writes_profile(&mut vault, b"one-source-elsewhere", "finch", vec![shown, hidden]);

    for member in [&reader, &by_role] {
        assert!(member_sees(&mut vault, member, &open).is_some(), "every source shown: the member reads the profile");
        assert!(member_sees(&mut vault, member, &narrowed).is_none(), "one source not shown: the member reads no profile");
        let document: Option<String> = decode(&done(vault.call_signed(&member.key, READ_DOCUMENT, &narrowed_entity, home()), &READ_DOCUMENT).0);
        assert_eq!(document, None, "nor its document, the long reading");
    }
    assert!(owner_sees(&mut vault, &open).is_some(), "the Owner reads a profile at its place (the first half waits for G82)");
    for profile in [&open, &narrowed] {
        let refusal = refused(vault.call_signed(&without.key, READ_ROW, profile, home()));
        assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "without the power, no read at all");
    }
}

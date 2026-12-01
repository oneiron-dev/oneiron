//! The pack in a real, rooted vault through the Gate (the set-up of `proofs-host`): install, call, tick. The
//! observation comes from a stand-in in the place of `tag` (`tag_stand_in`), in exactly the form `tag` publishes.
//!
//! The entry that hears is NOT proved here: the core does not give a pack's own act a row of another pack's plain
//! table (`tag.observation`) under any reader rule, so it is told nothing (need ENTRES-N1, `CORE-CHANGE-REQUESTS.md`).
//! What is proved is the read for one reader (the old `T/save/lane.rs`), which decides each mention again through
//! the reader's view, and the four doors every pack owes.

mod tag_stand_in;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use pack_entity_resolution::forms::{Binding, MentionAt, Need, NeedArgs, NeedOutput, ReadArgs, ReadOutput, Rung};
use pack_entity_resolution::tag_forms::{Envelope, MadeBy, Mention, Mood, Observation, Reading};
use pack_entity_resolution::{PACK, declaration, kinds, verbs};
use proofs_host::{Build, Vault, done, refused};
use tag_stand_in::{Observe, Text};

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("resolve.tests"), &[b"home"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("resolve.tests"), &[b"elsewhere"]))
}

fn vault() -> Vault {
    let build = Build::default().with_pack(tag_stand_in::declaration(), tag_stand_in::body()).with_pack(declaration(), pack_entity_resolution::body());
    let mut vault = Vault::open(build);
    vault.install(&tag_stand_in::declaration());
    vault.install(&declaration());
    vault
}

/// A turn of one message: the key of the turn (and of its message).
fn turn_and_message(vault: &mut Vault, text: &str) -> (RowKey, RowKey) {
    let (turn, message): (Id, Id) = vault.owner(tag_stand_in::PUT_TURN, &Text(text.into()), home());
    (RowKey::by_id(TABLE_ENTITY, turn), RowKey::by_id(TABLE_ENTITY, message))
}

fn turn(vault: &mut Vault, text: &str) -> RowKey {
    turn_and_message(vault, text).0
}

fn person(vault: &mut Vault, label: &str, place: Place) -> EntityId {
    EntityId(vault.owner(tag_stand_in::PUT_PERSON, &Text(label.into()), place))
}

/// The tagger's observation of `turn`: one person mention for each `(start, end)` of message 0.
fn observe(vault: &mut Vault, turn: &RowKey, spans: &[(u32, u32)]) -> Vec<MentionAt> {
    let id = |s: &[u8]| Id::of(Purpose::new("resolve.tests"), &[s]);
    let envelope = Envelope { input_hash: id(b"in"), text_hash: None, reading: Reading::First, made_by: MadeBy::Tagger, model: "stand-in-tagger".into(), stack: None, labels_hash: id(b"labels") };
    let mentions = spans.iter().map(|(start, end)| Mention { message: 0, start: *start, end: *end, label: "person".into(), confidence: 0.9, antecedent: None }).collect();
    let observation = Observation { envelope, mentions, relations: None, mood: Mood { whole: None, carried: false, parts: vec![] }, context_links: vec![], speaker_links: vec![], observed_at: Moment(0) };
    let _: Id = vault.owner(tag_stand_in::OBSERVE, &Observe { turn: turn.clone(), observation }, home());
    spans.iter().map(|(start, end)| MentionAt { turn: turn.clone(), message: 0, start: *start, end: *end }).collect()
}

fn read(vault: &mut Vault, turn: &RowKey) -> Vec<(MentionAt, Binding, Rung)> {
    let read: ReadOutput = vault.owner(verbs::READ, &ReadArgs::Turns(vec![turn.clone()]), home());
    read.links.into_iter().map(|link| (link.mention, link.binding, link.rung)).collect()
}

/// How many rows of this pack's own tables are stored (the vault is closed for the scan and opened again).
fn rows_of_the_pack(vault: &mut Vault) -> usize {
    let n = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::LINK || key.table == kinds::PROVISIONAL).count();
    vault.reopen();
    n
}

#[test]
fn resolve_read_decides_a_known_name_by_the_exact_key_rung_writes_nothing_and_reads_the_same_after_a_reopen() {
    let mut vault = vault();
    let ann = person(&mut vault, "Ann Lee", home());
    let said = turn(&mut vault, "I met Ann Lee today");
    let mentions = observe(&mut vault, &said, &[(6, 13)]);
    vault.tick_after(1_000);
    let read_now = read(&mut vault, &said);
    assert_eq!(read_now, vec![(mentions[0].clone(), Binding::Known(ann), Rung::ExactKey)], "the key finds the person: installed and used with no step by hand");
    assert_eq!(rows_of_the_pack(&mut vault), 0, "a read writes nothing");
    vault.reopen();
    vault.ticks(4);
    assert_eq!(read(&mut vault, &said), read_now, "close, reopen and tick: the same result");
}

#[test]
fn an_unknown_name_is_read_as_no_entity_and_a_read_makes_no_provisional_row() {
    let mut vault = vault();
    let said = turn(&mut vault, "Bo Quint called");
    let mentions = observe(&mut vault, &said, &[(0, 8)]);
    assert_eq!(read(&mut vault, &said), vec![(mentions[0].clone(), Binding::Candidates(vec![]), Rung::Minted)], "where the save would make a provisional row");
    assert_eq!(rows_of_the_pack(&mut vault), 0);
}

#[test]
fn two_people_who_share_a_name_stay_both_candidates_and_with_no_public_description_neither_is_put_first() {
    let mut vault = vault();
    let mut both = vec![person(&mut vault, "Ann Lee", home()), person(&mut vault, "Ann Lee", home())];
    both.sort();
    let said = turn(&mut vault, "send it to Ann Lee");
    observe(&mut vault, &said, &[(11, 18)]);
    let found = read(&mut vault, &said);
    assert_eq!(found[0].1, Binding::Candidates(both), "both are candidates, in the key's order: no vector, nobody outranks");
}

#[test]
fn resolve_read_by_a_reader_who_may_not_read_a_contact_answers_as_if_that_contact_were_absent_and_writes_nothing() {
    let mut vault = vault();
    let unseen = person(&mut vault, "Ann Lee", elsewhere());
    let said = turn(&mut vault, "I met Ann Lee today");
    let mentions = observe(&mut vault, &said, &[(6, 13)]);
    assert_eq!(read(&mut vault, &said)[0].1, Binding::Known(unseen), "the Owner reads the contact");
    let member = vault.let_in("a member at home", Some(home()));
    let answer = vault.call_as(&member.key, verbs::READ, &ReadArgs::Turns(vec![said.clone()]), home());
    let read: ReadOutput = proofs_host::decode(&done(answer, &verbs::READ).0);
    assert_eq!(read.links.iter().map(|link| (&link.mention, &link.binding)).collect::<Vec<_>>(), vec![(&mentions[0], &Binding::Candidates(vec![]))], "the member is served the mention as if the contact were absent");
    assert_eq!(rows_of_the_pack(&mut vault), 0, "and nothing is written");
}

#[test]
fn a_person_without_the_power_is_refused_and_a_member_of_another_place_reads_nothing_here() {
    let mut vault = vault();
    person(&mut vault, "Ann Lee", home());
    let said = turn(&mut vault, "I met Ann Lee today");
    observe(&mut vault, &said, &[(6, 13)]);
    let stranger = vault.let_in("no role", None);
    refused(vault.call_as(&stranger.key, verbs::READ, &ReadArgs::Turns(vec![said.clone()]), home()));
    let away = vault.let_in("a member elsewhere", Some(elsewhere()));
    refused(vault.call_as(&away.key, verbs::READ, &ReadArgs::Turns(vec![said.clone()]), home()));
    let answer = vault.call_as(&away.key, verbs::READ, &ReadArgs::Turns(vec![said.clone()]), elsewhere());
    let read: ReadOutput = proofs_host::decode(&done(answer, &verbs::READ).0);
    assert!(read.links.is_empty(), "the turn at home is not given at the other place: {read:?}");
}

#[test]
fn a_need_for_a_mention_with_no_link_answers_no_link_and_the_sender_does_not_go_ahead() {
    let mut vault = vault();
    person(&mut vault, "Ann Lee", home());
    let said = turn(&mut vault, "send it to Ann Lee");
    let mentions = observe(&mut vault, &said, &[(11, 18)]);
    let need: NeedOutput = vault.owner(verbs::NEED, &NeedArgs { mention: mentions[0].clone() }, home());
    assert_eq!(need.need, Need::NoLink, "no stored link: the answer is not Settled, so the caller does not act");
}

#[test]
fn erase_the_turn_with_the_pack_switched_off_and_no_row_holds_its_words() {
    let mut vault = vault();
    let (said, message) = turn_and_message(&mut vault, "Zed Okonkwo-Vale called");
    observe(&mut vault, &said, &[(0, 16)]);
    read(&mut vault, &said);
    assert!(!vault.tables_holding(b"Okonkwo-Vale").is_empty(), "the name sits in a stored row before the erase");
    vault.reopen();
    done(vault.owner_answer(core_pack_api::base::register::Name::new("pack.switch_off"), &PACK, core_vault::log::log_place()), &PACK);
    vault.erase(&message, home());
    vault.erase(&said, home());
    let tables = vault.tables_holding(b"Okonkwo-Vale");
    vault.reopen();
    assert!(tables.is_empty(), "no row holds the name after the erase: {tables:?}");
    assert_eq!(rows_of_the_pack(&mut vault), 0);
}

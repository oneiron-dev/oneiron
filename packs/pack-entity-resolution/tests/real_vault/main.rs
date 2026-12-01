//! The pack in a real, rooted vault through the Gate (the set-up of `proofs-host`): install, call, tick. The
//! observation comes from a stand-in in the place of `tag` (`tag_stand_in`), in exactly the form `tag` publishes.
//!
//! The stand-in keeps an observation as a derived Record of Memory's (the lead's answer of 2 Dec: a pack's own act is
//! given no row of another pack's plain table, ENTRES-N1), so the entry that hears is told of it. A sentence proved
//! so is "PASSED against a test pack in the place of tagging (a Record of Memory's)".

mod tag_stand_in;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use pack_entity_resolution::forms::{Binding, Choice, Link, LinkState, MentionAt, Need, NeedArgs, NeedOutput, ReadArgs, ReadOutput, Rung, SettleArgs, SettleOutput, UnsettleArgs, UnsettleOutput};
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
    let observation = Observation { envelope, mentions, relations: None, mood: Mood { whole: None, carried: false, parts: vec![] }, context_links: vec![], speaker_links: vec![], observed_at: Moment(0), messages: vec![] };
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
    let before = rows_of_the_pack(&mut vault);
    let read_now = read(&mut vault, &said);
    assert_eq!(read_now, vec![(mentions[0].clone(), Binding::Known(ann), Rung::ExactKey)], "the key finds the person: installed and used with no step by hand");
    assert_eq!(rows_of_the_pack(&mut vault), before, "a read writes nothing");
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
    let before = rows_of_the_pack(&mut vault);
    let answer = vault.call_as(&member.key, verbs::READ, &ReadArgs::Turns(vec![said.clone()]), home());
    let read: ReadOutput = proofs_host::decode(&done(answer, &verbs::READ).0);
    assert_eq!(read.links.iter().map(|link| (&link.mention, &link.binding)).collect::<Vec<_>>(), vec![(&mentions[0], &Binding::Candidates(vec![]))], "the member is served the mention as if the contact were absent");
    assert_eq!(rows_of_the_pack(&mut vault), before, "and nothing is written");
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

fn links(vault: &mut Vault, turn: &RowKey) -> Vec<Link> {
    let read: ReadOutput = vault.owner(verbs::READ, &ReadArgs::Turns(vec![turn.clone()]), home());
    read.links
}

fn stored_links(vault: &mut Vault) -> Vec<Link> {
    let found = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::LINK).filter_map(|(_, row)| row.read_in_form::<Link>().ok()).collect();
    vault.reopen();
    found
}

#[test]
fn an_observation_with_a_known_name_yields_after_a_tick_a_link_known_by_the_exact_key_rung() {
    let mut vault = vault();
    let ann = person(&mut vault, "Ann Lee", home());
    let said = turn(&mut vault, "I met Ann Lee today");
    let mentions = observe(&mut vault, &said, &[(6, 13)]);
    assert!(stored_links(&mut vault).is_empty(), "nothing is stored before a tick");
    vault.tick_after(1_000);
    let stored = stored_links(&mut vault);
    assert_eq!(stored.len(), 1, "one link is stored by the entry that hears");
    assert_eq!((&stored[0].mention, &stored[0].binding, stored[0].rung), (&mentions[0], &Binding::Known(ann), Rung::ExactKey));
    vault.reopen();
    vault.ticks(4);
    assert_eq!(stored_links(&mut vault), stored, "close, reopen and tick: the same link, written once");
}

#[test]
fn an_unknown_name_yields_one_provisional_row_and_someone_new_puts_one_entity_the_links_name_and_unsettle_restores() {
    let mut vault = vault();
    let first = turn(&mut vault, "Bo Quint called");
    let one = observe(&mut vault, &first, &[(0, 8)]);
    vault.tick_after(1_000);
    let second = turn(&mut vault, "and Bo Quint wrote");
    observe(&mut vault, &second, &[(4, 12)]);
    vault.tick_after(1_000);
    let (a, b) = (links(&mut vault, &first), links(&mut vault, &second));
    let Binding::Provisional(made) = a[0].binding.clone() else { panic!("a provisional link: {a:?}") };
    assert_eq!(b[0].binding, Binding::Provisional(made), "the second mention finds the same provisional row again");
    let provisional = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::PROVISIONAL).count();
    vault.reopen();
    assert_eq!(provisional, 1, "one provisional row for one name");

    let settled: SettleOutput = vault.owner(verbs::SETTLE, &SettleArgs { mention: one[0].clone(), choice: Choice::SomeoneNew }, home());
    let Binding::Known(someone) = settled.binding else { panic!("someone new is known: {settled:?}") };
    assert_eq!(links(&mut vault, &first)[0].binding, Binding::Known(someone));
    assert_eq!(links(&mut vault, &second)[0].binding, Binding::Known(someone), "the link that named the provisional id names the entity put");

    let undone: UnsettleOutput = vault.owner(verbs::UNSETTLE, &UnsettleArgs { mention: one[0].clone() }, home());
    assert!(undone.restored);
    assert_eq!(links(&mut vault, &first)[0].binding, Binding::Provisional(made), "the link before the settle, where it still matched");
    let again: UnsettleOutput = vault.owner(verbs::UNSETTLE, &UnsettleArgs { mention: one[0].clone() }, home());
    assert!(!again.restored, "nothing stands to take back");
}

#[test]
fn two_candidates_and_a_need_answer_asked_the_link_is_left_unsure_and_a_settle_lets_the_sender_go_ahead() {
    let mut vault = vault();
    let (a, b) = (person(&mut vault, "Ann Lee", home()), person(&mut vault, "Ann Lee", home()));
    let said = turn(&mut vault, "send it to Ann Lee");
    let mentions = observe(&mut vault, &said, &[(11, 18)]);
    vault.tick_after(1_000);
    let need: NeedOutput = vault.owner(verbs::NEED, &NeedArgs { mention: mentions[0].clone() }, home());
    let Need::Asked { mut candidates } = need.need else { panic!("two candidates are asked about: {need:?}") };
    candidates.sort();
    let mut both = vec![a, b];
    both.sort();
    assert_eq!(candidates, both, "both stay candidates");
    assert_eq!(links(&mut vault, &said)[0].state, LinkState::Unsure);
    let chosen: SettleOutput = vault.owner(verbs::SETTLE, &SettleArgs { mention: mentions[0].clone(), choice: Choice::Entity(a) }, home());
    assert_eq!(chosen.binding, Binding::Known(a));
    let need: NeedOutput = vault.owner(verbs::NEED, &NeedArgs { mention: mentions[0].clone() }, home());
    assert_eq!(need.need, Need::Settled(a), "a settled mention lets the sender go ahead");
}

#[test]
fn erase_the_turn_and_its_links_and_provisional_rows_are_gone_and_erase_an_entity_and_no_link_names_it_as_known() {
    let mut vault = vault();
    let ann = person(&mut vault, "Ann Lee", home());
    let (said, message) = turn_and_message(&mut vault, "Ann Lee met Zed Okonkwo-Vale");
    observe(&mut vault, &said, &[(0, 7), (12, 28)]);
    vault.tick_after(1_000);
    let stored = stored_links(&mut vault);
    assert_eq!(stored.len(), 2, "{stored:?}");
    assert!(stored.iter().any(|link| link.binding == Binding::Known(ann)));
    let provisional = vault.tables_holding(b"Okonkwo-Vale");
    vault.reopen();
    assert!(provisional.iter().any(|table| table.contains("resolve.provisional")), "the name sits in the provisional row before the erase: {provisional:?}");

    vault.erase(&RowKey::by_id(TABLE_ENTITY, ann.0), home());
    assert!(stored_links(&mut vault).iter().all(|link| link.binding != Binding::Known(ann)), "no link names the erased entity as known");

    vault.erase(&message, home());
    vault.erase(&said, home());
    assert!(stored_links(&mut vault).is_empty(), "the turn's links went with it");
    let tables = vault.tables_holding(b"Okonkwo-Vale");
    vault.reopen();
    assert!(tables.is_empty(), "no row holds the name after the erase: {tables:?}");
}

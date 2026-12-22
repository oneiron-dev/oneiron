//! The pack in a real, rooted vault through the Gate (the set-up of `proofs-host`): install, call, tick. The
//! observation comes from a stand-in in the place of `tag` (`tag_stand_in`), in exactly the form `tag` publishes.
//!
//! The stand-in keeps an observation as a derived Record of Memory's (the lead's answer of 2 Dec: a pack's own act is
//! given no row of another pack's plain table, ENTRES-N1), so the entry that hears is told of it. A sentence proved
//! so is "PASSED against a test pack in the place of tagging (a Record of Memory's)".

mod forbidden_batches;
mod inside_work;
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
    observe_at(vault, turn, spans, Moment(0))
}

/// The same, read at `observed_at`: a later moment is a new reading of the turn, which the hearer is told of again.
fn observe_at(vault: &mut Vault, turn: &RowKey, spans: &[(u32, u32)], observed_at: Moment) -> Vec<MentionAt> {
    let id = |s: &[u8]| Id::of(Purpose::new("resolve.tests"), &[s]);
    let envelope = Envelope { input_hash: id(b"in"), text_hash: None, reading: Reading::First, made_by: MadeBy::Tagger, model: "stand-in-tagger".into(), stack: None, labels_hash: id(b"labels") };
    let mentions = spans.iter().map(|(start, end)| Mention { message: 0, start: *start, end: *end, label: "person".into(), confidence: 0.9, antecedent: None }).collect();
    let observation = Observation { envelope, mentions, relations: None, mood: Mood { whole: None, carried: false, parts: vec![] }, context_links: vec![], speaker_links: vec![], observed_at, messages: vec![] };
    let _: Id = vault.owner(tag_stand_in::OBSERVE, &Observe { turn: turn.clone(), observation }, home());
    spans.iter().map(|(start, end)| MentionAt { turn: turn.clone(), message: 0, start: *start, end: *end }).collect()
}

/// The arguments of a sender's need: its act leaves the vault.
fn to_send(mention: &MentionAt) -> NeedArgs {
    NeedArgs { mention: mention.clone(), leaves_vault: true }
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
    vault.tick_after(1_000);
    assert_eq!(stored_links(&mut vault).iter().map(|link| &link.binding).collect::<Vec<_>>(), vec![&Binding::Known(unseen)], "the stored link names the contact");
    assert_eq!(read(&mut vault, &said)[0].1, Binding::Known(unseen), "the Owner reads the contact");
    let member = vault.let_in("a member at home", Some(home()));
    let before = rows_of_the_pack(&mut vault);
    assert_eq!(before, 1, "one stored link, which names the contact the member may not read");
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
    let need: NeedOutput = vault.owner(verbs::NEED, &to_send(&mentions[0]), home());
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

/// The Owner's call that must be done: its output and the word its receipt ends in.
fn owner_word<T: serde::Serialize, O: serde::de::DeserializeOwned>(vault: &mut Vault, verb: core_pack_api::base::register::Name, args: &T) -> (O, Option<core_pack_api::base::register::Name>) {
    let (output, receipt) = done(vault.owner_answer(verb.clone(), args, home()), &verb);
    (proofs_host::decode(&output), receipt.word)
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

/// How many stored rows are of `kind` (the vault is closed for the scan and opened again).
fn stored_of_kind(vault: &mut Vault, kind: &core_pack_api::base::register::Name) -> usize {
    let n = vault.stored_rows().into_iter().filter(|(_, row)| &row.kind == kind).count();
    vault.reopen();
    n
}

fn turn_by(vault: &mut Vault, text: &str, author: EntityId) -> RowKey {
    let (turn, _): (Id, Id) = vault.owner(tag_stand_in::PUT_TURN_BY, &tag_stand_in::TextBy(text.into(), author.0), home());
    RowKey::by_id(TABLE_ENTITY, turn)
}

#[test]
fn an_unknown_name_yields_one_provisional_row_inside_one_act_and_someone_new_puts_one_entity_and_unsettle_takes_every_link_back() {
    let mut vault = vault();
    let first = turn(&mut vault, "Bo Quint called and Bo Quint wrote");
    let one = observe(&mut vault, &first, &[(0, 8), (20, 28)]);
    let second = turn(&mut vault, "bo  quint again");
    observe(&mut vault, &second, &[(0, 9)]);
    // No tick between: two mentions in one observation and a third in another, heard in one stretch.
    vault.tick_after(1_000);
    let stored = stored_links(&mut vault);
    let Binding::Provisional(made) = stored[0].binding.clone() else { panic!("a provisional link: {stored:?}") };
    assert_eq!(stored.len(), 3, "{stored:?}");
    assert!(stored.iter().all(|link| link.binding == Binding::Provisional(made)), "every mention of the name names the one provisional row: {stored:?}");
    assert_eq!(stored_of_kind(&mut vault, &kinds::PROVISIONAL), 1, "one provisional row for one name");
    // The tagger reads the first turn again: the mentions find the row they made, and the same links stand.
    observe_at(&mut vault, &first, &[(0, 8), (20, 28)], Moment(1));
    vault.tick_after(1_000);
    let replayed = stored_links(&mut vault);
    assert_eq!(replayed.iter().map(|link| (&link.binding, link.rung, link.confidence)).collect::<Vec<_>>(), stored.iter().map(|link| (&link.binding, link.rung, link.confidence)).collect::<Vec<_>>(), "a replayed observation writes the same links");

    let (settled, word): (SettleOutput, _) = owner_word(&mut vault, verbs::SETTLE, &SettleArgs { mention: one[0].clone(), choice: Choice::SomeoneNew });
    assert_eq!(word, Some(pack_entity_resolution::words::NEW), "the receipt says someone new was put");
    let Binding::Known(someone) = settled.binding else { panic!("someone new is known: {settled:?}") };
    let stored = stored_links(&mut vault);
    assert!(stored.iter().all(|link| link.binding == Binding::Known(someone) && link.state == LinkState::Settled), "every stored link that named the provisional id names the entity put: {stored:?}");
    assert_eq!(stored_of_kind(&mut vault, &kinds::SOMEONE), 1, "ONE entity of Memory is put");
    let third = turn(&mut vault, "Bo Quint left");
    observe(&mut vault, &third, &[(0, 8)]);
    vault.tick_after(1_000);
    assert_eq!(links(&mut vault, &third)[0].binding, Binding::Known(someone), "the next mention finds the entity put");

    let undone: UnsettleOutput = vault.owner(verbs::UNSETTLE, &UnsettleArgs { mention: one[0].clone() }, home());
    assert!(undone.restored);
    let stored = stored_links(&mut vault);
    assert_eq!(stored.len(), 4);
    assert!(stored.iter().all(|link| link.binding == Binding::Provisional(made)), "the take-back is true for EVERY link the settle wrote, and no link names the entity as known: {stored:?}");
    let fourth = turn(&mut vault, "Bo Quint is back");
    let last = observe(&mut vault, &fourth, &[(0, 8)]);
    vault.tick_after(1_000);
    assert_eq!(links(&mut vault, &fourth)[0].binding, Binding::Provisional(made), "after the take-back the next mention finds the provisional row and nobody known");
    let need: NeedOutput = vault.owner(verbs::NEED, &to_send(&last[0]), home());
    assert_eq!(need.need, Need::Asked { candidates: vec![] }, "and a sender does not go ahead");
    assert_eq!(stored_of_kind(&mut vault, &kinds::PROVISIONAL), 1, "still one provisional row");
    let again: UnsettleOutput = vault.owner(verbs::UNSETTLE, &UnsettleArgs { mention: one[0].clone() }, home());
    assert!(!again.restored, "nothing stands to take back");
    // ENTRES-N5: the entity the answer had put is NOT archived with the take-back (no call restores an archived row,
    // and a put at its key is refused, so the same answer could not be given again). No link names it.
    assert!(links_of_entity(&mut vault, someone).is_empty(), "no link names the entity taken back");
    let anew = someone_new(&mut vault, &one[0]);
    assert_eq!(need_of(&mut vault, &last[0]), Need::Settled(anew), "someone new, given again after the take-back, is known to every mention of the name");
}

#[test]
fn an_agents_someone_new_is_held_for_a_person_and_puts_one_entity_after_the_yes() {
    let mut vault = vault();
    let said = turn(&mut vault, "Bo Quint called");
    let mentions = observe(&mut vault, &said, &[(0, 8)]);
    vault.tick_after(1_000);
    let scout = vault.let_in_agent("Scout", Some(home()));
    // An agent's write through a pack's verb is held for a person's confirm; the Owner says yes.
    let _held = vault.call_signed(&scout.key, verbs::SETTLE, &SettleArgs { mention: mentions[0].clone(), choice: Choice::SomeoneNew }, home());
    let (_, refusals) = vault.confirm_every_open_ask();
    assert!(refusals.is_empty(), "the agent's answer lands after the Owner's yes: {refusals:?}");
    let stored = stored_links(&mut vault);
    assert!(matches!(stored[0].binding, Binding::Known(_)) && stored[0].state == LinkState::Settled, "the agent's answer settled the link: {stored:?}");
    assert_eq!(stored_of_kind(&mut vault, &kinds::SOMEONE), 1, "one entity is put");
}

#[test]
fn a_persons_mention_is_not_known_by_a_places_label_the_lookups_are_by_kind() {
    let mut vault = vault();
    let hill: Id = vault.owner(tag_stand_in::PUT_PLACE, &Text("Paris Hill".into()), home());
    let said = turn(&mut vault, "Paris Hill called");
    observe(&mut vault, &said, &[(0, 10)]);
    vault.tick_after(1_000);
    let stored = stored_links(&mut vault);
    assert!(matches!(stored[0].binding, Binding::Provisional(_)), "a person named as a place is: the place is no candidate: {stored:?}");
    let paris = person(&mut vault, "Paris Hill", home());
    let later = turn(&mut vault, "and Paris Hill wrote");
    observe(&mut vault, &later, &[(4, 14)]);
    vault.tick_after(1_000);
    assert_eq!(links(&mut vault, &later)[0].binding, Binding::Known(paris), "the person of that name is known, the place stays out");
    // The first mention is still provisional: it is confirmed as an entity of its kind, never as the place.
    let first = stored[0].mention.clone();
    let refusal = refused(vault.owner_answer(verbs::SETTLE, &SettleArgs { mention: first.clone(), choice: Choice::Entity(EntityId(hill)) }, home()));
    assert_eq!(refusal.word, pack_entity_resolution::words::NO_SUCH_ENTITY);
    let confirmed: SettleOutput = vault.owner(verbs::SETTLE, &SettleArgs { mention: first.clone(), choice: Choice::Entity(paris) }, home());
    assert_eq!(confirmed.binding, Binding::Known(paris));
    // The take-back of the confirm leaves the link the person's own name made: it is not this row's.
    let undone: UnsettleOutput = vault.owner(verbs::UNSETTLE, &UnsettleArgs { mention: first }, home());
    assert!(undone.restored);
    assert_eq!(links(&mut vault, &said)[0].binding, stored[0].binding, "the first mention names its provisional row again");
    assert_eq!(links(&mut vault, &later)[0].binding, Binding::Known(paris), "and the mention the key found by the person's own label still names the person");
}

#[test]
fn linker_role_provisional_per_speaker_a_role_phrases_provisional_row_is_its_possessors_alone() {
    let mut vault = vault();
    let (ann, bo) = (person(&mut vault, "Ann Lee", home()), person(&mut vault, "Bo Quint", home()));
    let said: Vec<RowKey> = [Some(ann), Some(bo), Some(ann), None].into_iter().map(|author| match author {
        Some(author) => turn_by(&mut vault, "my manager called", author),
        None => turn(&mut vault, "my manager called"),
    }).collect();
    let mentions: Vec<MentionAt> = said.iter().map(|turn| observe(&mut vault, turn, &[(0, 10)]).remove(0)).collect();
    vault.tick_after(1_000);
    let bound: Vec<Binding> = said.iter().map(|turn| links(&mut vault, turn)[0].binding.clone()).collect();
    let (Binding::Provisional(anns), Binding::Provisional(bos)) = (bound[0].clone(), bound[1].clone()) else { panic!("each speaker's role phrase has a provisional row: {bound:?}") };
    assert_ne!(anns, bos, "a second speaker's \"my manager\" does not take the first speaker's provisional row");
    assert_eq!(bound[2], Binding::Provisional(anns), "the same speaker's phrase finds her own row again");
    assert_eq!(bound[3], Binding::Candidates(vec![]), "a role phrase of a turn with no author takes nobody's row and makes none");
    assert_eq!(stored_of_kind(&mut vault, &kinds::PROVISIONAL), 2);

    let settled: SettleOutput = vault.owner(verbs::SETTLE, &SettleArgs { mention: mentions[0].clone(), choice: Choice::SomeoneNew }, home());
    let Binding::Known(manager) = settled.binding else { panic!("someone new is known: {settled:?}") };
    let (hers, his) = (turn_by(&mut vault, "my manager wrote", ann), turn_by(&mut vault, "my manager wrote", bo));
    observe(&mut vault, &hers, &[(0, 10)]);
    observe(&mut vault, &his, &[(0, 10)]);
    vault.tick_after(1_000);
    assert_eq!(links(&mut vault, &hers)[0].binding, Binding::Known(manager), "her manager is known to her next phrase");
    assert_eq!(links(&mut vault, &his)[0].binding, Binding::Provisional(bos), "and is nobody's manager but hers: the entity put is not known by its label");
}

#[test]
fn two_candidates_and_a_need_answer_asked_the_link_is_left_unsure_and_a_settle_lets_the_sender_go_ahead() {
    let mut vault = vault();
    let (a, b) = (person(&mut vault, "Ann Lee", home()), person(&mut vault, "Ann Lee", home()));
    let said = turn(&mut vault, "send it to Ann Lee");
    let mentions = observe(&mut vault, &said, &[(11, 18)]);
    vault.tick_after(1_000);
    let (need, word): (NeedOutput, _) = owner_word(&mut vault, verbs::NEED, &to_send(&mentions[0]));
    assert_eq!(word, Some(pack_entity_resolution::words::ASKED), "the receipt of the need ends in the word of its answer");
    let Need::Asked { mut candidates } = need.need else { panic!("two candidates are asked about: {need:?}") };
    candidates.sort();
    let mut both = vec![a, b];
    both.sort();
    assert_eq!(candidates, both, "both stay candidates");
    assert_eq!(links(&mut vault, &said)[0].state, LinkState::Unsure);
    let (chosen, word): (SettleOutput, _) = owner_word(&mut vault, verbs::SETTLE, &SettleArgs { mention: mentions[0].clone(), choice: Choice::Entity(a) });
    assert_eq!((chosen.binding, word), (Binding::Known(a), Some(pack_entity_resolution::words::KNOWN)));
    let (need, word): (NeedOutput, _) = owner_word(&mut vault, verbs::NEED, &to_send(&mentions[0]));
    assert_eq!((need.need, word), (Need::Settled(a), Some(pack_entity_resolution::words::KNOWN)), "a settled mention lets the sender go ahead");

    // A later mention of the name is undecided: the sender is not let through on the older, settled one.
    let later = turn(&mut vault, "Ann Lee again");
    observe(&mut vault, &later, &[(0, 7)]);
    vault.tick_after(1_000);
    let need: NeedOutput = vault.owner(verbs::NEED, &to_send(&mentions[0]), home());
    let Need::Asked { mut candidates } = need.need else { panic!("an undecided mention of the name stops the act: {need:?}") };
    candidates.sort();
    assert_eq!(candidates, both, "the caller is answered by the open link of the name, not by the mention it picked");
    assert_eq!(stored_links(&mut vault).iter().filter(|link| link.state == LinkState::Settled).count(), 1, "and the person's answer is left as it is");
}

#[test]
fn a_settle_takes_only_one_of_the_asks_candidates_and_a_need_does_not_rewrite_an_apart_a_person_settled() {
    let mut vault = vault();
    let mut three = vec![person(&mut vault, "Ann Lee", home()), person(&mut vault, "Ann Lee", home()), person(&mut vault, "Ann Lee", home())];
    three.sort();
    let other = person(&mut vault, "Cy Dunn", home());
    let said = turn(&mut vault, "send it to Ann Lee");
    let mentions = observe(&mut vault, &said, &[(11, 18)]);
    vault.tick_after(1_000);
    let refusal = refused(vault.owner_answer(verbs::SETTLE, &SettleArgs { mention: mentions[0].clone(), choice: Choice::Entity(other) }, home()));
    assert_eq!(refusal.word, pack_entity_resolution::words::NO_SUCH_ENTITY, "an entity the caller is shown that is no candidate of the ask is not taken");

    let (apart, word): (SettleOutput, _) = owner_word(&mut vault, verbs::SETTLE, &SettleArgs { mention: mentions[0].clone(), choice: Choice::Apart(three[2]) });
    assert_eq!((apart.binding, word), (Binding::Candidates(three[..2].to_vec()), Some(pack_entity_resolution::words::CANDIDATES)));
    let need: NeedOutput = vault.owner(verbs::NEED, &to_send(&mentions[0]), home());
    assert_eq!(need.need, Need::Asked { candidates: three[..2].to_vec() }, "two are left: the sender does not go ahead");
    let stored = stored_links(&mut vault);
    assert_eq!((stored[0].state, stored[0].rung), (LinkState::Settled, Rung::Settled), "the need left the person's answer as it was");
    let undone: UnsettleOutput = vault.owner(verbs::UNSETTLE, &UnsettleArgs { mention: mentions[0].clone() }, home());
    assert!(undone.restored, "so the take-back still has what to restore");
    assert_eq!(stored_links(&mut vault)[0].binding, Binding::Candidates(three), "the three candidates of the lookup");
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
    assert!(!provisional.iter().any(|table| table.contains("resolve.link")), "a link holds ids, states and moments and no word: {provisional:?}");

    vault.erase(&RowKey::by_id(TABLE_ENTITY, ann.0), home());
    assert!(stored_links(&mut vault).iter().all(|link| link.binding != Binding::Known(ann)), "no link names the erased entity as known");

    vault.erase(&message, home());
    vault.erase(&said, home());
    assert!(stored_links(&mut vault).is_empty(), "the turn's links went with it");
    let tables = vault.tables_holding(b"Okonkwo-Vale");
    vault.reopen();
    assert!(tables.is_empty(), "no row holds the name after the erase: {tables:?}");
}

fn need_of(vault: &mut Vault, mention: &MentionAt) -> Need {
    let need: NeedOutput = vault.owner(verbs::NEED, &to_send(mention), home());
    need.need
}

fn links_of_entity(vault: &mut Vault, entity: EntityId) -> Vec<Link> {
    let read: ReadOutput = vault.owner(verbs::READ, &ReadArgs::Entity(entity), home());
    read.links
}

fn someone_new(vault: &mut Vault, mention: &MentionAt) -> EntityId {
    let settled: SettleOutput = vault.owner(verbs::SETTLE, &SettleArgs { mention: mention.clone(), choice: Choice::SomeoneNew }, home());
    let Binding::Known(someone) = settled.binding else { panic!("someone new is known: {settled:?}") };
    someone
}

/// Whether a stored link names an entity, now or in what it was before.
fn names(link: &Link, entity: EntityId) -> bool {
    use pack_entity_resolution::rungs::entities;
    entities(&link.binding).contains(&entity) || link.before.iter().any(|before| entities(&before.binding).contains(&entity))
}

/// What every door answers for a mention whose entity the caller is not shown: no candidate, not settled.
fn assert_no_door_answers(vault: &mut Vault, gone: EntityId, said: &RowKey, mention: &MentionAt) {
    let served = links(vault, said);
    assert_eq!((&served[0].binding, served[0].state), (&Binding::Candidates(vec![]), LinkState::Unsure), "the read by the turn serves a link with no candidate left, not a settled one");
    assert!(served[0].before.iter().all(|before| !pack_entity_resolution::rungs::entities(&before.binding).contains(&gone)), "nor in what the link was before: {served:?}");
    assert!(links_of_entity(vault, gone).is_empty(), "the read by the id of an entity that is gone lists nothing");
    assert_eq!(need_of(vault, mention), Need::Asked { candidates: vec![] }, "no sender acts for an entity that is gone");
}

#[test]
fn someone_new_then_erase_that_entity_and_no_door_answers_it_as_known_or_settled() {
    let mut vault = vault();
    let first = turn(&mut vault, "Bo Quint called");
    let one = observe(&mut vault, &first, &[(0, 8)]);
    let second = turn(&mut vault, "Bo Quint wrote");
    let two = observe(&mut vault, &second, &[(0, 8)]);
    vault.tick_after(1_000);
    let someone = someone_new(&mut vault, &one[0]);
    assert_eq!(links_of_entity(&mut vault, someone).len(), 2, "both links name the entity put");
    assert_eq!(need_of(&mut vault, &two[0]), Need::Settled(someone));

    vault.erase(&RowKey::by_id(TABLE_ENTITY, someone.0), home());
    assert_eq!(stored_of_kind(&mut vault, &kinds::SOMEONE), 0, "the entity is gone");
    // ENTRES-N3: a move cannot name as a source a row its own batch puts, so the links the settle wrote name the
    // entity by id and stay STORED (ids, no word) until their observation is heard again: the entry that hears then
    // writes the link again without the id (the next test). A need does not: it cannot tell an entity that is gone
    // from one its caller may not read. The doors answer none before that either.
    let stored = stored_links(&mut vault);
    assert!(stored.len() == 2 && stored.iter().all(|link| link.binding == Binding::Known(someone)), "ENTRES-N3, as the core stands: {stored:?}");
    assert_no_door_answers(&mut vault, someone, &first, &one[0]);
    assert_no_door_answers(&mut vault, someone, &second, &two[0]);
    let third = turn(&mut vault, "Bo Quint left");
    let three = observe(&mut vault, &third, &[(0, 8)]);
    vault.tick_after(1_000);
    assert!(matches!(links(&mut vault, &third)[0].binding, Binding::Provisional(_)), "a later mention finds the provisional row and nobody known");
    assert_eq!(need_of(&mut vault, &three[0]), Need::Asked { candidates: vec![] }, "and its need is asked, never settled");
    // No dead end: the erase closed the origin the first entity was put at (a put there is answered with the old
    // id and stores a row no act is shown), so "someone new" for the name, given again, is put at a new origin and is known.
    let anew = someone_new(&mut vault, &three[0]);
    assert_ne!(anew, someone, "a new entity, not the id that went");
    assert_eq!(need_of(&mut vault, &three[0]), Need::Settled(anew), "someone new, given again after the erase of the entity, is known");
    assert_eq!(stored_of_kind(&mut vault, &kinds::SOMEONE), 1);
}

#[test]
fn someone_new_then_erase_the_first_turn_that_said_the_name_and_no_door_answers_the_entity() {
    let mut vault = vault();
    let (first, message) = turn_and_message(&mut vault, "Bo Quint called");
    let one = observe(&mut vault, &first, &[(0, 8)]);
    let second = turn(&mut vault, "Bo Quint wrote");
    let two = observe(&mut vault, &second, &[(0, 8)]);
    vault.tick_after(1_000);
    let someone = someone_new(&mut vault, &one[0]);
    vault.erase(&message, home());
    vault.erase(&first, home());
    assert_eq!((stored_of_kind(&mut vault, &kinds::SOMEONE), stored_of_kind(&mut vault, &kinds::PROVISIONAL)), (0, 0), "the entity and the provisional row went with the observation they were written from");
    let stored = stored_links(&mut vault);
    assert_eq!(stored.iter().map(|link| (&link.mention, &link.binding)).collect::<Vec<_>>(), vec![(&two[0], &Binding::Known(someone))], "ENTRES-N3, as the core stands: the other turn's link stays stored with the id");
    assert_eq!(links(&mut vault, &second)[0].binding, Binding::Candidates(vec![]), "a read serves it with no candidate");
    assert!(links_of_entity(&mut vault, someone).is_empty(), "the read by the id of an entity that is gone lists nothing");
    // A replay of the observation writes the link again without the id: the answer went with its entity.
    observe_at(&mut vault, &second, &[(0, 8)], Moment(1));
    vault.tick_after(1_000);
    let stored = stored_links(&mut vault);
    assert!(stored.len() == 1 && !names(&stored[0], someone), "no stored link names the id that went: {stored:?}");
    assert_eq!(need_of(&mut vault, &two[0]), Need::Asked { candidates: vec![] }, "and no sender acts on it");
    let third = turn(&mut vault, "Bo Quint left");
    let three = observe(&mut vault, &third, &[(0, 8)]);
    vault.tick_after(1_000);
    assert_eq!(need_of(&mut vault, &three[0]), Need::Asked { candidates: vec![] }, "a later mention is asked about, never settled as the entity that went");
}

#[test]
fn erase_the_first_of_two_turns_of_one_name_and_the_second_turns_link_still_takes_someone_new() {
    let mut vault = vault();
    let (first, message) = turn_and_message(&mut vault, "Zed Okonkwo-Vale called");
    observe(&mut vault, &first, &[(0, 16)]);
    let (second, second_message) = turn_and_message(&mut vault, "Zed Okonkwo-Vale wrote");
    let two = observe(&mut vault, &second, &[(0, 16)]);
    vault.tick_after(1_000);
    assert_eq!((stored_links(&mut vault).len(), stored_of_kind(&mut vault, &kinds::PROVISIONAL)), (2, 1));
    vault.erase(&message, home());
    vault.erase(&first, home());
    let stored = stored_links(&mut vault);
    assert!(stored.len() == 1 && matches!(stored[0].binding, Binding::Provisional(_)), "the second turn's link keeps the id: {stored:?}");
    assert_eq!(stored_of_kind(&mut vault, &kinds::PROVISIONAL), 0, "the one row went with the turn it was written from");
    // The old rule (`tagging/provisional.rs` lines 278 to 343): the provisional entity moves to a turn that still
    // names it. The row is made anew from the settled mention's own observation.
    let someone = someone_new(&mut vault, &two[0]);
    assert_eq!((stored_of_kind(&mut vault, &kinds::PROVISIONAL), stored_of_kind(&mut vault, &kinds::SOMEONE)), (1, 1));
    assert_eq!(need_of(&mut vault, &two[0]), Need::Settled(someone));
    vault.erase(&second_message, home());
    vault.erase(&second, home());
    let tables = vault.tables_holding(b"Okonkwo-Vale");
    vault.reopen();
    assert!(tables.is_empty(), "no row holds the name after the last turn that said it is erased: {tables:?}");
    assert_eq!((rows_of_the_pack(&mut vault), stored_of_kind(&mut vault, &kinds::SOMEONE)), (0, 0));
}

#[test]
fn the_take_back_of_a_confirm_under_another_label_leaves_no_later_mention_settled_as_that_person() {
    let mut vault = vault();
    let robert = person(&mut vault, "Robert Smith", home());
    let first = turn(&mut vault, "Bobby called");
    let one = observe(&mut vault, &first, &[(0, 5)]);
    vault.tick_after(1_000);
    let made = links(&mut vault, &first)[0].binding.clone();
    assert!(matches!(made, Binding::Provisional(_)));
    let confirmed: SettleOutput = vault.owner(verbs::SETTLE, &SettleArgs { mention: one[0].clone(), choice: Choice::Entity(robert) }, home());
    assert_eq!(confirmed.binding, Binding::Known(robert));
    let later = turn(&mut vault, "Bobby wrote");
    let two = observe(&mut vault, &later, &[(0, 5)]);
    let own = turn(&mut vault, "Robert Smith came");
    let three = observe(&mut vault, &own, &[(0, 12)]);
    vault.tick_after(1_000);
    assert_eq!(need_of(&mut vault, &two[0]), Need::Settled(robert), "the later mention found the person through the row");

    let undone: UnsettleOutput = vault.owner(verbs::UNSETTLE, &UnsettleArgs { mention: one[0].clone() }, home());
    assert!(undone.restored);
    assert_eq!(need_of(&mut vault, &two[0]), Need::Asked { candidates: vec![] }, "after the take-back no sender acts for the person on the later mention");
    assert_eq!(links(&mut vault, &later)[0].binding, made, "it names the provisional row again");
    assert_eq!(need_of(&mut vault, &three[0]), Need::Settled(robert), "a mention of the person's own label is the key's, not the row's, and stays");
}

#[test]
fn a_link_with_no_candidate_left_takes_someone_new_or_an_entity_of_its_kind_and_a_known_link_is_taken_back() {
    let mut vault = vault();
    // A role phrase of a turn with no author: the lookup stores no candidate and makes no row.
    let said = turn(&mut vault, "my manager called");
    let phrase = observe(&mut vault, &said, &[(0, 10)]);
    let ann = person(&mut vault, "Ann Lee", home());
    let other = person(&mut vault, "Cy Dunn", home());
    let hill: Id = vault.owner(tag_stand_in::PUT_PLACE, &Text("Dunn Hill".into()), home());
    let sent = turn(&mut vault, "send it to Ann Lee");
    let named = observe(&mut vault, &sent, &[(11, 18)]);
    vault.tick_after(1_000);
    assert_eq!(links(&mut vault, &said)[0].binding, Binding::Candidates(vec![]));
    let manager = someone_new(&mut vault, &phrase[0]);
    assert_eq!((stored_of_kind(&mut vault, &kinds::PROVISIONAL), stored_of_kind(&mut vault, &kinds::SOMEONE)), (1, 1), "the row is made from the mention's own observation, and one entity is put");
    assert_eq!(need_of(&mut vault, &phrase[0]), Need::Settled(manager));

    // A link the lookup bound by the key is KNOWN; the take-back says "not that person" and stands over a replay.
    assert_eq!(need_of(&mut vault, &named[0]), Need::Settled(ann));
    let undone: UnsettleOutput = vault.owner(verbs::UNSETTLE, &UnsettleArgs { mention: named[0].clone() }, home());
    assert!(undone.restored, "a known link is taken back as well as a settled one");
    assert_eq!(need_of(&mut vault, &named[0]), Need::Asked { candidates: vec![] });
    observe_at(&mut vault, &sent, &[(11, 18)], Moment(1));
    vault.tick_after(1_000);
    assert_eq!(links(&mut vault, &sent)[0].binding, Binding::Candidates(vec![]), "the lookup does not bind it again");
    // With no candidate left an entity of the label's kind is chosen; a place is not a person.
    let refusal = refused(vault.owner_answer(verbs::SETTLE, &SettleArgs { mention: named[0].clone(), choice: Choice::Entity(EntityId(hill)) }, home()));
    assert_eq!(refusal.word, pack_entity_resolution::words::NO_SUCH_ENTITY);
    let chosen: SettleOutput = vault.owner(verbs::SETTLE, &SettleArgs { mention: named[0].clone(), choice: Choice::Entity(other) }, home());
    assert_eq!(chosen.binding, Binding::Known(other));
    assert_eq!(need_of(&mut vault, &named[0]), Need::Settled(other));
}

#[test]
fn the_entity_someone_new_put_is_chosen_for_another_provisional_mention_of_its_kind() {
    let mut vault = vault();
    let first = turn(&mut vault, "Bo Quint called");
    let one = observe(&mut vault, &first, &[(0, 8)]);
    let nickname = turn(&mut vault, "Bobo called");
    let two = observe(&mut vault, &nickname, &[(0, 4)]);
    vault.tick_after(1_000);
    let someone = someone_new(&mut vault, &one[0]);
    let chosen: SettleOutput = vault.owner(verbs::SETTLE, &SettleArgs { mention: two[0].clone(), choice: Choice::Entity(someone) }, home());
    assert_eq!(chosen.binding, Binding::Known(someone), "the nickname is the person put, not a twin");
    assert_eq!(stored_of_kind(&mut vault, &kinds::SOMEONE), 1, "no second entity is made");
    let later = turn(&mut vault, "Bobo wrote");
    let three = observe(&mut vault, &later, &[(0, 4)]);
    vault.tick_after(1_000);
    assert_eq!(need_of(&mut vault, &three[0]), Need::Settled(someone), "a later mention of the nickname finds the person through its row");
}

#[test]
fn a_batch_of_this_pack_that_writes_a_claim_or_merges_two_entities_is_refused_by_the_gate() {
    let build = Build::default().with_pack(tag_stand_in::declaration(), tag_stand_in::body()).with_pack(declaration(), forbidden_batches::body());
    let mut vault = Vault::open(build);
    vault.install(&tag_stand_in::declaration());
    vault.install(&declaration());
    let (kept, gone) = (person(&mut vault, "Ann Lee", home()), person(&mut vault, "Ann Li", home()));
    let claim = refused(vault.owner_answer(verbs::SETTLE, &(kept.0, gone.0), home()));
    assert_eq!(claim.word.as_str(), "gate.not_your_table", "the Gate refuses a claim in this pack's batch: {}", claim.why);
    let merge = refused(vault.owner_answer(verbs::UNSETTLE, &(kept.0, gone.0), home()));
    assert_eq!(merge.word.as_str(), "gate.not_your_table", "the Gate refuses a merge in this pack's batch: {}", merge.why);
    let stored = vault.stored_rows();
    vault.reopen();
    assert_eq!(stored.iter().filter(|(key, _)| key.table == core_pack_api::rows::memory::TABLE_CLAIM).count(), 0, "no claim is stored");
    let labels: Vec<String> = stored.iter().filter(|(_, row)| row.kind == tag_stand_in::PERSON).filter_map(|(_, row)| row.read::<core_pack_api::rows::memory::EntityBody>()).map(|body| body.label).collect();
    assert!(labels.len() == 2 && labels.contains(&"Ann Lee".to_string()) && labels.contains(&"Ann Li".to_string()), "both entities stand as they were: {labels:?}");
}

#[test]
fn the_take_back_of_a_later_answer_goes_one_step_back_and_never_restores_the_entity_the_person_rejected() {
    for someone_new_is_the_later_answer in [false, true] {
        let mut vault = vault();
        let ann = person(&mut vault, "Ann Lee", home());
        let other = person(&mut vault, "Cy Dunn", home());
        let sent = turn(&mut vault, "send it to Ann Lee");
        let named = observe(&mut vault, &sent, &[(11, 18)]);
        vault.tick_after(1_000);
        assert_eq!(need_of(&mut vault, &named[0]), Need::Settled(ann), "the lookup binds the name to the person");
        // "Not Ann": the person's answer.
        let not_ann: UnsettleOutput = vault.owner(verbs::UNSETTLE, &UnsettleArgs { mention: named[0].clone() }, home());
        assert!(not_ann.restored);
        // A later answer: another entity of the kind, or someone new.
        let later = match someone_new_is_the_later_answer {
            true => someone_new(&mut vault, &named[0]),
            false => {
                let chosen: SettleOutput = vault.owner(verbs::SETTLE, &SettleArgs { mention: named[0].clone(), choice: Choice::Entity(other) }, home());
                assert_eq!(chosen.binding, Binding::Known(other));
                other
            }
        };
        assert_eq!(need_of(&mut vault, &named[0]), Need::Settled(later));
        // The later answer is taken back: one step back, to "not Ann", never past it to what the lookup had bound.
        let undone: UnsettleOutput = vault.owner(verbs::UNSETTLE, &UnsettleArgs { mention: named[0].clone() }, home());
        assert!(undone.restored);
        assert_eq!(need_of(&mut vault, &named[0]), Need::Asked { candidates: vec![] }, "no sender acts for the person rejected (someone new: {someone_new_is_the_later_answer})");
        let stored = stored_links(&mut vault);
        assert!(stored.iter().all(|link| link.binding != Binding::Known(ann)), "no stored link names the person rejected as known: {stored:?}");
        observe_at(&mut vault, &sent, &[(11, 18)], Moment(1));
        vault.tick_after(1_000);
        assert_eq!(links(&mut vault, &sent)[0].binding, Binding::Candidates(vec![]), "the answer \"not Ann\" stands over a replay of the observation");
        assert_eq!(need_of(&mut vault, &named[0]), Need::Asked { candidates: vec![] });
    }
}

#[test]
fn a_confirm_stands_when_the_first_turn_that_said_the_name_is_erased_and_its_take_back_takes_every_link_back() {
    let mut vault = vault();
    let robert = person(&mut vault, "Robert Smith", home());
    let (first, message) = turn_and_message(&mut vault, "Bobby called");
    let one = observe(&mut vault, &first, &[(0, 5)]);
    let second = turn(&mut vault, "Bobby wrote");
    let two = observe(&mut vault, &second, &[(0, 5)]);
    let other = turn(&mut vault, "Bobby came");
    let three = observe(&mut vault, &other, &[(0, 5)]);
    vault.tick_after(1_000);
    let made = links(&mut vault, &second)[0].binding.clone();
    assert!(matches!(made, Binding::Provisional(_)));
    let confirmed: SettleOutput = vault.owner(verbs::SETTLE, &SettleArgs { mention: one[0].clone(), choice: Choice::Entity(robert) }, home());
    assert_eq!(confirmed.binding, Binding::Known(robert));
    assert_eq!(need_of(&mut vault, &two[0]), Need::Settled(robert));

    vault.erase(&message, home());
    vault.erase(&first, home());
    assert_eq!(stored_of_kind(&mut vault, &kinds::PROVISIONAL), 0, "the row went with the first turn that said the name");
    let later = turn(&mut vault, "Bobby left");
    let four = observe(&mut vault, &later, &[(0, 5)]);
    vault.tick_after(1_000);
    assert_eq!(need_of(&mut vault, &four[0]), Need::Settled(robert), "the person's answer is not lost by the erase of one turn: a later mention is known through the row made anew");

    // The take-back of the confirm, on another turn's link, takes back every link the confirm wrote and the later one.
    let undone: UnsettleOutput = vault.owner(verbs::UNSETTLE, &UnsettleArgs { mention: two[0].clone() }, home());
    assert!(undone.restored);
    for mention in [&two[0], &three[0], &four[0]] {
        assert_eq!(need_of(&mut vault, mention), Need::Asked { candidates: vec![] }, "after the take-back no sender acts for the person on any mention of the name");
    }
    let stored = stored_links(&mut vault);
    assert!(stored.len() == 3 && stored.iter().all(|link| link.binding == made), "every link names the provisional row again: {stored:?}");
    let last = turn(&mut vault, "Bobby is back");
    observe(&mut vault, &last, &[(0, 5)]);
    vault.tick_after(1_000);
    assert_eq!(links(&mut vault, &last)[0].binding, made, "and the next mention finds nobody known");
}

#[test]
fn a_replay_of_a_turn_whose_link_went_with_an_erased_entity_does_not_refuse_the_entry_that_hears() {
    let mut vault = vault();
    let ann = person(&mut vault, "Ann Lee", home());
    let sent = turn(&mut vault, "send it to Ann Lee");
    let named = observe(&mut vault, &sent, &[(11, 18)]);
    let other = turn(&mut vault, "Cy Dunn called");
    vault.tick_after(1_000);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, ann.0), home());
    assert!(stored_links(&mut vault).is_empty(), "the link went with the entity it named as a source");
    // The turn is read again, and another turn is observed in the same stretch. The erase closed the first
    // mention's link key for good: the entry that hears passes that mention over and is not refused (`tick_after`
    // fails on a refused act), so the rest of the stretch is linked.
    observe_at(&mut vault, &sent, &[(11, 18)], Moment(1));
    let cy = observe(&mut vault, &other, &[(0, 7)]);
    vault.tick_after(1_000);
    let stored = stored_links(&mut vault);
    assert_eq!(stored.iter().map(|link| &link.mention).collect::<Vec<_>>(), vec![&cy[0]], "the other turn is linked; the mention whose key the erase took has no link: {stored:?}");
    assert_eq!(need_of(&mut vault, &named[0]), Need::NoLink, "and no sender acts for it");
}

#[test]
fn an_archive_of_the_person_keeps_the_stored_link_and_the_persons_answer_over_a_replay_of_the_observation() {
    let mut vault = vault();
    let (a, _b) = (person(&mut vault, "Ann Lee", home()), person(&mut vault, "Ann Lee", home()));
    let said = turn(&mut vault, "send it to Ann Lee");
    let mentions = observe(&mut vault, &said, &[(11, 18)]);
    vault.tick_after(1_000);
    let chosen: SettleOutput = vault.owner(verbs::SETTLE, &SettleArgs { mention: mentions[0].clone(), choice: Choice::Entity(a) }, home());
    assert_eq!(chosen.binding, Binding::Known(a));
    let archive = core_pack_api::base::register::Name::new("memory.archive");
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&RowKey::by_id(TABLE_ENTITY, a.0)).unwrap(), ..Default::default() };
    done(vault.call(None, archive.clone(), frame, home()), &archive);
    assert_ne!(need_of(&mut vault, &mentions[0]), Need::Settled(a), "no sender acts for a person put away");
    // The tagger reads the turn again. An archive is not an erase: the entry that hears is not refused (`tick_after`
    // fails on a refused act) and the stored link and the person's answer in it stay as they are.
    observe_at(&mut vault, &said, &[(11, 18)], Moment(1));
    vault.tick_after(1_000);
    let stored = stored_links(&mut vault);
    assert!(stored.len() == 1 && stored[0].binding == Binding::Known(a) && stored[0].state == LinkState::Settled, "an archive keeps the link and the answer: {stored:?}");
}

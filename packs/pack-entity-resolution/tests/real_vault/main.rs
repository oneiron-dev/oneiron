//! The pack in a real, rooted vault through the Gate (the set-up of `proofs-host`): install, call, tick. The
//! observation comes from a stand-in in the place of `tag` (`tag_stand_in`), in exactly the form `tag` publishes.
//!
//! The stand-in keeps an observation as a derived Record of Memory's (the lead's answer of 2 Dec: a pack's own act is
//! given no row of another pack's plain table, ENTRES-N1), so the entry that hears is told of it. A sentence proved
//! so is "PASSED against a test pack in the place of tagging (a Record of Memory's)".

mod forbidden_batches;
mod inside_work;
mod resolve_turn;
mod tag_stand_in;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use pack_entity_resolution::forms::{Binding, Choice, Link, MentionAt, Need, NeedArgs, NeedOutput, ReadArgs, ReadOutput, Rung, SettleArgs, SettleOutput, UnsettleArgs, UnsettleOutput};
use pack_entity_resolution::tag_forms::{Envelope, MadeBy, Mention, Mood, Observation, Reading};
use pack_entity_resolution::{declaration, kinds, verbs};
use proofs_host::{Build, Vault, refused};
use tag_stand_in::{Observe, Text};

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("resolve.tests"), &[b"home"]))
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
    let observation = observation(spans, observed_at);
    let _: Id = vault.owner(tag_stand_in::OBSERVE, &Observe { turn: turn.clone(), observation }, home());
    spans.iter().map(|(start, end)| MentionAt { turn: turn.clone(), message: 0, start: *start, end: *end }).collect()
}

fn observation(spans: &[(u32, u32)], observed_at: Moment) -> Observation {
    let id = |s: &[u8]| Id::of(Purpose::new("resolve.tests"), &[s]);
    let envelope = Envelope {
        input_hash: id(b"in"),
        text_hash: None,
        reading: Reading::First,
        made_by: MadeBy::Tagger,
        model: "stand-in-tagger".into(),
        stack: None,
        labels_hash: id(b"labels"),
    };
    let mentions = spans
        .iter()
        .map(|(start, end)| Mention {
            message: 0,
            start: *start,
            end: *end,
            label: "person".into(),
            confidence: 0.9,
            antecedent: None,
        })
        .collect();
    Observation {
        envelope,
        mentions,
        relations: None,
        mood: Mood::default(),
        context_links: vec![],
        speaker_links: vec![],
        observed_at,
        messages: vec![],
    }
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

fn links(vault: &mut Vault, turn: &RowKey) -> Vec<Link> {
    let read: ReadOutput = vault.owner(verbs::READ, &ReadArgs::Turns(vec![turn.clone()]), home());
    read.links
}

fn stored_links(vault: &mut Vault) -> Vec<Link> {
    let found = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::LINK).filter_map(|(_, row)| row.read_in_form::<Link>().ok()).collect();
    vault.reopen();
    found
}

/// How many stored rows are of `kind` (the vault is closed for the scan and opened again).
fn stored_of_kind(vault: &mut Vault, kind: &core_pack_api::base::register::Name) -> usize {
    let n = vault.stored_rows().into_iter().filter(|(_, row)| &row.kind == kind).count();
    vault.reopen();
    n
}

fn need_of(vault: &mut Vault, mention: &MentionAt) -> Need {
    let need: NeedOutput = vault.owner(verbs::NEED, &to_send(mention), home());
    need.need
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

#[test]
fn spans_with_the_same_start_keep_independent_links() {
    use pack_entity_resolution::forms::link_key;

    let mut vault = vault();
    let ann = person(&mut vault, "Ann", home());
    let ann_li = person(&mut vault, "Ann Li", home());
    let said = turn(&mut vault, "Ann Li called");
    let spans = observe(&mut vault, &said, &[(0, 3), (0, 6)]);
    vault.tick_after(1_000);

    assert_ne!(link_key(&spans[0]), link_key(&spans[1]));
    assert_eq!(need_of(&mut vault, &spans[0]), Need::Settled(ann));
    assert_eq!(need_of(&mut vault, &spans[1]), Need::Settled(ann_li));
}

#[test]
fn someone_new_keeps_authorless_roles_separate_across_observations() {
    let mut vault = vault();
    let first = turn(&mut vault, "my manager called");
    let second = turn(&mut vault, "my manager wrote");
    let called = observe(&mut vault, &first, &[(0, 10)]);
    let wrote = observe(&mut vault, &second, &[(0, 10)]);
    vault.tick_after(1_000);

    let caller = someone_new(&mut vault, &called[0]);
    let writer = someone_new(&mut vault, &wrote[0]);
    assert_ne!(caller, writer);
    assert_eq!(need_of(&mut vault, &called[0]), Need::Settled(caller));
    assert_eq!(need_of(&mut vault, &wrote[0]), Need::Settled(writer));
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

// Guards: resolve names no entity to a reader who is not shown that entity.
#[test]
fn resolve_read_names_no_entity_the_reader_is_not_shown() {
    let mut vault = vault();
    let unseen = person(&mut vault, "Ann Lee", home());
    let said = turn(&mut vault, "I met Ann Lee today");
    let mentions = observe(&mut vault, &said, &[(6, 13)]);
    vault.tick_after(1_000);
    assert_eq!(read(&mut vault, &said)[0].1, Binding::Known(unseen), "the Owner is shown the contact and reads it known");
    // The contact archived: the member's place still reaches it, her view no longer shows it.
    let entity = RowKey::by_id(TABLE_ENTITY, unseen.0);
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&entity).expect("plain data"), ..core_pack_api::ActInput::default() };
    proofs_host::done(vault.owner_frame(core_pack_api::base::register::Name::new("memory.archive"), frame, home()), &core_pack_api::base::register::Name::new("memory.archive"));
    let member = vault.let_in("a member at home", Some(home()));
    let answer = vault.call_as(&member.key, verbs::READ, &ReadArgs::Turns(vec![said.clone()]), home());
    let read_out: ReadOutput = proofs_host::decode(&proofs_host::done(answer, &verbs::READ).0);
    assert_eq!(read_out.links.iter().map(|link| (&link.mention, &link.binding)).collect::<Vec<_>>(), vec![(&mentions[0], &Binding::Candidates(vec![]))], "the member is served the mention as if the contact were absent");
}

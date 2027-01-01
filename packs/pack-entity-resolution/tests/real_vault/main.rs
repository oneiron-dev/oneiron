//! Test the real resolver and the Gate against tag observations stored as Memory records.

mod former_person_name;
mod inside_work;
mod resolve_turn;
#[path = "../../../test_agent_pack.rs"]
pub mod support;
mod tag_stand_in;

use core_gate::core_body::part_a::memory::{ARCHIVE, PUT_ENTITY, PutEntityInput};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{Answer, CompiledBody};
use pack_entity_resolution::forms::{
    Binding, Choice, Link, MentionAt, Need, NeedArgs, NeedOutput, ReadArgs, ReadOutput, Rung, SettleArgs,
    SettleOutput, UnsettleArgs, UnsettleOutput,
};
use pack_entity_resolution::tag_forms::{Envelope, MadeBy, Mention, Mood, Observation, Reading};
use pack_entity_resolution::{declaration, kinds, verbs};
use proofs_host::{Build, Steered, Steps, Vault, done, refused};
use support::installed;

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("resolve.tests"), &[b"home"]))
}

fn setup(
    tagger: impl CompiledBody + Send + Sync + 'static,
    resolver: impl CompiledBody + Send + Sync + 'static,
) -> Build {
    Build::default().with_pack(tag_stand_in::declaration(), tagger).with_pack(declaration(), resolver)
}

fn vault() -> Vault {
    installed(setup(tag_stand_in::body(), pack_entity_resolution::body()))
}

fn steered(steps: &Steps) -> Vault {
    installed(setup(
        Steered::new(tag_stand_in::body(), steps.clone()),
        Steered::new(pack_entity_resolution::body(), steps.clone()),
    ))
}

fn turn(vault: &mut Vault, text: &str) -> RowKey {
    let (turn, _): (Id, Id) = vault.owner(tag_stand_in::PUT_TURN, &text, home());
    RowKey::by_id(TABLE_ENTITY, turn)
}

fn entity(kind: Name, origin: &str, label: &str, aliases: &[&str]) -> PutEntityInput {
    PutEntityInput {
        kind,
        origin: origin.as_bytes().to_vec(),
        label: label.into(),
        fields: aliases.iter().enumerate().map(|(n, a)| (format!("alias.{n}"), a.to_string())).collect(),
        level: 0,
        written_from: vec![],
    }
}

fn put(v: &mut Vault, kind: Name, origin: &str, label: &str, aliases: &[&str]) -> EntityId {
    let key: RowKey = v.owner_at(PUT_ENTITY, &entity(kind, origin, label, aliases), home());
    assert_eq!(key.table, TABLE_ENTITY);
    EntityId(Id::from_stored(&key.key).unwrap())
}

fn person(vault: &mut Vault, label: &str) -> EntityId {
    EntityId(vault.owner(tag_stand_in::PUT_PERSON, &label, home()))
}

fn observe(vault: &mut Vault, turn: &RowKey, spans: &[(u32, u32)]) -> Vec<MentionAt> {
    publish(vault, turn, observation(spans, Moment(0)))
}

fn publish(vault: &mut Vault, turn: &RowKey, observation: Observation) -> Vec<MentionAt> {
    let places = observation
        .mentions
        .iter()
        .map(|m| MentionAt { turn: turn.clone(), message: m.message, start: m.start, end: m.end })
        .collect();
    let _: Id = vault.owner(tag_stand_in::OBSERVE, &(turn, observation), home());
    places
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

fn read(vault: &mut Vault, turn: &RowKey) -> Vec<(MentionAt, Binding, Rung)> {
    links(vault, turn).into_iter().map(|link| (link.mention, link.binding, link.rung)).collect()
}

fn rows_of_the_pack(vault: &mut Vault) -> usize {
    vault
        .rows_and_reopen()
        .iter()
        .filter(|(key, _)| key.table == kinds::LINK || key.table == kinds::PROVISIONAL)
        .count()
}

#[test]
fn resolve_read_decides_a_known_name_by_the_exact_key_rung_writes_nothing_and_reads_the_same_after_a_reopen() {
    let mut vault = vault();
    let ann = person(&mut vault, "Ann Lee");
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
    vault
        .rows_and_reopen()
        .iter()
        .filter(|(key, _)| key.table == kinds::LINK)
        .map(|(_, row)| row.read_in_form::<Link>().unwrap())
        .collect()
}

fn stored_of_kind(vault: &mut Vault, kind: &Name) -> usize {
    vault.rows_and_reopen().iter().filter(|(_, row)| &row.kind == kind).count()
}

fn need_of(vault: &mut Vault, mention: &MentionAt) -> Need {
    let args = NeedArgs { mention: mention.clone(), leaves_vault: true };
    let need: NeedOutput = vault.owner(verbs::NEED, &args, home());
    assert_eq!(need.mention, *mention);
    need.need
}

fn settle(vault: &mut Vault, mention: &MentionAt, choice: Choice) -> Binding {
    let args = SettleArgs { mention: mention.clone(), choice };
    let settled: SettleOutput = vault.owner(verbs::SETTLE, &args, home());
    settled.binding
}

fn someone_new(vault: &mut Vault, mention: &MentionAt) -> EntityId {
    match settle(vault, mention, Choice::SomeoneNew) {
        Binding::Known(someone) => someone,
        other => panic!("someone new should be known: {other:?}"),
    }
}

fn confirm(vault: &mut Vault, mention: &MentionAt, who: EntityId) {
    assert_eq!(settle(vault, mention, Choice::Entity(who)), Binding::Known(who));
}

fn take_back(vault: &mut Vault, mention: &MentionAt) {
    let args = UnsettleArgs { mention: mention.clone() };
    let undone: UnsettleOutput = vault.owner(verbs::UNSETTLE, &args, home());
    assert!(undone.restored);
}

#[test]
fn spans_with_the_same_start_keep_independent_links() {
    use pack_entity_resolution::forms::link_key;

    let mut vault = vault();
    let ann = person(&mut vault, "Ann");
    let ann_li = person(&mut vault, "Ann Li");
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
    let ann = person(&mut vault, "Ann Lee");
    let other = person(&mut vault, "Cy Dunn");
    let hill = put(&mut vault, tag_stand_in::PLACE, "hill", "Dunn Hill", &[]);
    let sent = turn(&mut vault, "send it to Ann Lee");
    let named = observe(&mut vault, &sent, &[(11, 18)]);
    vault.tick_after(1_000);
    assert_eq!(links(&mut vault, &said)[0].binding, Binding::Candidates(vec![]));
    let manager = someone_new(&mut vault, &phrase[0]);
    assert_eq!(
        (stored_of_kind(&mut vault, &kinds::PROVISIONAL), stored_of_kind(&mut vault, &kinds::SOMEONE)),
        (1, 1),
        "the row is made from the mention's own observation, and one entity is put"
    );
    assert_eq!(need_of(&mut vault, &phrase[0]), Need::Settled(manager));

    // A link the lookup bound by the key is KNOWN; the take-back says "not that person" and stands over a replay.
    assert_eq!(need_of(&mut vault, &named[0]), Need::Settled(ann));
    take_back(&mut vault, &named[0]);
    assert_eq!(need_of(&mut vault, &named[0]), Need::Asked { candidates: vec![] });
    publish(&mut vault, &sent, observation(&[(11, 18)], Moment(1)));
    vault.tick_after(1_000);
    assert_eq!(
        links(&mut vault, &sent)[0].binding,
        Binding::Candidates(vec![]),
        "the lookup does not bind it again"
    );
    // With no candidate left an entity of the label's kind is chosen; a place is not a person.
    let wrong_kind = SettleArgs { mention: named[0].clone(), choice: Choice::Entity(hill) };
    let refusal = refused(vault.owner_answer(verbs::SETTLE, &wrong_kind, home()));
    assert_eq!(refusal.word, pack_entity_resolution::words::NO_SUCH_ENTITY);
    confirm(&mut vault, &named[0], other);
    assert_eq!(need_of(&mut vault, &named[0]), Need::Settled(other));
}

#[test]
fn a_batch_of_this_pack_that_writes_a_claim_or_merges_two_entities_is_refused_by_the_gate() {
    use core_pack_api::rows::memory::{ClaimId, EntityBody, TABLE_CLAIM, claim_key};
    use core_pack_api::rows::store::{Batch, Draft};

    let steps = Steps::default();
    let mut vault = steered(&steps);
    let kept = person(&mut vault, "Ann Lee");
    let gone = person(&mut vault, "Ann Li");
    let claim = Draft::of(claim_key(kept, ClaimId(gone.0)), TABLE_CLAIM, home(), &"a claim drafted by hand");
    let merged = EntityBody::new(tag_stand_in::PERSON, "Ann Lee, Ann Li");
    let overwrite = Draft::of(RowKey::by_id(TABLE_ENTITY, kept.0), tag_stand_in::PERSON, home(), &merged);
    let merge = Batch::new().put(overwrite).delete(RowKey::by_id(TABLE_ENTITY, gone.0));
    for (verb, batch) in [(verbs::SETTLE, Batch::new().put(claim)), (verbs::UNSETTLE, merge)] {
        steps.next(verb.clone(), move |_| Ok(Answer { batch, ..Answer::default() }));
        let refusal = refused(vault.owner_answer(verb, &(kept.0, gone.0), home()));
        assert_eq!(refusal.word.as_str(), "gate.not_your_table", "{}", refusal.why);
    }
    let stored = vault.rows_and_reopen();
    assert!(!stored.iter().any(|(key, _)| key.table == TABLE_CLAIM));
    let mut labels: Vec<_> = stored
        .iter()
        .filter(|(_, row)| row.kind == tag_stand_in::PERSON)
        .map(|(_, row)| row.read::<EntityBody>().unwrap().label)
        .collect();
    labels.sort();
    assert_eq!(labels, ["Ann Lee", "Ann Li"]);
}

// Guards: resolve names no entity to a reader who is not shown that entity.
#[test]
fn resolve_read_names_no_entity_the_reader_is_not_shown() {
    let mut vault = vault();
    let unseen = person(&mut vault, "Ann Lee");
    let said = turn(&mut vault, "I met Ann Lee today");
    let mentions = observe(&mut vault, &said, &[(6, 13)]);
    vault.tick_after(1_000);
    assert_eq!(read(&mut vault, &said)[0].1, Binding::Known(unseen), "the Owner is shown the contact and reads it known");
    // The contact archived: the member's place still reaches it, her view no longer shows it.
    let entity = RowKey::by_id(TABLE_ENTITY, unseen.0);
    done(vault.call_at(None, ARCHIVE, &entity, home()), &ARCHIVE);
    let member = vault.let_in("a member at home", Some(home()));
    let read_out: ReadOutput = vault.done_by(Some(member.key), verbs::READ, &ReadArgs::Turns(vec![said]), home());
    assert_eq!(read_out.links.len(), 1);
    assert_eq!(read_out.links[0].mention, mentions[0]);
    assert_eq!(read_out.links[0].binding, Binding::Candidates(vec![]));
}

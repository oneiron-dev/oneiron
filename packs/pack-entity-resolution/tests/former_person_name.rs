//! A mention that says a person's FORMER name: `resolve.read` gives that very person, known by the
//! exact key, and the entry that hears makes no new one. A former name is a string the person's
//! own entity keeps in a field `alias.<decimal ordinal>`. Every call goes through the Gate of a
//! real, rooted vault (`proofs-host`). The observation comes from the stand-in in the place of
//! `tag`; the people are put by the Owner with the core's own `memory.put_entity`, so they are of
//! whatever kind the label map names.

#[path = "real_vault/tag_stand_in.rs"]
mod tag_stand_in;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{
    EntityBody, EntityId, OwnerAccess, TABLE_ENTITY, TABLE_OWNER_ACCESS,
};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Row, RowKey, Shape, View, row_positional};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome,
    HookPoint, Pin, Version,
};
use pack_entity_resolution::forms::{
    Binding, Choice, Link, LinkState, MentionAt, Need, NeedArgs, NeedOutput, ReadArgs, ReadOutput,
    Rung, SettleArgs, SettleOutput, UnsettleArgs, UnsettleOutput, provisional_id,
};
use pack_entity_resolution::tag_forms::{
    Antecedent, ContextLink, Envelope, MadeBy, Mention, Mood, Observation, Reading,
};
use pack_entity_resolution::{declaration, kinds, rungs, tag_forms, verbs};
use proofs_host::{Build, Vault, decode, done};
use proptest::collection::btree_map;
use proptest::prelude::*;
use serde::Deserialize;
use std::collections::BTreeMap;
use tag_stand_in::{OBSERVE, Observe, PERSON, PLACE, PUT_TURN, TagStandIn, Text};

const PEOPLE_PERSON: Name = Name::new("people.person");
const PUT_ENTITY: Name = Name::new("memory.put_entity");
const ARCHIVE: Name = Name::new("memory.archive");
const RESTORE: Name = Name::new("memory.restore");
const SEARCH: Name = Name::new("memory.search");
/// The most hits the lookup asks the word search for, for one mention.
const SEARCH_CEILING: u32 = 256;

type Fields = BTreeMap<String, String>;

fn place(name: &str) -> Place {
    Place::whole_world(Id::of(Purpose::new("resolve.tests"), &[name.as_bytes()]))
}

fn home() -> Place {
    place("home")
}

fn vault() -> Vault {
    vault_with(tag_stand_in::body())
}

fn vault_with(tagger: TagStandIn) -> Vault {
    vault_of(build_with(tagger), &[])
}

fn build_with(tagger: TagStandIn) -> Build {
    Build::default()
        .with_pack(tag_stand_in::declaration(), tagger)
        .with_pack(declaration(), pack_entity_resolution::body())
}

/// The vault of a build with the tagger, this pack and `more` installed.
fn vault_of(build: Build, more: &[Declaration]) -> Vault {
    let mut vault = Vault::open(build);
    for pack in [tag_stand_in::declaration(), declaration()]
        .iter()
        .chain(more)
    {
        vault.install(pack);
    }
    vault
}

/// Former names as an entity keeps them: `alias.0`, `alias.1` and so on.
fn former(names: &[&str]) -> Fields {
    let field = |(n, name): (usize, &&str)| (format!("alias.{n}"), name.to_string());
    names.iter().enumerate().map(field).collect()
}

/// The Owner's call of a verb of the core that reads its place from the frame: its output.
fn owner_at(vault: &mut Vault, at: Place, verb: Name, args: Vec<u8>) -> Vec<u8> {
    let frame = ActInput {
        place: Some(at.clone()),
        args,
        ..ActInput::default()
    };
    done(vault.owner_frame(verb.clone(), frame, at), &verb).0
}

/// The entity of a kind and an origin, put with the core's own verb: the same origin again writes
/// the same entity over.
fn put(
    vault: &mut Vault,
    at: Place,
    kind: Name,
    origin: &str,
    label: &str,
    fields: Fields,
) -> EntityId {
    // The verb's form in its order: the kind, the origin, the label, the fields, the level, the
    // sources.
    let entity = (
        kind,
        origin.as_bytes(),
        label,
        fields,
        0u8,
        Vec::<RowKey>::new(),
    );
    let args = postcard::to_allocvec(&entity).expect("plain data");
    let key: RowKey = decode(&owner_at(vault, at, PUT_ENTITY, args));
    EntityId(Id::from_stored(&key.key).expect("the key of an entity is its id"))
}

/// A person at home, of the kind the stand-in declares.
fn person(vault: &mut Vault, origin: &str, label: &str, former_names: &[&str]) -> EntityId {
    put(vault, home(), PERSON, origin, label, former(former_names))
}

fn key_of(entity: EntityId) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, entity.0)
}

/// `memory.archive` or `memory.restore` of a person at home.
fn put_away_or_back(vault: &mut Vault, verb: Name, entity: EntityId) {
    let args = postcard::to_allocvec(&key_of(entity)).expect("plain data");
    owner_at(vault, home(), verb, args);
}

/// A turn that says `text`.
fn turn(vault: &mut Vault, text: &str) -> RowKey {
    let (turn, _message): (Id, Id) = vault.owner(PUT_TURN, &Text(text.into()), home());
    RowKey::by_id(TABLE_ENTITY, turn)
}

/// The tagger's reading of a turn that says `text`: of each mention its words, its label and the
/// earlier mention it goes back to. One of a later `observed_at` is the turn's, and is heard again.
fn tag(
    vault: &mut Vault,
    turn: &RowKey,
    text: &str,
    said: &[(&str, &str, Option<u32>)],
    observed_at: Moment,
) -> Vec<MentionAt> {
    let id = |part: &[u8]| Id::of(Purpose::new("resolve.tests"), &[part]);
    let envelope = Envelope {
        input_hash: id(b"in"),
        text_hash: None,
        reading: Reading::First,
        made_by: MadeBy::Tagger,
        model: "stand-in-tagger".into(),
        stack: None,
        labels_hash: id(b"labels"),
    };
    let mention = |(words, label, back_to): &(&str, &str, Option<u32>)| {
        let start = text.find(words).expect("the turn says it") as u32;
        Mention {
            message: 0,
            start,
            end: start + words.len() as u32,
            label: label.to_string(),
            confidence: 0.9,
            antecedent: back_to.map(|mention| Antecedent {
                mention,
                confidence: None,
            }),
        }
    };
    let mentions: Vec<Mention> = said.iter().map(mention).collect();
    let at = |m: &Mention| MentionAt {
        turn: turn.clone(),
        message: 0,
        start: m.start,
        end: m.end,
    };
    let places = mentions.iter().map(at).collect();
    let observation = Observation {
        envelope,
        mentions,
        relations: None,
        mood: Mood {
            whole: None,
            carried: false,
            parts: vec![],
        },
        context_links: vec![],
        speaker_links: vec![],
        observed_at,
        messages: vec![],
    };
    let _: Id = vault.owner(
        OBSERVE,
        &Observe {
            turn: turn.clone(),
            observation,
        },
        home(),
    );
    places
}

/// A turn that says `text`, and the tagger's reading of `said` in it as a person's mention.
fn observe(vault: &mut Vault, text: &str, said: &str) -> MentionAt {
    let turn = turn(vault, text);
    tag(vault, &turn, text, &[(said, "person", None)], Moment(0)).remove(0)
}

/// The one link of a mention in an answer of `resolve.read`: its binding and its rung.
fn the_link(read: ReadOutput, mention: &MentionAt) -> (Binding, Rung) {
    let [link] = read.links.as_slice() else {
        panic!("one mention, one link: {read:?}")
    };
    assert_eq!(&link.mention, mention, "the link is the mention's");
    (link.binding.clone(), link.rung)
}

/// What `resolve.read` gives the Owner for a mention.
fn read(vault: &mut Vault, mention: &MentionAt) -> (Binding, Rung) {
    let turns = ReadArgs::Turns(vec![mention.turn.clone()]);
    the_link(vault.owner(verbs::READ, &turns, home()), mention)
}

/// The Owner's read of a name in a turn of its own, before any tick: the read itself looks it up.
fn read_of(vault: &mut Vault, name: &str) -> (Binding, Rung) {
    let mention = observe(vault, &format!("then {name} called"), name);
    read(vault, &mention)
}

fn known(entity: EntityId) -> (Binding, Rung) {
    (Binding::Known(entity), Rung::ExactKey)
}

/// All of them, in the order of their ids.
fn candidates<const N: usize>(mut entities: [EntityId; N]) -> (Binding, Rung) {
    entities.sort();
    (Binding::Candidates(entities.to_vec()), Rung::ExactKey)
}

/// What a read gives where the entry that hears would make a provisional person.
fn nobody() -> (Binding, Rung) {
    (Binding::Candidates(vec![]), Rung::Minted)
}

/// The stored rows of a kind (the vault is closed for the scan and opened again).
fn stored(vault: &mut Vault, kind: &Name) -> Vec<(RowKey, Row)> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter()
        .filter(|(_, row)| &row.kind == kind)
        .collect()
}

fn stored_links(vault: &mut Vault) -> Vec<Link> {
    let links = stored(vault, &kinds::LINK);
    links
        .iter()
        .map(|(_, row)| row.read_in_form().expect("a link"))
        .collect()
}

/// How many rows of its own the pack has stored: links and provisional people.
fn rows_of_the_pack(vault: &mut Vault) -> usize {
    stored(vault, &kinds::LINK).len() + stored(vault, &kinds::PROVISIONAL).len()
}

/// The entities the word index holds under a word of `name`, as many as the lookup asks for.
fn found_by_words(vault: &mut Vault, name: &str) -> Vec<EntityId> {
    #[derive(Deserialize)]
    struct Hit {
        key: RowKey,
        _score: f32,
        #[serde(with = "row_positional")]
        _row: Row,
    }
    // The verb's form in its order: the words, the vector, the tables, the limit.
    let query = (
        Some(name),
        None::<Vec<f32>>,
        vec![TABLE_ENTITY],
        SEARCH_CEILING,
    );
    let hits: Vec<Hit> = vault.owner(SEARCH, &query, home());
    let id = |hit: &Hit| EntityId(Id::from_stored(&hit.key.key).expect("an entity's key"));
    hits.iter().map(id).collect()
}

fn settle(vault: &mut Vault, mention: &MentionAt, choice: Choice) -> Binding {
    let args = SettleArgs {
        mention: mention.clone(),
        choice,
    };
    let settled: SettleOutput = vault.owner(verbs::SETTLE, &args, home());
    settled.binding
}

/// The row's case: a person renamed, and a turn that says the name he had.
#[test]
fn a_former_name_reads_as_that_very_person_known_by_the_exact_key_and_no_new_person_is_made() {
    let mut vault = vault();
    let robin = person(&mut vault, "robin", "Robin Vale", &[]);
    let renamed = person(&mut vault, "robin", "Robin Marsh", &["Robin Vale"]);
    assert_eq!(renamed, robin, "the same entity under a new label");
    let said = observe(&mut vault, "I met robin   VALE today", "robin   VALE");
    assert_eq!(
        read(&mut vault, &said),
        known(robin),
        "in any case, with any run of white space"
    );
    assert_eq!(rows_of_the_pack(&mut vault), 0, "a read writes nothing");

    vault.tick_after(1_000);
    let links = stored_links(&mut vault);
    assert_eq!(links.len(), 1, "{links:?}");
    assert_eq!(
        (links[0].binding.clone(), links[0].rung),
        known(robin),
        "the hearer stores the same"
    );
    assert_eq!(rows_of_the_pack(&mut vault), 1, "and no provisional person");
    assert_eq!(
        read(&mut vault, &said),
        known(robin),
        "the stored link is read as it was decided"
    );
}

#[test]
fn a_name_is_looked_up_in_the_kind_the_label_map_names_also_a_kind_no_word_index_holds() {
    let mut vault = vault_with(tag_stand_in::body_naming(&[("person", PEOPLE_PERSON)]));
    let former_name = former(&["Robin Vale"]);
    let robin = put(
        &mut vault,
        home(),
        PEOPLE_PERSON,
        "robin",
        "Robin Marsh",
        former_name,
    );
    let of_another_kind = person(&mut vault, "another", "Robin Vale", &["Robin Marsh"]);
    let by_words = found_by_words(&mut vault, "Robin Vale");
    assert_eq!(
        by_words,
        [of_another_kind],
        "the index holds no word of a `people.person`"
    );
    assert_eq!(
        read_of(&mut vault, "Robin Vale"),
        known(robin),
        "by his former name"
    );
    assert_eq!(
        read_of(&mut vault, "Robin Marsh"),
        known(robin),
        "and by his label"
    );

    vault.tick_after(1_000);
    let links = stored_links(&mut vault);
    let robins = links
        .iter()
        .filter(|link| link.binding == Binding::Known(robin))
        .count();
    assert_eq!(
        (links.len(), robins),
        (2, 2),
        "the entry that hears finds him too: {links:?}"
    );
    assert_eq!(
        rows_of_the_pack(&mut vault),
        2,
        "and makes no provisional person"
    );
}

#[test]
fn the_label_still_names_the_person_and_one_who_keeps_a_name_twice_is_one_candidate() {
    let mut vault = vault();
    let mut names = former(&["Robin Vale", "robin  vale", "ROBIN MARSH"]);
    names.insert("alias.10".into(), "Vee".into());
    let robin = put(&mut vault, home(), PERSON, "robin", "Robin Marsh", names);
    assert_eq!(
        read_of(&mut vault, "Robin Marsh"),
        known(robin),
        "by the label"
    );
    assert_eq!(
        read_of(&mut vault, "Robin Vale"),
        known(robin),
        "two former names are this one"
    );
    assert_eq!(
        read_of(&mut vault, "vee"),
        known(robin),
        "an ordinal of two digits"
    );
}

#[test]
fn everyone_of_that_label_or_former_name_is_a_candidate_once_in_the_order_of_the_ids() {
    let mut vault = vault();
    let by_label = person(&mut vault, "by label", "Robin Vale", &[]);
    let by_former = person(&mut vault, "by former name", "Robin Marsh", &["Robin Vale"]);
    let by_both = person(
        &mut vault,
        "by both",
        "Robin Vale",
        &["Robin Reed", "robin vale"],
    );
    person(&mut vault, "by neither", "Cy Dunn", &["Cyrus Dunn"]);
    let people = stored(&mut vault, &PERSON);
    let all = candidates([by_label, by_former, by_both]);
    let said = observe(&mut vault, "send it to Robin Vale", "Robin Vale");
    assert_eq!(read(&mut vault, &said), all);

    vault.tick_after(1_000);
    assert_eq!(
        read(&mut vault, &said),
        all,
        "the stored link holds them too"
    );
    let to_send = NeedArgs {
        mention: said,
        leaves_vault: true,
    };
    let need: NeedOutput = vault.owner(verbs::NEED, &to_send, home());
    let Need::Asked { candidates } = need.need else {
        panic!("one of three is no one: {need:?}")
    };
    assert_eq!(
        Binding::Candidates(candidates),
        all.0,
        "no sender goes ahead for any of them"
    );
    assert_eq!(
        stored(&mut vault, &PERSON),
        people,
        "nobody is merged: each stands as he was put"
    );
}

#[test]
fn a_part_of_a_former_name_or_one_that_sounds_like_it_names_nobody() {
    let mut vault = vault();
    person(&mut vault, "robin", "Robin Marsh", &["Robin Vale"]);
    for near in [
        "Robin",
        "Vale",
        "Robin Vale Junior",
        "RobinVale",
        "Robyn Vail",
    ] {
        assert_eq!(read_of(&mut vault, near), nobody(), "{near}");
    }
}

#[test]
fn a_name_in_a_field_that_is_not_alias_and_a_decimal_ordinal_names_nobody() {
    let mut vault = vault();
    let fields = [
        "alias",
        "alias.",
        "alias.first",
        "alias.1a",
        "alias.+1",
        "alias.1.0",
        "nickname",
    ];
    let fields = fields.map(|field| (field.to_string(), "Robin Vale".to_string()));
    let robin = put(
        &mut vault,
        home(),
        PERSON,
        "robin",
        "Robin Marsh",
        fields.into(),
    );
    let by_words = found_by_words(&mut vault, "Robin Vale");
    assert_eq!(by_words, [robin], "the word search does find him");
    assert_eq!(read_of(&mut vault, "Robin Vale"), nobody());
}

#[test]
fn a_place_that_keeps_the_name_is_no_candidate_for_a_persons_mention() {
    let mut vault = vault();
    put(
        &mut vault,
        home(),
        PLACE,
        "place",
        "Vale Hill",
        former(&["Robin Vale"]),
    );
    assert_eq!(read_of(&mut vault, "Robin Vale"), nobody());
    let robin = person(&mut vault, "robin", "Robin Marsh", &["Robin Vale"]);
    assert_eq!(read_of(&mut vault, "Robin Vale"), known(robin));
}

#[test]
fn a_person_the_reader_is_not_shown_is_no_candidate_by_a_former_name() {
    let mut vault = vault();
    let member = vault.let_in("a member at home", Some(home()));
    let (elsewhere, former_name) = (place("elsewhere"), former(&["Robin Vale"]));
    let away = put(
        &mut vault,
        elsewhere,
        PERSON,
        "away",
        "Robin Marsh",
        former_name,
    );
    let said = observe(&mut vault, "I met Robin Vale today", "Robin Vale");
    let read_by_the_member = |vault: &mut Vault| {
        let turns = ReadArgs::Turns(vec![said.turn.clone()]);
        let answer = vault.call_as(&member.key, verbs::READ, &turns, home());
        the_link(decode(&done(answer, &verbs::READ).0), &said)
    };
    assert_eq!(
        read(&mut vault, &said),
        known(away),
        "the Owner is shown him"
    );
    assert_eq!(
        read_by_the_member(&mut vault),
        nobody(),
        "the member is answered as if he were not"
    );

    let here = person(&mut vault, "here", "Robin Reed", &["Robin Vale"]);
    assert_eq!(read(&mut vault, &said), candidates([away, here]));
    assert_eq!(
        read_by_the_member(&mut vault),
        known(here),
        "and is told of no second one"
    );
    assert_eq!(rows_of_the_pack(&mut vault), 0, "no read wrote anything");
}

#[test]
fn an_archived_person_and_an_erased_one_are_found_by_no_former_name() {
    let mut vault = vault();
    let archived = person(&mut vault, "archived", "Robin Marsh", &["Robin Vale"]);
    let erased = person(&mut vault, "erased", "Robin Reed", &["Robin Vale"]);
    assert_eq!(
        read_of(&mut vault, "Robin Vale"),
        candidates([archived, erased])
    );
    put_away_or_back(&mut vault, ARCHIVE, archived);
    assert_eq!(read_of(&mut vault, "Robin Vale"), known(erased));
    vault.erase(&key_of(erased), home());
    // The ticks of the erase heard both turns with neither person shown: the name now has a
    // provisional person, as any name has that nobody goes by.
    let made = provisional_id(&home(), PERSON.as_str(), "Robin Vale", None);
    let provisional = (Binding::Provisional(made), Rung::ExactKey);
    assert_eq!(read_of(&mut vault, "Robin Vale"), provisional);
}

/// One the word index does not hold is not passed over because the index holds another of the name.
#[test]
fn a_person_the_word_index_does_not_hold_is_a_candidate_beside_one_it_holds() {
    let mut vault = vault();
    let held = person(&mut vault, "held", "Robin Vale", &[]);
    let back = person(&mut vault, "back", "Robin Marsh", &["Robin Vale"]);
    put_away_or_back(&mut vault, ARCHIVE, back);
    put_away_or_back(&mut vault, RESTORE, back);
    let by_words = found_by_words(&mut vault, "Robin Vale");
    assert_eq!(
        by_words,
        [held],
        "one back from the archive is indexed again at a later tick"
    );
    assert_eq!(read_of(&mut vault, "Robin Vale"), candidates([held, back]));
}

#[test]
fn a_former_name_is_found_when_the_word_search_comes_back_full_of_others() {
    let mut vault = vault();
    for n in 0..SEARCH_CEILING {
        put(
            &mut vault,
            home(),
            PLACE,
            &format!("place {n}"),
            "Robin Vale",
            former(&[]),
        );
    }
    let robin = person(&mut vault, "robin", "Robin Marsh", &["Robin Vale"]);
    let by_words = found_by_words(&mut vault, "Robin Vale");
    assert_eq!(
        by_words.len(),
        SEARCH_CEILING as usize,
        "the search is cut at its ceiling"
    );
    assert!(!by_words.contains(&robin), "before it comes to him");
    assert_eq!(read_of(&mut vault, "Robin Vale"), known(robin));
}

#[test]
fn a_settled_answer_stands_when_another_person_comes_to_keep_the_name() {
    let mut vault = vault();
    let cy = person(&mut vault, "cy", "Cy Dunn", &[]);
    let text = "Robin Vale called";
    let said = observe(&mut vault, text, "Robin Vale");
    vault.tick_after(1_000);
    assert_eq!(
        settle(&mut vault, &said, Choice::Entity(cy)),
        Binding::Known(cy)
    );
    let robin = person(&mut vault, "robin", "Robin Marsh", &["Robin Vale"]);
    tag(
        &mut vault,
        &said.turn,
        text,
        &[("Robin Vale", "person", None)],
        Moment(1),
    );
    vault.tick_after(1_000);
    let links = stored_links(&mut vault);
    assert_eq!(links.len(), 1, "{links:?}");
    let answer = (&links[0].binding, links[0].state);
    assert_eq!(
        answer,
        (&Binding::Known(cy), LinkState::Settled),
        "over a replay of the turn"
    );
    let anew = read_of(&mut vault, "Robin Vale");
    assert_eq!(
        anew,
        candidates([cy, robin]),
        "a new mention is decided for neither"
    );
}

/// A name confirmed as a person is named on the name's provisional row, and the take-back clears
/// the row. A link the key made by the person's own former name is not the row's and stays, as one
/// the key made by the label does.
#[test]
fn the_take_back_of_a_confirm_leaves_a_link_the_former_name_made() {
    let mut vault = vault();
    let first = observe(&mut vault, "Robin Vale called", "Robin Vale");
    vault.tick_after(1_000);
    let made = read(&mut vault, &first).0;
    assert!(
        matches!(made, Binding::Provisional(_)),
        "nobody has the name yet: {made:?}"
    );
    let robin = person(&mut vault, "robin", "Robin Marsh", &["Robin Vale"]);
    assert_eq!(
        settle(&mut vault, &first, Choice::Entity(robin)),
        Binding::Known(robin)
    );
    let later = observe(&mut vault, "Robin Vale wrote", "Robin Vale");
    vault.tick_after(1_000);
    assert_eq!(read(&mut vault, &later), known(robin));

    let take_back = UnsettleArgs {
        mention: first.clone(),
    };
    let undone: UnsettleOutput = vault.owner(verbs::UNSETTLE, &take_back, home());
    assert!(undone.restored);
    assert_eq!(
        read(&mut vault, &first).0,
        made,
        "the mention names its provisional person again"
    );
    assert_eq!(
        read(&mut vault, &later),
        known(robin),
        "the key still finds him by his former name"
    );
}

/// A mention with no link yet is read as the person an earlier mention of its turn names, though
/// that one's link is stored and its name is looked up for this mention alone.
#[test]
fn a_pronoun_with_no_link_yet_is_read_through_the_linked_mentions_it_goes_back_to() {
    let mut vault = vault();
    let robin = person(&mut vault, "robin", "Robin Marsh", &["Robin Vale"]);
    let text = "Robin Vale called and he said to ask him";
    let turn = turn(&mut vault, text);
    let said = [
        ("Robin Vale", "person", None),
        ("he", "pronoun", Some(0)),
        ("him", "pronoun", Some(1)),
    ];
    tag(&mut vault, &turn, text, &said[..2], Moment(0));
    vault.tick_after(1_000);
    assert_eq!(
        stored_links(&mut vault).len(),
        2,
        "the first two mentions have their links"
    );
    tag(&mut vault, &turn, text, &said, Moment(1));
    let turns = ReadArgs::Turns(vec![turn]);
    let answer: ReadOutput = vault.owner(verbs::READ, &turns, home());
    let links: Vec<_> = answer
        .links
        .into_iter()
        .map(|link| (link.binding, link.rung))
        .collect();
    let pronoun = (Binding::Known(robin), Rung::Context);
    assert_eq!(links, [known(robin), pronoun.clone(), pronoun]);
}

const PAGE: Name = Name::new("diary.page");

/// A pack with one kind of entity that only its holders read, as a private note is.
struct Diary(Declaration);

impl Diary {
    fn new() -> Diary {
        let page = KindDecl::new(PAGE, TABLE_ENTITY, Shape::Entity { document: None });
        let mut diary = Declaration::new(Name::new("diary"), Version::new(0, 1, 0));
        diary.body = BodyForm::Compiled;
        diary.kinds = vec![page.read_by(ReaderRule::Holders)];
        Diary(diary)
    }
}

impl CompiledBody for Diary {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        unreachable!("the diary has no verb, and was called by {name}")
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![])
    }
}

/// A lookup is given the entity rows, and the Gate puts the Owner down as a reader of each one that
/// another person holds. A read does not do that for a name whose link is stored, though its turn
/// has a mention that never gets a link.
#[test]
fn a_read_of_a_linked_name_puts_nobody_down_as_a_reader_of_a_private_row() {
    let diary = Diary::new();
    let packs = [diary.0.clone()];
    let build = build_with(tag_stand_in::body()).with_pack(diary.0.clone(), diary);
    let mut vault = vault_of(build, &packs);
    let ann = vault.let_in("ann", Some(home()));
    let page = (
        PAGE,
        b"page".as_slice(),
        "Of today",
        Fields::new(),
        0u8,
        Vec::<RowKey>::new(),
    );
    let args = postcard::to_allocvec(&page).expect("plain data");
    let frame = ActInput {
        place: Some(home()),
        args,
        ..ActInput::default()
    };
    done(
        vault.call(Some(ann.key), PUT_ENTITY, frame, home()),
        &PUT_ENTITY,
    );

    let robin = person(&mut vault, "robin", "Robin Marsh", &["Robin Vale"]);
    let text = "Robin Vale called on Monday";
    let turn = turn(&mut vault, text);
    let said = [("Robin Vale", "person", None), ("Monday", "date", None)];
    let mentions = tag(&mut vault, &turn, text, &said, Moment(0));
    vault.tick_after(1_000);
    assert_eq!(
        read(&mut vault, &mentions[0]),
        known(robin),
        "and no link for the date"
    );
    let records: Vec<OwnerAccess> = vault.rows_of(&TABLE_OWNER_ACCESS);
    assert_eq!(records, [], "nobody was given Ann's page");
}

/// Defect 1: a mention settled `Apart(A)` keeps its visible settled rejection binding across
/// dependent mentions (pronouns) on both before-tick `resolve.read` and after-tick `hear`.
#[test]
fn rejected_former_name_stays_settled_through_pronoun() {
    let mut vault = vault();
    let robin = person(&mut vault, "robin", "Robin Marsh", &["Robin Vale"]);
    let text = "Robin Vale called and he left";
    let turn = turn(&mut vault, text);
    let first = tag(
        &mut vault,
        &turn,
        text,
        &[("Robin Vale", "person", None)],
        Moment(0),
    );
    vault.tick_after(1_000);
    assert_eq!(read(&mut vault, &first[0]), known(robin));
    assert_eq!(
        settle(&mut vault, &first[0], Choice::Apart(robin)),
        Binding::Candidates(vec![]),
        "mention 0 settled Apart(robin)"
    );

    let said = [("Robin Vale", "person", None), ("he", "pronoun", Some(0))];
    let mentions = tag(&mut vault, &turn, text, &said, Moment(1));
    let turns = ReadArgs::Turns(vec![turn.clone()]);
    let before: ReadOutput = vault.owner(verbs::READ, &turns, home());
    assert_eq!(before.links.len(), 2, "before tick: {before:?}");
    assert_eq!(before.links[0].mention, mentions[0]);
    assert_eq!(before.links[0].binding, Binding::Candidates(vec![]));
    assert_eq!(before.links[0].state, LinkState::Settled);
    assert_eq!(before.links[1].mention, mentions[1]);
    assert_eq!(
        before.links[1].binding,
        Binding::Candidates(vec![]),
        "before tick, pronoun must inherit settled rejection, never Known(robin)"
    );
    assert_eq!(before.links[1].rung, Rung::Context);
    assert_ne!(before.links[1].binding, Binding::Known(robin));

    vault.tick_after(1_000);
    let after: ReadOutput = vault.owner(verbs::READ, &turns, home());
    assert_eq!(after.links.len(), 2, "after tick: {after:?}");
    assert_eq!(after.links[0].binding, Binding::Candidates(vec![]));
    assert_eq!(after.links[0].state, LinkState::Settled);
    assert_eq!(
        after.links[1].binding,
        Binding::Candidates(vec![]),
        "after tick, hear must persist settled rejection for pronoun, never Known(robin)"
    );
    assert_eq!(after.links[1].rung, Rung::Context);
    assert_ne!(after.links[1].binding, Binding::Known(robin));

    let persisted = stored_links(&mut vault);
    assert_eq!(persisted.len(), 2, "{persisted:?}");
    assert!(
        persisted
            .iter()
            .all(|link| link.binding == Binding::Candidates(vec![])),
        "no persisted link contradicts the settled Apart(robin): {persisted:?}"
    );
}

/// Defect 2: `ByName` pages through all visible active entities of the kind across batch
/// boundaries so two entities sharing an unindexed former name on opposite sides of the cut both
/// appear as `Candidates([A, B])`, and a single match strictly past the first page is still found.
#[test]
fn paged_lookup_finds_all_matches_across_batch_boundary() {
    let build = Build::default()
        .with_pack(
            tag_stand_in::declaration(),
            tag_stand_in::body_naming(&[("person", PEOPLE_PERSON)]),
        )
        .with_pack(
            declaration(),
            pack_entity_resolution::ResolveBody::with_lookup_page_size(2),
        );
    let mut vault = vault_of(build, &[]);

    let mut entries: Vec<(String, EntityId)> = (0..6)
        .map(|n| {
            let origin = format!("paged-person-{n}");
            let label = format!("Neutral {n}");
            let id = put(
                &mut vault,
                home(),
                PEOPLE_PERSON,
                &origin,
                &label,
                former(&[]),
            );
            (origin, id)
        })
        .collect();
    entries.sort_by(|a, b| a.1.0.to_stored().cmp(&b.1.0.to_stored()));

    // Place two matching entities on opposite sides of multiple 2-row page cuts (indices 0 and 5),
    // and a single matching entity strictly past the first page (index 4).
    let first = put(
        &mut vault,
        home(),
        PEOPLE_PERSON,
        &entries[0].0,
        "Robin Marsh",
        former(&["Robin Vale"]),
    );
    let only_past_cut = put(
        &mut vault,
        home(),
        PEOPLE_PERSON,
        &entries[4].0,
        "Morgan Oak",
        former(&["Morgan Pine"]),
    );
    let last = put(
        &mut vault,
        home(),
        PEOPLE_PERSON,
        &entries[5].0,
        "Robin Reed",
        former(&["Robin Vale"]),
    );
    assert_eq!(
        (first, only_past_cut, last),
        (entries[0].1, entries[4].1, entries[5].1)
    );
    assert!(
        found_by_words(&mut vault, "Robin Vale").is_empty(),
        "`people.person` is not word-indexed"
    );
    assert!(
        found_by_words(&mut vault, "Morgan Pine").is_empty(),
        "`people.person` is not word-indexed"
    );

    let shared = observe(&mut vault, "I met Robin Vale today", "Robin Vale");
    let past_cut = observe(&mut vault, "I met Morgan Pine today", "Morgan Pine");
    assert_eq!(
        read(&mut vault, &shared),
        candidates([first, last]),
        "before tick: ambiguity across page boundary must not collapse to Known(first)"
    );
    assert_eq!(
        read(&mut vault, &past_cut),
        known(only_past_cut),
        "before tick: single match strictly past page 1 must be found"
    );

    vault.tick_after(1_000);
    assert_eq!(
        read(&mut vault, &shared),
        candidates([first, last]),
        "after tick: hear sees both candidates across page cuts"
    );
    assert_eq!(
        read(&mut vault, &past_cut),
        known(only_past_cut),
        "after tick: hear finds the entity past page 1"
    );
    assert!(
        stored(&mut vault, &kinds::PROVISIONAL).is_empty(),
        "no duplicate provisional row minted for an entity past the first page"
    );
}

/// Defect 3: calling `resolve.read` as the Owner BEFORE any tick on an unlinked person mention
/// must resolve the person without recording `memory.owner_access` for an unrelated private row
/// of another kind (`diary.page`).
#[test]
fn before_tick_read_does_not_record_owner_access_for_unrelated_private_row() {
    let diary = Diary::new();
    let packs = [diary.0.clone()];
    let build = build_with(tag_stand_in::body()).with_pack(diary.0.clone(), diary);
    let mut vault = vault_of(build, &packs);
    let ann = vault.let_in("ann", Some(home()));
    let page = (
        PAGE,
        b"page".as_slice(),
        "Of today",
        Fields::new(),
        0u8,
        Vec::<RowKey>::new(),
    );
    let args = postcard::to_allocvec(&page).expect("plain data");
    let frame = ActInput {
        place: Some(home()),
        args,
        ..ActInput::default()
    };
    done(
        vault.call(Some(ann.key), PUT_ENTITY, frame, home()),
        &PUT_ENTITY,
    );

    let robin = person(&mut vault, "robin", "Robin Marsh", &["Robin Vale"]);
    let said = observe(&mut vault, "Robin Vale called today", "Robin Vale");
    // Before any tick: `resolve.read` looks up `"Robin Vale"` through `Filter { kinds: [PERSON] }`.
    assert_eq!(read(&mut vault, &said), known(robin));
    let records: Vec<OwnerAccess> = vault.rows_of(&TABLE_OWNER_ACCESS);
    assert_eq!(
        records,
        [],
        "unrelated private `diary.page` must not trigger `memory.owner_access`"
    );
}

/// Defect 4: non-person mentions (such as `place`) match strictly by label, never `alias.<n>`, in
/// both lookup and take-back of a confirmed provisional row.
#[test]
fn non_person_place_mention_matches_label_only() {
    let mut vault = vault();
    let p = put(&mut vault, home(), PLACE, "place-p", "Vale", former(&[]));
    let _q = put(
        &mut vault,
        home(),
        PLACE,
        "place-q",
        "Hill",
        former(&["Vale"]),
    );
    let t = turn(&mut vault, "meet at Vale");
    let mention = tag(
        &mut vault,
        &t,
        "meet at Vale",
        &[("Vale", "place", None)],
        Moment(0),
    )
    .remove(0);
    assert_eq!(
        read(&mut vault, &mention),
        known(p),
        "before tick: place matches label `Vale` alone, not Q's alias.0"
    );
    vault.tick_after(1_000);
    assert_eq!(
        read(&mut vault, &mention),
        known(p),
        "after tick: place link stays Known(P) alone"
    );

    // Take-back for a non-person provisional checks label-only: confirming `"Ridge"` as place `R`
    // (whose label is `"Crag"` and `alias.0` is `"Ridge"`) and then unsettling restores later
    // `"Ridge"` mentions to the provisional row rather than treating `alias.0` as R's own key.
    let r = put(
        &mut vault,
        home(),
        PLACE,
        "place-r",
        "Crag",
        former(&["Ridge"]),
    );
    let t1 = turn(&mut vault, "hike to Ridge");
    let m1 = tag(
        &mut vault,
        &t1,
        "hike to Ridge",
        &[("Ridge", "place", None)],
        Moment(0),
    )
    .remove(0);
    assert_eq!(
        read(&mut vault, &m1),
        nobody(),
        "alias.0 does not match place"
    );
    vault.tick_after(1_000);
    let made = read(&mut vault, &m1).0;
    assert!(
        matches!(made, Binding::Provisional(_)),
        "unmatched place mints a provisional row: {made:?}"
    );
    assert_eq!(
        settle(&mut vault, &m1, Choice::Entity(r)),
        Binding::Known(r)
    );

    let t2 = turn(&mut vault, "back from Ridge");
    let m2 = tag(
        &mut vault,
        &t2,
        "back from Ridge",
        &[("Ridge", "place", None)],
        Moment(0),
    )
    .remove(0);
    vault.tick_after(1_000);
    assert_eq!(
        read(&mut vault, &m2),
        known(r),
        "later place mention resolves through the confirmed provisional row"
    );

    let undone: UnsettleOutput = vault.owner(
        verbs::UNSETTLE,
        &UnsettleArgs {
            mention: m1.clone(),
        },
        home(),
    );
    assert!(undone.restored);
    assert_eq!(read(&mut vault, &m1).0, made);
    assert_eq!(
        read(&mut vault, &m2).0,
        made,
        "take-back must restore non-person mention when entity only has the name in alias.0"
    );
}

/// What `resolve.read` gives the Owner for every mention of a turn, in the order of its reading.
fn read_turn(vault: &mut Vault, turn: &RowKey) -> Vec<(Binding, Rung)> {
    let turns = ReadArgs::Turns(vec![turn.clone()]);
    let answer: ReadOutput = vault.owner(verbs::READ, &turns, home());
    let links = answer.links.into_iter();
    links.map(|link| (link.binding, link.rung)).collect()
}

/// A turn that says `text`, read as `said` and heard: the turn and its mentions.
fn heard(
    vault: &mut Vault,
    text: &str,
    said: &[(&str, &str, Option<u32>)],
) -> (RowKey, Vec<MentionAt>) {
    let turn = turn(vault, text);
    let mentions = tag(vault, &turn, text, said, Moment(0));
    vault.tick_after(1_000);
    (turn, mentions)
}

/// The tagger's observation of a turn, as `tag.read` gives it.
fn observation_of(vault: &mut Vault, turn: &RowKey) -> Observation {
    let asked = tag_forms::ReadArgs {
        turns: vec![turn.clone()],
    };
    let args = postcard::to_allocvec(&asked).expect("plain data");
    let read: tag_forms::ReadOutput = decode(&owner_at(vault, home(), tag_stand_in::READ, args));
    read.turns[0].observation.clone()
}

/// The tagger reads a turn again, and saves this observation of it.
fn read_again(vault: &mut Vault, turn: &RowKey, mut observation: Observation, moment: Moment) {
    observation.observed_at = moment;
    let observe = Observe {
        turn: turn.clone(),
        observation,
    };
    let _: Id = vault.owner(OBSERVE, &observe, home());
}

/// The tagger reads a turn again: its mention `at` now goes back to one of an earlier turn.
fn goes_back_to(vault: &mut Vault, turn: &RowKey, at: u32, earlier: &MentionAt, moment: Moment) {
    let mut observation = observation_of(vault, turn);
    observation.mentions[at as usize].antecedent = None;
    observation.context_links = vec![ContextLink {
        mention: at,
        turn: earlier.turn.clone(),
        message: earlier.message,
        start: earlier.start,
        end: earlier.end,
        confidence: 0.9,
    }];
    read_again(vault, turn, observation, moment);
}

fn need(vault: &mut Vault, mention: &MentionAt) -> Need {
    let args = NeedArgs {
        mention: mention.clone(),
        leaves_vault: true,
    };
    let answer: NeedOutput = vault.owner(verbs::NEED, &args, home());
    answer.need
}

/// The take-back of the answer on a mention, which must stand.
fn take_back(vault: &mut Vault, mention: &MentionAt) {
    let args = UnsettleArgs {
        mention: mention.clone(),
    };
    let undone: UnsettleOutput = vault.owner(verbs::UNSETTLE, &args, home());
    assert!(undone.restored, "the answer stood and is taken back");
}

/// A link that was taken from the mention it goes back to.
fn through_context(binding: Binding) -> (Binding, Rung) {
    (binding, Rung::Context)
}

/// Nobody is left for a mention: "not that person", as a person's answer or taken from one.
const NOBODY_LEFT: Binding = Binding::Candidates(vec![]);

/// The place R, labelled "Crag" and formerly "Ridge", of the kind the label map gives `place`; and
/// a place mention "Ridge" that was provisional (a place is not known by a former name) and was
/// confirmed as R: R, the mention, and the provisional binding it had.
fn ridge_confirmed_as_crag(vault: &mut Vault) -> (EntityId, MentionAt, Binding) {
    let r = put(vault, home(), PLACE, "r", "Crag", former(&["Ridge"]));
    let said = [("Ridge", "place", None)];
    let ridge = heard(vault, "hike to Ridge", &said).1.remove(0);
    let made = read(vault, &ridge).0;
    assert!(matches!(made, Binding::Provisional(_)), "{made:?}");
    let confirmed = settle(vault, &ridge, Choice::Entity(r));
    assert_eq!(confirmed, Binding::Known(r));
    (r, ridge, made)
}

/// "Not A", settled on a mention, stands for a NAME that goes back to it too, though the key finds
/// A by that very name: in a read before any tick, and in the link the entry that hears writes.
#[test]
fn rejected_former_name_stays_settled_through_named_coreferent() {
    let mut vault = vault();
    let robin = person(&mut vault, "robin", "Robin Marsh", &["Robin Vale"]);
    let text = "Robin Vale now goes by Robin Marsh";
    let said = [
        ("Robin Vale", "person", None),
        ("Robin Marsh", "person", Some(0)),
    ];
    let (turn, first) = heard(&mut vault, text, &said[..1]);
    assert_eq!(read(&mut vault, &first[0]), known(robin));
    assert_eq!(
        settle(&mut vault, &first[0], Choice::Apart(robin)),
        NOBODY_LEFT,
        "mention 0 settled Apart(robin)"
    );

    let mentions = tag(&mut vault, &turn, text, &said, Moment(1));
    let rejected = [(NOBODY_LEFT, Rung::Settled), through_context(NOBODY_LEFT)];
    assert_eq!(
        read_turn(&mut vault, &turn),
        rejected,
        "before any tick the name takes the settled rejection, never Known(robin)"
    );

    vault.tick_after(1_000);
    assert_eq!(
        read_turn(&mut vault, &turn),
        rejected,
        "and the entry that hears stores the same"
    );
    let persisted = stored_links(&mut vault);
    assert_eq!(persisted.len(), 2, "{persisted:?}");
    assert!(
        persisted.iter().all(|link| link.binding == NOBODY_LEFT),
        "no stored link contradicts the settled Apart(robin): {persisted:?}"
    );
    let asked = Need::Asked { candidates: vec![] };
    assert_eq!(
        need(&mut vault, &mentions[1]),
        asked,
        "no sender acts for him by the other name"
    );
}

/// The tagger names the NEAREST earlier mention, so a name often goes back to the rejected one
/// through a pronoun, whose stored link may still be from before the answer.
#[test]
fn a_rejection_reaches_a_name_through_the_pronoun_between_them() {
    let mut vault = vault();
    let robin = person(&mut vault, "robin", "Robin Marsh", &["Robin Vale"]);
    let text = "Robin Vale called and he is now Robin Marsh";
    let said = [
        ("Robin Vale", "person", None),
        ("he", "pronoun", Some(0)),
        ("Robin Marsh", "person", Some(1)),
    ];
    let (turn, first) = heard(&mut vault, text, &said[..2]);
    settle(&mut vault, &first[0], Choice::Apart(robin));
    tag(&mut vault, &turn, text, &said, Moment(1));
    let before = read_turn(&mut vault, &turn);
    assert_eq!(before[2], through_context(NOBODY_LEFT), "before any tick");
    vault.tick_after(1_000);
    let rejected = through_context(NOBODY_LEFT);
    assert_eq!(
        read_turn(&mut vault, &turn),
        [(NOBODY_LEFT, Rung::Settled), rejected.clone(), rejected]
    );
}

#[test]
fn a_rejection_in_an_earlier_turn_stands_for_a_name_that_goes_back_to_it() {
    let mut vault = vault();
    let robin = person(&mut vault, "robin", "Robin Marsh", &["Robin Vale"]);
    let said = [("Robin Vale", "person", None)];
    let (_, first) = heard(&mut vault, "Robin Vale called", &said);
    settle(&mut vault, &first[0], Choice::Apart(robin));

    let text = "Robin Marsh is the name now";
    let later = turn(&mut vault, text);
    let said = [("Robin Marsh", "person", None)];
    tag(&mut vault, &later, text, &said, Moment(0));
    goes_back_to(&mut vault, &later, 0, &first[0], Moment(1));
    let rejected = [through_context(NOBODY_LEFT)];
    assert_eq!(read_turn(&mut vault, &later), rejected, "before any tick");
    vault.tick_after(1_000);
    assert_eq!(read_turn(&mut vault, &later), rejected, "and as stored");
}

/// The answer may leave one person, or be followed by who it is: neither brings the rejected one
/// back through his own label.
#[test]
fn a_name_takes_whom_the_answer_leaves_or_names_and_not_the_one_it_took_out() {
    for chosen_later in [false, true] {
        let mut vault = vault();
        let robin = person(&mut vault, "robin", "Robin Marsh", &["Robin Vale"]);
        let other = match chosen_later {
            false => person(&mut vault, "other", "Robin Reed", &["Robin Vale"]),
            true => person(&mut vault, "other", "Cy Dunn", &[]),
        };
        let text = "Robin Vale now goes by Robin Marsh";
        let said = [
            ("Robin Vale", "person", None),
            ("Robin Marsh", "person", Some(0)),
        ];
        let (turn, first) = heard(&mut vault, text, &said[..1]);
        let mut left = settle(&mut vault, &first[0], Choice::Apart(robin));
        if chosen_later {
            assert_eq!(left, NOBODY_LEFT);
            left = settle(&mut vault, &first[0], Choice::Entity(other));
        }
        assert_eq!(left, Binding::Known(other));
        tag(&mut vault, &turn, text, &said, Moment(1));
        let answered = [
            (Binding::Known(other), Rung::Settled),
            through_context(Binding::Known(other)),
        ];
        assert_eq!(read_turn(&mut vault, &turn), answered, "before any tick");
        vault.tick_after(1_000);
        assert_eq!(read_turn(&mut vault, &turn), answered, "and as stored");
    }
}

/// A pair is no merge: where no answer took anybody out, a name the key finds keeps its own link,
/// in a read before any tick as in the link the entry that hears writes.
#[test]
fn a_name_the_key_finds_keeps_its_own_link_where_no_answer_took_that_person_out() {
    for confirmed in [false, true] {
        let mut vault = vault();
        let ann = person(&mut vault, "ann", "Ann Lee", &[]);
        let cy = person(&mut vault, "cy", "Cy Dunn", &[]);
        let text = "Cy Dunn or Bobby came with Ann Lee";
        let first = if confirmed { "Bobby" } else { "Cy Dunn" };
        let said = [(first, "person", None), ("Ann Lee", "person", Some(0))];
        let (turn, mentions) = heard(&mut vault, text, &said[..1]);
        let first = match confirmed {
            false => known(cy),
            true => (
                settle(&mut vault, &mentions[0], Choice::Entity(cy)),
                Rung::Settled,
            ),
        };
        tag(&mut vault, &turn, text, &said, Moment(1));
        let own = [first, known(ann)];
        assert_eq!(read_turn(&mut vault, &turn), own, "before any tick");
        vault.tick_after(1_000);
        assert_eq!(read_turn(&mut vault, &turn), own, "and as stored");
    }
}

/// "Crag" and the "it" that goes back to it name R by R's own label, not through the confirmed
/// "Ridge": the take-back of the confirm leaves both.
#[test]
fn undo_place_confirmation_keeps_unrelated_pronoun_on_antecedent() {
    let mut vault = vault();
    let (r, ridge, made) = ridge_confirmed_as_crag(&mut vault);
    let said = [("Crag", "place", None), ("it", "pronoun", Some(0))];
    let (turn, mentions) = heard(&mut vault, "We saw Crag and climbed it", &said);
    let on_r = [known(r), through_context(Binding::Known(r))];
    assert_eq!(read_turn(&mut vault, &turn), on_r, "both name R");

    take_back(&mut vault, &ridge);
    assert_eq!(read(&mut vault, &ridge).0, made, "the confirm is undone");
    assert_eq!(
        read_turn(&mut vault, &turn),
        on_r,
        "`it` stays with `Crag` and is not sent to the provisional `Ridge`"
    );
    assert_eq!(need(&mut vault, &mentions[1]), Need::Settled(r));
}

/// The other way round: where the antecedent goes back to the provisional row, all that goes back
/// to it does too, so no sender acts for the entity by a pronoun.
#[test]
fn undo_place_confirmation_takes_back_a_pronoun_whose_antecedent_goes_back() {
    let mut vault = vault();
    let (r, ridge, made) = ridge_confirmed_as_crag(&mut vault);
    let text = "Ridge was cold, it had snow and the old hill hid it-self";
    let said = [
        ("Ridge", "place", None),
        ("it", "pronoun", Some(0)),
        ("the old hill", "place", Some(1)),
        ("it-self", "pronoun", Some(2)),
    ];
    let (turn, mentions) = heard(&mut vault, text, &said);
    let through = through_context(Binding::Known(r));
    let on_r = [known(r), through.clone(), through.clone(), through];
    assert_eq!(read_turn(&mut vault, &turn), on_r, "all through the row");

    take_back(&mut vault, &ridge);
    let bindings = read_turn(&mut vault, &turn).into_iter().map(|link| link.0);
    assert_eq!(bindings.collect::<Vec<_>>(), vec![made; 4]);
    for mention in &mentions {
        let asked = Need::Asked { candidates: vec![] };
        assert_eq!(need(&mut vault, mention), asked, "{mention:?}");
    }
}

/// An antecedent may be a mention of an earlier turn, and be a pronoun itself.
#[test]
fn undo_place_confirmation_follows_an_antecedent_into_the_earlier_turn() {
    let mut vault = vault();
    let (r, ridge, made) = ridge_confirmed_as_crag(&mut vault);
    let mut last = Vec::new();
    for name in ["Crag", "Ridge"] {
        let text = format!("We saw {name} and climbed it");
        let said = [(name, "place", None), ("it", "pronoun", Some(0))];
        let (_, earlier) = heard(&mut vault, &text, &said);
        let later = turn(&mut vault, "then it rained");
        let said = [("it", "pronoun", None)];
        tag(&mut vault, &later, "then it rained", &said, Moment(0));
        goes_back_to(&mut vault, &later, 0, &earlier[1], Moment(1));
        vault.tick_after(1_000);
        let on_r = [through_context(Binding::Known(r))];
        assert_eq!(read_turn(&mut vault, &later), on_r, "{name}");
        last.push(later);
    }

    take_back(&mut vault, &ridge);
    let stays = [through_context(Binding::Known(r))];
    assert_eq!(read_turn(&mut vault, &last[0]), stays, "by way of `Crag`");
    let back = read_turn(&mut vault, &last[1]);
    assert_eq!(back, [through_context(made)], "by way of `Ridge`");
}

/// Every mention goes back to the nearest one before it, so one long turn is one long chain: the
/// last of it follows its antecedents as the first does.
#[test]
fn undo_place_confirmation_keeps_the_last_pronoun_of_a_long_turn_on_its_antecedent() {
    const PRONOUNS: usize = 300;
    let mut vault = vault();
    let (r, ridge, _) = ridge_confirmed_as_crag(&mut vault);
    let text = format!("Crag{}", " it".repeat(PRONOUNS));
    let turn = turn(&mut vault, &text);
    tag(
        &mut vault,
        &turn,
        &text,
        &[("Crag", "place", None)],
        Moment(0),
    );
    let mut observation = observation_of(&mut vault, &turn);
    let crag = observation.mentions[0].clone();
    let it = |n: usize| Mention {
        label: "pronoun".into(),
        start: 2 + 3 * n as u32,
        end: 4 + 3 * n as u32,
        antecedent: Some(Antecedent {
            mention: n as u32 - 1,
            confidence: Some(0.9),
        }),
        ..crag.clone()
    };
    observation.mentions.extend((1..=PRONOUNS).map(it));
    read_again(&mut vault, &turn, observation, Moment(1));
    vault.tick_after(1_000);
    let mut on_r = vec![through_context(Binding::Known(r)); PRONOUNS + 1];
    on_r[0] = known(r);
    assert_eq!(read_turn(&mut vault, &turn), on_r);

    take_back(&mut vault, &ridge);
    assert_eq!(read_turn(&mut vault, &turn), on_r);
    let states = stored_links(&mut vault).into_iter().map(|link| link.state);
    let suggested = states.filter(|state| *state == LinkState::Suggested);
    assert_eq!(
        suggested.count(),
        PRONOUNS + 2,
        "`Ridge` too: none is unsure"
    );
}

/// Where the reading no longer tells what a pronoun was taken from, the take-back sends it to no
/// row it may not be of, and leaves no send open on it: two turns that go back to each other, and
/// a pronoun that goes back to nothing.
#[test]
fn undo_place_confirmation_leaves_unsure_a_pronoun_whose_antecedent_is_told_no_more() {
    let mut vault = vault();
    let (r, ridge, _) = ridge_confirmed_as_crag(&mut vault);
    let said = [("Crag", "place", None), ("it", "pronoun", Some(0))];
    let (one, first) = heard(&mut vault, "We saw Crag and climbed it", &said);
    let (lost, third) = heard(&mut vault, "Crag again, but it was wet", &said);
    let text = "then it rained";
    let two = turn(&mut vault, text);
    let second = tag(
        &mut vault,
        &two,
        text,
        &[("it", "pronoun", None)],
        Moment(0),
    );
    goes_back_to(&mut vault, &two, 0, &first[1], Moment(1));
    vault.tick_after(1_000);
    goes_back_to(&mut vault, &one, 1, &second[0], Moment(2));
    let mut observation = observation_of(&mut vault, &lost);
    observation.mentions[1].antecedent = None;
    read_again(&mut vault, &lost, observation, Moment(2));
    vault.tick_after(1_000);
    let it = through_context(Binding::Known(r));
    let on_r = [known(r), it.clone()];
    assert_eq!(read_turn(&mut vault, &one), on_r);
    assert_eq!(read_turn(&mut vault, &two), on_r[1..]);
    assert_eq!(read_turn(&mut vault, &lost), on_r);

    take_back(&mut vault, &ridge);
    assert_eq!(read_turn(&mut vault, &one), on_r, "none is sent to `Ridge`");
    assert_eq!(read_turn(&mut vault, &two), on_r[1..]);
    assert_eq!(read_turn(&mut vault, &lost), on_r);
    for it in [&first[1], &second[0], &third[1]] {
        let asked = Need::Asked {
            candidates: vec![r],
        };
        assert_eq!(need(&mut vault, it), asked, "asked before any send");
    }
    assert_eq!(need(&mut vault, &first[0]), Need::Settled(r), "`Crag`");
}

/// The pronoun of the very mention whose confirm is taken back goes back with it, also where the
/// person goes by that name and the key would find him: the mention itself does not name him now.
#[test]
fn a_pronoun_of_the_mention_taken_back_goes_back_with_it() {
    let mut vault = vault();
    let text = "Robin Vale called and he left";
    let said = [("Robin Vale", "person", None), ("he", "pronoun", Some(0))];
    let (turn, first) = heard(&mut vault, text, &said[..1]);
    let made = read(&mut vault, &first[0]).0;
    assert!(matches!(made, Binding::Provisional(_)), "{made:?}");
    let robin = person(&mut vault, "robin", "Robin Marsh", &["Robin Vale"]);
    settle(&mut vault, &first[0], Choice::Entity(robin));
    tag(&mut vault, &turn, text, &said, Moment(1));
    vault.tick_after(1_000);
    let he = through_context(Binding::Known(robin));
    assert_eq!(read_turn(&mut vault, &turn)[1], he);

    take_back(&mut vault, &first[0]);
    let bindings = read_turn(&mut vault, &turn).into_iter().map(|link| link.0);
    assert_eq!(bindings.collect::<Vec<_>>(), [made.clone(), made]);
}

/// A person's own answer on the antecedent stands when another mention's confirm is taken back,
/// and so does the pronoun's link that was taken from it.
#[test]
fn undo_place_confirmation_keeps_a_pronoun_whose_antecedent_a_person_answered() {
    let mut vault = vault();
    let (r, ridge, _) = ridge_confirmed_as_crag(&mut vault);
    let said = [("Ridge", "place", None), ("it", "pronoun", Some(0))];
    let (turn, mentions) = heard(&mut vault, "Ridge was cold and it snowed", &said);
    settle(&mut vault, &mentions[0], Choice::Entity(r));

    take_back(&mut vault, &ridge);
    let on_r = [
        (Binding::Known(r), Rung::Settled),
        through_context(Binding::Known(r)),
    ];
    assert_eq!(read_turn(&mut vault, &turn), on_r);
}

/// The label map gives `place` and `person` one kind. The place mention "Ridge" needed the confirm;
/// the person mention "Ridge" is R's by R's former name alone, so it and its pronoun stay when the
/// confirm is taken back.
#[test]
fn undo_place_confirmation_preserves_person_alias_on_shared_kind() {
    let labels = [("place", PLACE), ("person", PLACE)];
    let mut vault = vault_with(tag_stand_in::body_naming(&labels));
    let (r, ridge, made) = ridge_confirmed_as_crag(&mut vault);
    let said = [("Ridge", "person", None), ("he", "pronoun", Some(0))];
    let (by_alias, mentions) = heard(&mut vault, "Ridge said he left", &said);
    let on_r = [known(r), through_context(Binding::Known(r))];
    assert_eq!(read_turn(&mut vault, &by_alias), on_r);
    let said = [("Ridge", "place", None)];
    let (through_the_row, _) = heard(&mut vault, "back from Ridge", &said);
    assert_eq!(read_turn(&mut vault, &through_the_row), [known(r)]);

    take_back(&mut vault, &ridge);
    assert_eq!(read(&mut vault, &ridge).0, made, "the confirm is undone");
    assert_eq!(
        read_turn(&mut vault, &by_alias),
        on_r,
        "a person goes by a former name with no confirm"
    );
    assert_eq!(need(&mut vault, &mentions[0]), Need::Settled(r));
    let place = &read_turn(&mut vault, &through_the_row)[0];
    assert_eq!(place.0, made, "a place does not, and goes back");
}

/// The row of a name is one for every label of the kind, so the confirm may be a person's while the
/// link weighed is a place's: the place mention was R's through the row alone and goes back.
#[test]
fn undo_person_confirmation_takes_back_a_place_that_has_only_the_alias_on_shared_kind() {
    let labels = [("place", PLACE), ("person", PLACE)];
    let mut vault = vault_with(tag_stand_in::body_naming(&labels));
    let said = [("Ridge", "person", None)];
    let person = heard(&mut vault, "Ridge called", &said).1.remove(0);
    let made = read(&mut vault, &person).0;
    assert!(matches!(made, Binding::Provisional(_)), "{made:?}");
    let alias = former(&["Ridge"]);
    let r = put(&mut vault, home(), PLACE, "r", "Crag", alias);
    settle(&mut vault, &person, Choice::Entity(r));
    let said = [("Ridge", "place", None), ("it", "pronoun", Some(0))];
    let (place, mentions) = heard(&mut vault, "Ridge was cold and it snowed", &said);
    let on_r = [known(r), through_context(Binding::Known(r))];
    assert_eq!(read_turn(&mut vault, &place), on_r, "through the row");

    take_back(&mut vault, &person);
    let bindings = read_turn(&mut vault, &place).into_iter().map(|link| link.0);
    assert_eq!(bindings.collect::<Vec<_>>(), [made.clone(), made]);
    let asked = Need::Asked { candidates: vec![] };
    assert_eq!(need(&mut vault, &mentions[0]), asked);
}

/// A name of one or two words over two letters: two of them are often one key, or one a part of the
/// other.
fn a_name() -> impl Strategy<Value = String> {
    "[abAB]( [abAB])?"
}

/// A field that holds no name of an entity, though it may begin as one that does.
fn another_field() -> impl Strategy<Value = String> {
    prop_oneof![
        "alias\\.?",
        "ALIAS\\.[0-9]",
        "alias\\.[0-9]{0,3}[a-z+. -][0-9]{0,3}",
        "[b-z]{1,8}(\\.[0-9]{1,3})?",
    ]
}

proptest! {
    /// The law for any entity: a name is its own when it is its label or an alias, with case and
    /// runs of white space set aside, and no other name is, whatever its other fields hold.
    #[test]
    fn a_name_is_the_entitys_own_when_it_is_its_label_or_an_alias_and_no_other_is(
        label in a_name(),
        aliases in btree_map("alias\\.[0-9]{1,24}", a_name(), 0..4),
        other_fields in btree_map(another_field(), a_name(), 0..4),
        asked in a_name(),
        gap in "[ \t\n]{1,3}",
    ) {
        // Both are ASCII with one space between two words: equal but for their case is one key.
        let is_asked = |own: &String| own.eq_ignore_ascii_case(&asked);
        let own = is_asked(&label) || aliases.values().any(is_asked);
        let mut entity = EntityBody::new(PERSON, label);
        entity.fields.extend(other_fields);
        entity.fields.extend(aliases);
        let said = format!("{gap}{}{gap}", asked.replace(' ', &gap));
        prop_assert_eq!(rungs::is_called(&entity, &said), own, "{:?} in {:?}", said, entity);
    }
}

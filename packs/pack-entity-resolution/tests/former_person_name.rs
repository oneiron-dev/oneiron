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
use core_pack_api::rows::memory::{EntityId, OwnerAccess, TABLE_ENTITY, TABLE_OWNER_ACCESS};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Row, RowKey, Shape, View, row_positional};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome,
    HookPoint, Pin, Version,
};
use pack_entity_resolution::forms::{
    Binding, Choice, Link, LinkState, MentionAt, Need, NeedArgs, NeedOutput, ReadArgs, ReadOutput,
    Rung, SettleArgs, SettleOutput, UnsettleArgs, UnsettleOutput,
};
use pack_entity_resolution::tag_forms::{
    Antecedent, Envelope, MadeBy, Mention, Mood, Observation, Reading,
};
use pack_entity_resolution::{declaration, kinds, verbs};
use proofs_host::{Build, Vault, decode, done};
use proptest::prelude::*;
use serde::Deserialize;
use std::collections::BTreeMap;
use tag_stand_in::{OBSERVE, Observe, PERSON, PLACE, PUT_TURN, TagStandIn, Text};

const PEOPLE_PERSON: Name = Name::new("people.person");
const PUT_ENTITY: Name = Name::new("memory.put_entity");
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

proptest! {}

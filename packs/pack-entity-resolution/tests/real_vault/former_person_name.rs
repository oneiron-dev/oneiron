use super::*;
use core_gate::core_body::part_a::memory::{SEARCH, SearchHit, SearchQuery};
use core_pack_api::rows::memory::TABLE_OWNER_ACCESS;
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{Declaration, Version};
use pack_entity_resolution::forms::LinkState;
use pack_entity_resolution::tag_forms::Antecedent;
use tag_stand_in::{PERSON, PLACE};

type Spoken<'a> = (&'a str, &'a str, Option<u32>);

fn tag(
    v: &mut Vault,
    turn: &RowKey,
    text: &str,
    said: &[Spoken<'_>],
    at: Moment,
) -> Vec<MentionAt> {
    let spans: Vec<_> = said
        .iter()
        .map(|&(words, _, _)| {
            let start = text.find(words).unwrap() as u32;
            (start, start + words.len() as u32)
        })
        .collect();
    let mut tags = observation(&spans, at);
    for (m, &(_, label, antecedent)) in tags.mentions.iter_mut().zip(said) {
        m.label = label.into();
        m.antecedent = antecedent.map(|mention| Antecedent {
            mention,
            confidence: None,
        });
    }
    publish(v, turn, tags)
}

fn tagged(v: &mut Vault, text: &str, word: &str, label: &str) -> MentionAt {
    let turn = turn(v, text);
    tag(v, &turn, text, &[(word, label, None)], Moment(0)).remove(0)
}

fn single(v: &mut Vault, mention: &MentionAt) -> (Binding, Rung) {
    let [(at, binding, rung)]: [_; 1] = read(v, &mention.turn).try_into().expect("one link");
    assert_eq!(mention, &at);
    (binding, rung)
}

fn exact(entity: EntityId) -> (Binding, Rung) {
    (Binding::Known(entity), Rung::ExactKey)
}

#[test]
fn rejected_former_name_stays_settled_across_pronouns_and_names() {
    for (text, word, label) in [
        ("Robin Vale called and he left", "he", "pronoun"),
        (
            "Robin Vale now goes by Robin Marsh",
            "Robin Marsh",
            "person",
        ),
    ] {
        let mut v = vault();
        let robin = put(&mut v, PERSON, "robin", "Robin Marsh", &["Robin Vale"]);
        let turn = turn(&mut v, text);
        let said = [("Robin Vale", "person", None), (word, label, Some(0))];
        let first = tag(&mut v, &turn, text, &said[..1], Moment(0)).remove(0);
        v.tick_after(1_000);
        assert_eq!(single(&mut v, &first), exact(robin));
        let rejected = Binding::Candidates(vec![]);
        assert_eq!(settle(&mut v, &first, Choice::Apart(robin)), rejected);
        let mentions = tag(&mut v, &turn, text, &said, Moment(1));
        for tick in [false, true] {
            if tick {
                v.tick_after(1_000);
            }
            let found = links(&mut v, &turn);
            assert_eq!(found.len(), 2);
            assert_eq!(found[0].state, LinkState::Settled);
            assert_eq!(found[0].rung, Rung::Settled);
            assert_eq!(found[1].rung, Rung::Context);
            for (link, mention) in found.iter().zip(&mentions) {
                assert_eq!(&link.mention, mention);
                assert_eq!(link.binding, rejected, "{word}, tick={tick}");
            }
        }
        let saved = stored_links(&mut v);
        assert_eq!(saved.len(), 2);
        assert!(saved.iter().all(|link| link.binding == rejected));
        assert_eq!(
            need_of(&mut v, &mentions[1]),
            Need::Asked { candidates: vec![] }
        );
    }
}

#[test]
fn paged_lookup_finds_all_matches_across_batch_boundary() {
    const PERSON: Name = Name::new("people.person");
    let tagger = tag_stand_in::body_naming(&[("person", PERSON)]);
    let resolver = pack_entity_resolution::ResolveBody::with_lookup_page_size(2);
    let mut v = installed(setup(tagger, resolver));
    let mut entries: Vec<_> = (0..6)
        .map(|n| {
            let origin = format!("paged-person-{n}");
            let id = put(&mut v, PERSON, &origin, &format!("Neutral {n}"), &[]);
            (origin, id)
        })
        .collect();
    entries.sort_by_key(|(_, entity)| entity.0.to_stored());
    let mut shared = [entries[0].1, entries[5].1];
    shared.sort();
    for (index, label, alias) in [
        (0, "Robin Marsh", "Robin Vale"),
        (4, "Morgan Oak", "Morgan Pine"),
        (5, "Robin Reed", "Robin Vale"),
    ] {
        let (origin, id) = &entries[index];
        assert_eq!(put(&mut v, PERSON, origin, label, &[alias]), *id);
    }
    for name in ["Robin Vale", "Morgan Pine"] {
        let query = SearchQuery {
            words: Some(name.into()),
            vector: None,
            tables: vec![TABLE_ENTITY],
            limit: 256,
            inside: vec![],
        };
        let hits: Vec<SearchHit> = v.owner(SEARCH, &query, home());
        assert!(hits.is_empty(), "lookup must succeed without a word index");
    }
    let robin = tagged(&mut v, "I met Robin Vale today", "Robin Vale", "person");
    let morgan = tagged(&mut v, "I met Morgan Pine today", "Morgan Pine", "person");
    for tick in [false, true] {
        if tick {
            v.tick_after(1_000);
        }
        assert_eq!(
            single(&mut v, &robin),
            (Binding::Candidates(shared.to_vec()), Rung::ExactKey)
        );
        assert_eq!(single(&mut v, &morgan), exact(entries[4].1));
    }
    assert_eq!(stored_of_kind(&mut v, &kinds::PROVISIONAL), 0);
}

#[test]
fn before_tick_read_does_not_record_owner_access_for_unrelated_private_row() {
    const PAGE: Name = Name::new("diary.page");
    let mut diary = Declaration::new(Name::new("diary"), Version::new(0, 1, 0));
    let page = KindDecl::new(PAGE, TABLE_ENTITY, Shape::Entity { document: None });
    diary.kinds.push(page.read_by(ReaderRule::Holders));
    let build = setup(tag_stand_in::body(), pack_entity_resolution::body()).with_declaration(diary);
    let mut v = installed(build);
    let ann = v.let_in("ann", Some(home()));
    let page = entity(PAGE, "page", "Of today", &[]);
    done(v.call_at(Some(ann), PUT_ENTITY, &page, home()), &PUT_ENTITY);
    let robin = put(&mut v, PERSON, "robin", "Robin Marsh", &["Robin Vale"]);
    let mention = tagged(&mut v, "Robin Vale called today", "Robin Vale", "person");
    assert_eq!(single(&mut v, &mention), exact(robin));
    assert!(
        !v.rows_and_reopen()
            .iter()
            .any(|(key, _)| key.table == TABLE_OWNER_ACCESS)
    );
}

#[test]
fn undo_place_confirmation_preserves_independent_name_and_pronoun() {
    for (person_kind, text, name, label, pronoun) in [
        (PERSON, "We saw Crag and climbed it", "Crag", "place", "it"),
        (PLACE, "Ridge said he left", "Ridge", "person", "he"),
    ] {
        let tagger = tag_stand_in::body_naming(&[("place", PLACE), ("person", person_kind)]);
        let mut v = installed(setup(tagger, pack_entity_resolution::body()));
        let vale = put(&mut v, PLACE, "p", "Vale", &[]);
        put(&mut v, PLACE, "q", "Hill", &["Vale"]);
        let exact_place = tagged(&mut v, "meet at Vale", "Vale", "place");
        let crag = put(&mut v, PLACE, "r", "Crag", &["Ridge"]);
        let ridge = tagged(&mut v, "hike to Ridge", "Ridge", "place");
        assert_eq!(single(&mut v, &exact_place), exact(vale));
        assert_eq!(
            single(&mut v, &ridge),
            (Binding::Candidates(vec![]), Rung::Minted)
        );
        v.tick_after(1_000);
        assert_eq!(single(&mut v, &exact_place), exact(vale));
        let made = single(&mut v, &ridge).0;
        assert!(matches!(made, Binding::Provisional(_)));
        confirm(&mut v, &ridge, crag);
        let turn = turn(&mut v, text);
        let said = [(name, label, None), (pronoun, "pronoun", Some(0))];
        let independent = tag(&mut v, &turn, text, &said, Moment(0));
        v.tick_after(1_000);
        let again = tagged(&mut v, "back from Ridge", "Ridge", "place");
        v.tick_after(1_000);
        assert_eq!(single(&mut v, &again), exact(crag));
        let expected = [
            (independent[0].clone(), Binding::Known(crag), Rung::ExactKey),
            (independent[1].clone(), Binding::Known(crag), Rung::Context),
        ];
        assert_eq!(read(&mut v, &turn), expected);
        take_back(&mut v, &ridge);
        for mention in [&ridge, &again] {
            assert_eq!(single(&mut v, mention).0, made);
        }
        assert_eq!(read(&mut v, &turn), expected);
        for mention in &independent {
            assert_eq!(need_of(&mut v, mention), Need::Settled(crag));
        }
    }
}

//! The last use of a thing (objective 52) after a read that no act of its own ran here to its end: one of a few that
//! the recall door answers in one run, and one a phone's home answered for it. Such a read is a use of what it was
//! handed, and of nothing it only weighed.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_base::fingerprint::Id;
use core_base::register::Name;
use core_decls::grant::powers;
use core_gate::core_body::part_a::memory::{
    DocumentAt, DocumentEditForm, EDIT_DOCUMENT, READ_DOCUMENT_AT, READ_ROW,
};
use core_gate::tier_of::DAY;
use core_memory::shapes::TABLE_DOCUMENT;
use core_pack_api::VerbMark;
use core_rows::document::DocumentId;
use core_rows::memory::{Query, Source, TABLE_ENTITY};
use core_rows::scope::{Moment, Place};
use core_rows::store::{DocumentForm, KindDecl, RowKey, Shape, View};
use laboratory::*;

const MARSH: Name = Name::new("marsh");
const PLANT: Name = Name::new("marsh.plant");
/// Is handed the row of one plant.
const OPEN: Name = Name::new("marsh.open");
/// Searches the plants by a word, and walks one link of the graph on from each it is handed ([`Finding`]).
const FIND: Name = Name::new("marsh.find");

/// The plants a search handed, and each node the walk from them stood on with its weight.
type Finding = (Vec<RowKey>, Vec<(Id, f32)>);

/// Where the plants of these tests are kept.
fn bank() -> Place {
    world("bank")
}

/// A pack of plants. Both its reads go through the recall door, one on the Gate's thread and one beside it.
fn marsh() -> Pack {
    let mut d = declared(MARSH, &[OPEN, FIND]);
    let document = Some(DocumentForm::Text);
    let mut plant = KindDecl::new(PLANT, TABLE_ENTITY, Shape::Entity { document });
    plant.indexed.words = true;
    d.kinds = vec![plant];
    d.verb_marks = vec![
        (OPEN, VerbMark::ReadBesideOnTheGatesThread),
        (FIND, VerbMark::ReadBeside),
    ];
    d.grant_asked.powers.insert(powers::READ);
    pack_of(d, |run| {
        if *run.verb == OPEN {
            return Ok(says(&run.view.get(&run.args()).is_some()));
        }
        let query = Query {
            words: Some(run.args()),
            ..Query::default()
        };
        let memory = run.core.memory();
        let found = memory.plain_search(run.view, &query);
        let found: Vec<RowKey> = found.into_iter().map(|found| found.hit.row).collect();
        let seeds: Vec<Id> = found.iter().map(|plant| entity_of(plant).0).collect();
        let walked = memory.graph_walk(run.view, &seeds, 1);
        Ok(says(&(found, walked)))
    })
}

/// Whether the walk of this finding stood on `plant`.
fn stood_on(finding: &Finding, plant: &RowKey) -> bool {
    finding
        .1
        .iter()
        .any(|(node, _)| *node == entity_of(plant).0)
}

#[test]
fn a_read_the_recall_door_answers_is_a_use_of_what_it_handed() {
    let mut lab = Lab::with_packs(vec![marsh()]);
    let labels = ["sundew", "bog myrtle", "heron reed", "water mint"];
    let [page, opened, found, walked] =
        labels.map(|label| lab.keep_entity(OWNER, PLANT, label, bank()));
    lab.link(&found, &walked, bank());
    let (text, said) = ("It eats flies.".to_string(), Source::UserStated);
    let edit = DocumentEditForm::splice(entity_of(&page), 0, 0, text, said, Vec::new());
    done(lab.call_at(OWNER, EDIT_DOCUMENT, &edit, bank()));
    let written = lab.gate.last_use_of(&walked).unwrap();

    let t = lab.later(2 * DAY);
    let document = DocumentAt {
        document: DocumentId::head(entity_of(&page)),
        at: None,
    };
    let reads = [
        (READ_DOCUMENT_AT, encode(&document)),
        (OPEN, encode(&opened)),
        (FIND, encode(&"heron")),
    ];
    let requests = reads.map(|(verb, args)| {
        let frame = lab.frame(&verb, args, bank());
        let mut request = lab.request(verb, frame, bank());
        request.presented = lab.proof(OWNER, request.call, t);
        request
    });
    let answers = lab
        .gate
        .recall_reads(&requests, |_| (t, t), &|_, _: &Name| || ());
    let outputs = answers.unwrap().into_iter().map(|answer| done(answer).0);
    let finding: Finding = decode(&outputs.last().unwrap());
    assert!(stood_on(&finding, &walked), "{finding:?}");

    let texts = lab.rows().scan(&TABLE_DOCUMENT, &page.key).into_iter();
    let texts = texts.map(|(key, _)| RowKey::new(TABLE_DOCUMENT, key));
    let handed: Vec<RowKey> = texts.chain([page, opened, found]).collect();
    assert_eq!(handed.len(), 4, "the page has one row of text: {handed:?}");
    for thing in &handed {
        let used = lab.gate.last_use_of(thing);
        assert_eq!(used, Some(t.recording), "{thing:?}");
    }
    let used = lab.gate.last_use_of(&walked);
    assert_eq!(
        used,
        Some(written),
        "the walk handed its id and weight alone"
    );
}

/// A phone keeps the row of a plant and of the one linked to it. Two days later its home answers a search for it, which
/// hands the first and walks over the second: the last use the phone keeps of each, before that search and after it, and
/// the moment of the search. `home_of_before`: as [`Phone::home_of_before`] says.
fn searched_from_a_phone(home_of_before: bool) -> ([Moment; 2], [Moment; 2], Moment) {
    let mut lab = Lab::with_packs(vec![marsh()]);
    let owner = lab.next_owner_device();
    let labels = ["heron reed", "water mint", "heron moss"];
    let [found, walked, at_home] = labels.map(|label| lab.keep_entity(OWNER, PLANT, label, bank()));
    lab.link(&found, &walked, bank());
    let mut phone = lab.phone();
    phone.home_of_before = home_of_before;
    let kept = [found, walked];
    for plant in &kept {
        done(lab.call_on_phone(&mut phone, &owner, READ_ROW, plant, bank()));
    }
    let last_uses = |phone: &Phone| {
        kept.each_ref()
            .map(|plant| phone.gate.last_use_of(plant).unwrap())
    };
    let before = last_uses(&phone);

    lab.later(2 * DAY);
    let answer = lab.call_on_phone(&mut phone, &owner, FIND, &"heron", bank());
    let (output, receipt) = done(answer);
    let finding: Finding = decode(&output);
    // The phone keeps no row of the third plant, so the hits are the home's.
    assert_eq!(phone.gate.last_use_of(&at_home), None);
    assert!(
        !receipt.partial && finding.0.contains(&at_home),
        "{finding:?}"
    );
    assert!(finding.0.contains(&kept[0]), "{finding:?}");
    assert!(stood_on(&finding, &kept[1]), "{finding:?}");
    (before, last_uses(&phone), Moment(lab.clock))
}

#[test]
fn a_forwarded_search_feeds_only_what_the_asking_machine_was_handed() {
    let ([_, written], after, now) = searched_from_a_phone(false);
    assert_eq!(after, [now, written]);
}

/// Its hits arrive as ever, and which of its rows were handed whole nobody can tell.
#[test]
fn a_forwarded_search_from_a_peer_that_cannot_say_what_it_weighed_feeds_nothing() {
    let (before, after, _) = searched_from_a_phone(true);
    assert_eq!(after, before);
}

/// Task tk1: after two edits of a plant's text, `memory.read_row` and `memory.search` serve the plant with the version
/// its text stands at, as `memory.read_document_at` with no `at` answers it, not the one the row was put with. Each is a
/// use of the row it hands, and only weighs the rows of the text it reads for that version: the caller is not handed
/// the text.
#[test]
fn a_read_of_a_row_and_a_search_name_the_head_of_its_text_and_only_weigh_the_text() {
    use core_gate::core_body::part_a::memory::{
        DocumentSeen, SEARCH, SearchHit, SearchQuery, SeenRow,
    };
    use core_rows::memory::EntityBody;
    let mut lab = Lab::with_packs(vec![marsh()]);
    let plant = lab.keep_entity(OWNER, PLANT, "sundew", bank());
    let put = lab.rows().get(&plant).unwrap();
    for text in ["It eats flies.", "It eats flies and gnats."] {
        let said = Source::UserStated;
        let edit =
            DocumentEditForm::replace(entity_of(&plant), text.into(), None, said, Vec::new());
        done(lab.call_at(OWNER, EDIT_DOCUMENT, &edit, bank()));
    }
    let texts = lab.rows().scan(&TABLE_DOCUMENT, &plant.key).into_iter();
    let texts: Vec<RowKey> = texts
        .map(|(key, _)| RowKey::new(TABLE_DOCUMENT, key))
        .collect();
    assert!(texts.len() >= 2, "a row of text for each edit: {texts:?}");
    let uses = |lab: &Lab| {
        texts
            .iter()
            .map(|text| lab.gate.last_use_of(text))
            .collect::<Vec<_>>()
    };
    let written = uses(&lab);

    lab.later(2 * DAY);
    let row: Option<SeenRow> = decode(&done(lab.call_at(OWNER, READ_ROW, &plant, bank())).0);
    assert_eq!(lab.gate.last_use_of(&plant), Some(Moment(lab.clock)));
    let query = SearchQuery {
        words: Some("sundew".into()),
        vector: None,
        tables: vec![TABLE_ENTITY],
        limit: 0,
        inside: Vec::new(),
    };
    let hits: Vec<SearchHit> = decode(&done(lab.call_at(OWNER, SEARCH, &query, bank())).0);
    assert_eq!(lab.gate.last_use_of(&plant), Some(Moment(lab.clock)));
    assert_eq!(uses(&lab), written, "the text was only weighed");

    let document = DocumentAt {
        document: DocumentId::head(entity_of(&plant)),
        at: None,
    };
    let head: Option<DocumentSeen> =
        decode(&done(lab.call_at(OWNER, READ_DOCUMENT_AT, &document, bank())).0);
    let head = head.expect("the plant's text reads");
    assert_eq!(head.text, "It eats flies and gnats.");
    let row = row.expect("the plant is shown").row;
    let [hit] = &hits[..] else {
        panic!("one plant: {hits:?}")
    };
    assert_eq!(hit.row, row, "the row and the hit are one copy");
    let named = |row: &core_rows::store::Row| row.read::<EntityBody>().unwrap().text_version;
    assert_eq!(named(&row), Some(head.version));
    assert_eq!(
        lab.rows().get(&plant),
        Some(put),
        "the stored row is as it was put"
    );
}

//! A read updates the last use of rows it delivers. Ranking a row or walking across it
//! without handing it to the reader must leave the timestamp alone.

use crate::laboratory::*;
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
use core_rows::store::{RowKey, View};

const MARSH: Name = Name::new("marsh");
const PLANT: Name = Name::new("marsh.plant");
const OPEN: Name = Name::new("marsh.open");
const FIND: Name = Name::new("marsh.find");

type Finding = (Vec<RowKey>, Vec<(Id, f32)>);

fn bank() -> Place {
    world("bank")
}

fn marsh() -> Pack {
    let mut d = declared(MARSH, &[OPEN, FIND]);
    d.kinds = vec![text_kind(PLANT)];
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

fn text_rows(lab: &Lab, plant: &RowKey) -> Vec<RowKey> {
    lab.rows()
        .scan(&TABLE_DOCUMENT, &plant.key)
        .into_iter()
        .map(|(key, _)| RowKey::new(TABLE_DOCUMENT, key))
        .collect()
}

fn head_of(plant: &RowKey) -> DocumentAt {
    DocumentAt {
        document: DocumentId::head(entity_of(plant)),
        at: None,
    }
}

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
    let requests = [
        lab.request_at(READ_DOCUMENT_AT, &head_of(&page), bank()),
        lab.request_at(OPEN, &opened, bank()),
        lab.request_at(FIND, &"heron", bank()),
    ]
    .map(|mut request| {
        request.presented = lab.proof(OWNER, request.call, t);
        request
    });
    let answers = lab
        .gate
        .recall_reads(&requests, |_| (t, t), &|_, _: &Name| || ());
    let [document, opened_answer, search] =
        answers.unwrap().try_into().expect("three recall answers");
    done(document);
    assert!(done_as::<bool>(opened_answer));
    let finding: Finding = done_as(search);
    assert_eq!(finding.0, [found.clone()]);
    assert!(stood_on(&finding, &walked), "{finding:?}");

    let [text] = text_rows(&lab, &page).try_into().expect("one row of text");
    for thing in [&text, &page, &opened, &found] {
        assert_eq!(lab.gate.last_use_of(thing), Some(t.recording), "{thing:?}");
    }
    let used = lab.gate.last_use_of(&walked);
    assert_eq!(
        used,
        Some(written),
        "the walk handed its id and weight alone"
    );
}

#[test]
fn a_forwarded_search_feeds_only_what_the_asking_machine_was_handed() {
    for home_of_before in [false, true] {
        let mut lab = Lab::with_packs(vec![marsh()]);
        let owner = lab.next_owner_device();
        let labels = ["heron reed", "water mint", "heron moss"];
        let [found, walked, at_home] =
            labels.map(|label| lab.keep_entity(OWNER, PLANT, label, bank()));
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
        // An older home gives no evidence of which hits it weighed.
        let expected = if home_of_before {
            before
        } else {
            [Moment(lab.clock), before[1]]
        };
        assert_eq!(last_uses(&phone), expected, "legacy home: {home_of_before}");
    }
}

#[test]
fn a_read_of_a_row_and_a_search_name_the_head_of_its_text_and_only_weigh_the_text() {
    use core_gate::core_body::part_a::memory::{DocumentSeen, SEARCH, SearchHit, SeenRow};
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
    let texts = text_rows(&lab, &plant);
    assert!(texts.len() >= 2, "a row of text for each edit: {texts:?}");
    let uses = |lab: &Lab| {
        texts
            .iter()
            .map(|text| lab.gate.last_use_of(text))
            .collect::<Vec<_>>()
    };
    let written = uses(&lab);

    lab.later(2 * DAY);
    let row: Option<SeenRow> = lab.read_at(OWNER, READ_ROW, &plant, bank());
    assert_eq!(lab.gate.last_use_of(&plant), Some(Moment(lab.clock)));
    let query = word_query(TABLE_ENTITY, "sundew");
    let hits: Vec<SearchHit> = lab.read_at(OWNER, SEARCH, &query, bank());
    assert_eq!(lab.gate.last_use_of(&plant), Some(Moment(lab.clock)));
    assert_eq!(uses(&lab), written, "the text was only weighed");

    let head: Option<DocumentSeen> = lab.read_at(OWNER, READ_DOCUMENT_AT, &head_of(&plant), bank());
    let head = head.expect("the plant's text reads");
    assert_eq!(head.text, "It eats flies and gnats.");
    let row = row.expect("the plant is shown").row;
    let [hit] = &hits[..] else {
        panic!("one plant: {hits:?}")
    };
    assert_eq!(hit.row, row, "the row and the hit are one copy");
    assert_eq!(
        row.read::<EntityBody>().unwrap().text_version,
        Some(head.version)
    );
    assert_eq!(
        lab.rows().get(&plant),
        Some(put),
        "the stored row is as it was put"
    );
}

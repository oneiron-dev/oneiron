//! The rows of a definition: found, handed out and erased by the core alone, whichever build saved them, and what is
//! read once a version is erased.

use crate::calls::*;
use crate::earlier::Earlier;
use core_gate::core_body::part_a::memory::{SEARCH, SearchHit, SearchQuery};
use core_pack::verbs::SWITCH_OFF;
use core_pack_api::CompiledBody;
use core_pack_api::base::hex;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use core_vault::log::log_place;
use pack_agent_definitions::forms::{Definition, GetArgs};
use pack_agent_definitions::{PACK, body, kinds, verbs, version_key, words};
use proofs_host::{Vault, done, refused};
use std::collections::BTreeSet;

fn found(v: &mut Vault, words: &str) -> Vec<SearchHit> {
    let query = SearchQuery {
        words: Some(words.into()),
        vector: None,
        tables: vec![TABLE_ENTITY],
        limit: 0,
        inside: Vec::new(),
    };
    v.owner(SEARCH, &query, home())
}

#[test]
fn a_definitions_words_are_found_exported_and_erased_with_the_pack_off() {
    for from_before in [false, true] {
        let (earlier, mut v) = Earlier::vault();
        let person = v.let_in("a member", Some(home()));
        let mut fields_to_save = heron_counter();
        fields_to_save.models = vec!["fixture-ink".into(), "fixture-oak".into()];
        let named = calling(fields_to_save, &["run_2.0-fast", "tally"]);
        let made = if from_before {
            earlier.save(&mut v, None, named.clone())
        } else {
            save(&mut v, None, &fields(None, named.clone())).made
        };
        let seen = get_named(&mut v, Some(&person), made.definition, None);
        assert_eq!(seen.fields, named);
        let archive = v.archive();
        let mut restored = v.restore_on_a_new_machine(archive);
        let again = get_named(&mut restored, Some(&person), made.definition, None);
        assert_eq!(again, seen);

        done(v.owner_answer(SWITCH_OFF, &PACK, log_place()), &SWITCH_OFF);
        for word in ["herons", "tally"] {
            assert!(!found(&mut v, word).is_empty(), "{word}");
        }
        // The export gives the bytes of every row as hex.
        let words = hex::encode(WORDS.as_bytes());
        let archive = v.archive();
        assert!(
            archive
                .values()
                .any(|file| proofs_host::holds(file, words.as_bytes()))
        );
        let tables = v.tables_holding(WORDS.as_bytes());
        assert!(!tables.is_empty());
        assert!(tables.iter().all(|table| !table.starts_with(PACK.as_str())));
        let guidance = "Whenever they tally";
        let labels = v.tables_holding(guidance.as_bytes());
        assert!(!labels.is_empty());
        assert!(
            labels
                .iter()
                .all(|row| row.starts_with(TABLE_ENTITY.as_str()))
        );
        v.reopen();
        v.erase(&version_key(&made), home());
        for word in ["herons", "tally"] {
            assert!(found(&mut v, word).is_empty(), "{word}");
        }
        // A list is a value in a cell of the document, which holds it as hex.
        let in_a_cell = hex::encode(b"camera");
        let said = [
            WORDS,
            "Heron counter",
            "Counts birds",
            "naturalist",
            guidance,
            "run_2.0-fast",
            "fixture-ink",
            "camera",
            in_a_cell.as_str(),
        ];
        for words in said {
            let left = v.tables_holding(words.as_bytes());
            assert!(left.is_empty(), "{words}: {left:?}");
        }
    }
}

#[test]
fn the_words_of_a_definition_stand_in_its_document_and_in_what_its_saves_call_its_models() {
    let (steps, mut v) = steered();
    let first = calling(heron_counter(), &["plan", "count"]);
    let first = save(&mut v, None, &fields(None, first)).made;
    let second = calling(heron_counter(), &["plan", "tally"]);
    save(&mut v, None, &fields(Some(first), second));
    let holds_words = [kinds::DOCUMENT, kinds::MODEL_LABELS];
    let rows = v.rows_and_reopen().into_iter();
    let of_it =
        rows.filter(|(key, row)| key.table == TABLE_ENTITY && holds_words.contains(&row.kind));
    let of_it: BTreeSet<RowKey> = of_it.map(|(key, _)| key).collect();
    assert_eq!(of_it.len(), 3);
    let other = calling(heron_counter(), &["reason", "guess"]);
    save(&mut v, None, &fields(None, other));

    let (send, recv) = std::sync::mpsc::channel();
    steps.next(verbs::GET, move |call| {
        let words = body().words_of(call.view, first.definition);
        send.send(words.into_iter().collect::<BTreeSet<_>>())
            .unwrap();
        call.answer()
    });
    get(&mut v, None, first.definition, None);
    assert_eq!(recv.try_recv().unwrap(), of_it);
}

#[test]
fn an_erase_takes_the_words_of_a_version_and_of_those_after_it() {
    let mut v = vault();
    restrict_model_changes(&mut v);
    let agent = member(&mut v, "Rewriter");
    let as_first = calling(heron_counter(), &["plan", "count"]);
    let first = save(&mut v, None, &fields(None, as_first.clone())).made;
    let swans = Definition {
        instructions: "count the swans".into(),
        ..heron_counter()
    };
    let swans = calling(swans, &["plan", "tally"]);
    let saved = save(&mut v, Some(&agent), &fields(Some(first), swans.clone()));
    let second = saved.made;
    assert_eq!((second.definition, second.version), (first.definition, 2));
    assert!(saved.on && !saved.widened);
    let live = get_named(&mut v, Some(&agent), first.definition, None);
    assert_eq!((live.made, live.newest, live.on), (second, 2, true));
    assert_eq!(
        (live.version_id, live.saved_by),
        (saved.version_id, agent.person.0)
    );
    assert_eq!(live.fields, swans);
    let old = get_named(&mut v, Some(&agent), first.definition, Some(1));
    assert_eq!((old.made, &old.fields), (first, &as_first));

    v.erase(&version_key(&second), home());
    let now = get_named(&mut v, Some(&agent), first.definition, None);
    assert_eq!((now.made, now.newest, now.on), (first, 2, true));
    assert_eq!(now.fields, as_first);
    for word in ["swans", "tally"] {
        assert!(found(&mut v, word).is_empty(), "{word}");
    }

    let geese = Definition {
        instructions: "count the geese".into(),
        ..heron_counter()
    };
    let third = save(&mut v, Some(&agent), &fields(Some(second), geese.clone()));
    assert_eq!((third.made.version, third.on), (3, false));
    let now = get(&mut v, Some(&agent), first.definition, None);
    assert_eq!((now.made, now.fields), (third.made, geese));

    v.erase(&version_key(&first), home());
    for version in [None, Some(1), Some(3)] {
        let args = GetArgs {
            definition: first.definition,
            version,
        };
        let gone = v.owner_answer(verbs::GET, &args, home());
        assert_eq!(refused(gone).word, words::NO_SUCH_DEFINITION);
    }
    assert!(found(&mut v, "geese").is_empty());
}

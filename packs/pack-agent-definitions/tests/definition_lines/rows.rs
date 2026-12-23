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
use pack_agent_definitions::{PACK, body, declaration, kinds, verbs, version_key, words};
use proofs_host::{Build, Steered, Steps, Vault, done, refused};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

/// What the core's own search finds for the Owner at home.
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

/// With the pack off, what a definition says is still found by its words and in the Owner's export, stands in no table
/// of the pack, and goes from every row with the version that says it: what it calls its models too. That holds for a
/// definition of a document as for one from before; and with the pack on, a copy made of the export reads the same
/// definition.
#[test]
fn a_definitions_words_are_found_exported_and_erased_with_the_pack_off() {
    for from_before in [false, true] {
        let (earlier, mut v) = Earlier::vault();
        let person = v.let_in("a member", Some(home()));
        let named = calling(heron_counter(), &["reason", "tally"]);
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
        let mut files = v.archive().into_values();
        let has = |file: Vec<u8>| {
            file.windows(words.len())
                .any(|part| part == words.as_bytes())
        };
        assert!(files.any(has));
        let tables = v.tables_holding(WORDS.as_bytes());
        assert!(!tables.is_empty());
        assert!(tables.iter().all(|table| !table.starts_with(PACK.as_str())));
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
            "Whenever they tally",
            "camera",
            in_a_cell.as_str(),
        ];
        for words in said {
            let left = v.tables_holding(words.as_bytes());
            assert!(left.is_empty(), "{words}: {left:?}");
        }
    }
}

/// A run that reads nothing but what it was given is given these rows of a definition: its document, and what each save
/// of it calls its models. Those of another definition are not among them.
#[test]
fn the_words_of_a_definition_stand_in_its_document_and_in_what_its_saves_call_its_models() {
    let steps = Steps::default();
    let steered = Steered::new(body(), steps.clone());
    let build = Build::default().with_pack(declaration(), steered);
    let mut v = installed(build, &[declaration()]);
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

    let named = Arc::<Mutex<BTreeSet<RowKey>>>::default();
    let kept = named.clone();
    steps.next(verbs::GET, move |call| {
        let words = body().words_of(call.view, first.definition);
        kept.lock().unwrap().extend(words);
        call.answer()
    });
    get(&mut v, None, first.definition, None);
    assert_eq!(*named.lock().unwrap(), of_it);
}

/// The erase of the newest version leaves the one before it, read as it was; the erased label is not given again, and
/// as nobody knows what models it named, a member's next save is off until a holder switches it on. The words of a
/// version are in those after it, so the erase of the first takes them all.
#[test]
fn an_erase_takes_the_words_of_a_version_and_of_those_after_it() {
    let mut v = vault();
    v.set_role_power(
        &verbs::SAVE,
        core_pack_api::decls::grant::roles::MEMBER,
        core_grant::Reach::Vault,
        false,
    );
    let agent = member(&mut v, "Rewriter");
    let as_first = calling(heron_counter(), &["plan", "count"]);
    let first = save(&mut v, None, &fields(None, as_first.clone())).made;
    let swans = Definition {
        instructions: "count the swans".into(),
        ..heron_counter()
    };
    let swans = calling(swans, &["plan", "tally"]);
    let second = save(&mut v, Some(&agent), &fields(Some(first), swans)).made;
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

use crate::recall::{alone, claim, contact, ms, report, under_100_ms};
use core_gate::core_body::part_a::memory::{
    PUT_ENTITY, PUT_RECORD, PutEntityInput, PutRecordInput, SEARCH, STATE_CLAIM, SearchHit,
    SearchQuery, StateClaimInput,
};
use core_memory::index::TABLE_COUNT;
use core_memory::shapes::{KIND_CLAIM, KIND_RECORD};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{Source, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{RowKey, View};
use pack_notes::forms::{CreateArgs, Created, FindArgs, NoteFound};
use pack_notes::verbs as notes_verbs;
use pack_recall_ranking::forms::{AskArgs, Mark, Reply, ServedText, Step, StepArgs};
use pack_recall_ranking::verbs as recall_verbs;
use proofs_host::long_turns::{TURNS, questions, turn};
use proofs_host::program::{self, read};
use proofs_host::{Build, Vault, decode, done};
use serde_json::json;
use std::collections::BTreeMap;
use std::time::Instant;

const BASE_TIME_MS: u64 = 1_790_000_000_000;

fn place_of(label: &str) -> Place {
    Place::whole_world(Id::of(
        Purpose::new("test.word_search_10k_latency"),
        &[label.as_bytes()],
    ))
}

fn open_vault() -> Vault {
    let build = Build::default()
        .with_pack(pack_notes::declaration(), pack_notes::body())
        .with_pack(
            pack_recall_ranking::declaration(),
            pack_recall_ranking::body(),
        );
    let mut vault = Vault::open(build);
    vault.install(&pack_notes::declaration());
    vault.install(&pack_recall_ranking::declaration());
    vault
}

fn query(words: &str, table: Name) -> SearchQuery {
    SearchQuery {
        words: Some(words.into()),
        vector: None,
        tables: vec![table],
        limit: 10,
        inside: Vec::new(),
    }
}

fn ask(question: &str) -> AskArgs {
    AskArgs {
        question: question.into(),
        effort: Some("call".into()),
        ..Default::default()
    }
}

#[test]
fn ten_thousand_long_turns_search_and_recall_answer_under_100_ms_with_no_shared_count_row() {
    let _serial = alone();
    let mut vault = open_vault();
    let home = place_of("home-10k");

    let mut total_chars = 0usize;
    for i in 0..TURNS {
        vault.machine.at(BASE_TIME_MS + (i as u64) * 60_000);
        let text = turn(i);
        total_chars += text.len();
        let speaker = if i % 2 == 0 { "user" } else { "assistant" };
        let fields = BTreeMap::from([
            ("speaker".into(), speaker.into()),
            ("turn".into(), i.to_string()),
        ]);
        let input = PutRecordInput {
            kind: KIND_RECORD,
            text,
            fields,
            source: Source::Observed,
            level: 0,
            written_from: Vec::new(),
            origin: format!("turn/{i}").into_bytes(),
            occurred: None,
        };
        let _: RowKey = vault.owner_at(PUT_RECORD, &input, home);
    }
    let avg_chars = total_chars / TURNS;
    assert!(
        (2_000..=2_300).contains(&avg_chars),
        "expected ~2,100-char turns, got average {avg_chars} chars"
    );
    {
        let snap = vault.host().gate().store_snapshot();
        assert_eq!(snap.scan(&TABLE_RECORD, &[]).len(), TURNS);
        assert!(
            snap.scan(&TABLE_COUNT, &[]).is_empty(),
            "no shared count row may be written (gate-j7c-1)"
        );
    }

    let questions = questions();
    let mut search_ms = Vec::with_capacity(questions.len());
    for q in &questions {
        let query = query(q, TABLE_RECORD);
        let t = Instant::now();
        let hits: Vec<SearchHit> = vault.owner(SEARCH, &query, home);
        search_ms.push(ms(t.elapsed()));
        assert!(
            (1..=10).contains(&hits.len()),
            "memory.search hits for {q}: {}",
            hits.len()
        );
    }
    let p95 = report("memory.search (10k turns, limit 10)", search_ms);
    under_100_ms("memory.search p95", p95);

    let mut recall_ms = Vec::with_capacity(questions.len());
    for q in &questions {
        let request = ask(q);
        let t = Instant::now();
        let reply: Reply = vault.owner_at(recall_verbs::ASK, &request, home);
        recall_ms.push(ms(t.elapsed()));
        if reply.mark == Mark::Partial {
            assert!(cfg!(debug_assertions), "Partial for {q}: {:?}", reply.why);
        }
        assert!(!reply.rows.is_empty(), "no recall rows for {q}");
    }
    let p95 = report("recall.ask (10k turns, effort call)", recall_ms);
    under_100_ms("recall.ask p95", p95);
}

fn note(v: &mut Vault, place: Place, title: &str, body: &str, origin: &[u8]) -> RowKey {
    let mut args: CreateArgs = read(&program::note("observation", title, body, &[]));
    args.origin = Some(origin.to_vec());
    let result: Created = v.owner(notes_verbs::CREATE, &args, place);
    RowKey::by_id(TABLE_ENTITY, result.note)
}

#[test]
fn note_created_via_notes_create_and_dotted_predicate_claim_are_found_and_served_with_body() {
    let mut vault = open_vault();
    let home = place_of("home-faults");
    let elsewhere = place_of("elsewhere-faults");
    vault.machine.at(BASE_TIME_MS);

    let short_body = "We decided to switch to high mountain jasmine oolong.";

    let note_key = note(
        &mut vault,
        home,
        "Morning brew",
        short_body,
        b"note/morning-brew",
    );
    let hits: Vec<SearchHit> = vault.owner(SEARCH, &query("oolong", TABLE_ENTITY), home);
    assert!(hits.iter().any(|h| h.key == note_key));
    let find = FindArgs {
        words: "oolong".into(),
        kind: None,
        count: Some(10),
    };
    let found: Vec<NoteFound> = vault.owner(notes_verbs::FIND, &find, home);
    assert_eq!(found.len(), 1);
    assert!(found[0].excerpt.contains("oolong"));
    let short: Reply = vault.owner_at(recall_verbs::ASK, &ask("oolong"), home);
    let row = short
        .rows
        .iter()
        .find(|r| r.key == note_key)
        .expect("note recalled");
    assert_eq!(row.text, format!("Morning brew\n{short_body}"));

    let filler = " Water stood in the lower field and nothing was sown there.".repeat(45);
    let body = format!("{filler} We spotted the verdigris lantern at low tide.{filler}");
    let long = note(
        &mut vault,
        home,
        "Harbour survey",
        &body,
        b"note/harbour-survey",
    );
    let words = "verdigris lantern";
    let answer: Reply = vault.owner_at(recall_verbs::ASK, &ask(words), home);
    let pos = answer
        .rows
        .iter()
        .position(|r| r.key == long)
        .expect("long note recalled");
    assert!(answer.rows[pos].text.contains(words));
    let served = &answer.served_as.as_ref().expect("passage metadata").texts[pos];
    let ServedText::Passage { whole } = served else {
        panic!("expected a passage")
    };
    let expand = StepArgs {
        handle: None,
        step: Step::Expand {
            reference: whole.clone(),
        },
    };
    let full: Reply = vault.owner_at(recall_verbs::STEP, &expand, home);
    assert_eq!(full.rows.len(), 1);
    assert_eq!(full.rows[0].text, format!("Harbour survey\n{body}"));

    let outsider = vault.let_in("outsider", Some(elsewhere));
    let answer = vault.call_at(Some(outsider), recall_verbs::STEP, &expand, elsewhere);
    let hidden: Reply = decode(&done(answer, &recall_verbs::STEP).0);
    assert!(
        hidden.rows.is_empty(),
        "outsider read another place's passage"
    );
    let mut ann: PutEntityInput = read(&contact("Ann"));
    ann.level = level::PRIVATE;
    let person: RowKey = vault.owner_at(PUT_ENTITY, &ann, home);
    let mut tea: StateClaimInput = read(&claim(&json!(person), "prefers.tea", "sencha"));
    tea.level = level::PRIVATE;
    let claim_key: RowKey = vault.owner_at(STATE_CLAIM, &tea, home);

    let claims: Vec<SearchHit> = vault.owner(SEARCH, &query("tea", TABLE_CLAIM), home);
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].key, claim_key);
    let request = AskArgs {
        kinds: vec![KIND_CLAIM],
        ..ask("tea")
    };
    let reply: Reply = vault.owner_at(recall_verbs::ASK, &request, home);
    assert_eq!(reply.rows.len(), 1);
    assert_eq!(reply.rows[0].key, claim_key);
    assert_eq!(reply.rows[0].text, "prefers.tea sencha");
}

//! T10 and T11 of the model-call design through the real Gate and the REAL `model-routing` (its bind, its walk, its
//! free unkept attempt), with one stand-in: `wire`, a filler of `model.slot` inside the vault that answers with a
//! scripted reply and keeps the text of every request it was handed (as agent-loop's tests do). The pass, its reads,
//! its one ask and its one note are the pack's own. The day the real chat wire and the awaited send stand, the same
//! two sentences are proved against the loopback server in place of the stand-in.

use super::{holding, home, owner_states_source, scan};
use core_gate::core_body::part_a::memory::{READ_DOCUMENT, READ_ROW, SeenRow};
use core_grant::Reach;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_dreamer::{forms, kinds, model, model_switch, verbs};
use pack_model_routing::forms::{CacheWindows, CallKind, Finish, Locality, Model, ModelHere, OfferRow, PaidBy, Part, Prices, Provider, RowsChanged, Season, SlotAnswer, SlotDescribed, SlotRequest, Terminal};
use proofs_host::{Build, Vault, decode, done};
use std::collections::BTreeMap;

const WIRE: &str = "wire";
const REQUESTS: Name = Name::new("wire.requests");
const SENT: Name = Name::new("wire.sent");
const SLUG: &str = "offer-wire";
/// The words of the model's scripted reply: the note's lines.
const REPLY: &str = "curlew-line: the two rows speak of one person";

fn wire() -> Declaration {
    let mut d = Declaration::new(Name::new(WIRE), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(REQUESTS, REQUESTS, Shape::Table), KindDecl::new(SENT, SENT, Shape::Table)];
    d.effects = vec![EffectDecl { name: Name::new("wire.request_rows"), guarded: false }];
    let mut serve = VerbDecl::write(Name::new("wire.serve"), pack_model_routing::forms::names::SLOT_REQUEST, pack_model_routing::forms::names::SLOT_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &[Name::new("wire.request_rows")])
        .filling(pack_model_routing::port::SLOT, pack_model_routing::port::SERVE);
    serve.answer_not_kept = true;
    d.verbs = vec![VerbDecl::read(Name::new("wire.describe"), pack_model_routing::forms::names::NOTHING, pack_model_routing::forms::names::SLOT_DESCRIBED).filling(pack_model_routing::port::SLOT, pack_model_routing::port::DESCRIBE), serve];
    d.ports_filled = vec![pack_model_routing::port::SLOT];
    d.grant_asked.powers = [Name::new("wire.describe"), Name::new("wire.serve")].into_iter().collect();
    d.words.error_words = vec![Name::new("wire.unreadable")];
    d
}

struct Wire(Declaration);

impl CompiledBody for Wire {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("wire.unreadable"), "the request does not read as the port's form");
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| bad())?.args;
        if name.as_str() == "wire.describe" {
            let here = SlotDescribed { models: vec![ModelHere { model: "wire-model".to_string(), ready: true, kinds: vec![CallKind::Generate] }], serve_keeps_no_answer: true };
            return Ok(Answer { output: postcard::to_allocvec(&here).expect("plain data"), ..Answer::default() });
        }
        let key = RowKey::new(REQUESTS, b"count".to_vec());
        let before = view.get(&key);
        let count = before.as_ref().and_then(|row| row.read::<u64>()).unwrap_or(0) + 1;
        let expected = before.map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let request = postcard::from_bytes::<SlotRequest>(&args).map_err(|_| bad())?;
        let text: String = request.messages.iter().flat_map(|message| message.parts.iter()).filter_map(|part| if let Part::Text { text, .. } = part { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("\n");
        let sent = RowKey::new(SENT, count.to_be_bytes().to_vec());
        let batch = Batch::new().expect(key.clone(), expected).put(Draft::of(key, REQUESTS, cx.place, &count)).expect(sent.clone(), Expected::Absent).put(Draft::of(sent, SENT, cx.place, &text));
        let reply = SlotAnswer::Served { parts: vec![Part::Text { text: REPLY.to_owned(), signature: None }], terminal: Terminal { finish: Finish::Stop, usage: None, model_answered: None, partial: None } };
        Ok(Answer { output: postcard::to_allocvec(&reply).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn put<T: serde::Serialize>(vault: &mut Vault, verb: Name, row: &T) {
    let changed: RowsChanged = vault.owner(verb, row, home());
    assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
}

/// A rooted vault with model-routing, the stand-in filler and this pack, each installed with the core's verb; one
/// FREE offer of the switch's first model put by the Owner through model-routing's verbs and bound to the role named
/// as the switch's first position (the design's answer 5).
fn vault() -> Vault {
    let build = Build::default()
        .with_pack(pack_model_routing::declaration(), pack_model_routing::body())
        .with_pack(wire(), Wire(wire()))
        .with_pack(pack_dreamer::declaration(), pack_dreamer::body());
    let mut vault = Vault::open(build);
    for declaration in [pack_model_routing::declaration(), wire(), pack_dreamer::declaration()] {
        vault.install(&declaration);
    }
    let first = model::row(&model_switch::FIRST).expect("the first position has its row");
    let provider = Provider {
        name: WIRE.to_string(),
        filler: Name::new(WIRE),
        locality: Locality::OwnServer,
        host: Some("model.home.arpa".to_string()),
        base_path: "/v1".to_string(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_string())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let model_row = Model {
        id: format!("family/{}", first.model),
        kinds: vec![CallKind::Generate],
        takes_images: false,
        takes_audio: false,
        context_tokens: u64::from(first.context_tokens),
        max_output_tokens: u64::from(first.thought_budget_tokens + first.answer_tokens),
        prices: Prices::default(),
        descriptions: ["the Dreamer's model".to_string(), String::new(), String::new(), String::new()],
        scores: Vec::new(),
        retires_at: None,
        abilities: Vec::new(),
    };
    let offer = OfferRow { name: SLUG.to_string(), model: model_row.id.clone(), provider: WIRE.to_string(), wire_model: "wire-model".to_string(), kinds: vec![CallKind::Generate], paid: PaidBy::Free, outside_agent: false };
    let season = Season { name: "latest".to_string(), roles: BTreeMap::from([(model_switch::FIRST.as_str().to_string(), vec![SLUG.to_string()])]), replaced: None };
    put(&mut vault, pack_model_routing::verbs::PROVIDER_PUT, &provider);
    put(&mut vault, pack_model_routing::verbs::MODEL_PUT, &model_row);
    put(&mut vault, pack_model_routing::verbs::OFFER_PUT, &offer);
    put(&mut vault, pack_model_routing::verbs::SEASON_PUT, &season);
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::HERE_REPORT, &(), home());
    vault
}

/// The requests the stand-in filler was handed, each as the text the model was sent.
fn sent(vault: &mut Vault) -> Vec<String> {
    scan(vault).into_iter().filter(|(key, _)| key.table == SENT).filter_map(|(_, row)| row.read::<String>()).collect()
}

/// The Owner's pass of `rows` at `place`: the note it wrote.
fn owner_passes(vault: &mut Vault, rows: Vec<RowKey>, place: Place) -> forms::PassDone {
    let frame = ActInput { args: postcard::to_allocvec(&forms::PassAsked { rows }).expect("plain data"), ..ActInput::default() };
    decode(&done(vault.call(None, verbs::PASS, frame, place), &verbs::PASS).0)
}

fn note_key(note: &EntityId) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, note.0)
}

fn reads_row(vault: &mut Vault, who: Option<&proofs_host::LetIn>, key: &RowKey, place: Place) -> Option<SeenRow> {
    match who {
        None => vault.owner(READ_ROW, key, place),
        Some(reader) => decode(&done(vault.call_signed(&reader.key, READ_ROW, key, place), &READ_ROW).0),
    }
}

/// T10: one pass asks the model ONCE and writes ONE `dreamer.note` whose lines are the model's answer and whose
/// sources are every row it read. The model was sent the pass's pinned instruction and the text of both rows; the
/// pass's kept answer names the note and the count, and no other row of the pack's kinds stands.
#[test]
fn one_pass_asks_the_model_once_and_writes_one_note_that_names_every_row_it_read() {
    let mut vault = vault();
    let about = EntityId(vault.let_in("a person", None).person.0);
    let first = owner_states_source(&mut vault, about, (b"source/t10-1", "sandpiper-first"), home());
    let second = owner_states_source(&mut vault, about, (b"source/t10-2", "sandpiper-second"), home());
    let passed = owner_passes(&mut vault, vec![first.clone(), second.clone()], home());
    assert_eq!(passed.sources, 2, "the note is written from both rows");
    let asked = sent(&mut vault);
    assert_eq!(asked.len(), 1, "the model was asked once");
    assert!(asked[0].contains("sandpiper-first") && asked[0].contains("sandpiper-second"), "the model read both rows");
    assert!(asked[0].contains(pack_dreamer::body::PASS_TEXT.lines().next().unwrap_or_default()), "with the pass's pinned instruction");
    let note = note_key(&passed.note);
    let seen = reads_row(&mut vault, None, &note, home()).expect("the Owner reads the note");
    assert_eq!(seen.row.kind, kinds::NOTE);
    let lines: Option<String> = vault.owner(READ_DOCUMENT, &passed.note, home());
    assert_eq!(lines.as_deref(), Some(REPLY), "the note's lines are the model's answer");
    let of_the_pack: Vec<(RowKey, Name)> = scan(&mut vault).into_iter().filter(|(key, row)| row.kind.is_under(&pack_dreamer::PACK) && key.table == TABLE_ENTITY).map(|(key, row)| (key, row.kind)).collect();
    assert_eq!(of_the_pack, vec![(note, kinds::NOTE)], "one row of the pack's kinds: the note");
}

/// T11: a reader not shown ONE of the sources reads no word of the note (neither the row nor its lines), while a
/// reader shown both reads it; the Owner's erase of one source takes the note, and no stored row keeps a word of the
/// model's answer. The two sources stand in two projects of one world, so one note is read by whoever is shown both.
#[test]
fn a_reader_not_shown_one_source_reads_no_word_of_the_note_and_the_erase_of_a_source_takes_it() {
    let mut vault = vault();
    let about = EntityId(vault.let_in("a person", None).person.0);
    let (first, second) = (vault.start_project("a first project", home().world), vault.start_project("a second project", home().world));
    let in_first = owner_states_source(&mut vault, about, (b"source/t11-1", "turnstone-first"), first);
    let in_second = owner_states_source(&mut vault, about, (b"source/t11-2", "turnstone-second"), second);
    let (of_one, of_both) = (vault.let_in("a reader of the first project", None), vault.let_in("a reader of the world", None));
    vault.give(Holder::person(of_one.person), None, &[powers::READ], Reach::At(first));
    vault.give(Holder::person(of_both.person), None, &[powers::READ], Reach::At(home()));
    let passed = owner_passes(&mut vault, vec![in_first.clone(), in_second.clone()], home());
    let note = note_key(&passed.note);
    assert!(reads_row(&mut vault, Some(&of_both), &note, home()).is_some(), "a reader shown both sources reads the note");
    assert!(reads_row(&mut vault, Some(&of_one), &in_first, first).is_some(), "the reader of the first project is shown its source");
    assert!(reads_row(&mut vault, Some(&of_one), &note, first).is_none(), "and not the note: one source is not shown");
    let lines: Option<String> = decode(&done(vault.call_signed(&of_one.key, READ_DOCUMENT, &passed.note, first), &READ_DOCUMENT).0);
    assert_eq!(lines, None, "nor a word of its lines");
    assert!(!holding(&mut vault, b"curlew-line").is_empty(), "the answer's words stand in the note before the erase");
    vault.erase(&in_second, second);
    assert!(reads_row(&mut vault, None, &note, home()).is_none(), "the erase of a source took the note");
    assert_eq!(holding(&mut vault, b"curlew-line"), Vec::<String>::new(), "no stored row keeps a word of the model's answer");
}

/// F43 of the batch read of M1: a pass over 65 rows and over 65,536 bytes of text is NOT refused; it completes in
/// pages. Each page is asked once and leaves its own note; the pass's note is written from all 65 rows and holds the
/// lines of every page, in order. Every row is read by exactly one ask, and no ask reads more than one page holds.
#[test]
fn a_pass_over_65_rows_and_over_65536_bytes_completes_in_pages() {
    let mut vault = vault();
    let about = EntityId(vault.let_in("a person", None).person.0);
    let filler = "x".repeat(1_100);
    let rows: Vec<RowKey> = (0..65)
        .map(|i| {
            let origin = format!("source/paged-{i:03}");
            owner_states_source(&mut vault, about, (origin.as_bytes(), &format!("dunlin-{i:03} {filler}")), home())
        })
        .collect();
    assert!(rows.len() > 64 && rows.len() * filler.len() > 65_536, "the pass is over both of the old caps");
    let passed = owner_passes(&mut vault, rows, home());
    assert_eq!(passed.sources, 65, "the note is written from all 65 rows");
    let asked = sent(&mut vault);
    assert!(asked.len() >= 2, "the pass was read in pages: {} asks", asked.len());
    for i in 0..65 {
        let marker = format!("dunlin-{i:03} ");
        assert_eq!(asked.iter().filter(|text| text.contains(&marker)).count(), 1, "row {i} is read by exactly one ask");
    }
    for text in &asked {
        let in_this = (0..65).filter(|i| text.contains(&format!("dunlin-{i:03} "))).count();
        assert!((1..=64).contains(&in_this), "an ask reads one page of 1 to 64 rows, not {in_this}");
        assert!(in_this * filler.len() <= 65_536 + filler.len(), "an ask reads no more text than a page holds");
    }
    let lines: Option<String> = vault.owner(READ_DOCUMENT, &passed.note, home());
    assert_eq!(lines, Some(vec![REPLY; asked.len()].join("\n\n")), "the pass's note holds the lines of every page");
    let seen = reads_row(&mut vault, None, &note_key(&passed.note), home()).expect("the Owner reads the pass's note");
    assert_eq!(seen.row.kind, kinds::NOTE);
    let notes = scan(&mut vault).into_iter().filter(|(key, row)| row.kind == kinds::NOTE && key.table == TABLE_ENTITY).count();
    assert_eq!(notes, asked.len() + 1, "one note for each page and one for the pass");
}

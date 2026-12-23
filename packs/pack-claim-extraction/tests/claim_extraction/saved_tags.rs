//! Sentences 1 and 2: candidates from saved tags, through the landed pack `tagging` (its `tag.read`; the
//! observation is made by the tagger the vault arms, a stand-in behind `model-routing`'s slot) and the stand-in
//! `talk`.

use super::gate::home;
use super::stand_ins::talk;
use super::tagger;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::RowKey;
use pack_claim_extraction::forms::{CandidatesAsked, CandidatesFound, LeftOutWhy, MadeFrom, SourceAt, Speaker, Subject, UnreadWhy};
use pack_claim_extraction::{declaration, keys, verbs, words};
use pack_tagging::forms::{Freshness, HeldTags, MadeBy, Outcome, ReadArgs, ReadOutput, TurnArgs, TurnOutput};
use proofs_host::{Build, Vault, refused};

const WORDS: &str = "Marguerite met Jonas in Lisbon";
const TWICE: &str = "Marguerite met Jonas. Marguerite met Jonas.";
/// The tag slot's answer over either text: two people and one relation between them (tagging's own test answer).
const SPANS: &str = r#"{"spans":[{"message":0,"start":0,"end":10,"label":"person","confidence":0.9},{"message":0,"start":15,"end":20,"label":"person","confidence":0.8}],"links":[],"vad":{"valence":0.2,"arousal":0.3,"dominance":0.4},"relations":[{"head":0,"tail":1,"label":"met","confidence":0.6}],"stack_sha16":"0123456789abcdef"}"#;

fn set(vault: &mut Vault, key: Name, value: Value) {
    let answer = vault.set(None, key, value);
    vault.done_or_confirmed(answer, &Name::new("setting.set"));
}

fn map(pairs: &[(&str, &str)]) -> Value {
    Value::Map(pairs.iter().map(|(k, v)| (k.to_string(), Value::Text(v.to_string()))).collect())
}

/// A vault with talk, the serving pack, tagging and this pack; tagging's label and relation maps name `person`
/// and `met`.
fn vault() -> Vault {
    vault_of(false)
}

fn vault_of(with_resolution: bool) -> Vault {
    let (talk, talk_body) = talk::talk();
    let (filler, filler_body) = tagger::tagger();
    let build = Build::default()
        .with_pack(talk.clone(), talk_body)
        .with_pack(pack_model_routing::declaration(), pack_model_routing::body())
        .with_pack(filler.clone(), filler_body)
        .with_pack(pack_tagging::declaration(), pack_tagging::body())
        .with_pack(pack_entity_resolution::declaration(), pack_entity_resolution::body())
        .with_pack(declaration(), pack_claim_extraction::body());
    let mut vault = Vault::open(build);
    let mut packs = vec![talk, pack_model_routing::declaration(), filler, pack_tagging::declaration(), declaration()];
    if with_resolution {
        packs.insert(4, pack_entity_resolution::declaration());
    }
    for d in packs {
        vault.install(&d);
    }
    // Need G10 (tagging's own tests): the tagger's firing calls another pack's verb and would wait for the Owner.
    vault.never_ask_for_reversible_work();
    for place in [home(), room(), core_vault::log::log_place()] {
        tagger::catalogue_at(&mut vault, place);
    }
    set(&mut vault, tagger::ANSWER, Value::Text(SPANS.into()));
    set(&mut vault, Name::new("tag.labels"), map(&[("person", "person")]));
    set(&mut vault, Name::new("tag.relations"), map(&[("met", "met")]));
    vault
}

/// A room inside the home world: a narrower place.
fn room() -> core_pack_api::rows::scope::Place {
    use core_pack_api::rows::scope::Axis;
    core_pack_api::rows::scope::Place { relationship: Axis::One(core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("extract.test"), &[b"room"])), ..home() }
}

/// A turn with one message on `side`, tagged by the tagger the vault arms at the ticks after it: the turn's key
/// and version.
fn tagged_turn(vault: &mut Vault, origin: &str, side: &str, text: &str) -> SourceAt {
    tagged_turn_at(vault, origin, side, text, home())
}

fn tagged_turn_at(vault: &mut Vault, origin: &str, side: &str, text: &str, place: core_pack_api::rows::scope::Place) -> SourceAt {
    let turn: RowKey = vault.owner(talk::POST, &talk::Post { origin: origin.into(), side: side.into(), text: text.into(), also: Vec::new() }, place);
    vault.tick_after(1_000);
    vault.ticks(8);
    let frame = core_pack_api::ActInput { place: Some(place), args: postcard::to_allocvec(&ReadArgs { turns: vec![turn.clone()] }).expect("plain"), ..core_pack_api::ActInput::default() };
    let read: ReadOutput = proofs_host::decode(&proofs_host::done(vault.owner_frame(Name::new("tag.read"), frame, place), &Name::new("tag.read")).0);
    assert!(read.turns.iter().any(|t| t.turn == turn && t.observation.envelope.made_by == MadeBy::Tagger), "the tagger tagged the turn: {read:?}");
    let version = vault.stored_rows().into_iter().find(|(key, _)| key == &turn).map(|(_, row)| row.version()).expect("the turn is stored");
    vault.reopen();
    SourceAt { key: turn, version }
}

/// The entries of the vault's list of changes (Setting's table `setting.change`) for `extract.speakers`.
fn changes_of_speakers(vault: &mut Vault) -> usize {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.iter().filter(|(key, _)| key.table == core_setting::TABLE_CHANGE).filter_map(|(_, row)| row.read_in_form::<core_setting::ChangeRow>().ok()).filter(|change| change.key == keys::SPEAKERS).count()
}

fn candidates(vault: &mut Vault, sources: Vec<SourceAt>) -> CandidatesFound {
    vault.owner(verbs::CANDIDATES, &CandidatesAsked { sources }, home())
}

/// Sentence 1, IN PART: a SEAM test on the stand-in `talk` (a turn and one message, the same place and writer); the
/// sentence passes when a door runs on the real `talk`.
#[test]
fn seam_on_the_stand_in_talk_extract_candidates_over_a_turn_with_saved_tags_returns_candidates_each_with_its_passage_and_a_quote_found_exactly_once() {
    let mut vault = vault();
    let turn = tagged_turn(&mut vault, "t1", "A", WORDS);
    // The turn of talk is listed in the owed list too, after the tick that heard it.
    let listed: pack_claim_extraction::forms::OwedPage = vault.owner(verbs::OWED_PAGE, &pack_claim_extraction::forms::OwedPageAsked { state: None, after: None, limit: 0 }, home());
    assert_eq!(listed.spans.iter().map(|s| &s.source).collect::<Vec<_>>(), vec![&turn], "the turn is owed at the version read");
    let found = candidates(&mut vault, vec![turn.clone()]);
    let [one] = found.candidates.as_slice() else { panic!("one candidate: {found:?}") };
    assert_eq!(one.subject, Subject::Named { kind: "person".into(), name: "Marguerite".into() });
    assert_eq!((one.predicate.as_str(), one.value.as_str(), one.confidence), ("met", "Jonas", 600));
    assert_eq!(&WORDS[one.quote.start as usize..one.quote.end as usize], "Marguerite met Jonas", "the quote's offsets are bound by code");
    assert_eq!((one.passage.start, one.passage.end), (0, WORDS.len() as u32), "the passage is the message's text");
    assert_eq!((one.source.clone(), one.made_from, one.speaker, one.imported), (turn.clone(), MadeFrom::SavedTags, Speaker::Person, false));
    assert_eq!(one.place, home(), "the candidate names the turn's own place");
    // A room's talk, read by a call at the whole world: the candidate names the room, no wider place.
    let in_room = tagged_turn_at(&mut vault, "r1", "A", WORDS, room());
    let found = candidates(&mut vault, vec![in_room]);
    assert_eq!(found.candidates.iter().map(|c| c.place).collect::<Vec<_>>(), vec![room()], "{found:?}");

    // A quote that occurs twice in its passage is refused.
    let twice = tagged_turn(&mut vault, "t2", "A", TWICE);
    let found = candidates(&mut vault, vec![twice]);
    assert!(found.candidates.is_empty(), "{found:?}");
    assert_eq!(found.left_out.iter().map(|l| l.why).collect::<Vec<_>>(), vec![LeftOutWhy::QuoteTwice]);

    // Text with no source is refused: the input carries rows only, and bytes past the form are refused.
    let with_text = postcard::to_allocvec(&(CandidatesAsked { sources: vec![turn.clone()] }, "Jonas met Marguerite")).expect("plain");
    let input = core_pack_api::ActInput { args: with_text, ..core_pack_api::ActInput::default() };
    let refusal = refused(vault.owner_frame(verbs::CANDIDATES, input, home()));
    assert_eq!(refusal.word, words::INPUT_UNREADABLE);

    // A source moved since the version named reads nothing.
    let moved = SourceAt { key: turn.key.clone(), version: core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("extract.test"), &[b"old"]) };
    assert_eq!(candidates(&mut vault, vec![moved]).unread[0].why, UnreadWhy::SourceMoved);
}

#[test]
fn words_of_the_system_a_tool_or_injected_text_give_no_candidate_a_counterpartys_words_are_not_admitted_and_extract_speakers_is_changed_by_the_owner_only() {
    let mut vault = vault();
    let system = tagged_turn(&mut vault, "s1", "system", WORDS);
    let tool = tagged_turn(&mut vault, "s2", "tool", WORDS);
    let injected = tagged_turn(&mut vault, "s3", "injected", WORDS);
    let theirs = tagged_turn(&mut vault, "c1", "counterparty", WORDS);
    // While `extract.speakers` is not set each of them is read, and its candidate keeps that nobody proved who spoke.
    let every = [&system, &tool, &injected, &theirs].map(SourceAt::clone);
    let found = candidates(&mut vault, every.into());
    assert!(found.unread.is_empty(), "{found:?}");
    let speakers: Vec<Speaker> = found.candidates.iter().map(|c| c.speaker).collect();
    assert_eq!(speakers, vec![Speaker::Unknown; 4], "{found:?}");

    // The Owner names whose words count.
    let named = ["person", "agent", "counterparty"].map(|word| Value::Text(word.into()));
    set(&mut vault, keys::SPEAKERS, Value::List(named.into()));
    let found = candidates(&mut vault, vec![system, tool, injected]);
    assert!(found.candidates.is_empty(), "{found:?}");
    assert_eq!(found.unread.iter().map(|u| u.why).collect::<Vec<_>>(), vec![UnreadWhy::SpeakerNotAdmitted; 3]);

    // A counterparty's words carry no proof of their writer's class in the form `talk` gives (NAMES-GAP[talk]):
    // not admitted, even with `side` saying so.
    assert_eq!(candidates(&mut vault, vec![theirs]).unread[0].why, UnreadWhy::SpeakerNotAdmitted);

    // A member who is no Owner does not change the risky key; the Owner does, and his change is in force.
    let own = tagged_turn(&mut vault, "p1", "A", WORDS);
    let bea = vault.let_in("Bea", Some(home()));
    // She may set a NORMAL key of the pack (the Owner gives her the core's `setting.set`), and her set of the risky
    // one is refused by its exact word.
    vault.give(core_pack_api::decls::grant::Holder::person(bea.person.0), None, &[Name::new("setting.set")], core_grant::Reach::Vault);
    let answer = vault.set_signed(Some(bea.key.clone()), keys::HINTS_ASK, Value::Int(4));
    vault.done_or_confirmed(answer, &Name::new("setting.set"));
    let only_agents = Value::List(vec![Value::Text("agent".into())]);
    let answer = vault.set_signed(Some(bea.key.clone()), keys::SPEAKERS, only_agents.clone());
    let refusal = refused(answer);
    assert_eq!(refusal.word.as_str(), "setting.risky_needs_owner", "{refusal:?}");
    assert_eq!(candidates(&mut vault, vec![own.clone()]).candidates.len(), 1, "unchanged by her");
    assert_eq!(
        changes_of_speakers(&mut vault),
        1,
        "her refused change is not in the list of changes"
    );
    let answer = vault.set_signed(None, keys::SPEAKERS, only_agents);
    vault.done_or_confirmed(answer, &Name::new("setting.set"));
    assert_eq!(
        changes_of_speakers(&mut vault),
        2,
        "the Owner's change stands in the list of changes"
    );
    assert_eq!(candidates(&mut vault, vec![own]).unread[0].why, UnreadWhy::SpeakerNotAdmitted, "the Owner's change is in force");
}

fn tag_read(vault: &mut Vault, turn: &RowKey) -> ReadOutput {
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&ReadArgs { turns: vec![turn.clone()] }).expect("plain"), ..core_pack_api::ActInput::default() };
    proofs_host::decode(&proofs_host::done(vault.owner_frame(Name::new("tag.read"), frame, home()), &Name::new("tag.read")).0)
}

fn version_of(vault: &mut Vault, key: &RowKey) -> core_pack_api::base::fingerprint::Id {
    let version = vault.stored_rows().into_iter().find(|(k, _)| k == key).map(|(_, row)| row.version()).expect("stored");
    vault.reopen();
    version
}

/// Group C of the second mend: candidates come from saved tags only when the observation covers the turn as the
/// old code required. Held tags an import hands in (their model is the import's word) and tags gone stale after an
/// edit of the message give NO candidate from their offsets: the row falls to a reading by a model, which a private
/// turn does not get while no route is proved (G109).
#[test]
fn held_tags_and_stale_tags_give_no_candidate_from_their_offsets() {
    let mut vault = vault();
    let turn: RowKey = vault.owner(talk::POST, &talk::Post { origin: "h1".into(), side: "A".into(), text: WORDS.into(), also: Vec::new() }, home());
    vault.tick_after(1_000);
    let held = TurnArgs { turn: turn.clone(), held: Some(HeldTags { model: "import-tagger-v0".into(), answer: SPANS.into(), sent: None }) };
    let landed: TurnOutput = vault.owner(Name::new("tag.turn"), &held, home());
    assert_eq!(landed.outcome, Outcome::Saved, "the held tags landed");
    let version = version_of(&mut vault, &turn);
    let found = candidates(&mut vault, vec![SourceAt { key: turn, version }]);
    assert!(found.candidates.is_empty(), "{found:?}");
    assert_eq!(found.unread.iter().map(|u| u.why).collect::<Vec<_>>(), vec![UnreadWhy::RouteNotProved], "{found:?}");

    // Tagged by the armed tagger, then the message is edited: the same byte offsets now name other words.
    let tagged = tagged_turn(&mut vault, "e1", "A", WORDS);
    let _: RowKey = vault.owner(talk::POST, &talk::Post { origin: "e1".into(), side: "A".into(), text: "Jonas met Marguerite in Lisbon".into(), also: Vec::new() }, home());
    vault.tick_after(1_000);
    let read = tag_read(&mut vault, &tagged.key);
    assert_eq!(read.turns.iter().map(|t| t.state).collect::<Vec<_>>(), vec![Freshness::Stale], "the observation is stale until the next reading");
    let version = version_of(&mut vault, &tagged.key);
    let found = candidates(&mut vault, vec![SourceAt { key: tagged.key, version }]);
    assert!(found.candidates.is_empty(), "no candidate from stale offsets: {found:?}");
    assert_eq!(found.unread.iter().map(|u| u.why).collect::<Vec<_>>(), vec![UnreadWhy::RouteNotProved], "{found:?}");
}

fn owed(vault: &mut Vault) -> pack_claim_extraction::forms::OwedPage {
    vault.owner(verbs::OWED_PAGE, &pack_claim_extraction::forms::OwedPageAsked { state: None, after: None, limit: 0 }, home())
}

/// The key of a turn's one message, from the stored turn.
fn message_of(vault: &mut Vault, turn: &RowKey) -> RowKey {
    let rows = vault.stored_rows();
    vault.reopen();
    let body: core_pack_api::rows::memory::EntityBody = rows.iter().find(|(k, _)| k == turn).and_then(|(_, row)| row.read()).expect("the turn");
    RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, core_pack_api::base::hex::decode_vec_any_case(&body.fields["messages"]).expect("its message"))
}

/// Group B of the second mend: an owed row is made from the turn's messages, so each is a source of it. An erase of
/// the one message, the pack switched off, takes the owed row (and the features inferred from the message) with it.
#[test]
fn an_erase_of_a_message_takes_the_owed_row_scored_from_it_with_the_pack_switched_off() {
    let mut vault = vault();
    let turn = tagged_turn(&mut vault, "m1", "A", WORDS);
    assert_eq!(owed(&mut vault).spans.len(), 1);
    let message = message_of(&mut vault, &turn.key);
    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_claim_extraction::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&message, home());
    let owed_rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table == pack_claim_extraction::kinds::OWED).count();
    vault.reopen();
    assert_eq!(owed_rows, 0, "the owed row went with the message it was scored from");
}

/// Group B of the second mend: `extract.owed.done` marks a reading only against the LIVE revisions of what was read.
/// The message is edited between the read and the mark (no turn's version need change): the mark is refused, the
/// sweep hears the message and lists the span owed again, and a mark at the new state stands.
#[test]
fn an_edit_of_a_message_between_the_read_and_the_mark_leaves_the_span_owed() {
    use pack_claim_extraction::forms::{OwedState, SpansChanged, SpansNamed};
    let mut vault = vault();
    let turn = tagged_turn(&mut vault, "d1", "A", WORDS);
    let read = owed(&mut vault).spans[0].source.clone();
    let _: RowKey = vault.owner(talk::POST, &talk::Post { origin: "d1".into(), side: "A".into(), text: "Jonas met Marguerite in Porto".into(), also: Vec::new() }, home());
    let refusal = refused(vault.owner_answer(verbs::OWED_DONE, &SpansNamed { spans: vec![read] }, home()));
    assert_eq!(refusal.word, words::SOURCE_MOVED, "{refusal:?}");
    vault.ticks(2);
    let again = owed(&mut vault).spans.into_iter().find(|s| s.source.key == turn.key).expect("listed");
    assert_eq!(again.state, OwedState::Owed, "owed again after the edit");
    let marked: SpansChanged = vault.owner(verbs::OWED_DONE, &SpansNamed { spans: vec![again.source] }, home());
    assert_eq!(marked.changed, 1);
}

/// The core's `memory.edit_document` changes a message's words and moves no version; nobody hears it. What was read
/// is known by what it SAID: after such an edit (the turn left alone) a mark at the version read is refused, and the
/// sweep's next stretch looks again at the read span and lists it owed again.
#[test]
fn an_edit_through_the_cores_edit_document_after_the_mark_makes_the_span_owed_again() {
    use pack_claim_extraction::forms::{OwedState, SpansChanged, SpansNamed};
    let mut vault = vault();
    let turn = tagged_turn(&mut vault, "f1", "A", WORDS);
    let read = owed(&mut vault).spans.into_iter().find(|s| s.source.key == turn.key).expect("listed").source;
    let marked: SpansChanged = vault.owner(verbs::OWED_DONE, &SpansNamed { spans: vec![read.clone()] }, home());
    assert_eq!(marked.changed, 1);
    let message = message_of(&mut vault, &turn.key);
    let edit = |vault: &mut Vault, insert: &str| edit_document(vault, &message, insert);
    edit(&mut vault, "Not so: ");
    assert_eq!(version_of(&mut vault, &turn.key), read.version, "the turn is left alone");
    // Any stretch of the sweep (here: another turn heard) looks again at the read span: owed again.
    let _: RowKey = vault.owner(talk::POST, &talk::Post { origin: "f2".into(), side: "A".into(), text: "Another turn".into(), also: Vec::new() }, home());
    vault.ticks(2);
    let again = owed(&mut vault).spans.into_iter().find(|s| s.source.key == turn.key).expect("listed");
    assert_eq!(again.state, OwedState::Owed, "owed again after an edit made after the mark");
    // A mark against what was read before an edit is refused: the message no longer says it.
    edit(&mut vault, "Still not: ");
    let refusal = refused(vault.owner_answer(verbs::OWED_DONE, &SpansNamed { spans: vec![again.source] }, home()));
    assert_eq!(refusal.word, words::SOURCE_MOVED, "{refusal:?}");
}

/// The core's `memory.edit_document` puts words at the front of a message's document (it moves no version, and
/// nobody hears it).
fn edit_document(vault: &mut Vault, message: &RowKey, insert: &str) {
    use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput};
    use core_pack_api::rows::memory::{EntityId, Source};
    let id = core_pack_api::base::fingerprint::Id::from_stored(&message.key).expect("an entity's key is its id");
    let edit = EditDocumentInput { entity: EntityId(id), offset: 0, remove: 0, insert: insert.into(), source: Source::UserStated, written_from: Vec::new() };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&edit).expect("plain data"), ..core_pack_api::ActInput::default() };
    proofs_host::done(vault.owner_frame(EDIT_DOCUMENT, frame, home()), &EDIT_DOCUMENT);
}

/// The closing reading's first MED line: an edit through the core's `memory.edit_document` AFTER the span was scored
/// and BEFORE it is marked. The mark is refused (the message no longer says what was scored); the sweep's next
/// stretch looks again at unread spans as well as read ones, scores the span again from what it says now, and a
/// mark at that reading stands: a reader of the owed list does not loop on a span it can never mark.
#[test]
fn an_edit_through_the_cores_edit_document_before_the_mark_is_scored_again_and_then_marked() {
    use pack_claim_extraction::forms::{OwedState, SpansChanged, SpansNamed};
    let mut vault = vault();
    let turn = tagged_turn(&mut vault, "h1", "A", WORDS);
    let scored = owed(&mut vault).spans.into_iter().find(|s| s.source.key == turn.key).expect("listed").source;
    let message = message_of(&mut vault, &turn.key);
    edit_document(&mut vault, &message, "Not so: ");
    let refusal = refused(vault.owner_answer(verbs::OWED_DONE, &SpansNamed { spans: vec![scored] }, home()));
    assert_eq!(refusal.word, words::SOURCE_MOVED, "{refusal:?}");
    // Any stretch of the sweep (here: another turn heard) looks again at the unread span and scores it again.
    let _: RowKey = vault.owner(talk::POST, &talk::Post { origin: "h2".into(), side: "A".into(), text: "Another turn".into(), also: Vec::new() }, home());
    vault.ticks(2);
    let again = owed(&mut vault).spans.into_iter().find(|s| s.source.key == turn.key).expect("listed");
    assert_eq!(again.state, OwedState::Owed, "still owed: never read");
    let marked: SpansChanged = vault.owner(verbs::OWED_DONE, &SpansNamed { spans: vec![again.source] }, home());
    assert_eq!(marked.changed, 1, "the span scored again from what it says now is marked");
}

/// A message erased is told by its key alone. Its turn's owed row went with it (the message was one of its sources);
/// the pack's own tie row, which names the turn only, finds the turn, and the turn is scored again from the message
/// left: owed again, and nothing of the erased message is left in the pack's rows.
#[test]
fn an_erase_of_one_message_of_a_turn_leaves_its_other_message_owed_and_nothing_of_the_erased_one() {
    use pack_claim_extraction::forms::{OwedRow, OwedState, TurnOf};
    use pack_claim_extraction::kinds;
    let mut vault = vault();
    let turn: RowKey = vault.owner(talk::POST, &talk::Post { origin: "g1".into(), side: "A".into(), text: WORDS.into(), also: Vec::new() }, home());
    vault.ticks(2);
    let erased = message_of(&mut vault, &turn);
    let also = vec![core_pack_api::base::hex::encode(&erased.key)];
    let _: RowKey = vault.owner(talk::POST, &talk::Post { origin: "g1".into(), side: "A".into(), text: "The courier flew to Oslo on Monday".into(), also }, home());
    vault.ticks(2);
    let rows = vault.stored_rows();
    vault.reopen();
    let body: core_pack_api::rows::memory::EntityBody = rows.iter().find(|(k, _)| k == &turn).and_then(|(_, row)| row.read()).expect("the turn");
    let named: Vec<&str> = body.fields["messages"].split(' ').collect();
    assert_eq!(named.len(), 2, "a turn of two messages");
    let kept = RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, core_pack_api::base::hex::decode_vec_any_case(named[0]).expect("hex"));
    assert_ne!(kept, erased);
    assert_eq!(rows.iter().filter(|(k, _)| k.table == kinds::TURN_OF).count(), 2, "each message is tied to its turn");
    vault.erase(&erased, home());
    vault.ticks(2);
    let rows = vault.stored_rows();
    vault.reopen();
    let stored: Vec<OwedRow> = rows.iter().filter(|(k, _)| k.table == kinds::OWED).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    let [scored] = stored.as_slice() else { panic!("one owed row, the turn's, scored again: {stored:?}") };
    assert_eq!(scored.source.key, turn);
    assert_eq!(scored.scored_from.iter().map(|s| s.key.clone()).collect::<Vec<_>>(), vec![kept.clone()], "scored from the message left alone");
    let ties: Vec<TurnOf> = rows.iter().filter(|(k, _)| k.table == kinds::TURN_OF).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    assert_eq!(ties, vec![TurnOf { turn: turn.clone() }], "the erased message's tie went; the kept one's stands");
    assert!(rows.iter().filter(|(k, _)| k.table == kinds::OWED || k.table == kinds::TURN_OF).all(|(_, row)| !row.body.windows(erased.key.len()).any(|w| w == erased.key.as_slice())), "no row of the pack holds the erased message's key");
    let listed = owed(&mut vault).spans.into_iter().find(|s| s.source.key == turn).expect("listed");
    assert_eq!(listed.state, OwedState::Owed);
}

/// The closing reading's LOW line on owed.rs:221: when the only message of a turn is erased, the turn is scored again
/// from no text. No owed row of it is written: a row of score 0 and no text would be owed at the default floor.
#[test]
fn an_erase_of_the_only_message_of_a_turn_leaves_no_owed_row_of_it() {
    let mut vault = vault();
    let turn: RowKey = vault.owner(talk::POST, &talk::Post { origin: "k1".into(), side: "A".into(), text: WORDS.into(), also: Vec::new() }, home());
    vault.ticks(2);
    assert!(owed(&mut vault).spans.iter().any(|s| s.source.key == turn), "listed before the erase");
    let message = message_of(&mut vault, &turn);
    vault.erase(&message, home());
    vault.ticks(2);
    assert!(owed(&mut vault).spans.iter().all(|s| s.source.key != turn), "no span of a turn with no text left");
}

/// Group A of the second mend (a turn's list is its writer's): a turn at home whose list names a message of a turn
/// in a room gives nothing, and says so, before any text or tag is read; the sweep lists no span of it.
#[test]
fn a_turn_whose_list_names_a_message_of_another_turn_gives_nothing_and_says_so() {
    let mut vault = vault();
    let other = tagged_turn_at(&mut vault, "o1", "A", WORDS, room());
    let rows = vault.stored_rows();
    vault.reopen();
    let read = |key: &RowKey| rows.iter().find(|(k, _)| k == key).and_then(|(_, row)| row.read::<core_pack_api::rows::memory::EntityBody>()).expect("stored");
    let their_message = read(&other.key).fields["messages"].clone();
    let post = talk::Post { origin: "x1".into(), side: "A".into(), text: "Nothing to read here".into(), also: vec![their_message] };
    let turn: RowKey = vault.owner(talk::POST, &post, home());
    vault.ticks(2);
    let version = vault.stored_rows().into_iter().find(|(key, _)| key == &turn).map(|(_, row)| row.version()).expect("the turn is stored");
    vault.reopen();
    let found = candidates(&mut vault, vec![SourceAt { key: turn.clone(), version }]);
    assert!(found.candidates.is_empty(), "{found:?}");
    assert_eq!(found.unread.iter().map(|u| u.why).collect::<Vec<_>>(), vec![UnreadWhy::NotOfTheTurn], "{found:?}");
    let listed: pack_claim_extraction::forms::OwedPage = vault.owner(verbs::OWED_PAGE, &pack_claim_extraction::forms::OwedPageAsked { state: None, after: None, limit: 0 }, home());
    assert!(listed.spans.iter().all(|s| s.source.key != turn), "no span of that turn is owed: {listed:?}");
}

/// Who spoke is read from proof, never from `side`: a turn a connector writes (a machine acting as itself) under
/// the person's side gives no candidate as the person's own words.
#[test]
fn a_turn_a_connector_writes_under_the_persons_side_gives_no_candidate_as_the_persons_own_words() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let mut second = vault.pair_a_second_machine();
    let machine = second.this_machine();
    vault.give(machine, None, &[talk::POST], core_grant::Reach::At(home()));
    vault.exchange_with(&mut second);
    let answer = second.as_this_machine(talk::POST, &talk::Post { origin: "m1".into(), side: "A".into(), text: WORDS.into(), also: Vec::new() }, home());
    let (output, _) = proofs_host::done(answer, &talk::POST);
    let turn: RowKey = postcard::from_bytes(&output).expect("the turn's key");
    vault.exchange_with(&mut second);
    let version = vault.stored_rows().into_iter().find(|(key, _)| key == &turn).map(|(_, row)| row.version()).expect("the turn arrived");
    vault.reopen();
    let sources = vec![SourceAt { key: turn, version }];
    let found = candidates(&mut vault, sources.clone());
    let speakers: Vec<Speaker> = found.candidates.iter().map(|c| c.speaker).collect();
    assert_eq!(
        speakers,
        vec![Speaker::Unknown],
        "read, and not as the person's: {found:?}"
    );
    let people = Value::List(vec![Value::Text("person".into())]);
    let answer = vault.set_signed(None, keys::SPEAKERS, people);
    vault.done_or_confirmed(answer, &Name::new("setting.set"));
    let found = candidates(&mut vault, sources);
    assert!(found.candidates.is_empty(), "{found:?}");
    let why: Vec<UnreadWhy> = found.unread.iter().map(|u| u.why).collect();
    assert_eq!(
        why,
        vec![UnreadWhy::SpeakerNotAdmitted],
        "where people alone are admitted"
    );
}

/// The guide's mistake 15: the forms of `tag.read` as this pack spells them are byte for byte the landed pack's,
/// a request one way and an answer with every field filled the other way.
#[test]
fn the_forms_of_tag_read_are_byte_for_byte_the_landed_tagging_packs() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::scope::Moment;
    use pack_claim_extraction::tag_forms as mine;
    use pack_tagging::forms as theirs;
    let key = |s: &str| RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, Id::of(Purpose::new("extract.test"), &[s.as_bytes()]));
    let id = |s: &str| Id::of(Purpose::new("extract.test"), &[s.as_bytes()]);
    let asked = mine::ReadArgs { turns: vec![key("t")] };
    assert_eq!(postcard::to_allocvec(&asked).unwrap(), postcard::to_allocvec(&theirs::ReadArgs { turns: vec![key("t")] }).unwrap());
    let vad = || theirs::Vad { valence: -0.5, arousal: 0.25, dominance: 0.75 };
    let answer = theirs::ReadOutput {
        turns: vec![theirs::TurnObserved {
            turn: key("t"),
            state: theirs::Freshness::Stale,
            observation: theirs::Observation {
                envelope: theirs::Envelope { input_hash: id("i"), text_hash: Some(id("x")), reading: theirs::Reading::Second, made_by: theirs::MadeBy::Held, model: "m".into(), stack: Some("s".into()), labels_hash: id("l") },
                mentions: vec![theirs::Mention { message: 1, start: 2, end: 3, label: "person".into(), confidence: 0.5, antecedent: Some(theirs::Antecedent { mention: 0, confidence: Some(0.25) }) }],
                relations: Some(vec![theirs::Relation { head: 0, tail: 1, label: "met".into(), confidence: 0.125 }]),
                mood: theirs::Mood { whole: Some(vad()), carried: true, parts: vec![theirs::MoodPart { message: 0, start: 1, end_message: 2, end: 3, vad: vad() }] },
                context_links: vec![theirs::ContextLink { mention: 0, turn: key("u"), message: 1, start: 2, end: 3, confidence: 0.5 }],
                speaker_links: vec![theirs::SpeakerLink { mention: 0, target: theirs::SpeakerTarget::Addressee, confidence: 0.5 }],
                observed_at: Moment(7),
                messages: vec![key("m")],
            },
        }],
        labels: [("person".to_string(), "person".to_string())].into_iter().collect(),
        relations: [("met".to_string(), "met".to_string())].into_iter().collect(),
    };
    let bytes = postcard::to_allocvec(&answer).unwrap();
    let read: mine::ReadOutput = postcard::from_bytes(&bytes).expect("their answer reads as this pack's form");
    assert_eq!(postcard::to_allocvec(&read).unwrap(), bytes, "and writes the same bytes again");
}

/// Old `relation_extraction.rs`: a relation's head names a listed entity. Here the head's link in the landed
/// `entity-resolution` (`resolve.read`): once the Owner settles the mention as someone new, the candidate's subject
/// is that entity, not the head's words.
#[test]
fn a_head_whose_link_knows_an_entity_names_that_entity_as_the_candidates_subject() {
    use pack_entity_resolution::forms::{Binding, Choice, MentionAt, SettleArgs, SettleOutput};
    let mut vault = vault_of(true);
    let turn = tagged_turn(&mut vault, "t1", "A", WORDS);
    vault.ticks(4);
    let settled: SettleOutput = vault.owner(Name::new("resolve.settle"), &SettleArgs { mention: MentionAt { turn: turn.key.clone(), message: 0, start: 0, end: 10 }, choice: Choice::SomeoneNew }, home());
    let Binding::Known(entity) = settled.binding else { panic!("the mention is known: {settled:?}") };
    let found = candidates(&mut vault, vec![turn]);
    let [one] = found.candidates.as_slice() else { panic!("one candidate: {found:?}") };
    assert_eq!(one.subject, Subject::Entity { entity: RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, entity.0) });
    assert_eq!((one.predicate.as_str(), one.value.as_str()), ("met", "Jonas"));
}

/// The guide's mistake 15 for `resolve.read`: a request one way and an answer with every field filled the other way.
#[test]
fn the_forms_of_resolve_read_are_byte_for_byte_the_landed_entity_resolution_packs() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::memory::EntityId;
    use core_pack_api::rows::scope::Moment;
    use pack_claim_extraction::resolve_forms as mine;
    use pack_entity_resolution::forms as theirs;
    let id = |s: &str| Id::of(Purpose::new("extract.test"), &[s.as_bytes()]);
    let key = |s: &str| RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, id(s));
    assert_eq!(postcard::to_allocvec(&mine::ReadArgs::Turns(vec![key("t")])).unwrap(), postcard::to_allocvec(&theirs::ReadArgs::Turns(vec![key("t")])).unwrap());
    let answer = theirs::ReadOutput {
        links: vec![theirs::Link {
            mention: theirs::MentionAt { turn: key("t"), message: 1, start: 2, end: 3 },
            observation: key("o"),
            binding: theirs::Binding::Candidates(vec![EntityId(id("e"))]),
            rung: theirs::Rung::Speaker,
            confidence: 0.5,
            state: theirs::LinkState::Unsure,
            before: Some(theirs::Earlier { binding: theirs::Binding::Provisional(id("p")), rung: theirs::Rung::Minted, confidence: 0.25, state: theirs::LinkState::Settled }),
            at: Moment(5),
        }],
    };
    let bytes = postcard::to_allocvec(&answer).unwrap();
    let read: mine::ReadOutput = postcard::from_bytes(&bytes).expect("their answer reads as this pack's form");
    assert_eq!(postcard::to_allocvec(&read).unwrap(), bytes);
}

//! One rooted vault with the real keeper (`talk`), tagger, extraction, Dreamer and model-routing, and ONE stand-in:
//! `wire`, a filler of `model.slot` that keeps the text of every request it is handed and answers by a script. No
//! host, no file reader, no network and no live model; every word is made up.

use core_gate::core_body::part_a::memory::{
    READ_DOCUMENT, READ_ROW, SEARCH, SearchHit, SearchQuery, SeenRow,
};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value as Setting};
use core_pack_api::rows::conversation::{ConversationId, MessageBody};
use core_pack_api::rows::memory::{EntityId, RecordBody, TABLE_ENTITY};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, Row, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use pack_claim_extraction::forms::{CandidatesAsked, CandidatesFound};
use pack_claim_extraction::forms::{OwedPage, OwedPageAsked, OwedSeen, OwedState, SourceAt};
use pack_claim_extraction::forms::{SpansChanged, SpansNamed};
use pack_dreamer::forms::{PassAsked, PassDone};
use pack_dreamer::{model, model_switch};
use pack_model_routing::forms::{
    CacheWindows, CallKind, Finish, Locality, Model, ModelHere, Offer, PaidBy, Part, Prices,
    Provider, RowsChanged, Season, SlotAnswer, SlotDescribed, SlotRequest, Terminal,
};
use pack_model_routing::{port, verbs as routing};
use pack_tagging::forms::{ReadArgs, ReadOutput, TurnObserved};
use pack_talk::session::{ImportedMessage, IngestSession, Ingested, PartPin};
use proofs_host::{Build, Vault, decode, done};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const WIRE: Name = Name::new("wire");
const SENT: Name = Name::new("wire.sent");
const ROWS: Name = Name::new("wire.request_rows");
const DESCRIBE: Name = Name::new("wire.describe");
const SERVE: Name = Name::new("wire.serve");
const UNREADABLE: Name = Name::new("wire.unreadable");
/// What the Dreamer's model finds: the object the pass asks for as JSON, but for the names the request gives, which
/// the filler reads from the request as a model would: a subject stands here by its label, and a piece of evidence by
/// its kind and its quote (or by a name of the script's own). Text that is no JSON is answered as it is.
pub const SCRIPT: Name = Name::new("wire.script");
const CHAT: &str = "wire-chat";
const TAGGER: &str = "wire-tagger";

pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("dreamer.session"), &[b"home"]))
}

struct Wire(Declaration);

fn wire() -> Declaration {
    use pack_model_routing::forms::names;
    let mut d = Declaration::new(WIRE, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(SENT, SENT, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: ROWS,
        guarded: false,
    }];
    let describe = VerbDecl::read(DESCRIBE, names::NOTHING, names::SLOT_DESCRIBED);
    let (request, answer) = (names::SLOT_REQUEST, names::SLOT_ANSWER);
    let undo = Undo::Unstated;
    let serve = VerbDecl::write(SERVE, request, answer, REVERSIBLE_WORK, undo, &[ROWS]);
    let mut serve = serve.filling(port::SLOT, port::SERVE);
    serve.answer_not_kept = true;
    d.verbs = vec![describe.filling(port::SLOT, port::DESCRIBE), serve];
    d.ports_filled = vec![port::SLOT];
    d.grant_asked.powers = [DESCRIBE, SERVE].into_iter().collect();
    let empty = Setting::Text(String::new());
    let rule = CompareRule::NotComparable;
    d.keys = vec![KeyDecl::new(SCRIPT, empty.clone(), empty, rule)];
    d.words.error_words = vec![UNREADABLE];
    d
}

impl CompiledBody for Wire {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(UNREADABLE, "the request does not read as the port's form");
        let args = postcard::from_bytes::<ActInput>(input)
            .map_err(|_| bad())?
            .args;
        if *name == DESCRIBE {
            let here = |model: &str, kind| ModelHere {
                model: model.to_string(),
                ready: true,
                kinds: vec![kind],
            };
            let described = SlotDescribed {
                models: vec![here(CHAT, CallKind::Generate), here(TAGGER, CallKind::Tag)],
                serve_keeps_no_answer: true,
            };
            let output = postcard::to_allocvec(&described).expect("plain data");
            return Ok(Answer {
                output,
                ..Answer::default()
            });
        }
        let request = postcard::from_bytes::<SlotRequest>(&args).map_err(|_| bad())?;
        let last = request.messages.last().and_then(|each| each.parts.first());
        let Some(Part::Text { text: asked, .. }) = last else {
            return Err(bad());
        };
        let script = cx.settings.get(&SCRIPT).and_then(Setting::as_text);
        let reply = SlotAnswer::Served {
            parts: vec![Part::Text {
                text: answer(request.kind, asked, script.unwrap_or_default()),
                signature: None,
            }],
            terminal: Terminal {
                finish: Finish::Stop,
                usage: None,
                model_answered: None,
                partial: None,
            },
        };
        let key = [&cx.at.0.to_be_bytes()[..], &cx.act.to_stored()].concat();
        let key = RowKey::new(SENT, key);
        let batch = Batch::new().put(Draft::of(key, SENT, cx.place, asked));
        Ok(Answer {
            output: postcard::to_allocvec(&reply).expect("plain data"),
            batch,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn items<'a>(value: &'a Value, field: &str) -> impl Iterator<Item = &'a Value> {
    value[field].as_array().into_iter().flatten()
}

/// The parts a pass was shown, in their order.
pub fn parts_of(request: &Value) -> impl Iterator<Item = &Value> {
    let messages = items(request, "turns").flat_map(|turn| items(turn, "messages"));
    messages.flat_map(|message| items(message, "parts"))
}

fn answer(kind: CallKind, asked: &str, script: &str) -> String {
    let Ok(request) = serde_json::from_str::<Value>(asked) else {
        return "one ordinary line".to_string();
    };
    match kind {
        CallKind::Tag => marked(&request),
        _ if request["sources"].is_array() => read_as_candidates(&request),
        _ => found(&request, script),
    }
}

/// The tagger: every `Mira` in the turn is a person.
fn marked(request: &Value) -> String {
    let mut spans = Vec::new();
    for (nth, message) in items(request, "messages").enumerate() {
        let text = message["text"].as_str().unwrap_or_default();
        for (start, name) in text.match_indices("Mira") {
            let end = start + name.len();
            spans.push(json!({
                "message": nth,
                "start": start,
                "end": end,
                "label": "person",
                "confidence": 0.9,
            }));
        }
    }
    json!({ "spans": spans }).to_string()
}

/// Extraction's model: one candidate about Mira from every source that names her, quoting it whole.
fn read_as_candidates(request: &Value) -> String {
    let named = |source: &&Value| source["text"].as_str().unwrap().contains("Mira");
    let sources: Vec<&Value> = items(request, "sources").filter(named).collect();
    let refs: Vec<&Value> = sources.iter().map(|source| &source["ref"]).collect();
    let person = json!({"id": "new:P1", "name": "Mira", "evidence_turn_refs": refs});
    let candidate = |source: &&Value| {
        json!({"subject": "new:P1", "predicate": "noted", "value": source["kind"], "confidence": 0.5,
            "evidence_refs": [{"source": source["ref"], "quote": source["text"]}]})
    };
    let candidates: Vec<Value> = sources.iter().map(candidate).collect();
    json!({"candidates": candidates, "persons": [person]}).to_string()
}

/// The Dreamer's model: the script, with the names this request gives. What it finds in no part of this request (a
/// page of a longer pass) it does not say.
fn found(request: &Value, script: &str) -> String {
    let Ok(mut answer) = serde_json::from_str::<Value>(script) else {
        return script.to_string();
    };
    let findings = answer["findings"]
        .as_array_mut()
        .expect("the script's findings");
    findings.retain_mut(|finding| {
        let mut subjects = items(request, "subjects");
        let subject = subjects.find(|subject| subject["text"] == finding["about"]);
        finding["about"] = subject.map_or(Value::Null, |subject| subject["ref"].clone());
        let evidence = finding["evidence"].as_array_mut().expect("its evidence");
        evidence.iter_mut().all(|cited| {
            if cited["from"].is_string() {
                return true;
            }
            let quote = cited["quote"].as_str().expect("a quote");
            let holds = |part: &&Value| {
                let text = part["text"].as_str().unwrap_or_default();
                part["kind"] == cited["kind"] && text.contains(quote)
            };
            let named = parts_of(request)
                .find(holds)
                .map(|part| part["ref"].clone());
            cited["from"] = named.clone().unwrap_or_default();
            named.is_some()
        })
    });
    answer.to_string()
}

/// One message of a source, as an adapter hands it over: what was said is its text parts and nothing else.
pub fn message(native: &str, role: &str, parts: Value) -> Value {
    let text = |part: &Value| part["kind"] == "text";
    let said = parts.as_array().unwrap().iter().filter(|part| text(part));
    let said: Vec<&str> = said.map(|part| part["text"].as_str().unwrap()).collect();
    json!({"messageId": native, "platformSource": "local", "conversationId": "one", "role": role,
        "speakerId": format!("stated-{role}"), "occurredAt": 1_700_000_000_000_u64, "content": said.concat(),
        "parts": parts})
}

pub fn session(native: &str, messages: Vec<Value>) -> IngestSession {
    IngestSession {
        source: "local:made-up".into(),
        native_session: native.into(),
        raw: json!(messages).to_string().into_bytes(),
        messages,
        ..IngestSession::default()
    }
}

/// The rows as they are stored, read as a body reads its view.
pub struct Stored(BTreeMap<RowKey, Row>);

impl View for Stored {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key).cloned()
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let under = |key: &&RowKey| key.table == *table && key.key.starts_with(prefix);
        let keys = self.0.keys().filter(under);
        keys.map(|key| (key.key.clone(), self.0[key].clone()))
            .collect()
    }

    fn seq(&self) -> u64 {
        0
    }
}

/// The one part a claim comes from, followed from the claim's own sources to the source's own words.
pub struct Followed {
    pub turn: RowKey,
    pub message: RowKey,
    pub record: RecordBody,
    pub pin: PartPin,
    /// The part as the source gave it, at the pin's place among the message's parts.
    pub part: Value,
}

impl Stored {
    pub fn written_from(&self, key: &RowKey) -> Vec<RowKey> {
        let lineage = core_memory::lineage::lineage_of(self, key).expect("a derived row");
        lineage.written_from.into_iter().collect()
    }

    /// What the keeper keeps beside a message.
    pub fn kept(&self, message: &RowKey) -> (MessageBody, ImportedMessage) {
        let row = self.get(message).expect("the message stands");
        let body: MessageBody = row.read_in_form().expect("a message's form");
        let kept = postcard::from_bytes(&body.kept).expect("an imported message");
        (body, kept)
    }

    /// Follows a claim that comes from one part: its sources are that part's turn, its message and the keeper's
    /// record of it, and no other row.
    pub fn follow(&self, claim: &RowKey) -> Followed {
        let sources = self.written_from(claim);
        let of = |kind: &str| {
            let of_kind = |key: &&RowKey| self.get(key).unwrap().kind.as_str() == kind;
            sources.iter().find(of_kind).expect(kind).clone()
        };
        let record = of("memory.conversation.part");
        let (turn, message) = (of("memory.turn"), of("memory.message"));
        assert_eq!(sources.len(), 3, "{sources:?}");
        let record: RecordBody = self.get(&record).unwrap().read().expect("a record");
        let pin: PartPin = serde_json::from_str(&record.fields["pin"]).expect("the keeper's pin");
        assert_eq!((&pin.turn, &pin.message), (&turn, &message));
        let (_, kept) = self.kept(&message);
        let part = kept.message["parts"][pin.part as usize].clone();
        assert_eq!(json!(kept.pins[pin.part as usize]), json!(pin));
        Followed {
            turn,
            message,
            record,
            pin,
            part,
        }
    }
}

pub struct Bed {
    pub vault: Vault,
    /// The person the findings are about: an entity of the vault that stood before the import.
    pub mira: RowKey,
}

impl Bed {
    pub fn new() -> Bed {
        // The keeper's pack is named `talk`: beside it the tagger is built without the two older kinds of that name.
        let tagging = pack_tagging::declaration_beside_keeper();
        let build = Build::default()
            .with_pack(pack_talk::declaration(), pack_talk::body())
            .with_pack(
                pack_model_routing::declaration(),
                pack_model_routing::body(),
            )
            .with_pack(wire(), Wire(wire()))
            .with_pack(tagging.clone(), pack_tagging::body_beside_keeper())
            .with_pack(
                pack_claim_extraction::declaration(),
                pack_claim_extraction::body(),
            )
            .with_pack(pack_dreamer::declaration(), pack_dreamer::body());
        let mut vault = Vault::open(build);
        for declaration in [
            pack_talk::declaration(),
            pack_model_routing::declaration(),
            wire(),
            tagging,
            pack_claim_extraction::declaration(),
            pack_dreamer::declaration(),
        ] {
            let installed = vault.install(&declaration);
            assert!(installed.refused.is_empty(), "{:?}", installed.refused);
        }
        vault.never_ask_for_reversible_work();
        for place in [home(), core_vault::log::log_place()] {
            catalogue_at(&mut vault, place);
        }
        let person = vault.let_in("Mira", None).person;
        let mira = RowKey::by_id(TABLE_ENTITY, person.0);
        Bed { vault, mira }
    }

    /// The Owner's call of a verb that reads its place from its input.
    fn at<T: Serialize, O: DeserializeOwned>(&mut self, place: Place, verb: Name, args: &T) -> O {
        let frame = ActInput {
            place: Some(place),
            args: postcard::to_allocvec(args).expect("plain data"),
            ..ActInput::default()
        };
        let answer = self.vault.owner_frame(verb.clone(), frame, place);
        decode(&done(answer, &verb).0)
    }

    /// The Owner's ingest: the turn and the message of each message handed over, by their keys.
    pub fn ingest(&mut self, session: &IngestSession) -> Vec<(RowKey, RowKey)> {
        self.ingest_at(home(), session)
    }

    pub fn ingest_at(&mut self, at: Place, session: &IngestSession) -> Vec<(RowKey, RowKey)> {
        let ingested: Ingested = self.at(at, pack_talk::verbs::SESSION_INGEST, session);
        let conversation = ConversationId(ingested.conversation);
        let messages = ingested.associations.iter();
        messages.map(|message| message.keys(conversation)).collect()
    }

    /// Ticks until nothing is owed: every change is heard, and every armed turn tagged.
    pub fn settle(&mut self) {
        self.vault.ticks(40);
        assert!(!self.vault.host().gate().owes_work(), "nothing is owed");
    }

    pub fn set(&mut self, key: Name, value: Setting) {
        let answer = self.vault.set(None, key, value);
        self.vault
            .done_or_confirmed(answer, &Name::new("setting.set"));
    }

    /// What the Dreamer's model finds from now on.
    pub fn script(&mut self, script: &Value) {
        self.set(SCRIPT, Setting::Text(script.to_string()));
    }

    /// `tag.read` at home: what the tagger observed in these turns, and whether it is current.
    pub fn marks(&mut self, turns: &[&RowKey]) -> Vec<TurnObserved> {
        let turns = turns.iter().copied().cloned().collect();
        let verb = pack_tagging::verbs::READ;
        let read: ReadOutput = self.at(home(), verb, &ReadArgs { turns });
        read.turns
    }

    /// Extraction's candidates from these turns as they stand.
    pub fn candidates(&mut self, turns: &[&RowKey]) -> CandidatesFound {
        let mut sources = Vec::new();
        for turn in turns {
            let version = self.read(turn).expect("the turn reads").version();
            let key = (*turn).clone();
            sources.push(SourceAt { key, version });
        }
        let verb = pack_claim_extraction::verbs::CANDIDATES;
        self.vault.owner(verb, &CandidatesAsked { sources }, home())
    }

    /// The rows a search for `words` finds, by their keys.
    pub fn search(&mut self, words: &str) -> Vec<RowKey> {
        let query = SearchQuery {
            words: Some(words.into()),
            vector: None,
            tables: Vec::new(),
            limit: 0,
            inside: Vec::new(),
        };
        let hits: Vec<SearchHit> = self.vault.owner(SEARCH, &query, home());
        hits.into_iter().map(|hit| hit.key).collect()
    }

    /// The Owner's pass over these rows, about Mira.
    pub fn pass(&mut self, rows: &[&RowKey]) -> PassDone {
        let answer = self.asks_pass(rows);
        decode(&done(answer, &pack_dreamer::verbs::PASS).0)
    }

    pub fn asks_pass(&mut self, rows: &[&RowKey]) -> CallAnswer {
        let rows = rows.iter().copied().chain([&self.mira]);
        let rows = rows.cloned().collect();
        let verb = pack_dreamer::verbs::PASS;
        self.vault.owner_answer(verb, &PassAsked { rows }, home())
    }

    /// The claims the vault holds that a pass wrote, by their keys.
    pub fn findings(&mut self) -> Vec<RowKey> {
        let rows = self.vault.stored_rows().into_iter();
        let found = rows.filter(|(_, row)| row.kind == pack_dreamer::kinds::FINDING);
        let found = found.map(|(key, _)| key).collect();
        self.vault.reopen();
        found
    }

    /// A row by its key, as the Owner is given it through the Gate.
    pub fn read(&mut self, key: &RowKey) -> Option<Row> {
        let seen: Option<SeenRow> = self.vault.owner(READ_ROW, key, home());
        seen.map(|seen| seen.row)
    }

    /// The lines of a note, as the Owner reads them.
    pub fn lines(&mut self, note: EntityId) -> String {
        let lines: Option<String> = self.vault.owner(READ_DOCUMENT, &note, home());
        lines.expect("the note reads")
    }

    pub fn stored(&mut self) -> Stored {
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        Stored(rows.into_iter().collect())
    }

    /// The requests the model was handed whose JSON has this field, in the order they went out.
    pub fn sent(&mut self, field: &str) -> Vec<Value> {
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        let sent = rows.into_iter().filter(|(key, _)| key.table == SENT);
        let sent = sent.map(|(_, row)| row.read::<String>().expect("a request's text"));
        let read = sent.filter_map(|text| serde_json::from_str::<Value>(&text).ok());
        read.filter(|request| !request[field].is_null()).collect()
    }

    /// The turns extraction's sweep lists as owed.
    pub fn owed(&mut self) -> Vec<OwedSeen> {
        let asked = OwedPageAsked {
            state: Some(OwedState::Owed),
            after: None,
            limit: 100,
        };
        let verb = pack_claim_extraction::verbs::OWED_PAGE;
        let page: OwedPage = self.vault.owner(verb, &asked, home());
        page.spans
    }

    /// Marks what was read as read, by the rows the sweep listed.
    pub fn read_marks(&mut self, owed: &[OwedSeen]) -> SpansChanged {
        let spans = owed.iter().map(|seen| SourceAt {
            key: seen.row.clone(),
            version: seen.source.version,
        });
        let named = SpansNamed {
            spans: spans.collect(),
        };
        let verb = pack_claim_extraction::verbs::OWED_DONE;
        self.vault.owner(verb, &named, home())
    }
}

/// The catalogue at `place`: this filler as the owner's own server, the Dreamer's model and a tagger with one free
/// offer each, and the roles the three packs ask by.
fn catalogue_at(vault: &mut Vault, place: Place) {
    fn put(vault: &mut Vault, place: Place, verb: Name, row: &impl Serialize) {
        let changed: RowsChanged = vault.owner(verb, row, place);
        assert_eq!(changed.put, 1);
    }
    let codecs = [
        (CallKind::Generate, "openai.chat"),
        (CallKind::Tag, "stand-in.tag"),
    ];
    let provider = Provider {
        name: "wire".into(),
        filler: WIRE,
        locality: Locality::OwnServer,
        host: Some("model.home.arpa".into()),
        base_path: "/v1".into(),
        login: None,
        codecs: codecs.map(|(kind, name)| (kind, name.to_string())).into(),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    put(vault, place, routing::PROVIDER_PUT, &provider);
    let position = model_switch::FIRST;
    let first = model::row(&position).expect("the first position has its row");
    let chat = format!("family/{}", first.model);
    let served = [
        (chat.as_str(), CHAT, CallKind::Generate),
        ("stand-in/tagger", TAGGER, CallKind::Tag),
    ];
    for (id, wire_model, kind) in served {
        let model = Model {
            id: id.into(),
            kinds: vec![kind],
            takes_images: false,
            takes_audio: false,
            context_tokens: 1_000_000,
            max_output_tokens: 100_000,
            prices: Prices::default(),
            descriptions: ["a stand-in", "", "", ""].map(String::from),
            scores: Vec::new(),
            retires_at: None,
            abilities: Vec::new(),
        };
        put(vault, place, routing::MODEL_PUT, &model);
        let offer = Offer {
            name: format!("offer-{wire_model}"),
            model: id.into(),
            provider: "wire".into(),
            wire_model: wire_model.into(),
            kinds: vec![kind],
            paid: PaidBy::Free,
        };
        put(vault, place, routing::OFFER_PUT, &offer);
    }
    let bound = [
        (position.as_str(), CHAT),
        ("extraction", CHAT),
        ("extraction_encoder", TAGGER),
    ];
    let bound = bound.map(|(role, model)| (role.to_string(), vec![format!("offer-{model}")]));
    let season = Season {
        name: "latest".into(),
        roles: bound.into(),
        replaced: None,
    };
    put(vault, place, routing::SEASON_PUT, &season);
    let _: RowsChanged = vault.owner(routing::HERE_REPORT, &(), place);
}

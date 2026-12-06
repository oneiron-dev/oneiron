//! The set-up of the door tests: a small pack that fills the hub's port `model.slot` for speaking, hearing and
//! answering with an offer that is not paid, a stand-in for the pack `talk` (named as one), and a rooted vault
//! with the hub, that filler, the stand-in and this pack, each installed with the core's verb and one tick, and a
//! catalogue put by the Owner through the hub's own verbs.
//!
//! The filler answers as a speech provider's wire does in the hub's forms: a speech call with ONE audio part, a
//! RIFF/WAVE clip (mono, 16 bits a sample) in standard base64; a hearing call with one text part; a reply with
//! one text part. It keeps one row for each request it was handed: the kind of call, the voice named, and the
//! count of bytes of text or sound. No word and no sound.

use base64::Engine;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_model_routing::forms::names as form;
use pack_model_routing::forms::{CacheWindows, CallKind, Failure, FailureClass, Finish, Locality, Model, ModelHere, Offer, PaidBy, Part, Prices, Provider, RowsChanged, Season, SlotAnswer, SlotDescribed, SlotRequest, Terminal};
use pack_model_routing::{port, verbs as hub};
use pack_voice::called::{TurnEnd, TurnPost, TurnPosted, VoiceGiven};
use proofs_host::{Build, Vault};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const FILLER: &str = "speech-filler";
pub const OFFER: &str = "offer-speech-filler";
const WIRE_MODEL: &str = "speech-filler-model";
pub const SAMPLE_RATE: u32 = 16_000;

/// What the filler hears in every utterance, and what it answers to every reply: words no other row of a test holds.
pub const HEARD_WORDS: &str = "what-was-heard-3b7e is the question";
pub const REPLY_WORDS: &str = "The first answer-4c1d sentence is here. The second answer-9a2f sentence follows it.";

fn name(last: &str) -> Name {
    Name::parse(&format!("{FILLER}.{last}")).expect("a name under the filler's own")
}

/// The table of the filler's rows: one for each request it was handed.
pub fn table_asked() -> Name {
    name("asked")
}

/// One request the filler was handed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    pub kind: CallKind,
    /// The filler's own name for the model of the offer asked: it tells the offer.
    pub model: String,
    pub voice: Option<String>,
    /// The bytes of text (a speech call, a reply) or of sound (a hearing call) the request carried.
    pub bytes: u64,
}

/// The sound the filler makes of `text`: one sample for each byte of it, both bytes of the sample that byte, so
/// that two texts never sound alike and a test can make the same sound again.
pub fn sound_of(text: &str) -> Vec<u8> {
    text.bytes().flat_map(|byte| [byte, byte]).collect()
}

/// The clip the filler answers a speech call of `text` with, as its audio part carries it (standard base64).
pub fn clip_of(text: &str) -> String {
    let wav = pack_voice::pcm::pcm16_wav(SAMPLE_RATE, 1, &sound_of(text)).expect("a short clip");
    base64::engine::general_purpose::STANDARD.encode(wav)
}

/// A STAND-IN FOR THE PACK `talk`, named as one. `talk` has published no names (`NAMES-GAP[talk]`): the form of
/// `talk.turn.post` is this pack's reading of section 2 of its brief (`pack_voice::called::TurnPost`). The stand-in
/// keeps one row a turn, keyed by the turn's `once_for` (a turn posted twice under one key is one row), and
/// answers the turn's id. A door that runs against it proves what this pack sends, not what `talk` does with it.
pub const TALK_STAND_IN: &str = "talk";

pub fn table_turn() -> Name {
    Name::new("talk.turn")
}

/// One turn the stand-in keeps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnKept {
    pub thread: Option<Id>,
    pub text: String,
    pub complete: bool,
    pub once_for: Option<Id>,
}

pub struct TalkStandIn {
    declaration: Declaration,
}

pub fn talk_stand_in() -> (Declaration, TalkStandIn) {
    let (post, effect) = (Name::new("talk.turn.post"), Name::new("talk.rows"));
    let mut d = Declaration::new(Name::new(TALK_STAND_IN), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(table_turn(), table_turn(), Shape::Table)];
    d.effects = vec![EffectDecl { name: effect.clone(), guarded: false }];
    d.verbs = vec![VerbDecl::write(post, Name::new("talk.form.turn_post"), Name::new("talk.form.turn_posted"), REVERSIBLE_WORK, Undo::Unstated, &[effect])];
    d.words.error_words = vec![Name::new("talk.unreadable")];
    (d.clone(), TalkStandIn { declaration: d })
}

impl CompiledBody for TalkStandIn {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, called: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(Name::new("talk.unreadable"), format!("the input of {called} does not read as the stand-in's form"));
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        let post: TurnPost = postcard::from_bytes(&args).map_err(|_| unreadable())?;
        let turn = post.once_for.unwrap_or_else(|| Id::of(Purpose::new("talk.stand_in.turn"), &[cx.act.to_stored().as_slice()]));
        let key = RowKey::new(table_turn(), turn.to_stored().to_vec());
        let output = postcard::to_allocvec(&TurnPosted { turn }).expect("plain data");
        if view.get(&key).is_some() {
            return Ok(Answer { output, ..Answer::default() });
        }
        let kept = TurnKept { thread: post.thread, text: post.parts.concat(), complete: post.end == TurnEnd::Complete, once_for: post.once_for };
        let batch = Batch::new().expect(key.clone(), Expected::Absent).put(Draft::of(key, table_turn(), cx.place, &kept));
        Ok(Answer { output, batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The turns the stand-in for `talk` keeps, read from its stored rows after a close; the vault is opened again.
pub fn turns(vault: &mut Vault) -> Vec<TurnKept> {
    let turns = vault.rows_of::<TurnKept>(&table_turn());
    vault.reopen();
    turns
}

pub struct Filler {
    declaration: Declaration,
}

/// The filler. One that `asks_first` declares its entry as a one-way send: the Gate holds it for an ask every time
/// a member's call reaches it, and keeps its answer for the act that waited.
pub fn filler(asks_first: bool) -> (Declaration, Filler) {
    let (describe, serve, effect) = (name("describe"), name("serve"), name("request_rows"));
    let mut d = Declaration::new(Name::new(FILLER), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(table_asked(), table_asked(), Shape::Table)];
    d.effects = vec![EffectDecl { name: effect.clone(), guarded: false }];
    // The entry counts, so it is a write; its answer is the model's words or sound, so it is not kept.
    let (class, undo) = if asks_first { (OUTBOUND_SEND, Undo::OneWay) } else { (REVERSIBLE_WORK, Undo::Unstated) };
    let mut entry = VerbDecl::write(serve.clone(), form::SLOT_REQUEST, form::SLOT_ANSWER, class, undo, &[effect]).filling(port::SLOT, port::SERVE);
    entry.answer_not_kept = !asks_first;
    d.verbs = vec![VerbDecl::read(describe.clone(), form::NOTHING, form::SLOT_DESCRIBED).filling(port::SLOT, port::DESCRIBE), entry];
    d.ports_filled = vec![port::SLOT];
    d.grant_asked.powers = [describe, serve].into_iter().collect();
    d.words.error_words = vec![name("unreadable")];
    (d.clone(), Filler { declaration: d })
}

impl CompiledBody for Filler {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, called: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(name("unreadable"), format!("the request of {called} does not read as the port's form"));
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        if called == &name("describe") {
            let models = [WIRE_MODEL, WIRE_Q1, WIRE_P1, WIRE_Q2, WIRE_P_FAILS].map(|model| ModelHere { model: model.to_string(), ready: true, kinds: vec![CallKind::Speak, CallKind::Transcribe, CallKind::Generate] });
            let here = SlotDescribed { models: models.to_vec(), serve_keeps_no_answer: true };
            return Ok(Answer { output: postcard::to_allocvec(&here).expect("plain data"), ..Answer::default() });
        }
        let request: SlotRequest = postcard::from_bytes(&request).map_err(|_| unreadable())?;
        let texts: Vec<&str> = request.messages.iter().flat_map(|m| &m.parts).filter_map(|p| if let Part::Text { text, .. } = p { Some(text.as_str()) } else { None }).collect();
        let sound: usize = request.messages.iter().flat_map(|m| &m.parts).filter_map(|p| if let Part::Audio { data, .. } = p { Some(data.len()) } else { None }).sum();
        // The model of P that fails answers as a provider's server does when it errs: the walk fails over.
        if request.model == WIRE_P_FAILS {
            let failed = SlotAnswer::Failed(Failure { class: FailureClass::ServerError, retry_after_secs: None, resets_at: Vec::new(), spent: None, detail: "server error".to_string() });
            return Ok(Answer { output: postcard::to_allocvec(&failed).expect("plain data"), ..Answer::default() });
        }
        let (parts, bytes) = match request.kind {
            CallKind::Speak => (vec![Part::Audio { media_type: "audio/wav".to_string(), data: clip_of(&texts.concat()) }], texts.concat().len()),
            CallKind::Transcribe => (vec![Part::Text { text: HEARD_WORDS.to_string(), signature: None }], sound),
            CallKind::Generate => (vec![Part::Text { text: REPLY_WORDS.to_string(), signature: None }], texts.concat().len()),
            _ => return Err(unreadable()),
        };
        // One row a request, keyed by the place and the count of the rows before it at that place.
        let table = table_asked();
        let place = postcard::to_allocvec(&cx.place).expect("plain data");
        let count = (0_u64..).find(|n| view.get(&RowKey::new(table.clone(), [place.clone(), n.to_be_bytes().to_vec()].concat())).is_none()).expect("a free key");
        let key = RowKey::new(table.clone(), [place, count.to_be_bytes().to_vec()].concat());
        let asked = Asked { kind: request.kind, model: request.model.clone(), voice: request.voice.clone(), bytes: bytes as u64 };
        let batch = Batch::new().expect(key.clone(), Expected::Absent).put(Draft::of(key, table, cx.place, &asked));
        let served = SlotAnswer::Served { parts, terminal: Terminal { finish: Finish::Stop, usage: None, model_answered: None, partial: None } };
        Ok(Answer { output: postcard::to_allocvec(&served).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The place the tests call at: one whole world.
pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("voice.tests"), &[b"home"]))
}

/// A rooted vault with the hub, the filler and this pack, and the catalogue at `home()`: one provider, model and
/// offer (not paid), bound for the three roles this pack's calls bind by.
pub fn vault() -> Vault {
    vault_with(false)
}

/// The same vault, with a filler whose entry asks a person first.
pub fn vault_whose_filler_asks_first() -> Vault {
    vault_of(false, true)
}

/// The same vault; with `egress`, the pack `egress-policy` is installed beside them. The stand-in for `talk` is
/// in every vault: a call keeps its turns by default, and with keeping off it does not hear at all.
pub fn vault_with(egress: bool) -> Vault {
    vault_of(egress, false)
}

fn vault_of(egress: bool, filler_asks_first: bool) -> Vault {
    vault_built(egress, filler_asks_first, false)
}

fn vault_built(egress: bool, filler_asks_first: bool, voices: bool) -> Vault {
    let (filler_declaration, filler_body) = filler(filler_asks_first);
    let (talk_declaration, talk_body) = talk_stand_in();
    let mut build = Build::default()
        .with_pack(pack_model_routing::declaration(), pack_model_routing::body())
        .with_pack(filler_declaration.clone(), filler_body)
        .with_pack(talk_declaration.clone(), talk_body)
        .with_pack(pack_voice::declaration(), pack_voice::body());
    let mut declarations = vec![pack_model_routing::declaration(), filler_declaration, talk_declaration, pack_voice::declaration()];
    if egress {
        build = build.with_pack(pack_egress_policy::declaration(), pack_egress_policy::body());
        declarations.push(pack_egress_policy::declaration());
    }
    if voices {
        let (voices_declaration, voices_body) = voices_stand_in();
        build = build.with_pack(voices_declaration.clone(), voices_body);
        declarations.push(voices_declaration);
    }
    let mut vault = Vault::open(build);
    for declaration in &declarations {
        vault.install(declaration);
    }
    let kinds = vec![CallKind::Generate, CallKind::Transcribe, CallKind::Speak];
    let provider = Provider {
        name: FILLER.to_string(),
        filler: Name::new(FILLER),
        locality: Locality::ThirdParty,
        host: Some("speech-filler.example.com".to_string()),
        base_path: "/v1".to_string(),
        login: None,
        codecs: kinds.iter().map(|kind| (*kind, "local".to_string())).collect(),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let model = Model {
        id: "family/speech-filler".to_string(),
        kinds: kinds.clone(),
        takes_images: false,
        takes_audio: true,
        context_tokens: 100_000,
        max_output_tokens: 1_000,
        prices: Prices::default(),
        descriptions: ["a model".to_string(), String::new(), String::new(), String::new()],
        scores: Vec::new(),
        retires_at: None,
        abilities: Vec::new(),
    };
    let offer = Offer { name: OFFER.to_string(), model: model.id.clone(), provider: FILLER.to_string(), wire_model: WIRE_MODEL.to_string(), kinds, paid: PaidBy::Free };
    let roles = ["tts_deferred", "asr", "voice"].into_iter().map(|role| (role.to_string(), vec![OFFER.to_string()])).collect::<BTreeMap<_, _>>();
    let season = Season { name: "latest".to_string(), roles, replaced: None };
    for changed in [
        vault.owner::<_, RowsChanged>(hub::PROVIDER_PUT, &provider, home()),
        vault.owner(hub::MODEL_PUT, &model, home()),
        vault.owner(hub::OFFER_PUT, &offer, home()),
        vault.owner(hub::SEASON_PUT, &season, home()),
    ] {
        assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
    }
    // The reply of a call is asked off the record, and the hub serves such a call only by an offer whose filler
    // has REPORTED that it keeps no answer: the Owner runs the hub's report once (its job runs it daily).
    let reported: RowsChanged = vault.owner(hub::HERE_REPORT, &(), home());
    assert!(reported.put >= 1, "the filler's report is kept: {reported:?}");
    vault
}

/// The two providers of the door of a voice named with its provider, both served by the one filler, and the
/// filler's names for the models of their offers.
pub const PROVIDER_P: &str = "provider-p";
pub const PROVIDER_Q: &str = "provider-q";
pub const WIRE_Q1: &str = "wire-q1";
pub const WIRE_P1: &str = "wire-p1";
pub const WIRE_Q2: &str = "wire-q2";
/// A model of P whose every request fails as a server error.
pub const WIRE_P_FAILS: &str = "wire-p-fails";
/// The provider's own id of the agent's voice at P, as the stand-in for `agent-voices` hands it out.
pub const VOICE_OF_P: &str = "voice-p-0001";

/// The vault of `vault()`, with the stand-in for `agent-voices`, the providers P and Q, and their offers `q1` (paid
/// by use), `p1`, `q2` and `p-fails`; the role for speaking lists the offers named in `speak`, in that order.
pub fn vault_of_two_providers(speak: &[&str]) -> Vault {
    let mut vault = vault_built(false, false, true);
    let mut changed = Vec::new();
    for provider in [PROVIDER_P, PROVIDER_Q] {
        let row = Provider { name: provider.to_string(), filler: Name::new(FILLER), locality: Locality::ThirdParty, host: Some(format!("{provider}.example.com")), base_path: "/v1".to_string(), login: None, codecs: [(CallKind::Speak, "local".to_string())].into_iter().collect(), requests_a_minute: 0, cache: CacheWindows::default(), prepaid: false, sends_output_cap: false, max_output_tokens: 0 };
        changed.push(vault.owner::<_, RowsChanged>(hub::PROVIDER_PUT, &row, home()));
    }
    for (offer, provider, wire, paid) in [("q1", PROVIDER_Q, WIRE_Q1, PaidBy::Use), ("p1", PROVIDER_P, WIRE_P1, PaidBy::Free), ("q2", PROVIDER_Q, WIRE_Q2, PaidBy::Free), ("p-fails", PROVIDER_P, WIRE_P_FAILS, PaidBy::Free)] {
        let row = Offer { name: offer.to_string(), model: "family/speech-filler".to_string(), provider: provider.to_string(), wire_model: wire.to_string(), kinds: vec![CallKind::Speak], paid };
        changed.push(vault.owner(hub::OFFER_PUT, &row, home()));
    }
    let mut roles = ["asr", "voice"].into_iter().map(|role| (role.to_string(), vec![OFFER.to_string()])).collect::<BTreeMap<_, _>>();
    roles.insert("tts_deferred".to_string(), speak.iter().map(|offer| offer.to_string()).collect());
    changed.push(vault.owner(hub::SEASON_PUT, &Season { name: "latest".to_string(), roles, replaced: None }, home()));
    assert!(changed.iter().all(|changed| changed.put == 1), "{changed:?}");
    let _: RowsChanged = vault.owner(hub::HERE_REPORT, &(), home());
    vault
}

/// A stand-in for the pack `agent-voices` (named as one): its `agentvoice.voice_for` binds every voice asked for
/// to `VOICE_OF_P`, a voice made at the provider.
pub struct VoicesStandIn {
    declaration: Declaration,
}

pub fn voices_stand_in() -> (Declaration, VoicesStandIn) {
    let mut d = Declaration::new(Name::new("agentvoice"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![VerbDecl::read(Name::new("agentvoice.voice_for"), Name::new("agentvoice.form.voice_for"), Name::new("agentvoice.form.voice_given"))];
    (d.clone(), VoicesStandIn { declaration: d })
}

impl CompiledBody for VoicesStandIn {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, _called: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let given = VoiceGiven::Target { provider_voice_id: VOICE_OF_P.to_string() };
        Ok(Answer { output: postcard::to_allocvec(&given).expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// What the filler was asked, request by request, read from its stored rows after a close; the vault is opened again.
pub fn asked(vault: &mut Vault) -> Vec<Asked> {
    let asked = vault.rows_of::<Asked>(&table_asked());
    vault.reopen();
    asked
}

/// The rows of one table that were written in the stored form by name, after a close; the vault is opened again.
pub fn rows_in_form<T: Serialize + DeserializeOwned>(vault: &mut Vault, table: &Name) -> Vec<T> {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| &key.table == table).filter_map(|(_, row)| row.read_in_form::<T>().ok()).collect();
    vault.reopen();
    rows
}

/// Another world of the same vault.
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("voice.tests"), &[b"elsewhere"]))
}

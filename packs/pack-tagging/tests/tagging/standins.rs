//! The stand-in packs. `talk` writes a turn and its messages in the form `src/talk.rs` reads (the pack `talk` is
//! not built; its brief is the source). `tagger` is the OUTSIDE tagger: a filler of the port `model.slot` of the
//! real pack `model-routing`, which serves `model.tag` and `model.offers` in these tests. `listener` hears.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass, read_entity};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, DocumentForm, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version, read_input};
use pack_tagging::talk::to_hex;
use serde::{Deserialize, Serialize};

fn unreadable(pack: &'static str) -> Refusal {
    let word = if pack == "talk" { Name::new("talk.unreadable") } else { Name::new("tagger.unreadable") };
    Refusal::new(word, format!("the input of the stand-in {pack} does not read"))
}

fn done<T: Serialize>(value: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(value).expect("plain data"), batch, ..Answer::default() })
}

pub struct Standin(pub Declaration);

pub mod talk {
    use super::*;
    pub const PACK: Name = Name::new("talk");
    pub const TURN: Name = Name::new("talk.turn");
    pub const MESSAGE: Name = Name::new("talk.message");
    pub const POST_TURN: Name = Name::new("talk.turn.post");
    pub const POST_MESSAGE: Name = Name::new("talk.message.post");
    const ROWS: Name = Name::new("talk.rows");
    const FORM: Name = Name::new("talk.form.any");

    /// A turn: its origin (what names it), the turn it follows, its side.
    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct PostTurn {
        pub origin: String,
        pub follows: Option<RowKey>,
        pub side: Option<String>,
    }

    /// A message of a turn, or the same message with its text written again (an edit).
    #[derive(Clone, Debug, Serialize, Deserialize)]
    pub struct PostMessage {
        pub origin: String,
        pub turn_origin: String,
        pub turn: RowKey,
        pub text: String,
    }

    pub fn declaration() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(TURN, TABLE_ENTITY, Shape::Entity { document: None }), KindDecl::new(MESSAGE, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) })];
        d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
        d.verbs = [POST_TURN, POST_MESSAGE].map(|verb| VerbDecl::write(verb, FORM, FORM, REVERSIBLE_WORK, Undo::Unstated, &[ROWS])).to_vec();
        d.words.error_words = vec![Name::new("talk.unreadable")];
        d
    }

    pub fn body() -> Standin {
        Standin(declaration())
    }

    pub(super) fn call(decl: &Declaration, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = decl.verbs.iter().find(|verb| verb.name == *name).ok_or_else(|| unreadable("talk"))?;
        let frame = read_input(verb, &cx.place, input)?;
        let kind = |name: Name| decl.kinds.iter().find(|kind| kind.name == name).expect("declared");
        let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at };
        let entity = |origin: &str, fields, document, written_from| NewEntity { origin: origin.as_bytes().to_vec(), place: cx.place, label: "talk".into(), fields, level: level::PRIVATE, document, source: Source::UserStated, written_from };
        if *name == POST_TURN {
            let args: PostTurn = postcard::from_bytes(&frame.args).map_err(|_| unreadable("talk"))?;
            let mut fields = std::collections::BTreeMap::new();
            fields.extend(args.follows.map(|follows| ("follows".to_string(), to_hex(&follows.key))));
            fields.extend(args.side.map(|side| ("side".to_string(), side)));
            let (EntityId(id), batch) = core.memory().put_entity(view, kind(TURN), &writer, entity(&args.origin, fields, None, Vec::new()))?;
            return done(&RowKey::by_id(TABLE_ENTITY, id), batch);
        }
        let args: PostMessage = postcard::from_bytes(&frame.args).map_err(|_| unreadable("talk"))?;
        let fields = [("turn".to_string(), to_hex(&args.turn.key))].into_iter().collect();
        let (EntityId(id), batch) = core.memory().put_entity(view, kind(MESSAGE), &writer, entity(&args.origin, fields, Some(args.text), Vec::new()))?;
        let message = RowKey::by_id(TABLE_ENTITY, id);
        // The turn names its messages in order: written again when this message is new to it.
        let turn_id = Id::from_stored(&args.turn.key).ok_or_else(|| unreadable("talk"))?;
        let (_, mut turn) = read_entity(view, &EntityId(turn_id)).ok_or_else(|| unreadable("talk"))?;
        let hex = to_hex(&message.key);
        let listed = turn.fields.entry("messages".to_string()).or_default();
        if listed.split(' ').any(|each| each == hex) {
            return done(&message, batch);
        }
        *listed = if listed.is_empty() { hex } else { format!("{listed} {hex}") };
        let (_, again) = core.memory().put_entity(view, kind(TURN), &writer, entity(&args.turn_origin, turn.fields, None, Vec::new()))?;
        done(&message, batch.and(again))
    }
}

/// The OUTSIDE tagger behind the real pack `model-routing`: a filler of its port `model.slot`, as the fillers of
/// that pack's own tests are. It answers a request with the JSON a Setting of its own holds, or with the failure
/// that Setting names, and keeps one row for each request it was handed.
pub mod tagger {
    use super::*;
    use core_pack_api::ActInput;
    use core_pack_api::rows::scope::Place;
    use pack_model_routing::forms::names as form;
    use pack_model_routing::forms::{CacheWindows, CallKind, Failure, FailureClass, Finish, Locality, Model, ModelHere, Offer, PaidBy, Part, Prices, Provider, RowsChanged, Season, SlotAnswer, SlotDescribed, SlotRequest, Terminal};
    use pack_model_routing::{port, verbs};
    use proofs_host::Vault;
    use std::collections::BTreeMap;
    pub const PACK: Name = Name::new("tagger");
    const DESCRIBE: Name = Name::new("tagger.describe");
    const SERVE: Name = Name::new("tagger.serve");
    /// The JSON the tagger answers; `cut_after_send` and `rate_limited`: the failure it answers with.
    pub const ANSWER: Name = Name::new("tagger.answer");
    /// One row for each request the tagger was handed: the fingerprint of the request, as the tag pack makes it.
    pub const CALLS: Name = Name::new("tagger.calls");
    const ROWS: Name = Name::new("tagger.request_rows");
    /// The two models of the catalogue; the season binds the tag slot's role to the first.
    pub const MODEL: &str = "stand-in/tagger-v1";
    pub const OTHER_MODEL: &str = "stand-in/tagger-v2";
    /// The offer of the first model that is paid by use.
    pub const PAID_OFFER: &str = "offer-paid-by-use";
    /// The role the serving pack binds the purpose `tag` to.
    const ROLE: &str = "extraction_encoder";

    pub fn declaration() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(CALLS, CALLS, Shape::Table)];
        d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
        let mut serve = VerbDecl::write(SERVE, form::SLOT_REQUEST, form::SLOT_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &[ROWS]).filling(port::SLOT, port::SERVE);
        serve.answer_not_kept = true;
        d.verbs = vec![VerbDecl::read(DESCRIBE, form::NOTHING, form::SLOT_DESCRIBED).filling(port::SLOT, port::DESCRIBE), serve];
        d.ports_filled = vec![port::SLOT];
        d.grant_asked.powers = [DESCRIBE, SERVE].into_iter().collect();
        d.keys = vec![KeyDecl::new(ANSWER, Value::Text(String::new()), Value::Text(String::new()), CompareRule::NotComparable)];
        d.words.error_words = vec![Name::new("tagger.unreadable")];
        d
    }

    pub fn body() -> Standin {
        Standin(declaration())
    }

    fn offer_of(model: &str) -> String {
        format!("offer-{}", model.replace('/', "-"))
    }

    /// The catalogue of the serving pack, put by the Owner at `place` through that pack's own verbs: one
    /// provider (this filler), the two models with one offer each, and the season that binds the tag slot's role.
    pub fn catalogue_at(vault: &mut Vault, place: Place) {
        let put = |vault: &mut Vault, verb: Name, bytes: Vec<u8>| {
            let changed: RowsChanged = proofs_host::decode(&proofs_host::done(vault.call(None, verb.clone(), ActInput { args: bytes, ..ActInput::default() }, place), &verb).0);
            assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
        };
        let bytes = |row: &dyn erased::Row| row.bytes();
        let provider = Provider {
            name: "tagger".into(),
            filler: PACK,
            // A provider with a host: an offer of a provider with none waits for its filler's report of this machine.
            locality: Locality::ThirdParty,
            host: Some("tagger.example.com".into()),
            base_path: "/v1".into(),
            login: None,
            codecs: BTreeMap::from([(CallKind::Tag, "stand-in.tag".to_string())]),
            requests_a_minute: 0,
            cache: CacheWindows::default(),
            prepaid: false,
            sends_output_cap: false,
            max_output_tokens: 0,
        };
        put(vault, verbs::PROVIDER_PUT, bytes(&provider));
        for name in [MODEL, OTHER_MODEL] {
            let model = Model { id: name.into(), kinds: vec![CallKind::Tag], takes_images: false, takes_audio: false, context_tokens: 100_000, max_output_tokens: 1_000, prices: Prices::default(), descriptions: ["a tagger".to_string(), String::new(), String::new(), String::new()], scores: Vec::new(), retires_at: None, abilities: Vec::new() };
            put(vault, verbs::MODEL_PUT, bytes(&model));
            put(vault, verbs::OFFER_PUT, bytes(&Offer { name: offer_of(name), model: name.into(), provider: "tagger".into(), wire_model: name.into(), kinds: vec![CallKind::Tag], paid: PaidBy::Free }));
        }
        // One more offer of the first model, paid by use: bound by a test of the money half only.
        put(vault, verbs::OFFER_PUT, bytes(&Offer { name: PAID_OFFER.into(), model: MODEL.into(), provider: "tagger".into(), wire_model: MODEL.into(), kinds: vec![CallKind::Tag], paid: PaidBy::Use }));
        put(vault, verbs::SEASON_PUT, bytes(&Season { name: "latest".into(), roles: BTreeMap::from([(ROLE.to_string(), vec![offer_of(MODEL)])]), replaced: None }));
    }

    /// The Owner's Setting of the serving pack that binds the tag slot's role to these models' offers, in the
    /// whole vault; none: the role is bound to nothing, and no tagger serves.
    pub fn bind(vault: &mut Vault, models: &[&str]) {
        bind_offers(vault, &models.iter().map(|model| offer_of(model)).collect::<Vec<_>>());
    }

    /// The same Setting, by the offers' own names.
    pub fn bind_offers(vault: &mut Vault, offers: &[String]) {
        let offers = Value::List(offers.iter().map(|offer| Value::Text(offer.clone())).collect());
        let answer = vault.set(None, pack_model_routing::keys::ROLES, Value::Map([(ROLE.to_string(), offers)].into_iter().collect()));
        vault.done_or_confirmed(answer, &Name::new("setting.set"));
    }

    mod erased {
        pub trait Row {
            fn bytes(&self) -> Vec<u8>;
        }
        impl<T: serde::Serialize> Row for T {
            fn bytes(&self) -> Vec<u8> {
                postcard::to_allocvec(self).expect("plain data")
            }
        }
    }

    pub(super) fn call(name: &Name, cx: &ActContext, input: &[u8]) -> Result<Answer, Refusal> {
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable("tagger"))?.args;
        if *name == DESCRIBE {
            let models = [MODEL, OTHER_MODEL].map(|model| ModelHere { model: model.to_string(), ready: true, kinds: vec![CallKind::Tag] }).to_vec();
            return done(&SlotDescribed { models, serve_keeps_no_answer: true }, Batch::new());
        }
        let request: SlotRequest = postcard::from_bytes(&request).map_err(|_| unreadable("tagger"))?;
        // The fingerprint of the request it was sent, as the tag pack makes it: kept in the row of the call.
        let Some(Part::Text { text: sent, .. }) = request.messages.first().and_then(|message| message.parts.first()) else { return Err(unreadable("tagger")) };
        let served = Id::of(pack_tagging::input::INPUT, &[sent.as_bytes()]);
        let answer = cx.settings.get(&ANSWER).and_then(Value::as_text).unwrap_or_default().to_string();
        let answered = match answer.as_str() {
            "cut_after_send" => SlotAnswer::Failed(Failure::of(FailureClass::CutAfterSend)),
            "rate_limited" => SlotAnswer::Failed(Failure::of(FailureClass::RateLimited)),
            _ => SlotAnswer::Served { parts: vec![Part::Text { text: answer, signature: None }], terminal: Terminal { finish: Finish::Stop, usage: None, model_answered: None, partial: None } },
        };
        done(&answered, Batch::new().put(Draft::of(RowKey::new(CALLS, cx.act.to_stored().to_vec()), CALLS, cx.place, &served)))
    }
}

/// A pack that HEARS `tag.observation`, as the three packs that lean on it do: for each observation it is told
/// of as written, it reads the row's place through its own view, asks `tag.read` with the heard key, and keeps
/// one row of its own with the number of mentions it was answered.
pub mod listener {
    use super::*;
    use core_pack_api::decls::checkin::classes::STANDING_GRANT_WORK;
    use core_pack_api::decls::grant::powers;
    use core_pack_api::decls::schedule::JobDecl;
    use core_pack_api::{ActInput, Callers, HeardChanges, HeardHow, InnerCall};
    use pack_tagging::forms::{ReadArgs, ReadOutput};
    pub const PACK: Name = Name::new("listener");
    pub const HEARD: Name = Name::new("listener.heard");
    /// One row for each observation it was told of and could read: the mentions it was answered.
    pub const TOLD: Name = Name::new("listener.told");
    const ROWS: Name = Name::new("listener.rows");
    const FORM: Name = Name::new("listener.form.any");

    pub fn declaration() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(TOLD, TOLD, Shape::Table)];
        d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
        d.hears = vec![pack_tagging::kinds::OBSERVATION];
        d.jobs = vec![JobDecl::hearing(HEARD).under_power(powers::WORK)];
        d.verbs = vec![VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(HEARD, FORM, FORM, STANDING_GRANT_WORK, Undo::Unstated, &[ROWS]) }];
        d.grant_asked.powers = [powers::WORK, powers::READ, pack_tagging::verbs::READ].into_iter().collect();
        d
    }

    pub fn body() -> Standin {
        Standin(declaration())
    }

    pub(super) fn call(view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let mut batch = Batch::new();
        for change in HeardChanges::read(input)?.changes.into_iter().filter(|change| change.how == HeardHow::Written) {
            let Some(row) = view.get(&change.key) else { continue };
            // `tag.read` acts at the place its frame names: the place of the row this pack was told of.
            let asked = ActInput { place: Some(row.place), args: postcard::to_allocvec(&ReadArgs { turns: vec![change.key.clone()] }).expect("plain data"), ..ActInput::default() };
            let InnerCall::Done(bytes) = core.call_verb(&pack_tagging::verbs::READ, &asked.encode()) else { continue };
            let answered: ReadOutput = postcard::from_bytes(&bytes).expect("the published form of tag.read's answer");
            for observed in answered.turns {
                batch = batch.put(Draft::of(RowKey::new(TOLD, observed.turn.key.clone()), TOLD, row.place, &(observed.observation.mentions.len() as u32)));
            }
        }
        done(&(), batch)
    }
}

impl CompiledBody for Standin {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        match self.0.name.as_str() {
            "talk" => talk::call(&self.0, name, cx, view, input, core),
            "listener" => listener::call(view, input, core),
            _ => tagger::call(name, cx, input),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

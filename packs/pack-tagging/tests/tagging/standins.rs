//! Two stand-in packs. `talk` writes a turn and its messages in the form `src/talk.rs` reads (the pack `talk` is
//! not built; its brief is the source). `model` answers `model.tag` and `model.offers` in the published forms of
//! the pack `model`, with the JSON a Setting holds; it refuses as that pack does (`model.no_offer`, `model.unpaid`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::memory::{EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass, read_entity};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, DocumentForm, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version, read_input};
use pack_tagging::slot::{CallAsked, Finish, Locality, OfferAble, PaidBy, Part};
use pack_tagging::talk::to_hex;
use serde::{Deserialize, Serialize};

fn unreadable(pack: &'static str) -> Refusal {
    let word = if pack == "talk" { Name::new("talk.unreadable") } else { Name::new("model.unreadable") };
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

pub mod model {
    use super::*;
    pub const PACK: Name = Name::new("model");
    pub const TAG: Name = Name::new("model.tag");
    pub const OFFERS: Name = Name::new("model.offers");
    /// The JSON the tag slot answers; `unpaid`: the payer's line refuses the hold.
    pub const ANSWER: Name = Name::new("model.standin.answer");
    /// The model that serves the tag slot on this machine; empty: the role is bound to nothing.
    pub const SERVES: Name = Name::new("model.standin.serves");
    /// One row for each call of `model.tag` that was served: the count of what the tagger was asked.
    pub const CALLS: Name = Name::new("model.standin.calls");
    pub const NO_OFFER: Name = Name::new("model.no_offer");
    pub const UNPAID: Name = Name::new("model.unpaid");
    const ROWS: Name = Name::new("model.rows");
    pub const TAGGER: &str = "stand-in-tagger-v1";

    pub fn declaration() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(CALLS, CALLS, Shape::Table)];
        d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
        // As the pack `model` publishes them: a write of reversible work that is one way, and a read.
        d.verbs = vec![
            VerbDecl::write(TAG, Name::new("model.form.call_asked"), Name::new("model.form.call_answered"), REVERSIBLE_WORK, Undo::OneWay, &[ROWS]),
            VerbDecl::read(OFFERS, Name::new("model.form.offers_asked"), Name::new("model.form.offers_shown")),
        ];
        let text = |key, default: &str| KeyDecl::new(key, Value::Text(default.into()), Value::Text(default.into()), CompareRule::NotComparable);
        d.keys = vec![text(ANSWER, ""), text(SERVES, TAGGER)];
        d.words.error_words = vec![NO_OFFER, UNPAID, Name::new("model.unreadable")];
        d
    }

    pub fn body() -> Standin {
        Standin(declaration())
    }

    pub(super) fn call(decl: &Declaration, name: &Name, cx: &ActContext, input: &[u8]) -> Result<Answer, Refusal> {
        let verb = decl.verbs.iter().find(|verb| verb.name == *name).ok_or_else(|| unreadable("model"))?;
        let frame = read_input(verb, &cx.place, input)?;
        let text = |key: &Name| cx.settings.get(key).and_then(Value::as_text).unwrap_or_default().to_string();
        let serves = text(&SERVES);
        if *name == OFFERS {
            let able: Vec<OfferAble> = (!serves.is_empty()).then(|| OfferAble { offer: "stand-in-offer".into(), model: serves, provider: "stand-in".into(), locality: Locality::OnDevice, paid: PaidBy::Free }).into_iter().collect();
            return done(&("extraction_encoder".to_string(), able, Vec::<()>::new()), Batch::new());
        }
        let asked: CallAsked = postcard::from_bytes(&frame.args).map_err(|_| unreadable("model"))?;
        // The fingerprint of the request it was sent, as the tag pack makes it: kept in the row of the call.
        let Some(Part::Text { text: request, .. }) = asked.messages.first().and_then(|message| message.parts.first()) else { return Err(unreadable("model")) };
        let served = Id::of(pack_tagging::input::INPUT, &[request.as_bytes()]);
        if serves.is_empty() {
            return Err(Refusal::new(NO_OFFER, "the role is bound to no offer"));
        }
        let answer = text(&ANSWER);
        if answer == "unpaid" {
            return Err(Refusal::new(UNPAID, "the payer's line refused the hold"));
        }
        let parts = vec![Part::Text { text: answer, signature: None }];
        // `CallAnswered`: parts, finish, usage, then `ServedBy` (offer, model, locality, passed over, cost, attempt).
        let answered = (parts, Finish::Stop, None::<pack_tagging::slot::Usage>, "stand-in-offer".to_string(), serves, Locality::OnDevice, Vec::<()>::new(), None::<u64>, cx.act);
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
            _ => model::call(&self.0, name, cx, input),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

//! Two small packs that fill the port `model.slot`, and a rooted vault with the model pack and a catalogue put
//! through the pack's own verbs. A filler answers by a script and counts the requests it was handed in a row of
//! its own: "no request left" and "nothing was sent again" are read there.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_model_routing::forms::names as form;
use pack_model_routing::forms::{Bind, CacheWindows, CallAsked, CallKind, Failure, FailureClass, Finish, InputUsage, Locality, Message, Model, ModelHere, Offer, OutputUsage, PaidBy, Part, Prices, Provider, Role, RowsChanged, Season, SlotAnswer, SlotDescribed, SlotRequestOnRoute, Terminal, Usage};
use pack_model_routing::{body, declaration, port, verbs};
use proofs_host::{Build, Vault};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;

/// What a filler answers to its n-th request (counted from 0) at a moment.
pub type Script = fn(u64, Moment) -> SlotAnswer;

/// Words no other row of a test holds: the answer's, and the request's.
pub const ANSWER_WORDS: &str = "the-answer-words-7c41";
pub const REQUEST_WORDS: &str = "the-request-words-9d02";

pub fn served_text(text: &str) -> SlotAnswer {
    let usage = Usage { input: InputUsage { total: 12, cache_read: 4, cache_write: 0 }, output: OutputUsage { total: 5, text: 5, reasoning: 0 } };
    SlotAnswer::Served { parts: vec![Part::Text { text: text.to_string(), signature: None }], terminal: Terminal { finish: Finish::Stop, usage: Some(usage), model_answered: None, partial: None } }
}

pub fn serves(_: u64, _: Moment) -> SlotAnswer {
    served_text(ANSWER_WORDS)
}

/// A rate limit that names its reset: one hour after the request.
pub fn rate_limited(_: u64, at: Moment) -> SlotAnswer {
    SlotAnswer::Failed(Failure { resets_at: vec![at.0 / 1000 + 3600], ..Failure::of(FailureClass::RateLimited) })
}

pub fn fails_with(class: FailureClass) -> SlotAnswer {
    SlotAnswer::Failed(Failure::of(class))
}

/// A reply that is no JSON, then one whose `title` is a number, and then one that fits a schema of an object with the key `title`.
pub fn fits_its_schema_at_the_third_asking(n: u64, _: Moment) -> SlotAnswer {
    served_text(["not json", "{\"title\": 5}"].get(n as usize).copied().unwrap_or("{\"title\": \"a title\"}"))
}

pub struct Filler {
    declaration: Declaration,
    describe: Name,
    script: Script,
    /// What the filler says of its own entry in `describe`: the Gate keeps no answer of it.
    keeps_no_answer: bool,
    /// The entry for `serve` refuses every request with this word, from its own body.
    refuses_with: Option<&'static str>,
    kept_from: Option<u64>,
    /// The entry for `serve` writes one byte after its answer's form.
    byte_after_answer: bool,
    /// The entry for `serve` takes only a request whose route goes to this host and carries no login.
    route_at: Option<&'static str>,
}

fn name_under(pack: &str, last: &str) -> Name {
    Name::parse(&format!("{pack}.{last}")).expect("a name under the pack's own")
}

/// The table (and kind) of the one row a filler keeps: how many requests it was handed.
pub fn table_requests(pack: &str) -> Name {
    name_under(pack, "requests")
}

/// The table of what a filler was asked: one row a request, whether it carried a schema and the names of its
/// parameters. No word of a request or an answer.
pub fn table_asked(pack: &str) -> Name {
    name_under(pack, "asked")
}

/// The filler's own name for the one model it serves.
pub fn model_of(pack: &str) -> String {
    format!("{pack}-model")
}

/// The declaration and the body of the filler of one offer's line. One verb per operation it fills; the entry for `serve`
/// counts, so it is a write, and it says that its answer (the model's words) is not kept.
pub fn filler_of(offer: &Offered) -> (Declaration, Filler) {
    let (pack, script, asks_first, keeps_answer) = (offer.pack, offer.script, offer.asks_first, offer.keeps_answer);
    let (describe, serve, effect, table) = (name_under(pack, "describe"), name_under(pack, "serve"), name_under(pack, "request_rows"), table_requests(pack));
    let mut d = Declaration::new(Name::new(pack), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(table.clone(), table, Shape::Table), KindDecl::new(table_asked(pack), table_asked(pack), Shape::Table)];
    d.effects = vec![EffectDecl { name: effect.clone(), guarded: false }];
    // A filler that asks first declares its entry as a one-way send: the Gate holds it for an ask every time.
    let (class, undo) = if asks_first { (OUTBOUND_SEND, Undo::OneWay) } else { (REVERSIBLE_WORK, Undo::Unstated) };
    let mut entry = VerbDecl::write(serve.clone(), form::SLOT_REQUEST, form::SLOT_ANSWER, class, undo, &[effect]).filling(port::SLOT, port::SERVE);
    // A filler whose entry may be held keeps its answer, unless its line says that it asks AND keeps none: the Gate
    // then hands the answer once to the attempt that waited on it.
    entry.answer_not_kept = if asks_first { offer.asks_and_keeps_no_answer } else { !keeps_answer };
    let keeps_no_answer = entry.answer_not_kept;
    d.verbs = vec![VerbDecl::read(describe.clone(), form::NOTHING, form::SLOT_DESCRIBED).filling(port::SLOT, port::DESCRIBE), entry];
    d.ports_filled = vec![port::SLOT];
    d.grant_asked.powers = [describe.clone(), serve].into_iter().collect();
    d.words.error_words = vec![name_under(pack, "unreadable")];
    (d.clone(), Filler { declaration: d, describe, script, keeps_no_answer, refuses_with: offer.refuses_with, kept_from: offer.describes_its_answer_as_kept_from, byte_after_answer: offer.byte_after_answer, route_at: offer.route_at })
}

impl CompiledBody for Filler {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let pack = self.declaration.name.clone();
        let unreadable = || Refusal::new(name_under(pack.as_str(), "unreadable"), format!("the request of {name} does not read as the port's form"));
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        if name == &self.describe {
            let here = SlotDescribed { models: vec![ModelHere { model: model_of(pack.as_str()), ready: true, kinds: vec![CallKind::Generate] }], serve_keeps_no_answer: self.keeps_no_answer && self.kept_from.is_none_or(|from| cx.at.0 < from) };
            return Ok(Answer { output: postcard::to_allocvec(&here).expect("plain data"), ..Answer::default() });
        }
        // The request must read as the port's form, name the model this filler serves, and carry that model's
        // limits as its row in the catalogue says them (`catalogue_at`): every served call of a test proves it.
        // The request carries its route's name after the `SlotRequest`'s bytes: read whole and exactly.
        let SlotRequestOnRoute { request, route_name } = postcard::from_bytes::<SlotRequestOnRoute>(&request).ok().filter(|heard| postcard::to_allocvec(heard).ok().as_deref() == Some(&request[..])).ok_or_else(unreadable)?;
        if request.model != model_of(pack.as_str()) || (request.limits.context_tokens, request.limits.max_output_tokens) != (MODEL_CONTEXT_TOKENS, MODEL_MAX_OUTPUT_TOKENS) {
            return Err(unreadable());
        }
        if self.route_at.is_some_and(|host| request.route.host.as_deref() != Some(host) || request.route.login.is_some()) {
            return Err(unreadable());
        }
        if let Some(word) = self.refuses_with {
            return Err(Refusal::new(Name::new(word), "the filler's own body refuses, after its entry was entered"));
        }
        let table = table_requests(pack.as_str());
        // One count row for each place the filler is asked at: an act writes at the place it was judged at.
        let key = RowKey::new(table.clone(), postcard::to_allocvec(&cx.place).expect("plain data"));
        let before = view.get(&key);
        let count = before.as_ref().and_then(|row| row.read::<u64>()).unwrap_or(0);
        let expected = before.map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let mut asked_key = postcard::to_allocvec(&cx.place).expect("plain data");
        asked_key.extend(count.to_be_bytes());
        let asked = (request.schema.is_some(), request.params.keys().cloned().collect::<Vec<String>>(), request.voice.clone(), route_name);
        let batch = Batch::new().expect(key.clone(), expected).put(Draft::of(key, table, cx.place, &(count + 1))).put(Draft::of(RowKey::new(table_asked(pack.as_str()), asked_key), table_asked(pack.as_str()), cx.place, &asked));
        let mut output = postcard::to_allocvec(&(self.script)(count, cx.at)).expect("plain data");
        output.extend(self.byte_after_answer.then_some(0));
        Ok(Answer { output, batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The limits of every model of a test's catalogue.
pub const MODEL_CONTEXT_TOKENS: u64 = 100_000;
pub const MODEL_MAX_OUTPUT_TOKENS: u64 = 1_000;

/// The place the tests call at: one whole world.
pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("model-routing.tests"), &[b"home"]))
}

/// Another world of the same vault.
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("model-routing.tests"), &[b"elsewhere"]))
}

/// One offer of a test's catalogue: its filler pack, how it is paid, where its provider is.
pub struct Offered {
    pub pack: &'static str,
    pub script: Script,
    pub paid: PaidBy,
    pub locality: Locality,
    /// The provider has no host: its model runs on this machine, as far as the filler's report says so.
    pub on_this_machine: bool,
    /// The provider's account is prepaid: spent credit parks every offer of it.
    pub prepaid: bool,
    /// The filler's entry is a one-way send: its act is held for an ask before it runs.
    pub asks_first: bool,
    /// The filler's entry is a write whose answer the Gate keeps, as a normal write's is.
    pub keeps_answer: bool,
    /// With `asks_first`: the held entry's answer is not kept (a paid model call's is not).
    pub asks_and_keeps_no_answer: bool,
    /// The filler's BODY refuses every request with this word.
    pub refuses_with: Option<&'static str>,
    /// The filler writes one byte after its answer's form.
    pub byte_after_answer: bool,
    /// From this moment (ms) on the filler's DESCRIBE says that its entry's answer is kept, whatever it said before.
    pub describes_its_answer_as_kept_from: Option<u64>,
    /// The filler takes only a request whose route goes to this host and carries no login.
    pub route_at: Option<&'static str>,
}

pub fn offered(pack: &'static str, script: Script) -> Offered {
    Offered { pack, script, paid: PaidBy::Free, locality: Locality::ThirdParty, on_this_machine: false, prepaid: false, asks_first: false, keeps_answer: false, asks_and_keeps_no_answer: false, refuses_with: None, byte_after_answer: false, describes_its_answer_as_kept_from: None, route_at: None }
}

pub fn offer_of(pack: &str) -> String {
    format!("offer-{pack}")
}

/// A rooted vault with the model pack and these fillers, each installed with the core's verb and one tick, and
/// the catalogue put by the Owner at `home()` through the pack's verbs: one provider, model and offer for each
/// filler, and the season `latest` that binds the role `chat` to the offers in the order given.
pub fn vault_with(offers: &[Offered]) -> Vault {
    vault_with_also(offers, Build::default(), Vec::new())
}

/// The same vault, built from `build`, which holds other packs too: their `also` are installed after the fillers.
pub fn vault_with_also(offers: &[Offered], build: Build, also: Vec<Declaration>) -> Vault {
    let mut build = build.with_pack(declaration(), body());
    let mut declarations = vec![declaration()];
    for offer in offers {
        let (declaration, body) = filler_of(offer);
        build = build.with_pack(declaration.clone(), body);
        declarations.push(declaration);
    }
    declarations.extend(also);
    let mut vault = Vault::open(build);
    for declaration in &declarations {
        vault.install(declaration);
    }
    catalogue_at(&mut vault, offers, home());
    vault
}

/// The catalogue of these offers, put by the Owner at `place`.
pub fn catalogue_at(vault: &mut Vault, offers: &[Offered], place: Place) {
    for offer in offers {
        let pack = offer.pack;
        let provider = Provider {
            name: pack.to_string(),
            filler: Name::new(pack),
            locality: offer.locality,
            host: (!offer.on_this_machine).then(|| format!("{pack}.example.com")),
            base_path: "/v1".to_string(),
            login: None,
            codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_string())]),
            requests_a_minute: 0,
            cache: CacheWindows::default(),
            prepaid: offer.prepaid,
            sends_output_cap: false,
            max_output_tokens: 0,
        };
        let model = Model {
            id: format!("family/{pack}"),
            kinds: vec![CallKind::Generate],
            takes_images: false,
            takes_audio: false,
            context_tokens: MODEL_CONTEXT_TOKENS,
            max_output_tokens: MODEL_MAX_OUTPUT_TOKENS,
            prices: Prices { input: 2_000_000, output: 8_000_000, cache_read: 200_000, ..Prices::default() },
            descriptions: ["a model".to_string(), String::new(), String::new(), String::new()],
            scores: Vec::new(),
            retires_at: None,
            abilities: Vec::new(),
        };
        let row = Offer { name: offer_of(pack), model: model.id.clone(), provider: pack.to_string(), wire_model: model_of(pack), kinds: vec![CallKind::Generate], paid: offer.paid };
        put(vault, verbs::PROVIDER_PUT, &provider, place);
        put(vault, verbs::MODEL_PUT, &model, place);
        put(vault, verbs::OFFER_PUT, &row, place);
    }
    // The season binds the role `chat`, and the role `choose` that `model.choose` asks, to the offers in order.
    put(vault, verbs::SEASON_PUT, &season_binding(offers.iter().map(|offer| offer_of(offer.pack)).collect()), place);
}

fn season_binding(bound: Vec<String>) -> Season {
    Season { name: "latest".to_string(), roles: BTreeMap::from([("chat".to_string(), bound.clone()), ("choose".to_string(), bound)]), replaced: None }
}

/// A SECOND offer of the provider of `pack`, put by the Owner at `home()`: free, of the same model and served by
/// the same filler, so a request it is handed is counted at that filler. Its name.
pub fn second_offer_of(vault: &mut Vault, pack: &str) -> String {
    let name = format!("{}-second", offer_of(pack));
    put(vault, verbs::OFFER_PUT, &Offer { name: name.clone(), model: format!("family/{pack}"), provider: pack.to_string(), wire_model: model_of(pack), kinds: vec![CallKind::Generate], paid: PaidBy::Free }, home());
    name
}

/// The season put again at `home()`: the roles `chat` and `choose` bound to these offers, in this order.
pub fn bind_the_roles_to(vault: &mut Vault, bound: &[String]) {
    let changed: RowsChanged = vault.owner(verbs::SEASON_PUT, &season_binding(bound.to_vec()), home());
    assert_eq!(changed.put, 1, "the season is put again");
}

fn put<T: Serialize>(vault: &mut Vault, verb: Name, row: &T, place: Place) {
    let changed: RowsChanged = vault.owner(verb, row, place);
    assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
}

/// A chat call for the role `chat` whose one message holds [`REQUEST_WORDS`].
pub fn chat() -> CallAsked {
    CallAsked {
        bind: Bind::Role("chat".to_string()),
        messages: vec![Message { role: Role::User, parts: vec![Part::Text { text: REQUEST_WORDS.to_string(), signature: None }] }],
        tools: Vec::new(),
        params: BTreeMap::new(),
        schema: None,
        deadline: None,
        nobody_waits: false,
        voice: None,
    }
}

/// The frame of a call that names the fill turn of the place it is made at (`ActInput::binds`), as a caller that is
/// held first writes it.
pub fn naming_the_turn<T: Serialize>(args: &T, place: Place) -> ActInput {
    ActInput { args: postcard::to_allocvec(args).expect("plain data"), binds: vec![RowKey::new(pack_model_routing::kinds::FILL, postcard::to_allocvec(&place).expect("plain data"))], ..ActInput::default() }
}

/// How many requests the filler `pack` was handed at every place, read from its stored rows after a close; the vault is opened again.
pub fn requests_at(vault: &mut Vault, pack: &str) -> u64 {
    let count = vault.rows_of::<u64>(&table_requests(pack)).into_iter().sum();
    vault.reopen();
    count
}

/// The answer the Gate keeps under the id of the call `call` for its caller's repeat, decoded; the vault is opened
/// again. What the caller of a call that waited reads: not a kept answer of an act inside it.
pub fn kept_answer_of<O: DeserializeOwned>(vault: &mut Vault, call: core_gate::types::CallId) -> Option<O> {
    let kept = vault.stored_rows().into_iter().filter_map(|(key, row)| (key.table.as_str() == "gate.call").then(|| row.read::<core_gate::commit::KeptCall>())?).find(|kept| kept.call == call);
    vault.reopen();
    postcard::from_bytes(&kept?.answer?).ok()
}

/// What the filler `pack` was asked, request by request: whether it carried a schema, and its parameters' names.
pub fn asked_at(vault: &mut Vault, pack: &str) -> Vec<(bool, Vec<String>)> {
    heard_at(vault, pack).into_iter().map(|(schema, params, _, _)| (schema, params)).collect()
}

/// Each request the filler `pack` heard: its schema's presence, its parameters' names, its voice and its route's name.
pub fn heard_at(vault: &mut Vault, pack: &str) -> Vec<(bool, Vec<String>, Option<String>, String)> {
    let heard = vault.rows_of::<(bool, Vec<String>, Option<String>, String)>(&table_asked(pack));
    vault.reopen();
    heard
}

/// The voice the filler `pack` was handed, request by request.
pub fn voices_at(vault: &mut Vault, pack: &str) -> Vec<Option<String>> {
    heard_at(vault, pack).into_iter().map(|(_, _, voice, _)| voice).collect()
}

/// The rows of one table that were written in the stored form by name, after a close; the vault is opened again.
pub fn rows_in_form<T: Serialize + DeserializeOwned>(vault: &mut Vault, table: &Name) -> Vec<T> {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| &key.table == table).filter_map(|(_, row)| row.read_in_form::<T>().ok()).collect();
    vault.reopen();
    rows
}

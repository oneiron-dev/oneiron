//! The count in the filler's own rows must survive reopening, including calls
//! that fail or wait for an approval.
use super::{model, slot};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};
use pack_model_routing::forms::*;
use pack_model_routing::{body, declaration, verbs};
use proofs_host::{
    Build, Vault, decode,
    models::{encode, id},
};
use serde::{Serialize, de::DeserializeOwned};

pub type Script = fn(u64, Moment) -> SlotAnswer;
pub const ANSWER_WORDS: &str = "the-answer-words-7c41";
pub const REQUEST_WORDS: &str = "the-request-words-9d02";
pub const MODEL_MAX_OUTPUT_TOKENS: u64 = 1_000;

pub fn served_text(text: &str) -> SlotAnswer {
    model::served(
        text,
        Some(Usage {
            input: InputUsage { total: 12, cache_read: 4, cache_write: 0 },
            output: OutputUsage { total: 5, text: 5, reasoning: 0 },
        }),
    )
}

pub fn serves(_: u64, _: Moment) -> SlotAnswer {
    served_text(ANSWER_WORDS)
}

pub fn rate_limited(_: u64, at: Moment) -> SlotAnswer {
    model::rate_limited(at)
}

pub fn fails_with(class: FailureClass) -> SlotAnswer {
    SlotAnswer::Failed(Failure::of(class))
}

#[derive(Clone, Copy)]
pub struct Offered {
    pub pack: &'static str,
    pub script: Script,
    pub paid: PaidBy,
    pub on_this_machine: bool,
    pub prepaid: bool,
    pub asks_first: bool,
    pub keeps_answer: bool,
}

pub fn offered(pack: &'static str, script: Script) -> Offered {
    Offered {
        pack,
        script,
        paid: PaidBy::Free,
        on_this_machine: false,
        prepaid: false,
        asks_first: false,
        keeps_answer: false,
    }
}

pub fn offer_of(pack: &str) -> String {
    format!("offer-{pack}")
}

pub fn model_of(pack: &str) -> String {
    format!("{pack}-model")
}

fn table(pack: &str) -> Name {
    Name::parse(&format!("{pack}.requests")).unwrap()
}

impl Offered {
    fn declaration(&self) -> Declaration {
        let mut d = model::slot_declaration(self.pack, self.asks_first, self.keeps_answer);
        let table = table(self.pack);
        d.kinds.push(KindDecl::new(table.clone(), table, Shape::Table));
        d
    }
}

impl CompiledBody for Offered {
    fn pin(&self) -> Pin {
        self.declaration().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = decode(input);
        let d = self.declaration();
        if name == &d.verbs[0].name {
            let here = SlotDescribed {
                models: vec![ModelHere { model: model_of(self.pack), ready: true, kinds: vec![CallKind::Generate] }],
                serve_keeps_no_answer: !self.keeps_answer,
            };
            return Ok(Answer { output: encode(&here), ..Answer::default() });
        }
        assert_eq!(name, &d.verbs[1].name);
        let routed: SlotRequestOnRoute = decode(&frame.args);
        assert_eq!(encode(&routed), frame.args);
        let request = routed.request;
        assert_eq!(request.model, model_of(self.pack));
        assert_eq!(request.limits.context_tokens, 100_000);
        assert_eq!(request.limits.max_output_tokens, MODEL_MAX_OUTPUT_TOKENS);

        let table = table(self.pack);
        let key = RowKey::new(table.clone(), encode(&cx.place));
        let (count, expected) = match view.get(&key) {
            Some(row) => (row.read::<u64>().unwrap(), Expected::Version(row.version())),
            None => (0, Expected::Absent),
        };
        let next = Draft::of(key.clone(), table, cx.place, &(count + 1));
        Ok(Answer {
            output: encode(&(self.script)(count, cx.at)),
            batch: Batch::new().expect(key, expected).put(next),
            ..Answer::default()
        })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        unreachable!("no hooks declared")
    }
}

pub fn home() -> Place {
    Place::whole_world(id("home"))
}

pub fn elsewhere() -> Place {
    Place::whole_world(id("elsewhere"))
}

pub fn vault_with(offers: &[Offered]) -> Vault {
    let mut build = Build::default().with_pack(declaration(), body());
    for offer in offers {
        build = build.with_pack(offer.declaration(), *offer);
    }
    let mut vault = Vault::open(build);
    vault.install(&declaration());
    for offer in offers {
        vault.install(&offer.declaration());
    }
    let mut bound = vec![];
    for offer in offers {
        let pack = offer.pack;
        let host = (!offer.on_this_machine).then(|| format!("{pack}.example.com"));
        let mut provider = model::provider(pack, host.as_deref());
        provider.locality = Locality::ThirdParty;
        provider.prepaid = offer.prepaid;
        let mut model = model::model(&format!("family/{pack}"), CallKind::Generate);
        model.prices = Prices { input: 2_000_000, output: 8_000_000, cache_read: 200_000, ..Prices::default() };
        let mut row = model::offer(&offer_of(pack), pack, &model, &model_of(pack));
        row.paid = offer.paid;
        model::put(&mut vault, home(), verbs::PROVIDER_PUT, &provider);
        model::put(&mut vault, home(), verbs::MODEL_PUT, &model);
        model::put(&mut vault, home(), verbs::OFFER_PUT, &row);
        bound.push(row.name);
    }
    bind_season_chat(&mut vault, bound);
    vault
}

pub fn bind_season_chat(vault: &mut Vault, bound: Vec<String>) {
    let season = Season {
        name: "latest".into(),
        roles: [("chat".into(), bound.clone()), ("choose".into(), bound)].into(),
        replaced: None,
    };
    model::put(vault, home(), verbs::SEASON_PUT, &season);
}

pub fn chat() -> CallAsked {
    slot::chat("chat", REQUEST_WORDS)
}

pub fn attempt_at(pack: &str) -> AttemptAsked {
    AttemptAsked { offer: offer_of(pack), kind: CallKind::Generate, call: chat(), ends_when_held: false }
}

pub fn requests_at(vault: &mut Vault, pack: &str) -> u64 {
    let count = vault.rows_of::<u64>(&table(pack)).into_iter().sum();
    vault.reopen();
    count
}

pub fn rows_in_form<T: Serialize + DeserializeOwned>(vault: &mut Vault, table: &Name) -> Vec<T> {
    vault
        .rows_and_reopen()
        .into_iter()
        .filter(|(key, _)| &key.table == table)
        .map(|(_, row)| row.read_in_form::<T>().unwrap())
        .collect()
}

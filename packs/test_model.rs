#![cfg(test)]
//! A scripted filler behind the real model hub. The Gate still judges the offer and each send.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use pack_model_routing::forms::names as form;
use pack_model_routing::forms::{
    CacheWindows, CallKind, Failure, FailureClass, Finish, Locality, Model, ModelHere, Offer,
    PaidBy, Part, Prices, Provider, RowsChanged, Season, SlotAnswer, SlotDescribed, SlotRequest,
    Terminal, Usage,
};
use pack_model_routing::{port, verbs};
use proofs_host::{Vault, decode, models::encode};
use serde::Serialize;
use std::collections::BTreeMap;

pub fn provider(pack: &str, host: Option<&str>) -> Provider {
    Provider {
        name: pack.into(),
        filler: Name::parse(pack).unwrap(),
        locality: if host.is_some() {
            Locality::ThirdParty
        } else {
            Locality::OnDevice
        },
        host: host.map(str::to_owned),
        base_path: "/v1".into(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".into())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    }
}

pub fn model(id: &str, kind: CallKind) -> Model {
    Model {
        id: id.into(),
        kinds: vec![kind],
        takes_images: false,
        takes_audio: false,
        context_tokens: 100_000,
        max_output_tokens: 1_000,
        prices: Prices::default(),
        descriptions: [
            "a model".into(),
            String::new(),
            String::new(),
            String::new(),
        ],
        scores: vec![],
        retires_at: None,
        abilities: vec![],
    }
}

pub fn offer(name: &str, provider: &str, model: &Model, wire_model: &str) -> Offer {
    Offer {
        name: name.into(),
        model: model.id.clone(),
        provider: provider.into(),
        wire_model: wire_model.into(),
        kinds: model.kinds.clone(),
        paid: PaidBy::Free,
    }
}

pub fn put(vault: &mut Vault, place: Place, verb: Name, row: &impl Serialize) {
    let changed: RowsChanged = vault.owner(verb, row, place);
    assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
}

pub fn bind(vault: &mut Vault, place: Place, role: &str, offers: Vec<String>) {
    let season = Season {
        name: "latest".into(),
        roles: BTreeMap::from([(role.into(), offers)]),
        replaced: None,
    };
    put(vault, place, verbs::SEASON_PUT, &season);
}

pub fn served(text: impl Into<String>, usage: Option<Usage>) -> SlotAnswer {
    SlotAnswer::Served {
        parts: vec![Part::Text {
            text: text.into(),
            signature: None,
        }],
        terminal: Terminal {
            finish: Finish::Stop,
            usage,
            model_answered: None,
            partial: None,
        },
    }
}

pub fn rate_limited(at: Moment) -> SlotAnswer {
    SlotAnswer::Failed(Failure {
        resets_at: vec![at.0 / 1000 + 3600],
        ..Failure::of(FailureClass::RateLimited)
    })
}

pub fn slot_declaration(pack: &str, asks_first: bool, keeps_answer: bool) -> Declaration {
    let name = |suffix: &str| Name::parse(&format!("{pack}.{suffix}")).unwrap();
    let mut d = Declaration::new(Name::parse(pack).unwrap(), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let effect = name("request_rows");
    d.effects.push(EffectDecl {
        name: effect.clone(),
        guarded: false,
    });
    let (class, undo) = if asks_first {
        (OUTBOUND_SEND, Undo::OneWay)
    } else {
        (REVERSIBLE_WORK, Undo::Unstated)
    };
    let describe = VerbDecl::read(name("describe"), form::NOTHING, form::SLOT_DESCRIBED)
        .filling(port::SLOT, port::DESCRIBE);
    let mut serve = VerbDecl::write(
        name("serve"),
        form::SLOT_REQUEST,
        form::SLOT_ANSWER,
        class,
        undo,
        &[effect],
    )
    .filling(port::SLOT, port::SERVE);
    serve.answer_not_kept = !keeps_answer;
    d.grant_asked
        .powers
        .extend([describe.name.clone(), serve.name.clone()]);
    d.verbs = vec![describe, serve];
    d.ports_filled = vec![port::SLOT];
    d.words.error_words = vec![name("unreadable")];
    d
}

type Script = dyn Fn(&ActContext, &dyn CoreCalls, SlotRequest) -> (SlotAnswer, Batch) + Send + Sync;

pub struct Slot {
    pub declaration: Declaration,
    models: Vec<ModelHere>,
    script: Box<Script>,
}

pub fn slot(
    pack: &str,
    kind: CallKind,
    models: &[&str],
    asks_first: bool,
    script: impl Fn(&ActContext, &dyn CoreCalls, SlotRequest) -> (SlotAnswer, Batch)
    + Send
    + Sync
    + 'static,
) -> Slot {
    let models = models
        .iter()
        .map(|name| ModelHere {
            model: (*name).into(),
            ready: true,
            kinds: vec![kind],
        })
        .collect();
    Slot {
        declaration: slot_declaration(pack, asks_first, false),
        models,
        script: Box::new(script),
    }
}

impl Slot {
    pub fn keeping_answers(mut self) -> Self {
        self.declaration.verbs[1].answer_not_kept = false;
        self
    }
}

impl CompiledBody for Slot {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let (output, batch) = if name == &self.declaration.verbs[0].name {
            let here = SlotDescribed {
                models: self.models.clone(),
                serve_keeps_no_answer: self.declaration.verbs[1].answer_not_kept,
            };
            (encode(&here), Batch::new())
        } else {
            assert_eq!(name, &self.declaration.verbs[1].name);
            let frame: ActInput = decode(input);
            let request: SlotRequest = decode(&frame.args);
            assert!(
                self.models
                    .iter()
                    .any(|m| m.model == request.model && m.kinds.contains(&request.kind))
            );
            let (answered, batch) = (self.script)(cx, core, request);
            (encode(&answered), batch)
        };
        Ok(Answer {
            output,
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
        unreachable!("the slot declares no hooks")
    }
}

/// Record one request per committed act, including rate-limited attempts, without its words.
pub fn counted(
    pack: &str,
    kind: CallKind,
    wire_model: &str,
    asks_first: bool,
    reply: impl Fn(Moment) -> SlotAnswer + Send + Sync + 'static,
) -> Slot {
    let table = Name::parse(&format!("{pack}.calls")).unwrap();
    let calls = KindDecl::new(table.clone(), table.clone(), Shape::Table);
    let mut slot = slot(pack, kind, &[wire_model], asks_first, move |cx, _, _| {
        let key = RowKey::new(table.clone(), cx.act.to_stored());
        let row = Draft::of(key, table.clone(), cx.place, &cx.at.0);
        (reply(cx.at), Batch::new().put(row))
    });
    slot.declaration.kinds.push(calls);
    slot
}

pub fn requests(vault: &mut Vault, pack: &str) -> usize {
    let table = Name::parse(&format!("{pack}.calls")).unwrap();
    vault
        .rows_and_reopen()
        .into_iter()
        .filter(|(key, _)| key.table == table)
        .count()
}

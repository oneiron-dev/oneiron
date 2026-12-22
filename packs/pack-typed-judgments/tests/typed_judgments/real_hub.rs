//! One door against the REAL hub `model` (the crate `pack-model-routing`, landed, a dev-dependency), not a stand-in of
//! it: the hub, one filler of its port `model.slot` and this pack in one rooted vault, the catalogue put by the Owner
//! through the hub's own verbs. The filler is the hub's own tests' set-up (`packs/pack-model-routing/tests/
//! model_routing/fillers.rs`), cut to what one kind needs: it serves `Score` and answers as their filler answers.
//! A call this pack's body makes runs with the pack in the chain of holders, so the pack's own Grant must name it.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use pack_model_routing::forms::names as form;
use pack_model_routing::forms::{CallKind, Finish, ModelHere, Part, RowsChanged, SlotAnswer, SlotDescribed, Terminal};
use pack_model_routing::{port};
use proofs_host::{Vault};
use serde::Serialize;

const FILLER: &str = "score-filler";

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("judge.real_hub_test"), &[b"home"]))
}

/// A filler of `model.slot` that serves one model for `Score` and answers a text, as the hub's own test filler does.
struct Filler {
    declaration: Declaration,
}

fn filler() -> Filler {
    let (describe, serve) = (Name::new("score-filler.describe"), Name::new("score-filler.serve"));
    let mut d = Declaration::new(Name::new(FILLER), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let effect = Name::new("score-filler.request_rows");
    d.effects = vec![EffectDecl { name: effect.clone(), guarded: false }];
    let entry = VerbDecl::write(serve.clone(), form::SLOT_REQUEST, form::SLOT_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &[effect]).filling(port::SLOT, port::SERVE);
    d.verbs = vec![VerbDecl::read(describe.clone(), form::NOTHING, form::SLOT_DESCRIBED).filling(port::SLOT, port::DESCRIBE), entry];
    d.ports_filled = vec![port::SLOT];
    d.grant_asked.powers = [describe, serve].into_iter().collect();
    Filler { declaration: d }
}

impl CompiledBody for Filler {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        postcard::from_bytes::<ActInput>(input).map_err(|_| Refusal::new(Name::new("score-filler.unreadable"), "not the port's form"))?;
        let output = if name.as_str().ends_with(".describe") {
            let here = ModelHere { model: format!("{FILLER}-model"), ready: true, kinds: vec![CallKind::Score] };
            postcard::to_allocvec(&SlotDescribed { models: vec![here], serve_keeps_no_answer: false })
        } else {
            let terminal = Terminal { finish: Finish::Stop, usage: None, model_answered: None, partial: None };
            postcard::to_allocvec(&SlotAnswer::Served { parts: vec![Part::Score { index: 0, score: 0.5 }], terminal })
        };
        Ok(Answer { output: output.expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn put<T: Serialize>(vault: &mut Vault, verb: Name, row: &T) {
    let changed: RowsChanged = vault.owner(verb, row, home());
    assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
}

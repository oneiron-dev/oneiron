//! A pack that fills `hubs.taker` for a kind of its own and RECORDS every call of its entry, outside the vault: the
//! fixture that lets a test count a taker's calls. A count of rows cannot tell a taker that was never called from
//! one whose write was not kept; this record can. It keeps no row.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version, read_input};
use pack_hubs::forms::{Fetched, Taken, names as form};
use pack_hubs::ports;
use std::sync::{Arc, Mutex};

pub const PACK: Name = Name::new("keeper");
pub const KIND: Name = Name::new("keeper.thing");
pub const KEPT: Name = Name::new("keeper.kept");
const TAKE: Name = Name::new("keeper.take");
const FORGET: Name = Name::new("keeper.forget");
const RECORD: Name = Name::new("keeper.record");
const VERSION: Purpose = Purpose::new("keeper.version");

/// Every request the keeper's entry was handed, in the order of the calls.
pub type Calls = Arc<Mutex<Vec<Fetched>>>;

pub struct Keeper(Declaration, Calls);

pub fn keeper(calls: &Calls) -> (Declaration, Keeper) {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: RECORD, guarded: false }];
    d.verbs = vec![
        VerbDecl::write(TAKE, form::FETCHED, form::TAKEN, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: FORGET }, &[RECORD]).filling(ports::TAKER, ports::TAKER_TAKE),
        VerbDecl::write(FORGET, form::NOTHING, form::NOTHING, classes::REVERSIBLE_WORK, Undo::Unstated, &[RECORD]),
    ];
    d.ports_filled = vec![ports::TAKER];
    d.grant_asked.powers = [TAKE].into_iter().collect();
    d.words.purposes = vec![Name::new("keeper.version")];
    (d.clone(), Keeper(d, calls.clone()))
}

/// The version the keeper answers for a content hash.
pub fn version_of(content_hash: &str) -> Id {
    Id::of(VERSION, &[content_hash.as_bytes()])
}

impl CompiledBody for Keeper {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name != &TAKE {
            return Ok(Answer::default());
        }
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).expect("the keeper's entry");
        let fetched: Fetched = postcard::from_bytes(&read_input(verb, &cx.place, input)?.args).expect("the request of hubs.taker.take");
        let taken = Taken { version: version_of(&fetched.content_hash), state: KEPT };
        self.1.lock().expect("the record").push(fetched);
        Ok(Answer { output: postcard::to_allocvec(&taken).expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

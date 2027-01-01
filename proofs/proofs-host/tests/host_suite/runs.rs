//! Run fixtures sign real calls. The Owner approves with a separately enrolled device,
//! so an agent cannot answer a proposal by inheriting the launching machine's key.

use core_gate::core_body::part_b::people::{ENROL_KEY, EnrolKeyArgs};
use core_gate::types::{CallAnswer, CallId, CallReq, Receipt};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::carry::{CarryDecl, CarryLive, Narrowing, RunCut};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, PlaceFrom, Undo, VerbDecl, VerbPattern,
    Version, WorkDecl,
};
use core_people::Presented;
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_secret::{KeyHandle, Keystore};
use proofs_host::openings::{at, plain};
use proofs_host::{Build, Vault};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Clone)]
pub(super) struct Verbs {
    pub form: Name,
    pub effect: Name,
}

impl Verbs {
    fn verb(&self, name: Name, class: Name, undo: Undo) -> VerbDecl {
        VerbDecl::write(
            name,
            self.form.clone(),
            self.form.clone(),
            class,
            undo,
            std::slice::from_ref(&self.effect),
        )
    }

    pub fn entry(&self, name: Name) -> VerbDecl {
        self.verb(name, core_checkin::classes::REVERSIBLE_WORK, Undo::Unstated)
    }

    pub fn send(&self, name: Name) -> VerbDecl {
        self.verb(name, core_checkin::classes::OUTBOUND_SEND, Undo::OneWay)
    }

    pub fn write(&self, name: Name) -> VerbDecl {
        VerbDecl {
            place: PlaceFrom::Input,
            ..self.entry(name)
        }
    }

    pub fn read(&self, name: Name) -> VerbDecl {
        VerbDecl {
            place: PlaceFrom::Input,
            ..VerbDecl::read(name, self.form.clone(), self.form.clone())
        }
    }

    pub fn pack(
        &self,
        pack: Name,
        table: Name,
        work: Name,
        mut verbs: Vec<VerbDecl>,
    ) -> Declaration {
        let mut d = Declaration::new(pack, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds.push(
            KindDecl::new(table.clone(), table, Shape::Table).read_by(ReaderRule::AnyoneInThePlace),
        );
        d.effects.push(EffectDecl {
            name: self.effect.clone(),
            guarded: false,
        });
        verbs.push(VerbDecl {
            callers: Callers::CoreOnly,
            ..self.verb(
                work.clone(),
                core_checkin::classes::STANDING_GRANT_WORK,
                Undo::Unstated,
            )
        });
        d.work.push(WorkDecl::new(work).may_be_taken_again(&[]));
        d.grant_asked.powers = verbs.iter().map(|v| v.name.clone()).collect();
        d.verbs = verbs;
        d
    }
}

pub(super) fn carries(entries: [Name; 2], targets: Vec<VerbPattern>) -> Vec<CarryDecl> {
    entries
        .into_iter()
        .map(|entry| CarryDecl {
            entry,
            targets: targets.clone(),
            live: CarryLive::Run,
            reads_only: false,
        })
        .collect()
}

pub(super) fn read<T: serde::de::DeserializeOwned>(bytes: &[u8], why: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| Refusal::new(core_pack_api::words::INPUT_FRAME, why))
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct StepPlan {
    pub tag: String,
    pub verb: Name,
    pub try_again_first: bool,
    pub repeat_and_write: Option<String>,
    pub wait_inner_key: Option<String>,
    // ActInput omits an absent deadline. Its postcard reader needs the end of the frame.
    pub frame: ActInput,
}

impl StepPlan {
    pub fn new(tag: &str, verb: Name, args: &impl Serialize, place: Place) -> Self {
        Self {
            tag: tag.into(),
            verb,
            try_again_first: false,
            repeat_and_write: None,
            wait_inner_key: None,
            frame: at(place, args),
        }
    }

    pub fn retry(mut self) -> Self {
        self.try_again_first = true;
        self
    }

    pub fn enqueue(&self, step: Name, args: Vec<u8>) -> Answer {
        Answer::default().enqueuing(step, format!("{}-w", self.tag).as_bytes(), args)
    }

    pub fn forward(&self, core: &dyn CoreCalls, place: Option<Place>) -> Forward {
        let bytes = self.frame.encode();
        let narrowing = Narrowing { verbs: None, place };
        let send = || core.forward(&self.verb, &bytes, &narrowing);
        Forward {
            first: send(),
            second: self.repeat_and_write.as_ref().map(|_| send()),
        }
    }
}

pub(super) struct Forward {
    pub first: InnerCall,
    second: Option<InnerCall>,
}

impl Forward {
    #[track_caller]
    pub fn output(&self) -> &[u8] {
        match &self.first {
            InnerCall::Done(bytes) => bytes,
            other => panic!("forward did not complete: {other:?}"),
        }
    }

    #[track_caller]
    pub fn refusal(&self) -> &Refusal {
        refusal(&self.first)
    }

    #[track_caller]
    pub fn second_refusal(&self) -> &Refusal {
        refusal(self.second.as_ref().expect("second forward"))
    }
}

#[track_caller]
pub(super) fn refusal(call: &InnerCall) -> &Refusal {
    match call {
        InnerCall::Refused(r) => r,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

type Call<L> =
    fn(&Mutex<L>, &Name, &ActContext, &dyn View, &[u8], &dyn CoreCalls) -> Result<Answer, Refusal>;

pub(super) struct Body<L> {
    pin: Pin,
    log: Arc<Mutex<L>>,
    call: Call<L>,
}

impl<L> Body<L> {
    pub fn new(decl: &Declaration, log: Arc<Mutex<L>>, call: Call<L>) -> Self {
        Self {
            pin: decl.pin(),
            log,
            call,
        }
    }
}

impl<L> CompiledBody for Body<L> {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        (self.call)(&self.log, name, cx, view, input, core)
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

pub(super) struct Owner {
    keys: Keystore,
    key: KeyHandle,
}

pub(super) struct Run<L> {
    pub vault: Vault,
    pub home: Place,
    pub proj_a: Place,
    pub proj_b: Place,
    log: Arc<Mutex<L>>,
    domain: &'static [u8],
    sequence: u64,
}

impl<L: Default + Send + 'static> Run<L> {
    pub fn open(
        world: Id,
        domain: &'static [u8],
        bridge: (Declaration, Call<L>),
        targets: &[(Declaration, Call<L>)],
        configure: impl FnOnce(&mut Vault),
    ) -> Self {
        let log = Arc::default();
        let mut build = Build::default();
        for (decl, call) in std::iter::once(&bridge).chain(targets) {
            let body = Body::new(decl, Arc::clone(&log), *call);
            build = build.with_pack(decl.clone(), body);
        }
        let mut vault = Vault::open(build);
        configure(&mut vault);
        for (decl, _) in targets {
            vault.install(decl);
        }
        vault.install(&bridge.0);
        let home = Place::whole_world(world);
        let proj_a = vault.start_project("alpha", world);
        let proj_b = vault.start_project("beta", world);
        Self {
            vault,
            home,
            proj_a,
            proj_b,
            log,
            domain,
            sequence: 0,
        }
    }

    pub fn log(&self) -> MutexGuard<'_, L> {
        self.log.lock().expect("run log")
    }

    pub fn enrol_owner(&mut self) -> Owner {
        let mut keys = Keystore::in_memory();
        let person = self.vault.owner_person();
        let vault = self
            .vault
            .host()
            .gate()
            .open_report()
            .expect("open report")
            .vault;
        let key = keys.generate();
        let public = keys.public(&key).expect("owner public key");
        let class = KeyClass::Device;
        let message = possession_message(vault, person, public, class);
        let possession = keys
            .sign(&key, PURPOSE_KEY_POSSESSION, &message)
            .expect("owner possession signature");
        let args = EnrolKeyArgs {
            person,
            key: public,
            class,
            possession: Some(possession),
        };
        let enrol = self
            .vault
            .owner_answer(ENROL_KEY, &args, core_vault::log::log_place());
        self.vault.done_or_confirmed(enrol, &ENROL_KEY);
        Owner { keys, key }
    }

    fn next_call(&mut self) -> CallId {
        self.vault.machine.later(10);
        self.sequence += 1;
        CallId::of(&[self.domain, &self.sequence.to_le_bytes()])
    }

    pub fn owner_call(&mut self, owner: &Owner, verb: Name, args: &impl Serialize) -> CallAnswer {
        let call = self.next_call();
        let challenge = self.vault.host().challenge(call);
        let key = owner.keys.public(&owner.key).expect("public");
        let signature = owner
            .keys
            .sign(
                &owner.key,
                core_people::proof::PURPOSE_CALLER_PROOF,
                &challenge.message(),
            )
            .expect("sign");
        let presented = Presented::Key { key, signature };
        self.vault.host().call(CallReq {
            call,
            verb,
            input: plain(args).encode(),
            presented,
            for_whom: None,
            place: self.home,
        })
    }

    pub fn start_step(
        &mut self,
        key: &KeyHandle,
        verb: Name,
        cut: Option<&RunCut>,
        plan: &impl Serialize,
        place: Place,
    ) -> CallAnswer {
        let call = self.next_call();
        let entry = plain(plan);
        let input = match cut {
            Some(cut) => cut.frame(&entry),
            None => entry.encode(),
        };
        let presented = self.vault.proof_of(call, key);
        self.vault.host().call(CallReq {
            call,
            verb,
            input,
            presented,
            for_whom: None,
            place,
        })
    }

    pub fn receipts_for(&mut self, verb: &Name) -> Vec<Receipt> {
        let mut receipts: Vec<_> = self
            .vault
            .rows_and_reopen()
            .into_iter()
            .filter(|(k, _)| k.table == core_gate::kinds::TABLE_RECEIPT)
            .map(|(_, row)| row.read_in_form::<Receipt>().expect("stored receipt"))
            .filter(|r| r.verb == *verb)
            .collect();
        receipts.sort_by_key(|r| r.at);
        receipts
    }
}

//! `pack.list_catalogue` carries each pack's Grant holder id, so an app can
//! join a receipt's `Pack` actor id to the pack's name. Through a real Gate:
//! a probe pack is installed, its job fires as the pack, and the catalogue
//! entry (also after removal) carries that receipt actor's id.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::classes::REVERSIBLE_WORK;
use core_decls::grant::{HolderKind, pack_holder, powers};
use core_decls::schedule::{JobDecl, When};
use core_gate::core_body::part_a::pack::{
    self as pack_verbs, CatalogueEntry, CatalogueListing, Nothing,
};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Origin, Ports, Receipt, Times};
use core_pack::PackState;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use core_people::Presented;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_secret::Keystore;
use std::sync::Arc;

const PACK: Name = Name::new("probe");
const MARK: Name = Name::new("probe.mark");
const SWEEP: Name = Name::new("probe.sweep");
const KEEP: Name = Name::new("probe.keep");
const FORM: Name = Name::new("probe.form");

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(MARK, MARK, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: KEEP,
        guarded: false,
    }];
    let sweep = VerbDecl::write(
        SWEEP,
        FORM,
        FORM,
        REVERSIBLE_WORK,
        Undo::ByVerb { verb: SWEEP },
        &[KEEP],
    );
    d.verbs = vec![sweep];
    let job = JobDecl::new(
        SWEEP,
        When::Every {
            period_ms: 3_600_000,
        },
    );
    d.jobs = vec![job.under_power(powers::WORK)];
    d.grant_asked.powers.insert(powers::WORK);
    d
}

struct Body;

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *verb != SWEEP {
            return Err(Refusal::new(
                Name::new("probe.no_such_verb"),
                "not a verb of probe",
            ));
        }
        let key = RowKey::new(MARK, b"swept".to_vec());
        let batch = Batch::new().put(Draft::of(key, MARK, cx.place, &cx.actor.id));
        Ok(Answer {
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

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn request(ms: u64, verb: Name, args: Vec<u8>) -> CallReq {
    CallReq {
        call: CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]),
        verb,
        input: ActInput {
            args,
            ..ActInput::default()
        }
        .encode(),
        presented: Presented::OneMachine,
        for_whom: None,
        place: vault_place(),
    }
}

fn done(answer: CallAnswer) -> (Vec<u8>, Receipt) {
    let CallAnswer::Done { output, receipt } = answer else {
        panic!("expected done: {answer:?}")
    };
    (output, receipt)
}

fn owner(gate: &mut Gate, ms: u64, mut req: CallReq) -> CallAnswer {
    req.presented = gate.present_signing_key(req.call, at(ms)).unwrap();
    gate.call(req, at(ms))
}

fn owner_done(gate: &mut Gate, ms: u64, verb: Name, args: Vec<u8>) -> (Vec<u8>, Receipt) {
    done(owner(gate, ms, request(ms, verb, args)))
}

fn installed() -> Gate {
    let bodies: Vec<Arc<dyn CompiledBody + Send + Sync>> =
        vec![Arc::new(Body) as Arc<dyn CompiledBody + Send + Sync>];
    let mut gate = Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: vec![declaration()],
        bodies,
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".into(),
        times: at(1000),
    })
    .unwrap();
    owner_done(
        &mut gate,
        1100,
        core_pack::verbs::INSTALL,
        declaration().encode(),
    );
    let report = gate.tick(at(1110), TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    gate
}

/// One firing of the probe pack's job, through the door the tick fires it
/// through: an act of the pack itself, under the pack's own Grant.
fn pack_receipt(gate: &mut Gate, ms: u64) -> Receipt {
    let args = postcard::to_allocvec(&()).unwrap();
    let req = request(ms, SWEEP, args);
    let work = Id::of(
        Purpose::new("test.app_catalogue_pack_holder_id"),
        &[b"sweep"],
    );
    let origin = Origin::Job {
        pack: PACK,
        job: SWEEP,
        work,
    };
    done(core_gate::call::run(gate, req, origin, at(ms))).1
}

fn catalogue(gate: &mut Gate, ms: u64) -> CatalogueListing {
    let args = postcard::to_allocvec(&Nothing).unwrap();
    let (out, _) = owner_done(gate, ms, pack_verbs::LIST_CATALOGUE, args);
    postcard::from_bytes(&out).unwrap()
}

fn entry(listing: &CatalogueListing) -> &CatalogueEntry {
    listing
        .packs
        .iter()
        .find(|p| p.name == PACK)
        .expect("the probe pack is listed")
}

#[test]
fn catalogue_entry_holder_id_joins_a_pack_receipt_actor() {
    let mut gate = installed();
    let receipt = pack_receipt(&mut gate, 2000);
    assert_eq!(receipt.actor.kind, HolderKind::Pack);
    let listing = catalogue(&mut gate, 2100);
    let entry = entry(&listing);
    assert_eq!(entry.holder_id, receipt.actor.id);
    assert_eq!(entry.holder_id, pack_holder(&entry.name).id);
}

#[test]
fn removed_pack_still_carries_holder_id() {
    let mut gate = installed();
    let receipt = pack_receipt(&mut gate, 2000);
    assert_eq!(receipt.actor.kind, HolderKind::Pack);
    let args = postcard::to_allocvec(&PACK).unwrap();
    owner_done(&mut gate, 2100, core_pack::verbs::REMOVE, args);
    let listing = catalogue(&mut gate, 2200);
    let entry = entry(&listing);
    assert_eq!(entry.state, PackState::Removed);
    assert_eq!(entry.holder_id, pack_holder(&entry.name).id);
    assert_eq!(entry.holder_id, receipt.actor.id);
}

#[test]
fn catalogue_listing_round_trips_with_holder_id_preserved() {
    let mut gate = installed();
    let listing = catalogue(&mut gate, 2000);
    let holder_id = entry(&listing).holder_id;
    assert_eq!(holder_id, pack_holder(&PACK).id);
    // `holder_id` itself is `Serialize + Deserialize` (a postcard round-trip
    // of the bare id), as the host door's form walk requires of every field.
    let id_bytes = postcard::to_allocvec(&holder_id).unwrap();
    let id_back: Id = postcard::from_bytes(&id_bytes).unwrap();
    assert_eq!(id_back, holder_id);
    let bytes = postcard::to_allocvec(&listing).unwrap();
    let back: CatalogueListing = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(back, listing);
    assert_eq!(entry(&back).holder_id, holder_id);
}

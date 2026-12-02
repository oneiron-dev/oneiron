//! The door the guide names for need LADOPT-N1 (part 3, "a heard change": a pack may list the CORE's kinds in
//! `hears`): this pack, with the core's kind of a catalogue row in `hears` and the one job that hears, beside the
//! real `lens`; the Owner brings `lens` to a new version with the core's own verb, and the vault ticks. The test says
//! what the entry is told and whether its own act's view gives the changed row.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, Callers, CompiledBody, CoreCalls, Declaration, HeardChanges, HookOutcome, HookPoint, Pin, TestRun, Undo, VerbDecl, Version};
use proofs_host::{Build, Vault};
use std::sync::{Arc, Mutex};

/// The core's kind of a catalogue row, as the contract names it (`core-pack`, `catalogue.rs`: `KIND_CATALOGUE`).
const CATALOGUE: Name = Name::new("pack.catalogue");
/// The core's verb that brings an installed pack to a new version (`core-pack`, `verbs::UPGRADE`).
const UPGRADE: Name = Name::new("pack.upgrade");
const HEARD: Name = Name::new("lensadopt.heard");

/// This pack's declaration with the hearing added as the guide words it: the kind in `hears`, ONE job that hears
/// under a power the pack asks for itself, and the verb of that name, a write only the core calls.
fn hearing_declaration() -> Declaration {
    let mut d = pack_lens_adoption::declaration();
    d.hears = vec![CATALOGUE];
    d.jobs.push(JobDecl::hearing(HEARD).under_power(HEARD));
    let entry = VerbDecl::write(HEARD, Name::new("lensadopt.form.heard"), Name::new("lensadopt.form.heard_count"), classes::STANDING_GRANT_WORK, Undo::Unstated, &[pack_lens_adoption::EFFECT_ROWS]);
    d.verbs.push(VerbDecl { callers: Callers::CoreOnly, ..entry });
    d.grant_asked.powers.insert(HEARD);
    d
}

/// The pack's own body; the entry that hears writes one line per change it is told: how, the kind, the row's key,
/// and whether its own act's view gives the row.
struct Hearing {
    pin: Pin,
    told: Arc<Mutex<Vec<String>>>,
    inner: pack_lens_adoption::LensAdoptionBody,
}

impl CompiledBody for Hearing {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if *name != HEARD {
            return self.inner.call(name, cx, view, input, core);
        }
        let heard = HeardChanges::read(input)?;
        let mut told = self.told.lock().expect("one writer");
        for change in &heard.changes {
            let read = if view.get(&change.key).is_some() { "readable" } else { "not readable" };
            told.push(format!("{:?} {} {} {read}", change.how, change.kind, String::from_utf8_lossy(&change.key.key)));
        }
        Ok(Answer::default())
    }

    fn hook(&self, hook: &Name, cx: &ActContext, view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        self.inner.hook(hook, cx, view, point)
    }

    fn test_run(&self) -> TestRun {
        self.inner.test_run()
    }
}

/// The real `lens` body under a pin of a later version: what the build holds for the upgrade's candidate.
struct LensLater {
    pin: Pin,
    inner: pack_lens::LensBody,
}

impl CompiledBody for LensLater {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        self.inner.call(name, cx, view, input, core)
    }

    fn hook(&self, hook: &Name, cx: &ActContext, view: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        self.inner.hook(hook, cx, view, point)
    }

    fn test_run(&self) -> TestRun {
        self.inner.test_run()
    }
}

fn lens_later() -> Declaration {
    let mut d = pack_lens::declaration();
    let Version { major, minor, patch } = d.version;
    d.version = Version::new(major, minor, patch + 1);
    d
}

/// LADOPT-N1's door, tried (the guide's part 3: a pack may hear the core's kinds). The install takes the kind, the
/// Owner's `pack.upgrade` of the real lens lands and changes lens' catalogue row, and the entry that hears is told
/// NOTHING: the core tells a row only where the pack's own act's view gives it, and the catalogue is a plain table
/// with no reader rule. This test turns red the day the core tells it; then LADOPT-N1 is withdrawn.
#[test]
fn ladopt_n1_stands_an_entry_that_hears_the_cores_catalogue_kind_is_not_told_of_an_upgrade_of_lens() {
    let told = Arc::new(Mutex::new(Vec::new()));
    let hearing = hearing_declaration();
    let later = lens_later();
    let mut build = Build::default()
        .with_pack(pack_lens::declaration(), pack_lens::body())
        .with_pack(hearing.clone(), Hearing { pin: hearing.pin(), told: told.clone(), inner: pack_lens_adoption::body() });
    // The build holds one declaration per pack; the later version's body is in the build beside it, by its pin.
    build.bodies.push(Arc::new(LensLater { pin: later.pin(), inner: pack_lens::body() }));
    let mut vault = Vault::open(build);
    vault.install(&pack_lens::declaration());
    vault.install(&hearing);
    let (_, refused) = vault.ticks_and_refusals(4);
    assert!(refused.is_empty(), "the install of a pack that hears the core's catalogue kind is taken: {refused:?}");
    let answer = vault.owner_frame(UPGRADE, ActInput { args: later.encode(), ..ActInput::default() }, core_vault::log::log_place());
    vault.done_or_confirmed(answer, &UPGRADE);
    let (receipts, refused) = vault.ticks_and_refusals(8);
    let key = RowKey::new(CATALOGUE, b"lens".to_vec());
    assert!(receipts.iter().any(|receipt| receipt.changed.contains(&key)), "the upgrade changed lens' catalogue row: {receipts:?}");
    assert!(refused.is_empty(), "nothing refused: {refused:?}");
    assert_eq!(*told.lock().expect("one writer"), Vec::<String>::new(), "the entry that hears is told nothing of the changed row");
}

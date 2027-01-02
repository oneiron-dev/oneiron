use crate::names::{op, unit, verb};
use crate::{PACK, body, declaration, gpu};
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Loss;
use core_pack_api::{Callers, CompiledBody, Declaration, FormNames, Quote};

mod chain;
mod fold;
mod held;
mod home_gpu;
mod leak;
mod made_up;
mod meter;
mod offer;
mod permit;
mod rank;
mod spec;

#[test]
fn the_declaration_validates_and_every_form_it_names_is_walked_once() {
    let decl = declaration();
    validate(&decl).expect("the declaration validates");
    assert_eq!(body().pin(), decl.pin());
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    let mut walked = FormNames::default();
    crate::forms(&mut walked);
    walked.against(&decl).expect("one form for each name");
}

/// Money leaves by four verbs, each in one unit, and by none that a person is given by default, that a program may
/// call, or that this pack may do by itself.
#[test]
fn money_leaves_by_four_verbs_and_by_nobodys_default() {
    let decl = declaration();
    let mut paid = Vec::new();
    for verb in decl.verbs.iter().filter(|v| v.money.is_some()) {
        assert!(verb.losses.contains(&Loss::MoneyLeaving));
        let Some(Quote::Input { unit }) = verb.money.as_ref().map(|money| &money.quote) else {
            panic!("{} takes its amount from the frame", verb.name)
        };
        paid.push((verb.name.clone(), unit.clone()));
    }
    let units = [
        (verb::LEASE_RENT_CREDIT_USD, unit::USD_MICRO),
        (verb::LEASE_RENT_CREDIT_JPY, unit::JPY_MICRO),
        (verb::LEASE_RENT_SECONDS, unit::SECOND),
        (verb::LEASE_RENT_CASH_USD, unit::USD_CENT),
    ];
    assert_eq!(paid, units);
    let presets = &decl.words.role_presets;
    let given = |power: &Name| presets.iter().any(|preset| preset.powers.contains(power));
    for name in paid
        .iter()
        .map(|(name, _)| name)
        .chain([&verb::CASH_REQUEST])
    {
        assert!(decl.direct_only.contains(name), "{name}");
        assert!(
            !given(name) && !decl.grant_asked.powers.contains(name),
            "{name}"
        );
    }
    assert!(!given(&verb::LEASE_EXEC));
}

/// The pack fills two operations of its own port, which only the core calls, and leaves every other to a provider.
#[test]
fn a_provider_fills_every_operation_but_the_two_it_tells_back() {
    let decl = declaration();
    let filled: Vec<Name> = decl
        .verbs
        .iter()
        .filter_map(|verb| {
            let fill = verb.fills.as_ref()?;
            assert_eq!(verb.callers, Callers::CoreOnly, "{}", verb.name);
            Some(fill.operation.clone())
        })
        .collect();
    assert_eq!(filled, [op::UP_TOLD, op::EXEC_TOLD]);
}

/// What it asks of the pack `gpu` is a verb that pack has, and none that rents.
#[test]
fn the_verbs_of_gpu_it_names_are_there() {
    let owned = pack_gpu_jobs::declaration();
    for name in gpu::ALL {
        let verb = owned.verbs.iter().find(|verb| verb.name == name);
        let verb = verb.unwrap_or_else(|| panic!("{name} is no verb of gpu"));
        assert!(verb.money.is_none() && name.is_under(&Name::new("gpu")));
    }
    assert!(gpu::ALL.iter().all(|name| !name.is_under(&PACK)));
}

mod installed {
    use super::*;
    use crate::names::{key, words};
    use core_gate::types::CallAnswer;
    use core_pack_api::ActInput;
    use core_pack_api::decls::setting::Value;
    use core_pack_api::rows::scope::Place;
    use proofs_host::models::id;
    use proofs_host::{Build, Vault};

    /// Installed beside the pack `gpu` and a filler of its port, every verb it declares has a body, and a job is not
    /// for a caller.
    #[test]
    fn every_verb_has_a_body_and_a_job_is_nobodys_to_call() {
        let build = Build::default()
            .with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body())
            .with_pack(declaration(), body())
            .with_pack(
                pack_provider_standin::declaration(),
                pack_provider_standin::body(),
            );
        let mut v = Vault::open(build);
        for pack in [
            pack_gpu_jobs::declaration(),
            declaration(),
            pack_provider_standin::declaration(),
        ] {
            v.install(&pack);
        }
        let home = Place::whole_world(id("home"));
        let mut word = |verb: Name, args: Vec<u8>| {
            let frame = ActInput {
                args,
                ..ActInput::default()
            };
            match v.owner_frame(verb, frame, home) {
                CallAnswer::Refused { refusal, .. } => Some(refusal.word),
                _ => None,
            }
        };
        for verb in declaration().verbs {
            // No form but the empty one reads from no bytes.
            assert_ne!(
                word(verb.name.clone(), Vec::new()),
                Some(words::NOT_BUILT),
                "{}",
                verb.name
            );
        }
        assert_eq!(word(verb::LOOP_PLACE, Vec::new()), Some(words::NOT_OWN_ACT));

        // Its loops have nothing to do, off and let in by the Owner, and refuse nothing.
        v.tick_after(300_000);
        v.put_setting(key::ENABLED, Value::Bool(true));
        v.machine.later(300_000);
        let said = v.ticks_and_refusals(1).1;
        assert_eq!(said, Vec::new());
    }
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.1.0 2ba9e541f24ee4067267de4db36d3c17acb041b7af904869b4b83f9803c26959",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

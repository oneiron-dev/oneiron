//! The pack's own tests, run alone: the declaration and what it promises. The pure modules bring their own
//! properties with their bodies; the pack in a real vault is `tests/gpu_jobs/`.

use crate::forms::ScopeLaunch;
use crate::*;
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::{CompiledBody, Declaration, NameTable, NameTables, Reach};

/// The names the core owns that the pack uses: Check-in's classes.
struct TheCore;

impl NameTables for TheCore {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        matches!(table, NameTable::CheckinClass) && classes::ALL.contains(name)
    }
}

/// The promise of the declaration: it validates, its pin is stable and the body's, its bytes read back, and every
/// name it uses is its own or the core's.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()), "one pin, made twice and held by the body");
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&TheCore), Vec::new(), "every class, effect, power and port it names is declared");
    for word in words::ALL {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

/// Seven keys are risky and no other: the machine's switch, its network, the accounts that may be rented under,
/// the wait before a write-off, how long a stopped box keeps its disk, the age of an offer that decides what is
/// placed and what a machine still starts, and the pack that fills the scope.
#[test]
fn seven_keys_are_risky_and_every_other_key_is_normal() {
    let risky: Vec<Name> = declaration().keys.iter().filter(|key| !key.set_by.is_normal()).map(|key| key.name.clone()).collect();
    assert_eq!(risky, keys::RISKY.to_vec());
}

/// What the Gate reads off the declaration: every operation a verb calls is one a port of the pack offers, and
/// answers inside the vault; the two loops are verbs of their own name, reversible work and not one-way, so they
/// run with no ask; an order that opens a network is a send in no role's preset; only the rent can make money
/// leave.
#[test]
fn the_ports_the_loops_the_send_and_the_money_are_declared_as_the_gate_reads_them() {
    let decl = declaration();
    for verb in &decl.verbs {
        for call in &verb.ports {
            let port = decl.ports_offered.iter().find(|port| port.name == call.port).expect("a port of the pack");
            assert_eq!(port.operation(&call.operation).map(|operation| operation.reach), Some(Reach::Inside), "{} calls {}", verb.name, call.operation);
        }
    }
    let verb = |name: &Name| decl.verbs.iter().find(|verb| &verb.name == name).expect("declared");
    for job in &decl.jobs {
        assert!(verb(&job.name).is_write() && !matches!(verb(&job.name).access, core_pack_api::Access::Write { undo: core_pack_api::Undo::OneWay, .. }), "{} runs with no ask", job.name);
        assert!(decl.grant_asked.powers.contains(&job.name), "the pack asks the power of {}", job.name);
    }
    assert!(matches!(&verb(&verbs::ORDER_PLACE_OPEN).access, core_pack_api::Access::Write { class, .. } if class == &classes::OUTBOUND_SEND));
    assert!(decl.words.role_presets.iter().all(|preset| !preset.powers.contains(&verbs::ORDER_PLACE_OPEN)), "an order that opens a network is in no preset");
    let paid: Vec<Name> = decl.verbs.iter().filter(|verb| verb.can_make_money_leave()).map(|verb| verb.name.clone()).collect();
    assert_eq!(paid, vec![verbs::BOX_RENT], "money can leave through a rent alone");
    assert!(verb(&verbs::BOX_RENT).money.is_some(), "and the rent says how its amount and its payer are read");
}

/// A secret leaving: the ask of a launch has these fields and no other. A field added to it fails here, where its
/// author says what it carries.
#[test]
fn the_ask_of_a_launch_names_every_field_and_none_is_a_secret_which_this_test_proves_by_compiling() {
    let ask = ScopeLaunch { key: core_pack_api::base::fingerprint::Id::of(purposes::ATTEMPT_KEY, &[b"a key"]), scope_form: Name::new("a.form"), spec: Vec::new(), args: Vec::new(), request: forms::Request::default(), devices: Vec::new(), cutoff_at: None, require: Vec::new(), network: forms::NETWORK_NONE, outputs: Vec::new() };
    let ScopeLaunch { key: _, scope_form: _, spec: _, args: _, request: _, devices: _, cutoff_at: _, require: _, network: _, outputs: _ } = ask;
}

//! The pack's own tests, run alone: the declaration and the pure parts. The pack in a real vault is `tests/plan/`.

use crate::*;
use core_pack::validate;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::{CompiledBody, Declaration, NameTable, NameTables};

/// The names the pack uses that it does not declare: Check-in's classes, Grant's read power, and the two verbs of
/// other packs its nested calls reach.
struct TheCore;

impl NameTables for TheCore {
    fn holds(&self, table: NameTable, name: &Name) -> bool {
        match table {
            NameTable::CheckinClass => classes::ALL.contains(name),
            NameTable::Power => [core_pack_api::decls::grant::powers::READ, leans_on::TASKS_CREATE, leans_on::TASKS_GET, leans_on::DISPATCH_SPAWN, leans_on::AGENTDEF_GET].contains(name),
            _ => false,
        }
    }
}

/// The promise of the declaration: it validates, its pin is stable and the body's, its bytes read back, and every
/// name it uses is its own, the core's, or a verb of a pack it leans on.
#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_resolves() {
    let decl = declaration();
    validate(&decl).expect("the work-planning pack's declaration validates");
    assert_eq!((declaration().pin(), body().pin()), (decl.pin(), decl.pin()), "one pin, made twice and held by the body");
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    assert_eq!(decl.unresolved(&TheCore), Vec::new(), "every class, effect, power and port it names is declared");
    for word in words::ALL.iter().chain(receipts::ALL) {
        assert!(word.is_under(&PACK), "{word} sits under the pack's name");
    }
}

/// Sentence 9, its last clause: a secret leaving and the owner locked out. The declaration has no verb that
/// leaves the Store (no port, no request, no guarded effect, no money of its own), the pack mints no project and
/// gives no Grant (it calls no verb of the core), and it has no job and hears nothing.
#[test]
fn the_declaration_has_no_verb_that_leaves_the_store_and_calls_nothing_that_mints_a_project_or_gives_a_grant() {
    let decl = declaration();
    assert!(decl.ports_offered.is_empty() && decl.ports_filled.is_empty() && decl.requests == Default::default(), "no port and no outside request");
    assert!(decl.jobs.is_empty() && decl.hears.is_empty() && decl.hooks.is_empty() && decl.work.is_empty());
    for verb in &decl.verbs {
        assert!(verb.ports.is_empty() && verb.money.is_none() && verb.on_outcome.is_none() && !verb.reads_recipients, "{} stays inside the vault", verb.name);
        assert!(verb.effects.iter().all(|effect| effect == &EFFECT_ROWS), "{} reaches the pack's rows and nothing guarded", verb.name);
        assert!(matches!(&verb.access, core_pack_api::Access::Read) || matches!(&verb.access, core_pack_api::Access::Write { class, .. } if class == &classes::REVERSIBLE_WORK), "{} is a read or reversible work", verb.name);
    }
    // What its own Grant asks: the read, four verbs of the three packs it leans on, and its own three a workflow's run nests, and the first half of a launch.
    let asked: Vec<&str> = decl.grant_asked.powers.iter().map(Name::as_str).collect();
    assert_eq!(asked, ["agentdef.get", "dispatch.spawn", "memory.read", "plan.apply", "plan.cut", "plan.launch", "plan.launch.open", "tasks.create", "tasks.get"]);
}

/// The promise of the keys: one is risky, the threshold of the wide launch, and every key is one the body reads.
#[test]
fn only_the_wide_launchs_threshold_is_risky_and_every_default_is_todays_value() {
    use core_pack_api::decls::setting::SetBy;
    let decl = declaration();
    let risky: Vec<&str> = decl.keys.iter().filter(|key| key.set_by == SetBy::Risky).map(|key| key.name.as_str()).collect();
    assert_eq!(risky, [keys::WIDE_ABOVE.as_str()]);
    let defaults: Vec<(&str, Option<i64>)> = decl.keys.iter().map(|key| (key.name.as_str(), key.default.as_int())).collect();
    assert_eq!(
        defaults,
        [
            ("plan.wide_above", Some(1_000)),
            ("plan.solo_floor", Some(700)),
            ("plan.solo_margin", Some(50)),
            ("plan.big_plan_width", Some(16)),
            ("plan.shape.prior_runs", Some(2)),
            ("plan.shape.prior_mean", Some(650)),
            ("plan.shape.models_max", Some(32)),
            ("plan.market.bounty_share", Some(200)),
            ("plan.ref_bytes_max", Some(256)),
            ("plan.cut.line_bytes_max", Some(2_000)),
            ("plan.cut.brief_bytes_max", Some(8_000)),
            ("plan.cut.read_first_max", Some(16)),
        ]
    );
}

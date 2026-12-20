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
            NameTable::Power => [core_pack_api::decls::grant::powers::READ, leans_on::TASKS_CREATE, leans_on::TASKS_GET, leans_on::TASKS_FINISH, leans_on::DISPATCH_SPAWN, leans_on::AGENTDEF_GET].contains(name),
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
        assert!(verb.ports.is_empty() && verb.on_outcome.is_none() && !verb.reads_recipients, "{} stays inside the vault", verb.name);
        // No verb of the pack declares money today. For `plan.launch` and `plan.workflow.run` this records a GAP
        // against the brief's section 2 (money leaving, a quote and a payer), not a promise: the core settles a
        // quote's hold as spent and refuses a loss with no quote, so a declared launch was charged beside every
        // child's own call. It stands until one hold for a root of work (the need G55).
        assert!(verb.money.is_none() && verb.losses.is_empty(), "{} declares no money and no loss", verb.name);
        assert!(verb.effects.iter().all(|effect| effect == &EFFECT_ROWS), "{} reaches the pack's rows and nothing guarded", verb.name);
        assert!(matches!(&verb.access, core_pack_api::Access::Read) || matches!(&verb.access, core_pack_api::Access::Write { class, .. } if class == &classes::REVERSIBLE_WORK), "{} is a read or reversible work", verb.name);
    }
    // What its own Grant asks: the read, five verbs of the three packs it leans on, and its own three a workflow's run nests, and the first half of a launch.
    let asked: Vec<&str> = decl.grant_asked.powers.iter().map(Name::as_str).collect();
    assert_eq!(asked, ["agentdef.get", "dispatch.spawn", "memory.read", "plan.apply", "plan.cut", "plan.launch", "plan.launch.open", "tasks.create", "tasks.finish", "tasks.get"]);
}

/// The promise of the keys: one is risky, the threshold of the wide launch, and every key is one the body reads.
#[test]
fn only_the_wide_launchs_threshold_is_risky_and_every_default_is_todays_value() {
    use core_pack_api::decls::setting::SetBy;
    let decl = declaration();
    // Check the pack's own keys; the verb keys are tested separately.
    let owner_open: std::collections::BTreeSet<_> = decl
        .verbs
        .iter()
        .filter_map(|v| core_pack_api::decls::grant::owner_open_key(v.name.as_str()))
        .collect();
    let own_keys: Vec<_> = decl
        .keys
        .iter()
        .filter(|k| !owner_open.contains(&k.name))
        .collect();
    let risky: Vec<&str> = own_keys
        .iter()
        .filter(|key| key.set_by == SetBy::Risky)
        .map(|key| key.name.as_str())
        .collect();
    assert_eq!(risky, [keys::WIDE_ABOVE.as_str()]);
    let defaults: Vec<(&str, Option<i64>)> = own_keys
        .iter()
        .map(|key| (key.name.as_str(), key.default.as_int()))
        .collect();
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

/// A verb names an undo only where a verb truly brings the earlier state back. A vote is not taken back (a first
/// vote cannot be removed, and none is replaced once the pick stands) and a saved revision is not unsaved (the first
/// revision has none before it, and a save adds a revision, it never removes one): both name no way.
#[test]
fn a_verb_names_an_undo_only_where_a_verb_brings_the_earlier_state_back() {
    let decl = declaration();
    let undo_of = |verb: &Name| match &decl.verbs.iter().find(|decl| &decl.name == verb).expect("a verb of the pack").access {
        core_pack_api::Access::Write { undo, .. } => undo.clone(),
        core_pack_api::Access::Read => panic!("{verb} is a write"),
    };
    for verb in [verbs::TEAM_VOTE, verbs::WORKFLOW_SAVE, verbs::TEAM_SUBMIT, verbs::TEAM_RECORD, verbs::TEAM_START, verbs::APPLY, verbs::LAUNCH, verbs::LAUNCH_OPEN, verbs::WORKFLOW_RUN, verbs::WITHDRAW] {
        assert_eq!(undo_of(&verb), core_pack_api::Undo::Unstated, "{verb} names no way back");
    }
    // A cut that was not applied is closed by its withdraw.
    assert_eq!(undo_of(&verbs::CUT), core_pack_api::Undo::ByVerb { verb: verbs::WITHDRAW });
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.3.0 a651c2715bfa27bcf93dd6ab9e9969060260b003c944620305affc79f2cb8e88",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

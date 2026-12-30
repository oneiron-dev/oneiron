//! The suggestions from `notes.create` have the same scope and order as `notes.kind.list`.

mod laboratory;

use core_pack_api::decls::grant::{Holder, Reach, powers};
use laboratory::{Notes, Who, kind, note};
use pack_notes::forms::{KindNamed, KindSeen, Nothing};
use pack_notes::note_kinds::{Level, SHIPPED_KINDS};
use pack_notes::{verbs, words};
use proofs_host::refused;

fn register(n: &mut Notes, name: &str) -> KindNamed {
    n.call(None, verbs::KIND_REGISTER, &kind(name, Level::Vault))
}

#[track_caller]
fn list_and_refusal(n: &mut Notes, who: Who) -> (Vec<String>, String) {
    let kinds: Vec<KindSeen> = n.call(who, verbs::KIND_LIST, &Nothing {});
    let names = kinds.into_iter().map(|entry| entry.kind).collect();
    let args = note("reserch", "Plan", "Questions");
    let refusal = refused(match who {
        Some(person) => n.v.call_as(&person.key, verbs::CREATE, &args, n.at),
        None => n.v.owner_answer(verbs::CREATE, &args, n.at),
    });
    assert_eq!(refusal.word, words::KIND_UNKNOWN);
    assert!(refusal.why.contains("notes.kind.list"), "{}", refusal.why);
    (names, refusal.why)
}

#[track_caller]
fn refusal_with_full_list(n: &mut Notes, who: Who) -> String {
    let (names, why) = list_and_refusal(n, who);
    let expected = format!("In force: {} (notes.kind.list", names.join(", "));
    assert!(why.contains(&expected), "{why}");
    why
}

#[test]
fn unknown_kind_refusal_for_agent_lists_kinds_in_force_and_omits_register_verb() {
    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    register(&mut n, "brief");
    let retired = register(&mut n, "retired");
    let _: KindNamed = n.call(None, verbs::KIND_ARCHIVE, &retired);
    let agent = n.v.let_in_agent("Scribe", None);
    n.v.name_agent(agent.person);
    n.v.give(
        Holder::person(agent.person),
        None,
        &[verbs::CREATE, verbs::KIND_LIST, powers::READ],
        Reach::At(n.at),
    );

    let why = refusal_with_full_list(&mut n, Some(agent));
    for (name, _) in SHIPPED_KINDS {
        assert!(why.contains(name), "{why}");
    }
    assert!(why.contains("brief"));
    assert!(!why.contains("retired"));
    let guidance = "A new kind is registered by a person, or by a pack under its own name.";
    assert!(why.ends_with(guidance), "{why}");
    assert!(!why.contains("notes.kind.register"));
}

#[test]
fn unknown_kind_refusal_for_human_names_register_verb_and_matches_kind_list() {
    let mut n = Notes::open();
    let member = n.v.let_in("Bea", Some(n.at));
    for who in [None, Some(member)] {
        let why = refusal_with_full_list(&mut n, who);
        assert!(why.ends_with("Register a new kind with notes.kind.register."));
    }
}

#[test]
fn unknown_kind_refusal_respects_project_isolation_and_sight() {
    let mut n = Notes::open();
    n.v.never_ask_for_reversible_work();
    let world = core_vault::log::log_place().world;
    let acme = n.v.start_project("Acme", world);
    let birch = n.v.start_project("Birch", world);
    n.at = acme;
    register(&mut n, "acme_only");
    n.at = birch;
    register(&mut n, "birch_only");

    let projects = [
        (acme, "acme_only", "birch_only"),
        (birch, "birch_only", "acme_only"),
    ];
    for (at, here, away) in projects {
        n.at = at;
        let member = n.v.let_in(here, Some(at));
        n.v.seat_on_project(at, member.person);
        for who in [None, Some(member)] {
            let why = refusal_with_full_list(&mut n, who);
            assert!(why.contains(here), "{why}");
            assert!(!why.contains(away), "{why}");
        }
    }
}

#[test]
fn unknown_kind_refusal_caps_listed_names_at_32_with_more_count() {
    let mut n = Notes::open();
    for i in 1..=30 {
        register(&mut n, &format!("k{i:02}"));
    }
    let (mut names, why) = list_and_refusal(&mut n, None);
    assert_eq!(names.len(), 37);
    names.sort();
    let listed = names[..32].join(", ");
    let expected = format!("In force: {listed}, and 5 more (notes.kind.list");
    assert!(why.contains(&expected), "{why}");
    for omitted in &names[32..] {
        assert!(!why.contains(omitted), "{why}");
    }
}

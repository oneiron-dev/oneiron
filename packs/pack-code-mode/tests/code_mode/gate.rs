//! The sentences of the gate (brief code-mode, section 6) that the core carries today, each a test named for the
//! clause it proves; and the four every pack owes.

use super::*;

#[test]
fn probe_what_a_nested_call_is_handed() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let _: PutOutput = vault.owner(notes::PUT, &PutArgs { text: "a heron at the pond".into() }, home());
    let answer = vault.owner_answer(verbs::EXECUTE, &program("list\nfind heron\nput a second heron\ncall pack.switch_off", &[notes::LIST, notes::FIND, notes::PUT, Name::new("pack.switch_off")]), home());
    println!("{answer:?}");
    let member = vault.let_in("member-0001", Some(home()));
    let answer = vault.call_as(&member.key, verbs::EXECUTE, &program("list\nfind heron\nput a third heron\ncall pack.switch_off", &[notes::LIST, notes::FIND, notes::PUT, Name::new("pack.switch_off")]), home());
    println!("{answer:?}");
    for r in receipts(&mut vault) { println!("{} {:?} actor={:?} outer={:?} under={:?} word={:?}", r.verb, r.end, r.actor, r.outer, r.under, r.word); }
    panic!("probe");
}

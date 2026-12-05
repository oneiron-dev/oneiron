//! Need G50, the install's side: the keeper port a kind of the core's names resolves to exactly ONE installed pack,
//! by its pin. A second filler is refused by word, at a build and at an install; an upgrade of the filler keeps the
//! port; a pack's own kind never names a keeper port.

use crate::tests::core;
use crate::{check_install, open_tables_with, put_together, validate, words};
use core_base::register::{Name, Refusal};
use core_pack_api::{BodyForm, Declaration, PortDecl, Version};
use core_rows::conversation::{OPERATION_CREATE_ONCE, PORT_CONVERSATION_KEEPER, TABLE_TURN};
use core_rows::store::{KeeperPort, KindDecl, Shape};

fn n(s: &'static str) -> Name {
    Name::new(s)
}

fn keeper_port() -> KeeperPort {
    KeeperPort { port: PORT_CONVERSATION_KEEPER, operation: OPERATION_CREATE_ONCE }
}

/// The core with a kept kind and the port that keeps it, as Memory and the Gate declare them.
fn core_with_a_kept_kind() -> Declaration {
    let mut d = core();
    d.kinds.push(KindDecl { keeper_port: Some(keeper_port()), ..KindDecl::new(TABLE_TURN, TABLE_TURN, Shape::Table) });
    d.ports_offered.push(PortDecl::new(PORT_CONVERSATION_KEEPER, TABLE_TURN, TABLE_TURN));
    d
}

fn filler(name: &'static str, version: Version) -> Declaration {
    let mut d = Declaration::new(n(name), version);
    d.body = BodyForm::Compiled;
    d.ports_filled = vec![PORT_CONVERSATION_KEEPER];
    d
}

fn word_of<T>(result: Result<T, Refusal>) -> Name {
    result.err().map(|refusal| refusal.word).expect("refused")
}

/// One filler is the keeper, by its pin; two are refused by word at a build, the second is refused at an install
/// and left out at an open (the vault still opens with the first); a build with no filler has no keeper.
#[test]
fn g50_the_keeper_port_resolves_to_one_filler_and_a_second_is_refused() {
    let core = core_with_a_kept_kind();
    let talk = filler("talk", Version::new(1, 0, 0));
    let tables = put_together(&core, std::slice::from_ref(&talk)).expect("one filler");
    assert_eq!(tables.keeper_of(&PORT_CONVERSATION_KEEPER), Some(&talk.pin()));
    let other = filler("chatter", Version::new(1, 0, 0));
    assert_eq!(word_of(put_together(&core, &[talk.clone(), other.clone()])), words::KEEPER_PORT_FILLED_TWICE);
    assert_eq!(word_of(check_install(&tables, &other)), words::KEEPER_PORT_FILLED_TWICE);
    let (opened, left_out) = open_tables_with(&core, std::slice::from_ref(&talk), std::slice::from_ref(&other), &[]).expect("the vault opens");
    assert_eq!(opened.keeper_of(&PORT_CONVERSATION_KEEPER), Some(&talk.pin()));
    assert_eq!(left_out.iter().map(|(pin, refusal)| (pin.name.clone(), refusal.word.clone())).collect::<Vec<_>>(), vec![(n("chatter"), words::KEEPER_PORT_FILLED_TWICE)]);
    assert_eq!(put_together(&core, &[]).expect("no filler").keeper_of(&PORT_CONVERSATION_KEEPER), None, "no keeper: the kinds stay unwritten");
}

/// An upgrade of the keeper (a new pin under the same name) keeps the port: the install is not refused as a second
/// filler, and the build with the newer version names its pin.
#[test]
fn g50_an_upgrade_of_the_keeper_keeps_the_port_at_its_new_pin() {
    let core = core_with_a_kept_kind();
    let first = filler("talk", Version::new(1, 0, 0));
    let tables = put_together(&core, std::slice::from_ref(&first)).expect("one filler");
    let later = filler("talk", Version::new(1, 1, 0));
    check_install(&tables, &later).expect("the same pack's newer pin is no second filler");
    let upgraded = put_together(&core, std::slice::from_ref(&later)).expect("the upgraded build");
    assert_eq!(upgraded.keeper_of(&PORT_CONVERSATION_KEEPER), Some(&later.pin()));
    assert_ne!(later.pin(), first.pin());
}

/// A keeper port is the core's alone to set: a pack's kind that names one is refused, whatever port it names.
#[test]
fn g50_a_packs_kind_that_names_a_keeper_port_is_refused() {
    let mut d = filler("talk", Version::new(1, 0, 0));
    d.kinds = vec![KindDecl { keeper_port: Some(keeper_port()), ..KindDecl::new(n("talk.turn"), n("talk.turn"), Shape::Table) }];
    assert_eq!(word_of(validate(&d)), words::KEEPER_PORT_CORE_ONLY);
}

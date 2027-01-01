//! Need G50, the install's side: the keeper port a kind of the core's names resolves to exactly ONE installed pack,
//! by its pin. A second filler is refused by word, at a build and at an install; an upgrade of the filler keeps the
//! port; a pack's own kind never names a keeper port.

use crate::tests::{core, n, refused_with};
use crate::{check_install, open_tables_with, put_together, words};
use core_pack_api::{BodyForm, Declaration, PortDecl, Version};
use core_rows::conversation::{OPERATION_CREATE_ONCE, PORT_CONVERSATION_KEEPER, TABLE_TURN};
use core_rows::store::{KeeperPort, KindDecl, Shape};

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

fn filler(name: &'static str) -> Declaration {
    let mut d = Declaration::new(n(name), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.ports_filled = vec![PORT_CONVERSATION_KEEPER];
    d
}

#[test]
fn g50_the_keeper_port_resolves_to_one_filler_and_a_second_is_refused() {
    let core = core_with_a_kept_kind();
    let talk = filler("talk");
    let tables = put_together(&core, std::slice::from_ref(&talk)).expect("one filler");
    assert_eq!(tables.keeper_of(&PORT_CONVERSATION_KEEPER), Some(&talk.pin()));
    let other = filler("chatter");
    refused_with(put_together(&core, &[talk.clone(), other.clone()]), words::KEEPER_PORT_FILLED_TWICE);
    refused_with(check_install(&tables, &other), words::KEEPER_PORT_FILLED_TWICE);
    let (opened, left_out) = open_tables_with(&core, std::slice::from_ref(&talk), std::slice::from_ref(&other), &[]).expect("the vault opens");
    assert_eq!(opened.keeper_of(&PORT_CONVERSATION_KEEPER), Some(&talk.pin()));
    assert_eq!(left_out.len(), 1);
    assert_eq!(left_out[0].0, other.pin());
    assert_eq!(left_out[0].1.word, words::KEEPER_PORT_FILLED_TWICE);
    assert_eq!(put_together(&core, &[]).expect("no filler").keeper_of(&PORT_CONVERSATION_KEEPER), None, "no keeper: the kinds stay unwritten");
}

//! Need G1, the install's side: what a declaration may say of the port operations its verbs fill.

use crate::tests::core;
use crate::{put_together, validate, words};
use core_base::register::{Name, Refusal};
use core_pack_api::{BodyForm, Callers, Declaration, PortDecl, PortOperation, Reach, Undo, VerbDecl, Version};

fn n(s: &'static str) -> Name {
    Name::new(s)
}

/// The pack that offers the port, with two operations inside.
fn board() -> Declaration {
    let mut d = Declaration::new(n("board"), Version::new(1, 0, 0));
    let inside = |name: Name| PortOperation::new(name, Reach::Inside, n("board.form"), n("board.form"));
    d.ports_offered = vec![PortDecl::new(n("board.platform"), n("board.form"), n("board.form")).with(inside(n("board.platform.encode"))).with(inside(n("board.platform.post")))];
    d
}

fn entry(name: &'static str, operation: &'static str) -> VerbDecl {
    VerbDecl::write(n(name), n("alpha.form"), n("alpha.form"), n("checkin.class.reversible_work"), Undo::OneWay, &[n("alpha.keep")]).filling(n("board.platform"), n(operation))
}

/// A pack that fills both operations, each with one entry.
fn alpha() -> Declaration {
    let mut d = Declaration::new(n("alpha"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![core_pack_api::EffectDecl { name: n("alpha.keep"), guarded: false }];
    d.verbs = vec![entry("alpha.encode", "board.platform.encode"), entry("alpha.post", "board.platform.post")];
    d.ports_filled = vec![n("board.platform")];
    d
}

fn word_of<T>(result: Result<T, Refusal>) -> Name {
    result.err().map(|refusal| refusal.word).expect("the declaration is refused")
}

/// The install's promise for need G1: a pack that fills a port says so twice, once in the list of ports it fills
/// and once on the verb that is the entry for each operation; the entry is a verb only the core calls. A
/// declaration that breaks one of these is refused with a word, and so is a line that names a filler or an
/// operation the port does not declare. The filler stands in the build before the pack that offers the port.
#[test]
fn g1_a_verb_that_fills_a_port_operation_is_an_entry_of_a_port_its_pack_lists() {
    validate(&alpha()).expect("two entries, one for each operation");
    let waiting = put_together(&core(), &[alpha()]).expect("the port's pack is not here: the filler waits for it").waiting;
    assert!(!waiting.is_empty() && waiting.iter().all(|w| w.name == n("board.platform")), "{waiting:?}");
    assert!(put_together(&core(), &[alpha(), board()]).expect("both are here").waiting.is_empty());

    let mut open = alpha();
    open.verbs[0].callers = Callers::HoldersOfPower;
    assert_eq!(word_of(validate(&open)), words::FILLER_ENTRY, "an entry others may call by its name");
    let mut unlisted = alpha();
    unlisted.ports_filled.clear();
    assert_eq!(word_of(validate(&unlisted)), words::FILLER_ENTRY, "a port the pack does not say it fills");
    let mut twice = alpha();
    twice.verbs[1].fills = twice.verbs[0].fills.clone();
    assert_eq!(word_of(validate(&twice)), words::DECLARED_TWICE, "two entries for one operation");
    let mut hears = alpha();
    hears.verbs[1].on_outcome = Some(n("alpha.encode"));
    assert_eq!(word_of(validate(&hears)), words::FILLER_ENTRY, "an entry that fills is not the entry that hears an outcome");
    let mut names_a_filler = alpha();
    names_a_filler.verbs[0].fills = names_a_filler.verbs[0].fills.clone().map(|line| line.filled_by(n("alpha")));
    assert_eq!(word_of(validate(&names_a_filler)), words::FILLER_ENTRY, "a line of a declaration names no filler");
    let mut wrong_operation = alpha();
    wrong_operation.verbs[1].fills = Some(core_pack_api::PortCall::new(n("board.platform"), n("board.platform.psot")));
    assert_eq!(word_of(put_together(&core(), &[wrong_operation, board()])), words::NO_SUCH_OPERATION, "an operation the port does not declare");
}

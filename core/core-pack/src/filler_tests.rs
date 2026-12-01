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

/// The lead's mend of need G1: an operation that leaves the vault is filled by a host. An entry of a pack that says
/// it fills one is refused at the install with the filler's word, whether the port's pack is in the build already
/// or the port is the pack's own.
#[test]
fn g1_an_entry_that_fills_an_operation_that_leaves_the_vault_is_refused() {
    let mut leaving = board();
    leaving.ports_offered[0] = leaving.ports_offered[0].clone().with(PortOperation::new(n("board.platform.send"), Reach::EffectOutside, n("board.form"), n("board.form")));
    let mut outside = alpha();
    outside.verbs[1].fills = Some(core_pack_api::PortCall::new(n("board.platform"), n("board.platform.send")));
    assert_eq!(word_of(put_together(&core(), &[outside.clone(), leaving.clone()])), words::FILLER_ENTRY, "an operation of another pack's port that leaves");
    put_together(&core(), &[alpha(), leaving.clone()]).expect("the entries for the operations inside stand");
    let mut own = leaving;
    own.name = n("board");
    own.body = BodyForm::Compiled;
    own.ports_filled = vec![n("board.platform")];
    own.verbs = vec![VerbDecl::read(n("board.send"), n("board.form"), n("board.form")).filling(n("board.platform"), n("board.platform.send"))];
    assert_eq!(word_of(validate(&own)), words::FILLER_ENTRY, "an operation of the pack's own port that leaves");
}

/// Need G2, the install's side: a pack declares at most one job that hears, only beside a kind it hears, and the
/// verb of that job's name is an entry only the core calls; a verb of the class of such entries is one too. A job
/// that hears and is not wanted once in the vault is refused by Schedule's own check.
#[test]
fn g2_the_job_that_hears_has_one_entry_only_the_core_calls() {
    use core_decls::schedule::JobDecl;
    let entry = |name: &'static str| VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(n(name), n("alpha.form"), n("alpha.form"), n("checkin.class.standing_grant_work"), Undo::Unstated, &[n("alpha.keep")]) };
    let hearing = || {
        let mut d = Declaration::new(n("alpha"), Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![core_rows::store::KindDecl::new(n("alpha.note"), n("alpha.note"), core_rows::store::Shape::Table)];
        d.effects = vec![core_pack_api::EffectDecl { name: n("alpha.keep"), guarded: false }];
        d.hears = vec![n("alpha.note")];
        d.verbs = vec![entry("alpha.heard")];
        d.jobs = vec![JobDecl::hearing(n("alpha.heard"))];
        d
    };
    validate(&hearing()).expect("one job that hears, its entry, a kind");
    // The second reading of need G2: a change is told with no ask, which a pack's own work has only while it is
    // reversible work. An entry that hears and declares itself one-way is refused at the install, with the word.
    let mut one_way = hearing();
    one_way.verbs[0] = VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(n("alpha.heard"), n("alpha.form"), n("alpha.form"), n("checkin.class.standing_grant_work"), Undo::OneWay, &[n("alpha.keep")]) };
    assert_eq!(word_of(validate(&one_way)), words::HEARING_ENTRY, "an entry that hears and declares itself one-way");
    assert_eq!(put_together(&core(), &[hearing()]).expect("it builds").hears.get(&n("alpha")), Some(&vec![n("alpha.note")]), "the tables keep what each pack hears");
    let mut open = hearing();
    open.verbs[0].callers = Callers::HoldersOfPower;
    assert_eq!(word_of(validate(&open)), words::HEARING_ENTRY, "an entry others may call");
    let mut deaf = hearing();
    deaf.hears.clear();
    assert_eq!(word_of(validate(&deaf)), words::HEARING_ENTRY, "a job that hears beside no kind");
    let mut no_entry = hearing();
    no_entry.verbs.clear();
    assert_eq!(word_of(validate(&no_entry)), words::HEARING_ENTRY, "no verb of the job's name");
    let mut other_class = hearing();
    other_class.verbs[0] = VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(n("alpha.heard"), n("alpha.form"), n("alpha.form"), n("checkin.class.reversible_work"), Undo::OneWay, &[n("alpha.keep")]) };
    assert_eq!(word_of(validate(&other_class)), words::HEARING_ENTRY, "an entry that hears and names another class");
    let mut two = hearing();
    two.verbs.push(entry("alpha.heard_too"));
    two.jobs.push(JobDecl::hearing(n("alpha.heard_too")));
    assert_eq!(word_of(validate(&two)), words::HEARING_ENTRY, "two jobs that hear");
    let mut everywhere = hearing();
    everywhere.jobs[0].runs_on = core_decls::schedule::RunsOn::EveryMachine;
    assert_eq!(word_of(validate(&everywhere)), core_schedule::words::BAD_DECLARATION, "a job that hears on every machine");
}

/// A kind whose reader rule does not fit its shape is refused where declarations are validated, with a word: a
/// plain table may declare a rule; a record that Memory keeps may not, and "the subject and the Owner" fits no kind.
#[test]
fn a_kind_whose_reader_rule_does_not_fit_its_shape_is_refused_with_a_word() {
    use core_rows::store::{KindDecl, ReaderRule, Shape};
    let with = |kind: KindDecl| {
        let mut d = Declaration::new(n("alpha"), Version::new(1, 0, 0));
        d.kinds = vec![kind];
        d
    };
    validate(&with(KindDecl::new(n("alpha.note"), n("alpha.note"), Shape::Table).read_by(ReaderRule::AnyoneInThePlace))).expect("a plain table declares a reader rule");
    let record = KindDecl::new(n("alpha.memo"), core_rows::memory::TABLE_RECORD, Shape::Record).read_by(ReaderRule::AnyoneInThePlace);
    assert_eq!(word_of(validate(&with(record))), words::READER_RULE_UNFIT, "a record declares a reader rule");
    let subject = KindDecl::new(n("alpha.note"), n("alpha.note"), Shape::Table).read_by(ReaderRule::SubjectAndOwner);
    assert_eq!(word_of(validate(&with(subject))), words::READER_RULE_UNFIT, "the rule that fits no kind yet");
}

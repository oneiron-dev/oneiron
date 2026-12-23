//! A small test pack that FILLS the port `queue.check`: the pack `checker`. It answers Pass for every tree but
//! those a test marked red, binds its answer to the request's tree and inputs, and counts how often it ran for
//! each tree and phase, so that a test can say "no check ran twice". Its entry is a write (it counts), so it
//! declares that its answer is not kept: the answer carries the check's log.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PlaceFrom, Undo, VerbDecl, Version};
use pack_merge_queue::forms::{CheckAnswer, CheckOutcome, CheckPhase, CheckRequest, Fence, NamedOutput};
use pack_merge_queue::port;

pub const PACK: Name = Name::new("checker");
pub const CHECK: Name = Name::new("checker.check");
pub const MARK_RED: Name = Name::new("checker.mark_red");
pub const RUNS: Name = Name::new("checker.runs");
/// Marks a tree as one whose check passes and says that a person must see it: a public name was removed.
pub const MARK_FOR_A_PERSON: Name = Name::new("checker.mark_for_a_person");
const FOR_A_PERSON: Name = Name::new("checker.for_a_person");
/// Marks a tree whose SLOW check fails while its fast check passes.
pub const MARK_SLOW_RED: Name = Name::new("checker.mark_slow_red");
const SLOW_RED: Name = Name::new("checker.slow_red");
/// Says whether the check of a tree is still undecided: while it is, the filler answers "no verdict".
pub const SET_UNDECIDED: Name = Name::new("checker.set_undecided");
const UNDECIDED: Name = Name::new("checker.undecided");
/// Says how many critics accept a tree: the filler answers that count as its accepting votes.
/// The SLOW check of a tree has not decided, while its fast check decides: `(tree, flag)`.
pub const SET_SLOW_UNDECIDED: Name = Name::new("checker.set_slow_undecided");
const SLOW_UNDECIDED: Name = Name::new("checker.slow_undecided");
pub const SET_ACCEPTS: Name = Name::new("checker.set_accepts");
const ACCEPTS: Name = Name::new("checker.accepts");
/// Marks a tree whose check answers the count it was told, however many votes the request asked for.
pub const SET_OVERCLAIMS: Name = Name::new("checker.set_overclaims");
const OVERCLAIMS: Name = Name::new("checker.overclaims");
/// The reason this filler gives for such a tree.
pub const REMOVED_NAME: &str = "removed_public_name:stand_in.old_name";
const RED: Name = Name::new("checker.red");
const RAN: Name = Name::new("checker.ran");
const ROWS: Name = Name::new("checker.rows");
/// The one named output every check of this filler leaves, with the tree's short id after its bytes.
pub const OUTPUT_NAME: &str = "statements";
/// The check that reads the base's list through `queue.contract.output` before it answers.
pub const READS_THE_LIST: &str = "reads_the_list";
pub const OUTPUT: &[u8] = b"the statement list of ";
/// The log every check of this filler leaves, with the tree's short id after it.
pub const LOG: &[u8] = b"the log of the stand-in check of ";

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 0, 1));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(RED, RED, Shape::Table), KindDecl::new(RAN, RAN, Shape::Table), KindDecl::new(FOR_A_PERSON, FOR_A_PERSON, Shape::Table), KindDecl::new(UNDECIDED, UNDECIDED, Shape::Table), KindDecl::new(SLOW_UNDECIDED, SLOW_UNDECIDED, Shape::Table), KindDecl::new(SLOW_RED, SLOW_RED, Shape::Table), KindDecl::new(ACCEPTS, ACCEPTS, Shape::Table), KindDecl::new(OVERCLAIMS, OVERCLAIMS, Shape::Table)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    let form = |last: &str| Name::parse(&format!("checker.form.{last}")).expect("a name");
    d.verbs = vec![
        VerbDecl { place: PlaceFrom::Input, ..VerbDecl::write(MARK_RED, form("tree"), form("nothing"), REVERSIBLE_WORK, Undo::Unstated, &[ROWS]) },
        VerbDecl { place: PlaceFrom::Input, ..VerbDecl::write(MARK_SLOW_RED, form("tree"), form("nothing"), REVERSIBLE_WORK, Undo::Unstated, &[ROWS]) },
        VerbDecl { place: PlaceFrom::Input, ..VerbDecl::write(SET_UNDECIDED, form("tree_and_flag"), form("nothing"), REVERSIBLE_WORK, Undo::Unstated, &[ROWS]) },
        VerbDecl { place: PlaceFrom::Input, ..VerbDecl::write(SET_SLOW_UNDECIDED, form("tree_and_flag"), form("nothing"), REVERSIBLE_WORK, Undo::Unstated, &[ROWS]) },
        VerbDecl { place: PlaceFrom::Input, ..VerbDecl::write(SET_ACCEPTS, form("tree_and_count"), form("nothing"), REVERSIBLE_WORK, Undo::Unstated, &[ROWS]) },
        VerbDecl { place: PlaceFrom::Input, ..VerbDecl::write(SET_OVERCLAIMS, form("tree_and_count"), form("nothing"), REVERSIBLE_WORK, Undo::Unstated, &[ROWS]) },
        VerbDecl { place: PlaceFrom::Input, ..VerbDecl::write(MARK_FOR_A_PERSON, form("tree"), form("nothing"), REVERSIBLE_WORK, Undo::Unstated, &[ROWS]) },
        VerbDecl { answer_not_kept: true, ..VerbDecl::write(CHECK, port::FORM_REQUEST, port::FORM_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &[ROWS]) }.filling(port::CHECK, port::RUN),
        VerbDecl { place: PlaceFrom::Input, ..VerbDecl::read(RUNS, form("nothing"), form("runs")) },
    ];
    d.ports_filled = vec![port::CHECK];
    // The filler's own Grant names the queue's read: a nested call is judged under every holder on the way.
    // The core's read power too: the filler's own view must give the repository's row, or the read names no
    // repository of the place.
    d.grant_asked.powers = [CHECK, pack_merge_queue::verbs::CONTRACT_OUTPUT, core_pack_api::decls::grant::powers::READ].into_iter().collect();
    d
}

fn ran_key(tree: Id, phase: CheckPhase) -> RowKey {
    RowKey::new(RAN, [&tree.to_stored()[..], if phase == CheckPhase::Fast { b"/fast" } else { b"/slow" }].concat())
}

pub struct Checker(Pin);

impl Checker {
    pub fn new() -> Checker {
        Checker(declaration().pin())
    }
}

fn answer<T: serde::Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() })
}

impl CompiledBody for Checker {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let args = postcard::from_bytes::<ActInput>(input).expect("the core's frame").args;
        if name == &MARK_RED {
            let tree: Id = postcard::from_bytes(&args).expect("a tree");
            answer(&(), Batch::new().put(Draft::of(RowKey::by_id(RED, tree), RED, cx.place, &true)))
        } else if name == &MARK_SLOW_RED {
            let tree: Id = postcard::from_bytes(&args).expect("a tree");
            answer(&(), Batch::new().put(Draft::of(RowKey::by_id(SLOW_RED, tree), SLOW_RED, cx.place, &true)))
        } else if name == &SET_UNDECIDED {
            let (tree, undecided): (Id, bool) = postcard::from_bytes(&args).expect("a tree and a flag");
            answer(&(), Batch::new().put(Draft::of(RowKey::by_id(UNDECIDED, tree), UNDECIDED, cx.place, &undecided)))
        } else if name == &SET_SLOW_UNDECIDED {
            let (tree, undecided): (Id, bool) = postcard::from_bytes(&args).expect("a tree and a flag");
            answer(&(), Batch::new().put(Draft::of(RowKey::by_id(SLOW_UNDECIDED, tree), SLOW_UNDECIDED, cx.place, &undecided)))
        } else if name == &SET_ACCEPTS {
            let (tree, accepts): (Id, u32) = postcard::from_bytes(&args).expect("a tree and a count");
            answer(&(), Batch::new().put(Draft::of(RowKey::by_id(ACCEPTS, tree), ACCEPTS, cx.place, &accepts)))
        } else if name == &SET_OVERCLAIMS {
            let (tree, accepts): (Id, u32) = postcard::from_bytes(&args).expect("a tree and a count");
            answer(&(), Batch::new().put(Draft::of(RowKey::by_id(OVERCLAIMS, tree), OVERCLAIMS, cx.place, &accepts)))
        } else if name == &MARK_FOR_A_PERSON {
            let tree: Id = postcard::from_bytes(&args).expect("a tree");
            answer(&(), Batch::new().put(Draft::of(RowKey::by_id(FOR_A_PERSON, tree), FOR_A_PERSON, cx.place, &true)))
        } else if name == &CHECK {
            let request: CheckRequest = postcard::from_bytes(&args).expect("the port's request form");
            let undecided = view.get(&RowKey::by_id(UNDECIDED, request.tree)).and_then(|row| row.read::<bool>()) == Some(true) || (request.phase == CheckPhase::Slow && view.get(&RowKey::by_id(SLOW_UNDECIDED, request.tree)).and_then(|row| row.read::<bool>()) == Some(true));
            let red = view.get(&RowKey::by_id(RED, request.tree)).is_some() || (request.phase == CheckPhase::Slow && view.get(&RowKey::by_id(SLOW_RED, request.tree)).is_some());
            // The check `reads_the_list` reads a named output of the BASE through the queue's own read verb, as a
            // filler that compares two lists does: where no list is kept yet the read is done and answers `None`;
            // a read that is refused fails the check.
            let read_refused = (request.check == READS_THE_LIST).then(|| {
                let args = pack_merge_queue::forms::ContractOutputArgs { repository: request.repository, tree: request.base, name: OUTPUT_NAME.into() };
                let frame = ActInput { place: Some(cx.place), args: postcard::to_allocvec(&args).expect("plain data"), ..ActInput::default() };
                match core.call_verb(&pack_merge_queue::verbs::CONTRACT_OUTPUT, &frame.encode()) {
                    core_pack_api::InnerCall::Done(bytes) if postcard::from_bytes::<Option<NamedOutput>>(&bytes) == Ok(None) => None,
                    core_pack_api::InnerCall::Refused(refusal) => Some(refusal.word.to_string()),
                    _ => Some("the read answered something else".to_owned()),
                }
            }).flatten();
            let outcome = match (undecided, red || read_refused.is_some()) {
                (true, _) => CheckOutcome::NoVerdict,
                (false, true) => CheckOutcome::Fail,
                (false, false) => CheckOutcome::Pass,
            };
            let key = ran_key(request.tree, request.phase);
            let before = view.get(&key);
            let count = before.as_ref().and_then(|row| row.read::<u32>()).unwrap_or(0) + 1;
            let expected = before.map_or(Expected::Absent, |row| Expected::Version(row.version()));
            let log = [LOG, request.tree.short().as_bytes()].concat();
            let mut person_sees = if view.get(&RowKey::by_id(FOR_A_PERSON, request.tree)).is_some() { vec![REMOVED_NAME.to_owned()] } else { Vec::new() };
            person_sees.extend(read_refused);
            let accepts = view.get(&RowKey::by_id(ACCEPTS, request.tree)).and_then(|row| row.read::<u32>()).unwrap_or(0);
            // It collects no more votes than it is asked for, unless it was marked to answer the count it was told.
            let (accepts, votes) = match view.get(&RowKey::by_id(OVERCLAIMS, request.tree)).and_then(|row| row.read::<u32>()) {
                Some(claimed) => (claimed, claimed),
                None => { let accepts = accepts.min(request.votes); (accepts, accepts) }
            };
            let check = CheckAnswer { tree: request.tree, inputs: request.inputs, outcome, machine: None, fence: Fence { name: "a-test-fence".into(), proved: true }, log, outputs: vec![NamedOutput { name: OUTPUT_NAME.into(), status: 0, bytes: [OUTPUT, request.tree.short().as_bytes()].concat() }], person_sees, accepts, votes };
            answer(&check, Batch::new().expect(key.clone(), expected).put(Draft::of(key, RAN, cx.place, &count)))
        } else {
            let runs: Vec<u32> = view.scan(&RAN, &[]).into_iter().filter(|(_, row)| row.place.is_inside(&cx.place)).filter_map(|(_, row)| row.read()).collect();
            answer(&runs, Batch::new())
        }
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

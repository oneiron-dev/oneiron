//! A fixture of the tests, not a pack of the engine: it declares the two READ verbs of `merge-queue` this pack calls,
//! under that pack's published names and forms (its names, section 0 point 1 and section 2), and answers them from
//! what the test hands it: green's tree, and the statement list the last check of that tree left as the contract
//! output `statements`. It keeps no row. When `merge-queue` has landed it replaces this file as a dev-dependency.
//! As the real read verbs do (merge-queue's names at 2429186e, section 0 point 3): a read names a `repository`, the
//! act's place must be that repository's project, and a repository that is not this place's is refused
//! `queue.no_such_row` before any row is read. What the caller hands is data, not proof.
//! Ahead of the real pack (the lead's ruling, mend run 4): the member's preset holds `queue.contract.output`, as
//! merge-queue's next run puts it there. The real queue's Grant also asks `tasks.create`: the run that swaps this
//! fixture for the real pack installs `pack-tasks` in every build that holds it (all of them do today).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::store::View;
use core_pack_api::{PortAnswer, PortCall};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, PlaceFrom, PortDecl, PortOperation, Reach, RolePreset, VerbDecl, Version};
use pack_code_verification::forms::NamedOutput;
use core_pack_api::rows::scope::Place;
use serde::Deserialize;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const PACK: Name = Name::new("queue");
pub const STATUS: Name = Name::new("queue.status");
pub const CONTRACT_OUTPUT: Name = Name::new("queue.contract.output");
pub const ENTER: Name = Name::new("queue.enter");
/// The fixture's own step, in no published name: it hands the request in its input to the filler of
/// `queue.check.run` as the real queue does at a check (merge-queue's names, section 1), and answers the
/// filler's answer as it is.
pub const CHECK_BY_HAND: Name = Name::new("queue.fixture_check");
pub const PORT_CHECK: Name = Name::new("queue.check");
pub const OP_CHECK_RUN: Name = Name::new("queue.check.run");

pub const NO_SUCH_ROW: Name = Name::new("queue.no_such_row");

/// `queue.contract.output`'s input as published: `ContractOutputArgs { repository, tree, name }`.
#[derive(Deserialize)]
struct ContractOutputArgs {
    #[allow(dead_code)]
    repository: Id,
    tree: Id,
    name: String,
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let at_input = |mut verb: VerbDecl| {
        verb.place = PlaceFrom::Input;
        verb
    };
    d.verbs = vec![
        at_input(VerbDecl::read(STATUS, Name::new("queue.form.status_args"), Name::new("queue.form.status"))),
        at_input(VerbDecl::read(CONTRACT_OUTPUT, Name::new("queue.form.contract_output_args"), Name::new("queue.form.contract_output"))),
        // The build wants every power of `queue` that the pack under test asks declared by the pack that owns the
        // name. The fixture enters nothing: its body refuses this name, and no test calls it.
        at_input(VerbDecl::read(ENTER, Name::new("queue.form.enter_args"), Name::new("queue.form.moved"))),
        at_input(VerbDecl::read(CHECK_BY_HAND, pack_code_verification::forms::names::CHECK_REQUEST, pack_code_verification::forms::names::CHECK_ANSWER).calling(PORT_CHECK, OP_CHECK_RUN)),
    ];
    // The port the pack under test fills, as published (section 1): one operation, inside the vault.
    let (request, answer) = (pack_code_verification::forms::names::CHECK_REQUEST, pack_code_verification::forms::names::CHECK_ANSWER);
    d.ports_offered = vec![PortDecl::new(Name::new("queue.check"), request.clone(), answer.clone()).with(PortOperation::new(Name::new("queue.check.run"), Reach::Inside, request, answer))];
    d.words.error_words = vec![Name::new("queue.input_unreadable"), NO_SUCH_ROW];
    // The member's preset: `queue.status` as published, and `queue.contract.output` as the queue's next run puts it.
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: [STATUS, CONTRACT_OUTPUT].into_iter().collect() }];
    // The filler of `queue.check.run` reads the lists back through `queue.contract.output` inside the fill.
    d.grant_asked.powers = [CONTRACT_OUTPUT].into_iter().collect();
    d
}

/// What the fixture answers: one repository, the project it stands at, green's tree and the bytes of each tree's
/// `statements` output; `rows_read` counts the reads it answered from them.
pub struct QueueReads {
    declaration: Declaration,
    pub repository: Id,
    pub home: Place,
    pub green: Id,
    pub lists: Vec<(Id, Vec<u8>)>,
    pub rows_read: Arc<AtomicUsize>,
}

pub fn body(repository: Id, home: Place, green: Id, lists: Vec<(Id, Vec<u8>)>) -> QueueReads {
    QueueReads { declaration: declaration(), repository, home, green, lists, rows_read: Arc::default() }
}

impl CompiledBody for QueueReads {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(Name::new("queue.input_unreadable"), "the frame does not read");
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        if name == &ENTER {
            return Err(Refusal::new(Name::new("queue.input_unreadable"), "this fixture answers the queue's two reads and enters nothing"));
        }
        if name == &CHECK_BY_HAND {
            return match core.call_port(&PortCall::new(PORT_CHECK, OP_CHECK_RUN).filled_by(pack_code_verification::PACK), &args, None) {
                PortAnswer::Answered(output) => Ok(Answer { output, ..Answer::default() }),
                PortAnswer::Refused(refusal) => Err(refusal),
                _ => Err(unreadable()),
            };
        }
        // Both reads name the repository first (`StatusArgs { repository }`, `ContractOutputArgs { repository, .. }`).
        let (repository, _) = postcard::take_from_bytes::<Id>(&args).map_err(|_| unreadable())?;
        if repository != self.repository || cx.place != self.home {
            return Err(Refusal::new(NO_SUCH_ROW, "the repository named is not this place's"));
        }
        self.rows_read.fetch_add(1, Ordering::SeqCst);
        let output = if name == &STATUS {
            // `Status`: `head`, `green`, then its lists, empty here (the caller reads the first two fields).
            let head: (Option<Id>, Option<Id>, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>) = (Some(self.green), Some(self.green), Vec::new(), Vec::new(), Vec::new(), Vec::new());
            postcard::to_allocvec(&head).expect("plain data")
        } else {
            let asked: ContractOutputArgs = postcard::from_bytes(&args).map_err(|_| unreadable())?;
            let list = self.lists.iter().find(|(tree, _)| *tree == asked.tree && asked.name == "statements");
            let held = list.map(|(_, bytes)| NamedOutput { name: asked.name, status: 0, bytes: bytes.clone() });
            postcard::to_allocvec(&held).expect("plain data")
        };
        Ok(Answer { output, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

//! A fixture of the tests, not a pack of the engine: it declares the two READ verbs of `merge-queue` this pack calls,
//! under that pack's published names and forms (its names, section 0 point 1 and section 2), and answers them from
//! what the test hands it: green's tree, and the statement list the last check of that tree left as the contract
//! output `statements`. It keeps no row. When `merge-queue` has landed it replaces this file as a dev-dependency.
//! As the real read verbs will (the lead's ruling for merge-queue, mend run 3): a read names a `repository`, the
//! act's place must be that repository's project, and a repository that is not this place's is refused
//! (`queue.repository_not_here`) before any row is read. What the caller hands is data, not proof.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::roles;
use core_pack_api::rows::store::View;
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

pub const REPOSITORY_NOT_HERE: Name = Name::new("queue.repository_not_here");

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
    ];
    // The port the pack under test fills, as published (section 1): one operation, inside the vault.
    let (request, answer) = (pack_code_verification::forms::names::CHECK_REQUEST, pack_code_verification::forms::names::CHECK_ANSWER);
    d.ports_offered = vec![PortDecl::new(Name::new("queue.check"), request.clone(), answer.clone()).with(PortOperation::new(Name::new("queue.check.run"), Reach::Inside, request, answer))];
    d.words.error_words = vec![Name::new("queue.input_unreadable"), REPOSITORY_NOT_HERE];
    // As published: the member's preset holds `queue.status`; `queue.contract.output` is in no preset.
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: [STATUS].into_iter().collect() }];
    d
}

/// What the fixture answers: one repository, the project it stands at, green's tree and the bytes of that tree's
/// `statements` output; `rows_read` counts the reads it answered from them.
pub struct QueueReads {
    declaration: Declaration,
    pub repository: Id,
    pub home: Place,
    pub green: Id,
    pub statements: Vec<u8>,
    pub rows_read: Arc<AtomicUsize>,
}

pub fn body(repository: Id, home: Place, green: Id, statements: Vec<u8>) -> QueueReads {
    QueueReads { declaration: declaration(), repository, home, green, statements, rows_read: Arc::default() }
}

impl CompiledBody for QueueReads {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(Name::new("queue.input_unreadable"), "the frame does not read");
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        if name == &ENTER {
            return Err(Refusal::new(Name::new("queue.input_unreadable"), "this fixture answers the queue's two reads and enters nothing"));
        }
        // Both reads name the repository first (`StatusArgs { repository }`, `ContractOutputArgs { repository, .. }`).
        let (repository, _) = postcard::take_from_bytes::<Id>(&args).map_err(|_| unreadable())?;
        if repository != self.repository || cx.place != self.home {
            return Err(Refusal::new(REPOSITORY_NOT_HERE, "the repository named is not this place's"));
        }
        self.rows_read.fetch_add(1, Ordering::SeqCst);
        let output = if name == &STATUS {
            // `Status`: `head`, `green`, then its lists, empty here (the caller reads the first two fields).
            let head: (Option<Id>, Option<Id>, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>) = (Some(self.green), Some(self.green), Vec::new(), Vec::new(), Vec::new(), Vec::new());
            postcard::to_allocvec(&head).expect("plain data")
        } else {
            let asked: ContractOutputArgs = postcard::from_bytes(&args).map_err(|_| unreadable())?;
            let held = (asked.tree == self.green && asked.name == "statements").then(|| NamedOutput { name: asked.name, status: 0, bytes: self.statements.clone() });
            postcard::to_allocvec(&held).expect("plain data")
        };
        Ok(Answer { output, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

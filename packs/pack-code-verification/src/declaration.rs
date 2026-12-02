//! The declaration of the code verification pack: data the core carries it by.

use crate::forms::names as form;
use crate::{PACK, keys, leaned, tokens, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers::READ;
use core_pack_api::decls::grant::roles::MEMBER;
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, PlaceKind, Value, ValueType};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, PlaceFrom, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models, and the four skills of the ladder's steps (read by the pack `skills`: its G14).
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");
pub const SKILLS: [(&str, &[u8]); 4] = [
    ("skills/write-a-property/SKILL.md", include_bytes!("../skills/write-a-property/SKILL.md")),
    ("skills/state-a-specification/SKILL.md", include_bytes!("../skills/state-a-specification/SKILL.md")),
    ("skills/write-a-proof/SKILL.md", include_bytes!("../skills/write-a-proof/SKILL.md")),
    ("skills/try-a-statement-against-faults/SKILL.md", include_bytes!("../skills/try-a-statement-against-faults/SKILL.md")),
];

/// The one effect its writes reach: the work they start through other packs' verbs (a task, a change, a proposal).
/// It writes no row of its own. Unguarded.
pub const EFFECT_STARTED_WORK: Name = Name::new("verification.started_work");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // CHOICE[FV-no-kind]: no kind of its own (the brief's section 2).
    d.effects = vec![EffectDecl { name: EFFECT_STARTED_WORK, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.ports_filled = vec![leaned::PORT_QUEUE_CHECK];
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: words::RECEIPT_ALL.to_vec(),
        error_words: words::ERROR_ALL.to_vec(),
        // CHOICE[FV-member-writes]: "whoever holds `queue.enter` holds the four writes": `merge-queue`'s member
        // preset holds `queue.enter`, so the member preset here holds the four writes beside the list.
        role_presets: vec![RolePreset {
            role: MEMBER,
            powers: [verbs::LIST, verbs::RAISE, verbs::TRY_FAULTS, verbs::CAMPAIGN, verbs::KEEP_COUNTEREXAMPLE].into_iter().collect(),
        }],
    };
    // The Grant it asks for itself: its entry's own power, the verbs its bodies call, and the core's read power:
    // a nested call is judged under every holder on the way, and without the read power this pack's view does not
    // give the repository's row, so the queue refuses both its reads `queue.no_such_row` (merge-queue's names,
    // section 2, `queue.contract.output`), inside the queue's own scheduled check and inside a caller's act; and
    // `code.pointer.read`, which `queue.status` calls under every holder to read green. The brief's
    // `buildcache.lookup` and `buildcache.store` are asked when a verb calls them (the verdict file of a run off the
    // merge path is a `buildcache.result`; no read of it is built yet).
    d.grant_asked = GrantAsked {
        powers: [verbs::STATEMENT_LIST, leaned::TASKS_CREATE, leaned::CODE_CHANGE_OPEN, leaned::QUEUE_ENTER, leaned::QUEUE_STATUS, leaned::QUEUE_CONTRACT_OUTPUT, leaned::CODE_POINTER_READ, READ].into_iter().collect(),
    };
    let mut files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    files.extend(SKILLS.iter().map(|(path, bytes)| FileDecl::of(path, bytes)));
    d.files = files;
    d
}

fn at_input(mut verb: VerbDecl) -> VerbDecl {
    verb.place = PlaceFrom::Input;
    verb
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_STARTED_WORK];
    // CHOICE[FV-undo-unstated]: the brief names `tasks.cancel` and `queue.withdraw` as the undo; the build refuses an
    // undo verb nobody in it declares (a hard reference, not a name that waits), and neither pack has landed. Until
    // they have, the undo is `Unstated`, which holds on silence: never looser than the brief's.
    let write = |name, input, output| at_input(VerbDecl::write(name, input, output, REVERSIBLE_WORK, Undo::Unstated, &fx));
    vec![
        at_input(VerbDecl::read(verbs::LIST, form::LIST_ARGS, form::LISTING)),
        // CHOICE[FV-raise-money]: the money of a raise is held at the model's verb the task's agent calls, on the
        // payer's line; the raise's own act spends nothing, so it declares no money loss of its own.
        write(verbs::RAISE, form::RAISE_ARGS, form::STARTED),
        write(verbs::TRY_FAULTS, form::FAULT_ARGS, form::STARTED),
        write(verbs::CAMPAIGN, form::CAMPAIGN_ARGS, form::STARTED),
        write(verbs::KEEP_COUNTEREXAMPLE, form::KEEP_ARGS, form::KEPT),
        // The filler's entry: a read (it counts, reserves, runs and sends nothing); it keeps no answer.
        VerbDecl::read(verbs::STATEMENT_LIST, form::CHECK_REQUEST, form::CHECK_ANSWER).filling(leaned::PORT_QUEUE_CHECK, leaned::OP_QUEUE_CHECK_RUN),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    use PlaceKind::{Project, Vault};
    let weakening = Value::List(tokens::WEAKENING.iter().map(|t| Value::Text((*t).to_owned())).collect());
    let name = |n: &str| Value::Name(Name::parse(n).expect("a plain name"));
    vec![
        // NORMAL (the brief's ruling (a)); its doubt (RISKY?) stands for the owner. G80: one value per repository
        // waits; the key sits at the project.
        KeyDecl::new(keys::PERSON_SEES, weakening.clone(), weakening, CompareRule::SupersetIsStricter).at(&[Vault, Project]),
        // The four others sit at a project only (the brief's section 2).
        KeyDecl::new(keys::OFFER_AUTOHARNESS, Value::Bool(true), Value::Bool(true), CompareRule::NotComparable).at(&[Project]),
        KeyDecl::new(keys::SOLVER_LIMIT_IN, name("solver_steps"), name("solver_steps"), CompareRule::NotComparable).at(&[Project]),
        // The brief says NotComparable; the core refuses an absent default on a key with no order, and a strictest
        // value at the loosest end. More faults tried is the stricter trial; absent (the tool's own count) stands at
        // the strictest end, so a value that does not read is the tool's own count.
        KeyDecl::new(keys::BITES_SEEDED_FAULTS, Value::Absent, Value::Absent, CompareRule::LargerIsStricter)
            .absent(AbsentEnd::Strictest, ValueType::Int)
            .at(&[Project]),
        KeyDecl::new(keys::BITES_PROOF_RUNG, name("one_rung_down"), name("one_rung_down"), CompareRule::NotComparable).at(&[Project]),
    ]
}

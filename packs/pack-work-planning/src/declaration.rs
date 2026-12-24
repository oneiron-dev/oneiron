//! The declaration of the work-planning pack: everything the core carries it by. Data only.

use crate::compose::{COMPOSE_FILE, COMPOSE_INSTRUCTION};
use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, keys, kinds, leans_on, purposes, receipts, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{powers, roles};
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, PlaceKind, Value, ValueType};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, ReaderRule, Shape};
use core_pack_api::{
    ActPowerDecl, BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, ShownTo,
    Undo, VerbDecl, Version, Words, act_power_name, shipped_texts,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 8, 0);

/// The text for models: what a plan, a launch and a team are.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Today's values, the defaults of the keys. Each is read from the old engine's code; a fraction is per mille.
pub mod defaults {
    /// The width check's threshold (the old `task.fanout.check_threshold`): a launch of more runs is marked wide.
    pub const WIDE_ABOVE: i64 = 1_000;
    /// The old planner's seeds (`planner.rs`): solo's floor 0.70, the margin 0.05, the big plan's width 16.
    pub const SOLO_FLOOR: i64 = 700;
    pub const SOLO_MARGIN: i64 = 50;
    pub const BIG_PLAN_WIDTH: i64 = 16;
    /// A pattern skill's "works well for" line: a prior of 2 runs at a mean of 0.65 (the old team folder's `pattern.rs`).
    pub const SHAPE_PRIOR_RUNS: i64 = 2;
    pub const SHAPE_PRIOR_MEAN: i64 = 650;
    /// The old market's bounty share 0.2.
    pub const MARKET_BOUNTY_SHARE: i64 = 200;
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // The one text a prompt carries, which a vault may fork (`documents.edit` by pack and path).
    let (text, preset) = shipped_texts(kinds::TEXT, &[COMPOSE_FILE]);
    d.kinds = declared_kinds();
    d.kinds.push(text);
    d.definitions = vec![preset];
    d.effects = vec![EffectDecl {
        name: EFFECT_ROWS,
        guarded: false,
    }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.act_powers = vec![ActPowerDecl::open(verbs::TEAM_RECORD)];
    d.words = Words {
        purposes: purposes::ALL
            .iter()
            .map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name"))
            .collect(),
        receipt_words: receipts::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // The Grant the pack asks for itself: the verbs its nested calls reach (every holder on the way of a nested
    // call must hold the inner power): the five of other packs, its own three that a workflow's run calls, and the
    // first half of a launch.
    d.grant_asked = GrantAsked {
        powers: [
            powers::READ,
            leans_on::TASKS_CREATE,
            leans_on::TASKS_GET,
            leans_on::TASKS_FINISH,
            leans_on::DISPATCH_SPAWN,
            leans_on::AGENTDEF_GET,
            verbs::CUT,
            verbs::APPLY,
            verbs::LAUNCH,
            verbs::LAUNCH_OPEN,
        ]
        .into_iter()
        .collect(),
    };
    d.files = vec![
        FileDecl::of("PACK.md", PACK_TEXT),
        FileDecl::of(
            "skills/team-peer/SKILL.md",
            include_bytes!("../skills/team-peer/SKILL.md"),
        ),
        FileDecl::of(COMPOSE_FILE, COMPOSE_INSTRUCTION.as_bytes()),
    ];
    d
}

/// The kinds. A plan is a record of Memory's and a workflow an entity of Memory's: an erase reaches both with this
/// body switched off. Every other kind is a plain table of the pack's own, written from a row of Memory (a plan's
/// rows from the plan, a team's from its task), read by the readers of that source and gone with its erase.
fn declared_kinds() -> Vec<KindDecl> {
    let mut plan = KindDecl::new(kinds::PLAN, TABLE_RECORD, Shape::Record);
    plan.indexed = Indexed {
        words: false,
        vector: false,
        graph: false,
    };
    plan.erased_with = vec![kinds::MARK, kinds::LAUNCH, KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let mut workflow = KindDecl::new(
        kinds::WORKFLOW,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    workflow.indexed = Indexed {
        words: true,
        vector: false,
        graph: false,
    };
    workflow.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    // A submission's words: a record written from the task, archived (never deleted) when another member is picked.
    let mut submission = KindDecl::new(kinds::SUBMISSION, TABLE_RECORD, Shape::Record);
    submission.indexed = Indexed {
        words: false,
        vector: false,
        graph: false,
    };
    submission.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let from_a_source = |kind: Name| {
        KindDecl::new(kind.clone(), kind, Shape::Table).read_by(ReaderRule::ReadersOfSources)
    };
    vec![
        plan,
        from_a_source(kinds::MARK).both_stand(),
        from_a_source(kinds::LAUNCH),
        from_a_source(kinds::TEAM),
        from_a_source(kinds::BALLOT).both_stand(),
        submission,
        workflow.both_stand(),
    ]
}

/// The verbs. Every one acts at the call's place and reaches the one effect `plan.rows`; none reaches a guarded
/// effect, none leaves the vault and none makes money leave.
fn declared_verbs() -> Vec<VerbDecl> {
    let write = |name: Name, input: Name, output: Name, undo: Undo| {
        VerbDecl::write(
            name,
            input,
            output,
            classes::REVERSIBLE_WORK,
            undo,
            &[EFFECT_ROWS],
        )
    };
    let by = |verb: Name| Undo::ByVerb { verb };
    // A nested paid call's money is the callee's. A launch starts children; each child's paid call carries its own
    // quote and line, and the Gate holds and asks at THAT call. The launch declares no loss, no quote and no payer:
    // a hold of its own would be settled as spent when the launch lands, beside every child's own charge. One hold
    // for a root of work that its children draw from waits for the core (need G55). The people of the project are
    // the launch's audience, when the frame lists them.
    let mut launch = write(
        verbs::LAUNCH,
        form::LAUNCH_ARGS,
        form::LAUNCHED,
        Undo::Unstated,
    );
    launch.shows_to = ShownTo::Input {
        people: true,
        contacts: false,
    };
    vec![
        VerbDecl::read(verbs::SHAPE, form::SHAPE_ARGS, form::SHAPES),
        write(verbs::CUT, form::CUT_ARGS, form::CUT, by(verbs::WITHDRAW)),
        // A withdrawn plan is cut again by the same cut: another plan row is not needed, the cut answers anew.
        write(
            verbs::WITHDRAW,
            form::PLAN_REF,
            form::WITHDRAWN,
            Undo::Unstated,
        ),
        // The tasks an apply made are taken back by `tasks.cancel`, a verb of another pack: no way named.
        write(verbs::APPLY, form::PLAN_REF, form::APPLIED, Undo::Unstated),
        VerbDecl::read(verbs::GET, form::PLAN_REF, form::PLAN_SEEN),
        VerbDecl::read(verbs::FORECAST, form::FORECAST_ARGS, form::FORECAST_SEEN),
        launch,
        // The launch's own row, written before a child starts: the body refuses it outside `plan.launch`.
        write(
            verbs::LAUNCH_OPEN,
            form::PLAN_REF,
            form::LAUNCHED,
            Undo::Unstated,
        ),
        write(
            verbs::TEAM_START,
            form::TEAM_START_ARGS,
            form::TEAM_STARTED,
            Undo::Unstated,
        ),
        // A vote is not taken back: a first vote cannot be removed, and none is replaced once the pick stands.
        write(
            verbs::TEAM_VOTE,
            form::VOTE_ARGS,
            form::BALLOT_PUT,
            Undo::Unstated,
        ),
        // A submission is not taken back: a later one of the same member stands in its place and the earlier record is kept.
        write(
            verbs::TEAM_SUBMIT,
            form::SUBMIT_ARGS,
            form::BALLOT_PUT,
            Undo::Unstated,
        ),
        write(
            verbs::TEAM_RECORD,
            form::RECORD_ARGS,
            form::RECORDED,
            Undo::Unstated,
        ),
        VerbDecl::read(verbs::TEAM_GET, form::TEAM_REF, form::TEAM_SEEN),
        // A save adds a revision and never removes one; the first revision has none before it: no way named.
        write(
            verbs::WORKFLOW_SAVE,
            form::WORKFLOW_SAVE_ARGS,
            form::WORKFLOW_SAVED,
            Undo::Unstated,
        ),
        VerbDecl::read(verbs::WORKFLOW_GET, form::WORKFLOW_REF, form::WORKFLOW_SEEN),
        // A run is a cut, its apply and its launch, nested: like the launch it declares no money.
        write(
            verbs::WORKFLOW_RUN,
            form::WORKFLOW_RUN_ARGS,
            form::LAUNCHED,
            Undo::Unstated,
        ),
    ]
}

/// The Setting keys. A bound on what a caller hands in is not set by default.
fn declared_keys() -> Vec<KeyDecl> {
    use defaults::*;
    let places = [PlaceKind::Vault, PlaceKind::Project];
    let steers = |name: Name, value: i64| {
        KeyDecl::new(
            name,
            Value::Int(value),
            Value::Int(value),
            CompareRule::NotComparable,
        )
        .at(&places)
    };
    // A bound nobody set: `Absent`, the loosest. A smaller number is stricter, and 0 the strictest.
    let not_set = |name: Name| {
        KeyDecl::new(
            name,
            Value::Absent,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
        .at(&places)
    };
    vec![
        // RISKY: the threshold marks the one check that holds in every mode before a launch spends. A smaller
        // threshold checks more launches. Only the Owner, or a Grant of his that names the key, changes it.
        KeyDecl::new(
            keys::WIDE_ABOVE,
            Value::Int(WIDE_ABOVE),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .at(&places)
        .risky(),
        steers(keys::SOLO_FLOOR, SOLO_FLOOR),
        steers(keys::SOLO_MARGIN, SOLO_MARGIN),
        steers(keys::BIG_PLAN_WIDTH, BIG_PLAN_WIDTH),
        steers(keys::SHAPE_PRIOR_RUNS, SHAPE_PRIOR_RUNS),
        steers(keys::SHAPE_PRIOR_MEAN, SHAPE_PRIOR_MEAN),
        // The old planner card's bound on the models of one ask.
        not_set(keys::SHAPE_MODELS_MAX),
        steers(keys::MARKET_BOUNTY_SHARE, MARKET_BOUNTY_SHARE),
        // The old team rows' bound on a reference or a revision name.
        not_set(keys::REF_BYTES_MAX),
        // The old composer's bounds (`task_verb/compose.rs`): a one-line ask, a written brief, references to read first.
        not_set(keys::LINE_BYTES_MAX),
        not_set(keys::BRIEF_BYTES_MAX),
        not_set(keys::READ_FIRST_MAX),
    ]
}

/// Who gets the pack's verbs by a role: an admin and a member read at their places. The Owner holds every power.
/// The writes (the cut, the launch, the team) are a project's lead's: no role of the core's names a project's lead,
/// so no preset gives them, and the Owner's Grant names them (for a person or for an agent: no switch).
fn role_presets() -> Vec<RolePreset> {
    let mut admin = verbs::READS.to_vec();
    admin.push(act_power_name(verbs::TEAM_RECORD.as_str()).expect("plan.power.team.record"));
    vec![
        RolePreset {
            role: roles::ADMIN,
            powers: admin,
        },
        RolePreset {
            role: roles::MEMBER,
            powers: verbs::READS.to_vec(),
        },
    ]
}

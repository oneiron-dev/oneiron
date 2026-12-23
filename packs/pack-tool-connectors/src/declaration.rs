//! The declaration of the tools pack: everything the core carries it by. Data only.

mod source_level;

use crate::bounds::ParseBounds;
use crate::forms::events;
use crate::screening::{HIDDEN_INSTRUCTIONS_FILE, PARAMETER_INJECTION_FILE};
use crate::{PACK, effects, form_names as form, keys, kinds, ports, purposes, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::secret::{RequestClass, RequestShape};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, Value};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    ActPowerDecl, BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation,
    Reach, RolePreset, Undo, VerbDecl, Version, Words, act_power_name, shipped_texts,
};
use std::collections::BTreeMap;

pub const VERSION: Version = Version::new(0, 12, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");
/// The screen's phrase lists, one phrase a line (old vault policy: `hiddenInstructions`, `parameterInjection`).
pub const HIDDEN_INSTRUCTIONS: &str = include_str!("../phrases/hidden_instructions.txt");
pub const PARAMETER_INJECTION: &str = include_str!("../phrases/parameter_injection.txt");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // The screen's two lists, which a vault may fork (`documents.edit` by pack and path) and only its Owners change.
    let (text, lists) = shipped_texts(kinds::TEXT, &[]);
    d.kinds = declared_kinds();
    d.kinds.push(text);
    d.definitions = vec![
        lists
            .for_owners(
                Name::new("tools.policy.hidden_instructions"),
                HIDDEN_INSTRUCTIONS_FILE,
            )
            .for_owners(
                Name::new("tools.policy.parameter_injection"),
                PARAMETER_INJECTION_FILE,
            ),
    ];
    // A writing call binds its request to the tool's row: a pack that calls it names that row, so that one yes
    // covers the call (the core's rule of the named rows).
    d.named_by_callers = vec![kinds::TOOL];
    d.effects = vec![
        EffectDecl {
            name: effects::SERVER_ROWS,
            guarded: false,
        },
        EffectDecl {
            name: effects::CALL,
            guarded: false,
        },
    ];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.act_powers = vec![
        ActPowerDecl::open(events::LIST),
        ActPowerDecl::open(events::BIND),
        ActPowerDecl::open(events::READ),
        ActPowerDecl::shut(verbs::ADMIT_FLAGGED, Loss::SecretLeaving),
        ActPowerDecl::shut(verbs::ATTEST, Loss::SecretLeaving),
        ActPowerDecl::shut(verbs::DESCRIBE, Loss::SecretLeaving),
        ActPowerDecl::shut(verbs::CATALOG, Loss::SecretLeaving),
    ];
    // One arming for each server: the job lists that server again, as the pack's own act at the server's place.
    d.jobs = vec![
        JobDecl::new(verbs::REFRESH_DUE, When::PerArming)
            .at_its_subject()
            .under_power(verbs::REFRESH_DUE),
    ];
    d.ports_offered = vec![module_port(), exit_port()];
    // A writing or destructive call that left, or may have left, is never sent again: an Owner's yes is no proof
    // that the first one did not happen (the lead's ruling on line 1 of the reading). A read may be sent again.
    d.never_sent_again = vec![(ports::EXIT, ports::EXIT_EFFECT)];
    d.words = Words {
        purposes: purposes::ALL
            .iter()
            .chain([&events::SUBJECT, &events::TYPE_HASH, &events::TYPE_NAME])
            .map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name"))
            .collect(),
        receipt_words: words::RECEIPT_WORDS.to_vec(),
        error_words: words::ERROR_WORDS.to_vec(),
        role_presets: role_presets(),
    };
    // Its own work is the job that lists a server again. A nested call has this pack in its chain of holders, so
    // the pack asks, for itself, for the three verbs of the slate it calls and for the core's read power (the slate's words are a record of
    // Memory's, read by `slate.read` with this pack among its readers).
    // NAMES[grant-slate]: `slate.draft`, `slate.diff`, `slate.read`.
    d.grant_asked = GrantAsked {
        powers: [
            verbs::REFRESH_DUE,
            crate::slate_forms::DRAFT,
            crate::slate_forms::DIFF,
            crate::slate_forms::READ,
            core_pack_api::decls::grant::powers::READ,
        ]
        .into_iter()
        .collect(),
    };
    d.files = vec![
        FileDecl::of("PACK.md", PACK_TEXT),
        FileDecl::of(HIDDEN_INSTRUCTIONS_FILE, HIDDEN_INSTRUCTIONS.as_bytes()),
        FileDecl::of(PARAMETER_INJECTION_FILE, PARAMETER_INJECTION.as_bytes()),
    ];
    d.requests.shapes = read_rows_at_the_bound_logins_destination();
    crate::body::modern::extend(&mut d);
    crate::body::events::extend(&mut d);
    d
}

/// The methods of the reads a registered server's listing and read calls send through `tools.exit.read`: a tool
/// server's `tools/list` and `tools/call` are each one JSON-RPC `POST` (`body/listing.rs`), and a description file's
/// read is a `GET` or a `HEAD` (`translate/openapi.rs`, `translate/discovery.rs`).
pub const READ_METHODS: [&str; 3] = ["POST", "GET", "HEAD"];

/// The pack's rows of outside requests: one READ row for each method of [`READ_METHODS`] at the bound login's
/// destination. A server's host and path are known only when the Owner types its address, so the host is the
/// core's marker for the destination of the server's kept login and the path is `/**`, the narrowest pattern that
/// covers every path an address can name. Such a row covers only a request that names the server's kept login and
/// goes to its binding's destination; a request without a login has no row. A write, a send or a destructive
/// request has no row: the body refuses each before a request is made (`body/call.rs`).
fn read_rows_at_the_bound_logins_destination() -> Vec<RequestShape> {
    READ_METHODS
        .iter()
        .map(|method| {
            RequestShape::at_the_bound_logins_destination(method, "/**", RequestClass::Read)
        })
        .collect()
}

pub(super) fn table(name: Name) -> KindDecl {
    KindDecl::new(name.clone(), name, Shape::Table)
}

/// A server's tools, events and receipt are keyed
/// under its stored id and go with its delete and its erase; the evidence Record is written from the server's row
/// in the batch of the Owner's attest and goes with that row's erase by its lineage (TOOLS-N8, no `goes_with`).
// CHOICE[tables]: a server and a tool are plain tables because their state changes in place; the design says "record".
// The receipt's table row stays: it is what the call reads for the shapes in force, and it changes in place.
fn declared_kinds() -> Vec<KindDecl> {
    let evidence = KindDecl::new(
        kinds::EVIDENCE,
        core_pack_api::rows::memory::TABLE_RECORD,
        Shape::Record,
    );
    vec![
        KindDecl {
            erased_with: vec![
                kinds::TOOL,
                kinds::QUALIFICATION,
                events::CATALOG,
                events::TYPE,
            ],
            ..table(kinds::SERVER).both_stand()
        },
        table(kinds::TOOL).both_stand(),
        table(kinds::QUALIFICATION).both_stand(),
        table(events::CATALOG),
        table(events::TYPE),
        evidence,
    ]
}

/// The port a module pack fills: three operations inside the vault.
fn module_port() -> PortDecl {
    PortDecl::new(ports::MODULE, form::MODULE_PLAN, form::MODULE_PLANNED)
        .with(PortOperation::new(
            ports::MODULE_DESCRIBE,
            Reach::Inside,
            form::MODULE_DESCRIBE,
            form::MODULE_DESCRIBED,
        ))
        .with(PortOperation::new(
            ports::MODULE_PLAN,
            Reach::Inside,
            form::MODULE_PLAN,
            form::MODULE_PLANNED,
        ))
        .with(PortOperation::new(
            ports::MODULE_READ_BACK,
            Reach::Inside,
            form::MODULE_READ_BACK,
            form::MODULE_READ_BACK_ANSWER,
        ))
}

/// The port a request to a server would leave through: a reading call answers inside the act; a writing call is
/// refused `tools.outcome_not_taken` before its plan (its operation is declared for G19's outcome entry).
fn exit_port() -> PortDecl {
    PortDecl::new(ports::EXIT, form::REQUEST_FRAME, form::FAR_ANSWER)
        .with(PortOperation::new(
            ports::EXIT_READ,
            Reach::ReadOutside,
            form::REQUEST_FRAME,
            form::FAR_ANSWER,
        ))
        .with(PortOperation::new(
            ports::EXIT_EFFECT,
            Reach::EffectOutside,
            form::REQUEST_FRAME,
            form::FAR_ANSWER,
        ))
}

/// The verbs. Every one acts at the call's place.
fn declared_verbs() -> Vec<VerbDecl> {
    let rows = &[effects::SERVER_ROWS];
    let write = |name: Name, input: Name, output: Name, undo: Undo| {
        VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, rows)
    };
    let by = |verb: Name| Undo::ByVerb { verb };
    // A registration lists (a module answers inside the vault; a description file is handed in), resolves and
    // screens tool by tool, and drafts the slate. What it wrote is taken back by `tools.remove`.
    let mut register = write(
        verbs::REGISTER,
        form::REGISTER_ARGS,
        form::SERVER_ANSWER,
        by(verbs::REMOVE),
    )
    .calling(ports::MODULE, ports::MODULE_DESCRIBE)
    .calling(ports::EXIT, ports::EXIT_READ);
    register.losses = vec![Loss::SecretLeaving];
    let admit = write(
        verbs::ADMIT,
        form::ADMIT_ARGS,
        form::SERVER_ANSWER,
        by(verbs::DISABLE),
    );
    // Outside text reaches a reader that the screen would have kept it from. No verb takes that back: switching
    // the server off stops its calls and leaves the lifted text shown, so the undo is not stated (the brief names
    // `tools.disable`).
    let mut admit_flagged = write(
        verbs::ADMIT_FLAGGED,
        form::ADMIT_FLAGGED_ARGS,
        form::TOOL_ANSWER,
        Undo::Unstated,
    );
    admit_flagged.losses = vec![Loss::SecretLeaving];
    // An attestation is taken back by nothing here: a changed declaration ends it, a new one replaces it.
    let attest = write(
        verbs::ATTEST,
        form::ATTEST_ARGS,
        form::SERVER_ANSWER,
        Undo::Unstated,
    );
    let refresh = write(
        verbs::REFRESH,
        form::REFRESH_ARGS,
        form::SERVER_ANSWER,
        Undo::Unstated,
    )
    .calling(ports::MODULE, ports::MODULE_DESCRIBE)
    .calling(ports::EXIT, ports::EXIT_READ);
    // The job's verb: the same listing and compare, for the server the arming names. Reversible work under the
    // pack's own Grant, so it fires with no ask. The body runs it for the pack's own act alone; it is in no role.
    let refresh_due = write(
        verbs::REFRESH_DUE,
        form::NOTHING,
        form::NOTHING,
        Undo::Unstated,
    )
    .calling(ports::MODULE, ports::MODULE_DESCRIBE)
    .calling(ports::EXIT, ports::EXIT_READ);
    // Neither restores what the other changed: a disabled server is switched on by a new registration's slate.
    let disable = write(
        verbs::DISABLE,
        form::SERVER_REF,
        form::SERVER_ANSWER,
        Undo::Unstated,
    );
    let remove = write(
        verbs::REMOVE,
        form::SERVER_REF,
        form::SERVER_ANSWER,
        Undo::Unstated,
    );
    // CHOICE[call-class]: the three call verbs. A reading tool is a read: its answer arrives inside the act and is
    // not kept. A writing tool is declared as an effect (refused before its plan until G19); what a server did
    // cannot be taken back from here.
    let call_read = VerbDecl::read(verbs::CALL_READ, form::CALL_ARGS, form::CALL_REPLY)
        .calling(ports::EXIT, ports::EXIT_READ)
        .calling(ports::MODULE, ports::MODULE_PLAN);
    let leaving = |verb: VerbDecl| {
        verb.calling(ports::EXIT, ports::EXIT_EFFECT)
            .calling(ports::MODULE, ports::MODULE_PLAN)
    };
    let call_write = leaving(VerbDecl::write(
        verbs::CALL_WRITE,
        form::CALL_ARGS,
        form::CALL_ANSWER,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effects::CALL],
    ));
    // A send is its own verb: an outbound send, one way, whose loss is a secret leaving (the ask names a send).
    let mut call_send = leaving(VerbDecl::write(
        verbs::CALL_SEND,
        form::CALL_ARGS,
        form::CALL_ANSWER,
        OUTBOUND_SEND,
        Undo::OneWay,
        &[effects::CALL],
    ));
    call_send.losses = vec![Loss::SecretLeaving];
    // A destructive call may also send (a writing tool's lister said nothing, a batch both deletes and shares): its
    // ask names both losses.
    let mut call_destructive = leaving(VerbDecl::write(
        verbs::CALL_DESTRUCTIVE,
        form::CALL_ARGS,
        form::CALL_ANSWER,
        DELETE_ITEMS,
        Undo::OneWay,
        &[effects::CALL],
    ));
    call_destructive.losses = vec![Loss::DataWithNoCopy, Loss::SecretLeaving];
    vec![
        register,
        admit,
        admit_flagged,
        attest,
        refresh,
        refresh_due,
        disable,
        remove,
        call_read,
        call_write,
        call_destructive,
        call_send,
        // Only the Owner's explicit list opens the Events extension. Binding is entirely local.
        write(
            events::LIST,
            form::SERVER_REF,
            form::NOTHING,
            Undo::Unstated,
        )
        .calling(ports::EXIT, ports::EXIT_READ),
        VerbDecl::read(events::READ, form::SERVER_REF, events::STATUS),
        write(
            events::BIND,
            events::BIND_ARGS,
            form::NOTHING,
            Undo::Unstated,
        ),
        VerbDecl::read(verbs::CATALOG, form::CATALOG_ARGS, form::CATALOG),
        VerbDecl::read(verbs::DESCRIBE, form::TOOL_REF, form::TOOL_DESCRIBED),
    ]
}

/// What `tools.parse.bounds` is read as when its row does not read: the old code's numbers.
const PARSE_BOUNDS_UNREADABLE: [(&str, i64); 9] = [
    ("document_bytes", 16_777_216),
    ("schema_bytes", 65_536),
    ("manifest_bytes", 4_194_304),
    ("reply_bytes", 16_777_216),
    ("schema_depth", 128),
    ("ref_depth", 8),
    ("nodes", 20_000),
    ("typescript_bytes", 16_384),
    ("typescript_depth", 32),
];

/// The Setting keys. The three that guard outside text steering an agent, a secret leaving and data with no copy
/// are RISKY; the source level, cadence and parsers' bounds are NORMAL.
fn declared_keys() -> Vec<KeyDecl> {
    // The default names the nesting depths alone: a size or a count it does not name has no bound.
    let mut b = ParseBounds::default();
    let depths = Value::Map(
        b.entries()
            .into_iter()
            .filter(|(_, n)| **n != usize::MAX)
            .map(|(name, n)| (name.to_string(), Value::Int(*n as i64)))
            .collect::<BTreeMap<_, _>>(),
    );
    let unreadable = PARSE_BOUNDS_UNREADABLE.map(|(name, n)| (name.to_string(), Value::Int(n)));
    vec![
        KeyDecl::new(
            keys::CALL_UNQUALIFIED,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .risky(),
        KeyDecl::new(
            keys::DESTRUCTIVE_PREVIEW,
            Value::Bool(true),
            Value::Bool(true),
            CompareRule::TrueIsStricter,
        )
        .risky(),
        KeyDecl::new(
            keys::SCREEN_ON,
            Value::Bool(true),
            Value::Bool(true),
            CompareRule::TrueIsStricter,
        )
        .risky(),
        KeyDecl::new(
            keys::SCREEN_KNOWN_BAD_PATTERNS,
            Value::List(Vec::new()),
            Value::List(Vec::new()),
            CompareRule::NotComparable,
        )
        .risky(),
        KeyDecl::new(
            keys::REFRESH_EVERY_S,
            Value::Int(0),
            Value::Int(0),
            CompareRule::NotComparable,
        ),
        KeyDecl::new(
            keys::PARSE_BOUNDS,
            depths,
            Value::Map(BTreeMap::from(unreadable)),
            CompareRule::NotComparable,
        ),
        source_level::key(),
    ]
}

/// Who may do what by default (the brief: "Owner registers and attests, Member holds read and call"): a member
/// reads the catalog and calls. Registering, admitting, refreshing and switching off are in no role: the Owner
/// does them, or a person he gives the power. Attesting and admitting a flagged tool are his own calls alone
/// (the body checks).
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, MEMBER};
    use verbs::*;
    vec![
        RolePreset {
            role: ADMIN,
            powers: [events::LIST, events::BIND, events::READ]
                .into_iter()
                .map(|v| act_power_name(v.as_str()).expect("tools event act power"))
                .collect(),
        },
        RolePreset {
            role: MEMBER,
            powers: vec![
                CATALOG,
                DESCRIBE,
                CALL_READ,
                CALL_WRITE,
                CALL_DESTRUCTIVE,
                CALL_SEND,
            ],
        },
    ]
}

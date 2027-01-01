//! The declaration of the import pack: data only; the core installs, pins and judges by it.

mod source_level;

use crate::forms::names as form;
use crate::{EFFECT_IMPORT_ROWS, JOB_RESCAN, PACK, keys, kinds, port, receipts, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{
    AbsentEnd, ChangeHook, CompareRule, KeyDecl, Loss, Value, ValueType,
};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, Shape};
use core_pack_api::{
    ActPowerDecl, BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation,
    Reach, RolePreset, Undo, VerbDecl, Version, Words, act_power_name,
};
use std::collections::BTreeMap;

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 10, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// What `import.parse.bounds` holds while its row cannot be read, each the old code's number (the old notes import,
/// the history decoders' record bound, the hook transcript's log bound, a title's length). By default the map names
/// none of them: a bound nobody has set is no bound.
pub const PARSE_BOUNDS_UNREADABLE: [(&str, i64); 4] = [
    ("note_bytes", 1_048_576),
    ("record_bytes", 134_217_728),
    ("hook_log_bytes", 67_108_864),
    ("title_bytes", 256),
];

/// The default cadence of the rescan job: the old folder worker's 300 seconds.
pub const RESCAN_EVERY_MS: u64 = 300_000;

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl {
        name: EFFECT_IMPORT_ROWS,
        guarded: false,
    }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.act_powers = vec![
        ActPowerDecl::shut(verbs::UPLOAD_DISCARD, Loss::DataWithNoCopy),
        ActPowerDecl::open(verbs::SOURCE_DETACH),
        ActPowerDecl::open(verbs::RUN),
        ActPowerDecl::open(verbs::BATCH_UNDO),
        ActPowerDecl::open(verbs::PLAN),
    ];
    // One rescan of every standing source another pack fills, once in the vault: on the home machine, and a run
    // whose lease ran out may be taken again (a run of the same items again writes nothing twice).
    d.jobs = vec![
        JobDecl::new(JOB_RESCAN, When::Setting(keys::RESCAN_EVERY))
            .on_the_home_machine()
            .may_be_taken_again()
            .under_power(JOB_RESCAN),
    ];
    // Undo archives a keeper session through the core, not as a row of this pack's.
    d.grant_asked = GrantAsked {
        powers: [
            JOB_RESCAN,
            core_pack_api::decls::grant::powers::READ,
            core_pack_api::decls::grant::powers::ARCHIVE,
            Name::new("talk.session.ingest"),
        ]
        .into_iter()
        .collect(),
    };
    d.ports_offered = vec![
        PortDecl::new(port::SOURCE, form::READ_ASKED, form::ITEM_READ)
            .with(PortOperation::new(
                port::DESCRIBE,
                Reach::Inside,
                form::DESCRIBE_ASKED,
                form::DESCRIBED,
            ))
            .with(PortOperation::new(
                port::LIST,
                Reach::Inside,
                form::LIST_ASKED,
                form::LISTED,
            ))
            .with(PortOperation::new(
                port::READ,
                Reach::Inside,
                form::READ_ASKED,
                form::ITEM_READ,
            )),
    ];
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: receipts::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // What an item became: an Entity with a text document, found by the core's search, erased with its lineage and
    // archive mark; its original is the row's large bytes and goes with it.
    let mut document = KindDecl::new(
        kinds::DOCUMENT,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    document.indexed = Indexed {
        words: true,
        vector: false,
        graph: false,
    };
    // The hash of its landed text is a row keyed under it (`<id>/landed`): an erase of the document takes it.
    // So is each tool call found in its history (`<id>/call/<n>`): the tool's name is the source's word.
    document.erased_with = vec![
        kinds::LANDED,
        kinds::FOUND_CALL,
        kinds::CHUNK,
        KIND_LINEAGE,
        KIND_ARCHIVE_MARK,
    ];
    // One chunk of a document's text: an Entity with a text document too, but found by its words AND by its
    // vector (the document itself stays words alone: its chunks are the vector's unit). It is written from its
    // document and from its source, so the erase of either takes it, with its lineage and archive mark.
    let mut chunk = KindDecl::new(
        kinds::CHUNK,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    );
    chunk.indexed = Indexed {
        words: true,
        vector: true,
        graph: false,
    };
    chunk.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    // Tables of the pack's own: ids, counts, states and moments; no word of the material, and no hash of it
    // outside the row that goes with its document.
    let plain = |kind: Name| KindDecl::new(kind.clone(), kind, Shape::Table);
    // A file handed in is read by a run on the machine it was handed to. Its taking by a run and its discard are
    // plain deletes, which no other machine would hear of: the kind stays on one machine, so that after an erase
    // of the document it became no other machine holds its bytes or gives them back. A file a run KEEPS (it holds
    // bytes the run did not land) is written from its source and from every document landed from it: an erase of
    // any of them takes it.
    let upload = plain(kinds::UPLOAD).stays_on_one_machine("a file handed in is read by a run on the machine it was handed to, and its removal is not carried");
    // The erase of a source takes what it brought: its items (keyed under it), and the documents and kept files
    // written from it, each with what goes with it (a document's landed hash and found calls).
    let mut source = plain(kinds::SOURCE);
    source.erased_with = vec![
        kinds::ITEM,
        kinds::DOCUMENT,
        kinds::CHUNK,
        kinds::UPLOAD,
    ];
    vec![
        document.both_stand(),
        chunk.both_stand(),
        // A project's repository by name: a name the Owner chose, an id and a flag.
        plain(kinds::REPO_BINDING),
        plain(kinds::LANDED),
        plain(kinds::FOUND_CALL),
        upload,
        source.both_stand(),
        plain(kinds::BATCH),
        plain(kinds::ITEM),
        plain(kinds::SESSION_LEDGER),
    ]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_IMPORT_ROWS];
    let write = |name: Name, input: Name, output: Name, undo: Undo| {
        VerbDecl::write(name, input, output, classes::REVERSIBLE_WORK, undo, &fx)
    };
    vec![
        write(
            verbs::UPLOAD_PUT,
            form::UPLOAD_PUT,
            form::UPLOADED,
            Undo::ByVerb {
                verb: verbs::UPLOAD_DISCARD,
            },
        ),
        // A discard destroys the bytes handed in, which may be their last copy: a delete of items with no way back.
        VerbDecl {
            losses: vec![Loss::DataWithNoCopy],
            ..VerbDecl::write(
                verbs::UPLOAD_DISCARD,
                form::UPLOAD_NAMED,
                form::UPLOADED,
                classes::DELETE_ITEMS,
                Undo::OneWay,
                &fx,
            )
        },
        write(
            verbs::SOURCE_ATTACH,
            form::ATTACH,
            form::SOURCE_STATED,
            Undo::ByVerb {
                verb: verbs::SOURCE_DETACH,
            },
        )
        .calling(port::SOURCE, port::DESCRIBE),
        // A detach keeps what the source brought; attaching again is `import.source.attach` of a new source.
        write(
            verbs::SOURCE_DETACH,
            form::SOURCE_NAMED,
            form::SOURCE_STATED,
            Undo::Unstated,
        ),
        // A run takes the file handed in when everything in it landed. It takes it WITH bytes it did not land only
        // on its caller's word (`Run::lose_unlanded`), where the file cannot be kept: data with no copy.
        VerbDecl {
            losses: vec![Loss::DataWithNoCopy],
            ..write(
                verbs::RUN,
                form::RUN,
                form::RAN,
                Undo::ByVerb {
                    verb: verbs::BATCH_UNDO,
                },
            )
            .calling(port::SOURCE, port::LIST)
            .calling(port::SOURCE, port::READ)
        },
        // The way back of an archive is Memory's restore, which an undo cannot name; a later run lands the items again
        // as new versions, which is no exact undo: said Unstated.
        write(
            verbs::BATCH_UNDO,
            form::BATCH_NAMED,
            form::UNDONE,
            Undo::Unstated,
        ),
        // The job's verb. Called by hand it rescans the sources of the call's place alone. Each rescan is a run,
        // whose way back is the undo of its batch: the job itself names none.
        write(
            JOB_RESCAN,
            form::RESCAN_ASKED,
            form::RESCANNED,
            Undo::Unstated,
        )
        .calling(port::SOURCE, port::LIST)
        .calling(port::SOURCE, port::READ),
        VerbDecl::read(verbs::PLAN, form::RUN, form::PLANNED).calling(port::SOURCE, port::LIST),
        VerbDecl::read(verbs::READ, form::READ, form::READ_ANSWER),
        VerbDecl::read(verbs::OKF_WRITE, form::OKF_ASKED, form::OKF_WRITTEN),
        VerbDecl::read(
            verbs::ARCHIVE_CHECK,
            form::UPLOAD_NAMED,
            form::ARCHIVE_CHECKED,
        ),
        write(
            verbs::SESSION,
            form::SESSION_ASKED,
            form::SESSION_IMPORTED,
            Undo::Unstated,
        ),
        // One delta of a watched folder is one batch, as a run's: its way back is the undo of that batch.
        write(
            verbs::FOLDER_DELTA,
            form::FOLDER_DELTA,
            form::RAN,
            Undo::ByVerb {
                verb: verbs::BATCH_UNDO,
            },
        ),
        VerbDecl::read(verbs::SEARCH, form::SEARCH_ASKED, form::SEARCH_HITS),
        // A binding is put again to change it: the same verb is its way back.
        write(
            verbs::REPO_BIND,
            form::REPO_BIND,
            form::REPO_BIND,
            Undo::Unstated,
        ),
        VerbDecl::read(verbs::REPO_LIST, form::REPO_LIST_ASKED, form::REPO_LISTED),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let unreadable = Value::Map(
        PARSE_BOUNDS_UNREADABLE
            .iter()
            .map(|(name, n)| (name.to_string(), Value::Int(*n)))
            .collect::<BTreeMap<_, _>>(),
    );
    let every = Trigger::Every {
        period_ms: RESCAN_EVERY_MS,
        first: None,
    }
    .to_value();
    vec![
        KeyDecl::new(
            keys::RESCAN_EVERY,
            every.clone(),
            every,
            CompareRule::NotComparable,
        )
        .on_change(ChangeHook {
            jobs_armed_again: vec![JOB_RESCAN],
            waits_cleared: Vec::new(),
        }),
        KeyDecl::new(
            keys::PARSE_BOUNDS,
            Value::Map(BTreeMap::new()),
            unreadable,
            CompareRule::NotComparable,
        ),
        // A cap nobody has set is no cap; one that is set binds.
        KeyDecl::new(
            keys::ARCHIVE_ENTRIES_ASK,
            Value::Absent,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int),
        KeyDecl::new(
            keys::TOOLS_LAND,
            Value::Bool(true),
            Value::Bool(false),
            CompareRule::NotComparable,
        ),
        source_level::decl(),
        // The vault's own routing rules: none by default, and no order between two lists of them.
        KeyDecl::new(
            keys::ROUTE_RULES,
            Value::List(Vec::new()),
            Value::List(Vec::new()),
            CompareRule::NotComparable,
        ),
    ]
}

/// The brief's presets: a Member holds the run and the reads (the read, the search, the list of repositories), into
/// a place they reach; every other verb is an
/// Owner's, or a holder's under a Grant that names it.
fn role_presets() -> Vec<RolePreset> {
    vec![
        RolePreset {
            role: roles::DEPUTY,
            powers: vec![verbs::SESSION],
        },
        RolePreset {
            role: roles::ADMIN,
            powers: vec![
                verbs::SESSION,
                act_power_name(verbs::SOURCE_DETACH.as_str()).expect("import.power.source_detach"),
                act_power_name(verbs::BATCH_UNDO.as_str()).expect("import.power.batch_undo"),
                act_power_name(verbs::PLAN.as_str()).expect("import.power.plan"),
            ],
        },
        RolePreset {
            role: roles::STEWARD,
            powers: vec![verbs::SESSION],
        },
        RolePreset {
            role: roles::MEMBER,
            powers: vec![
                verbs::RUN,
                act_power_name(verbs::RUN.as_str()).expect("import.power.run"),
                verbs::READ,
                verbs::SESSION,
                // The two reads of a corpus collection, as the read is theirs.
                verbs::SEARCH,
                verbs::REPO_LIST,
            ],
        },
        RolePreset {
            role: roles::DELEGATE,
            powers: vec![verbs::SESSION],
        },
    ]
}

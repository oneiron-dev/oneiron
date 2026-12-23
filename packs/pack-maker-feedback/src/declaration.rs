//! The declaration of the maker-feedback pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{PACK, effects, keys, kinds, ports, purposes, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, Loss, Value, ValueType};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, Shape};
use core_pack_api::{
    ActPowerDecl, BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl,
    PortOperation, Reach, RolePreset, Undo, VerbDecl, Version, Words, act_power_name,
};

pub const VERSION: Version = Version::new(0, 4, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");
/// How the Coach reads one arrived item and proposes findings.
pub const TRIAGE_SKILL: &[u8] = include_bytes!("../skills/feedback-triage/SKILL.md");

/// The code host of the request table: the one host whose shapes the pack knows before a maker is bound.
pub const CODE_HOST: &str = "api.github.com";

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![
        EffectDecl {
            name: effects::DELIVERY,
            guarded: false,
        },
        EffectDecl {
            name: effects::ROWS,
            guarded: false,
        },
    ];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.act_powers = vec![
        ActPowerDecl::open(verbs::BUNDLE_DROP),
        ActPowerDecl::open(verbs::RETRY),
    ];
    d.ports_offered = vec![
        PortDecl::new(ports::DELIVERY, form::REQUEST_FRAME, form::FAR_ANSWER).with(
            PortOperation::new(
                ports::POST,
                Reach::EffectOutside,
                form::REQUEST_FRAME,
                form::FAR_ANSWER,
            ),
        ),
    ];
    // Nobody can ask a maker's host what became of a send: an unknown outcome stays "uncertain" and nothing
    // leaves again by itself (the brief's sentence 4).
    d.never_sent_again = vec![(ports::DELIVERY, ports::POST)];
    d.words = Words {
        purposes: purposes::ALL
            .iter()
            .map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name"))
            .collect(),
        receipt_words: words::RECEIPT_WORDS.to_vec(),
        error_words: words::ERROR_WORDS.to_vec(),
        role_presets: role_presets(),
    };
    // What no person starts: the entry at which the core tells the outcome of a send, and Memory's read for it;
    // and the read verbs of other packs the body calls inside a caller's act (every holder on the
    // way of a nested call holds its power).
    use core_pack_api::decls::grant::powers::READ;
    // NAMES[hubs], NAMES[self-heal], NAMES[model-routing]: the filter's call of the hub, and the hub's own verbs
    // its walk calls inside the caller's act (a call that is kept and not paid).
    let theirs = [
        "hubs.origin",
        "heal.issues.list",
        "model.tag",
        "model.bind",
        "model.attempt.free",
    ];
    d.grant_asked = GrantAsked {
        powers: [verbs::SEND_SETTLE, READ]
            .into_iter()
            .chain(theirs.map(Name::new))
            .collect(),
    };
    d.files = vec![
        FileDecl::of("PACK.md", PACK_TEXT),
        FileDecl::of("skills/feedback-triage/SKILL.md", TRIAGE_SKILL),
    ];
    d.requests = declared_requests();
    d
}

/// The table of outside requests: one row for every shape the pack sends. The code host's shape for filing an
/// issue is known and declared (ruling (b): its terms are not policed). A maker's own address is read from the
/// row an Owner bound, a host known only at run time: its row is the destination of the maker's kept login, a
/// POST to the bound path, and it covers only a request that carries that login to its binding's destination.
/// A send with no login to such a host has no row and does not leave (need G19). The read of a maker's issues
/// is not built, so its shape is not declared. The row at the login's destination names every path (`/**`): a
/// maker's own inbox is at a path of the maker's choosing. It does not widen the code host: a binding there is
/// taken only at the path of a repository's issues (`body/maker.rs`, `address_taken`), so the first row is the
/// only shape a login is carried to at the code host.
fn declared_requests() -> RequestTable {
    RequestTable {
        shapes: vec![
            RequestShape {
                host: CODE_HOST.into(),
                method: "POST".into(),
                path: "/repos/*/*/issues".into(),
                class: RequestClass::Send,
            },
            RequestShape::at_the_bound_logins_destination("POST", "/**", RequestClass::Send),
        ],
    }
}

/// The kinds, each with what it is erased with.
fn declared_kinds() -> Vec<KindDecl> {
    let record = |name: Name, erased_with: Vec<Name>| KindDecl {
        erased_with,
        ..KindDecl::new(name, TABLE_RECORD, Shape::Record)
    };
    let side = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let with_delivery = || vec![kinds::DELIVERY, KIND_LINEAGE, KIND_ARCHIVE_MARK];
    vec![
        // A bundle keeps the exact bytes of a send; the state of the send is a row of the pack's own keyed under
        // the record, which the record's erase takes.
        record(kinds::BUNDLE, with_delivery())
            .stays_on_one_machine("a bundle stays on the machine that holds its send"),
        KindDecl {
            erased_with: with_delivery(),
            ..KindDecl::new(
                kinds::INTERVIEW,
                TABLE_ENTITY,
                Shape::Entity {
                    document: Some(DocumentForm::Text),
                },
            )
            .both_stand()
        },
        KindDecl {
            indexed: Indexed {
                words: true,
                vector: false,
                graph: false,
            },
            ..record(kinds::ARRIVED, side.clone())
        },
        KindDecl::new(kinds::DELIVERY, kinds::TABLE_DELIVERY, Shape::Table),
        KindDecl {
            erased_with: side,
            ..KindDecl::new(kinds::MAKER, TABLE_ENTITY, Shape::Entity { document: None })
        },
        KindDecl::new(kinds::FLOOD, kinds::TABLE_FLOOD, Shape::Table)
            .stays_on_one_machine("the flood window counts what this machine took in"),
    ]
}

/// The verbs. Every one acts at the call's place.
fn declared_verbs() -> Vec<VerbDecl> {
    let work = |name: Name, input: Name, output: Name, undo: Undo| {
        VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &[effects::ROWS])
    };
    let by = |verb: Name| Undo::ByVerb { verb };
    // A send to a maker: one request through the one port; a secret leaving; its outcome settles the pack's own
    // row. A person's send names its one recipient in the frame (the maker's bound address): the Gate resolves
    // whose it is.
    let sending = |name: Name, input: Name, output: Name| {
        let mut verb = VerbDecl::write(
            name,
            input,
            output,
            OUTBOUND_SEND,
            Undo::OneWay,
            &[effects::DELIVERY, effects::ROWS],
        )
        .calling(ports::DELIVERY, ports::POST);
        verb.losses = vec![Loss::SecretLeaving];
        verb.reads_recipients = true;
        verb.on_outcome = Some(verbs::SEND_SETTLE);
        verb
    };
    let core_only = |name: Name, input: Name, output: Name| VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::write(
            name,
            input,
            output,
            STANDING_GRANT_WORK,
            Undo::Unstated,
            &[effects::ROWS],
        )
    };
    vec![
        VerbDecl::read(verbs::ROUTE, form::ISSUE_REF, form::ROUTED),
        // A preview keeps the bundle; a drop closes it; a preview after a drop keeps a new one.
        work(
            verbs::PREVIEW,
            form::PREVIEW_ARGS,
            form::PREVIEWED,
            by(verbs::BUNDLE_DROP),
        ),
        // The bytes of a bundle are the words of the report: a read answers them, and a read's answer is not kept.
        VerbDecl::read(verbs::BUNDLE_READ, form::BUNDLE_REF, form::BUNDLE_SEEN),
        work(
            verbs::BUNDLE_DROP,
            form::BUNDLE_REF,
            form::DELIVERY_MOVED,
            by(verbs::PREVIEW),
        ),
        sending(verbs::SEND, form::SEND_ARGS, form::DELIVERY_MOVED),
        sending(verbs::RETRY, form::RETRY_ARGS, form::DELIVERY_MOVED),
        core_only(verbs::SEND_SETTLE, form::OUTCOME_TOLD, form::NOTHING),
        // A close deletes an interview that was not settled: it takes back the open. A submit replaces the text
        // and no verb puts the earlier text back; nothing restores a deleted digest: both state no undo.
        work(
            verbs::INTERVIEW_OPEN,
            form::INTERVIEW_OPEN,
            form::INTERVIEW_MOVED,
            by(verbs::INTERVIEW_CLOSE),
        ),
        work(
            verbs::INTERVIEW_SUBMIT,
            form::INTERVIEW_SUBMIT,
            form::INTERVIEW_MOVED,
            Undo::Unstated,
        ),
        VerbDecl::read(
            verbs::INTERVIEW_READ,
            form::INTERVIEW_REF,
            form::INTERVIEW_SEEN,
        ),
        sending(
            verbs::INTERVIEW_SETTLE,
            form::INTERVIEW_SETTLE,
            form::DELIVERY_MOVED,
        ),
        work(
            verbs::INTERVIEW_CLOSE,
            form::INTERVIEW_REF,
            form::INTERVIEW_MOVED,
            Undo::Unstated,
        ),
        work(
            verbs::MAKER_BIND,
            form::MAKER_BIND,
            form::MAKER_MOVED,
            by(verbs::MAKER_UNBIND),
        ),
        work(
            verbs::MAKER_UNBIND,
            form::MAKER_REF,
            form::MAKER_MOVED,
            by(verbs::MAKER_BIND),
        ),
        // What landed is taken back by Memory's archive or erase, which a pack cannot name as an undo.
        work(verbs::TAKE, form::TAKE_ARGS, form::TAKEN, Undo::Unstated),
        VerbDecl::read(verbs::ARRIVED_LIST, form::LIST_ARGS, form::ARRIVED),
        VerbDecl::read(verbs::SENT_LIST, form::LIST_ARGS, form::SENT),
    ]
}

/// The Setting keys, each with its default and its mark. The plain connection stands before a secret leaving
/// and is RISKY (the brief's ruling (a)); the inbox's three are normal. The flood keys are the only limit of the
/// pack's on what comes in, and none is set by default: it holds no bound of bytes of its own (a frame's bounds are
/// the core's).
fn declared_keys() -> Vec<KeyDecl> {
    let off = |name: Name| {
        KeyDecl::new(
            name,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
    };
    // A count nobody has set is no limit; one that is set binds.
    let not_set = |name: Name| {
        KeyDecl::new(
            name,
            Value::Absent,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
    };

    vec![
        // Intent 8613: the Owner may relax the encrypted connection; off and unreadable keep it required.
        off(keys::SEND_PLAIN_HTTP).risky(),
        off(keys::INBOX_OPEN),
        not_set(keys::INBOX_FLOOD_PER_SENDER),
        not_set(keys::INBOX_FLOOD_ALL),
    ]
}

/// Who may do what by default: a Member and a Guest preview and drop; a Member keeps an interview digest of her
/// own and gives her own yes to it (her send still asks, by the vault's table); an Admin sends, binds and retries
/// (the Owner holds every power).
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, GUEST, MEMBER};
    use verbs::*;
    let drop_power = act_power_name(BUNDLE_DROP.as_str()).expect("feedback.power.bundle.drop");
    let retry_power = act_power_name(RETRY.as_str()).expect("feedback.power.retry");
    let previewing = vec![ROUTE, PREVIEW, BUNDLE_READ, BUNDLE_DROP, drop_power];
    let member: Vec<Name> = previewing
        .iter()
        .cloned()
        .chain([
            INTERVIEW_OPEN,
            INTERVIEW_SUBMIT,
            INTERVIEW_READ,
            INTERVIEW_CLOSE,
            INTERVIEW_SETTLE,
        ])
        .collect();
    let admin: Vec<Name> = member
        .iter()
        .cloned()
        .chain([
            SEND,
            RETRY,
            retry_power,
            MAKER_BIND,
            MAKER_UNBIND,
            ARRIVED_LIST,
            SENT_LIST,
            TAKE,
        ])
        .collect();
    vec![
        RolePreset {
            role: ADMIN,
            powers: admin,
        },
        RolePreset {
            role: MEMBER,
            powers: member,
        },
        RolePreset {
            role: GUEST,
            powers: previewing,
        },
    ]
}

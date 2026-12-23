//! The declaration of the e-sign pack: data only. It names what a body of this crate reads, writes or ends in,
//! and nothing else.
use crate::forms::names as form;
use crate::{EFFECT_ROWS, EFFECT_SENT_OUTSIDE, PACK, keys, kinds, port, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{owner_open_key, roles};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{
    AbsentEnd, CompareRule, KeyDecl, Loss, PlaceKind, Value, ValueType,
};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation,
    Reach, RolePreset, Undo, VerbDecl, Version, Words, WorkDecl,
};

pub const VERSION: Version = Version::new(0, 4, 0);

/// The rules that come with the pack (version 1): shipped by hash, bytes unchanged. Its rows quote laws.
pub const RULES_SEED: &[u8] = include_bytes!("../rules_seed_v1.json");
/// The version the shipped rules name themselves (`pack_version` of the file; a test holds the two together).
pub const RULES_SEED_VERSION: u32 = 1;

/// The version of the text a signer is shown before a review: the shipped rules, by their id and version. A
/// review names it, and the event keeps it with the hash of the rules' bytes.
pub fn disclosure_version() -> String {
    format!("{}/{RULES_SEED_VERSION}", crate::rule_pack::RULE_PACK_ID)
}

/// The text for models that says what the pack is for. The core stores and hashes it and does not read it.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The wait before the seal work is tried again: the old seal queue's first retry, 15 seconds.
pub const SEAL_RETRY_MS: i64 = 15_000;

/// The old reminder steps in days: the first after 5, then every 2, none after 30.
pub const REMIND_STEPS_DAYS: [i64; 3] = [5, 2, 30];

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![
        EffectDecl {
            name: EFFECT_ROWS,
            guarded: false,
        },
        EffectDecl {
            name: EFFECT_SENT_OUTSIDE,
            guarded: false,
        },
    ];
    d.ports_offered = vec![seal_port()];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // Armed for one request at the end of its window, as the pack's own act at the request's place.
    // A firing that failed is tried again without a person. It fires on the machine where it was armed.
    d.jobs = vec![
        JobDecl::new(verbs::EXPIRE, When::PerArming)
            .at_its_subject()
            .under_power(verbs::EXPIRE)
            .may_be_taken_again(),
    ];
    // The seal is work the last answer owes: tried again without a person until a sealed copy verifies.
    d.work = vec![WorkDecl::new(verbs::SEAL_STEP).may_be_taken_again(&[])];
    d.words = Words {
        purposes: crate::purposes::NAMES.to_vec(),
        receipt_words: crate::receipts::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // The Grant the pack asks for itself: the seal work and the expiry job, and not `esign.send`.
    // The two deletes are asked for the discard of a draft: the core judges each for the caller as well.
    use core_pack_api::decls::grant::powers::{DELETE, DELETE_OWN, READ};
    d.grant_asked = GrantAsked {
        powers: [verbs::SEAL_STEP, verbs::EXPIRE, READ, DELETE, DELETE_OWN]
            .into_iter()
            .collect(),
    };
    d.files = vec![
        FileDecl::of("PACK.md", PACK_TEXT),
        FileDecl::of("rules_seed_v1.json", RULES_SEED),
    ];
    d
}

/// The port `esign.seal`: five operations, all inside the vault; ONE pack fills each call, named by the caller.
fn seal_port() -> PortDecl {
    PortDecl::new(port::SEAL, port::FORM_SEAL_REQUEST, port::FORM_SEAL_ANSWER)
        .with(PortOperation::new(
            port::INSPECT,
            Reach::Inside,
            port::FORM_INSPECT_REQUEST,
            port::FORM_INSPECTED,
        ))
        .with(PortOperation::new(
            port::CLEAN,
            Reach::Inside,
            port::FORM_CLEAN_REQUEST,
            port::FORM_CLEANED,
        ))
        .with(PortOperation::new(
            port::SEAL_ITEM,
            Reach::Inside,
            port::FORM_SEAL_REQUEST,
            port::FORM_SEAL_ANSWER,
        ))
        .with(PortOperation::new(
            port::VERIFY,
            Reach::Inside,
            port::FORM_VERIFY_REQUEST,
            port::FORM_VERIFY_ANSWER,
        ))
        .with(PortOperation::new(
            port::RENEW,
            Reach::Inside,
            port::FORM_RENEW_REQUEST,
            port::FORM_SEAL_ANSWER,
        ))
}

// CHOICE[SIGN-1]: the request is rows of the pack's own tables and no entity.
// CHOICE[SIGN-2]: the events are the one record of who did what; there is no second audit table.
fn declared_kinds() -> Vec<KindDecl> {
    use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
    let mut request = KindDecl::new(kinds::REQUEST, kinds::REQUEST, Shape::Table);
    // What goes with a request: its first event's record, which stands at the request's own id (and with that
    // record every event written from it), and the rows keyed under the request's stored id.
    request.erased_with = vec![
        kinds::EVENT,
        kinds::EVENT_REF,
        kinds::ITEM,
        kinds::SEALED,
        kinds::SIGNATURE_IMAGE,
        kinds::LINK,
    ];
    // An event is content: a record of Memory's, in no index, erased with its lineage and archive mark. With the
    // first event's record go the later ones, which are written from it, and the rows keyed under the request's
    // id (the record stands at that id): by an erase, and by the delete a discard of a draft asks, which Memory
    // marks so that no copy another machine holds comes back. The request's own row is not named here: after a
    // discard it stays, as the fence.
    let mut event = KindDecl::new(kinds::EVENT, TABLE_RECORD, Shape::Record);
    event.erased_with = vec![
        kinds::EVENT,
        kinds::EVENT_REF,
        kinds::ITEM,
        kinds::SEALED,
        kinds::SIGNATURE_IMAGE,
        kinds::LINK,
        KIND_LINEAGE,
        KIND_ARCHIVE_MARK,
    ];
    let table = |kind: Name| KindDecl::new(kind.clone(), kind, Shape::Table);
    vec![
        request,
        event,
        table(kinds::EVENT_REF),
        table(kinds::ITEM),
        table(kinds::SEALED),
        table(kinds::SIGNATURE_IMAGE),
        table(kinds::LINK),
    ]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let under_read = |verb: VerbDecl| VerbDecl {
        power: verbs::READ,
        ..verb
    };
    let fx = [EFFECT_ROWS];
    let write = |name, input, output, undo| {
        VerbDecl::write(name, input, output, classes::REVERSIBLE_WORK, undo, &fx)
    };
    let core_only = |name, input| VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::write(
            name,
            input,
            form::REQUEST_STATE,
            classes::STANDING_GRANT_WORK,
            Undo::Unstated,
            &fx,
        )
    };
    vec![
        VerbDecl::read(verbs::LIST, form::LIST_ARGS, form::LISTED),
        VerbDecl::read(verbs::READ, form::REQUEST_REF, form::REQUEST_SHOWN),
        // ONE rule for every read of a request: its bytes and its report are under the power of its read. A caller
        // who may not read the request reads no item, no sealed copy and no report of it.
        under_read(
            VerbDecl::read(verbs::VERIFY, form::ITEM_REF, port::FORM_VERIFY_ANSWER)
                .calling(port::SEAL, port::VERIFY),
        ),
        under_read(VerbDecl::read(
            verbs::ITEM_READ,
            form::ITEM_RANGE,
            form::BYTES,
        )),
        // Where no sealed copy stands, the copy's read asks the route why: a filler named that does not fill the port.
        under_read(
            VerbDecl::read(verbs::SEALED_READ, form::SEALED_RANGE, form::BYTES)
                .calling(port::SEAL, port::VERIFY),
        ),
        // A draft's fields are laid on pages the port's filler read: this pack decodes no PDF.
        write(
            verbs::DRAFT,
            form::DRAFT_ARGS,
            form::REQUEST_STATE,
            Undo::ByVerb {
                verb: verbs::DRAFT_DISCARD,
            },
        )
        .calling(port::SEAL, port::INSPECT),
        // An edit of a draft replaces its fields or its recipients whole, and no verb puts back what stood before:
        // the discard takes the whole draft away, not the edit. No undo is named.
        write(
            verbs::FIELDS_PLACE,
            form::FIELDS_ARGS,
            form::REQUEST_STATE,
            Undo::Unstated,
        )
        .calling(port::SEAL, port::INSPECT),
        write(
            verbs::RECIPIENTS_SET,
            form::RECIPIENTS_ARGS,
            form::REQUEST_STATE,
            Undo::Unstated,
        ),
        // A discard IS a delete of the draft's records (the core's `memory.delete_own`, or `memory.delete` for
        // another person's draft, as an act inside this one): the same class, one-way, and the loss said. A draft
        // is nobody's copy of anything: what is discarded is gone.
        VerbDecl {
            losses: vec![Loss::DataWithNoCopy],
            ..VerbDecl::write(
                verbs::DRAFT_DISCARD,
                form::REQUEST_REF,
                form::REQUEST_STATE,
                classes::DELETE_ITEMS,
                Undo::OneWay,
                &fx,
            )
        },
        // CHOICE[SIGN-3]: a notice goes by the send verb of the pack that owns the address; this pack keeps no outbox.
        // A send is one-way: a void ends the request, and takes back nothing that was shown outside.
        VerbDecl::write(
            verbs::SEND,
            form::REQUEST_REF,
            form::REQUEST_STATE,
            classes::OUTBOUND_SEND,
            Undo::OneWay,
            &[EFFECT_ROWS, EFFECT_SENT_OUTSIDE],
        )
        .calling(port::SEAL, port::INSPECT),
        // A window moves only later (the old rule): no extend takes an extend back, so no undo is named.
        write(
            verbs::EXTEND,
            form::EXTEND_ARGS,
            form::REQUEST_STATE,
            Undo::Unstated,
        ),
        write(
            verbs::VOID,
            form::VOID_ARGS,
            form::REQUEST_STATE,
            Undo::OneWay,
        ),
        // CHOICE[SIGN-9]: a reseal needs the Owner's power (no role holds it) and no further ask. It adds a version
        // and takes none away: no verb takes the request for it back.
        write(
            verbs::RESEAL,
            form::REQUEST_REF,
            form::REQUEST_STATE,
            Undo::Unstated,
        ),
        write(
            verbs::SIGN,
            form::SIGN_ARGS,
            form::SIGN_OUTPUT,
            Undo::OneWay,
        ),
        // An image stays with its request: no verb takes one back.
        write(
            verbs::SIGNATURE_PUT,
            form::SIGNATURE_ARGS,
            form::SIGNATURE_PUT,
            Undo::Unstated,
        ),
        core_only(verbs::SEAL_STEP, form::WORK_TRY)
            .calling(port::SEAL, port::SEAL_ITEM)
            .calling(port::SEAL, port::VERIFY),
        // The expiry's verb: the job's firing, or a holder of its power by hand. No verb takes an expiry back and
        // none is named: declared one-way, every firing would wait for the Owner's yes.
        write(
            verbs::EXPIRE,
            form::ARMED,
            form::REQUEST_STATE,
            Undo::Unstated,
        ),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let steps = Value::List(
        REMIND_STEPS_DAYS
            .iter()
            .map(|days| Value::Int(*days))
            .collect(),
    );
    vec![
        // The filler of the port, named by the caller: the core keeps no default filler.
        KeyDecl::new(
            keys::SEALER,
            Value::Text(String::new()),
            Value::Text(String::new()),
            CompareRule::NotComparable,
        ),
        // The level a seal is asked at: 0 (the baseline) to 3; the old seal task asked for the baseline.
        KeyDecl::new(
            keys::SEAL_PROFILE,
            Value::Int(0),
            Value::Int(3),
            CompareRule::LargerIsStricter,
        ),
        KeyDecl::new(
            keys::SEAL_RETRY_MS,
            Value::Int(SEAL_RETRY_MS),
            Value::Int(SEAL_RETRY_MS),
            CompareRule::NotComparable,
        ),
        // The rules a request is drafted under, kept in the request from then on. No window until the Owner sets
        // one: a request ends when its sender says so. A smaller window is stricter.
        KeyDecl::new(
            keys::WINDOW,
            Value::Absent,
            Value::Int(1),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int),
        KeyDecl::new(
            keys::REMIND_STEPS,
            steps.clone(),
            steps,
            CompareRule::NotComparable,
        ),
        KeyDecl::new(
            keys::REMIND_ON,
            Value::Bool(true),
            Value::Bool(true),
            CompareRule::NotComparable,
        ),
        // Who may bind the owner: closed, an automated sign act goes to a human.
        KeyDecl::new(
            keys::AGENT_MAY_SIGN,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .risky(),
        // Owner-access opening for `esign.reseal`: vault-level risky Setting, closed by default.
        KeyDecl::new(
            owner_open_reseal_key(),
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
    ]
}

/// The vault-level risky Setting key that opens `esign.reseal` (`esign.owner_open.reseal`).
pub(crate) fn owner_open_reseal_key() -> Name {
    owner_open_key(verbs::RESEAL.as_str()).expect("esign.reseal has an Owner opening key")
}

/// A member reads, drafts and signs in their own name; `esign.send`, `esign.void` and `esign.extend` are given by name.
fn role_presets() -> Vec<RolePreset> {
    let reads = [verbs::LIST, verbs::READ];
    vec![RolePreset {
        role: roles::MEMBER,
        powers: reads
            .into_iter()
            .chain([
                verbs::DRAFT,
                verbs::FIELDS_PLACE,
                verbs::RECIPIENTS_SET,
                verbs::DRAFT_DISCARD,
                verbs::SIGN,
                verbs::SIGNATURE_PUT,
            ])
            .collect(),
    }]
}

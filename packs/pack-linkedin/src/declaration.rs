//! The declaration of the linkedin pack, item by item (the brief, section 2; where it differs, the reason is here).

use crate::forms::{browser, identity, names as form};
use crate::{PACK, keys, kinds, port, verbs, words};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 3, 0);

/// The text for models (`PACK.md`).
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The effect of the pack's writes: its own two tables. Unguarded: it leaves nothing outside.
pub const ROWS: core_pack_api::base::register::Name = core_pack_api::base::register::Name::new("linkedin.rows");

/// The sends of a rolling day LinkedIn tolerates of one account, for messages and for requests to connect (old
/// `oneiron-linkedin-policy/src/seat.rs`, the default caps; design choice 1). CHOICE[li-1].
pub const SENDS_A_DAY: i64 = 15;

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    // CHOICE[li-body]: compiled; the same code can be a sandboxed body later.
    d.body = BodyForm::Compiled;
    // Two tables of its own that hold ids and fingerprints, never a word (the brief said "no kind": a filler that
    // must not press twice journals its request, and the look-up needs to know which seat pressed; see NOTES.md).
    // The seat's mapping is the member's own. The rule that says so, `SubjectAndOwner`, does not fit a plain table
    // yet (`pack.reader_rule_unfit`; need G95): the kind declares no rule, so no read but this pack's body is given
    // its rows, and the body reads only the row keyed by the member the act is for (its key's first id).
    d.kinds = vec![
        KindDecl::new(kinds::SEAT, kinds::SEAT, Shape::Table).both_stand(),
        KindDecl::new(kinds::SEND, kinds::SEND, Shape::Table).read_by(ReaderRule::ReadersOfSources),
    ];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    d.verbs = vec![
        VerbDecl::write(verbs::SEAT_SET, form::SEAT_ARGS, form::SEAT_SET, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
        VerbDecl::write(verbs::SEAT_UNSET, form::SEAT_UNSET_ARGS, form::SEAT_UNSET, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
        // The journal of a send, committed by itself before the press is asked: `encode` calls it as an inner act.
        VerbDecl::write(verbs::JOURNAL_PUT, form::JOURNAL_PUT, form::JOURNAL_KEPT, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
        VerbDecl::read(verbs::DESCRIBE, form::NOTHING, form::DESCRIBED).filling(port::PLATFORM, port::DESCRIBE),
        // The send at the platform: the class of a send, one-way. Its answer is not kept (the port's rule): the id of
        // a message holds the conversation's, and a kept answer is not taken by an erase. It reads the frame's
        // recipients: a send to a list of people in one act waits for `linkedin.sweeps`.
        VerbDecl { answer_not_kept: true, reads_recipients: true, ..VerbDecl::write(verbs::ENCODE, form::ENCODE_REQUEST, form::ENCODED, classes::OUTBOUND_SEND, Undo::OneWay, &[ROWS]).filling(port::PLATFORM, port::ENCODE) },
        VerbDecl::read(verbs::LOOKUP, form::LOOKUP_REQUEST, form::LOOKED_UP).filling(port::PLATFORM, port::LOOKUP),
        VerbDecl::read(verbs::PULL_PLAN, form::PULL_REQUEST, form::PULLED).filling(port::PLATFORM, port::PULL_PLAN),
        VerbDecl::read(verbs::DECODE, form::DECODE_REQUEST, form::DECODED).filling(port::PLATFORM, port::DECODE),
    ];
    d.keys = declared_keys();
    // NOT `d.values`: a value for another pack's key is refused at the install (`pack.not_under_own_name`), and a
    // value at the row of one identity has no form yet: request LI-N1. The rows stand in `pace_rows` for the Owner.
    d.ports_filled = vec![port::PLATFORM];
    d.words = Words {
        purposes: crate::purposes::ALL.iter().map(|p| core_pack_api::base::register::Name::parse(p.as_str()).expect("a purpose of the pack is a name")).collect(),
        receipt_words: Vec::new(),
        error_words: words::ERROR_WORDS.to_vec(),
        role_presets: vec![RolePreset { role: core_pack_api::base::register::Name::new("member"), powers: vec![verbs::SEAT_SET, verbs::SEAT_UNSET] }],
    };
    // Its entries and its journal, the read of who speaks (the member's own addresses), and the box's verbs its
    // entries call on the member's seat: the read of a seat, the look, the act that types the words, the step list
    // that proves them typed, the press prepared and the press of a send. AND THE CORE'S READ: an inner act's view is
    // narrowed to the reader of every holder on the way, this pack included, and the member's seat row takes the
    // readers of its run's private record; without the read the box answers the member's own seat `no_such_seat`.
    // A pack that drives a member's seat is shown the member's pages anyway.
    d.grant_asked = GrantAsked {
        powers: [
            core_pack_api::decls::grant::powers::READ,
            verbs::DESCRIBE,
            verbs::ENCODE,
            verbs::LOOKUP,
            verbs::PULL_PLAN,
            verbs::DECODE,
            verbs::JOURNAL_PUT,
            identity::READ_OWN,
            browser::SEAT_READ,
            browser::OBSERVE,
            browser::ACT,
            browser::STEP_LIST,
            browser::PRESS_PREPARE,
            browser::PRESS_SEND,
        ]
        .into_iter()
        .collect(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The key. NORMAL (ruling (a)): the session is Secret's; no key of this pack stands before a loss.
fn declared_keys() -> Vec<KeyDecl> {
    // Off: no send writes to a list of people in one act. LinkedIn restricts an account that writes to many people
    // at a machine's pace; the owner turns it on for his own account ("your account, your risk").
    let sweeps = KeyDecl::new(
        keys::SWEEPS,
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::FalseIsStricter,
    )
    .at(&[PlaceKind::Vault])
    .risky();
    // NOT DECLARED YET: `linkedin.inbox.first_read` (7 days). No code of this pack can apply it: the first pull is
    // the channels pack's job, not declared yet, and a page's time labels are read as text (NOTES.md).
    vec![sweeps]
}

/// The rows this pack brings to `delivery.pace` (NAMES[delivery-policy]): 15 messages and 15 requests to connect
/// in a rolling day for a LinkedIn address, the sends not yet settled counted too. A default with its reason; the
/// owner raises a row after the delivery pack's warning.
pub fn pace_rows() -> Value {
    let row = |word: &str| {
        let fields = [
            ("platform", Value::Text("linkedin".into())),
            ("word", Value::Text(word.into())),
            ("sends", Value::Int(SENDS_A_DAY)),
            ("period", Value::Int(86_400)),
            ("gap", Value::Int(0)),
            ("reason", Value::Text("LinkedIn restricts an account that sends more than about 15 of these a day; raise it for your own account at your own risk.".into())),
        ];
        Value::Map(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
    };
    Value::List(vec![row(crate::body::WORD_MESSAGE), row(crate::body::WORD_CONNECT)])
}

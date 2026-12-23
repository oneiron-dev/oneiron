//! The declaration of the persona pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_PERSONA_ROWS, PACK, board_port, experiment, keys, kinds, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers::READ;
use core_pack_api::decls::grant::roles::{ADMIN, DELEGATE, MEMBER};
use core_pack_api::decls::setting::{
    AbsentEnd, CompareRule, KeyDecl, Loss, PlaceKind, Value, ValueType,
};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    ActPowerDecl, BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, PlaceFrom, RolePreset,
    ShownTo, Undo, VerbDecl, Version, Words, act_power_name,
};
use core_pack_api::Citation;

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 6, 0);

/// How many claims a card starts with (old `persona_snapshot/compile.rs`, `DEFAULT_CLAIM_CAP`).
pub const SNAPSHOT_CLAIMS: i64 = 12;
/// How many claims of one relation a card starts with (old `persona_snapshot/compile.rs`).
pub const SNAPSHOT_PER_RELATION: i64 = 4;
/// Thirty days, in seconds: a card older than this carries a hint (old `persona_snapshot/copy.rs`).
pub const SNAPSHOT_STALE_AFTER: i64 = 2_592_000;

/// The two narrower values of `persona.case.accept_by`; empty (the default), whoever holds `persona.case.accept`.
pub const ACCEPT_BY_PERSON: &str = "person";
pub const ACCEPT_BY_OWNER: &str = "owner";

/// The one value of `persona.seat.unadmitted_answer` that is built: mark the answer and tell the Owner.
pub const UNADMITTED_TELL: &str = "tell";

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_PERSONA_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.act_powers = declared_act_powers();
    d.ports_filled = vec![board_port::PORT, experiment::TARGET];
    d.words = Words { purposes: Vec::new(), receipt_words: words::RECEIPTS.to_vec(), error_words: words::ERRORS.to_vec(), role_presets: role_presets() };
    // The filler's entry reads the room's expression claims, rows of Memory's, under the pack's own power narrowed
    // by the caller's audience (the board hands a filler no row): it asks the core's read power beside its entry.
    // The three entries of the target's port run under the pack's own Grant, and so do the calls of other packs a
    // body of this pack makes: the verdict an admit reads, the offers and the attempt a probe's run asks.
    d.grant_asked = GrantAsked { powers: [verbs::BOARD_SECTION, READ, verbs::SEAT_MAKE, verbs::SEAT_RUN, verbs::SEAT_COMPARE, experiment::VERDICT_GET, crate::model_forms::OFFERS, crate::model_forms::ATTEMPT_FREE_UNKEPT].into_iter().collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    // Book-keeping: the mark on an act whose model its person is not admitted on; and what a persona's claims hang on,
    // made from the id of a person who is cited as a person.
    d.cited = vec![(kinds::UNADMITTED, Citation::NotAThing), (kinds::SUBJECT, Citation::NotAThing)];
    d
}

/// The kinds: two kinds of claim, the card's record, and the entity a claim is about.
fn declared_kinds() -> Vec<KindDecl> {
    let claim = |name: Name| KindDecl { erased_with: vec![KIND_LINEAGE], ..KindDecl::new(name, TABLE_CLAIM, Shape::Claim) };
    let snapshot = KindDecl { erased_with: vec![KIND_LINEAGE, KIND_ARCHIVE_MARK], ..KindDecl::new(kinds::SNAPSHOT, TABLE_RECORD, Shape::Record) };
    let subject = KindDecl::new(kinds::SUBJECT, TABLE_ENTITY, Shape::Entity { document: None });
    // An exchange and a ruling are records written from the document their turns sit in; a case is a claim.
    let record = |name: Name| KindDecl { erased_with: vec![KIND_LINEAGE, KIND_ARCHIVE_MARK], ..KindDecl::new(name, TABLE_RECORD, Shape::Record) };
    // A seat, a seat's candidate version, a probe, a probe's answer and the mark of an unadmitted answer are records.
    let seat_kinds = [kinds::SEAT, kinds::SEAT_VERSION, kinds::PROBE, kinds::PROBE_ANSWER, kinds::UNADMITTED].map(record);
    [
        claim(kinds::STANDING).both_stand(),
        claim(kinds::EXPRESSION).both_stand(),
        snapshot,
        subject,
        record(kinds::EXCHANGE),
        claim(kinds::CASE).both_stand(),
        record(kinds::RULING),
    ]
    .into_iter()
    .chain(seat_kinds)
    .collect()
}

/// The verbs. A write acts at the place its input's frame names (the world, the person's place).
fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_PERSONA_ROWS];
    let at_input = |v: VerbDecl| VerbDecl { place: PlaceFrom::Input, ..v };
    let write = |name: Name, input: Name, output: Name, undo: Undo| at_input(VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &fx));
    let read = |name: Name, input: Name, output: Name| at_input(VerbDecl::read(name, input, output));
    vec![
        // Memory's withdraw takes a standing claim back; the contract cannot name a core move as the undo.
        write(verbs::STANDING_PROPOSE, form::STANDING_CLAIM_ARGS, form::STANDING_WRITTEN, Undo::Unstated),
        write(verbs::STANDING_SET, form::STANDING_CLAIM_ARGS, form::STANDING_WRITTEN, Undo::Unstated),
        write(verbs::STANDING_ACCEPT, form::STANDING_REF, form::STANDING_WRITTEN, Undo::Unstated),
        VerbDecl { shows_to: ShownTo::Input { people: true, contacts: true }, ..read(verbs::STANDING_COMPILE, form::STANDING_COMPILE_ARGS, form::STANDING_BLOCK) },
        write(verbs::EXPRESSION_SET, form::EXPRESSION_CHANGE, form::EXPRESSION_WRITTEN, Undo::ByVerb { verb: verbs::EXPRESSION_RETRACT }),
        write(verbs::EXPRESSION_PROPOSE, form::EXPRESSION_CHANGE, form::EXPRESSION_WRITTEN, Undo::Unstated),
        write(verbs::EXPRESSION_ACCEPT, form::EXPRESSION_REF, form::EXPRESSION_WRITTEN, Undo::ByVerb { verb: verbs::EXPRESSION_RETRACT }),
        write(verbs::EXPRESSION_RETRACT, form::EXPRESSION_REF, form::EXPRESSION_RETRACTED, Undo::ByVerb { verb: verbs::EXPRESSION_SET }),
        read(verbs::EXPRESSION_GET, form::EXPRESSION_GET_ARGS, form::EXPRESSION_SET),
        VerbDecl { shows_to: ShownTo::Input { people: false, contacts: true }, ..read(verbs::SNAPSHOT_PREVIEW, form::CARD_ARGS, form::CARD_PREVIEW) },
        VerbDecl { losses: vec![Loss::SecretLeaving], ..write(verbs::SNAPSHOT_EXPORT, form::CARD_EXPORT_ARGS, form::CARD_WRITTEN, Undo::OneWay) },
        read(verbs::SNAPSHOT_GET, form::CARD_GET_ARGS, form::CARD),
        // `persona.snapshot.edit` is declared when its body is built.
        // The board calls the entry at the caller's place: the place is the call's.
        VerbDecl::read(verbs::BOARD_SECTION, board_port::SECTION_REQUEST, board_port::SECTION_ANSWER).filling(board_port::PORT, board_port::FILL),
        // An exchange and a ruling are written once and no verb takes one back: the core's delete and erase do.
        read(verbs::TURN_LIST, form::TURN_LIST_ARGS, form::TURNS),
        write(verbs::EXCHANGE_ADD, form::EXCHANGE_ARGS, form::EXCHANGE_WRITTEN, Undo::Unstated),
        write(verbs::EXCHANGE_ADD_ALL, form::EXCHANGES_ARGS, form::EXCHANGES_WRITTEN, Undo::Unstated),
        read(verbs::EXCHANGE_LIST, form::OF_PERSON, form::EXCHANGES),
        write(verbs::CASE_PROPOSE, form::CASE_ARGS, form::CASE_WRITTEN, Undo::ByVerb { verb: verbs::CASE_STRIKE }),
        // A strike withdraws the case; it does not return an accepted case to waiting: the accept names no undo.
        write(verbs::CASE_ACCEPT, form::CASE_REF, form::CASE_WRITTEN, Undo::Unstated),
        write(verbs::CASE_STRIKE, form::CASE_REF, form::CASE_REF, Undo::Unstated),
        read(verbs::CASE_LIST, form::OF_PERSON, form::CASES),
        write(verbs::RULING_ADD, form::RULING_ARGS, form::RULING_WRITTEN, Undo::Unstated),
        read(verbs::RULING_LIST, form::OF_PERSON, form::RULINGS),
        read(verbs::KIT_COMPILE, form::KIT_COMPILE_ARGS, form::KIT),
        // No verb takes a seat back: the core's delete and erase do.
        write(verbs::SEAT_ADMIT, form::SEAT_ADMIT_ARGS, form::SEAT_WRITTEN, Undo::Unstated),
        read(verbs::SEAT_LIST, form::OF_PERSON, form::SEATS),
        write(verbs::SEAT_PROPOSE, form::SEAT_PROPOSE_ARGS, form::SEAT_PROPOSED, Undo::Unstated),
        read(verbs::SEAT_THING, form::OF_PERSON, form::SEAT_THING),
        write(verbs::PROBE_ADD, form::PROBE_ARGS, form::PROBE_WRITTEN, Undo::Unstated),
        read(verbs::PROBE_LIST, form::OF_PERSON, form::PROBES),
        write(verbs::ANSWER_CHECK, form::ANSWER_CHECK_ARGS, form::ANSWER_CHECKED, Undo::Unstated),
        read(verbs::UNADMITTED_LIST, form::OF_PERSON, form::UNADMITTED),
        // The experiment loop calls the three at the campaign's place: the place is the call's.
        VerbDecl::write(verbs::SEAT_MAKE, experiment::MAKE_REQUEST, experiment::MADE, REVERSIBLE_WORK, Undo::Unstated, &fx).filling(experiment::TARGET, experiment::MAKE),
        VerbDecl::write(verbs::SEAT_RUN, experiment::RUN_REQUEST, experiment::RAN, REVERSIBLE_WORK, Undo::Unstated, &fx).filling(experiment::TARGET, experiment::RUN),
        VerbDecl::read(verbs::SEAT_COMPARE, experiment::COMPARE_REQUEST, experiment::COMPARE_BYTES).filling(experiment::TARGET, experiment::COMPARE),
    ]
}

/// The 21 verbs of this pack that carry an Owner-only branch, each with its own risky
/// `owner_open` key.
/// The Setting keys. Every number the old code held as a constant is a key whose default is today's value.
fn declared_keys() -> Vec<KeyDecl> {
    let int = |name: Name, value: i64| KeyDecl::new(name, Value::Int(value), Value::Int(value), CompareRule::NotComparable);
    let off = |name: Name| KeyDecl::new(name, Value::Bool(false), Value::Bool(false), CompareRule::FalseIsStricter);
    // A bound of the kit nobody set: `Absent`, the loosest. A smaller number is stricter, and 0 the strictest.
    let not_set = |name: Name| {
        KeyDecl::new(
            name,
            Value::Absent,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
    };
    let vault_and_person = [PlaceKind::Vault, PlaceKind::Person];
    let keys = vec![
        // One agent in one world is a pair of places the core does not offer yet (G80): the keys sit at the vault
        // and at the project (a world's project).
        KeyDecl::new(keys::STANDING_NAME, Value::Text(String::new()), Value::Text(String::new()), CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Project]),
        int(keys::STANDING_RESERVE, 0).at(&[PlaceKind::Vault, PlaceKind::Project]),
        int(keys::SNAPSHOT_CLAIMS, SNAPSHOT_CLAIMS).at(&vault_and_person),
        int(keys::SNAPSHOT_PER_RELATION, SNAPSHOT_PER_RELATION).at(&vault_and_person),
        int(keys::SNAPSHOT_STALE_AFTER, SNAPSHOT_STALE_AFTER),
        // CHOICE[persona-top-band]: the clamp on the top band is a key that is off; only the Owner turns it on.
        off(keys::SNAPSHOT_RESTRICTED).risky(),
        off(keys::SNAPSHOT_TOP_BAND).risky(),
        // The owner's open card WHO-PROMOTES-A-CASE: his answer changes this default and no code. A normal key. Empty:
        // nobody is singled out, and whoever holds `persona.case.accept` accepts. A row that cannot be read stands
        // at `owner`.
        KeyDecl::new(
            keys::CASE_ACCEPT_BY,
            Value::Text(String::new()),
            Value::Text(ACCEPT_BY_OWNER.into()),
            CompareRule::NotComparable,
        ),
        // Bounds of a kit, each held against every caller and every version's choice once it is set. Not set, only
        // the caller's own room and the version's own counts bound a kit.
        not_set(keys::KIT_ROOM),
        not_set(keys::KIT_CASES),
        not_set(keys::KIT_EXCHANGES),
        // The person's book is the person's and the Owner's: this key names the other readers, and only he sets it.
        KeyDecl::new(keys::BOOKS_READERS, Value::Text(String::new()), Value::Text(String::new()), CompareRule::NotComparable).risky(),
        // On: an admit that names no verdict goes through and its receipt says it had none. Off, every admit needs one
        // (the continuity plan, N5). Risky, and off where the row cannot be read.
        KeyDecl::new(
            keys::SEAT_ADMIT_WITHOUT_VERDICT,
            Value::Bool(true),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .risky(),
        // The owner's card UNADMITTED-MODEL-ANSWERS: its recommended A is this default; his answer changes the value.
        KeyDecl::new(keys::UNADMITTED_ANSWER, Value::Text(UNADMITTED_TELL.into()), Value::Text(UNADMITTED_TELL.into()), CompareRule::NotComparable),
    ];
    keys
}

fn declared_act_powers() -> Vec<ActPowerDecl> {
    let open_verbs = [
        verbs::EXCHANGE_LIST,
        verbs::CASE_LIST,
        verbs::RULING_LIST,
        verbs::KIT_COMPILE,
        verbs::SEAT_LIST,
        verbs::SEAT_THING,
        verbs::UNADMITTED_LIST,
        verbs::PROBE_LIST,
        verbs::SNAPSHOT_PREVIEW,
        verbs::EXCHANGE_ADD,
        verbs::EXCHANGE_ADD_ALL,
        verbs::CASE_PROPOSE,
        verbs::CASE_ACCEPT,
        verbs::CASE_STRIKE,
        verbs::RULING_ADD,
        verbs::SEAT_PROPOSE,
        verbs::SEAT_ADMIT,
        verbs::PROBE_ADD,
        verbs::ANSWER_CHECK,
        verbs::STANDING_SET,
    ];
    let mut out: Vec<ActPowerDecl> = open_verbs.into_iter().map(ActPowerDecl::open).collect();
    out.push(ActPowerDecl::shut(verbs::SNAPSHOT_EXPORT, Loss::SecretLeaving));
    out
}

/// Who holds what: an agent (a delegate's Grant) proposes about itself, observes and reads; a member keeps their own
/// preferences (states, accepts a proposed one, retracts); an admin also sets and accepts standing claims. The Owner
/// holds every power by his own proof.
fn role_presets() -> Vec<RolePreset> {
    let reads = [verbs::STANDING_COMPILE, verbs::EXPRESSION_GET, verbs::SNAPSHOT_PREVIEW, verbs::SNAPSHOT_GET, verbs::TURN_LIST, verbs::EXCHANGE_LIST, verbs::CASE_LIST, verbs::RULING_LIST, verbs::KIT_COMPILE, verbs::SEAT_LIST, verbs::SEAT_THING, verbs::UNADMITTED_LIST];
    // An agent keeps its own exchanges and cases, and accepts a case where the Setting lets it; whose book a write
    // lands in is the body's rule (`own_book`). `ruling.add` stays in the preset so that an agent's add is refused by
    // the body with the word that says why (`persona.ruling_is_the_owners`): a ruling is an Owner's alone. The Owner
    // holds every power by his own proof.
    // The strike is the undo `case.propose` names: the proposer takes back its own case while it waits (the body
    // refuses every other strike of an agent's).
    let keeps = [verbs::EXCHANGE_ADD, verbs::EXCHANGE_ADD_ALL, verbs::CASE_PROPOSE, verbs::CASE_ACCEPT, verbs::CASE_STRIKE, verbs::RULING_ADD, verbs::SEAT_PROPOSE];
    // `answer.check` is in no preset: until the core-side reader of receipts writes the mark (need
    // PERSONA-N5-RECEIPT-READ), the receipt is the caller's word, so the person checks their own or an Owner does.
    // `expression.propose` is in no preset: the pack that measures corrections calls it under its own Grant.
    let member = [verbs::EXPRESSION_SET, verbs::EXPRESSION_ACCEPT, verbs::EXPRESSION_RETRACT, verbs::SNAPSHOT_EXPORT];
    let ap = |v: &Name| act_power_name(v.as_str()).expect("persona act power");
    let open_read_powers: Vec<Name> = [
        verbs::EXCHANGE_LIST,
        verbs::CASE_LIST,
        verbs::RULING_LIST,
        verbs::KIT_COMPILE,
        verbs::SEAT_LIST,
        verbs::SEAT_THING,
        verbs::UNADMITTED_LIST,
        verbs::PROBE_LIST,
        verbs::SNAPSHOT_PREVIEW,
    ]
    .iter()
    .map(ap)
    .collect();
    let keep_powers: Vec<Name> = keeps.iter().map(ap).collect();
    let admin_extra_powers: Vec<Name> = [
        verbs::SEAT_ADMIT,
        verbs::PROBE_ADD,
        verbs::ANSWER_CHECK,
        verbs::STANDING_SET,
    ]
    .iter()
    .map(ap)
    .collect();
    vec![
        RolePreset {
            role: DELEGATE,
            powers: [verbs::STANDING_PROPOSE, verbs::EXPRESSION_SET, verbs::EXPRESSION_RETRACT]
                .into_iter()
                .chain(keeps.clone())
                .chain(reads.clone())
                .chain(keep_powers.clone())
                .chain(open_read_powers.clone())
                .collect(),
        },
        RolePreset {
            role: MEMBER,
            powers: member
                .clone()
                .into_iter()
                .chain(reads.clone())
                .chain(open_read_powers.clone())
                .collect(),
        },
        RolePreset {
            role: ADMIN,
            powers: member
                .into_iter()
                .chain([verbs::STANDING_SET, verbs::STANDING_ACCEPT])
                .chain(keeps)
                .chain(reads)
                .chain(keep_powers)
                .chain(admin_extra_powers)
                .chain(open_read_powers)
                .collect(),
        },
    ]
}

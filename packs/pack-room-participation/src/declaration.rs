//! The declaration of the room pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, HOOK_GUARD_SPEECH, PACK, keys, kinds, leans_on, receipts, verbs, words};
use core_pack_api::decls::checkin::classes::{MEMBER_ADD, REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{ActorClass, BodyForm, Callers, Declaration, EffectDecl, FileDecl, HookAt, HookDecl, OutcomeKind, PlaceFrom, RolePreset, Undo, VerbDecl, VerbPattern, VerbSelector, Version, Words, run_before};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// Today's values, read from the old code: `ROOM_OFFER_IDLE_SECS` (24 hours; old
/// `crates/oneiron-records/src/context_board/room_offer.rs`) and `ROOM_SPEAKING_TURNS` (16; old
/// `crates/oneiron/src/workspace_roster/rooms/speaking.rs`).
pub const OFFER_IDLE_AFTER_S: i64 = 86_400;
pub const WHO_TURNS_MAX: i64 = 16;

/// People's kind of a person (an agent is one): the rows of a card go with its erase.
pub const PERSON: Name = Name::new("people.person");

/// The text for models that says what the pack is for, and what its own Grant reads.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // The entry that hears `talk.turn`, and the age of one card: armed at the post and again by each engagement.
    d.hears = vec![leans_on::TALK_TURN];
    d.jobs = vec![
        JobDecl::hearing(verbs::HEARD).under_power(verbs::HEARD),
        JobDecl::new(verbs::OFFER_AGE, When::PerArming).at_its_subject().under_power(verbs::OFFER_AGE),
    ];
    d.hooks = vec![guard_speech()];
    d.words = Words {
        purposes: vec![Name::new("room.offer.id")],
        receipt_words: receipts::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // The Grant the pack asks for itself. THE PACK'S OWN GRANT READS EVERY TURN OF THE VAULT: the entry that hears
    // runs at the vault's level and reads each new turn's stamped fields, in every room and private thread. It
    // shows nothing of them and sends nothing. Beside that read: the entry itself, the wake it asks of
    // `agent-dispatch`, the age-out of its own cards, and the run of its hook before `talk`'s two post verbs.
    d.grant_asked.powers = [
        verbs::HEARD,
        verbs::OFFER_AGE,
        powers::READ,
        leans_on::DISPATCH_WAKE,
        run_before(&leans_on::TALK_TURN_POST),
        run_before(&leans_on::TALK_STREAM_BEGIN),
    ]
    .into_iter()
    .collect();
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The four kinds, in tables of the pack's own, each read by whoever may read the rows it is written from (a turn,
/// a thread's trunk turn, a card), so a reader outside a private thread reads none of its claims and cards, and an
/// erase of the source takes the row.
pub fn declared_kinds() -> Vec<KindDecl> {
    let table = |kind: Name| KindDecl::new(kind.clone(), kind, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    // A card, its answers and its votes are keyed under their agent's id: an erase of the agent takes them.
    let of_an_agent = |kind: Name| table(kind).goes_with(&[PERSON]);
    vec![table(kinds::CLAIM), of_an_agent(kinds::OFFER), of_an_agent(kinds::OFFER_ANSWER), of_an_agent(kinds::VOTE)]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let at_the_input = |verb: VerbDecl, power: Name| VerbDecl { place: PlaceFrom::Input, power, ..verb };
    let core_only = |verb: VerbDecl| VerbDecl { callers: Callers::CoreOnly, ..verb };
    vec![
        // A claim is taken back by a release, and a released line is taken again by a claim.
        at_the_input(VerbDecl::write(verbs::CLAIM, form::CLAIM_ARGS, form::CLAIMED, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::RELEASE }, &fx), verbs::CLAIM),
        at_the_input(VerbDecl::write(verbs::RELEASE, form::RELEASE_ARGS, form::RELEASED, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::CLAIM }, &fx), verbs::CLAIM),
        // A card is taken back by its withdrawal, and a withdrawn card is posted again (the next epoch).
        at_the_input(VerbDecl::write(verbs::OFFER_POST, form::OFFER_POST_ARGS, form::OFFERED, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::OFFER_WITHDRAW }, &fx), verbs::OFFER_POST),
        // A yes leads to Scope's add, which this pack never makes: the answerer calls Scope's verb as themselves.
        at_the_input(VerbDecl::write(verbs::OFFER_ANSWER, form::OFFER_ANSWER_ARGS, form::CARD_MOVED, MEMBER_ADD, Undo::Unstated, &fx), verbs::OFFER_ANSWER),
        // A vote is replaced by a new vote of the same member.
        at_the_input(VerbDecl::write(verbs::OFFER_VOTE, form::OFFER_VOTE_ARGS, form::CARD_MOVED, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::OFFER_VOTE }, &fx), verbs::OFFER_POST),
        // A reopened card ages out again: no verb takes the reopening back.
        at_the_input(VerbDecl::write(verbs::OFFER_REOPEN, form::OFFER_REOPEN_ARGS, form::CARD_MOVED, REVERSIBLE_WORK, Undo::Unstated, &fx), verbs::OFFER_ANSWER),
        at_the_input(VerbDecl::write(verbs::OFFER_WITHDRAW, form::CARD_REF, form::CARD_MOVED, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::OFFER_POST }, &fx), verbs::OFFER_POST),
        VerbDecl::read(verbs::WHO, form::WHO_ARGS, form::WHO),
        // The entry that hears `talk.turn`: only the core calls it; it asks `dispatch.wake` for each agent a turn wakes.
        core_only(VerbDecl::write(verbs::HEARD, form::HEARD, form::WAKES, STANDING_GRANT_WORK, Undo::Unstated, &fx)),
        // The firing of a card's age, as the pack's own act at the card's place; a reopen takes the "aged out" back.
        // A holder of its power (no role preset gives it: the Owner) may call it by hand for one card, cut to the
        // call's place.
        VerbDecl::write(verbs::OFFER_AGE, form::ARMED, form::CARD_MOVED, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::OFFER_REOPEN }, &fx),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let name = |text: &'static str| Value::Name(Name::new(text));
    // NEED[ROSTER]: a value at a room, and for one agent in one room, waits for the Scope-proved room slot of the
    // plan's subject controls; until then the keys sit where the body can read them today.
    let wide = [PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person];
    vec![
        // The stricter of two stands, by the order of `posture::PostureMode`; no order the core can merge by.
        KeyDecl::new(keys::POSTURE, name("chime"), name("silent"), CompareRule::NotComparable).at(&wide),
        KeyDecl::new(keys::BAR, name("medium"), name("high"), CompareRule::NotComparable).at(&wide),
        // CHOICE[S3-Q1]: answer B, `host_then_companion`, is the default.
        KeyDecl::new(keys::UNNAMED_WAKE, name("host_then_companion"), name("nobody"), CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Project]),
        // The host's pin: an agent's id as hex; empty (the default): the walk finds the host. (An absent value
        // needs an order to stand in, and two pins have none.)
        KeyDecl::new(keys::HOST, Value::Text(String::new()), Value::Text(String::new()), CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Project]),
        KeyDecl::new(keys::OFFER_IDLE_AFTER, Value::Int(OFFER_IDLE_AFTER_S), Value::Int(0), CompareRule::SmallerIsStricter),
        // Off spends nothing: 0 is the default and the strictest.
        KeyDecl::new(keys::NUDGE_AFTER, Value::Int(0), Value::Int(0), CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Project]),
        KeyDecl::new(keys::WHO_TURNS_MAX, Value::Int(WHO_TURNS_MAX), Value::Int(1), CompareRule::SmallerIsStricter),
        // CHOICE[ROOM-guard]: the hook's skip for the line is a default, and this key (on) is the guard.
        KeyDecl::new(keys::CLAIM_BEFORE_SPEAKING, Value::Bool(true), Value::Bool(true), CompareRule::TrueIsStricter),
    ]
}

/// The hook before `talk`'s two post verbs, for agents only: it only refuses more and gives nothing.
fn guard_speech() -> HookDecl {
    HookDecl {
        name: HOOK_GUARD_SPEECH,
        at: HookAt::Before(VerbSelector {
            verbs: vec![VerbPattern::Exact(leans_on::TALK_TURN_POST), VerbPattern::Exact(leans_on::TALK_STREAM_BEGIN)],
            keys: Vec::new(),
        }),
        actors: vec![ActorClass::Agent],
        priority: 0,
        outcomes: vec![OutcomeKind::Continue, OutcomeKind::Skip],
    }
}

/// Owner, Admin and Member read; a resident agent's Grant (`delegate`) holds the line and posts a card; who
/// answers a card is the room's own roles' to decide, so the preset gives the answer to Admin (the Owner holds
/// every power).
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, DELEGATE, MEMBER};
    vec![
        RolePreset { role: MEMBER, powers: vec![verbs::WHO] },
        RolePreset { role: ADMIN, powers: vec![verbs::WHO, verbs::OFFER_ANSWER] },
        RolePreset { role: DELEGATE, powers: vec![verbs::CLAIM, verbs::OFFER_POST] },
    ]
}

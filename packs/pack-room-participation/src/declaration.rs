//! The declaration of the room pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, HOOK_GUARD_SPEECH, PACK, keys, kinds, leans_on, receipts, verbs, words};
use core_pack_api::decls::checkin::classes::{MEMBER_ADD, REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, PlaceKind, Value, ValueType};
use core_pack_api::base::register::Name;
use core_pack_api::rows::conversation::TABLE_TURN;
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{
    ActorClass, BodyForm, Callers, Declaration, EffectDecl, FileDecl, HookAt, HookDecl,
    OutcomeKind, PlaceFrom, READ_ROSTER, RolePreset, Undo, VerbDecl, VerbPattern, VerbSelector,
    Version, Words, run_before,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 7, 0);

/// Today's value, read from the old code: `ROOM_OFFER_IDLE_SECS` (24 hours; old
/// `crates/oneiron-records/src/context_board/room_offer.rs`).
pub const OFFER_IDLE_AFTER_S: i64 = 86_400;

/// People's kind of a person (an agent is one): the rows of a card go with its erase.
pub const PERSON: Name = Name::new("people.person");

/// The text for models that says what the pack is for, and what its own Grant reads.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

// Only the task rows needed by the before hook.
pub(crate) const TASK_FACT: Name = Name::new("tasks.fact");
pub(crate) const TASK_RESULT: Name = Name::new("tasks.result");
pub(crate) const TASK_REPORT: Name = Name::new("tasks.report");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // Only turns wake agents. The before hook reads assignments, closing results and
    // reports returning self-taken tasks; it cannot call tasks.by_origin.
    d.hears = vec![TABLE_TURN, TASK_FACT, TASK_RESULT, TASK_REPORT];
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
    // runs at the vault's level and reads each new turn's stamped fields, in every room and private thread, and asks
    // `scope.read_roster` for the standing members of each heard turn's room or private thread (answered as that
    // turn's own writer is answered now: standing members with the agent mark, no label or history). It shows
    // nothing of them and sends nothing. Beside those reads: the entry itself, the wake it asks of `agent-dispatch`,
    // the read of `tasks` the claim door asks inside a claimant's own act (who holds an open task of the turn's
    // thread: the claimant's limits and the pack's both hold), the age-out of its own cards, and the run of its hook
    // before `talk`'s two post verbs. `room.threads` asks two reads inside its caller's own act, whose limits hold
    // too: `talk`'s of the room's threads (the power `talk.read.room`) and `tasks`' of the tasks made from them.
    d.grant_asked.powers = [
        verbs::HEARD,
        verbs::OFFER_AGE,
        powers::READ,
        READ_ROSTER,
        leans_on::DISPATCH_WAKE,
        leans_on::TASKS_LIST,
        leans_on::TALK_READ_ROOM,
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
    vec![
        table(kinds::CLAIM),
        of_an_agent(kinds::OFFER).both_stand(),
        of_an_agent(kinds::OFFER_ANSWER).both_stand(),
        of_an_agent(kinds::VOTE),
    ]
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
        VerbDecl { power: verbs::WHO, ..VerbDecl::read(verbs::THREADS, form::THREADS_ARGS, form::THREADS) },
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
        KeyDecl::new(
            keys::WATCH_UNNAMED,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::NotComparable,
        )
        .at(&wide),
        // The brief's keys `room.unnamed_wake`, `room.host` and `room.nudge_after` are declared by the run that
        // reads them (NEED[ROSTER]): nothing is declared that no code reads.
        KeyDecl::new(keys::OFFER_IDLE_AFTER, Value::Int(OFFER_IDLE_AFTER_S), Value::Int(0), CompareRule::SmallerIsStricter),
        // Not set: every turn the reader names is read (the old `ROOM_SPEAKING_TURNS` cut at 16).
        KeyDecl::new(
            keys::WHO_TURNS_MAX,
            Value::Absent,
            Value::Int(1),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int),
        // Not set: a page holds the rows its caller asks for.
        KeyDecl::new(
            keys::THREADS_PAGE_MAX,
            Value::Absent,
            Value::Int(1),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int),
        // CHOICE[ROOM-guard]: the hook's skip for the line is this key's. Off by default: no post is skipped for it.
        KeyDecl::new(
            keys::CLAIM_BEFORE_SPEAKING,
            Value::Bool(false),
            Value::Bool(true),
            CompareRule::TrueIsStricter,
        ),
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

//! The declaration of the model routing pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{PACK, UNIT_MICRO_USD, effects, keys, kinds, port, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::body::EFFECT_A_MODEL_ANSWERS;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers as grant_powers;
use core_pack_api::decls::grant::roles::{MEMBER, STEWARD};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{
    AbsentEnd, ChangeHook, CompareRule, KeyDecl, Loss, PlaceKind, Value, ValueType,
};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, MoneyOut, PayerLine, PortDecl, PortOperation, Quote, Reach, RolePreset, Undo, VerbDecl, Version, Words};
use core_pack_api::VerbMark;
use std::collections::BTreeMap;

pub const VERSION: Version = Version::new(0, 10, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The values the old code held as constants: each is the default of a key.
pub(crate) mod defaults {
    /// Old `models/cooldown.rs`: the first rest of a rate limit that names no reset, its growth per strike, the
    /// longest rest. Good defaults B12 (28 Dec 2026): one bare 429 rested the only chat server 10 minutes and the rests
    /// doubled up to 8 days; now a minute first, an hour at most (the pack's own tests rest 60 s).
    pub const COOLDOWN_FIRST_SECS: i64 = 60;
    pub const COOLDOWN_GROWTH: i64 = 2;
    pub const COOLDOWN_LONGEST_SECS: i64 = 3_600;
    /// How often this machine's fillers report what they serve here (`model.here.every`), in milliseconds. B12: every
    /// 15 minutes, not daily: an offer or provider put since is reported within the quarter hour, so a call that keeps no
    /// answer is not refused `model.answer_kept` for a day.
    pub const HERE_EVERY_MS: u64 = 900_000;
    /// Old `models/cooldown/offer_core.rs`: `HEALTH_REST_SECS`, `HEALTH_REST_MAX_SECS`, `STABLE_SUCCESSES`,
    /// `STABLE_SECS`, `PROBE_HOLD_MAX_SECS`.
    pub const HEALTH_REST_FIRST_SECS: i64 = 5;
    pub const HEALTH_REST_LONGEST_SECS: i64 = 60;
    pub const HEALTH_STABLE_ANSWERS: i64 = 3;
    pub const HEALTH_STABLE_SECS: i64 = 30;
    pub const HEALTH_PROBE_HOLD_LONGEST_SECS: i64 = 1800;
    /// Old `PROVIDER_UNAVAILABLE_RETRY_SECS`.
    pub const UNAVAILABLE_RETRY_AFTER_SECS: i64 = 5;
    pub const SCHEMA_ATTEMPTS: i64 = 3;
    /// The season in force when none is pinned.
    pub const SEASON: &str = "latest";
    /// The purposes of the old engine (old `crates/oneiron-model/src/llm/call.rs`, `CallPurpose`), and the three the
    /// design names beside them. The old code had no table from a purpose to a role (each caller named its role):
    /// by default a purpose is bound to the role of its own name.
    /// The purposes whose role has another name: the old tag slot (old `ModelRoleInput::Tag`, "a write-free
    /// extraction over caller-supplied text") ran on the role `ExtractionEncoder`, written `extraction_encoder`.
    pub const PURPOSES_OF_OLD_SLOTS: [(&str, &str); 1] = [("tag", "extraction_encoder")];
    pub const PURPOSES: [&str; 12] =
        ["chat", "compaction", "rerank", "extraction", "consolidation", "answer_gen", "auto_check", "tool_routing", "voice", "eval", "autonomy.for_human", "autonomy.own_time"];
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    let table = |kind: Name| KindDecl::new(kind.clone(), kind, Shape::Table);
    d.kinds = vec![
        table(kinds::PROVIDER).both_stand(),
        table(kinds::MODEL).both_stand(),
        table(kinds::OFFER).both_stand(),
        table(kinds::SEASON).both_stand(),
        table(kinds::COOLDOWN),
    ];
    // What a filler serves here is a fact of the machine its report ran on: another machine's report must not read
    // as "ready here".
    d.kinds.push(KindDecl::new(kinds::HERE, kinds::HERE, Shape::Table).stays_on_one_machine("what a filler serves on the machine its report ran on"));
    // The turn of a place's fills is this machine's: a held fill waits on one machine.
    d.kinds.push(KindDecl::new(kinds::FILL, kinds::FILL, Shape::Table).stays_on_one_machine("the turn of the fills held on the machine an attempt ran on"));
    // The heal counts, by model and place. They go with the model's row: its remove takes them (`model.model.remove`).
    // Declared to go with the core's erase of that row too; today that reaches no row of this kind, because the
    // core finds a plain kind's rows by a key that starts with a stored id, and a model's row is keyed by its name
    // and place (need MR-HEAL-ERASE). A count is a SUM: a plain table merges by the later stamp, so two machines'
    // adds would drop one side. Each machine counts its own heals until the act names a machine (need MR-1).
    d.kinds.push(KindDecl::new(kinds::HEAL, kinds::HEAL, Shape::Table).goes_with(&[kinds::MODEL]).stays_on_one_machine("each machine counts its own heals: a sum merged by the later stamp would lose the other machine's adds"));
    // A caller of a kind of call names the fill turn of its place in a held call: one yes carries the walk. A fill
    // is bound to the turn only under such a call; every other fill is bound to its offer's row, which travels.
    d.named_by_callers = vec![kinds::FILL];
    d.effects = vec![EffectDecl { name: effects::ROWS, guarded: false }, EffectDecl { name: effects::REQUEST_SENT, guarded: false }, EffectDecl { name: effects::WALK_BOUND, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // On every machine: each asks the fillers it has what they serve there. (The job that tells owners that a model
    // retires is not declared: a pack cannot leave a notice for a person yet, and a job that does nothing is no job.)
    d.jobs = vec![JobDecl::new(verbs::HERE_REPORT, When::Setting(keys::HERE_EVERY)).may_be_taken_again().under_power(verbs::HERE_REPORT)];
    d.ports_offered = vec![slot_port(), catalogue_port()];
    d.ports_filled = vec![port::CATALOGUE];
    d.forms = crate::forms::catalogue_form_decls();
    d.words = Words { purposes: Vec::new(), receipt_words: vec![words::SERVED], error_words: error_words(), role_presets: role_presets() };
    // The work no person starts: the one job. The attempt verbs are called by the walk's body, and
    // `model.generate` by the body of `model.choose`: acts inside the caller's own, so the pack holds their powers
    // beside the caller.
    d.grant_asked = GrantAsked {
        powers: [
            grant_powers::READ,
            verbs::HERE_REPORT,
            verbs::GENERATE,
            verbs::BIND,
        ]
        .into_iter()
        .chain(verbs::ATTEMPTS)
        .collect(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    // The table of outside requests is empty: this pack makes no request outside the vault.
    d.verb_marks = vec![(verbs::GENERATE, VerbMark::WatchedLive)];
    d
}

/// The port `model.slot`: a filler serves one call, and says what it serves on this machine.
fn slot_port() -> PortDecl {
    PortDecl::new(port::SLOT, form::SLOT_REQUEST, form::SLOT_ANSWER)
        .with(PortOperation::new(port::SERVE, Reach::Inside, form::SLOT_REQUEST, form::SLOT_ANSWER))
        .with(PortOperation::new(port::DESCRIBE, Reach::Inside, form::NOTHING, form::SLOT_DESCRIBED))
        .with(PortOperation::new(port::CONTINUE, Reach::Inside, form::CONTINUATION, form::CONTINUATIONS).host_filled())
}

/// The port `model.catalogue`: offered and filled by this pack to serve place-cut catalogue facts for a lead.
fn catalogue_port() -> PortDecl {
    PortDecl::new(port::CATALOGUE, form::CATALOGUE_FOR_LEAD_ASK, form::CATALOGUE_FOR_LEAD_ANSWER)
        .with(PortOperation::new(
            port::CATALOGUE_FOR_LEAD,
            Reach::Inside,
            form::CATALOGUE_FOR_LEAD_ASK,
            form::CATALOGUE_FOR_LEAD_ANSWER,
        ))
}

fn declared_verbs() -> Vec<VerbDecl> {
    let write = |name: Name, input: Name, output: Name, undo: Undo, effects: &[Name]| VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, effects);
    // The form named for the answer of `model.offers` is its first part, which the Door reads as text: the routes and the
    // contexts stand after its bytes (`forms::OffersWithContexts`), so what a reader of the form reads stays as it was.
    let mut all = vec![VerbDecl::read(verbs::OFFERS, form::OFFERS_ASKED, form::OFFERS_SHOWN), write(verbs::CHOOSE, form::CHOOSE_ASKED, form::CHOSEN, Undo::OneWay, &[effects::WALK_BOUND])];
    // The binding of a walk is an act of its own, so that its answer is kept with the walk's act. Its one row is the
    // place's fill turn, put where none stands yet.
    all.push(write(verbs::BIND, form::OFFERS_ASKED, form::BOUND, Undo::Unstated, &[effects::WALK_BOUND, effects::ROWS]));
    // The kinds of call: bind, then walk with the two attempt verbs. Their own effect is the walk they bind (the core
    // takes no write that names no effect); a request is sent by an attempt, the leaf that hands it to a filler,
    // and the attempt verbs alone declare `model.request_sent`. The same holds for `model.choose` above.
    for (name, _) in verbs::CALLS {
        // A model answers each kind of call and each attempt (need N4): the receipt of a served one names it.
        let mut call = write(name.clone(), form::CALL_ASKED, form::CALL_ANSWERED, Undo::OneWay, &[effects::WALK_BOUND, EFFECT_A_MODEL_ANSWERS]);
        call.answer_not_kept = verbs::UNKEPT_CALLS.contains(&name);
        all.push(call);
    }
    // CHOICE[two-verbs]: one attempt verb with money and one without, until a body can report its cost; and a twin
    // of each whose answer the Gate does not keep, until "not kept" can be said for a call. A kept attempt lets a
    // walk that waited on a held attempt run again and find the earlier attempts' answers.
    for name in verbs::ATTEMPTS {
        let mut verb = write(name.clone(), form::ATTEMPT_ASKED, form::ATTEMPT_ANSWERED, Undo::OneWay, &[effects::REQUEST_SENT, effects::ROWS, EFFECT_A_MODEL_ANSWERS]).calling(port::SLOT, port::SERVE);
        verb.answer_not_kept = name == verbs::ATTEMPT_FREE_UNKEPT || name == verbs::ATTEMPT_PAID_UNKEPT;
        if name == verbs::ATTEMPT_PAID || name == verbs::ATTEMPT_PAID_UNKEPT {
            verb.losses = vec![Loss::MoneyLeaving];
            verb.money = Some(MoneyOut { quote: Quote::Input { unit: UNIT_MICRO_USD }, payer: PayerLine::OfPlace });
        }
        all.push(verb);
    }
    for (put, remove, row) in [
        (verbs::PROVIDER_PUT, verbs::PROVIDER_REMOVE, form::PROVIDER),
        (verbs::MODEL_PUT, verbs::MODEL_REMOVE, form::MODEL),
        (verbs::OFFER_PUT, verbs::OFFER_REMOVE, form::OFFER),
        (verbs::SEASON_PUT, verbs::SEASON_REMOVE, form::SEASON),
    ] {
        // No verb undoes either: a remove restores no row that a put replaced, and a put needs the removed row's
        // content, which no answer keeps.
        all.push(write(put, row, form::ROWS_CHANGED, Undo::Unstated, &[effects::ROWS]));
        all.push(write(remove, form::NAMED, form::ROWS_CHANGED, Undo::Unstated, &[effects::ROWS]));
    }
    // A heal report adds to a count: no hold, no money, no request. No verb undoes it and none is declared: a count
    // has no earlier value to restore that a later report did not already add to, so the undo is not stated (and,
    // not one-way, a loop's report is not asked of a person at every heal).
    all.push(write(verbs::HEAL_REPORT, form::HEAL_REPORT, form::HEAL_COUNT, Undo::Unstated, &[effects::ROWS]));
    all.push(VerbDecl::read(verbs::HEAL_COUNT, form::NAMED, form::HEAL_COUNT));
    all.push(write(verbs::COOLDOWN_CLEAR, form::NAMED, form::ROWS_CHANGED, Undo::OneWay, &[effects::ROWS]));
    // The job's verb. No verb undoes a report, and the next report replaces its rows: the undo is not stated.
    // (Declared one-way, a pack's own job asks a person at every firing.)
    all.push(write(verbs::HERE_REPORT, form::NOTHING, form::ROWS_CHANGED, Undo::Unstated, &[effects::ROWS]).calling(port::SLOT, port::DESCRIBE));
    // Declared under `model.bind` (which the pack's own Grant already holds on every standing vault).
    let mut for_lead = VerbDecl::read(
        verbs::CATALOGUE_FOR_LEAD,
        form::CATALOGUE_FOR_LEAD_ASK,
        form::CATALOGUE_FOR_LEAD_ANSWER,
    )
    .filling(port::CATALOGUE, port::CATALOGUE_FOR_LEAD)
    .calling(
        core_pack_api::gate_facts::PORT,
        core_pack_api::gate_facts::PERSON_SETTING,
    );
    for_lead.power = verbs::BIND;
    all.push(for_lead);
    all
}

/// The Setting keys. Every key is NORMAL: none guards data with no copy, money, a secret or the owner's way in (the
/// money of a paid attempt is held by the line, under the core's own keys).
fn declared_keys() -> Vec<KeyDecl> {
    use PlaceKind::{Machine, Person, Project, Vault};
    use defaults::*;
    let same = |name: Name, value: Value, rule: CompareRule| KeyDecl::new(name, value.clone(), value, rule);
    let int = |name: Name, value: i64| same(name, Value::Int(value), CompareRule::NotComparable);
    let text = |name: Name, value: &str| same(name, Value::Text(value.to_string()), CompareRule::NotComparable);
    let empty_map = || Value::Map(BTreeMap::new());
    let purposes = Value::Map(PURPOSES.iter().map(|purpose| (purpose.to_string(), Value::Text(purpose.to_string()))).chain(PURPOSES_OF_OLD_SLOTS.iter().map(|(purpose, role)| (purpose.to_string(), Value::Text(role.to_string())))).collect());
    let here_every = Trigger::Every { period_ms: HERE_EVERY_MS, first: None }.to_value();
    vec![
        // Role to an ordered list of offers. Empty: the season in force binds every role.
        same(keys::ROLES, empty_map(), CompareRule::NotComparable).at(&[Vault, Project, Person, Machine]),
        same(keys::PURPOSES, purposes, CompareRule::NotComparable).at(&[Vault, Project]),
        // An agent's own list of models. Empty narrows nothing: under "a subset is stricter" the empty default would
        // be the strictest value and no person's list could take its place, so the person's own value simply wins.
        same(keys::AGENT_MODELS, Value::List(Vec::new()), CompareRule::NotComparable).at(&[Person]),
        text(keys::SEASON, SEASON),
        KeyDecl::new(keys::PREFER_LOCAL, Value::Bool(false), Value::Bool(true), CompareRule::TrueIsStricter).at(&[Vault, Project, Machine]),
        // The roles kept on this machine. Empty: none is. More roles are stricter, so of two machines' lists that
        // conflict the union holds; a value that cannot be read is absent, which keeps EVERY role: never "no limit".
        KeyDecl::new(
            keys::LOCAL_ONLY,
            Value::List(Vec::new()),
            Value::Absent,
            CompareRule::SupersetIsStricter,
        )
        .absent(AbsentEnd::Strictest, ValueType::List)
        .at(&[Vault, Project, Machine]),
        // Third-party cloud offers or providers allowed at this place. Absent imposes no
        // third-party restriction; `[]` keeps private projects 100% local-only; narrowing across
        // Vault and Project intersects lists (`SubsetIsStricter`), and an unreadable row fails
        // closed to `[]`.
        KeyDecl::new(
            keys::CLOUD_ALLOWLIST,
            Value::Absent,
            Value::List(Vec::new()),
            CompareRule::SubsetIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::List)
        .at(&[Vault, Project]),
        int(keys::COOLDOWN_FIRST_SECS, COOLDOWN_FIRST_SECS),
        int(keys::COOLDOWN_GROWTH, COOLDOWN_GROWTH),
        int(keys::COOLDOWN_LONGEST_SECS, COOLDOWN_LONGEST_SECS),
        int(keys::HEALTH_REST_FIRST_SECS, HEALTH_REST_FIRST_SECS).at(&[Vault, Machine]),
        int(keys::HEALTH_REST_LONGEST_SECS, HEALTH_REST_LONGEST_SECS).at(&[Vault, Machine]),
        int(keys::HEALTH_STABLE_ANSWERS, HEALTH_STABLE_ANSWERS).at(&[Vault, Machine]),
        int(keys::HEALTH_STABLE_SECS, HEALTH_STABLE_SECS).at(&[Vault, Machine]),
        int(keys::HEALTH_PROBE_HOLD_LONGEST_SECS, HEALTH_PROBE_HOLD_LONGEST_SECS).at(&[Vault, Machine]),
        int(keys::UNAVAILABLE_RETRY_AFTER_SECS, UNAVAILABLE_RETRY_AFTER_SECS),
        KeyDecl::new(keys::SCHEMA_ATTEMPTS, Value::Int(SCHEMA_ATTEMPTS), Value::Int(1), CompareRule::SmallerIsStricter).at(&[Vault, Project]),
        same(keys::HERE_EVERY, here_every, CompareRule::NotComparable).on_change(ChangeHook { jobs_armed_again: vec![verbs::HERE_REPORT], waits_cleared: Vec::new() }),
    ]
}

fn error_words() -> Vec<Name> {
    use words::*;
    let mut all = vec![NO_OFFER, ALL_COOLING, UNPAID, CUT, NOT_CONFIRMED, OFFER_NOT_BOUND, OFFER_COOLING, OFFER_PAID_BY_USE, OFFER_NOT_PAID_BY_USE, QUOTE_BELOW_COST, PAID_NOT_CARRIED, ROW_INVALID, NO_SUCH_ROW, OVER_BOUND, UNREADABLE, NO_SUCH_VERB, SCHEMA_NOT_MET, OFFER_CHANGED, ANSWER_KEPT, OFFER_OUTSIDE_AGENT, VOICE_NOT_SERVED, NO_REPAIR];
    all.extend(crate::forms::FailureClass::ALL.iter().map(|class| class.word()));
    all
}

/// Who may do what by default: a member calls models and reads the heal counts; a steward keeps the catalogue and
/// puts a resting offer back. `model.heal.report` is in no preset: it adds to ONE count shared by every caller at a
/// place, so it is a power a seat's Grant names (the lead's ruling, model-routing-6).
fn role_presets() -> Vec<RolePreset> {
    use verbs::*;
    let member: Vec<Name> = CALLS.iter().map(|(name, _)| name.clone()).chain([CHOOSE, OFFERS, BIND, HEAL_COUNT]).chain(ATTEMPTS).collect();
    let steward = vec![PROVIDER_PUT, PROVIDER_REMOVE, MODEL_PUT, MODEL_REMOVE, OFFER_PUT, OFFER_REMOVE, SEASON_PUT, SEASON_REMOVE, COOLDOWN_CLEAR];
    vec![RolePreset { role: MEMBER, powers: member }, RolePreset { role: STEWARD, powers: steward }]
}

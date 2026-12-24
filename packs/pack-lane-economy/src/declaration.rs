//! The declaration of the lane economy: everything the core carries it by. Data only.
//!
//! NOT DECLARED, because no code of this build ends in it: the claim (`lane.claim`, its cancel, settle and sweep,
//! the job `lane.claim.sweep`, the kind `lane.refusal`, the keys `lane.machines`, `lane.custody.sweep` and
//! `lane.unknown.write_off_after`, the heard kinds of `gpu`). They wait for a hold in seconds on a line of the
//! core (need G57).

use crate::forms::names as form;
use crate::{
    EFFECT_ROWS, PACK, gpu, hooks, jobs, keys, kinds, ports, purposes, receipts, verbs, words,
};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    ActPowerDecl, BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, HookAt, HookDecl,
    OutcomeKind, PortDecl, PortOperation, Reach, Undo, VerbDecl, VerbPattern, VerbSelector,
    Version, Words, run_before,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 5, 0);

/// The core's kind of a project's entity: a family is a project, and its seat goes with that project's erase.
const PROJECT_KIND: Name = Name::new("project.project");

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The skill of a lane's lead: text for models.
pub const LEAD_SKILL: &[u8] = include_bytes!("../skills/lane-lead/SKILL.md");

/// A preset as a file of values. Nothing applies it: an Owner who accepts it sets each key himself.
pub const PRESET: &[u8] = include_bytes!("../presets/fortnight-of-96-hours.json");

/// Today's numbers of the keys that have a default (the old `gpu_line/defaults.rs`; the first lane's own numbers
/// are that lane's values and no defaults).
pub mod defaults {
    /// `lane.new_idea.periods`.
    pub const NEW_IDEA_PERIODS: i64 = 2;
    /// `lane.window_periods`.
    pub const WINDOW_PERIODS: i64 = 1;
    /// `lane.posterior.slots`.
    pub const POSTERIOR_SLOTS: i64 = 4_096;
    /// `lane.posterior.evidence`.
    pub const POSTERIOR_EVIDENCE: i64 = 1_023;
    /// `lane.forecast.score_after`.
    pub const FORECAST_SCORE_AFTER: i64 = 20;
    /// `lane.hold_ttl`: three days, in seconds.
    pub const HOLD_TTL: i64 = 259_200;
    /// `lane.review.overdue_after`: seven days, in seconds (#10468).
    pub const REVIEW_OVERDUE_AFTER: i64 = 604_800;
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // Every kind is a table of its own name; its rows lie at the lane's place and are written through Memory with
    // the lane's project as their source, so its erase takes them with the body off. An arm's reviews, notices and
    // claims are keyed under the arm and go with its erase. NOT YET the shapes of the brief's section 2 (an Entity
    // for a period and an arm, a Record for a seat, a review and a notice): see NOTES.md.
    d.kinds = [
        kinds::PERIOD,
        kinds::SEAT,
        kinds::ARM,
        kinds::CLAIM,
        kinds::REVIEW,
        kinds::PROPOSAL,
        kinds::NOTICE,
    ]
    .into_iter()
    .map(|kind| KindDecl::new(kind.clone(), kind, Shape::Table))
    .map(|mut kind| {
        if kind.name == kinds::ARM {
            kind.erased_with = vec![kinds::REVIEW, kinds::NOTICE, kinds::CLAIM];
        }
        // A seat is keyed by its family's project: the erase of that project takes it (the brief: erased with the family).
        if kind.name == kinds::SEAT {
            kind = kind.goes_with(&[PROJECT_KIND]);
        }
        // What a person or an agent wrote or decided. A period, a claim and a notice are the lane's own upkeep.
        let written = [kinds::SEAT, kinds::ARM, kinds::REVIEW, kinds::PROPOSAL];
        if written.contains(&kind.name) {
            kind = kind.both_stand();
        }
        kind
    })
    .collect();
    d.effects = vec![EffectDecl {
        name: EFFECT_ROWS,
        guarded: false,
    }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.act_powers = vec![ActPowerDecl::shut(verbs::SEAT, Loss::MoneyLeaving)];
    // Armed for one arm by a promote; it fires once, where its due row is, as the pack's own act at the arm's place.
    // CHOICE[lane-overdue-machine]: the brief says "on the home machine"; a job for the home machine that is armed on another machine never fires, so it fires on the machine of the promote.
    d.jobs = vec![
        JobDecl::new(jobs::REVIEW_OVERDUE, When::PerArming)
            .at_its_subject()
            .under_power(jobs::REVIEW_OVERDUE),
    ];
    d.hooks = vec![managed_offer_hook()];
    d.ports_offered = vec![share_used_port()];
    d.ports_filled = vec![ports::SHARE_USED];
    d.words = Words {
        purposes: purposes::ALL
            .iter()
            .map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name"))
            .collect(),
        receipt_words: receipts::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        // No role preset of its own: the lead of the lane's project holds seat, admit and the verdicts, a reviewer
        // `lane.review.settle`, a planner `lane.plan.propose`; each by a Grant the Owner gives.
        role_presets: Vec::new(),
    };
    // The Grant it asks for itself: its job, the read that shows the job its rows, and the power to stand before
    // the two placing verbs of `gpu` (the narrower power: it may not call them).
    d.grant_asked = GrantAsked {
        powers: [
            jobs::REVIEW_OVERDUE,
            powers::READ,
            run_before(&gpu::ORDER_PLACE),
            run_before(&gpu::ORDER_PLACE_OPEN),
        ]
        .into_iter()
        .collect(),
    };
    d.files = vec![
        FileDecl::of("PACK.md", PACK_TEXT),
        FileDecl::of("skills/lane-lead/SKILL.md", LEAD_SKILL),
        FileDecl::of("presets/fortnight-of-96-hours.json", PRESET),
    ];
    d
}

/// What part of its allowance a lane has used, for the body of another pack. It answers inside the vault.
fn share_used_port() -> PortDecl {
    let one = PortOperation::new(
        ports::SHARE_USED,
        Reach::Inside,
        form::RUNS,
        form::SHARE_USED,
    );
    PortDecl::new(ports::SHARE_USED, form::RUNS, form::SHARE_USED).with(one)
}

/// The verbs. Every write is reversible work at the call's place (the lane's project) and reaches only the pack's
/// own rows.
fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let write = |name, input, output, undo| {
        VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &fx)
    };
    vec![
        VerbDecl::read(verbs::GET, form::NOTHING, form::LANE_SEEN),
        VerbDecl::read(verbs::PREVIEW, form::NOTHING, form::PERIOD_SEEN),
        VerbDecl::read(verbs::ARM_LIST, form::ARM_LIST_ARGS, form::ARMS),
        VerbDecl::read(verbs::FORECAST_SCORE, form::NOTHING, form::SCORES),
        // The entry that fills the pack's own port: only the core calls it. It stands under the power of the pack's job,
        // which the pack's Grant holds in every vault that has the pack: no new one is asked.
        VerbDecl {
            power: jobs::REVIEW_OVERDUE,
            ..VerbDecl::read(ports::SHARE_USED, form::RUNS, form::SHARE_USED)
                .filling(ports::SHARE_USED, ports::SHARE_USED)
        },
        write(
            verbs::SEAT,
            form::SEAT_ARGS,
            form::SEAT_OUTCOME,
            Undo::ByVerb {
                verb: verbs::UNSEAT,
            },
        ),
        write(
            verbs::UNSEAT,
            form::FAMILY_REF,
            form::SEAT_OUTCOME,
            Undo::ByVerb { verb: verbs::SEAT },
        ),
        // A later proposal replaces the standing one.
        write(
            verbs::PROPOSE,
            form::PROPOSE_ARGS,
            form::PROPOSED,
            Undo::ByVerb {
                verb: verbs::PROPOSE,
            },
        ),
        // CHOICE[lane-admit-undo]: the brief names `lane.arm.kill`; a kill scores a loss the family did not earn, so the
        // verb that takes an admit back is `lane.arm.invalid` (reason: withdrawn), which closes the arm unscored.
        write(
            verbs::ADMIT,
            form::ADMIT_ARGS,
            form::ARM_OUTCOME,
            Undo::ByVerb {
                verb: verbs::INVALID,
            },
        ),
        // One forecast, before the rung's first claim: nothing takes it back.
        write(
            verbs::FORECAST,
            form::FORECAST_ARGS,
            form::ARM_OUTCOME,
            Undo::OneWay,
        ),
        // A verdict is one write and a closed rung is not rewritten: a correction is a new arm.
        write(
            verbs::KILL,
            form::VERDICT_ARGS,
            form::ARM_OUTCOME,
            Undo::OneWay,
        ),
        write(
            verbs::HOLD,
            form::VERDICT_ARGS,
            form::ARM_OUTCOME,
            Undo::OneWay,
        ),
        write(
            verbs::INVALID,
            form::INVALID_ARGS,
            form::ARM_OUTCOME,
            Undo::OneWay,
        ),
        write(
            verbs::PROMOTE,
            form::VERDICT_ARGS,
            form::ARM_OUTCOME,
            Undo::OneWay,
        ),
        write(
            verbs::REVIEW_SETTLE,
            form::REVIEW_ARGS,
            form::ARM_OUTCOME,
            Undo::OneWay,
        ),
        // The armed job, also callable by hand: it writes a notice row that says a fact of the rows; a second
        // run writes the same row again, so it names no way back and is not one-way.
        write(
            jobs::REVIEW_OVERDUE,
            form::CORE_FRAME,
            form::COUNT,
            Undo::Unstated,
        ),
    ]
}

/// The Setting keys: the policy of a lane, at the lane's project and nowhere else (the brief: place, the lane's
/// project), and the vault's one list of managed offers. A lane exists where `lane.allowance` is set.
/// Lane policy keys are normal; `lane.owner_open.family.seat` is the one vault-wide risky opening key.
fn declared_keys() -> Vec<KeyDecl> {
    let at_the_lane = [PlaceKind::Project];
    let key = |name: Name, default: Value| {
        KeyDecl::new(name, default.clone(), default, CompareRule::NotComparable).at(&at_the_lane)
    };
    let int = |name: Name, n: i64| key(name, Value::Int(n));
    vec![
        // The ruling, fail closed vault-wide: a hook at any place reads this one list, so it is set at the vault only.
        // Its strictest, which the core reads for a vault slot it cannot read or two heads at the vault, says every
        // offer is managed (`body::managed_offers`), never "none".
        KeyDecl::new(
            keys::MANAGED_OFFERS,
            Value::List(Vec::new()),
            Value::List(vec![Value::Name(words::MANAGED_OFFERS_NOT_READ)]),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault]),
        key(keys::OFFERS, Value::List(Vec::new())),
        // 0 reads as "no lane" (a key that is not set until set is need G193).
        int(keys::PERIOD, 0),
        int(keys::ALLOWANCE, 0),
        key(keys::RUNGS, Value::List(Vec::new())),
        int(keys::PINNED, 0),
        key(keys::PINNED_TRACK, Value::Name(Name::new("interest"))),
        int(keys::SEAT_CAP, 0),
        int(keys::PINNED_SEAT_CAP, 0),
        int(keys::FLOOR_ARMS, 0),
        int(keys::RESERVE, 0),
        int(keys::NEW_IDEA_SLOTS, 0),
        int(keys::NEW_IDEA_PERIODS, defaults::NEW_IDEA_PERIODS),
        key(
            keys::RULE,
            Value::List(vec![Value::Name(Name::new("payoff"))]),
        ),
        int(keys::WINDOW_PERIODS, defaults::WINDOW_PERIODS),
        int(keys::POSTERIOR_SLOTS, defaults::POSTERIOR_SLOTS),
        int(keys::POSTERIOR_EVIDENCE, defaults::POSTERIOR_EVIDENCE),
        int(keys::RUNNING_PER_FAMILY, 0),
        int(keys::REVIEW_SECONDS, 0),
        key(keys::FORECAST_REQUIRED, Value::Bool(false)),
        int(keys::FORECAST_SCORE_AFTER, defaults::FORECAST_SCORE_AFTER),
        int(keys::HOLD_TTL, defaults::HOLD_TTL),
        int(keys::REVIEW_OVERDUE_AFTER, defaults::REVIEW_OVERDUE_AFTER),
    ]
}

/// The hook before the two placing verbs of `gpu`: an order on an offer `lane.offers` names is skipped.
// CHOICE[lane-4]: the rule for a managed offer is a hook of this pack, not a rule inside `gpu`.
// CHOICE[LANE-Q1]: reading A: a lane refuses only inside a lane the Owner set up; an offer no lane names meets no rule of this pack.
fn managed_offer_hook() -> HookDecl {
    HookDecl {
        name: hooks::MANAGED_OFFER,
        at: HookAt::Before(VerbSelector {
            verbs: vec![
                VerbPattern::Exact(gpu::ORDER_PLACE),
                VerbPattern::Exact(gpu::ORDER_PLACE_OPEN),
            ],
            keys: Vec::new(),
        }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::Continue, OutcomeKind::Skip],
    }
}

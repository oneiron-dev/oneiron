//! The declaration of the local-inference pack (brief section 2). Data only.

use crate::forms::names as form;
use crate::leans_on::{FORM_NOTHING, FORM_SLOT_ANSWER, FORM_SLOT_DESCRIBED, FORM_SLOT_REQUEST, MODEL_SLOT, MODEL_SLOT_DESCRIBE, MODEL_SLOT_SERVE};
use crate::{PACK, effects, jobs, keys, kinds, ports, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::schedule::{Backoff, JobDecl, When};
use core_pack_api::decls::secret::{RequestClass, RequestShape};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::body::EFFECT_A_MODEL_ANSWERS;
use core_pack_api::{BodyForm, FileDecl, PortDecl, PortOperation, Reach, ContentHash, Declaration, EffectDecl, GrantAsked, RolePreset, Undo, VerbDecl, Version};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 2, 0);

/// The text for models that says what the pack is for. The core stores and hashes it.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The source host of the weights the old code fetched (`E/model_manager.rs`, the hub's base address).
pub const WEIGHTS_SOURCE_HOST: &str = "huggingface.co";
/// The one outside request (D10): a GET of a pinned file, or of the model card, at one commit, no body.
/// NEEDS[LOCAL-FETCH-REDIRECT] (the hub redirects it to its file host) and NEEDS[G67] (a file over the largest answer).
pub const WEIGHTS_FILE_PATH: &str = "/*/*/resolve/*/**";
/// The fetch's back-off, the defaults of `local.fetch.retry_first_secs` and `local.fetch.retry_longest_secs`: a job
/// cannot read a Setting for its back-off yet, so the declaration carries the defaults (a changed key changes no
/// retry until it can).
pub const FETCH_RETRY_FIRST_SECS: i64 = 5;
pub const FETCH_RETRY_LONGEST_SECS: i64 = 60;

/// NEEDS[G32]: the organ's build is pinned by `OrganRecipe::hash` (core-pack's `organ.rs`), which `core-pack-api`
/// does not give a pack, and no build of the organ exists before the organ host is joined. Until then the
/// declaration pins this all-zero hash, which no build has: it says "no build", and nothing starts from it.
pub const ORGAN_BUILD_NOT_BUILT: ContentHash = ContentHash([0; 32]);

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    // One supervised process on each machine (the owner's ruling of 3 Nov 2026).
    d.body = BodyForm::Organ { build: ORGAN_BUILD_NOT_BUILT };
    // What is wanted, present or failed is a fact of one machine: it does not travel. It holds no word of the vault.
    d.kinds = vec![KindDecl::new(kinds::WEIGHTS, kinds::WEIGHTS, Shape::Table).stays_on_one_machine("what is wanted, present or failed on the machine that fetches it")];
    d.effects = vec![EffectDecl { name: effects::ROWS, guarded: false }, EffectDecl { name: effects::FILE_FETCHED, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // Armed for one wanted pin, due at once; on the machine that wants; late: run once.
    let backoff = Backoff { first_ms: FETCH_RETRY_FIRST_SECS as u64 * 1000, cap_ms: Some(FETCH_RETRY_LONGEST_SECS as u64 * 1000) };
    d.jobs = vec![JobDecl::new(jobs::FETCH, When::PerArming).at_its_subject().under_power(jobs::FETCH).may_be_taken_again().with_backoff(backoff)];
    d.ports_filled = vec![MODEL_SLOT];
    d.ports_offered = vec![PortDecl::new(ports::SOURCE, form::REQUEST_FRAME, form::FAR_ANSWER).with(PortOperation::new(ports::SOURCE_FILE, Reach::ReadOutside, form::REQUEST_FRAME, form::FAR_ANSWER))];
    d.words.error_words = words::ALL.to_vec();
    // A member reads status. Want and drop are the Owner's: the brief gives a member a machine they hold, and no act
    // names its machine yet (NEEDS[GITB-N2]).
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: vec![verbs::STATUS] }];
    // The pack's own Grant holds its fetch job and its two `model.slot` fill entries
    // (judged on the filler pack's Grant by the Gate's `judge_fill_power`, CHOICE[G1-grant]).
    d.grant_asked = GrantAsked {
        powers: [jobs::FETCH, verbs::SLOT_DESCRIBE, verbs::SLOT_SERVE]
            .into_iter()
            .collect(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d.requests.shapes = vec![RequestShape { host: WEIGHTS_SOURCE_HOST.into(), method: "GET".into(), path: WEIGHTS_FILE_PATH.into(), class: RequestClass::Read }];
    d
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [effects::ROWS];
    let by = |verb: Name| Undo::ByVerb { verb };
    // A model on this machine answers: the receipt names the model (`gate.a_model_answers`). Nothing leaves the vault
    // and no row changes, so there is nothing to undo and nothing to name as an undo: Unstated.
    let mut serve = VerbDecl::write(verbs::SLOT_SERVE, FORM_SLOT_REQUEST, FORM_SLOT_ANSWER, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_A_MODEL_ANSWERS])
        .filling(MODEL_SLOT, MODEL_SLOT_SERVE);
    // The answer is the model's words: the Gate keeps none of it (model-routing's names, part 1).
    serve.answer_not_kept = true;
    vec![
        VerbDecl::read(verbs::STATUS, form::NOTHING, form::WEIGHTS_STATUS),
        // The want reads the model card at the pin's commit (the licence it classes) through the port's one GET.
        VerbDecl::write(verbs::WANT, form::WANT_ASKED, form::WEIGHTS_NAMED, classes::REVERSIBLE_WORK, by(verbs::DROP), &fx)
            .calling(ports::SOURCE, ports::SOURCE_FILE),
        VerbDecl::write(jobs::FETCH, form::CORE_FRAME, form::WEIGHTS_NAMED, classes::REVERSIBLE_WORK, by(verbs::DROP), &[effects::ROWS, effects::FILE_FETCHED])
            .calling(ports::SOURCE, ports::SOURCE_FILE),
        // Drop answers the want that brings the row back (the pin it dropped): its undo's input.
        VerbDecl::write(verbs::DROP, form::WEIGHTS_NAMED, form::WANT_ASKED, classes::REVERSIBLE_WORK, by(verbs::WANT), &fx),
        VerbDecl::read(verbs::SLOT_DESCRIBE, FORM_NOTHING, FORM_SLOT_DESCRIBED).filling(MODEL_SLOT, MODEL_SLOT_DESCRIBE),
        serve,
    ]
}

/// Every number the old code held as a constant, with today's value as its default. All NORMAL (ruling (a)).
fn declared_keys() -> Vec<KeyDecl> {
    let machine = [PlaceKind::Vault, PlaceKind::Machine];
    let at_machine = |name: Name, value: Value| KeyDecl::new(name, value.clone(), value, CompareRule::NotComparable).at(&machine);
    let int = |name: Name, default: i64| at_machine(name, Value::Int(default));
    let warm = Value::List(vec![Value::Text("embed".into()), Value::Text("tag".into())]);
    vec![
        at_machine(keys::ON, Value::Bool(true)),
        at_machine(keys::IDLE_STOP, Value::Bool(false)),
        at_machine(keys::WARM, warm),
        KeyDecl::new(keys::UPDATE, Value::Name(Name::new("follow_season")), Value::Name(Name::new("follow_season")), CompareRule::NotComparable),
        // The person picks and runs any model on their own machine, a research-licensed one too: no yes is asked.
        KeyDecl::new(
            keys::LICENCES_NONCOMMERCIAL,
            Value::Bool(true),
            Value::Bool(false),
            CompareRule::NotComparable,
        )
        .at(&machine),
        int(keys::FETCH_RETRY_FIRST_SECS, FETCH_RETRY_FIRST_SECS),
        int(keys::FETCH_RETRY_LONGEST_SECS, FETCH_RETRY_LONGEST_SECS),
        int(keys::DISPATCH_LIVE_STREAK_CAP, 8),
        int(keys::DISPATCH_LIVE_BATCH_CAP, 1),
        int(keys::DISPATCH_BULK_BATCH_CAP, 8),
        int(keys::DISPATCH_LIVE_PENDING_CAP, 64),
        int(keys::DISPATCH_BULK_PENDING_CAP, 64),
        int(keys::ENGINE_PREFERRED_P50_GAIN_PERMILLE, 30),
        int(keys::ENGINE_PREFERRED_P95_SLACK_PERMILLE, 50),
        int(keys::SESSION_PARK_IDLE_AFTER_SECS, 300),
        int(keys::SESSION_PARK_SWEEP_EVERY_SECS, 30),
        int(keys::SESSION_SNAPSHOT_MIN_FRONTIER_TOKENS, 1700),
        int(keys::SESSION_PLANNER_BINDINGS, 4096),
        int(keys::EMBED_FORWARD_TOKENS, 512),
        int(keys::TRACE_CAPACITY, 1024),
    ]
}

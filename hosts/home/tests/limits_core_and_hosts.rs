//! Proof for row `limits-not-set-in-core-and-hosts`:
//! On a scratch vault with nothing set:
//! 1. One staged file of 100 MiB is accepted cleanly (`gate.large_bytes_one_max_bytes` starts Absent);
//!    an explicit Owner-set tighter value refuses larger stagings naming the key.
//! 2. An agent's access unused for 184 days still works cleanly (`grant.agent_access_pauses_after_unused_ms`
//!    starts Absent), and a Delegate Grant with default end has no end (`grant.delegate_ends_after_ms`
//!    starts Absent); explicit Owner-set tighter values are enforced.
//! 3. `memory.hold_outside_claims` composes cleanly with `<pack>.import.settles`:
//!    (a) off by default -> an imported ordinary claim of a pack's job lands Approved while a critical
//!        claim stays Proposed;
//!    (b) on -> the same ordinary imported claim is held Proposed until the Owner admits that account
//!        via `<pack>.import.settles`, while critical claims stay Proposed.
//! 4. Core and machine Setting defaults match `LIMITS-LIST.md` and STAYS items remain intact.
//! 5. `machine.card_tool_wait_ms` is what a machine's sampler waits for a real cards' tool.
//! 6. With `machine.door_stop_wait_ms` not set, the stop of a supplied door waits for no abandoned
//!    challenge, and still answers a proved call that comes behind it.

use core_gate::core_body::part_a::setting::{
    CLEAR, READ, RowSlot, RowSlotValue, SET, SET_AT_ROW, Slot, ValueInForce,
};
use core_gate::core_body::part_b::grant::{GIVE, SHOW, Shown};
use core_gate::tables::keys as gate_keys;
use core_memory::KEY_HOLD_OUTSIDE_CLAIMS;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{
    EndChoice, Give, GrantKind, Holder, HolderKind, Reach, keys as grant_keys, powers,
};
use core_pack_api::decls::schedule::{DAY_MS, JobDecl, When};
use core_pack_api::decls::setting::{
    AbsentEnd, SettingPlace, Value, import_settles_key, is_import_settles_key,
};
use core_pack_api::rows::memory::{
    ApprovalState, ClaimBody, EntityId, NewClaim, NewEntity, Source, Stake, TABLE_CLAIM,
    WriteContext, Writer, WriterClass,
};
use core_pack_api::rows::scope::{Moment, Place, Window, level};
use core_pack_api::rows::store::{Batch, BlobHash, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    GrantAsked, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version, armed_about,
};
use host_node::door;
use host_node::outside::peaks::{Sampler, card_tool_wait_in_force};
use proofs_host::cards::{card_tool, cgroups_of};
use proofs_host::program::{Home, output, wait_within};
use proofs_host::{Build, Vault, done, refused, while_none_opens};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeSet;
use std::time::Duration;

const PACK: Name = Name::new("probe");
const KIND_FILE: Name = Name::new("probe.file");
const KIND_ACCOUNT: Name = Name::new("probe.account");
const KIND_TOPIC: Name = Name::new("probe.topic");
const KIND_FACT: Name = Name::new("probe.fact");
const KIND_WORK: Name = Name::new("probe.work");
const KEY_IMPORT_SETTLES: Name = Name::new("probe.import.settles");
const EFFECT_ROWS: Name = Name::new("probe.rows");
const VERB_STAGE: Name = Name::new("probe.stage");
const VERB_PING: Name = Name::new("probe.ping");
const VERB_SETUP: Name = Name::new("probe.setup");
const VERB_QUEUE_SYNC: Name = Name::new("probe.queue_sync");
const VERB_SYNC: Name = Name::new("probe.sync");
const CLASS_WORK: Name = Name::new("checkin.class.reversible_work");

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StageArgs {
    name: String,
    size: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SetupArgs {
    label: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SetupOut {
    account: RowKey,
    topic: EntityId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SyncWork {
    account: RowKey,
    topic: EntityId,
    label: String,
}

fn home() -> Place {
    Place::whole_world(Id::of(
        Purpose::new("test.limits.core_and_hosts"),
        &[b"home"],
    ))
}

fn probe_decl() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![
        KindDecl::new(KIND_FILE, KIND_FILE, Shape::Table),
        KindDecl::new(KIND_ACCOUNT, KIND_ACCOUNT, Shape::Table),
        KindDecl::new(KIND_WORK, KIND_WORK, Shape::Table),
        KindDecl::new(
            KIND_TOPIC,
            core_pack_api::rows::memory::TABLE_ENTITY,
            Shape::Entity { document: None },
        ),
        KindDecl::new(KIND_FACT, TABLE_CLAIM, Shape::Claim),
    ];
    d.keys = vec![import_settles_key(KEY_IMPORT_SETTLES, &[KIND_ACCOUNT])];
    d.effects = vec![EffectDecl {
        name: EFFECT_ROWS,
        guarded: false,
    }];
    let form = Name::new("probe.form");
    let write = |name: Name| {
        VerbDecl::write(
            name,
            form.clone(),
            form.clone(),
            CLASS_WORK,
            Undo::Unstated,
            &[EFFECT_ROWS],
        )
    };
    d.verbs = vec![
        write(VERB_STAGE),
        VerbDecl::read(VERB_PING, form.clone(), form.clone()),
        write(VERB_SETUP),
        write(VERB_QUEUE_SYNC),
        write(VERB_SYNC),
    ];
    d.jobs = vec![
        JobDecl::new(VERB_SYNC, When::Deadline)
            .at_its_subject()
            .on_the_home_machine()
            .may_be_taken_again(),
    ];
    d.grant_asked = GrantAsked {
        powers: [
            powers::READ,
            powers::WORK,
            VERB_STAGE,
            VERB_PING,
            VERB_SETUP,
            VERB_QUEUE_SYNC,
            VERB_SYNC,
        ]
        .into_iter()
        .collect(),
    };
    d
}

struct ProbeBody(Declaration);

impl ProbeBody {
    fn kind(&self, name: &Name) -> &KindDecl {
        self.0
            .kinds
            .iter()
            .find(|k| &k.name == name)
            .expect("declared kind")
    }
}

impl CompiledBody for ProbeBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("probe.bad_input"), "bad probe input");
        if name == &VERB_PING {
            return Ok(Answer {
                output: postcard::to_allocvec(&true).expect("enc"),
                ..Answer::default()
            });
        }
        if name == &VERB_SYNC {
            assert_eq!(
                cx.actor.kind,
                HolderKind::Pack,
                "probe.sync must execute as the pack's own job"
            );
            let work_key = armed_about(input)?;
            let work: SyncWork = view
                .get(&work_key)
                .and_then(|row| row.read())
                .ok_or_else(bad)?;
            let wcx = WriteContext {
                writer: Writer {
                    id: cx.actor.id,
                    class: WriterClass::Outside,
                },
                at: cx.at,
            };
            let fact_kind = self.kind(&KIND_FACT);
            let make = |stake: Stake, suffix: &str| NewClaim {
                subject: work.topic,
                predicate: Name::new("probe.imported_fact"),
                value: format!("{}-{suffix}", work.label),
                holds: Window::ALWAYS,
                place: cx.place,
                source: Source::Imported,
                stake,
                level: level::PRIVATE,
                written_from: vec![work.account.clone()],
                origin: format!("{}/{suffix}", work.label).into_bytes(),
            };
            let (ord_id, ord_batch) = core.memory().state_claim(
                view,
                fact_kind,
                &wcx,
                make(Stake::Ordinary, "ordinary"),
            )?;
            let (crit_id, crit_batch) = core.memory().state_claim(
                view,
                fact_kind,
                &wcx,
                make(Stake::Critical, "critical"),
            )?;
            return Ok(Answer {
                output: postcard::to_allocvec(&(ord_id, crit_id)).expect("enc"),
                batch: ord_batch.and(crit_batch),
                ..Answer::default()
            });
        }

        let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
        if name == &VERB_STAGE {
            let args: StageArgs = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
            let bytes = vec![0x5au8; args.size];
            let hash: BlobHash = core.stage_blob(&bytes)?;
            let key = RowKey::new(KIND_FILE, args.name.into_bytes());
            let draft = Draft::of(key.clone(), KIND_FILE, cx.place, &(hash, args.size as u64));
            return Ok(Answer {
                output: postcard::to_allocvec(&hash).expect("enc"),
                batch: Batch::new().put(draft).use_blob(key, hash),
                ..Answer::default()
            });
        }
        if name == &VERB_SETUP {
            let args: SetupArgs = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
            let wcx = WriteContext {
                writer: Writer {
                    id: cx.actor.id,
                    class: WriterClass::Human,
                },
                at: cx.at,
            };
            let account_key = RowKey::new(KIND_ACCOUNT, args.label.as_bytes().to_vec());
            let account_batch = core.memory().put_table_row(
                view,
                self.kind(&KIND_ACCOUNT),
                &wcx,
                Draft::of(account_key.clone(), KIND_ACCOUNT, cx.place, &args.label),
                &[],
            )?;
            let (topic, topic_batch) = core.memory().put_entity(
                view,
                self.kind(&KIND_TOPIC),
                &wcx,
                NewEntity {
                    origin: format!("topic/{}", args.label).into_bytes(),
                    place: cx.place,
                    label: args.label,
                    fields: Default::default(),
                    level: level::PRIVATE,
                    document: None,
                    source: Source::UserStated,
                    written_from: Vec::new(),
                },
            )?;
            return Ok(Answer {
                output: postcard::to_allocvec(&SetupOut {
                    account: account_key,
                    topic,
                })
                .expect("enc"),
                batch: account_batch.and(topic_batch),
                ..Answer::default()
            });
        }
        if name == &VERB_QUEUE_SYNC {
            let work: SyncWork = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
            let key = RowKey::new(KIND_WORK, work.label.as_bytes().to_vec());
            let draft = Draft::of(key.clone(), KIND_WORK, cx.place, &work);
            return Ok(Answer {
                output: postcard::to_allocvec(&key).expect("enc"),
                batch: Batch::new().put(draft),
                ..Answer::default()
            }
            .arming(VERB_SYNC, key, cx.at));
        }
        Err(bad())
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn open_probe_vault() -> Vault {
    let decl = probe_decl();
    let mut vault = Vault::open(Build::default().with_pack(decl.clone(), ProbeBody(decl.clone())));
    vault.install(&decl);
    vault
}

fn set_vault_key(vault: &mut Vault, key: Name, value: Value) {
    let answer = vault.set(None, key, value);
    vault.done_or_confirmed(answer, &SET);
}

fn read_setting(vault: &mut Vault, key: Name) -> ValueInForce {
    vault.owner(READ, &key, home())
}

fn claim_approvals_for(vault: &mut Vault, topic: EntityId) -> Vec<(String, ApprovalState)> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter()
        .filter(|(k, _)| k.table == TABLE_CLAIM)
        .filter_map(|(_, row)| row.read::<ClaimBody>())
        .filter(|claim| claim.subject == topic)
        .map(|claim| (claim.value, claim.approval))
        .collect()
}

/// 1. On a scratch vault with nothing set, one staged file of 100 MiB is accepted cleanly;
///    an explicit Owner-set tighter bound on `gate.large_bytes_one_max_bytes` is enforced.
#[test]
fn one_hundred_mib_staged_file_is_accepted_by_default_and_tighter_cap_refuses() {
    let mut vault = open_probe_vault();
    assert_eq!(
        read_setting(&mut vault, gate_keys::LARGE_BYTES_ONE_MAX).value,
        Value::Absent,
        "gate.large_bytes_one_max_bytes starts Absent"
    );

    const HUNDRED_MIB: usize = 100 * 1024 * 1024;
    let hash: BlobHash = vault.owner(
        VERB_STAGE,
        &StageArgs {
            name: "big-100mib".into(),
            size: HUNDRED_MIB,
        },
        home(),
    );
    assert_ne!(hash, BlobHash::of(&[]));

    // Owner configures an explicit tighter bound of 1 KiB -> 2 KiB is refused naming the key,
    // while 512 B still succeeds.
    set_vault_key(
        &mut vault,
        gate_keys::LARGE_BYTES_ONE_MAX,
        Value::Int(1_024),
    );
    let over = refused(vault.owner_answer(
        VERB_STAGE,
        &StageArgs {
            name: "over-cap".into(),
            size: 2_048,
        },
        home(),
    ));
    assert_eq!(over.word, Name::new("gate.large_bytes_over_bound"));
    assert!(
        over.why.contains(gate_keys::LARGE_BYTES_ONE_MAX.as_str()),
        "refusal names setting key: {over}"
    );
    let _small: BlobHash = vault.owner(
        VERB_STAGE,
        &StageArgs {
            name: "within-cap".into(),
            size: 512,
        },
        home(),
    );
}

/// 2. On a scratch vault with nothing set, an agent's access unused for 184 days still works
///    cleanly, and a Delegate Grant with default end has no end; explicit Owner-set tighter values
///    on both Settings are enforced.
#[test]
fn agent_access_unused_for_184_days_works_by_default_and_tighter_settings_bind() {
    let mut vault = open_probe_vault();
    assert_eq!(
        read_setting(&mut vault, grant_keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS).value,
        Value::Absent
    );
    assert_eq!(
        read_setting(&mut vault, grant_keys::DELEGATE_ENDS_AFTER_MS).value,
        Value::Absent
    );

    let agent = vault.let_in_agent("helper-agent", None);
    vault.give(
        Holder::person(agent.person),
        None,
        &[VERB_PING, powers::READ],
        Reach::At(home()),
    );

    // Initial use succeeds.
    done(
        vault.call_as(&agent.key, VERB_PING, &(), home()),
        &VERB_PING,
    );

    // Advance 184 days without any use by the agent -> still works cleanly!
    vault.tick_after(184 * DAY_MS);
    done(
        vault.call_as(&agent.key, VERB_PING, &(), home()),
        &VERB_PING,
    );

    // Delegate Grant with default end gets no end when nothing is set.
    let human_a = vault.let_in("delegate-a", None);
    let give_default = Give::new(
        Holder::person(human_a.person),
        None,
        BTreeSet::from([powers::READ]),
        Reach::At(home()),
        GrantKind::DelegateEnding {
            end: EndChoice::Default,
        },
    );
    let given_a = vault.owner_answer(GIVE, &give_default, home());
    vault.done_or_confirmed(given_a, &GIVE);
    let shown: Shown = vault.owner(SHOW, &(), home());
    let grant_a = shown
        .grants
        .iter()
        .find(|(g, _)| g.holder == Holder::person(human_a.person))
        .expect("delegate-a grant")
        .0
        .clone();
    assert_eq!(
        grant_a.kind.ends(),
        None,
        "delegate grant with default end has no expiry when setting is Absent"
    );

    // Owner configures explicit tighter bounds on both Settings -> both are enforced!
    set_vault_key(
        &mut vault,
        grant_keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS,
        Value::Int((10 * DAY_MS) as i64),
    );
    vault.tick_after(11 * DAY_MS);
    let paused = refused(vault.call_as(&agent.key, VERB_PING, &(), home()));
    assert_eq!(paused.word, Name::new("grant.paused"));
    assert!(
        paused
            .why
            .contains(grant_keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS.as_str()),
        "refusal names setting key: {paused}"
    );

    set_vault_key(
        &mut vault,
        grant_keys::DELEGATE_ENDS_AFTER_MS,
        Value::Int((30 * DAY_MS) as i64),
    );
    let human_b = vault.let_in("delegate-b", None);
    let give_bounded = Give::new(
        Holder::person(human_b.person),
        None,
        BTreeSet::from([powers::READ]),
        Reach::At(home()),
        GrantKind::DelegateEnding {
            end: EndChoice::Default,
        },
    );
    let given_b = vault.owner_answer(GIVE, &give_bounded, home());
    vault.done_or_confirmed(given_b, &GIVE);
    let shown_after: Shown = vault.owner(SHOW, &(), home());
    let grant_b = shown_after
        .grants
        .iter()
        .find(|(g, _)| g.holder == Holder::person(human_b.person))
        .expect("delegate-b grant")
        .0
        .clone();
    assert!(
        grant_b.kind.ends().is_some(),
        "delegate grant with default end gets an expiry when grant.delegate_ends_after_ms is set"
    );
}

/// 3. Both compositions of `memory.hold_outside_claims` and `<pack>.import.settles`:
///    (a) `memory.hold_outside_claims` off (default) -> an imported ordinary claim of a pack's job
///        lands Approved while a critical claim stays Proposed;
///    (b) `memory.hold_outside_claims` on -> the same ordinary imported claim is held Proposed
///        until the Owner admits that account via `<pack>.import.settles`, while critical stays Proposed.
#[test]
fn outside_imported_claim_composes_hold_outside_claims_and_import_settles() {
    let mut vault = open_probe_vault();
    assert_eq!(
        read_setting(&mut vault, KEY_HOLD_OUTSIDE_CLAIMS).value,
        Value::Bool(false),
        "memory.hold_outside_claims starts off"
    );
    // `<pack>.import.settles` stays unchanged (default false, Risky, NotComparable at PlaceKind::Row).
    let import_decl = probe_decl()
        .keys
        .into_iter()
        .find(|k| k.name == KEY_IMPORT_SETTLES)
        .expect("import.settles key");
    assert!(is_import_settles_key(&import_decl));
    assert_eq!(import_decl.default, Value::Bool(false));

    let setup: SetupOut = vault.owner(
        VERB_SETUP,
        &SetupArgs {
            label: "acct-1".into(),
        },
        home(),
    );

    // (a) memory.hold_outside_claims = false (default): ordinary imported claim lands Approved,
    //     critical stays Proposed.
    let _: RowKey = vault.owner(
        VERB_QUEUE_SYNC,
        &SyncWork {
            account: setup.account.clone(),
            topic: setup.topic,
            label: "off-default".into(),
        },
        home(),
    );
    let (receipts_a, refusals_a) = vault.ticks_and_refusals(4);
    assert!(refusals_a.is_empty(), "refusals: {refusals_a:?}");
    assert!(
        receipts_a.iter().any(|r| r.verb == VERB_SYNC),
        "pack job fired"
    );
    let approvals_a = claim_approvals_for(&mut vault, setup.topic);
    assert!(
        approvals_a.contains(&("off-default-ordinary".into(), ApprovalState::Approved)),
        "ordinary claim approves when hold_outside_claims is off: {approvals_a:?}"
    );
    assert!(
        approvals_a.contains(&("off-default-critical".into(), ApprovalState::Proposed)),
        "critical claim stays held even when hold_outside_claims is off: {approvals_a:?}"
    );

    // (b1) Turn memory.hold_outside_claims = true -> same ordinary imported claim is held Proposed
    //      while the account is not admitted.
    set_vault_key(&mut vault, KEY_HOLD_OUTSIDE_CLAIMS, Value::Bool(true));
    assert_eq!(
        read_setting(&mut vault, KEY_HOLD_OUTSIDE_CLAIMS).value,
        Value::Bool(true)
    );
    let _: RowKey = vault.owner(
        VERB_QUEUE_SYNC,
        &SyncWork {
            account: setup.account.clone(),
            topic: setup.topic,
            label: "on-unadmitted".into(),
        },
        home(),
    );
    let (_, refusals_b1) = vault.ticks_and_refusals(4);
    assert!(refusals_b1.is_empty(), "refusals: {refusals_b1:?}");
    let approvals_b1 = claim_approvals_for(&mut vault, setup.topic);
    assert!(
        approvals_b1.contains(&("on-unadmitted-ordinary".into(), ApprovalState::Proposed)),
        "ordinary imported claim is held when hold_outside_claims is on and account is unadmitted: {approvals_b1:?}"
    );
    assert!(
        approvals_b1.contains(&("on-unadmitted-critical".into(), ApprovalState::Proposed)),
        "critical claim stays held: {approvals_b1:?}"
    );

    // (b2) Owner admits the account via `<pack>.import.settles` -> ordinary imported claim lands
    //      Approved while critical stays Proposed.
    let admit = RowSlotValue {
        at: RowSlot {
            key: KEY_IMPORT_SETTLES,
            kind: KIND_ACCOUNT,
            row: setup.account.clone(),
            person: None,
        },
        value: Value::Bool(true),
    };
    let admitted_ans = vault.owner_answer(SET_AT_ROW, &admit, home());
    vault.done_or_confirmed(admitted_ans, &SET_AT_ROW);

    let _: RowKey = vault.owner(
        VERB_QUEUE_SYNC,
        &SyncWork {
            account: setup.account.clone(),
            topic: setup.topic,
            label: "on-admitted".into(),
        },
        home(),
    );
    let (_, refusals_b2) = vault.ticks_and_refusals(4);
    assert!(refusals_b2.is_empty(), "refusals: {refusals_b2:?}");
    let approvals_b2 = claim_approvals_for(&mut vault, setup.topic);
    assert!(
        approvals_b2.contains(&("on-admitted-ordinary".into(), ApprovalState::Approved)),
        "ordinary imported claim lands Approved once Owner admits the account: {approvals_b2:?}"
    );
    assert!(
        approvals_b2.contains(&("on-admitted-critical".into(), ApprovalState::Proposed)),
        "critical claim stays held even for an admitted account: {approvals_b2:?}"
    );
}

/// 4. Core and machine Setting defaults match `LIMITS-LIST.md`, machine knobs can be raised,
///    lowered, or disabled (0 / Absent), and STAYS / held items stay untouched.
#[test]
fn core_and_machine_defaults_match_the_list_and_stays_remain_untouched() {
    let mut vault = open_probe_vault();
    let core = core_gate::tables::core_decl().expect("core declaration checks");

    // Check-in: agent_rung_wait_ms is 10 minutes (good defaults B17), Absent still settable; sure_at_permille (held
    // for Owner) stays 950;
    // opening_reask_ms (knob) stays 86_400_000.
    let agent_rung = core
        .keys
        .iter()
        .find(|k| k.name.as_str() == "checkin.agent_rung_wait_ms")
        .expect("checkin.agent_rung_wait_ms");
    assert_eq!(
        (&agent_rung.default, agent_rung.absent),
        (&Value::Int(600_000), Some(AbsentEnd::Loosest))
    );
    assert_eq!(
        read_setting(&mut vault, Name::new("checkin.sure_at_permille")).value,
        Value::Int(950)
    );
    assert_eq!(
        read_setting(&mut vault, Name::new("checkin.opening_reask_ms")).value,
        Value::Int(DAY_MS as i64)
    );

    // Store: second-open constraint defaults false; the two STAYS write constraints stay true;
    // feed_retention_ms knob stays 7 days.
    assert_eq!(
        read_setting(
            &mut vault,
            Name::new("store.refuse_a_second_open_while_a_writer_holds_the_folder")
        )
        .value,
        Value::Bool(false)
    );
    assert_eq!(
        read_setting(
            &mut vault,
            Name::new("store.refuse_a_change_whose_expectations_no_longer_hold")
        )
        .value,
        Value::Bool(true)
    );
    assert_eq!(
        read_setting(
            &mut vault,
            Name::new("store.refuse_a_marker_cleared_with_a_token_used_before")
        )
        .value,
        Value::Bool(true)
    );
    assert_eq!(
        read_setting(&mut vault, gate_keys::FEED_RETENTION_MS).value,
        Value::Int(7 * DAY_MS as i64)
    );
    assert_eq!(
        read_setting(&mut vault, gate_keys::AWAITED_SEND_WAIT_MS).value,
        Value::Int(600_000)
    );
    assert_eq!(
        read_setting(&mut vault, grant_keys::SHARE_LINK_LASTS_MS).value,
        Value::Int(7 * DAY_MS as i64)
    );

    // Machine keys: door_stop_wait_ms starts Absent; card_tool_wait_ms starts 4_000;
    // start_shown_chars starts 2_000. All three can be set at PlaceKind::Machine (including
    // raising knobs above their default!).
    let machine_id = vault.host().gate().machine();
    let machine_place = SettingPlace::Machine(machine_id);
    let door_stop = Name::new("machine.door_stop_wait_ms");
    let card_tool = Name::new("machine.card_tool_wait_ms");
    let start_shown = Name::new("machine.start_shown_chars");

    assert_eq!(
        read_setting(&mut vault, door_stop.clone()).value,
        Value::Absent
    );
    assert_eq!(
        read_setting(&mut vault, card_tool.clone()).value,
        Value::Int(4_000)
    );
    assert_eq!(
        read_setting(&mut vault, start_shown.clone()).value,
        Value::Int(2_000)
    );

    let set_stop = vault.set_signed_at(None, door_stop.clone(), machine_place, Value::Int(1_500));
    vault.done_or_confirmed(set_stop, &SET);
    assert_eq!(
        read_setting(&mut vault, door_stop.clone()).value,
        Value::Int(1_500)
    );
    let clear_stop = vault.owner_answer(
        CLEAR,
        &Slot {
            key: door_stop.clone(),
            place: machine_place,
        },
        home(),
    );
    vault.done_or_confirmed(clear_stop, &CLEAR);
    assert_eq!(read_setting(&mut vault, door_stop).value, Value::Absent);

    let raise_card =
        vault.set_signed_at(None, card_tool.clone(), machine_place, Value::Int(15_000));
    vault.done_or_confirmed(raise_card, &SET);
    assert_eq!(
        read_setting(&mut vault, card_tool).value,
        Value::Int(15_000)
    );

    let raise_start =
        vault.set_signed_at(None, start_shown.clone(), machine_place, Value::Int(10_000));
    vault.done_or_confirmed(raise_start, &SET);
    assert_eq!(
        read_setting(&mut vault, start_shown).value,
        Value::Int(10_000)
    );
}

/// 5. A machine's sampler asks its cards' tool within the `machine.card_tool_wait_ms` in force:
///    lowered under what a real tool takes, the look reads nothing of the card; raised past it,
///    that same tool is read; and 0 waits with no deadline.
#[test]
fn a_sampler_waits_for_a_real_card_tool_as_long_as_the_setting_in_force_says() {
    let mut vault = open_probe_vault();
    let machine = SettingPlace::Machine(vault.host().gate().machine());
    let attempt = Id::of(Purpose::new("test.limits.core_and_hosts"), &[b"attempt"]);
    let cgroups = cgroups_of(attempt, 7);
    for (set, wait, held) in [
        (50, Some(Duration::from_millis(50)), None),
        (20_000, Some(Duration::from_secs(20)), Some(4_000)),
        (0, None, Some(4_000)),
    ] {
        let key = Name::new("machine.card_tool_wait_ms");
        vault.put_setting_at(key, machine, Value::Int(set));
        let gate = vault.host().gate();
        assert_eq!(card_tool_wait_in_force(gate), wait);
        let slow = card_tool(Duration::from_millis(500), 7, 4_000);
        let mut sampler = Sampler::asking(cgroups.path(), slow, gate);
        assert!(while_none_opens(|| sampler.look(Moment(1), 0, &[attempt])));
        let read = sampler.take().first().and_then(|one| one.peaks.vram_mib);
        assert_eq!(
            read, held,
            "a tool that takes 500 ms, asked within {set} ms"
        );
    }
}

/// What a stop of a supplied door is answered within, whatever a caller left behind there.
const PROMPTLY: Duration = Duration::from_secs(2);

const DOOR_STOP_WAIT: &str = "machine.door_stop_wait_ms";

/// 6a. With no wait set, a caller that asked for a challenge and never told its call does not keep
///     a supplied door from stopping.
#[test]
fn a_supplied_door_stops_promptly_behind_an_abandoned_challenge() {
    let mut home = Home::supplied();
    assert_eq!(home.setting(DOOR_STOP_WAIT), "Absent");
    let call = json!({"call": door::fresh_name()});
    let asked = door::ask(&home.seats, "challenge", &call).unwrap();
    assert!(asked["result"]["challenge"].is_object(), "{asked}");

    let stopped = door::ask_waiting(&home.door, "stop", &json!({}), PROMPTLY)
        .expect("the stop is answered, and waits for no proof that never comes");
    assert_eq!(stopped["result"]["stopping"], true, "{stopped}");
    home.ended();
}

/// 6b. The same door still looks for the proof of a challenge that is in flight as it stops: the
///     call comes behind the stop on a connection of its own, and this program alone can check it.
#[test]
fn a_supplied_door_answers_a_proved_call_that_comes_behind_its_stop() {
    let mut home = Home::supplied();
    assert_eq!(home.setting(DOOR_STOP_WAIT), "Absent");
    let lead = home.seat("lead");
    home.member(&lead);
    let name = door::fresh_name();
    let names = std::slice::from_ref(&name);
    let proof = door::proofs_as(&home.seats, &lead.key(), names).unwrap();
    let call = json!({
        "verb": "setting.read", "args": DOOR_STOP_WAIT, "place": home.place,
        "call": name, "as": proof[0],
    });

    // The host unpublishes ws-door before draining supplied listeners and answers stop last.
    let published = door::ws_door_in(&home.machine.keys());
    assert!(published.is_file());
    let owners = home.door.clone();
    let stop = std::thread::spawn(move || door::ask_waiting(&owners, "stop", &json!({}), PROMPTLY));
    wait_within(PROMPTLY, "stop to remove ws-door", || {
        (!published.try_exists().unwrap()).then_some(())
    });
    let read = door::ask_waiting(&home.seats, "call", &call, PROMPTLY)
        .expect("the door that gave the challenge takes its call");
    assert_eq!(output(read)["value"], "Absent");
    let stopped = stop.join().unwrap().expect("the stop is answered");
    assert_eq!(stopped["result"]["stopping"], true, "{stopped}");
    home.ended();
}

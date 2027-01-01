//! Defaults and tighter limits through the Gate, the card sampler and a supplied door.
//! A scheduled import must still be judged as outside work, even on the Owner's machine.
use core_gate::core_body::part_a::setting::{
    CLEAR, READ, RowSlot, RowSlotValue, SET_AT_ROW, Slot, ValueInForce,
};
use core_gate::core_body::part_b::grant::{SHOW, Shown};
use core_gate::tables::keys as gate_keys;
use core_memory::KEY_HOLD_OUTSIDE_CLAIMS;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{
    EndChoice, GrantKind, Holder, HolderKind, Reach, keys as grant_keys, powers,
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
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version, armed_about,
};
use host_node::door;
use host_node::outside::peaks::{Sampler, card_tool_wait_in_force};
use proofs_host::cards::{card_tool, cgroups_of};
use proofs_host::program::{Home, output, wait_within};
use proofs_host::{Build, Vault, done, refused, while_none_opens};
use serde::{Deserialize, Serialize};
use serde_json::json;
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

#[derive(Clone, Serialize, Deserialize)]
struct Account {
    row: RowKey,
    topic: EntityId,
}

#[derive(Serialize, Deserialize)]
struct SyncWork {
    account: Account,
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

    let table = |name: Name| KindDecl::new(name.clone(), name, Shape::Table);
    d.kinds = vec![
        table(KIND_FILE),
        table(KIND_ACCOUNT),
        table(KIND_WORK),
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

    d.grant_asked.powers = [
        powers::READ,
        powers::WORK,
        VERB_STAGE,
        VERB_PING,
        VERB_SETUP,
        VERB_QUEUE_SYNC,
        VERB_SYNC,
    ]
    .into();
    d
}

fn answer(value: impl Serialize, batch: Batch) -> Answer {
    Answer {
        output: postcard::to_allocvec(&value).unwrap(),
        batch,
        ..Answer::default()
    }
}

struct ProbeBody(Declaration);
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
        let kind = |name: Name| self.0.kinds.iter().find(|k| k.name == name).unwrap();
        let author = |class| WriteContext {
            writer: Writer {
                id: cx.actor.id,
                class,
            },
            at: cx.at,
        };
        if *name == VERB_PING {
            return Ok(answer(true, Batch::new()));
        }
        if *name == VERB_SYNC {
            assert_eq!(cx.actor.kind, HolderKind::Pack);
            let work: SyncWork = view
                .get(&armed_about(input)?)
                .and_then(|row| row.read())
                .ok_or_else(bad)?;
            let wcx = author(WriterClass::Outside);
            let claim = |stake: Stake, suffix: &str| {
                let claim = NewClaim {
                    subject: work.account.topic,
                    predicate: Name::new("probe.imported_fact"),
                    value: format!("{}-{suffix}", work.label),
                    holds: Window::ALWAYS,
                    place: cx.place,
                    source: Source::Imported,
                    stake,
                    level: level::PRIVATE,
                    written_from: vec![work.account.row.clone()],
                    origin: format!("{}/{suffix}", work.label).into_bytes(),
                };
                core.memory()
                    .state_claim(view, kind(KIND_FACT), &wcx, claim)
            };
            let (ordinary, first) = claim(Stake::Ordinary, "ordinary")?;
            let (critical, second) = claim(Stake::Critical, "critical")?;
            return Ok(answer((ordinary, critical), first.and(second)));
        }

        let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
        if *name == VERB_STAGE {
            let (name, size): (String, usize) =
                postcard::from_bytes(&frame.args).map_err(|_| bad())?;
            let hash = core.stage_blob(&vec![0x5a; size])?;
            let key = RowKey::new(KIND_FILE, name.into_bytes());
            let draft = Draft::of(key.clone(), KIND_FILE, cx.place, &(hash, size as u64));
            return Ok(answer(hash, Batch::new().put(draft).use_blob(key, hash)));
        }
        if *name == VERB_SETUP {
            let label: String = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
            let wcx = author(WriterClass::Human);
            let row = RowKey::new(KIND_ACCOUNT, label.as_bytes().to_vec());
            let draft = Draft::of(row.clone(), KIND_ACCOUNT, cx.place, &label);
            let account =
                core.memory()
                    .put_table_row(view, kind(KIND_ACCOUNT), &wcx, draft, &[])?;
            let entity = NewEntity {
                origin: format!("topic/{label}").into_bytes(),
                place: cx.place,
                label,
                fields: Default::default(),
                level: level::PRIVATE,
                document: None,
                source: Source::UserStated,
                written_from: Vec::new(),
            };
            let (topic, batch) = core
                .memory()
                .put_entity(view, kind(KIND_TOPIC), &wcx, entity)?;
            return Ok(answer(Account { row, topic }, account.and(batch)));
        }
        if *name == VERB_QUEUE_SYNC {
            let work: SyncWork = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
            let key = RowKey::new(KIND_WORK, work.label.as_bytes().to_vec());
            let draft = Draft::of(key.clone(), KIND_WORK, cx.place, &work);
            return Ok(answer(&key, Batch::new().put(draft)).arming(VERB_SYNC, key, cx.at));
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

fn setting(v: &mut Vault, key: Name) -> Value {
    let seen: ValueInForce = v.owner(READ, &key, home());
    seen.value
}

#[test]
fn one_hundred_mib_staged_file_is_accepted_by_default_and_tighter_cap_refuses() {
    let mut v = open_probe_vault();
    let key = gate_keys::LARGE_BYTES_ONE_MAX;
    assert_eq!(setting(&mut v, key.clone()), Value::Absent);
    let big: BlobHash = v.owner(VERB_STAGE, &("big-100mib", 100 * 1024 * 1024usize), home());
    assert_ne!(big, BlobHash::of(&[]));

    v.put_setting(key.clone(), Value::Int(1_024));
    let over = refused(v.owner_answer(VERB_STAGE, &("over-cap", 2_048usize), home()));
    assert_eq!(over.word, Name::new("gate.large_bytes_over_bound"));
    assert!(over.why.contains(key.as_str()), "{over}");
    let small: BlobHash = v.owner(VERB_STAGE, &("within-cap", 512usize), home());
    assert_eq!(small, BlobHash::of(&[0x5a; 512]));
}

#[test]
fn agent_access_unused_for_184_days_works_by_default_and_tighter_settings_bind() {
    let mut v = open_probe_vault();
    let pause = grant_keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
    let expiry = grant_keys::DELEGATE_ENDS_AFTER_MS;
    for key in [pause.clone(), expiry.clone()] {
        assert_eq!(setting(&mut v, key), Value::Absent);
    }
    let reach = Reach::At(home());
    let agent = v.let_in_agent("helper-agent", None);
    v.give(
        Holder::person(agent.person),
        None,
        &[VERB_PING, powers::READ],
        reach.clone(),
    );
    let ping = |v: &mut Vault| v.call_as(&agent.key, VERB_PING, &(), home());
    let delegate = |v: &mut Vault, label: &str| {
        let holder = Holder::person(v.let_in(label, None).person);
        let kind = GrantKind::DelegateEnding {
            end: EndChoice::Default,
        };
        v.give_of_kind(holder.clone(), None, &[powers::READ], reach.clone(), kind);
        let shown: Shown = v.owner(SHOW, &(), home());
        let (grant, _) = shown
            .grants
            .iter()
            .find(|(g, _)| g.holder == holder)
            .unwrap();
        grant.kind.ends()
    };
    done(ping(&mut v), &VERB_PING);
    v.tick_after(184 * DAY_MS);
    done(ping(&mut v), &VERB_PING);
    assert_eq!(delegate(&mut v, "delegate-a"), None);

    v.put_setting(pause.clone(), Value::Int((10 * DAY_MS) as i64));
    v.tick_after(11 * DAY_MS);
    let paused = refused(ping(&mut v));
    assert_eq!(paused.word, Name::new("grant.paused"));
    assert!(paused.why.contains(pause.as_str()), "{paused}");

    v.put_setting(expiry, Value::Int((30 * DAY_MS) as i64));
    assert!(delegate(&mut v, "delegate-b").is_some());
}

#[test]
fn outside_imported_claim_composes_hold_outside_claims_and_import_settles() {
    use ApprovalState::{Approved, Proposed};
    let mut v = open_probe_vault();
    let hold = KEY_HOLD_OUTSIDE_CLAIMS;
    assert_eq!(setting(&mut v, hold.clone()), Value::Bool(false));
    let import = probe_decl()
        .keys
        .into_iter()
        .find(|k| k.name == KEY_IMPORT_SETTLES)
        .unwrap();
    assert!(is_import_settles_key(&import));
    assert_eq!(import.default, Value::Bool(false));
    let account: Account = v.owner(VERB_SETUP, &"acct-1", home());
    let sync = |v: &mut Vault, label: &str, ordinary: ApprovalState| {
        let work = SyncWork {
            account: account.clone(),
            label: label.into(),
        };
        let _: RowKey = v.owner(VERB_QUEUE_SYNC, &work, home());
        assert!(v.ticks(4).iter().any(|receipt| receipt.verb == VERB_SYNC));
        let claims: Vec<_> = v
            .rows_and_reopen()
            .into_iter()
            .filter(|(key, _)| key.table == TABLE_CLAIM)
            .filter_map(|(_, row)| row.read::<ClaimBody>())
            .filter(|c| c.subject == account.topic && c.value.starts_with(label))
            .map(|c| (c.value, c.approval))
            .collect();
        assert_eq!(claims.len(), 2, "{label}: {claims:?}");
        for (stake, want) in [("ordinary", ordinary), ("critical", Proposed)] {
            assert!(
                claims.contains(&(format!("{label}-{stake}"), want)),
                "{label}: {claims:?}"
            );
        }
    };
    sync(&mut v, "off-default", Approved);
    v.put_setting(hold.clone(), Value::Bool(true));
    assert_eq!(setting(&mut v, hold), Value::Bool(true));
    sync(&mut v, "on-unadmitted", Proposed);
    let at = RowSlot {
        key: KEY_IMPORT_SETTLES,
        kind: KIND_ACCOUNT,
        row: account.row.clone(),
        person: None,
    };
    let admit = RowSlotValue {
        at,
        value: Value::Bool(true),
    };
    let answer = v.owner_answer(SET_AT_ROW, &admit, home());
    v.done_or_confirmed(answer, &SET_AT_ROW);
    sync(&mut v, "on-admitted", Approved);
}

#[test]
fn core_and_machine_defaults_match_the_list_and_stays_remain_untouched() {
    use Value::{Absent, Bool, Int};
    let mut v = open_probe_vault();
    let core = core_gate::tables::core_decl().unwrap();
    let rung = core
        .keys
        .iter()
        .find(|k| k.name.as_str() == "checkin.agent_rung_wait_ms")
        .unwrap();
    assert_eq!(
        (&rung.default, rung.absent),
        (&Int(600_000), Some(AbsentEnd::Loosest))
    );
    let day = DAY_MS as i64;
    for (key, want) in [
        (Name::new("checkin.sure_at_permille"), Int(950)),
        (Name::new("checkin.opening_reask_ms"), Int(day)),
        (
            Name::new("store.refuse_a_second_open_while_a_writer_holds_the_folder"),
            Bool(false),
        ),
        (
            Name::new("store.refuse_a_change_whose_expectations_no_longer_hold"),
            Bool(true),
        ),
        (
            Name::new("store.refuse_a_marker_cleared_with_a_token_used_before"),
            Bool(true),
        ),
        (gate_keys::FEED_RETENTION_MS, Int(7 * day)),
        (gate_keys::AWAITED_SEND_WAIT_MS, Int(600_000)),
        (grant_keys::SHARE_LINK_LASTS_MS, Int(7 * day)),
    ] {
        assert_eq!(setting(&mut v, key.clone()), want, "{key}");
    }

    let place = SettingPlace::Machine(v.host().gate().machine());
    for (name, default, raised) in [
        (DOOR_STOP_WAIT, Absent, 1500),
        ("machine.card_tool_wait_ms", Int(4000), 15_000),
        ("machine.start_shown_chars", Int(2000), 10_000),
    ] {
        let key = Name::new(name);
        assert_eq!(setting(&mut v, key.clone()), default, "{key}");
        v.put_setting_at(key.clone(), place, Int(raised));
        assert_eq!(setting(&mut v, key), Int(raised), "{name}");
    }
    let key = Name::new(DOOR_STOP_WAIT);
    let clear = v.owner_answer(
        CLEAR,
        &Slot {
            key: key.clone(),
            place,
        },
        home(),
    );
    v.done_or_confirmed(clear, &CLEAR);
    assert_eq!(setting(&mut v, key), Absent);
}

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

const PROMPTLY: Duration = Duration::from_secs(2);

const DOOR_STOP_WAIT: &str = "machine.door_stop_wait_ms";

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

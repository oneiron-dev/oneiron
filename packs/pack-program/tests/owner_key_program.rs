//! Owner-key opening contract for `program.hand_in` (`program.owner_open.hand_in`) and
//! `program.land` (`program.owner_open.land`), with factual host-user provenance on every
//! `ProcessRequest`.

use core_gate::commit::read_receipt;
use core_gate::core_body::part_a::setting::SlotValue;
use core_gate::core_body::part_b::{grant, machine};
use core_gate::{CallAnswer, Receipt, ReceiptEnd};
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantId, GrantKind, GrantState, Holder, Reach};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{
    owner_open_key, owner_open_setting_basis, pack_holder, powers, roles,
};
use core_pack_api::decls::setting::{
    CompareRule, PlaceKind, SetBy, SettingPlace, Value, ValueType,
};
use core_pack_api::rows::scope::{Axis, Place};
use core_vault::log::log_place;
use pack_program::forms::{
    HandInArgs, HandInReply, LandArgs, LandState, LandingSeen, ProcessAnswer, ProcessRequest,
    RunArgs, Tree,
};
use pack_program::{HOST, LAND_SCRIPT, PATH, body, declaration, verbs, words};
use pack_tasks::forms::{Brief, CreateArgs, Created, FinishArgs, Moved, TaskRef};
use pack_tasks::verbs as tasks;
use proofs_host::{
    Answer, Build, LetIn, Route, Seen, Service, Vault, calling_pack, decode, done, refused,
    setting_key_power,
};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const SET: Name = Name::new("setting.set");
const TEST_PURPOSE: Purpose = Purpose::new("program.owner_key_program_test");
const REQ_CMD: &str = "check-required";
const REQ_EXPECT: &str = "ok-required";

fn id(label: &[u8]) -> Id {
    Id::of(TEST_PURPOSE, &[label])
}

fn hand_in_key() -> Name {
    owner_open_key(verbs::HAND_IN.as_str()).expect("program.hand_in has an owner_open key")
}

fn land_key() -> Name {
    owner_open_key(verbs::LAND.as_str()).expect("program.land has an owner_open key")
}

#[derive(Default)]
struct PortState {
    requests: Vec<ProcessRequest>,
    heads: BTreeMap<String, String>,
    land_seq: usize,
}

fn start_process_service() -> (Service, Arc<Mutex<PortState>>) {
    let state = Arc::new(Mutex::new(PortState::default()));
    let shared = Arc::clone(&state);
    let service = Service::start(vec![Route::new("POST", PATH, move |seen: &Seen| {
        let req: ProcessRequest = serde_json::from_slice(&seen.body).expect("ProcessRequest JSON");
        let mut guard = shared.lock().expect("port state lock");
        guard.requests.push(req.clone());
        let reply = if req.command == LAND_SCRIPT {
            guard.land_seq += 1;
            let seq = guard.land_seq;
            ProcessAnswer {
                exit: Some(0),
                millis: 1,
                out: vec![format!(
                    "LAND landed merged-{seq} | ran before the push: 0 hits"
                )],
                err: Vec::new(),
                tree: None,
                fence: None,
                refused: None,
                admitted: None,
            }
        } else {
            let commit = guard
                .heads
                .get(&req.worktree)
                .cloned()
                .unwrap_or_else(|| "deadbeef".to_string());
            let out_line = req
                .env
                .iter()
                .find(|(k, _)| k == "PRINT_LINE")
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| REQ_EXPECT.to_string());
            ProcessAnswer {
                exit: Some(0),
                millis: 1,
                out: vec![out_line],
                err: Vec::new(),
                tree: Some(Tree {
                    commit,
                    changed: false,
                }),
                fence: (!req.owners).then(|| "host.fence.linux_landlock_run".to_string()),
                refused: None,
                admitted: None,
            }
        };
        Answer::new(200, serde_json::to_vec(&reply).expect("ProcessAnswer JSON"))
    })]);
    (service, state)
}

fn open_vault(called_verb: Name, service: &Service) -> Vault {
    let program = declaration();
    let tasks_decl = pack_tasks::declaration();
    let (caller_decl, caller_body) = calling_pack::calling(called_verb.clone());
    let build = Build::default()
        .with_pack(tasks_decl.clone(), pack_tasks::body())
        .with_pack(program.clone(), body())
        .with_pack(caller_decl.clone(), caller_body)
        .reaching(HOST, service);
    let mut v = Vault::open(build);
    v.install(&tasks_decl);
    v.install(&program);
    v.install(&caller_decl);
    v.never_ask_for_reversible_work();
    v.give(
        pack_holder(&calling_pack::PACK),
        None,
        &[powers::READ, tasks::GET, called_verb],
        Reach::Vault,
    );
    v
}

fn owner_root_grant(v: &mut Vault) -> GrantId {
    let owner = Holder::person(v.owner_person());
    let shown: grant::Shown = v.owner(grant::SHOW, &(), log_place());
    shown
        .grants
        .into_iter()
        .find(|(g, state)| {
            g.holder == owner && g.role == Some(roles::OWNER) && *state == GrantState::Standing
        })
        .expect("owner standing grant")
        .0
        .id
}

fn give(v: &mut Vault, who: LetIn, role: Option<Name>, granted: &[Name]) -> GrantId {
    let args = Give::new(
        Holder::person(who.person),
        role,
        granted.iter().cloned().collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, receipt) = done(
        v.owner_answer(grant::GIVE, &args, log_place()),
        &grant::GIVE,
    );
    GrantId::of(&[&receipt.acts[0].0.to_stored()])
}

fn take_back(v: &mut Vault, grant_id: GrantId) {
    let ans = v.owner_answer(grant::TAKE_BACK, &TakeBack { grant: grant_id }, log_place());
    v.done_or_confirmed(ans, &grant::TAKE_BACK);
}

fn set_vault_bool(v: &mut Vault, key: Name, value: bool) {
    let ans = v.owner_answer(
        SET,
        &SlotValue {
            key,
            place: SettingPlace::Vault,
            value: Value::Bool(value),
        },
        log_place(),
    );
    v.done_or_confirmed(ans, &SET);
}

fn ordinary_program_powers(v: &mut Vault, who: LetIn) -> Id {
    give(
        v,
        who,
        Some(roles::MEMBER),
        &[
            powers::READ,
            tasks::GET,
            tasks::TAKE,
            verbs::RUN,
            verbs::READ,
            verbs::RECEIPTS,
            verbs::HAND_IN,
            verbs::LAND,
            verbs::LANDING,
            calling_pack::CALL,
        ],
    )
    .0
}

fn register_agent(v: &mut Vault, label: &str) -> LetIn {
    let agent = v.let_in_agent(label, None);
    let here = v.host().gate().machine();
    let named = v.owner_answer(
        machine::NAME_AGENT,
        &(agent.person, here, None::<Id>),
        log_place(),
    );
    v.done_or_confirmed(named, &machine::NAME_AGENT);
    agent
}

fn verify_stored_receipt(
    v: &mut Vault,
    receipt: &Receipt,
    expected_actor: Holder,
    expected_verb: Name,
    expected_under: &[Id],
) {
    v.close();
    let snapshot = v.machine.closed_store().snapshot();
    let stored = read_receipt(&snapshot, &receipt.id).expect("stored receipt");
    v.reopen();
    assert_eq!(stored.call, receipt.call);
    assert_eq!(stored.actor, expected_actor);
    assert_eq!(stored.for_whom, expected_actor);
    assert_eq!(stored.verb, expected_verb);
    let expected_end = if expected_verb == verbs::LAND {
        ReceiptEnd::IntentWritten
    } else {
        ReceiptEnd::Applied
    };
    assert_eq!(stored.end, expected_end);
    assert_eq!(stored.under, expected_under);
}

fn drain_ticks(v: &mut Vault) {
    let (_, refusals) = v.ticks_and_refusals(8);
    assert!(
        refusals.is_empty(),
        "unexpected tick refusals: {refusals:?}"
    );
}

fn create_task(v: &mut Vault, place: Place, line: &str, done_means: Vec<String>) -> Id {
    let mut args = CreateArgs::line(line);
    args.open_to_take = Some(true);
    args.brief = Brief {
        done_means,
        ..Brief::default()
    };
    let created: Created = v.owner(tasks::CREATE, &args, place);
    created.task
}

fn take_task(v: &mut Vault, who: LetIn, place: Place, task: Id) -> Id {
    let (bytes, _) = done(
        v.call_signed(&who.key, tasks::TAKE, &TaskRef { task }, place),
        &tasks::TAKE,
    );
    let moved: Moved = decode(&bytes);
    moved.attempt.expect("taken task has open attempt")
}

fn hand_in_args(work: String, head: &str) -> HandInArgs {
    HandInArgs {
        work,
        repo: format!("/repo/{head}"),
        branch: format!("row/{head}"),
        head: head.to_string(),
        route: None,
    }
}

fn run_args(work: String, worktree: &str, command: &str, expect: &str) -> RunArgs {
    RunArgs {
        work,
        worktree: worktree.to_string(),
        command: command.to_string(),
        expect: expect.to_string(),
        env: vec![("PRINT_LINE".to_string(), expect.to_string())],
    }
}

fn land_args(work: String) -> LandArgs {
    LandArgs {
        work,
        target: "main".to_string(),
        remote: "origin".to_string(),
        private: String::new(),
    }
}

fn call_nested(
    v: &mut Vault,
    who: Option<LetIn>,
    args: &impl serde::Serialize,
    place: Place,
) -> calling_pack::Called {
    let answer = match who {
        Some(person) => v.call_as(&person.key, calling_pack::CALL, args, place),
        None => v.owner_answer(calling_pack::CALL, args, place),
    };
    let (bytes, _) = done(answer, &calling_pack::CALL);
    decode(&bytes)
}

fn assert_declaration() {
    let decl = declaration();
    let expected_hand_in = Name::new("program.owner_open.hand_in");
    let expected_land = Name::new("program.owner_open.land");
    assert_eq!(hand_in_key(), expected_hand_in);
    assert_eq!(land_key(), expected_land);

    let owner_open_keys: Vec<_> = decl
        .keys
        .iter()
        .filter(|k| k.name.as_str().starts_with("program.owner_open."))
        .collect();
    assert_eq!(owner_open_keys.len(), 2);

    for expected in [&expected_hand_in, &expected_land] {
        let matches: Vec<_> = decl.keys.iter().filter(|k| &k.name == expected).collect();
        assert_eq!(matches.len(), 1, "expected key {expected} declared once");
        let kd = matches[0];
        assert_eq!(kd.value_type, ValueType::Bool);
        assert_eq!(kd.default, Value::Bool(false));
        assert_eq!(kd.strictest, Value::Bool(false));
        assert_eq!(kd.rule, CompareRule::FalseIsStricter);
        assert_eq!(kd.set_by, SetBy::Risky);
        assert_eq!(kd.places, vec![PlaceKind::Vault]);

        let power = setting_key_power(expected).expect("setting key power");
        assert!(
            !decl.grant_asked.powers.contains(&power),
            "pack grant_asked must not request {power}"
        );
        for preset in &decl.words.role_presets {
            assert!(
                !preset.powers.contains(&power),
                "role preset {:?} must not include {power}",
                preset.role
            );
        }
    }
}

fn check_hand_in_contract() {
    let place = Place::whole_world(id(b"world-hand-in"));
    let inner = Place {
        facet: Axis::One(id(b"facet-hand-in")),
        ..place
    };
    let (service, port) = start_process_service();
    let mut v = open_vault(verbs::HAND_IN, &service);
    let owner_id = v.owner_person();
    let owner_root = owner_root_grant(&mut v);

    let builder = v.let_in("Builder", Some(place));
    let _builder_ord = ordinary_program_powers(&mut v, builder);
    let coord = v.let_in("Coordinator", None);
    let coord_ord = ordinary_program_powers(&mut v, coord);

    let held_task = create_task(&mut v, place, "Held task", Vec::new());
    let held_attempt = take_task(&mut v, builder, place, held_task);
    let unheld_task = create_task(&mut v, place, "Unheld task", Vec::new());
    let closed_task = create_task(&mut v, place, "Closed task", Vec::new());
    let closed_attempt = take_task(&mut v, builder, place, closed_task);
    let _: Moved = decode(
        &done(
            v.call_signed(
                &builder.key,
                tasks::FINISH,
                &FinishArgs {
                    task: closed_task,
                    attempt: Some(closed_attempt),
                    result: "settled".to_string(),
                    behind: None,
                    judged: None,
                },
                place,
            ),
            &tasks::FINISH,
        )
        .0,
    );

    // 1. Direct Owner hand-in for another claimant: attempt == None, actual handed_in_by, no opening slot.
    let (owner_bytes, owner_rcpt) = done(
        v.owner_answer(
            verbs::HAND_IN,
            &hand_in_args(held_task.to_hex(), "head-owner"),
            place,
        ),
        &verbs::HAND_IN,
    );
    let owner_reply: HandInReply = decode(&owner_bytes);
    assert_eq!(owner_reply.attempt, None);
    assert_eq!(owner_reply.handed_in_by, owner_id.into());
    let owner_proof = owner_reply.proof.expect("proof for open held task");
    assert_eq!(owner_proof.holder, builder.person.into());
    assert_eq!(owner_proof.attempt, held_attempt);
    verify_stored_receipt(
        &mut v,
        &owner_rcpt,
        Holder::person(owner_id),
        verbs::HAND_IN,
        &[owner_root.0],
    );

    // 2. Closed non-Owner P with ordinary power: refused on held, unheld, and closed tasks,
    //    leaving the standing submission unchanged and making no port call.
    let before_ports = port.lock().unwrap().requests.len();
    for (task, head) in [
        (held_task, "head-closed-held"),
        (unheld_task, "head-closed-unheld"),
        (closed_task, "head-closed-done"),
    ] {
        let ans = v.call_as(
            &coord.key,
            verbs::HAND_IN,
            &hand_in_args(task.to_hex(), head),
            place,
        );
        assert_eq!(refused(ans).word, words::NOT_THE_HOLDER);
    }
    let after_closed: LandingSeen = v.owner(verbs::LANDING, &held_task.to_hex(), place);
    assert_eq!(after_closed.head, "head-owner");
    assert_eq!(port.lock().unwrap().requests.len(), before_ports);

    // Closed non-holder without read reach to `tasks.task` on an existing task slot -> NOT_THE_HOLDER.
    let limited = v.let_in("Limited", None);
    let limited_ord = give(&mut v, limited, None, &[verbs::HAND_IN, tasks::GET]).0;
    let limited_closed = v.call_as(
        &limited.key,
        verbs::HAND_IN,
        &hand_in_args(held_task.to_hex(), "head-limited-closed"),
        place,
    );
    assert_eq!(refused(limited_closed).word, words::NOT_THE_HOLDER);

    // 4. Wrong giver: distinct live non-Owner offering setting.key.program.owner_open.hand_in stays closed.
    let hand_in_power = setting_key_power(&hand_in_key()).expect("hand_in key power");
    let wrong_giver = v.let_in("Planner", None);
    give(
        &mut v,
        wrong_giver,
        Some(roles::MEMBER),
        &[powers::GIVE, hand_in_power.clone()],
    );
    let subgrant = Give::new(
        Holder::person(coord.person),
        None,
        [hand_in_power.clone()].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    done(
        v.call_signed(&wrong_giver.key, grant::GIVE, &subgrant, log_place()),
        &grant::GIVE,
    );
    let wrong_ans = v.call_as(
        &coord.key,
        verbs::HAND_IN,
        &hand_in_args(held_task.to_hex(), "head-wrong-giver"),
        place,
    );
    assert_eq!(refused(wrong_ans).word, words::NOT_THE_HOLDER);

    // 7a. Sibling key separation: program.owner_open.land (both Grant and Setting) does NOT open program.hand_in.
    let land_power = setting_key_power(&land_key()).expect("land key power");
    let sibling_grant = give(&mut v, coord, None, &[land_power]);
    set_vault_bool(&mut v, land_key(), true);
    let sibling_ans = v.call_as(
        &coord.key,
        verbs::HAND_IN,
        &hand_in_args(held_task.to_hex(), "head-sibling"),
        place,
    );
    assert_eq!(refused(sibling_ans).word, words::NOT_THE_HOLDER);
    set_vault_bool(&mut v, land_key(), false);
    take_back(&mut v, sibling_grant);

    // 3. Direct Owner Grant G naming setting.key.program.owner_open.hand_in opens program.hand_in.
    let g_coord = give(&mut v, coord, None, &[hand_in_power.clone()]);

    // 7b. Nested call isolation: calling_pack carrying Owner or opened P stays closed.
    let nested_owner = call_nested(
        &mut v,
        None,
        &hand_in_args(held_task.to_hex(), "head-nested-owner"),
        place,
    );
    assert_eq!(
        nested_owner.refused.as_deref(),
        Some(words::NOT_THE_HOLDER.as_str())
    );
    let nested_coord = call_nested(
        &mut v,
        Some(coord),
        &hand_in_args(held_task.to_hex(), "head-nested-coord"),
        place,
    );
    assert_eq!(
        nested_coord.refused.as_deref(),
        Some(words::NOT_THE_HOLDER.as_str())
    );

    // Direct call by P under G succeeds for held task (another claimant) and unheld task.
    let (grant_bytes, grant_rcpt) = done(
        v.call_as(
            &coord.key,
            verbs::HAND_IN,
            &hand_in_args(held_task.to_hex(), "head-grant-held"),
            place,
        ),
        &verbs::HAND_IN,
    );
    let grant_reply: HandInReply = decode(&grant_bytes);
    assert_eq!(grant_reply.attempt, None);
    assert_eq!(grant_reply.handed_in_by, coord.person.into());
    assert_eq!(grant_reply.proof.expect("proof kept").attempt, held_attempt);
    verify_stored_receipt(
        &mut v,
        &grant_rcpt,
        Holder::person(coord.person),
        verbs::HAND_IN,
        &[coord_ord, g_coord.0],
    );

    let (unheld_bytes, unheld_rcpt) = done(
        v.call_as(
            &coord.key,
            verbs::HAND_IN,
            &hand_in_args(unheld_task.to_hex(), "head-grant-unheld"),
            place,
        ),
        &verbs::HAND_IN,
    );
    let unheld_reply: HandInReply = decode(&unheld_bytes);
    assert_eq!(unheld_reply.attempt, None);
    assert_eq!(unheld_reply.handed_in_by, coord.person.into());
    assert!(unheld_reply.proof.is_none());
    verify_stored_receipt(
        &mut v,
        &unheld_rcpt,
        Holder::person(coord.person),
        verbs::HAND_IN,
        &[coord_ord, g_coord.0],
    );

    // Existing task slot opened for limited non-holder without read reach to `tasks.task`.
    let g_limited = give(&mut v, limited, None, &[hand_in_power.clone()]);
    let (lim_bytes, lim_rcpt) = done(
        v.call_as(
            &limited.key,
            verbs::HAND_IN,
            &hand_in_args(held_task.to_hex(), "head-limited-open"),
            place,
        ),
        &verbs::HAND_IN,
    );
    let lim_reply: HandInReply = decode(&lim_bytes);
    assert_eq!(lim_reply.attempt, None);
    assert_eq!(lim_reply.handed_in_by, limited.person.into());
    verify_stored_receipt(
        &mut v,
        &lim_rcpt,
        Holder::person(limited.person),
        verbs::HAND_IN,
        &[limited_ord, g_limited.0],
    );
    take_back(&mut v, g_limited);

    // Exact-place / check_slot boundary still enforced while G stands.
    let inner_task = create_task(&mut v, inner, "Inner task", Vec::new());
    let wrong_place = v.call_as(
        &coord.key,
        verbs::HAND_IN,
        &hand_in_args(inner_task.to_hex(), "head-wrong-place"),
        place,
    );
    assert_eq!(refused(wrong_place).word, words::CLAIM_UNREAD);

    // 7d. Task holder handing in its own held task still carries real attempt: Some(attempt)
    //     and does NOT spend or append the opening Grant.
    let own_task = create_task(&mut v, place, "Coord own task", Vec::new());
    let own_attempt = take_task(&mut v, coord, place, own_task);
    let (own_bytes, own_rcpt) = done(
        v.call_as(
            &coord.key,
            verbs::HAND_IN,
            &hand_in_args(own_task.to_hex(), "head-own-grant"),
            place,
        ),
        &verbs::HAND_IN,
    );
    let own_reply: HandInReply = decode(&own_bytes);
    assert_eq!(own_reply.attempt, Some(own_attempt));
    assert_eq!(own_reply.handed_in_by, coord.person.into());
    verify_stored_receipt(
        &mut v,
        &own_rcpt,
        Holder::person(coord.person),
        verbs::HAND_IN,
        &[coord_ord],
    );

    // 5. Take-back: Owner revokes G once -> fresh non-holder call closes, ordinary holder call stands,
    //    and prior committed receipt still attributes P and G.
    take_back(&mut v, g_coord);
    let after_revoke = v.call_as(
        &coord.key,
        verbs::HAND_IN,
        &hand_in_args(held_task.to_hex(), "head-after-revoke"),
        place,
    );
    assert_eq!(refused(after_revoke).word, words::NOT_THE_HOLDER);
    let (still_holder_bytes, still_holder_rcpt) = done(
        v.call_as(
            &coord.key,
            verbs::HAND_IN,
            &hand_in_args(own_task.to_hex(), "head-own-after-revoke"),
            place,
        ),
        &verbs::HAND_IN,
    );
    assert_eq!(
        decode::<HandInReply>(&still_holder_bytes).attempt,
        Some(own_attempt)
    );
    verify_stored_receipt(
        &mut v,
        &still_holder_rcpt,
        Holder::person(coord.person),
        verbs::HAND_IN,
        &[coord_ord],
    );
    verify_stored_receipt(
        &mut v,
        &grant_rcpt,
        Holder::person(coord.person),
        verbs::HAND_IN,
        &[coord_ord, g_coord.0],
    );

    // 6. Setting K = true / false (Change One): opens with Setting basis; real holder keeps real attempt;
    //    program.run stays fenced/non-owner; setting K = false closes it again.
    set_vault_bool(&mut v, hand_in_key(), true);
    let (set_bytes, set_rcpt) = done(
        v.call_as(
            &coord.key,
            verbs::HAND_IN,
            &hand_in_args(held_task.to_hex(), "head-setting-open"),
            place,
        ),
        &verbs::HAND_IN,
    );
    let set_reply: HandInReply = decode(&set_bytes);
    assert_eq!(set_reply.attempt, None);
    assert_eq!(set_reply.handed_in_by, coord.person.into());
    verify_stored_receipt(
        &mut v,
        &set_rcpt,
        Holder::person(coord.person),
        verbs::HAND_IN,
        &[coord_ord, owner_open_setting_basis(&hand_in_key())],
    );

    let (own_set_bytes, own_set_rcpt) = done(
        v.call_as(
            &coord.key,
            verbs::HAND_IN,
            &hand_in_args(own_task.to_hex(), "head-own-setting"),
            place,
        ),
        &verbs::HAND_IN,
    );
    assert_eq!(
        decode::<HandInReply>(&own_set_bytes).attempt,
        Some(own_attempt)
    );
    verify_stored_receipt(
        &mut v,
        &own_set_rcpt,
        Holder::person(coord.person),
        verbs::HAND_IN,
        &[coord_ord],
    );

    // program.run stays fenced & non-owner even while program.owner_open.hand_in = true.
    port.lock()
        .unwrap()
        .heads
        .insert("/wt/run-check".to_string(), "head-run-check".to_string());
    let _ = done(
        v.call_as(
            &coord.key,
            verbs::RUN,
            &run_args(
                "run-check".to_string(),
                "/wt/run-check",
                REQ_CMD,
                REQ_EXPECT,
            ),
            place,
        ),
        &verbs::RUN,
    );
    drain_ticks(&mut v);
    {
        let reqs = &port.lock().unwrap().requests;
        let run_req = reqs.last().expect("captured program.run request");
        assert!(!run_req.owners);
        assert!(run_req.fenced);
        assert_eq!(run_req.actor, coord.person.0.to_hex());
    }

    set_vault_bool(&mut v, hand_in_key(), false);
    let reclosed = v.call_as(
        &coord.key,
        verbs::HAND_IN,
        &hand_in_args(held_task.to_hex(), "head-reclosed"),
        place,
    );
    assert_eq!(refused(reclosed).word, words::NOT_THE_HOLDER);

    // 7c. Eligible direct agent under its own direct Owner Grant succeeds; closed without it.
    let agent = register_agent(&mut v, "Helper");
    let agent_ord = ordinary_program_powers(&mut v, agent);
    let agent_closed = v.call_as(
        &agent.key,
        verbs::HAND_IN,
        &hand_in_args(held_task.to_hex(), "head-agent-closed"),
        place,
    );
    assert_eq!(refused(agent_closed).word, words::NOT_THE_HOLDER);

    let g_agent = give(&mut v, agent, None, &[hand_in_power]);
    let agent_ans = v.call_as(
        &agent.key,
        verbs::HAND_IN,
        &hand_in_args(held_task.to_hex(), "head-agent-open"),
        place,
    );
    let (agent_bytes, agent_rcpt) = match agent_ans {
        CallAnswer::Done { output, receipt } => (output, receipt),
        CallAnswer::Held { held, receipt } => {
            v.answer_the_ask_of(held);
            let done_rcpt = v
                .ticks(8)
                .into_iter()
                .find(|r| r.call == receipt.call && r.end == ReceiptEnd::Applied)
                .expect("held agent hand_in resumed");
            let landed: LandingSeen = v.owner(verbs::LANDING, &held_task.to_hex(), place);
            (postcard::to_allocvec(&landed).unwrap(), done_rcpt)
        }
        other => panic!("expected agent hand_in done, got {other:?}"),
    };
    let agent_reply: HandInReply = decode(&agent_bytes);
    assert_eq!(agent_reply.attempt, None);
    assert_eq!(agent_reply.handed_in_by, agent.person.into());
    verify_stored_receipt(
        &mut v,
        &agent_rcpt,
        Holder::person(agent.person),
        verbs::HAND_IN,
        &[agent_ord, g_agent.0],
    );
    assert_eq!(
        v.owner::<_, LandingSeen>(verbs::LANDING, &held_task.to_hex(), place)
            .state,
        LandState::HandedIn
    );
}

fn prepare_work_with_run(
    v: &mut Vault,
    port: &Arc<Mutex<PortState>>,
    place: Place,
    label: &str,
    head: &str,
    run_cmd: &str,
    run_expect: &str,
    required: Vec<String>,
    runner: Option<LetIn>,
) -> String {
    let task = create_task(v, place, label, required);
    let work = task.to_hex();
    let wt = format!("/wt/{label}");
    port.lock()
        .unwrap()
        .heads
        .insert(wt.clone(), head.to_string());
    let _ = done(
        v.owner_answer(verbs::HAND_IN, &hand_in_args(work.clone(), head), place),
        &verbs::HAND_IN,
    );
    let run_ans = match runner {
        Some(person) => v.call_as(
            &person.key,
            verbs::RUN,
            &run_args(work.clone(), &wt, run_cmd, run_expect),
            place,
        ),
        None => v.owner_answer(
            verbs::RUN,
            &run_args(work.clone(), &wt, run_cmd, run_expect),
            place,
        ),
    };
    let _ = done(run_ans, &verbs::RUN);
    drain_ticks(v);
    work
}

fn check_land_contract() {
    let place = Place::whole_world(id(b"world-land"));
    let (service, port) = start_process_service();
    let mut v = open_vault(verbs::LAND, &service);
    let owner_id = v.owner_person();
    let owner_root = owner_root_grant(&mut v);
    let required = vec![REQ_CMD.to_string(), REQ_EXPECT.to_string()];

    let coord = v.let_in("Coordinator", None);
    let coord_ord = ordinary_program_powers(&mut v, coord);

    // 1. Direct Owner lands an unfenced matching passed receipt: ProcessRequest.owners == true,
    //    stored receipt carries [owner_root] only.
    let w_owner = prepare_work_with_run(
        &mut v,
        &port,
        place,
        "owner-land",
        "aaaa0001",
        REQ_CMD,
        REQ_EXPECT,
        required.clone(),
        None,
    );
    let (owner_land_bytes, owner_land_rcpt) = done(
        v.owner_answer(verbs::LAND, &land_args(w_owner.clone()), place),
        &verbs::LAND,
    );
    assert_eq!(
        decode::<LandingSeen>(&owner_land_bytes).state,
        LandState::Landing
    );
    drain_ticks(&mut v);
    let owner_landed: LandingSeen = v.owner(verbs::LANDING, &w_owner, place);
    assert_eq!(owner_landed.state, LandState::Landed);
    verify_stored_receipt(
        &mut v,
        &owner_land_rcpt,
        Holder::person(owner_id),
        verbs::LAND,
        &[owner_root.0],
    );
    {
        let reqs = &port.lock().unwrap().requests;
        let land_req = reqs
            .iter()
            .rev()
            .find(|r| r.command == LAND_SCRIPT)
            .expect("owner land ProcessRequest");
        assert!(land_req.owners);
        assert_eq!(land_req.actor, owner_id.0.to_hex());
    }

    // 2. Closed non-Owner P with ordinary power on unfenced-only receipt -> RUN_NOT_FENCED,
    //    no landing submission, no port call.
    let w_unfenced = prepare_work_with_run(
        &mut v,
        &port,
        place,
        "grant-land",
        "aaaa0002",
        REQ_CMD,
        REQ_EXPECT,
        required.clone(),
        None,
    );
    let ports_before = port.lock().unwrap().requests.len();
    let closed_land = v.call_as(
        &coord.key,
        verbs::LAND,
        &land_args(w_unfenced.clone()),
        place,
    );
    assert_eq!(refused(closed_land).word, words::RUN_NOT_FENCED);
    assert_eq!(port.lock().unwrap().requests.len(), ports_before);
    assert_eq!(
        v.owner::<_, LandingSeen>(verbs::LANDING, &w_unfenced, place)
            .state,
        LandState::HandedIn
    );

    // 4. Wrong giver offering setting.key.program.owner_open.land stays closed.
    let land_power = setting_key_power(&land_key()).expect("land key power");
    let wrong_giver = v.let_in("Planner", None);
    give(
        &mut v,
        wrong_giver,
        Some(roles::MEMBER),
        &[powers::GIVE, land_power.clone()],
    );
    let subgrant = Give::new(
        Holder::person(coord.person),
        None,
        [land_power.clone()].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    done(
        v.call_signed(&wrong_giver.key, grant::GIVE, &subgrant, log_place()),
        &grant::GIVE,
    );
    let wrong_land = v.call_as(
        &coord.key,
        verbs::LAND,
        &land_args(w_unfenced.clone()),
        place,
    );
    assert_eq!(refused(wrong_land).word, words::RUN_NOT_FENCED);
    assert_eq!(port.lock().unwrap().requests.len(), ports_before);

    // 7a. Sibling key separation: program.owner_open.hand_in (Grant + Setting) does NOT open program.land.
    let hand_in_power = setting_key_power(&hand_in_key()).expect("hand_in key power");
    let sib_grant = give(&mut v, coord, None, &[hand_in_power]);
    set_vault_bool(&mut v, hand_in_key(), true);
    let sib_land = v.call_as(
        &coord.key,
        verbs::LAND,
        &land_args(w_unfenced.clone()),
        place,
    );
    assert_eq!(refused(sib_land).word, words::RUN_NOT_FENCED);
    assert_eq!(port.lock().unwrap().requests.len(), ports_before);
    set_vault_bool(&mut v, hand_in_key(), false);
    take_back(&mut v, sib_grant);

    // 3. Named Grant G naming setting.key.program.owner_open.land opens unfenced receipt landing.
    let g_land = give(&mut v, coord, None, &[land_power.clone()]);

    // 7b. Nested call isolation: nested call carrying Owner or opened P stays closed, no port call.
    let nested_owner = call_nested(&mut v, None, &land_args(w_unfenced.clone()), place);
    assert_eq!(
        nested_owner.refused.as_deref(),
        Some(words::RUN_NOT_FENCED.as_str())
    );
    let nested_coord = call_nested(&mut v, Some(coord), &land_args(w_unfenced.clone()), place);
    assert_eq!(
        nested_coord.refused.as_deref(),
        Some(words::RUN_NOT_FENCED.as_str())
    );
    assert_eq!(port.lock().unwrap().requests.len(), ports_before);

    // Ordinary fenced passing receipt landed while G stands: ordinary authority only ([coord_ord]),
    // opening G NOT appended, ProcessRequest.owners == false.
    let w_fenced = prepare_work_with_run(
        &mut v,
        &port,
        place,
        "fenced-ordinary",
        "aaaa0003",
        REQ_CMD,
        REQ_EXPECT,
        required.clone(),
        Some(coord),
    );
    let (_, fenced_rcpt) = done(
        v.call_as(&coord.key, verbs::LAND, &land_args(w_fenced.clone()), place),
        &verbs::LAND,
    );
    drain_ticks(&mut v);
    assert_eq!(
        v.owner::<_, LandingSeen>(verbs::LANDING, &w_fenced, place)
            .state,
        LandState::Landed
    );
    verify_stored_receipt(
        &mut v,
        &fenced_rcpt,
        Holder::person(coord.person),
        verbs::LAND,
        &[coord_ord],
    );
    {
        let reqs = &port.lock().unwrap().requests;
        let land_req = reqs
            .iter()
            .rev()
            .find(|r| r.command == LAND_SCRIPT)
            .expect("fenced land ProcessRequest");
        assert!(!land_req.owners);
        assert_eq!(land_req.actor, coord.person.0.to_hex());
    }

    // Direct call by P under G on unfenced passing receipt succeeds; ProcessRequest.owners == false!
    let (_, grant_land_rcpt) = done(
        v.call_as(
            &coord.key,
            verbs::LAND,
            &land_args(w_unfenced.clone()),
            place,
        ),
        &verbs::LAND,
    );
    drain_ticks(&mut v);
    assert_eq!(
        v.owner::<_, LandingSeen>(verbs::LANDING, &w_unfenced, place)
            .state,
        LandState::Landed
    );
    verify_stored_receipt(
        &mut v,
        &grant_land_rcpt,
        Holder::person(coord.person),
        verbs::LAND,
        &[coord_ord, g_land.0],
    );
    {
        let reqs = &port.lock().unwrap().requests;
        let land_req = reqs
            .iter()
            .rev()
            .find(|r| r.command == LAND_SCRIPT)
            .expect("named-grant land ProcessRequest");
        assert!(!land_req.owners);
        assert_eq!(land_req.actor, coord.person.0.to_hex());
    }

    // Boundary checks while G stands: wrong required test -> NOT_THE_REQUIRED_TEST;
    // mismatched landing head -> NO_PASSED_RUN (no port calls).
    let w_wrong_test = prepare_work_with_run(
        &mut v,
        &port,
        place,
        "wrong-test",
        "aaaa0004",
        "other-command",
        REQ_EXPECT,
        required.clone(),
        None,
    );
    let ports_before_wrong_test = port.lock().unwrap().requests.len();
    let wrong_test_ans = v.call_as(
        &coord.key,
        verbs::LAND,
        &land_args(w_wrong_test.clone()),
        place,
    );
    assert_eq!(refused(wrong_test_ans).word, words::NOT_THE_REQUIRED_TEST);
    assert_eq!(port.lock().unwrap().requests.len(), ports_before_wrong_test);

    let w_wrong_head = prepare_work_with_run(
        &mut v,
        &port,
        place,
        "wrong-head",
        "aaaa0005",
        REQ_CMD,
        REQ_EXPECT,
        required.clone(),
        None,
    );
    let _ = done(
        v.owner_answer(
            verbs::HAND_IN,
            &hand_in_args(w_wrong_head.clone(), "bbbb9999"),
            place,
        ),
        &verbs::HAND_IN,
    );
    let ports_before_wrong_head = port.lock().unwrap().requests.len();
    let wrong_head_ans = v.call_as(
        &coord.key,
        verbs::LAND,
        &land_args(w_wrong_head.clone()),
        place,
    );
    assert_eq!(refused(wrong_head_ans).word, words::NO_PASSED_RUN);
    assert_eq!(port.lock().unwrap().requests.len(), ports_before_wrong_head);

    // 5. Take-back: Owner revokes G once -> fresh unfenced call closes, ordinary fenced land stands,
    //    and prior committed receipt still attributes P and G.
    take_back(&mut v, g_land);
    let w_after_revoke = prepare_work_with_run(
        &mut v,
        &port,
        place,
        "after-revoke",
        "aaaa0006",
        REQ_CMD,
        REQ_EXPECT,
        required.clone(),
        None,
    );
    let ports_before_revoke = port.lock().unwrap().requests.len();
    let revoke_ans = v.call_as(
        &coord.key,
        verbs::LAND,
        &land_args(w_after_revoke.clone()),
        place,
    );
    assert_eq!(refused(revoke_ans).word, words::RUN_NOT_FENCED);
    assert_eq!(port.lock().unwrap().requests.len(), ports_before_revoke);
    verify_stored_receipt(
        &mut v,
        &grant_land_rcpt,
        Holder::person(coord.person),
        verbs::LAND,
        &[coord_ord, g_land.0],
    );

    // Ordinary fenced landing still succeeds after take-back.
    let w_ord_after = prepare_work_with_run(
        &mut v,
        &port,
        place,
        "fenced-after-revoke",
        "aaaa0007",
        REQ_CMD,
        REQ_EXPECT,
        required.clone(),
        Some(coord),
    );
    let (_, ord_after_rcpt) = done(
        v.call_as(
            &coord.key,
            verbs::LAND,
            &land_args(w_ord_after.clone()),
            place,
        ),
        &verbs::LAND,
    );
    drain_ticks(&mut v);
    assert_eq!(
        v.owner::<_, LandingSeen>(verbs::LANDING, &w_ord_after, place)
            .state,
        LandState::Landed
    );
    verify_stored_receipt(
        &mut v,
        &ord_after_rcpt,
        Holder::person(coord.person),
        verbs::LAND,
        &[coord_ord],
    );

    // 6. Setting K = true / false (Change One): opens unfenced landing with Setting basis
    //    and ProcessRequest.owners == false; K = false closes it again.
    set_vault_bool(&mut v, land_key(), true);
    let (_, set_land_rcpt) = done(
        v.call_as(
            &coord.key,
            verbs::LAND,
            &land_args(w_after_revoke.clone()),
            place,
        ),
        &verbs::LAND,
    );
    drain_ticks(&mut v);
    assert_eq!(
        v.owner::<_, LandingSeen>(verbs::LANDING, &w_after_revoke, place)
            .state,
        LandState::Landed
    );
    verify_stored_receipt(
        &mut v,
        &set_land_rcpt,
        Holder::person(coord.person),
        verbs::LAND,
        &[coord_ord, owner_open_setting_basis(&land_key())],
    );
    {
        let reqs = &port.lock().unwrap().requests;
        let land_req = reqs
            .iter()
            .rev()
            .find(|r| r.command == LAND_SCRIPT)
            .expect("setting-open land ProcessRequest");
        assert!(!land_req.owners);
        assert_eq!(land_req.actor, coord.person.0.to_hex());
    }

    // Boundary checks also hold while Setting K = true: required test and head checks stay enforced.
    let ports_before_set_bounds = port.lock().unwrap().requests.len();
    let set_wrong_test = v.call_as(&coord.key, verbs::LAND, &land_args(w_wrong_test), place);
    assert_eq!(refused(set_wrong_test).word, words::NOT_THE_REQUIRED_TEST);
    let set_wrong_head = v.call_as(&coord.key, verbs::LAND, &land_args(w_wrong_head), place);
    assert_eq!(refused(set_wrong_head).word, words::NO_PASSED_RUN);
    assert_eq!(port.lock().unwrap().requests.len(), ports_before_set_bounds);

    // Setting K = false closes fresh unfenced calls again.
    set_vault_bool(&mut v, land_key(), false);
    let w_reclosed = prepare_work_with_run(
        &mut v,
        &port,
        place,
        "reclosed",
        "aaaa0008",
        REQ_CMD,
        REQ_EXPECT,
        required.clone(),
        None,
    );
    let ports_before_reclosed = port.lock().unwrap().requests.len();
    let reclosed_ans = v.call_as(
        &coord.key,
        verbs::LAND,
        &land_args(w_reclosed.clone()),
        place,
    );
    assert_eq!(refused(reclosed_ans).word, words::RUN_NOT_FENCED);
    assert_eq!(port.lock().unwrap().requests.len(), ports_before_reclosed);

    // 7c. Eligible direct agent under its own direct Owner Grant succeeds with owners == false.
    let agent = register_agent(&mut v, "Helper");
    let agent_ord = ordinary_program_powers(&mut v, agent);
    let agent_closed = v.call_as(
        &agent.key,
        verbs::LAND,
        &land_args(w_reclosed.clone()),
        place,
    );
    assert_eq!(refused(agent_closed).word, words::RUN_NOT_FENCED);
    assert_eq!(port.lock().unwrap().requests.len(), ports_before_reclosed);

    let g_agent = give(&mut v, agent, None, &[land_power]);
    let agent_ans = v.call_as(
        &agent.key,
        verbs::LAND,
        &land_args(w_reclosed.clone()),
        place,
    );
    let agent_rcpt = match agent_ans {
        CallAnswer::Done { receipt, .. } => receipt,
        CallAnswer::Held { held, receipt } => {
            v.answer_the_ask_of(held);
            v.ticks(8)
                .into_iter()
                .find(|r| r.call == receipt.call && r.end == ReceiptEnd::IntentWritten)
                .expect("held agent land resumed")
        }
        other => panic!("expected agent land done, got {other:?}"),
    };
    drain_ticks(&mut v);
    assert_eq!(
        v.owner::<_, LandingSeen>(verbs::LANDING, &w_reclosed, place)
            .state,
        LandState::Landed
    );
    verify_stored_receipt(
        &mut v,
        &agent_rcpt,
        Holder::person(agent.person),
        verbs::LAND,
        &[agent_ord, g_agent.0],
    );

    // Global provenance invariant across EVERY captured ProcessRequest:
    // no non-Owner actor EVER gets owners == true, and every non-Owner program.run stays fenced.
    let owner_hex = owner_id.0.to_hex();
    let reqs = &port.lock().unwrap().requests;
    assert!(!reqs.is_empty());
    for req in reqs {
        if req.actor != owner_hex {
            assert!(
                !req.owners,
                "non-Owner actor {} must never be marked owners: true (command={})",
                req.actor, req.command
            );
            if req.command != LAND_SCRIPT {
                assert!(
                    req.fenced,
                    "non-Owner program.run for {} must always stay fenced",
                    req.actor
                );
            }
        }
    }
}

#[test]
fn owner_key_program() {
    assert_declaration();
    check_hand_in_contract();
    check_land_contract();
}

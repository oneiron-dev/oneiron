//! Over-cap seats in `lane.family.seat` require Owner access (`lane.owner_open.family.seat`),
//! while below-cap seats, funding checks, and new-idea slot limits stay unchanged.

use core_gate::core_body::part_a::setting::SlotValue;
use core_gate::core_body::part_b::{grant, machine};
use core_gate::kinds::TABLE_RECEIPT;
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
use core_pack_api::rows::store::RowKey;
use core_vault::log::log_place;
use pack_lane_economy::forms::{FamilyRef, LaneSeen, Nothing, SeatArgs, SeatOutcome, SeatRow};
use pack_lane_economy::policy::Track;
use pack_lane_economy::{body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, calling_pack, decode, done, refused, setting_key_power};
use std::collections::BTreeMap;

const KEY: Name = Name::new("lane.owner_open.family.seat");
const SET: Name = Name::new("setting.set");
const PROJECT_READ_PARENT_CHAIN: Name = Name::new("project.read_parent_chain");
const TEST: Purpose = Purpose::new("lane.owner_key_seats_test");

fn world() -> Id {
    Id::of(TEST, &[b"world"])
}

fn ints(values: &[i64]) -> Value {
    Value::List(values.iter().map(|n| Value::Int(*n)).collect())
}

fn set_at(v: &mut Vault, lane: Place, key: Name, value: Value) {
    let Axis::One(project) = lane.project else {
        panic!("lane is a project");
    };
    let answer = v.owner_answer(
        SET,
        &SlotValue {
            key,
            place: SettingPlace::Project(project),
            value,
        },
        lane,
    );
    v.done_or_confirmed(answer, &SET);
}

fn set_vault_key(v: &mut Vault, key: Name, value: Value) {
    let answer = v.owner_answer(
        SET,
        &SlotValue {
            key,
            place: SettingPlace::Vault,
            value,
        },
        log_place(),
    );
    v.done_or_confirmed(answer, &SET);
}

struct LaneConfig {
    pinned_track: &'static str,
    allowance: i64,
    seat_cap: i64,
    pinned_seat_cap: i64,
    reserve: i64,
    new_idea_slots: i64,
    never_ask: bool,
}

fn open_lane(cfg: &LaneConfig) -> (Vault, Place) {
    let (caller_decl, caller_body) = calling_pack::calling(verbs::SEAT);
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(caller_decl.clone(), caller_body);
    let mut v = Vault::open(build);
    v.install(&declaration());
    v.install(&caller_decl);
    if cfg.never_ask {
        v.never_ask_for_reversible_work();
    }
    v.give(
        pack_holder(&calling_pack::PACK),
        None,
        &[powers::READ, PROJECT_READ_PARENT_CHAIN, verbs::SEAT],
        Reach::Vault,
    );
    let lane = v.start_project("compute lane", world());
    for (key, value) in [
        (keys::PERIOD, Value::Int(86_400)),
        (keys::ALLOWANCE, Value::Int(cfg.allowance)),
        (keys::RUNGS, ints(&[1_000, 4_000])),
        (keys::PINNED, Value::Int(250)),
        (keys::PINNED_TRACK, Value::Name(Name::new(cfg.pinned_track))),
        (keys::FLOOR_ARMS, Value::Int(2)),
        (keys::SEAT_CAP, Value::Int(cfg.seat_cap)),
        (keys::PINNED_SEAT_CAP, Value::Int(cfg.pinned_seat_cap)),
        (keys::RESERVE, Value::Int(cfg.reserve)),
        (keys::NEW_IDEA_SLOTS, Value::Int(cfg.new_idea_slots)),
    ] {
        set_at(&mut v, lane, key, value);
    }
    (v, lane)
}

fn start_family(v: &mut Vault, label: &str) -> Id {
    let place = v.start_project(label, world());
    let Axis::One(project) = place.project else {
        panic!("family is a project");
    };
    project
}

fn roster(v: &mut Vault, lane: Place) -> Vec<SeatRow> {
    let seen: LaneSeen = v.owner(verbs::GET, &Nothing {}, lane);
    seen.seats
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
    let id = GrantId::of(&[&receipt.acts[0].0.to_stored()]);
    let shown: grant::Shown = v.owner(grant::SHOW, &(), log_place());
    assert!(
        shown.grants.iter().any(|(g, state)| {
            g.id == id && g.holder == Holder::person(who.person) && *state == GrantState::Standing
        }),
        "new grant stands in grant.show"
    );
    id
}

fn ordinary_powers(v: &mut Vault, who: LetIn) -> Id {
    give(
        v,
        who,
        Some(roles::MEMBER),
        &[
            verbs::SEAT,
            verbs::UNSEAT,
            verbs::GET,
            powers::READ,
            calling_pack::CALL,
        ],
    )
    .0
}

fn seat_row_key(lane_id: Id, family: Id) -> RowKey {
    RowKey::new(
        kinds::SEAT,
        [family.to_stored().as_slice(), b"/", &lane_id.to_stored()].concat(),
    )
}

fn verify_seat_receipt(
    v: &mut Vault,
    lane: Place,
    args: SeatArgs,
    actor: Holder,
    under: &[Id],
    receipt: &Receipt,
) {
    let rows: BTreeMap<_, _> = v.stored_rows().into_iter().collect();
    v.reopen();
    let stored: Receipt = rows[&RowKey::by_id(TABLE_RECEIPT, receipt.id.0)]
        .read_in_form()
        .expect("stored receipt");
    assert_eq!(stored.call, receipt.call);
    assert_eq!(stored.actor, actor);
    assert_eq!(stored.for_whom, actor);
    assert_eq!(stored.verb, verbs::SEAT);
    assert_eq!(stored.end, ReceiptEnd::Applied);
    assert_eq!(stored.outer, None);
    assert!(stored.proved.is_some());
    assert_eq!(stored.under, under);

    let seen_lane: LaneSeen = v.owner(verbs::GET, &Nothing {}, lane);
    let key = seat_row_key(seen_lane.lane, args.family);
    let row = &rows[&key];
    assert_eq!(row.stamp.who, actor.id);
    assert_eq!(row.stamp.basis, receipt.id.0);
    let stored_seat: SeatRow = row.read_in_form().expect("stored seat row");
    assert_eq!(stored_seat.terms.family, args.family);
    assert_eq!(stored_seat.terms.track, args.track);
    assert_eq!(stored_seat.seated_by, actor.id);

    let seen = seen_lane
        .seats
        .iter()
        .find(|s| s.terms.family == args.family)
        .expect("family present in lane.get");
    assert_eq!(seen.terms.track, args.track);
    assert_eq!(seen.seated_by, actor.id);
}

fn seat_done(
    v: &mut Vault,
    lane: Place,
    who: Option<LetIn>,
    args: SeatArgs,
    under: &[Id],
) -> SeatOutcome {
    let actor = Holder::person(who.map_or_else(|| v.owner_person(), |p| p.person));
    let answer = match who {
        Some(p) => v.call_as(&p.key, verbs::SEAT, &args, lane),
        None => v.owner_answer(verbs::SEAT, &args, lane),
    };
    let (bytes, receipt) = done(answer, &verbs::SEAT);
    let outcome: SeatOutcome = decode(&bytes);
    verify_seat_receipt(v, lane, args, actor, under, &receipt);
    outcome
}

fn seat_refused(v: &mut Vault, lane: Place, who: Option<LetIn>, args: SeatArgs, word: Name) {
    let before = roster(v, lane);
    let answer = match who {
        Some(p) => v.call_as(&p.key, verbs::SEAT, &args, lane),
        None => v.owner_answer(verbs::SEAT, &args, lane),
    };
    let denial = refused(answer);
    assert_eq!(denial.word, word, "unexpected refusal: {denial:?}");
    assert_eq!(roster(v, lane), before, "roster unchanged on refusal");
}

fn nested_seat(
    v: &mut Vault,
    lane: Place,
    who: Option<LetIn>,
    args: SeatArgs,
    expected_refusal: Option<Name>,
) {
    let before = roster(v, lane);
    let answer = match who {
        Some(p) => v.call_as(&p.key, calling_pack::CALL, &args, lane),
        None => v.owner_answer(calling_pack::CALL, &args, lane),
    };
    let (bytes, _) = done(answer, &calling_pack::CALL);
    let called: calling_pack::Called = decode(&bytes);
    assert_eq!(called.verb, verbs::SEAT);
    match expected_refusal {
        Some(word) => {
            assert_eq!(called.refused.as_deref(), Some(word.as_str()));
            assert_eq!(called.done, None);
            assert_eq!(roster(v, lane), before);
        }
        None => {
            assert_eq!(called.refused, None);
            assert!(called.done.is_some());
            let seats = roster(v, lane);
            let actor_id = who.map_or_else(|| v.owner_person().0, |p| p.person.0);
            let seen = seats
                .iter()
                .find(|s| s.terms.family == args.family)
                .expect("ordinary nested seat landed");
            assert_eq!(seen.terms.track, args.track);
            assert_eq!(seen.seated_by, actor_id);
        }
    }
}

fn check_declaration() {
    let d = declaration();
    core_pack::validate(&d).expect("lane economy declaration validates");
    assert_eq!(owner_open_key(verbs::SEAT.as_str()), Some(KEY));
    let matching: Vec<_> = d.keys.iter().filter(|k| k.name == KEY).collect();
    assert_eq!(matching.len(), 1, "exactly one opening key declared");
    let k = matching[0];
    assert_eq!(k.value_type, ValueType::Bool);
    assert_eq!(k.default, Value::Bool(false));
    assert_eq!(k.strictest, Value::Bool(false));
    assert_eq!(k.rule, CompareRule::FalseIsStricter);
    assert_eq!(k.set_by, SetBy::Risky);
    assert_eq!(k.places, [PlaceKind::Vault]);
    assert_eq!(
        d.keys.iter().filter(|k| k.set_by == SetBy::Risky).count(),
        1,
        "only the seat opening key is risky"
    );
    let power = setting_key_power(&KEY).expect("setting key power");
    assert!(!d.grant_asked.powers.contains(&power));
    assert!(
        d.words
            .role_presets
            .iter()
            .all(|role| !role.powers.contains(&power) && !role.powers.contains(&KEY))
    );
    let preset = include_str!("../presets/fortnight-of-96-hours.json");
    assert!(
        !preset.contains(KEY.as_str()),
        "preset must not set the risky opening key"
    );
}

struct TrackCase {
    label: &'static str,
    pinned_track: &'static str,
    seat_cap: i64,
    pinned_seat_cap: i64,
    track: Track,
    closed_word: Name,
    has_below_cap: bool,
}

fn run_track_matrix(case: &TrackCase) {
    let (mut v, lane) = open_lane(&LaneConfig {
        pinned_track: case.pinned_track,
        allowance: 200_000,
        seat_cap: case.seat_cap,
        pinned_seat_cap: case.pinned_seat_cap,
        reserve: 1,
        new_idea_slots: 3,
        never_ask: true,
    });
    let owner_root = owner_root_grant(&mut v);
    let key_power = setting_key_power(&KEY).expect("key power");
    let lead = v.let_in("Lead", None);
    let lead_ord = ordinary_powers(&mut v, lead);

    // Below-cap seating works without K and records no opening slot.
    if case.has_below_cap {
        let f_below = start_family(&mut v, &format!("{}-below", case.label));
        seat_done(
            &mut v,
            lane,
            Some(lead),
            SeatArgs {
                family: f_below,
                track: case.track,
            },
            &[lead_ord],
        );
    }

    // 1. Owner direct over-cap succeeds with Owner identity and no named Grant slot.
    let f_owner = start_family(&mut v, &format!("{}-owner", case.label));
    seat_done(
        &mut v,
        lane,
        None,
        SeatArgs {
            family: f_owner,
            track: case.track,
        },
        &[owner_root.0],
    );

    // 2. Eligible non-Owner with ordinary power, no K -> closed.
    let f_grant = start_family(&mut v, &format!("{}-grant", case.label));
    let over_cap = SeatArgs {
        family: f_grant,
        track: case.track,
    };
    seat_refused(
        &mut v,
        lane,
        Some(lead),
        over_cap.clone(),
        case.closed_word.clone(),
    );

    // 4. Distinct non-Owner attempting to grant setting.key.<K> -> stays closed.
    let planner = v.let_in("Planner", None);
    give(
        &mut v,
        planner,
        Some(roles::MEMBER),
        &[powers::GIVE, key_power.clone()],
    );
    let subgrant = Give::new(
        Holder::person(lead.person),
        None,
        [key_power.clone()].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    done(
        v.call_signed(&planner.key, grant::GIVE, &subgrant, log_place()),
        &grant::GIVE,
    );
    seat_refused(
        &mut v,
        lane,
        Some(lead),
        over_cap.clone(),
        case.closed_word.clone(),
    );

    // 7a. Sibling key separation: another opening key granted or set true does not open this verb.
    let sibling_key = owner_open_key("vault.receipts").expect("sibling key");
    let sibling_power = setting_key_power(&sibling_key).expect("sibling power");
    give(&mut v, lead, None, &[sibling_power]);
    set_vault_key(&mut v, sibling_key.clone(), Value::Bool(true));
    seat_refused(
        &mut v,
        lane,
        Some(lead),
        over_cap.clone(),
        case.closed_word.clone(),
    );
    set_vault_key(&mut v, sibling_key, Value::Bool(false));

    // 3. Direct Owner Grant naming setting.key.<K>.
    let opening = give(&mut v, lead, None, &[key_power]);

    // 7b. Nested call isolation: privileged over-cap nested calls stay closed for Owner and Lead,
    // while ordinary below-cap nested work still succeeds.
    nested_seat(
        &mut v,
        lane,
        None,
        over_cap.clone(),
        Some(case.closed_word.clone()),
    );
    nested_seat(
        &mut v,
        lane,
        Some(lead),
        over_cap.clone(),
        Some(case.closed_word.clone()),
    );
    let f_nested_ord = start_family(&mut v, &format!("{}-nested-ord", case.label));
    nested_seat(
        &mut v,
        lane,
        Some(lead),
        SeatArgs {
            family: f_nested_ord,
            track: Track::NewIdea,
        },
        None,
    );

    // Direct call with Named Grant succeeds and stamps actual actor + opening Grant id.
    seat_done(&mut v, lane, Some(lead), over_cap, &[lead_ord, opening.0]);

    // Ordinary below-cap call while Named Grant stands does NOT record the opening Grant.
    let f_new_idea = start_family(&mut v, &format!("{}-new-idea", case.label));
    seat_done(
        &mut v,
        lane,
        Some(lead),
        SeatArgs {
            family: f_new_idea,
            track: Track::NewIdea,
        },
        &[lead_ord],
    );

    // 5. Owner takes back the Grant once -> fresh over-cap call closes while ordinary power stands.
    let take_back = v.owner_answer(grant::TAKE_BACK, &TakeBack { grant: opening }, log_place());
    v.done_or_confirmed(take_back, &grant::TAKE_BACK);
    let f_closed = start_family(&mut v, &format!("{}-after-revoke", case.label));
    seat_refused(
        &mut v,
        lane,
        Some(lead),
        SeatArgs {
            family: f_closed,
            track: case.track,
        },
        case.closed_word.clone(),
    );
    done(
        v.call_as(
            &lead.key,
            verbs::UNSEAT,
            &FamilyRef { family: f_grant },
            lane,
        ),
        &verbs::UNSEAT,
    );

    // 6. Setting K = true opens the verb with Setting basis; K = false closes it again.
    set_vault_key(&mut v, KEY, Value::Bool(true));
    let f_setting = start_family(&mut v, &format!("{}-setting-open", case.label));
    seat_done(
        &mut v,
        lane,
        Some(lead),
        SeatArgs {
            family: f_setting,
            track: case.track,
        },
        &[lead_ord, owner_open_setting_basis(&KEY)],
    );
    set_vault_key(&mut v, KEY, Value::Bool(false));
    let f_reclosed = start_family(&mut v, &format!("{}-reclosed", case.label));
    seat_refused(
        &mut v,
        lane,
        Some(lead),
        SeatArgs {
            family: f_reclosed,
            track: case.track,
        },
        case.closed_word.clone(),
    );
}

fn check_boundaries() {
    // Tight pinned pool: allowance 10_000 * 250 / 1000 = 2_500s; floor = 2 * 1_000 = 2_000s.
    // One pinned seat funds (2_000 <= 2_500), a second fails funding (4_000 > 2_500).
    let (mut v, lane) = open_lane(&LaneConfig {
        pinned_track: "interest",
        allowance: 10_000,
        seat_cap: 1,
        pinned_seat_cap: 0,
        reserve: 0,
        new_idea_slots: 1,
        never_ask: true,
    });
    let key_power = setting_key_power(&KEY).expect("key power");
    let lead = v.let_in("Coordinator", None);
    let lead_ord = ordinary_powers(&mut v, lead);
    let opening = give(&mut v, lead, None, &[key_power]);

    // Exhausted new-idea slots refuse for Owner, Named Grant, and Setting K = true.
    let f_ni1 = start_family(&mut v, "ni-1");
    let f_ni2 = start_family(&mut v, "ni-2");
    seat_done(
        &mut v,
        lane,
        Some(lead),
        SeatArgs {
            family: f_ni1,
            track: Track::NewIdea,
        },
        &[lead_ord],
    );
    let ni_over = SeatArgs {
        family: f_ni2,
        track: Track::NewIdea,
    };
    seat_refused(&mut v, lane, None, ni_over.clone(), words::NO_SEAT_FREE);
    seat_refused(
        &mut v,
        lane,
        Some(lead),
        ni_over.clone(),
        words::NO_SEAT_FREE,
    );

    // First pinned seat succeeds under Named Grant; second exceeds pinned pool funding.
    let f_pin1 = start_family(&mut v, "pin-1");
    let f_pin2 = start_family(&mut v, "pin-2");
    seat_done(
        &mut v,
        lane,
        Some(lead),
        SeatArgs {
            family: f_pin1,
            track: Track::Interest,
        },
        &[lead_ord, opening.0],
    );
    let unfunded = SeatArgs {
        family: f_pin2,
        track: Track::Interest,
    };
    seat_refused(&mut v, lane, None, unfunded.clone(), words::POLICY_REFUSED);
    seat_refused(
        &mut v,
        lane,
        Some(lead),
        unfunded.clone(),
        words::POLICY_REFUSED,
    );

    // Invalid family and track conflict stay refused even while opened.
    let missing_family = Id::of(TEST, &[b"not-a-project"]);
    seat_refused(
        &mut v,
        lane,
        Some(lead),
        SeatArgs {
            family: missing_family,
            track: Track::Interest,
        },
        words::FAMILY_NOT_UNDER_LANE,
    );
    seat_refused(
        &mut v,
        lane,
        Some(lead),
        SeatArgs {
            family: f_pin1,
            track: Track::Demand,
        },
        words::SEAT_STANDS,
    );

    // Same boundaries hold when K = true after Grant take-back.
    let take_back = v.owner_answer(grant::TAKE_BACK, &TakeBack { grant: opening }, log_place());
    v.done_or_confirmed(take_back, &grant::TAKE_BACK);
    set_vault_key(&mut v, KEY, Value::Bool(true));
    seat_refused(&mut v, lane, Some(lead), ni_over, words::NO_SEAT_FREE);
    seat_refused(&mut v, lane, Some(lead), unfunded, words::POLICY_REFUSED);
    set_vault_key(&mut v, KEY, Value::Bool(false));
}

fn call_agent_seat(
    v: &mut Vault,
    lane: Place,
    agent: LetIn,
    args: SeatArgs,
) -> Result<Receipt, Receipt> {
    match v.call_as(&agent.key, verbs::SEAT, &args, lane) {
        CallAnswer::Done { receipt, .. } => Ok(receipt),
        CallAnswer::Refused { receipt, .. } => Err(receipt.expect("refusal receipt")),
        CallAnswer::Held { held, receipt } => {
            assert_eq!(receipt.verb, verbs::SEAT);
            v.answer_the_ask_of(held);
            let receipts = v.ticks(8);
            let final_receipt = receipts
                .into_iter()
                .find(|r| r.call == receipt.call && r.end != ReceiptEnd::Held)
                .expect("held agent seat resumed");
            if final_receipt.end == ReceiptEnd::Applied {
                Ok(final_receipt)
            } else {
                Err(final_receipt)
            }
        }
    }
}

fn check_agent_checkin_resume() {
    let (mut v, lane) = open_lane(&LaneConfig {
        pinned_track: "interest",
        allowance: 200_000,
        seat_cap: 0,
        pinned_seat_cap: 0,
        reserve: 1,
        new_idea_slots: 1,
        never_ask: false,
    });
    let key_power = setting_key_power(&KEY).expect("key power");
    let agent = v.let_in_agent("Helper", None);
    let here = v.host().gate().machine();
    let named = v.owner_answer(
        machine::NAME_AGENT,
        &(agent.person, here, None::<Id>),
        log_place(),
    );
    v.done_or_confirmed(named, &machine::NAME_AGENT);
    let agent_ord = ordinary_powers(&mut v, agent);

    // Closed without opening.
    let f1 = start_family(&mut v, "agent-1");
    let before = roster(&mut v, lane);
    let closed = call_agent_seat(
        &mut v,
        lane,
        agent,
        SeatArgs {
            family: f1,
            track: Track::Interest,
        },
    )
    .expect_err("agent without opening is refused");
    assert_eq!(closed.word, Some(words::PINNED_SEAT_IS_OWNERS));
    assert_eq!(roster(&mut v, lane), before);

    // Direct Owner Grant opens the seat; check-in confirmation resumes as the agent's own act.
    let opening = give(&mut v, agent, None, &[key_power]);
    let args1 = SeatArgs {
        family: f1,
        track: Track::Interest,
    };
    let applied1 = call_agent_seat(&mut v, lane, agent, args1.clone())
        .expect("agent with Named Grant seats after confirm");
    verify_seat_receipt(
        &mut v,
        lane,
        args1,
        Holder::person(agent.person),
        &[agent_ord, opening.0],
        &applied1,
    );

    // Revoking closes again.
    let take_back = v.owner_answer(grant::TAKE_BACK, &TakeBack { grant: opening }, log_place());
    v.done_or_confirmed(take_back, &grant::TAKE_BACK);
    let f2 = start_family(&mut v, "agent-2");
    let before2 = roster(&mut v, lane);
    let reclosed = call_agent_seat(
        &mut v,
        lane,
        agent,
        SeatArgs {
            family: f2,
            track: Track::Interest,
        },
    )
    .expect_err("agent refused after revoke");
    assert_eq!(reclosed.word, Some(words::PINNED_SEAT_IS_OWNERS));
    assert_eq!(roster(&mut v, lane), before2);

    // Setting K = true opens for agent with Setting basis; K = false closes again.
    set_vault_key(&mut v, KEY, Value::Bool(true));
    let args2 = SeatArgs {
        family: f2,
        track: Track::Interest,
    };
    let applied2 = call_agent_seat(&mut v, lane, agent, args2.clone())
        .expect("agent with K=true seats after confirm");
    verify_seat_receipt(
        &mut v,
        lane,
        args2,
        Holder::person(agent.person),
        &[agent_ord, owner_open_setting_basis(&KEY)],
        &applied2,
    );
    set_vault_key(&mut v, KEY, Value::Bool(false));
    let f3 = start_family(&mut v, "agent-3");
    let before3 = roster(&mut v, lane);
    let final_closed = call_agent_seat(
        &mut v,
        lane,
        agent,
        SeatArgs {
            family: f3,
            track: Track::Interest,
        },
    )
    .expect_err("agent refused after K=false");
    assert_eq!(final_closed.word, Some(words::PINNED_SEAT_IS_OWNERS));
    assert_eq!(roster(&mut v, lane), before3);
}

#[test]
fn owner_key_seats() {
    check_declaration();
    for case in [
        TrackCase {
            label: "pinned-interest",
            pinned_track: "interest",
            seat_cap: 1,
            pinned_seat_cap: 1,
            track: Track::Interest,
            closed_word: words::PINNED_SEAT_IS_OWNERS,
            has_below_cap: true,
        },
        TrackCase {
            label: "demand",
            pinned_track: "interest",
            seat_cap: 1,
            pinned_seat_cap: 0,
            track: Track::Demand,
            closed_word: words::NO_SEAT_FREE,
            has_below_cap: true,
        },
        TrackCase {
            label: "unpinned-interest",
            pinned_track: "demand",
            seat_cap: 1,
            pinned_seat_cap: 1,
            track: Track::Interest,
            closed_word: words::PINNED_SEAT_IS_OWNERS,
            has_below_cap: false,
        },
    ] {
        run_track_matrix(&case);
    }
    check_boundaries();
    check_agent_checkin_resume();
}

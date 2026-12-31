//! A search plan is saved and named for an effort at a place, in a real vault through the base host and the Gate: whoever
//! asks there is answered by it, each reply says which version made it, and one act puts the old way back.

use crate::set_up::*;
use core_gate::core_body::part_a::setting::{CLEAR, SET, Slot, SlotValue};
use core_gate::words::NOT_AVAILABLE_HERE;
use core_pack_api::base::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::{Declaration, Version};
use pack_recall_ranking::effort_plan::Effort;
use pack_recall_ranking::forms::{
    AskArgs, Clock, Kept, Mark, PlanGetArgs, PlanSaveArgs, PlanSaved, PlanSeen, Plans, Reply, Step,
    StepArgs, TimeWindow, VersionNamed,
};
use pack_recall_ranking::plan::{NotRun, Plan, PlanAsked, PlanRan, PlanVersion, Price, of_effort};
use pack_recall_ranking::{EFFECT_RUN_ROWS, body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, LetIn, Reach, Vault, decode, done, refused};
use serde::Serialize;
use serde_json::json;

const TODAY: u64 = 1_797_984_000_000;
const DAY: u64 = 86_400_000;

/// A plan that finds rows by the question's words alone and serves so many.
fn plan(name: &str, rows: u32) -> Plan {
    let fixed = json!({ "operations": [{ "Cut": { "rows": rows } }], "next": "Return" });
    let legs = json!([{ "read": "recall.arm.words" }]);
    let round = json!({ "gather": legs, "process": { "Fixed": fixed } });
    let plan = json!({ "name": name, "rounds": [round] });
    serde_json::from_value(plan).expect("a plan reads")
}

/// The question of these tests, by an asker who names no plan.
fn heron() -> AskArgs {
    AskArgs {
        effort: Some("medium".into()),
        ..light("heron")
    }
}

/// The same, by the plan or the version `id` names.
fn heron_by(id: Id) -> AskArgs {
    let plan = Some(PlanAsked::Saved {
        plan: id,
        version: None,
    });
    AskArgs { plan, ..heron() }
}

/// The bytes a call answers, by the Owner (`None`) or a person let in.
#[track_caller]
fn raw<T: Serialize>(
    vault: &mut Vault,
    who: Option<LetIn>,
    verb: Name,
    args: &T,
    at: Place,
) -> Vec<u8> {
    done(vault.call_at(who, verb.clone(), args, at), &verb).0
}

#[track_caller]
fn asked(vault: &mut Vault, who: Option<LetIn>, args: &AskArgs, at: Place) -> Reply {
    decode(&raw(vault, who, verbs::ASK, args, at))
}

#[track_caller]
fn stepped(vault: &mut Vault, handle: Option<Vec<u8>>, step: Step) -> Reply {
    let args = StepArgs { handle, step };
    decode(&raw(vault, None, verbs::STEP, &args, home()))
}

/// A plan saved at `at`, as a new one or as another version of `id`.
#[track_caller]
fn save(
    vault: &mut Vault,
    who: Option<LetIn>,
    id: Option<Id>,
    plan: Plan,
    at: Place,
) -> VersionNamed {
    let args = PlanSaveArgs { id, plan };
    decode::<PlanSaved>(&raw(vault, who, verbs::PLAN_SAVE, &args, at)).saved
}

#[track_caller]
fn got(vault: &mut Vault, who: Option<LetIn>, args: PlanGetArgs, at: Place) -> Vec<PlanSeen> {
    decode::<Plans>(&raw(vault, who, verbs::PLAN_GET, &args, at)).plans
}

#[track_caller]
fn the_one(mut plans: Vec<PlanSeen>) -> PlanSeen {
    assert_eq!(plans.len(), 1, "{plans:?}");
    plans.remove(0)
}

/// `recall.effort.plans` with this entry for medium.
fn at_medium(entry: String) -> Value {
    Value::Map([("medium".to_owned(), Value::Text(entry))].into())
}

/// The reply was made by this version, and names it: the plan, the version's own id and its number, its record.
#[track_caller]
fn made_by(reply: &Reply, name: &str, by: &VersionNamed) {
    let version = PlanVersion {
        plan: by.plan,
        version: by.number,
        row: by.row.clone(),
    };
    let ran = reply.plan.as_ref().expect("the reply names its plan");
    assert_eq!((ran.name.as_str(), &ran.version), (name, &Some(version)));
    let said = (reply.plan_version, reply.mark);
    assert_eq!(said, (Some(by.version), Mark::Full), "{reply:?}");
}

#[test]
fn a_plan_saved_and_named_at_one_project_answers_everybody_there_until_it_is_taken_out() {
    let mut vault = opened();
    let [here, there] = ["orchard", "mill"].map(|name| vault.start_project(name, home().world));
    record_at(&mut vault, "r1", "a heron by the weir", here);
    record_at(&mut vault, "r2", "a heron in the orchard", here);
    record_at(&mut vault, "r3", "a heron at the mill", there);
    let agent = vault.agent("planner");
    let powers = [verbs::PLAN_SAVE, SET];
    vault.grant(Holder::person(agent.person), None, &powers, Reach::At(here));
    let member = vault.let_in("reader", Some(here));
    // A reply says how old its rows are in whole seconds: every ask below is made within this one.
    vault.machine.at(TODAY);
    let today = [here, there].map(|at| raw(&mut vault, None, verbs::ASK, &heron(), at));

    let first = save(&mut vault, Some(agent), None, plan("by words", 2), here);
    let id = Some(first.plan);
    let second = save(&mut vault, Some(agent), id, plan("by words", 1), here);
    assert_eq!((first.number, second.number), (1, 2));
    let Axis::One(project) = here.project else {
        panic!("a project's place names it")
    };
    let (key, place) = (keys::EFFORT_PLANS, SettingPlace::Project(project));
    let value = at_medium(first.plan.to_hex());
    let named = SlotValue { key, place, value };
    done(vault.call_signed(&agent.key, SET, &named, here), &SET);

    for who in [None, Some(member)] {
        let reply = asked(&mut vault, who, &heron(), here);
        made_by(&reply, "by words", &second);
        assert_eq!(reply.rows.len(), 1, "as many as version 2 says");
    }
    let of_first = PlanGetArgs::Saved {
        plan: first.plan,
        version: Some(first.version),
    };
    let as_saved = the_one(got(&mut vault, Some(member), of_first, here));
    let kept = as_saved.kept.map(|kept| kept.version);
    assert_eq!((as_saved.plan, kept), (plan("by words", 2), Some(first)));
    let elsewhere = raw(&mut vault, None, verbs::ASK, &heron(), there);
    assert_eq!(elsewhere, today[1], "in another project");

    let SlotValue { key, place, .. } = named;
    let taken_out = vault.call_signed(&agent.key, CLEAR, &Slot { key, place }, here);
    done(taken_out, &CLEAR);
    let after = raw(&mut vault, None, verbs::ASK, &heron(), here);
    assert_eq!(after, today[0], "the old way is back");
}

/// A call and the Setting name a version by its own id. A number is what people call it by, and names none.
#[test]
fn the_version_a_caller_names_answers_whatever_the_setting_says() {
    let mut vault = opened();
    record(&mut vault, "r1", "a heron by the weir");
    let first = save(&mut vault, None, None, plan("one", 1), home());
    let id = first.plan;
    let second = save(&mut vault, None, Some(id), plan("two", 1), home());
    vault.put_setting(keys::EFFORT_PLANS, at_medium(id.to_hex()));
    made_by(&ask(&mut vault, &heron()), "two", &second);
    made_by(&ask(&mut vault, &heron_by(first.version)), "one", &first);

    let exactly = format!("{}/{}", id.to_hex(), first.version.to_hex());
    vault.put_setting(keys::EFFORT_PLANS, at_medium(exactly));
    made_by(&ask(&mut vault, &heron()), "one", &first);
    made_by(&ask(&mut vault, &heron_by(id)), "two", &second);

    let nobody_saved = heron_by(home().world);
    let refusal = refused(ask_answer(&mut vault, None, &nobody_saved, home()));
    assert_eq!(refusal.word, words::NO_SUCH_PLAN);
    let version = Some(1);
    let by_number = AskArgs {
        plan: Some(PlanAsked::Saved { plan: id, version }),
        ..heron()
    };
    let refusal = refused(ask_answer(&mut vault, None, &by_number, home()));
    assert_eq!(refusal.word, words::INPUT_REFUSED);
}

#[test]
fn a_setting_that_names_a_plan_its_asker_is_not_given_stops_nobody_and_the_reply_says_why() {
    let mut vault = opened();
    record(&mut vault, "r1", "a heron by the weir");
    let member = vault.let_in("reader", Some(home()));
    let mut worded = plan("zebrafinch", 1);
    worded.rounds[0].gather[0].named = "quagga".into();
    // The Owner reaches the plan's place, the member does not.
    let kept = save(&mut vault, None, None, worded, elsewhere());
    vault.machine.at(TODAY);
    let own = asked(&mut vault, Some(member), &heron(), home());
    let entry = kept.plan.to_hex();
    vault.put_setting(keys::EFFORT_PLANS, at_medium(entry.clone()));

    let why = NotRun {
        round: 0,
        step: keys::EFFORT_PLANS.as_str().into(),
        word: words::NO_SUCH_PLAN,
    };
    let instead = Reply {
        mark: Mark::Degraded,
        plan: Some(PlanRan {
            name: entry,
            version: None,
            legs: Vec::new(),
            not_run: vec![why],
        }),
        ..own
    };
    let not_shown = asked(&mut vault, Some(member), &heron(), home());
    assert_eq!(not_shown, instead);
    made_by(&ask(&mut vault, &heron()), "zebrafinch", &kept);

    vault.erase(&kept.row, elsewhere());
    let erased = ask(&mut vault, &heron());
    let of = |reply: &Reply| {
        let rows: Vec<_> = reply.rows.iter().map(|row| row.key.clone()).collect();
        (reply.mark, reply.plan.clone(), reply.plan_version, rows)
    };
    assert_eq!(of(&erased), of(&instead));
    for word in ["zebrafinch", "quagga"] {
        let held = vault.tables_holding(word.as_bytes());
        assert!(held.is_empty(), "{word}: {held:?}");
    }
}

/// Two machines apart give one number to two versions, one after the other and then in one and the same moment.
#[test]
fn versions_saved_apart_on_two_machines_both_stand_and_the_same_one_answers_on_both() {
    let mut here = opened();
    record(&mut here, "r1", "a heron by the weir");
    let member = Some(here.let_in("a member", Some(home())));
    let first = save(&mut here, None, None, plan("first", 1), home());
    let id = first.plan;
    here.put_setting(keys::EFFORT_PLANS, at_medium(id.to_hex()));
    let mut there = here.pair_a_second_machine();
    here.give_a_full_copy(&mut there);

    for in_one_moment in [false, true] {
        let names = ["ours", "theirs"].map(|name| format!("{name} {in_one_moment}"));
        let before = here.now();
        let ours = save(&mut here, member, Some(id), plan(&names[0], 1), home());
        if in_one_moment {
            there.machine.at(before);
        }
        let theirs = save(&mut there, member, Some(id), plan(&names[1], 1), home());
        assert_eq!(ours.number, theirs.number);
        assert_ne!(ours.version, theirs.version);

        here.exchange_with(&mut there);
        let answered = [&mut here, &mut there].map(|vault| {
            for (name, version) in names.iter().zip([&ours, &theirs]) {
                let by_it = heron_by(version.version);
                made_by(&asked(vault, member, &by_it, home()), name, version);
            }
            asked(vault, member, &heron(), home()).plan_version
        });
        assert_eq!(answered[0], answered[1]);
        let saved = [ours.version, theirs.version].map(Some);
        assert!(saved.contains(&answered[0]), "{answered:?}");
        if !in_one_moment {
            assert_eq!(answered[0], saved[1], "the one saved later");
        }
    }
}

/// Not in the room the matches leave, by a word of its own, by a window or by its kind named: on the first ask after a
/// save, and with more versions kept than the ask has rows, all of them written after every other row.
#[test]
fn a_saved_plan_is_a_candidate_of_no_ask() {
    let mut vault = opened();
    vault.machine.at(TODAY - DAY);
    record(&mut vault, "r1", "a heron by the weir");
    record(&mut vault, "r2", "the old mill");
    vault.machine.at(TODAY);
    let window = Some(TimeWindow {
        from_ms: Some(TODAY - 2 * DAY),
        until_ms: Some(TODAY + DAY),
        clock: Clock::Learned,
    });
    let kinds = vec![kinds::PLAN];
    let of = |question: &str| AskArgs {
        rows: Some(3),
        ..light(question)
    };
    let asks = [
        of("heron"),
        of("zebrafinch"),
        AskArgs {
            window,
            ..of("heron")
        },
        AskArgs {
            kinds,
            ..of("heron")
        },
    ];
    let answers = |vault: &mut Vault| {
        let all = asks.each_ref();
        all.map(|args| raw(vault, None, verbs::ASK, args, home()))
    };
    let before = answers(&mut vault);
    let of_heron: Reply = decode(&before[0]);
    assert_eq!(of_heron.rows.len(), 2, "the match, and the row nearest now");

    let id = save(&mut vault, None, None, plan("zebrafinch", 1), home()).plan;
    assert_eq!(answers(&mut vault), before, "after one save");
    for rows in 2..5 {
        let version = plan("zebrafinch", rows);
        save(&mut vault, None, Some(id), version, home());
    }
    assert_eq!(
        answers(&mut vault),
        before,
        "after more than an ask has rows"
    );
}

#[test]
fn effort_plans_setting_activates_shipped_block_plan_without_codemode() {
    let mut vault = opened();
    let key = record(&mut vault, "r1", "a heron by the weir");
    let entry = Value::Text("shipped:scoped_lexical_v1".into());
    let plans = Value::Map([("light".into(), entry)].into());
    vault.put_setting(keys::EFFORT_PLANS, plans);

    let reply = ask(&mut vault, &light("heron"));
    assert_eq!(reply.mark, Mark::Full, "{reply:?}");
    assert_eq!(reply.rows[0].key, key);
    let ran = reply.plan.expect("the shipped block ran");
    assert_eq!(ran.name, "scoped_lexical_v1");
    assert_eq!((ran.version, reply.plan_version), (None, None));
    assert!(ran.not_run.is_empty());
    assert_eq!(ran.legs[0].hits, 1);
}

#[test]
fn effort_plans_unknown_shipped_name_degrades_cleanly_to_effort_default() {
    let mut vault = opened();
    let key = record(&mut vault, "r1", "a heron by the weir");
    let own = ask(&mut vault, &heron());
    let entry = "shipped:no_such";
    vault.put_setting(keys::EFFORT_PLANS, at_medium(entry.into()));

    let reply = ask(&mut vault, &heron());
    assert_eq!(reply.mark, Mark::Degraded);
    assert_eq!(reply.rows[0].key, key);
    assert_eq!(reply.reads, own.reads);
    let ran = reply.plan.expect("the reply says why the plan did not run");
    assert_eq!(ran.name, entry);
    let why = NotRun {
        round: 0,
        step: keys::EFFORT_PLANS.as_str().into(),
        word: words::NO_SUCH_PLAN,
    };
    assert_eq!(ran.not_run, [why]);
}

#[test]
fn recall_step_continue_and_widen_stay_on_shipped_setting_plan() {
    let mut vault = opened();
    record(&mut vault, "r1", "heron at the mill");
    record(&mut vault, "r2", "heron by the weir");
    record_at(&mut vault, "r3", "heron", elsewhere());
    let args = AskArgs {
        rows: Some(1),
        inside: vec![home()],
        ..heron()
    };
    let plans = at_medium("shipped:scoped_lexical_v1".into());
    vault.put_setting(keys::EFFORT_PLANS, plans);
    let first = stepped(&mut vault, None, Step::Search(args.clone()));

    vault.put_setting(keys::EFFORT_PLANS, at_medium("shipped:unicode_v3".into()));
    let next = stepped(&mut vault, first.handle.clone(), Step::Continue);
    let wider = stepped(&mut vault, next.handle.clone(), Step::Widen);
    for (reply, rows) in [(&first, 1), (&next, 1), (&wider, 2)] {
        let ran = reply.plan.as_ref().expect("the search chose a plan");
        assert_eq!(ran.name, "scoped_lexical_v1");
        assert_eq!(reply.mark, Mark::Full, "{reply:?}");
        assert_eq!(reply.rows.len(), rows);
        assert!(reply.rows.iter().all(|row| row.place == home()));
    }
    assert_ne!(first.rows[0].key, next.rows[0].key);
    let anew = stepped(&mut vault, None, Step::Search(args));
    assert_eq!(anew.plan.unwrap().name, "unicode_v3");
}

#[test]
fn the_steps_of_a_loop_stay_on_the_version_its_search_ran_by() {
    let mut vault = opened();
    for n in ["r1", "r2", "r3"] {
        record(&mut vault, n, &format!("heron {n}"));
    }
    let one = Step::Search(AskArgs {
        rows: Some(1),
        ..heron()
    });
    let by_its_own = stepped(&mut vault, None, one);
    let first = save(&mut vault, None, None, plan("first", 1), home());
    let id = first.plan;
    vault.put_setting(keys::EFFORT_PLANS, at_medium(id.to_hex()));
    let searches =
        [heron(), heron_by(id)].map(|args| stepped(&mut vault, None, Step::Search(args)));
    let second = save(&mut vault, None, Some(id), plan("second", 3), home());

    for search in searches {
        made_by(&search, "first", &first);
        let next = stepped(&mut vault, search.handle, Step::Continue);
        made_by(&next, "first", &first);
        assert_eq!(next.rows.len(), 1);
        let wider = stepped(&mut vault, next.handle, Step::Widen);
        made_by(&wider, "first", &first);
        assert_eq!(wider.rows.len(), 2, "twice what the version it ran by says");
    }
    let next = stepped(&mut vault, by_its_own.handle, Step::Continue);
    assert_eq!((next.plan, next.rows.len()), (None, 1));
    let anew = stepped(&mut vault, None, Step::Search(heron()));
    made_by(&anew, "second", &second);
}

#[test]
fn the_plans_kept_at_a_place_and_the_one_an_effort_ships_with_are_read_with_what_they_cost() {
    let mut vault = opened();
    let agent = vault.let_in_agent("planner", Some(home()));
    // On a machine that is not named for it, an agent only proposes, whatever it writes.
    vault.name_agent(agent.person);
    let shipped = PlanGetArgs::Effort("high".into());
    let high = the_one(got(&mut vault, Some(agent), shipped, home()));
    let price = Price {
        reads: 4,
        programs: 0,
        model_calls: 0,
    };
    let (plan, kept) = (of_effort(Effort::High).clone(), None);
    assert_eq!(high, PlanSeen { plan, price, kept });

    let mine = |name: &str| Plan {
        name: name.into(),
        ..high.plan.clone()
    };
    let first = save(&mut vault, Some(agent), None, mine("first"), home());
    let id = Some(first.plan);
    let args = PlanSaveArgs {
        id,
        plan: mine("second"),
    };
    let saved: PlanSaved = decode(&raw(
        &mut vault,
        Some(agent),
        verbs::PLAN_SAVE,
        &args,
        home(),
    ));
    assert_eq!(saved.price, price);
    let kept = Some(Kept {
        version: saved.saved,
        by: agent.person.0,
        at: Moment(vault.now()),
    });
    let plan = args.plan;
    let newest = [PlanSeen { plan, price, kept }];
    assert_eq!(got(&mut vault, None, PlanGetArgs::Here, home()), newest);
    let not_here = got(&mut vault, None, PlanGetArgs::Here, elsewhere());
    assert!(not_here.is_empty(), "{not_here:?}");
}

/// The same words are the same version, wherever in the plan's life they are saved.
#[test]
fn a_version_saved_again_is_the_version_it_was_and_the_newest() {
    let mut vault = opened();
    record(&mut vault, "r1", "a heron by the weir");
    let first = save(&mut vault, None, None, plan("one", 1), home());
    let id = first.plan;
    save(&mut vault, None, Some(id), plan("two", 1), home());
    let again = save(&mut vault, None, Some(id), plan("one", 1), home());
    assert_eq!(again, first);
    made_by(&ask(&mut vault, &heron_by(id)), "one", &first);
    let third = save(&mut vault, None, Some(id), plan("three", 1), home());
    assert_eq!(third.number, 3);
}

#[test]
fn a_plan_that_does_not_hold_together_or_is_kept_elsewhere_is_not_saved() {
    let mut vault = opened();
    let away = save(&mut vault, None, None, plan("away", 1), elsewhere());
    let mut twice = plan("twice", 1);
    let leg = twice.rounds[0].gather[0].clone();
    twice.rounds[0].gather.push(leg);
    let refusals = [
        (None, twice, words::PLAN_UNFIT),
        (Some(away.plan), plan("two", 1), words::NO_SUCH_PLAN),
        (Some(home().world), plan("two", 1), words::NO_SUCH_PLAN),
    ];
    for (id, plan, word) in refusals {
        let args = PlanSaveArgs { id, plan };
        let answer = vault.call_at(None, verbs::PLAN_SAVE, &args, home());
        assert_eq!(refused(answer).word, word);
    }
    let here = got(&mut vault, None, PlanGetArgs::Here, home());
    assert!(here.is_empty(), "{here:?}");
    let still = the_one(got(&mut vault, None, PlanGetArgs::Here, elsewhere()));
    assert_eq!(still.kept.map(|kept| kept.version), Some(away));
}

/// Until its Owner takes the upgrade a vault from before keeps no plan, and its asks go on under the version in force. With
/// his yes nothing changes for them.
#[test]
fn a_vault_from_before_keeps_plans_from_its_owners_yes_on_and_answers_as_it_did() {
    let now = Build::default().with_pack(declaration(), body());
    let before = now.linked_before(keeps_no_plan);
    let mut vault = Vault::open(before.clone());
    vault.install(&before.compiled[0]);
    record(&mut vault, "r1", "a heron by the weir");
    vault.machine.at(TODAY);
    let of = |vault: &mut Vault| raw(vault, None, verbs::ASK, &heron(), home());
    let answered = of(&mut vault);

    vault.build = now.clone();
    vault.reopen();
    let args = PlanSaveArgs {
        id: None,
        plan: plan("one", 1),
    };
    let waits = vault.call_at(None, verbs::PLAN_SAVE, &args, home());
    assert_eq!(refused(waits).word, NOT_AVAILABLE_HERE);
    vault.build = before;
    vault.reopen();
    assert_eq!(of(&mut vault), answered);

    vault.build = now;
    vault.reopen();
    vault.accept_upgrade(&declaration());
    assert_eq!(of(&mut vault), answered);
    let first = save(&mut vault, None, None, plan("one", 1), home());
    made_by(&ask(&mut vault, &heron_by(first.plan)), "one", &first);
}

/// This pack as a program linked it before it kept plans.
fn keeps_no_plan(d: &mut Declaration) {
    d.version = Version::new(0, 0, 1);
    let since = [
        verbs::PLAN_SAVE,
        verbs::PLAN_GET,
        verbs::QUESTION_PUT,
        verbs::FLOOR_CALIBRATE,
        verbs::PLAN_MAKE,
        verbs::PLAN_RUN,
        verbs::PLAN_COMPARE,
    ];
    d.verbs.retain(|verb| !since.contains(&verb.name));
    d.runs_caller_program.retain(|verb| !since.contains(verb));
    d.ports_filled.clear();
    d.grant_asked.powers = [verbs::RUN_RECORD].into();
    d.kinds.retain(|kind| kind.name == kinds::RUN);
    d.effects.retain(|effect| effect.name == EFFECT_RUN_ROWS);
    d.keys.retain(|key| key.name != keys::EFFORT_PLANS);
    for preset in &mut d.words.role_presets {
        preset.powers.retain(|power| !since.contains(power));
    }
}

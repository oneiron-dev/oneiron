//! Market override authorization for `plan.team.record` via `plan.owner_open.team.record`.

use core_gate::core_body::{
    part_a::setting,
    part_b::{grant, machine},
};
use core_gate::{Receipt, ReceiptEnd, commit::receipt_key};
use core_grant::GrantState;
use core_grant::fold::TakeBack;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{
    Give, GrantId, GrantKind, Holder, Reach, owner_open_key, owner_open_setting_basis, pack_holder,
    powers, roles,
};
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Value, ValueType};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use core_vault::log::log_place;
use pack_tasks::{
    forms::{CreateArgs, Created},
    verbs as tasks,
};
use pack_work_planning::forms::{
    BallotPut, BallotSeen, BallotSort, RecordArgs, Recorded, RefereeTerms, SubmitArgs, TeamRef,
    TeamSeen, TeamStartArgs, TeamStarted,
};
use pack_work_planning::{body, ceilings, declaration, receipts, verbs, words};
use proofs_host::{Build, LetIn, Vault, calling_pack, decode, done, refused, setting_key_power};
use std::collections::BTreeMap;

const KEY: Name = Name::new("plan.owner_open.team.record");

fn test_id(label: &[u8]) -> Id {
    Id::of(Purpose::new("plan.owner_key_market_test"), &[label])
}

fn verify_declaration() -> Name {
    let d = declaration();
    core_pack::validate(&d).expect("pack-work-planning declaration validates");
    assert_eq!(
        owner_open_key(verbs::TEAM_RECORD.as_str()),
        Some(KEY.clone())
    );
    let mut matching = d.keys.iter().filter(|k| k.name == KEY);
    let k = matching
        .next()
        .expect("plan.owner_open.team.record declared");
    assert!(matching.next().is_none(), "opening key declared once");
    assert_eq!(k.value_type, ValueType::Bool);
    assert_eq!(k.default, Value::Bool(false));
    assert_eq!(k.strictest, Value::Bool(false));
    assert_eq!(k.rule, CompareRule::FalseIsStricter);
    assert_eq!(k.set_by, SetBy::Risky);
    assert_eq!(k.places, [PlaceKind::Vault]);
    assert_eq!(
        d.keys.iter().filter(|k| k.set_by == SetBy::Risky).count(),
        2,
        "only plan.wide_above and plan.owner_open.team.record are risky"
    );
    let power = setting_key_power(&KEY).expect("setting key power");
    assert!(!d.grant_asked.powers.contains(&power));
    assert!(
        d.words
            .role_presets
            .iter()
            .all(|preset| !preset.powers.contains(&power))
    );
    power
}

fn open_vault() -> (Vault, Place) {
    let (caller_decl, caller_body) = calling_pack::calling(verbs::TEAM_RECORD);
    let build = Build::default()
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(
            pack_agent_definitions::declaration(),
            pack_agent_definitions::body(),
        )
        .with_pack(declaration(), body())
        .with_pack(caller_decl.clone(), caller_body);
    let mut v = Vault::open(build);
    v.install(&pack_tasks::declaration());
    v.install(&pack_agent_definitions::declaration());
    v.install(&declaration());
    v.install(&caller_decl);
    v.never_ask_for_reversible_work();
    v.give(
        pack_holder(&calling_pack::PACK),
        None,
        &[powers::READ],
        Reach::Vault,
    );
    let project = v.start_project("market-project", test_id(b"world"));
    (v, project)
}

fn give(v: &mut Vault, to: LetIn, role: Option<Name>, powers: &[Name], reach: Reach) -> GrantId {
    let args = Give::new(
        Holder::person(to.person),
        role,
        powers.iter().cloned().collect(),
        reach,
        GrantKind::Ordinary,
    );
    let (_, receipt) = done(
        v.owner_answer(grant::GIVE, &args, log_place()),
        &grant::GIVE,
    );
    GrantId::of(&[&receipt.acts[0].0.to_stored()])
}

fn take_back(v: &mut Vault, id: GrantId) {
    let answer = v.owner_answer(grant::TAKE_BACK, &TakeBack { grant: id }, log_place());
    v.done_or_confirmed(answer, &grant::TAKE_BACK);
}

fn set_opening(v: &mut Vault, open: bool) {
    let answer = v.set(None, KEY, Value::Bool(open));
    v.done_or_confirmed(answer, &setting::SET);
}

fn owner_root_grant(v: &mut Vault) -> Id {
    let owner = Holder::person(v.owner_person());
    let shown: grant::Shown = v.owner(grant::SHOW, &(), log_place());
    shown
        .grants
        .iter()
        .find(|(g, state)| {
            g.holder == owner && g.role == Some(roles::OWNER) && *state == GrantState::Standing
        })
        .expect("owner root grant")
        .0
        .id
        .0
}

fn assert_only_original_owner(v: &mut Vault) {
    let owner = Holder::person(v.owner_person());
    let shown: grant::Shown = v.owner(grant::SHOW, &(), log_place());
    let owners: Vec<Holder> = shown
        .grants
        .iter()
        .filter(|(g, state)| g.role == Some(roles::OWNER) && *state == GrantState::Standing)
        .map(|(g, _)| g.holder)
        .collect();
    assert_eq!(owners, vec![owner]);
}

fn stored_rows(v: &mut Vault) -> BTreeMap<RowKey, Row> {
    let rows = v.stored_rows().into_iter().collect();
    v.reopen();
    rows
}

fn team_get(v: &mut Vault, place: Place, task: Id, team: Id) -> TeamSeen {
    v.owner(verbs::TEAM_GET, &TeamRef { task, team }, place)
}

fn record_args(task: Id, team: Id, pick: Option<Id>) -> RecordArgs {
    RecordArgs {
        task,
        team,
        pick,
        score: None,
        charged: None,
        digest: None,
        candidate: None,
        run: None,
    }
}

struct Market {
    task: Id,
    team: Id,
    terms: RefereeTerms,
    scout_sub: Id,
    crafter_sub: Id,
}

fn start_market(
    v: &mut Vault,
    place: Place,
    lead: LetIn,
    scout: LetIn,
    crafter: LetIn,
    referee: LetIn,
    title: &str,
) -> Market {
    let created: Created = v.owner(tasks::CREATE, &CreateArgs::line(title), place);
    let task = created.task;
    let terms = RefereeTerms {
        kind: Name::new("referee.suite"),
        rule: "suite/verify".into(),
        digest: format!("digest-{title}"),
        referee: referee.person.0,
        pool: 1_000,
    };
    let started: TeamStarted = v.done_by(
        Some(lead.key),
        verbs::TEAM_START,
        &TeamStartArgs {
            task,
            pattern: "market".into(),
            lead_run: None,
            members: vec![scout.person.0, crafter.person.0],
            referee: Some(terms.clone()),
        },
        place,
    );
    let team = started.team;
    let scout_sub = v
        .done_by::<_, BallotPut>(
            Some(scout.key),
            verbs::TEAM_SUBMIT,
            &SubmitArgs {
                task,
                team,
                result: "candidate-a".into(),
                harness: String::new(),
                model: String::new(),
                bid: Some(10),
            },
            place,
        )
        .ballot;
    let crafter_sub = v
        .done_by::<_, BallotPut>(
            Some(crafter.key),
            verbs::TEAM_SUBMIT,
            &SubmitArgs {
                task,
                team,
                result: "candidate-b".into(),
                harness: String::new(),
                model: String::new(),
                bid: Some(20),
            },
            place,
        )
        .ballot;
    Market {
        task,
        team,
        terms,
        scout_sub,
        crafter_sub,
    }
}

fn assert_override_applied(
    v: &mut Vault,
    place: Place,
    by: Option<LetIn>,
    args: &RecordArgs,
    expected_under: &[Id],
) -> BallotSeen {
    let before = team_get(v, place, args.task, args.team);
    let actor_person = by.map_or_else(|| v.owner_person(), |who| who.person);
    let actor_holder = Holder::person(actor_person);
    let answer = match by {
        Some(who) => v.call_as(&who.key, verbs::TEAM_RECORD, args, place),
        None => v.owner_answer(verbs::TEAM_RECORD, args, place),
    };
    let (bytes, receipt) = done(answer, &verbs::TEAM_RECORD);
    let recorded: Recorded = decode(&bytes);
    assert_eq!(recorded.team, args.team);
    assert_eq!(recorded.pick, before.pick, "override never moves award");
    assert_eq!(recorded.votes, 0);
    assert_eq!(recorded.archived, 0);
    assert!(!recorded.closed, "override never closes market");
    assert_eq!(receipt.word, Some(receipts::OVERRIDE_LOGGED));

    let rows = stored_rows(v);
    let stored: Receipt = rows[&receipt_key(&receipt.id)]
        .read_in_form()
        .expect("stored receipt");
    assert_eq!(stored.call, receipt.call);
    assert_eq!(stored.actor, actor_holder);
    assert_eq!(stored.for_whom, actor_holder);
    assert_eq!(stored.verb, verbs::TEAM_RECORD);
    assert_eq!(stored.end, ReceiptEnd::Applied);
    assert_eq!(stored.word, Some(receipts::OVERRIDE_LOGGED));
    assert_eq!(stored.under, expected_under);
    assert!(stored.proved.is_some());

    let after = team_get(v, place, args.task, args.team);
    assert_eq!(after.pick, before.pick, "award unchanged after override");
    assert_eq!(after.closed, before.closed);
    assert_eq!(after.ballots.len(), before.ballots.len() + 1);
    for prior in &before.ballots {
        assert!(after.ballots.contains(prior));
    }
    let added = after
        .ballots
        .iter()
        .find(|b| !before.ballots.contains(b))
        .expect("one new override ballot")
        .clone();
    assert_eq!(added.sort, BallotSort::Override);
    assert_eq!(added.by, actor_person.0);
    assert_eq!(added.member, args.pick.expect("override names member"));
    assert_eq!(added.score, None);
    assert_eq!(added.charged, None);
    added
}

fn assert_record_refused(
    v: &mut Vault,
    place: Place,
    by: Option<LetIn>,
    args: &RecordArgs,
    expected_word: Name,
) {
    let before = team_get(v, place, args.task, args.team);
    let answer = match by {
        Some(who) => v.call_as(&who.key, verbs::TEAM_RECORD, args, place),
        None => v.owner_answer(verbs::TEAM_RECORD, args, place),
    };
    let refusal = refused(answer);
    assert_eq!(refusal.word, expected_word, "{}", refusal.why);
    assert!(!refusal.why.contains("setting.key."));
    let after = team_get(v, place, args.task, args.team);
    assert_eq!(after, before, "refused call leaves team and ballots intact");
}

fn assert_nested_record(
    v: &mut Vault,
    place: Place,
    by: Option<LetIn>,
    args: &RecordArgs,
    allowed: bool,
) {
    let before = team_get(v, place, args.task, args.team);
    let actor_person = by.map_or_else(|| v.owner_person(), |who| who.person);
    let reply: calling_pack::Called = v.done_by(by.map(|w| w.key), calling_pack::CALL, args, place);
    assert_eq!(reply.verb, verbs::TEAM_RECORD);
    if !allowed {
        assert_eq!(
            reply.refused.as_deref(),
            Some(words::NOT_OF_THE_TEAM.as_str())
        );
        assert!(reply.done.is_none());
        assert_eq!(team_get(v, place, args.task, args.team), before);
        return;
    }
    let bytes = reply.done.expect("ordinary nested lead override succeeds");
    let recorded: Recorded = decode(&bytes);
    assert_eq!(recorded.pick, before.pick);
    assert!(!recorded.closed);
    let after = team_get(v, place, args.task, args.team);
    assert_eq!(after.ballots.len(), before.ballots.len() + 1);
    let added = after
        .ballots
        .iter()
        .find(|b| !before.ballots.contains(b))
        .expect("nested lead override ballot");
    assert_eq!(added.sort, BallotSort::Override);
    assert_eq!(added.by, actor_person.0);
    assert_eq!(added.member, args.pick.unwrap());
}

#[test]
fn owner_key_market() {
    let open_power = verify_declaration();
    let (mut v, project) = open_vault();
    let owner_root = owner_root_grant(&mut v);

    // Actors: lead, two members, referee, eligible non-lead non-referee auditor,
    // distinct non-Owner delegate, and a named agent.
    let lead = v.let_in("Lead", None);
    let mut lead_powers: Vec<Name> = verbs::WRITES.to_vec();
    lead_powers.extend_from_slice(verbs::READS);
    lead_powers.push(calling_pack::CALL);
    let lead_ordinary = give(
        &mut v,
        lead,
        Some(roles::MEMBER),
        &lead_powers,
        Reach::At(project),
    )
    .0;

    let scout = v.let_in("Scout", None);
    give(
        &mut v,
        scout,
        Some(roles::MEMBER),
        &[verbs::TEAM_VOTE, verbs::TEAM_SUBMIT],
        Reach::At(project),
    );
    let crafter = v.let_in("Crafter", None);
    give(
        &mut v,
        crafter,
        Some(roles::MEMBER),
        &[verbs::TEAM_VOTE, verbs::TEAM_SUBMIT],
        Reach::At(project),
    );

    let referee = v.let_in("Ref", None);
    give(
        &mut v,
        referee,
        Some(roles::MEMBER),
        &[verbs::TEAM_RECORD],
        Reach::At(project),
    );

    let auditor = v.let_in("Auditor", None);
    let mut auditor_powers: Vec<Name> = verbs::WRITES.to_vec();
    auditor_powers.extend_from_slice(verbs::READS);
    auditor_powers.push(calling_pack::CALL);
    let auditor_ordinary = give(
        &mut v,
        auditor,
        Some(roles::MEMBER),
        &auditor_powers,
        Reach::At(project),
    )
    .0;

    let delegate = v.let_in("Delegate", None);
    give(
        &mut v,
        delegate,
        Some(roles::MEMBER),
        &[powers::GIVE, open_power.clone()],
        Reach::Vault,
    );

    let market = start_market(&mut v, project, lead, scout, crafter, referee, "market-one");

    // Non-market vote team started by lead: must NEVER open to non-lead overrides.
    let vote_task: Created = v.owner(tasks::CREATE, &CreateArgs::line("vote-task"), project);
    let voter = v.let_in("Voter", None);
    let vote_team: TeamStarted = v.done_by(
        Some(lead.key),
        verbs::TEAM_START,
        &TeamStartArgs {
            task: vote_task.task,
            pattern: "vote".into(),
            lead_run: None,
            members: vec![scout.person.0, crafter.person.0, voter.person.0],
            referee: None,
        },
        project,
    );

    // 1. Owner direct (non-lead, non-referee): succeeds with original identity and no named Grant slot.
    let owner_pick = record_args(market.task, market.team, Some(scout.person.0));
    assert_override_applied(&mut v, project, None, &owner_pick, &[owner_root]);
    // Owner (non-lead) still cannot close the market.
    assert_record_refused(
        &mut v,
        project,
        None,
        &record_args(market.task, market.team, None),
        words::NOT_OF_THE_TEAM,
    );

    // 2. Eligible non-Owner with ordinary power from Owner, no K: closed.
    let auditor_pick = RecordArgs {
        score: Some(950),
        charged: Some(50),
        ..record_args(market.task, market.team, Some(crafter.person.0))
    };
    assert_record_refused(
        &mut v,
        project,
        Some(auditor),
        &auditor_pick,
        words::NOT_OF_THE_TEAM,
    );

    // Sibling key separation: another verb's owner_open key or another pack risky key never opens plan.team.record.
    let sibling_vault = owner_open_key("vault.receipts").expect("sibling key");
    let sibling_plan = pack_work_planning::keys::WIDE_ABOVE;
    give(
        &mut v,
        auditor,
        None,
        &[
            setting_key_power(&sibling_vault).unwrap(),
            setting_key_power(&sibling_plan).unwrap(),
        ],
        Reach::Vault,
    );
    assert_record_refused(
        &mut v,
        project,
        Some(auditor),
        &auditor_pick,
        words::NOT_OF_THE_TEAM,
    );

    // 4. Distinct non-Owner granting setting.key.plan.owner_open.team.record cannot confer Owner authority.
    let indirect = Give::new(
        Holder::person(auditor.person),
        None,
        [open_power.clone()].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, indirect_receipt) = done(
        v.call_signed(&delegate.key, grant::GIVE, &indirect, log_place()),
        &grant::GIVE,
    );
    assert_eq!(indirect_receipt.actor, Holder::person(delegate.person));
    assert_record_refused(
        &mut v,
        project,
        Some(auditor),
        &auditor_pick,
        words::NOT_OF_THE_TEAM,
    );

    // 3. Separate direct Owner Grant naming setting.key.plan.owner_open.team.record opens ONLY picked-member override.
    let opening_grant = give(
        &mut v,
        auditor,
        None,
        std::slice::from_ref(&open_power),
        Reach::Vault,
    );
    assert_override_applied(
        &mut v,
        project,
        Some(auditor),
        &auditor_pick,
        &[auditor_ordinary, opening_grant.0],
    );
    assert_only_original_owner(&mut v);

    // 7. Nested call isolation (K == false): privileged override closed nested for both Grant-holder and Owner,
    // while ordinary nested work by the team's lead still succeeds.
    assert_nested_record(&mut v, project, Some(auditor), &auditor_pick, false);
    assert_nested_record(&mut v, project, None, &owner_pick, false);
    assert_nested_record(
        &mut v,
        project,
        Some(lead),
        &record_args(market.task, market.team, Some(scout.person.0)),
        true,
    );

    // Row-specific boundaries while opening_grant stands:
    // (a) No-pick close stays closed for non-lead even with opening Grant.
    assert_record_refused(
        &mut v,
        project,
        Some(auditor),
        &record_args(market.task, market.team, None),
        words::NOT_OF_THE_TEAM,
    );
    // (b) Non-member pick stays refused even with opening Grant.
    assert_record_refused(
        &mut v,
        project,
        Some(auditor),
        &record_args(market.task, market.team, Some(referee.person.0)),
        words::NOT_OF_THE_TEAM,
    );
    // (c) Non-market vote team stays lead-only even with opening Grant.
    assert_record_refused(
        &mut v,
        project,
        Some(auditor),
        &record_args(vote_task.task, vote_team.team, Some(scout.person.0)),
        words::NOT_OF_THE_TEAM,
    );
    // (d) Referee path stays on referee evidence even when referee holds the opening Grant.
    let ref_opening = give(
        &mut v,
        referee,
        None,
        std::slice::from_ref(&open_power),
        Reach::Vault,
    );
    let ref_verdict = RecordArgs {
        digest: Some(market.terms.digest.clone()),
        candidate: Some(market.scout_sub),
        run: Some(test_id(b"ref-run")),
        score: Some(800),
        charged: Some(10),
        ..record_args(market.task, market.team, Some(scout.person.0))
    };
    assert_record_refused(
        &mut v,
        project,
        Some(referee),
        &ref_verdict,
        words::VERDICT_NOT_PROVED,
    );
    let ref_bad_digest = RecordArgs {
        digest: Some("wrong-digest".into()),
        ..ref_verdict.clone()
    };
    assert_record_refused(
        &mut v,
        project,
        Some(referee),
        &ref_bad_digest,
        words::TEAM_MALFORMED,
    );
    assert_record_refused(
        &mut v,
        project,
        Some(referee),
        &record_args(market.task, market.team, None),
        words::NOT_OF_THE_TEAM,
    );
    take_back(&mut v, ref_opening);

    // (e) Lead path does NOT use or record an opening Grant even if lead also holds one.
    let lead_opening = give(
        &mut v,
        lead,
        None,
        std::slice::from_ref(&open_power),
        Reach::Vault,
    );
    assert_override_applied(
        &mut v,
        project,
        Some(lead),
        &record_args(market.task, market.team, Some(crafter.person.0)),
        &[lead_ordinary],
    );
    take_back(&mut v, lead_opening);

    // (f) Agent eligibility: named agent is eligible for a named opening on market override.
    let agent = v.let_in_agent("Helper", None);
    let machine_id = v.host().gate().machine();
    let named = v.owner_answer(
        machine::NAME_AGENT,
        &(agent.person, machine_id, None::<Id>),
        log_place(),
    );
    v.done_or_confirmed(named, &machine::NAME_AGENT);
    let agent_ordinary = give(
        &mut v,
        agent,
        Some(roles::MEMBER),
        &[verbs::TEAM_RECORD],
        Reach::At(project),
    )
    .0;
    assert_record_refused(
        &mut v,
        project,
        Some(agent),
        &record_args(market.task, market.team, Some(scout.person.0)),
        words::NOT_OF_THE_TEAM,
    );
    let agent_opening = give(
        &mut v,
        agent,
        None,
        std::slice::from_ref(&open_power),
        Reach::Vault,
    );
    assert_override_applied(
        &mut v,
        project,
        Some(agent),
        &record_args(market.task, market.team, Some(scout.person.0)),
        &[agent_ordinary, agent_opening.0],
    );
    take_back(&mut v, agent_opening);
    assert_record_refused(
        &mut v,
        project,
        Some(agent),
        &record_args(market.task, market.team, Some(scout.person.0)),
        words::NOT_OF_THE_TEAM,
    );

    // 5. Owner takes back auditor's Grant once: fresh call closes while ordinary power still stands.
    take_back(&mut v, opening_grant);
    assert_record_refused(
        &mut v,
        project,
        Some(auditor),
        &auditor_pick,
        words::NOT_OF_THE_TEAM,
    );
    // Ordinary power still stands: auditor can read the team and start+override their own market as lead.
    let read_back: TeamSeen = v.done_by(
        Some(auditor.key),
        verbs::TEAM_GET,
        &TeamRef {
            task: market.task,
            team: market.team,
        },
        project,
    );
    assert_eq!(read_back.team, market.team);
    let own_market = start_market(
        &mut v,
        project,
        auditor,
        scout,
        crafter,
        referee,
        "auditor-own",
    );
    assert_override_applied(
        &mut v,
        project,
        Some(auditor),
        &record_args(own_market.task, own_market.team, Some(scout.person.0)),
        &[auditor_ordinary],
    );

    // 6. Change One: Setting K = true opens for eligible caller with Setting basis; K = false closes again.
    set_opening(&mut v, true);
    let setting_basis = owner_open_setting_basis(&KEY);
    assert_override_applied(
        &mut v,
        project,
        Some(auditor),
        &record_args(market.task, market.team, Some(scout.person.0)),
        &[auditor_ordinary, setting_basis],
    );
    // Boundaries still hold under K = true: no-pick close refused, referee still needs proof, lead uses no opening basis.
    assert_record_refused(
        &mut v,
        project,
        Some(auditor),
        &record_args(market.task, market.team, None),
        words::NOT_OF_THE_TEAM,
    );
    assert_record_refused(
        &mut v,
        project,
        Some(referee),
        &ref_verdict,
        words::VERDICT_NOT_PROVED,
    );
    assert_override_applied(
        &mut v,
        project,
        Some(lead),
        &record_args(market.task, market.team, Some(scout.person.0)),
        &[lead_ordinary],
    );
    set_opening(&mut v, false);
    assert_record_refused(
        &mut v,
        project,
        Some(auditor),
        &auditor_pick,
        words::NOT_OF_THE_TEAM,
    );

    // Settled state preservation: lead closes market-one, then overrides by Owner, opened auditor, and lead are refused.
    let close_grant = give(
        &mut v,
        auditor,
        None,
        std::slice::from_ref(&open_power),
        Reach::Vault,
    );
    let (close_bytes, close_receipt) = done(
        v.call_as(
            &lead.key,
            verbs::TEAM_RECORD,
            &record_args(market.task, market.team, None),
            project,
        ),
        &verbs::TEAM_RECORD,
    );
    let closed: Recorded = decode(&close_bytes);
    assert!(closed.closed);
    assert_eq!(closed.pick, None);
    assert_eq!(close_receipt.word, Some(receipts::FINISHED));
    assert_eq!(close_receipt.under, vec![lead_ordinary]);
    for who in [Some(auditor), None, Some(lead)] {
        assert_record_refused(
            &mut v,
            project,
            who,
            &record_args(market.task, market.team, Some(scout.person.0)),
            words::TEAM_FINISHED,
        );
    }

    // Per-overrider cap (`ceilings::OVERRIDES`) on a dedicated market: exhausting auditor's limit
    // refuses auditor with `INPUT_TOO_LARGE` without charging the lead's or Owner's override count.
    let cap_market = start_market(&mut v, project, lead, scout, crafter, referee, "market-cap");
    let cap_pick = record_args(cap_market.task, cap_market.team, Some(scout.person.0));
    for i in 0..ceilings::OVERRIDES {
        let pick_member = if i % 2 == 0 {
            scout.person.0
        } else {
            crafter.person.0
        };
        let args = record_args(cap_market.task, cap_market.team, Some(pick_member));
        let (bytes, receipt) = done(
            v.call_as(&auditor.key, verbs::TEAM_RECORD, &args, project),
            &verbs::TEAM_RECORD,
        );
        let rec: Recorded = decode(&bytes);
        assert!(!rec.closed);
        assert_eq!(rec.pick, None);
        assert_eq!(receipt.word, Some(receipts::OVERRIDE_LOGGED));
        assert_eq!(receipt.under, vec![auditor_ordinary, close_grant.0]);
    }
    let at_cap = team_get(&mut v, project, cap_market.task, cap_market.team);
    assert_eq!(
        at_cap
            .ballots
            .iter()
            .filter(|b| b.sort == BallotSort::Override && b.by == auditor.person.0)
            .count(),
        ceilings::OVERRIDES
    );
    assert_eq!(
        at_cap
            .ballots
            .iter()
            .filter(|b| b.sort == BallotSort::Override && b.by == lead.person.0)
            .count(),
        0
    );
    // Next override by auditor hits per-overrider ceiling.
    assert_record_refused(
        &mut v,
        project,
        Some(auditor),
        &cap_pick,
        words::INPUT_TOO_LARGE,
    );
    // Lead and Owner are unaffected: auditor's cap never charges the lead's or Owner's override count.
    assert_override_applied(&mut v, project, Some(lead), &cap_pick, &[lead_ordinary]);
    assert_override_applied(&mut v, project, None, &cap_pick, &[owner_root]);
    // Keep unused candidate field exercised.
    assert_ne!(market.crafter_sub, market.scout_sub);
    assert_ne!(cap_market.crafter_sub, cap_market.scout_sub);
}

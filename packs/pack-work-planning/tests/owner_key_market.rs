//! Market override authorization for `plan.team.record` via `plan.owner_open.team.record`.

use core_gate::call::opening_key;
use core_gate::core_body::{
    part_a::setting,
    part_b::{grant, machine},
};
use core_gate::words::OPENING_REQUIRED;
use core_gate::{CallAnswer, Receipt, ReceiptEnd, commit::receipt_key};
use core_grant::GrantState;
use core_grant::fold::TakeBack;
use core_grant::words as grant_words;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{
    Give, GrantId, GrantKind, Holder, OwnerAccess, Reach, owner_open_key, owner_open_setting_basis,
    pack_holder, powers, roles,
};
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Value, ValueType};
use core_pack_api::rows::memory::{
    Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, WriteContext,
};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Draft, KindDecl, Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall,
    SettingsInForce,
};
use core_vault::log::log_place;
use pack_tasks::{
    forms::{CreateArgs, Created},
    verbs as tasks,
};
use pack_work_planning::forms::{
    BallotPut, BallotSeen, BallotSort, RecordArgs, Recorded, RefereeTerms, SubmitArgs, TeamRef,
    TeamSeen, TeamStartArgs, TeamStarted,
};
use pack_work_planning::{body, ceilings, declaration, kinds, receipts, verbs, words};
use proofs_host::{
    Build, LetIn, Vault, calling_pack, decode, done, refused, refused_with_receipt,
    setting_key_power,
};
use std::cell::{Cell, RefCell};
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

fn open_vault_with(never_ask: bool) -> (Vault, Place) {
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
    if never_ask {
        v.never_ask_for_reversible_work();
    }
    v.give(
        pack_holder(&calling_pack::PACK),
        None,
        &[powers::READ],
        Reach::Vault,
    );
    let project = v.start_project("market-project", test_id(b"world"));
    (v, project)
}

fn open_vault() -> (Vault, Place) {
    open_vault_with(true)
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
        assert_eq!(reply.refused.as_deref(), Some(OPENING_REQUIRED.as_str()));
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
        OPENING_REQUIRED,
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
        OPENING_REQUIRED,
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
        OPENING_REQUIRED,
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
        OPENING_REQUIRED,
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
        OPENING_REQUIRED,
    );

    // 5. Owner takes back auditor's Grant once: fresh call closes while ordinary power still stands.
    take_back(&mut v, opening_grant);
    assert_record_refused(
        &mut v,
        project,
        Some(auditor),
        &auditor_pick,
        OPENING_REQUIRED,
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
        OPENING_REQUIRED,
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

const EXPECTED_OPENING_WHY: &str = "An Owner opening is required for plan.owner_open.team.record.";
const FAMILY_OVERRIDE_WHY: &str =
    "a market's score comes from its referee; an override is the lead's or requires Owner access";

fn plan_rows(v: &mut Vault) -> BTreeMap<RowKey, Row> {
    stored_rows(v)
        .into_iter()
        .filter(|(k, r)| {
            k.table.as_str().starts_with("plan.") || r.kind.as_str().starts_with("plan.")
        })
        .collect()
}

fn assert_opening_required_refusal(denial: &Refusal) {
    assert_eq!(denial.word, OPENING_REQUIRED);
    assert_eq!(denial.why, EXPECTED_OPENING_WHY);
    assert_eq!(opening_key(denial, &verbs::TEAM_RECORD), Some(KEY));
}

fn assert_refused_receipt_recorded(
    v: &mut Vault,
    receipt: &Receipt,
    expected_actor: Holder,
    expected_word: Name,
    expected_under: Option<&[Id]>,
) {
    assert_eq!(receipt.end, ReceiptEnd::Refused);
    assert_eq!(receipt.word, Some(expected_word.clone()));
    assert_eq!(receipt.actor, expected_actor);
    assert_eq!(receipt.for_whom, expected_actor);
    assert_eq!(receipt.verb, verbs::TEAM_RECORD);
    if let Some(under) = expected_under {
        assert_eq!(receipt.under, under);
    }
    assert!(
        receipt
            .changed
            .iter()
            .all(|k| !k.table.as_str().starts_with("plan.")),
        "refused call must not record any plan.* row changes: {:?}",
        receipt.changed
    );

    let rows = stored_rows(v);
    let stored: Receipt = rows
        .get(&receipt_key(&receipt.id))
        .expect("refused receipt row stored")
        .read_in_form()
        .expect("refused receipt decodes");
    assert_eq!(stored.call, receipt.call);
    assert_eq!(stored.end, ReceiptEnd::Refused);
    assert_eq!(stored.word, Some(expected_word));
    assert_eq!(stored.verb, verbs::TEAM_RECORD);
    assert_eq!(stored.actor, expected_actor);
    assert_eq!(stored.for_whom, expected_actor);
    if let Some(under) = expected_under {
        assert_eq!(stored.under, under);
    }
    assert!(stored.changed.is_empty());
}

struct MapView(BTreeMap<RowKey, Row>);

impl View for MapView {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key).cloned()
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0
            .iter()
            .filter(|(k, _)| &k.table == table && k.key.starts_with(prefix))
            .map(|(k, r)| (k.key.clone(), r.clone()))
            .collect()
    }

    fn seq(&self) -> u64 {
        0
    }
}

struct BatchMemory;

impl MemoryCalls for BatchMemory {
    fn put_record(
        &self,
        _: &dyn View,
        _: &KindDecl,
        _: &WriteContext,
        _: NewRecord,
    ) -> Result<(RecordId, Batch), Refusal> {
        unreachable!("not called by team_record")
    }
    fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
        unreachable!("not called by market_record")
    }
    fn read_row(&self, _: &dyn View, _: &RowKey) -> Option<Row> {
        None
    }
    fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
        Vec::new()
    }
    fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
        Vec::new()
    }
    fn put_table_row(
        &self,
        _: &dyn View,
        _: &KindDecl,
        _: &WriteContext,
        row: Draft,
        _: &[RowKey],
    ) -> Result<Batch, Refusal> {
        Ok(Batch::new().put(row))
    }
}

/// Minimal no-Gate `CoreCalls` bench inheriting default `owner_access` (`Closed`) and
/// default `deny_opening` (returns family refusal verbatim without arming anything).
struct NoGateCore {
    memory: BatchMemory,
}

impl CoreCalls for NoGateCore {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        unreachable!("not called by market_record")
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        unreachable!("not called by market_record")
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!("not called by market_record")
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!("not called by market_record")
    }
    fn memory(&self) -> &dyn MemoryCalls {
        &self.memory
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
}

struct SpyCore {
    memory: BatchMemory,
    access: OwnerAccess,
    owner_access_calls: Cell<usize>,
    deny_calls: RefCell<Vec<Refusal>>,
}

impl SpyCore {
    fn new(access: OwnerAccess) -> Self {
        Self {
            memory: BatchMemory,
            access,
            owner_access_calls: Cell::new(0),
            deny_calls: RefCell::new(Vec::new()),
        }
    }
}

impl CoreCalls for SpyCore {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        unreachable!("not called by market_record")
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        unreachable!("not called by market_record")
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!("not called by market_record")
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!("not called by market_record")
    }
    fn memory(&self) -> &dyn MemoryCalls {
        &self.memory
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn owner_access(&self) -> OwnerAccess {
        self.owner_access_calls
            .set(self.owner_access_calls.get() + 1);
        self.access
    }
    fn deny_opening(&self, family: Refusal) -> Refusal {
        self.deny_calls.borrow_mut().push(family.clone());
        family
    }
}

fn bench_cx(who: LetIn, place: Place, label: &[u8]) -> ActContext {
    let holder = Holder::person(who.person);
    ActContext {
        actor: holder,
        for_whom: holder,
        place,
        settings: SettingsInForce::default(),
        at: Moment(1_000),
        act: test_id(label),
        scope: ScopeValue::nothing(who.person.0, Moment(1_000)),
    }
}

fn bench_input(args: &RecordArgs) -> Vec<u8> {
    ActInput {
        args: postcard::to_allocvec(args).expect("record args encode"),
        ..ActInput::default()
    }
    .encode()
}

#[test]
fn opening_signal_market() {
    let open_power = verify_declaration();

    // 1. Late form with no wait in the way: open market + valid member pick + direct closed caller.
    let (mut v, project) = open_vault_with(true);

    let lead = v.let_in("Lead", None);
    let mut lead_powers: Vec<Name> = verbs::WRITES.to_vec();
    lead_powers.extend_from_slice(verbs::READS);
    give(
        &mut v,
        lead,
        Some(roles::MEMBER),
        &lead_powers,
        Reach::At(project),
    );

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

    let caller = v.let_in("DirectCaller", None);
    let caller_ordinary = give(
        &mut v,
        caller,
        Some(roles::MEMBER),
        &[verbs::TEAM_RECORD, verbs::TEAM_GET],
        Reach::At(project),
    )
    .0;

    let market = start_market(
        &mut v,
        project,
        lead,
        scout,
        crafter,
        referee,
        "signal-open",
    );
    let before_team = team_get(&mut v, project, market.task, market.team);
    let before_plan_rows = plan_rows(&mut v);
    assert_eq!(before_team.pick, None);
    assert!(!before_team.closed);
    assert_eq!(
        before_team
            .ballots
            .iter()
            .filter(|b| b.sort == BallotSort::Override)
            .count(),
        0
    );

    let override_args = RecordArgs {
        score: Some(900),
        charged: Some(25),
        ..record_args(market.task, market.team, Some(scout.person.0))
    };
    let (denial, receipt) =
        refused_with_receipt(v.call_as(&caller.key, verbs::TEAM_RECORD, &override_args, project));
    assert_opening_required_refusal(&denial);
    let receipt = receipt.expect("refused receipt recorded");
    assert_refused_receipt_recorded(
        &mut v,
        &receipt,
        Holder::person(caller.person),
        OPENING_REQUIRED,
        Some(&[caller_ordinary]),
    );
    assert_eq!(
        team_get(&mut v, project, market.task, market.team),
        before_team,
        "closed direct override leaves team, ballots, and award intact"
    );
    assert_eq!(
        plan_rows(&mut v),
        before_plan_rows,
        "closed direct override writes zero plan.* rows"
    );
    assert_eq!(
        stored_rows(&mut v)
            .keys()
            .filter(|k| k.table == kinds::BALLOT)
            .count(),
        before_plan_rows
            .keys()
            .filter(|k| k.table == kinds::BALLOT)
            .count(),
        "closed direct override writes zero plan.ballot rows"
    );

    // 2. Independent refusal controls while K is closed: every unrelated arm keeps its own word.
    // 2a. Non-member / invalid pick (same word plan.not_of_the_team, NEVER gate.opening_required).
    for non_member in [referee.person.0, caller.person.0, test_id(b"stranger")] {
        let (bad_member, bad_rec) = refused_with_receipt(v.call_as(
            &caller.key,
            verbs::TEAM_RECORD,
            &record_args(market.task, market.team, Some(non_member)),
            project,
        ));
        assert_eq!(
            bad_member.word,
            words::NOT_OF_THE_TEAM,
            "{}",
            bad_member.why
        );
        assert_eq!(opening_key(&bad_member, &verbs::TEAM_RECORD), None);
        assert_refused_receipt_recorded(
            &mut v,
            &bad_rec.expect("non-member refused receipt"),
            Holder::person(caller.person),
            words::NOT_OF_THE_TEAM,
            Some(&[caller_ordinary]),
        );
    }
    assert_eq!(
        team_get(&mut v, project, market.task, market.team),
        before_team
    );
    assert_eq!(plan_rows(&mut v), before_plan_rows);

    // 2b. No-pick close (`pick: None`) by non-lead caller (same word plan.not_of_the_team).
    let (close_refusal, close_rec) = refused_with_receipt(v.call_as(
        &caller.key,
        verbs::TEAM_RECORD,
        &record_args(market.task, market.team, None),
        project,
    ));
    assert_eq!(
        close_refusal.word,
        words::NOT_OF_THE_TEAM,
        "{}",
        close_refusal.why
    );
    assert_eq!(opening_key(&close_refusal, &verbs::TEAM_RECORD), None);
    assert_refused_receipt_recorded(
        &mut v,
        &close_rec.expect("no-pick close refused receipt"),
        Holder::person(caller.person),
        words::NOT_OF_THE_TEAM,
        Some(&[caller_ordinary]),
    );
    assert_eq!(
        team_get(&mut v, project, market.task, market.team),
        before_team
    );
    assert_eq!(plan_rows(&mut v), before_plan_rows);

    // 2c. Non-market vote team (same word plan.not_of_the_team, NEVER gate.opening_required).
    let vote_task: Created = v.owner(tasks::CREATE, &CreateArgs::line("signal-vote"), project);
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
    let before_vote_rows = plan_rows(&mut v);
    let (vote_refusal, vote_rec) = refused_with_receipt(v.call_as(
        &caller.key,
        verbs::TEAM_RECORD,
        &record_args(vote_task.task, vote_team.team, Some(scout.person.0)),
        project,
    ));
    assert_eq!(
        vote_refusal.word,
        words::NOT_OF_THE_TEAM,
        "{}",
        vote_refusal.why
    );
    assert_eq!(opening_key(&vote_refusal, &verbs::TEAM_RECORD), None);
    assert_refused_receipt_recorded(
        &mut v,
        &vote_rec.expect("vote team refused receipt"),
        Holder::person(caller.person),
        words::NOT_OF_THE_TEAM,
        Some(&[caller_ordinary]),
    );
    assert_eq!(plan_rows(&mut v), before_vote_rows);

    // 2d. Settled market (`plan.team_finished`, NEVER gate.opening_required while K is closed).
    let settled_market = start_market(
        &mut v,
        project,
        lead,
        scout,
        crafter,
        referee,
        "signal-settled",
    );
    let (closed_bytes, _) = done(
        v.call_as(
            &lead.key,
            verbs::TEAM_RECORD,
            &record_args(settled_market.task, settled_market.team, None),
            project,
        ),
        &verbs::TEAM_RECORD,
    );
    assert!(decode::<Recorded>(&closed_bytes).closed);
    let before_settled_team = team_get(&mut v, project, settled_market.task, settled_market.team);
    let before_settled_rows = plan_rows(&mut v);
    let (settled_refusal, settled_rec) = refused_with_receipt(v.call_as(
        &caller.key,
        verbs::TEAM_RECORD,
        &record_args(
            settled_market.task,
            settled_market.team,
            Some(scout.person.0),
        ),
        project,
    ));
    assert_eq!(
        settled_refusal.word,
        words::TEAM_FINISHED,
        "{}",
        settled_refusal.why
    );
    assert_eq!(opening_key(&settled_refusal, &verbs::TEAM_RECORD), None);
    assert_refused_receipt_recorded(
        &mut v,
        &settled_rec.expect("settled market refused receipt"),
        Holder::person(caller.person),
        words::TEAM_FINISHED,
        Some(&[caller_ordinary]),
    );
    assert_eq!(
        team_get(&mut v, project, settled_market.task, settled_market.team),
        before_settled_team
    );
    assert_eq!(plan_rows(&mut v), before_settled_rows);

    // 2e. Missing team and missing ordinary power keep their own refusal words while K is closed.
    let (no_team, _) = refused_with_receipt(v.call_as(
        &caller.key,
        verbs::TEAM_RECORD,
        &record_args(market.task, test_id(b"no-such-team"), Some(scout.person.0)),
        project,
    ));
    assert_eq!(no_team.word, words::NO_SUCH_TEAM);
    assert_eq!(opening_key(&no_team, &verbs::TEAM_RECORD), None);

    let unpowered = v.let_in("Unpowered", None);
    give(
        &mut v,
        unpowered,
        Some(roles::MEMBER),
        &[verbs::TEAM_GET],
        Reach::At(project),
    );
    let missing_power =
        refused(v.call_as(&unpowered.key, verbs::TEAM_RECORD, &override_args, project));
    assert_eq!(missing_power.word, grant_words::MISSING_POWER);
    assert_eq!(opening_key(&missing_power, &verbs::TEAM_RECORD), None);

    // 3. Late form under a policy that asks: stays held first, then ends in gate.opening_required + K
    // after the ask's go with nothing written; and an opened caller still waits under the ask policy.
    let (mut v_ask, ask_project) = open_vault_with(false);

    let ask_lead = v_ask.let_in("AskLead", None);
    give(
        &mut v_ask,
        ask_lead,
        Some(roles::MEMBER),
        &lead_powers,
        Reach::At(ask_project),
    );
    let ask_scout = v_ask.let_in("AskScout", None);
    give(
        &mut v_ask,
        ask_scout,
        Some(roles::MEMBER),
        &[verbs::TEAM_VOTE, verbs::TEAM_SUBMIT],
        Reach::At(ask_project),
    );
    let ask_crafter = v_ask.let_in("AskCrafter", None);
    give(
        &mut v_ask,
        ask_crafter,
        Some(roles::MEMBER),
        &[verbs::TEAM_VOTE, verbs::TEAM_SUBMIT],
        Reach::At(ask_project),
    );
    let ask_ref = v_ask.let_in("AskRef", None);
    give(
        &mut v_ask,
        ask_ref,
        Some(roles::MEMBER),
        &[verbs::TEAM_RECORD],
        Reach::At(ask_project),
    );

    let ask_market = start_market(
        &mut v_ask,
        ask_project,
        ask_lead,
        ask_scout,
        ask_crafter,
        ask_ref,
        "signal-ask",
    );

    // The Owner's row -> Check-in asks before this caller's REVERSIBLE_WORK.
    let ask_caller = v_ask.let_in("AskCaller", None);
    let ask_ordinary = give(
        &mut v_ask,
        ask_caller,
        None,
        &[verbs::TEAM_RECORD, verbs::TEAM_GET, powers::READ],
        Reach::At(ask_project),
    )
    .0;
    v_ask.always_ask_for_reversible_work_of(ask_caller.person);

    let before_ask_team = team_get(&mut v_ask, ask_project, ask_market.task, ask_market.team);
    let before_ask_rows = plan_rows(&mut v_ask);
    let ask_pick = record_args(ask_market.task, ask_market.team, Some(ask_scout.person.0));

    // 3a. Closed caller under ask policy: first answer stays held; post-go ends in gate.opening_required + K.
    let held_answer = v_ask.call_as(&ask_caller.key, verbs::TEAM_RECORD, &ask_pick, ask_project);
    let CallAnswer::Held {
        held,
        receipt: held_rec,
    } = held_answer
    else {
        panic!("closed caller under ask policy must stay held on first answer: {held_answer:?}");
    };
    assert_eq!(
        team_get(&mut v_ask, ask_project, ask_market.task, ask_market.team),
        before_ask_team
    );
    assert_eq!(plan_rows(&mut v_ask), before_ask_rows);

    v_ask.answer_the_ask_of(held);
    let (resumed_receipts, resumed_refusals) = v_ask.ticks_and_refusals(8);
    assert_eq!(resumed_refusals.len(), 1);
    assert_opening_required_refusal(&resumed_refusals[0]);
    let matching_refused: Vec<_> = resumed_receipts
        .iter()
        .filter(|r| r.call == held_rec.call && r.end == ReceiptEnd::Refused)
        .collect();
    assert_eq!(matching_refused.len(), 1);
    assert_refused_receipt_recorded(
        &mut v_ask,
        matching_refused[0],
        Holder::person(ask_caller.person),
        OPENING_REQUIRED,
        Some(&[ask_ordinary]),
    );
    assert_eq!(
        team_get(&mut v_ask, ask_project, ask_market.task, ask_market.team),
        before_ask_team,
        "resumed closed call writes zero ballot/override/award"
    );
    assert_eq!(
        plan_rows(&mut v_ask),
        before_ask_rows,
        "resumed closed call writes zero plan.* rows"
    );

    // 3b. Opened caller (named Owner Grant) still waits under the ask policy, then logs override after go.
    let ask_opening = give(
        &mut v_ask,
        ask_caller,
        None,
        std::slice::from_ref(&open_power),
        Reach::Vault,
    );
    let opened_answer = v_ask.call_as(&ask_caller.key, verbs::TEAM_RECORD, &ask_pick, ask_project);
    let CallAnswer::Held {
        held: opened_held,
        receipt: opened_held_rec,
    } = opened_answer
    else {
        panic!("opened caller must still wait under an ask policy: {opened_answer:?}");
    };
    assert_eq!(
        team_get(&mut v_ask, ask_project, ask_market.task, ask_market.team),
        before_ask_team,
        "nothing written while opened caller waits on ask"
    );

    v_ask.answer_the_ask_of(opened_held);
    let (opened_receipts, opened_refusals) = v_ask.ticks_and_refusals(8);
    assert!(
        opened_refusals.is_empty(),
        "unexpected refusals for opened caller: {opened_refusals:?}"
    );
    let applied: Vec<_> = opened_receipts
        .iter()
        .filter(|r| r.call == opened_held_rec.call && r.end == ReceiptEnd::Applied)
        .collect();
    assert_eq!(applied.len(), 1);
    assert_eq!(applied[0].word, Some(receipts::OVERRIDE_LOGGED));
    assert_eq!(applied[0].under, vec![ask_ordinary, ask_opening.0]);
    let after_opened = team_get(&mut v_ask, ask_project, ask_market.task, ask_market.team);
    assert_eq!(after_opened.pick, None, "override never moves award");
    assert!(!after_opened.closed, "override never closes market");
    let logged: Vec<_> = after_opened
        .ballots
        .iter()
        .filter(|b| b.sort == BallotSort::Override && b.by == ask_caller.person.0)
        .collect();
    assert_eq!(logged.len(), 1);
    assert_eq!(logged[0].member, ask_scout.person.0);
    assert_eq!((logged[0].score, logged[0].charged), (None, None));

    // 4. No-Gate bench returns the family's old word (`plan.not_of_the_team`) and only the
    // override decision signals `deny_opening`.
    let plan_body = body();
    let snap = MapView(stored_rows(&mut v));
    let caller_cx = bench_cx(caller, project, b"bench-caller");
    let override_input = bench_input(&override_args);

    // 4a. Default CoreCalls::deny_opening (no Gate) returns plan.not_of_the_team verbatim.
    let no_gate = NoGateCore {
        memory: BatchMemory,
    };
    let raw_err = plan_body
        .call(
            &verbs::TEAM_RECORD,
            &caller_cx,
            &snap,
            &override_input,
            &no_gate,
        )
        .expect_err("no-Gate bench refuses closed caller");
    assert_eq!(raw_err.word, words::NOT_OF_THE_TEAM);
    assert_eq!(raw_err.why, FAMILY_OVERRIDE_WHY);
    assert_eq!(opening_key(&raw_err, &verbs::TEAM_RECORD), None);

    // 4b. Spy CoreCalls: override arm checks owner_access once and signals deny_opening with exact family refusal.
    let closed_spy = SpyCore::new(OwnerAccess::Closed);
    let spy_err = plan_body
        .call(
            &verbs::TEAM_RECORD,
            &caller_cx,
            &snap,
            &override_input,
            &closed_spy,
        )
        .expect_err("spy closed bench refuses");
    assert_eq!(spy_err, raw_err);
    assert_eq!(closed_spy.owner_access_calls.get(), 1);
    assert_eq!(closed_spy.deny_calls.borrow().as_slice(), &[raw_err]);

    // 4c. Independent refusal arms on the bench NEVER call owner_access or deny_opening.
    let control_cases = [
        (
            "no-pick close",
            record_args(market.task, market.team, None),
            words::NOT_OF_THE_TEAM,
        ),
        (
            "non-member pick",
            record_args(market.task, market.team, Some(referee.person.0)),
            words::NOT_OF_THE_TEAM,
        ),
        (
            "settled market",
            record_args(
                settled_market.task,
                settled_market.team,
                Some(scout.person.0),
            ),
            words::TEAM_FINISHED,
        ),
        (
            "non-market vote team",
            record_args(vote_task.task, vote_team.team, Some(scout.person.0)),
            words::NOT_OF_THE_TEAM,
        ),
    ];
    for (label, args, expected_word) in control_cases {
        let spy = SpyCore::new(OwnerAccess::Closed);
        let err = plan_body
            .call(
                &verbs::TEAM_RECORD,
                &caller_cx,
                &snap,
                &bench_input(&args),
                &spy,
            )
            .expect_err(label);
        assert_eq!(err.word, expected_word, "{label}: {}", err.why);
        assert_eq!(
            spy.owner_access_calls.get(),
            0,
            "{label} must not probe owner_access"
        );
        assert!(
            spy.deny_calls.borrow().is_empty(),
            "{label} must never call deny_opening"
        );
    }

    // 4d. Lead and opened caller on the bench never call deny_opening.
    let lead_cx = bench_cx(lead, project, b"bench-lead");
    let lead_spy = SpyCore::new(OwnerAccess::Closed);
    let lead_ans = plan_body
        .call(
            &verbs::TEAM_RECORD,
            &lead_cx,
            &snap,
            &override_input,
            &lead_spy,
        )
        .expect("lead override succeeds on bench");
    assert_eq!(lead_ans.ends_in, Some(receipts::OVERRIDE_LOGGED));
    assert_eq!(lead_spy.owner_access_calls.get(), 0);
    assert!(lead_spy.deny_calls.borrow().is_empty());

    let referee_cx = bench_cx(referee, project, b"bench-referee");
    let referee_spy = SpyCore::new(OwnerAccess::Closed);
    let referee_err = plan_body
        .call(
            &verbs::TEAM_RECORD,
            &referee_cx,
            &snap,
            &override_input,
            &referee_spy,
        )
        .expect_err("referee without fixed digest is refused on referee path");
    assert_eq!(referee_err.word, words::TEAM_MALFORMED);
    assert_eq!(referee_spy.owner_access_calls.get(), 0);
    assert!(referee_spy.deny_calls.borrow().is_empty());

    let open_spy = SpyCore::new(OwnerAccess::Direct);
    let open_ans = plan_body
        .call(
            &verbs::TEAM_RECORD,
            &caller_cx,
            &snap,
            &override_input,
            &open_spy,
        )
        .expect("opened override succeeds on bench");
    assert_eq!(open_ans.ends_in, Some(receipts::OVERRIDE_LOGGED));
    assert_eq!(open_spy.owner_access_calls.get(), 1);
    assert!(open_spy.deny_calls.borrow().is_empty());

    assert_ne!(market.crafter_sub, market.scout_sub);
    assert_ne!(settled_market.crafter_sub, settled_market.scout_sub);
    assert_ne!(ask_market.crafter_sub, ask_market.scout_sub);
}

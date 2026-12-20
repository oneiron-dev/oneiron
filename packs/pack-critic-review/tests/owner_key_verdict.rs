//! An opening lets a human judge settle a triage, not sign as the Owner.

#[rustfmt::skip]
#[path = "critic_review/fixtures.rs"]
mod fixtures;

use core_gate::core_body::part_a::{
    memory::{PUT_RECORD, PutRecordInput},
    setting,
};
use core_gate::core_body::part_b::{grant, line, machine::NAME_AGENT};
use core_gate::kinds::TABLE_RECEIPT;
use core_gate::{Receipt, ReceiptEnd};
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantId, GrantKind, GrantState, Holder, Reach};
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{owner_open_key, owner_open_setting_basis, powers, roles};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{Source, TABLE_RECORD};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::RowKey;
use core_vault::log::log_place;
use pack_critic_review::forms::{
    Anchor, CriticAsked, GetArgs, OutcomeArgs, OutcomeBody, OutcomeRecorded, OwnerVerdictArgs,
    ReviewArgs, ReviewSeen, ReviewStarted, Scoring, TriageArgs, Triaged,
};
use pack_critic_review::verbs::OUTCOME_OWNER_VERDICT as VERDICT;
use pack_critic_review::{body, declaration, keys, kinds, others, receipts, verbs, words};
use proofs_host::{
    Build, LetIn, Vault, calling_pack, decode, done, refused, refused_with_receipt,
    setting_key_power,
};

const KEY: Name = Name::new("critic.owner_open.outcome.owner_verdict");
const TEST: Purpose = Purpose::new("critic.tests");

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"review"]))
}

fn open() -> Vault {
    let d = declaration();
    assert_eq!(owner_open_key(VERDICT.as_str()), Some(KEY));
    let original = [
        keys::EXPLORE,
        keys::OUTCOME_NEEDS_ANCHOR,
        keys::REF_BYTES_MAX,
        keys::ID_BYTES_MAX,
        keys::FLAW_KIND_BYTES_MAX,
        keys::LENS_BYTES_MAX,
        keys::EDIT_BYTES_MAX,
    ];
    assert_eq!(d.keys.len(), original.len() + 1);
    for name in original {
        assert!(d.keys.iter().any(|k| k.name == name));
    }
    let expected = KeyDecl::new(
        KEY,
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::FalseIsStricter,
    )
    .at(&[PlaceKind::Vault])
    .risky();
    assert!(d.keys.contains(&expected));
    let power = setting_key_power(&KEY).unwrap();
    assert!(!d.grant_asked.powers.contains(&power));
    for role in &d.words.role_presets {
        assert!(!role.powers.contains(&power));
        assert!(!role.powers.contains(&VERDICT));
    }

    let (caller, relay) = calling_pack::calling(VERDICT);
    let mut v = Vault::open(
        Build::default()
            .with_pack(fixtures::dispatch(), fixtures::DispatchBody::new())
            .with_pack(d.clone(), body())
            .with_pack(caller.clone(), relay),
    );
    v.install(&fixtures::dispatch());
    v.install(&d);
    v.install(&caller);
    v.never_ask_for_reversible_work();
    v
}

fn review(v: &mut Vault) -> Id {
    let work = PutRecordInput {
        kind: TABLE_RECORD,
        text: "Finished report".into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: vec![],
        origin: b"report".to_vec(),
    };
    let put = ActInput {
        place: Some(home()),
        args: postcard::to_allocvec(&work).unwrap(),
        ..ActInput::default()
    };
    let subject = decode(&done(v.owner_frame(PUT_RECORD, put, home()), &PUT_RECORD).0);
    let spec = LineSpec {
        payer: v.owner_person().0,
        unit: Unit::new(UnitClass::Credit, others::UNIT_MICRO_USD),
        place: home(),
        issuer: None,
    };
    let payer: LineId = v.owner(line::OPEN, &spec, log_place());
    let args = ReviewArgs {
        subject,
        critics: vec![CriticAsked {
            definition: Id::of(TEST, &[b"critic"]),
            lens: "accuracy".into(),
            hard_check: false,
        }],
        prompt: "report-check".into(),
    };
    let frame = ActInput {
        place: Some(home()),
        args: postcard::to_allocvec(&args).unwrap(),
        payer: Some(payer.0),
        amount: Some(1000),
        ..ActInput::default()
    };
    let started: ReviewStarted = decode(
        &done(
            v.owner_frame(verbs::REVIEW_RUN, frame, home()),
            &verbs::REVIEW_RUN,
        )
        .0,
    );
    started.review
}

fn fresh(v: &mut Vault, review: Id, held: bool) -> OwnerVerdictArgs {
    let t: Triaged = v.owner(verbs::TRIAGE_MAKE, &TriageArgs { review }, home());
    OwnerVerdictArgs {
        review,
        triage: t.triage,
        held,
    }
}

fn outcomes(v: &mut Vault, review: Id) -> Vec<(Id, OutcomeBody)> {
    let seen: ReviewSeen = v.owner(verbs::GET, &GetArgs { review }, home());
    seen.outcomes
}

fn give(v: &mut Vault, who: LetIn, role: Option<Name>, powers: &[Name]) -> GrantId {
    let args = Give::new(
        Holder::person(who.person),
        role,
        powers.iter().cloned().collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, receipt) = done(
        v.owner_answer(grant::GIVE, &args, log_place()),
        &grant::GIVE,
    );
    GrantId::of(&[&receipt.acts[0].0.to_stored()])
}

fn ordinary(v: &mut Vault, who: LetIn) -> Id {
    give(
        v,
        who,
        Some(roles::MEMBER),
        &[
            VERDICT,
            verbs::OUTCOME_RECORD,
            powers::READ,
            calling_pack::CALL,
        ],
    )
    .0
}

fn closed(v: &mut Vault, who: LetIn, ordinary: Id, args: OwnerVerdictArgs) {
    let before = outcomes(v, args.review);
    let (denial, receipt) = refused_with_receipt(v.call_signed(&who.key, VERDICT, &args, home()));
    assert_eq!(denial.word, words::NOT_THE_OWNER);
    let receipt = receipt.unwrap();
    assert_eq!(receipt.end, ReceiptEnd::Refused);
    assert_eq!(receipt.under, [ordinary]);
    assert_eq!(outcomes(v, args.review), before);
}

fn boundaries(v: &mut Vault, judge: LetIn, agent: LetIn, args: OwnerVerdictArgs) {
    let before = outcomes(v, args.review);
    let record = OutcomeArgs {
        review: args.review,
        triage: args.triage,
        held: args.held,
        anchor: Some(Anchor::OwnerVerdict { by: judge.person.0 }),
    };
    let forged = v.call_signed(&judge.key, verbs::OUTCOME_RECORD, &record, home());
    assert_eq!(refused(forged).word, words::INPUT_UNREADABLE);
    let elsewhere = Place::whole_world(Id::of(TEST, &[b"elsewhere"]));
    let misplaced = v.call_signed(&judge.key, VERDICT, &args, elsewhere);
    assert_eq!(refused(misplaced).word, words::NO_SUCH_REVIEW);
    let automated = v.call_signed(&agent.key, VERDICT, &args, home());
    assert_eq!(refused(automated).word, words::NOT_A_PERSON);
    let nested = v.call_signed(&judge.key, calling_pack::CALL, &args, home());
    let (bytes, outer) = done(nested, &calling_pack::CALL);
    assert_eq!(outer.under.len(), 1);
    let called: calling_pack::Called = decode(&bytes);
    assert_eq!(called.verb, VERDICT);
    assert_eq!(called.done, None);
    assert_eq!(
        called.refused.as_deref(),
        Some(words::NOT_THE_OWNER.as_str())
    );
    assert_eq!(outcomes(v, args.review), before);
}

fn settle(v: &mut Vault, who: Option<LetIn>, under: &[Id], args: OwnerVerdictArgs) {
    let before = outcomes(v, args.review);
    let (by, answer) = match who {
        Some(judge) => (
            judge.person.0,
            v.call_signed(&judge.key, VERDICT, &args, home()),
        ),
        None => (v.owner_person().0, v.owner_answer(VERDICT, &args, home())),
    };
    let (output, receipt) = done(answer, &VERDICT);
    let anchor = Some(Anchor::OwnerVerdict { by });
    let settled = postcard::to_allocvec(&(args.held, &anchor)).unwrap();
    let outcome = Id::of(
        Purpose::new("critic.outcome.id"),
        &[&args.triage.to_stored(), &settled],
    );
    assert_eq!(
        output,
        postcard::to_allocvec(&OutcomeRecorded {
            outcome,
            anchored: true
        })
        .unwrap()
    );
    let expected = OutcomeBody {
        review: args.review,
        triage: args.triage,
        held: args.held,
        anchor,
        by,
        scoring: Scoring::Scores,
    };
    let key = RowKey::new(
        kinds::OUTCOME,
        [
            args.review.to_stored().as_slice(),
            b"/",
            &outcome.to_stored(),
        ]
        .concat(),
    );
    assert!(receipt.changed.contains(&key));
    let rows: std::collections::BTreeMap<_, _> = v.stored_rows().into_iter().collect();
    v.reopen();
    let row = &rows[&key];
    assert_eq!(row.place, home());
    assert_eq!(row.stamp.who, by);
    assert_eq!(row.stamp.basis, receipt.id.0);
    assert_eq!(row.read_in_form::<OutcomeBody>().unwrap(), expected);
    let head = RowKey::by_id(TABLE_RECEIPT, receipt.id.0);
    let stored: Receipt = rows[&head].read_in_form().unwrap();
    assert_eq!(
        stored,
        Receipt {
            changed: vec![],
            ..receipt
        }
    );
    assert_eq!(stored.actor, Holder::person(by));
    assert_eq!(stored.for_whom, stored.actor);
    assert_eq!(stored.verb, VERDICT);
    assert_eq!(stored.end, ReceiptEnd::Applied);
    assert_eq!(stored.word, Some(receipts::ANCHORED));
    assert_eq!(stored.outer, None);
    assert!(stored.proved.is_some());
    assert_eq!(stored.under, under);
    let after = outcomes(v, args.review);
    assert_eq!(after.len(), before.len() + 1);
    assert!(before.iter().all(|(id, _)| *id != outcome));
    assert!(after.contains(&(outcome, expected)));
    assert!(before.iter().all(|prior| after.contains(prior)));
}

fn set(v: &mut Vault, open: bool) {
    let answer = v.set(None, KEY, Value::Bool(open));
    v.done_or_confirmed(answer, &setting::SET);
}

#[test]
fn owner_key_verdict() {
    let mut v = open();
    let owner = Holder::person(v.owner_person());
    let shown: grant::Shown = v.owner(grant::SHOW, &(), log_place());
    let (root, _) = shown
        .grants
        .iter()
        .find(|(g, state)| {
            g.holder == owner && g.role == Some(roles::OWNER) && *state == GrantState::Standing
        })
        .unwrap();
    let judge = v.let_in("Judge", None);
    let power = ordinary(&mut v, judge);
    let review = review(&mut v);
    let first = fresh(&mut v, review, true);
    closed(&mut v, judge, power, first);

    let sibling = owner_open_key("vault.receipts").unwrap();
    give(&mut v, judge, None, &[setting_key_power(&sibling).unwrap()]);
    closed(&mut v, judge, power, first);

    // A different member really gives the right key, but cannot confer Owner authority.
    let key = setting_key_power(&KEY).unwrap();
    let giver = v.let_in("Reviewer", None);
    give(
        &mut v,
        giver,
        Some(roles::MEMBER),
        &[powers::GIVE, key.clone()],
    );
    let pass = Give::new(
        Holder::person(judge.person),
        None,
        [key.clone()].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, passed) = done(
        v.call_signed(&giver.key, grant::GIVE, &pass, log_place()),
        &grant::GIVE,
    );
    assert_eq!(passed.actor, Holder::person(giver.person));
    closed(&mut v, judge, power, first);

    let agent = v.let_in_agent("Analyst", None);
    let machine = v.host().gate().machine();
    let name = v.owner_answer(
        NAME_AGENT,
        &(agent.person.0, machine, None::<Id>),
        log_place(),
    );
    v.done_or_confirmed(name, &NAME_AGENT);
    ordinary(&mut v, agent);
    give(&mut v, agent, None, &[key.clone()]);

    // Same triage and held value: only the identity in the anchor distinguishes these settlements.
    let opened = |v: &mut Vault, args, opening| {
        boundaries(v, judge, agent, args);
        for (who, under) in [(Some(judge), vec![power, opening]), (None, vec![root.id.0])] {
            settle(v, who, &under, args);
        }
    };
    let named = give(&mut v, judge, None, &[key]);
    opened(&mut v, first, named.0);
    let taken = v.owner_answer(grant::TAKE_BACK, &TakeBack { grant: named }, log_place());
    v.done_or_confirmed(taken, &grant::TAKE_BACK);
    let second = fresh(&mut v, review, false);
    closed(&mut v, judge, power, second);

    set(&mut v, true);
    opened(&mut v, second, owner_open_setting_basis(&KEY));
    set(&mut v, false);
    let last = fresh(&mut v, review, true);
    closed(&mut v, judge, power, last);
}

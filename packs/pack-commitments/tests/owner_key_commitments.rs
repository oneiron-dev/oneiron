//! A promise is tied to a task by the one who owes it, by the one it is owed to, or, for an obligation of the
//! Owner's, by whom he opened the verb to (`commitments.owner_open.*`).

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::schedule::DAY_MS;
use core_pack_api::rows::scope::{Moment, Place};
use pack_commitments::forms::*;
use pack_commitments::{body, declaration, verbs, words};
use pack_tasks::forms::{CreateArgs, Created};
use pack_tasks::verbs as tasks;
use proofs_host::openings::{Openings, opening_of, plain};
use proofs_host::{Build, Vault, refused};

fn id(label: &str) -> Id {
    Id::of(Purpose::new("commitments.party_test"), &[label.as_bytes()])
}

fn place() -> Place {
    Place::whole_world(id("work"))
}

fn task(v: &mut Vault, n: u32) -> Option<Id> {
    let line = CreateArgs::line(&format!("Deliver the tools {n}"));
    Some(v.owner::<_, Created>(tasks::CREATE, &line, place()).task)
}

/// A promise of `kind` between two persons who are not here, tied to `task`.
fn promise(kind: PartyKind, task: Option<Id>, n: u32) -> MakeArgs {
    MakeArgs {
        promise: Promise {
            obligor: Party {
                kind,
                entity: id("debtor"),
            },
            counterpart: id("creditor"),
            content: Content {
                text: format!("Return the loaned tools {n}"),
                payload_ref: None,
            },
            schedule: Some(Schedule::Once {
                due: Moment(30 * DAY_MS),
            }),
            strength: Strength::Commitment,
            stated: Stated::Open,
            birth: Birth {
                kind: BirthKind::SurfaceAction,
                reference: "tool loan".into(),
            },
            lead_seconds: None,
        },
        task,
        born_from: vec![],
        extracted: false,
    }
}

const ORDINARY: [Name; 4] = [verbs::GET, tasks::GET, powers::READ, powers::WORK];

#[test]
fn owner_key_commitments() {
    Openings::of(declaration(), body())
        .beside(pack_tasks::declaration(), pack_tasks::body())
        .ordinary(&ORDINARY, place())
        .verb(verbs::MAKE, words::NOT_A_PARTY, |v, n| {
            let task = task(v, n);
            plain(&promise(PartyKind::Owner, task, n))
        })
        .verb(verbs::LINK, words::NOT_A_PARTY, |v, n| {
            let untied = promise(PartyKind::Owner, None, n);
            let made: Made = v.owner(verbs::MAKE, &untied, place());
            plain(&LinkArgs {
                promise: made.promise,
                task: task(v, n),
            })
        })
        .hold();
}

/// The parties need no opening, and a party's word alone keeps nothing; the opening reaches the Owner's obligations alone; and what an agent makes under
/// it stays a proposal.
#[test]
fn the_parties_tie_their_own_promise_and_an_opening_ties_only_the_owners() {
    let mut v = Vault::open(
        Build::default()
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(declaration(), body()),
    );
    v.install(&pack_tasks::declaration());
    v.install(&declaration());
    v.never_ask_for_reversible_work();
    let task = task(&mut v, 0);
    let who = v.let_in("Borrower", None);
    let agent = v.let_in_agent("Courier", None);
    v.name_agent(agent.person);
    let mut own = ORDINARY.to_vec();
    own.extend([verbs::MAKE, verbs::KEEP]);
    v.give(Holder::person(who.person), None, &own, Reach::Vault);

    let mut owed_to_me = promise(PartyKind::ThirdParty, task, 1);
    owed_to_me.promise.counterpart = who.person.0;
    let mut owed_by_me = promise(PartyKind::Owner, task, 2);
    owed_by_me.promise.obligor.entity = who.person.0;
    for mine in [owed_to_me, owed_by_me] {
        let made: Made = v.done_by(Some(who.key), verbs::MAKE, &mine, place());
        let keep = KeepArgs {
            promise: made.promise,
            occurrence: made.occurrence.unwrap(),
            reference: None,
        };
        let answer = v.call_as(&who.key, verbs::KEEP, &keep, place());
        assert_eq!(refused(answer).word, words::NO_EVIDENCE);
    }

    own.push(opening_of(&verbs::MAKE));
    for person in [who.person, agent.person] {
        v.give(Holder::person(person), None, &own, Reach::Vault);
    }
    for kind in [PartyKind::Agent, PartyKind::ThirdParty] {
        let answer = v.call_as(&who.key, verbs::MAKE, &promise(kind, task, 3), place());
        assert_eq!(refused(answer).word, words::NOT_A_PARTY);
    }
    let owners = promise(PartyKind::Owner, task, 4);
    let made: Made = v.done_by(Some(agent.key), verbs::MAKE, &owners, place());
    let ask = PromiseRef {
        promise: made.promise,
    };
    assert!(
        v.owner::<_, PromiseSeen>(verbs::GET, &ask, place())
            .proposal
    );
    let untie = LinkArgs {
        promise: made.promise,
        task: None,
    };
    let answer = v.owner_answer(verbs::LINK, &untie, place());
    assert_eq!(refused(answer).word, words::NOT_OPEN);
}

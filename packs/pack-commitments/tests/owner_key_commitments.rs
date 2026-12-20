//! A task can be linked by either party or, for an Owner obligation only, by
//! the caller the Gate admits for this particular write.
use core_gate::core_body::{part_a::setting, part_b::machine};
use core_gate::{CallAnswer, Receipt, ReceiptEnd, commit::receipt_key};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{
    Give, GrantId, GrantKind, Holder, Reach, owner_open_setting_basis, pack_holder, powers, roles,
};
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Value, ValueType};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey};
use core_vault::log::log_place;
use pack_commitments::forms::{
    Birth, BirthKind, Content, KeepArgs, LinkArgs, Made, MakeArgs, Moved, Occurrences, Party,
    PartyKind, Promise, PromiseRef, PromiseSeen, ReleaseArgs, Schedule, StateRow, Stated, Strength,
};
use pack_commitments::{declaration, kinds, receipts, verbs, words};
use pack_tasks::{
    forms::{CreateArgs, Created},
    verbs as tasks,
};
use proofs_host::{Build, LetIn, Vault, calling_pack, decode, done, refused, setting_key_power};
use serde::Serialize;
use std::collections::BTreeMap;

fn id(label: &[u8]) -> Id {
    Id::of(Purpose::new("commitments.party_test"), &[label])
}

fn place() -> Place {
    Place::whole_world(id(b"work"))
}

fn check_key(key: &Name) -> Name {
    let d = declaration();
    let mut matching = d.keys.iter().filter(|k| k.name == *key);
    let k = matching.next().expect("declared opening");
    assert!(matching.next().is_none());
    assert_eq!(k.value_type, ValueType::Bool);
    assert_eq!(k.default, Value::Bool(false));
    assert_eq!(k.strictest, Value::Bool(false));
    assert_eq!(k.rule, CompareRule::FalseIsStricter);
    assert_eq!(k.set_by, SetBy::Risky);
    assert_eq!(k.places, [PlaceKind::Vault]);
    assert_eq!(
        d.keys.iter().filter(|k| k.set_by == SetBy::Risky).count(),
        2
    );
    let power = setting_key_power(key).unwrap();
    assert!(!d.grant_asked.powers.contains(&power));
    assert!(
        d.words
            .role_presets
            .iter()
            .all(|role| !role.powers.contains(&power))
    );
    power
}

fn vault(verb: Name) -> Vault {
    let (caller, body) = calling_pack::calling(verb);
    let build = Build::default()
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(declaration(), pack_commitments::body())
        .with_pack(caller.clone(), body);
    let mut v = Vault::open(build);
    v.install(&pack_tasks::declaration());
    v.install(&declaration());
    v.install(&caller);
    v.never_ask_for_reversible_work();
    v.give(
        pack_holder(&calling_pack::PACK),
        None,
        &[powers::READ, powers::WORK, tasks::GET],
        Reach::Vault,
    );
    v
}

fn give(v: &mut Vault, to: LetIn, role: Option<Name>, powers: &[Name]) -> GrantId {
    let args = Give::new(
        Holder::person(to.person),
        role,
        powers.iter().cloned().collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let (_, receipt) = done(
        v.owner_answer(powers::GIVE, &args, log_place()),
        &powers::GIVE,
    );
    GrantId::of(&[&receipt.acts[0].0.to_stored()])
}

fn ordinary(v: &mut Vault, to: LetIn) -> Id {
    give(
        v,
        to,
        Some(roles::MEMBER),
        &[
            verbs::MAKE,
            verbs::LINK,
            verbs::GET,
            verbs::KEEP,
            verbs::RELEASE,
            tasks::GET,
            powers::READ,
            powers::WORK,
            calling_pack::CALL,
        ],
    )
    .0
}

fn give_indirectly(v: &mut Vault, to: LetIn, power: Name) {
    let other = v.let_in("Intermediary", None);
    v.give(
        Holder::person(other.person),
        Some(roles::MEMBER),
        &[powers::GIVE, power.clone()],
        Reach::Vault,
    );
    let args = Give::new(
        Holder::person(to.person),
        None,
        [power].into(),
        Reach::Vault,
        GrantKind::Ordinary,
    );
    let answer = v.call_signed(&other.key, powers::GIVE, &args, log_place());
    v.done_or_confirmed(answer, &powers::GIVE);
}

fn set(v: &mut Vault, key: &Name, open: bool) {
    let owner = Holder::person(v.owner_person());
    let answer = v.set(None, key.clone(), Value::Bool(open));
    // The Gate can apply the Owner's own signed change directly or ask for confirmation.
    if let CallAnswer::Done { receipt, .. } = &answer {
        assert_eq!(receipt.actor, owner);
        assert_eq!(receipt.for_whom, owner);
        assert!(receipt.proved.is_some());
        assert!(!receipt.acts.is_empty());
    }
    v.done_or_confirmed(answer, &setting::SET);
}

fn stored(v: &mut Vault) -> BTreeMap<RowKey, Row> {
    let rows = v.stored_rows();
    v.reopen();
    rows.into_iter().collect()
}

fn commitments(v: &mut Vault) -> BTreeMap<RowKey, Row> {
    stored(v)
        .into_iter()
        .filter(|(_, r)| r.kind == kinds::PROMISE || r.kind == kinds::STATE)
        .collect()
}

fn get(v: &mut Vault, promise: Id) -> PromiseSeen {
    v.owner(verbs::GET, &PromiseRef { promise }, place())
}

/// A fresh target for every trial. Link changes an existing, unlinked promise;
/// make must create the same pair of rows with the task already in place.
#[derive(Serialize)]
#[serde(untagged)]
enum Write {
    Make(MakeArgs),
    Link(LinkArgs),
}

fn prepare(v: &mut Vault, verb: &Name, args: &MakeArgs) -> Write {
    if *verb == verbs::MAKE {
        return Write::Make(args.clone());
    }
    assert_eq!(*verb, verbs::LINK);
    let seed = MakeArgs {
        task: None,
        ..args.clone()
    };
    let made: Made = v.owner(verbs::MAKE, &seed, place());
    Write::Link(LinkArgs {
        promise: made.promise,
        task: args.task,
    })
}

fn denied(v: &mut Vault, who: LetIn, verb: &Name, args: &MakeArgs, word: Name) {
    let write = prepare(v, verb, args);
    let before = commitments(v);
    assert_eq!(
        refused(v.call_as(&who.key, verb.clone(), &write, place())).word,
        word
    );
    assert_eq!(commitments(v), before);
}

fn nested(v: &mut Vault, who: LetIn, verb: &Name, args: &MakeArgs, allowed: bool) {
    let write = prepare(v, verb, args);
    let before = commitments(v);
    let reply: calling_pack::Called = v.done_by(Some(who.key), calling_pack::CALL, &write, place());
    assert_eq!(reply.verb, *verb);
    if !allowed {
        assert_eq!(reply.refused.as_deref(), Some(words::NOT_A_PARTY.as_str()));
        assert!(reply.done.is_none());
        assert_eq!(commitments(v), before);
        return;
    }
    let out = reply.done.expect("ordinary nested party write");
    let promise = match write {
        Write::Make(_) => decode::<Made>(&out).promise,
        Write::Link(link) => link.promise,
    };
    assert_eq!(get(v, promise).task, args.task);
}

fn applied(
    v: &mut Vault,
    by: Option<LetIn>,
    verb: &Name,
    args: &MakeArgs,
    under: &[Id],
    proposal: bool,
) -> Id {
    let write = prepare(v, verb, args);
    let owner = v.owner_person();
    let actor = Holder::person(by.map_or(owner, |who| who.person));
    let before = commitments(v);
    let answer = match by {
        Some(who) => v.call_as(&who.key, verb.clone(), &write, place()),
        None => v.owner_answer(verb.clone(), &write, place()),
    };
    let (out, receipt) = done(answer, verb);
    let rows = stored(v);
    let head: Receipt = rows[&receipt_key(&receipt.id)].read_in_form().unwrap();
    assert_eq!(head.call, receipt.call);
    assert_eq!(head.actor, actor);
    assert_eq!(head.for_whom, actor);
    assert_eq!(head.verb, *verb);
    assert_eq!(head.end, ReceiptEnd::Applied);
    assert_eq!(head.under, under);
    assert!(head.proved.is_some());
    let state = if proposal {
        Stated::NotYetOpen
    } else {
        Stated::Open
    };
    let task = args.task;
    let (promise, writer, added) = match write {
        Write::Make(_) => {
            assert_eq!(head.word, Some(receipts::MADE));
            let made: Made = decode(&out);
            assert_eq!(made.occurrence.is_none(), proposal);
            (made.promise, actor.id, 2)
        }
        Write::Link(link) => {
            assert_eq!(head.word, None);
            let promise = link.promise;
            assert_eq!(
                decode::<Moved>(&out),
                Moved {
                    promise,
                    state,
                    task
                }
            );
            (promise, owner.0, 0)
        }
    };
    let count = rows
        .values()
        .filter(|r| r.kind == kinds::PROMISE || r.kind == kinds::STATE)
        .count();
    assert_eq!(count, before.len() + added);
    assert_eq!(rows[&record_key(RecordId(promise))].stamp.who, writer);
    let key = RowKey::new(
        kinds::STATE,
        [promise.to_stored().as_slice(), b"/s"].concat(),
    );
    assert_eq!(rows[&key].stamp.who, actor.id);
    let row: StateRow = rows[&key].read_in_form().unwrap();
    assert_eq!((row.state, row.task, row.replaced_by), (state, task, None));
    assert_eq!(
        get(v, promise),
        PromiseSeen {
            promise,
            value: args.promise.clone(),
            state,
            task,
            replaced_by: None,
            proposal
        }
    );
    promise
}

fn terms(v: &Vault, task: Id) -> MakeArgs {
    let promise = Promise {
        obligor: Party {
            kind: PartyKind::Owner,
            entity: id(b"another debtor"),
        },
        counterpart: id(b"creditor"),
        content: Content {
            text: "Return the loaned tools".into(),
            payload_ref: None,
        },
        schedule: Some(Schedule::Once {
            due: Moment(v.now() + 2 * core_pack_api::decls::schedule::DAY_MS),
        }),
        strength: Strength::Commitment,
        stated: Stated::Open,
        birth: Birth {
            kind: BirthKind::SurfaceAction,
            reference: "tool loan".into(),
        },
        lead_seconds: None,
    };
    MakeArgs {
        promise,
        task: Some(task),
        born_from: vec![],
        extracted: false,
    }
}

fn agent_case(v: &mut Vault, verb: &Name, args: &MakeArgs, power: Name) {
    let agent = v.let_in_agent("Courier", None);
    let named = (agent.person, v.host().gate().machine(), None::<Id>);
    let answer = v.owner_answer(machine::NAME_AGENT, &named, log_place());
    v.done_or_confirmed(answer, &machine::NAME_AGENT);
    let base = ordinary(v, agent);
    let grant = give(v, agent, None, &[power]);
    let proposal = *verb == verbs::MAKE;
    let promise = applied(v, Some(agent), verb, args, &[base, grant.0], proposal);
    if proposal {
        let link = LinkArgs {
            promise,
            task: None,
        };
        assert_eq!(
            refused(v.owner_answer(verbs::LINK, &link, place())).word,
            words::NOT_OPEN
        );
    }
}

fn boundaries(v: &mut Vault, who: LetIn, verb: &Name, args: &MakeArgs, promise: Id) {
    let mut other = args.clone();
    for kind in [PartyKind::Agent, PartyKind::ThirdParty] {
        other.promise.obligor.kind = kind;
        denied(v, who, verb, &other, words::NOT_A_PARTY);
    }
    let invalid = MakeArgs {
        task: Some(id(b"missing")),
        ..args.clone()
    };
    denied(v, who, verb, &invalid, words::NOT_A_TASK);
    let release = ReleaseArgs {
        promise,
        word: None,
    };
    assert_eq!(
        refused(v.call_as(&who.key, verbs::RELEASE, &release, place())).word,
        words::NO_EVIDENCE
    );
    let slots: Occurrences = v.owner(verbs::OCCURRENCES, &PromiseRef { promise }, place());
    let keep = KeepArgs {
        promise,
        occurrence: slots.occurrences[0].occurrence,
        reference: None,
    };
    assert_eq!(
        refused(v.call_as(&who.key, verbs::KEEP, &keep, place())).word,
        words::NO_EVIDENCE
    );
    assert_eq!(get(v, promise).state, Stated::Open);
}

#[test]
fn owner_key_commitments() {
    for (verb, sibling, key) in [
        (
            verbs::MAKE,
            verbs::LINK,
            Name::new("commitments.owner_open.make"),
        ),
        (
            verbs::LINK,
            verbs::MAKE,
            Name::new("commitments.owner_open.link"),
        ),
    ] {
        let power = check_key(&key);
        let mut v = vault(verb.clone());
        let who = v.let_in("Borrower", None);
        let base = ordinary(&mut v, who);
        let create = CreateArgs {
            assignee: Some(who.person.0),
            ..CreateArgs::line("Deliver the tools")
        };
        let (out, owner) = done(
            v.owner_answer(tasks::CREATE, &create, place()),
            &tasks::CREATE,
        );
        let args = terms(&v, decode::<Created>(&out).task);
        assert_eq!(owner.under.len(), 1);
        applied(&mut v, None, &verb, &args, &owner.under, false);
        denied(&mut v, who, &verb, &args, words::NOT_A_PARTY);
        give_indirectly(&mut v, who, power.clone());
        denied(&mut v, who, &verb, &args, words::NOT_A_PARTY);

        let mut party = args.clone();
        party.promise.counterpart = who.person.0;
        applied(&mut v, Some(who), &verb, &party, &[base], false);
        let opening = give(&mut v, who, None, std::slice::from_ref(&power));
        let promise = applied(&mut v, Some(who), &verb, &args, &[base, opening.0], false);
        denied(&mut v, who, &sibling, &args, words::NOT_A_PARTY);
        nested(&mut v, who, &verb, &args, false);
        nested(&mut v, who, &verb, &party, true);
        boundaries(&mut v, who, &verb, &args, promise);

        // An ordinary right must not use the opening even while it stands.
        let plain = MakeArgs {
            task: None,
            ..args.clone()
        };
        applied(&mut v, Some(who), &verbs::MAKE, &plain, &[base], false);
        let answer = v.owner_answer(powers::TAKE_BACK, &(opening,), log_place());
        v.done_or_confirmed(answer, &powers::TAKE_BACK);
        denied(&mut v, who, &verb, &args, words::NOT_A_PARTY);
        let mut debtor = args.clone();
        debtor.promise.obligor.entity = who.person.0;
        applied(&mut v, Some(who), &verb, &debtor, &[base], false);

        set(&mut v, &key, true);
        applied(
            &mut v,
            Some(who),
            &verb,
            &args,
            &[base, owner_open_setting_basis(&key)],
            false,
        );
        denied(&mut v, who, &sibling, &args, words::NOT_A_PARTY);
        applied(&mut v, Some(who), &verb, &party, &[base], false);
        set(&mut v, &key, false);
        denied(&mut v, who, &verb, &args, words::NOT_A_PARTY);
        agent_case(&mut v, &verb, &args, power);
    }
}

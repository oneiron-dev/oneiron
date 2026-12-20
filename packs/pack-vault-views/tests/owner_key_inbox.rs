//! An inbox opening changes whose marks the caller can read, not whose rows they can see.
use core_gate::commit::read_receipt;
use core_gate::core_body::part_a::setting;
use core_gate::core_body::part_b::{grant, machine::NAME_AGENT};
use core_gate::{Receipt, ReceiptEnd};
use core_grant::fold::{Give, TakeBack};
use core_grant::{GrantId, GrantKind, GrantState, Holder, Reach};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{
    owner_open_key, owner_open_setting_basis, pack_holder, powers, roles,
};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use core_vault::log::log_place;
use pack_vault_views::forms::{
    ActivityAddArgs, ActivityAdded, AgentInboxArgs, Exception, ItemSort, Mark, MarkArgs, ViewGroup,
    ViewItem, ViewPage,
};
use pack_vault_views::{body, declaration, keys, kinds, purposes, verbs, words};
use proofs_host::{
    Build, LetIn, Vault, calling_pack, decode, done, refused, refused_with_receipt,
    setting_key_power,
};
use proofs_test_client as notes;
use std::collections::BTreeMap;

const KEY: Name = Name::new("views.owner_open.agent_inbox");
const TEST: Purpose = Purpose::new("views.inbox_test");

fn place() -> Place {
    Place::whole_world(Id::of(TEST, &[b"garden"]))
}

fn installed() -> Vault {
    let d = declaration();
    assert_eq!(owner_open_key(verbs::AGENT_INBOX.as_str()), Some(KEY));
    assert_eq!(d.keys.len(), 5);
    for name in [
        keys::NEEDS_YOU_SHOW,
        keys::PAGE_DEFAULT,
        keys::SCAN_WINDOW,
        keys::SECTION_REASON_BYTES,
    ] {
        assert!(d.keys.iter().any(|key| key.name == name));
    }
    let opening = KeyDecl::new(
        KEY,
        Value::Bool(false),
        Value::Bool(false),
        CompareRule::FalseIsStricter,
    )
    .at(&[PlaceKind::Vault])
    .risky();
    assert!(d.keys.contains(&opening));
    let power = setting_key_power(&KEY).unwrap();
    assert!(!d.grant_asked.powers.contains(&power));
    assert!(
        d.words
            .role_presets
            .iter()
            .all(|r| !r.powers.contains(&power))
    );

    let (caller, relay) = calling_pack::calling(verbs::AGENT_INBOX);
    let mut v = Vault::open(
        Build::default()
            .with_pack(notes::declaration(), notes::body())
            .with_pack(d.clone(), body())
            .with_pack(caller.clone(), relay),
    );
    v.install(&notes::declaration());
    v.install(&d);
    v.install(&caller);
    v.give(
        pack_holder(&calling_pack::PACK),
        None,
        &[powers::READ],
        Reach::Vault,
    );
    v.never_ask_for_reversible_work();
    v
}

fn grant_to(user: LetIn, role: Option<Name>, powers: &[Name]) -> Give {
    Give::new(
        Holder::person(user.person),
        role,
        powers.iter().cloned().collect(),
        Reach::Vault,
        GrantKind::Ordinary,
    )
}

fn give(v: &mut Vault, user: LetIn, role: Option<Name>, powers: &[Name]) -> GrantId {
    let args = grant_to(user, role, powers);
    let (_, receipt) = done(
        v.owner_answer(grant::GIVE, &args, log_place()),
        &grant::GIVE,
    );
    GrantId::of(&[&receipt.acts[0].0.to_stored()])
}

fn owner_grant(v: &mut Vault) -> Id {
    let shown: grant::Shown = v.owner(grant::SHOW, &(), log_place());
    let mut owners = shown
        .grants
        .iter()
        .filter(|(g, state)| g.role == Some(roles::OWNER) && *state == GrantState::Standing);
    let (grant, _) = owners.next().unwrap();
    assert_eq!(grant.holder, Holder::person(v.owner_person()));
    assert!(owners.next().is_none());
    grant.id.0
}

fn close_and_read_rows(v: &mut Vault) -> BTreeMap<RowKey, Row> {
    v.stored_rows()
        .into_iter()
        .filter(|(key, _)| key.table == kinds::ACTIVITY_ITEM || key.table == kinds::MARK)
        .collect()
}

fn group(source: &RowKey) -> Id {
    Id::of(
        purposes::GROUP,
        &[source.table.as_str().as_bytes(), &source.key],
    )
}

fn add(v: &mut Vault, source: &RowKey, event: &str, concerns: &[Id]) -> RowKey {
    let args = ActivityAddArgs {
        about: source.clone(),
        what: Name::new("notes.note_written"),
        event: Id::of(TEST, &[event.as_bytes()]),
        line: event.into(),
        concerns: concerns.to_vec(),
    };
    let added: ActivityAdded = v.owner(verbs::ACTIVITY_ADD, &args, place());
    assert!(added.written);
    added.item
}

fn mark(reader: LetIn, item: &RowKey, mark: Mark) -> MarkArgs {
    MarkArgs {
        reader: reader.person.0,
        item: item.clone(),
        mark,
        until: None,
    }
}

fn inbox(reader: LetIn) -> AgentInboxArgs {
    AgentInboxArgs {
        agent: reader.person.0,
        page: Some(1),
        after: None,
    }
}

struct Pages {
    target: Vec<(AgentInboxArgs, ViewPage)>,
    own: ViewPage,
    rows: BTreeMap<RowKey, Row>,
}

fn pages(v: &mut Vault, caller: LetIn, target: LetIn, empty: LetIn) -> Pages {
    // Choose sources in scan order before adding events, so hidden rows follow a full last page.
    let mut sources = ["Seeds", "Tools", "Trees", "Beds", "Paths"].map(|text| {
        let put: notes::forms::PutOutput = v.owner(
            notes::verbs::PUT,
            &notes::forms::PutArgs { text: text.into() },
            place(),
        );
        record_key(RecordId(put.note))
    });
    sources.sort_by_key(|key| group(key).to_stored());
    let [first, second, third, fourth, fifth] = sources;
    let both = [v.owner_person().0, caller.person.0, target.person.0];
    let seen = add(v, &first, "seen by target", &both);
    let plain = add(v, &first, "same thread", &both);
    let last = add(v, &second, "last visible", &both);
    let hidden = add(v, &third, "done by target", &both);
    add(v, &fourth, "not delivered to target", &both[..2]);
    add(v, &fifth, "not delivered to caller", &[target.person.0]);
    for (user, item, state) in [
        (target, &seen, Mark::Seen),
        (target, &hidden, Mark::Done),
        (caller, &seen, Mark::Done),
        (caller, &last, Mark::Seen),
    ] {
        let answer = v.call_signed(&user.key, verbs::MARK, &mark(user, item, state), place());
        v.done_or_confirmed(answer, &verbs::MARK);
    }
    let rows = close_and_read_rows(v);
    v.reopen();
    let item = |key: &RowKey, mark| ViewItem {
        key: key.clone(),
        sort: ItemSort::Activity,
        exception: Exception::None,
        at: rows[key].stamp.when,
        mark,
        verbs: vec![verbs::MARK],
    };
    let a = ViewGroup {
        group: group(&first),
        items: vec![item(&plain, None), item(&seen, Some(Mark::Seen))],
    };
    let b = ViewGroup {
        group: group(&second),
        items: vec![item(&last, None)],
    };
    let next = Some(seen.max(plain.clone()));
    let target = vec![
        (
            inbox(target),
            ViewPage {
                groups: vec![a.clone()],
                next: next.clone(),
            },
        ),
        (
            AgentInboxArgs {
                after: next,
                ..inbox(target)
            },
            ViewPage {
                groups: vec![b.clone()],
                next: None,
            },
        ),
        (
            AgentInboxArgs {
                page: None,
                ..inbox(target)
            },
            ViewPage {
                groups: vec![b, a],
                next: None,
            },
        ),
        (inbox(empty), ViewPage::default()),
    ];
    let own = ViewPage {
        groups: vec![ViewGroup {
            group: group(&first),
            items: vec![item(&plain, None)],
        }],
        next: Some(plain),
    };
    Pages { target, own, rows }
}

fn read(
    v: &mut Vault,
    who: Option<LetIn>,
    args: &AgentInboxArgs,
    expected: Option<&ViewPage>,
    under: &[Id],
) -> Receipt {
    let (actor, answer) = match who {
        None => (
            v.owner_person(),
            v.owner_answer(verbs::AGENT_INBOX, args, place()),
        ),
        Some(user) => (
            user.person,
            v.call_as(&user.key, verbs::AGENT_INBOX, args, place()),
        ),
    };
    let receipt = if let Some(page) = expected {
        let (bytes, receipt) = done(answer, &verbs::AGENT_INBOX);
        assert_eq!(decode::<ViewPage>(&bytes), *page);
        assert_eq!(bytes, postcard::to_allocvec(page).unwrap());
        assert_eq!(receipt.end, ReceiptEnd::Applied);
        assert_eq!(receipt.word, None);
        receipt
    } else {
        let (denial, receipt) = refused_with_receipt(answer);
        assert_eq!(
            denial,
            Refusal::new(
                words::NOT_YOUR_MARK,
                "an inbox is read by its own reader, and another reader's by the Owner alone"
            )
        );
        let receipt = receipt.unwrap();
        assert_eq!(receipt.end, ReceiptEnd::Refused);
        assert_eq!(receipt.word, Some(words::NOT_YOUR_MARK));
        receipt
    };
    assert_eq!(receipt.actor, Holder::person(actor));
    assert_eq!(receipt.for_whom, receipt.actor);
    assert_eq!(receipt.verb, verbs::AGENT_INBOX);
    assert_eq!(receipt.under, under);
    assert!(receipt.proved.is_some());
    assert!(receipt.acts.is_empty());
    receipt
}

fn nested(v: &mut Vault, caller: LetIn, ordinary: Id, pages: &Pages) {
    for (args, expected) in [
        (&inbox(caller), Some(&pages.own)),
        (&pages.target[0].0, None),
    ] {
        let answer = v.call_signed(&caller.key, calling_pack::CALL, args, place());
        let (output, outer) = done(answer, &calling_pack::CALL);
        assert_eq!(outer.under, [ordinary]);
        let inner: calling_pack::Called = decode(&output);
        assert_eq!(inner.verb, verbs::AGENT_INBOX);
        assert_eq!(
            inner.done,
            expected.map(|page| postcard::to_allocvec(page).unwrap())
        );
        assert_eq!(
            inner.refused,
            expected.is_none().then(|| words::NOT_YOUR_MARK.to_string())
        );
    }
}

fn check_access(v: &mut Vault, caller: LetIn, ordinary: Id, pages: &Pages, opening: Option<Id>) {
    // Self uses the ordinary Grant only, even with the opening in force.
    let own = read(
        v,
        Some(caller),
        &inbox(caller),
        Some(&pages.own),
        &[ordinary],
    );
    let mut receipts = vec![own];
    let under: Vec<_> = std::iter::once(ordinary).chain(opening).collect();
    for (args, page) in &pages.target {
        let receipt = read(v, Some(caller), args, opening.map(|_| page), &under);
        assert_eq!(receipt.proved, receipts[0].proved);
        receipts.push(receipt);
    }
    let (args, page) = &pages.target[0];
    let zero = AgentInboxArgs {
        page: Some(0),
        ..args.clone()
    };
    let denial = refused(v.call_as(&caller.key, verbs::AGENT_INBOX, &zero, place()));
    assert_eq!(
        denial.word,
        if opening.is_some() {
            words::PAGE_ZERO
        } else {
            words::NOT_YOUR_MARK
        }
    );
    if opening.is_some() {
        nested(v, caller, ordinary, pages);
        let other = MarkArgs {
            reader: args.agent,
            item: page.groups[0].items[0].key.clone(),
            mark: Mark::Done,
            until: None,
        };
        assert_eq!(
            refused(v.call_as(&caller.key, verbs::MARK, &other, place())).word,
            words::NOT_YOUR_MARK
        );
    }
    assert_eq!(close_and_read_rows(v), pages.rows);
    let view = v.machine.closed_store().snapshot();
    for receipt in receipts {
        assert_eq!(read_receipt(&view, &receipt.id), Some(receipt));
    }
    v.reopen();
}

#[test]
fn owner_key_inbox() {
    let mut v = installed();
    let root = owner_grant(&mut v);
    let caller = v.let_in("Gardener", None);
    let target = v.let_in_agent("Sprout", None);
    let machine = v.host().gate().machine();
    let named = v.owner_answer(
        NAME_AGENT,
        &(target.person, machine, None::<Id>),
        log_place(),
    );
    v.done_or_confirmed(named, &NAME_AGENT);
    let giver = v.let_in("Curator", None);
    let powers = [
        verbs::AGENT_INBOX,
        verbs::MARK,
        powers::READ,
        calling_pack::CALL,
    ];
    let ordinary = give(&mut v, caller, Some(roles::MEMBER), &powers).0;
    let agent_base = give(&mut v, target, Some(roles::MEMBER), &powers).0;
    let pages = pages(&mut v, caller, target, giver);
    for (args, expected) in &pages.target {
        read(&mut v, None, args, Some(expected), &[root]);
    }
    let check = |v: &mut Vault, opening| check_access(v, caller, ordinary, &pages, opening);
    check(&mut v, None);

    // Neither another verb's opening nor a non-Owner's onward grant opens this one.
    let sibling = owner_open_key("vault.receipts").unwrap();
    give(
        &mut v,
        caller,
        None,
        &[setting_key_power(&sibling).unwrap()],
    );
    let power = setting_key_power(&KEY).unwrap();
    give(
        &mut v,
        giver,
        Some(roles::MEMBER),
        &[powers::GIVE, power.clone()],
    );
    let pass = grant_to(caller, None, std::slice::from_ref(&power));
    let (_, given) = done(
        v.call_signed(&giver.key, grant::GIVE, &pass, log_place()),
        &grant::GIVE,
    );
    assert_eq!(given.actor, Holder::person(giver.person));
    check(&mut v, None);

    let grant = give(&mut v, caller, None, std::slice::from_ref(&power));
    check(&mut v, Some(grant.0));
    read(&mut v, Some(target), &inbox(caller), None, &[agent_base]);
    let taken = v.owner_answer(grant::TAKE_BACK, &TakeBack { grant }, log_place());
    v.done_or_confirmed(taken, &grant::TAKE_BACK);
    check(&mut v, None);

    for open in [true, false] {
        let answer = v.set(None, KEY, Value::Bool(open));
        v.done_or_confirmed(answer, &setting::SET);
        check(&mut v, open.then(|| owner_open_setting_basis(&KEY)));
    }

    // A named agent can also use a direct opening, without becoming an Owner.
    let agent_grant = give(&mut v, target, None, &[power]);
    read(
        &mut v,
        Some(target),
        &inbox(caller),
        Some(&pages.own),
        &[agent_base, agent_grant.0],
    );
    assert_eq!(owner_grant(&mut v), root);
    assert_eq!(close_and_read_rows(&mut v), pages.rows);
}

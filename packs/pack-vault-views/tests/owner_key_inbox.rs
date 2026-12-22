//! An inbox opening changes whose marks the caller can read, not whose rows they can see.

use core_grant::{Holder, Reach};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{owner_open_key, powers, roles};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_vault_views::forms::{
    ActivityAddArgs, ActivityAdded, AgentInboxArgs, Mark, MarkArgs, ViewPage,
};
use pack_vault_views::{body, declaration, verbs, words};
use proofs_host::openings::{Openings, plain};
use proofs_host::{LetIn, Vault, decode, done, refused, setting_key_power};
use proofs_test_client as notes;
use std::cell::OnceCell;
use std::collections::BTreeSet;
use std::rc::Rc;

const TEST: Purpose = Purpose::new("views.inbox_test");

type Lines = BTreeSet<(RowKey, Option<Mark>)>;

fn place() -> Place {
    Place::whole_world(Id::of(TEST, &[b"garden"]))
}

fn add(v: &mut Vault, event: &str, concerns: &[Id]) -> RowKey {
    let text = event.into();
    let put: notes::forms::PutOutput =
        v.owner(notes::verbs::PUT, &notes::forms::PutArgs { text }, place());
    let args = ActivityAddArgs {
        about: record_key(RecordId(put.note)),
        what: Name::new("notes.note_written"),
        event: Id::of(TEST, &[event.as_bytes()]),
        line: event.into(),
        concerns: concerns.to_vec(),
    };
    v.owner::<_, ActivityAdded>(verbs::ACTIVITY_ADD, &args, place())
        .item
}

fn mark(reader: Id, item: &RowKey, mark: Mark) -> MarkArgs {
    MarkArgs {
        reader,
        item: item.clone(),
        mark,
        until: None,
    }
}

fn inbox(agent: Id) -> AgentInboxArgs {
    AgentInboxArgs {
        agent,
        page: None,
        after: None,
    }
}

fn lines(output: &[u8]) -> Lines {
    decode::<ViewPage>(output)
        .groups
        .into_iter()
        .flat_map(|g| g.items)
        .map(|i| (i.key, i.mark))
        .collect()
}

/// An agent with an inbox: one line it has seen, one it has not, and lines it or others do not see.
fn agent_with_an_inbox(v: &mut Vault) -> (LetIn, Lines) {
    let agent = v.agent("Sprout");
    v.grant(
        Holder::person(agent.person),
        Some(roles::MEMBER),
        &[verbs::MARK, verbs::AGENT_INBOX, powers::READ],
        Reach::Vault,
    );
    let owner = v.owner_person().0;
    let seen = add(v, "seen by the agent, done by the Owner", &[]);
    let fresh = add(v, "no mark", &[]);
    let hidden = add(v, "done by the agent", &[]);
    add(v, "not delivered to the agent", &[owner]);
    add(v, "delivered to the agent alone", &[agent.person.0]);
    for (item, state) in [(&seen, Mark::Seen), (&hidden, Mark::Done)] {
        let args = mark(agent.person.0, item, state);
        let answer = v.call_signed(&agent.key, verbs::MARK, &args, place());
        v.done_or_confirmed(answer, &verbs::MARK);
    }
    let answer = v.owner_answer(verbs::MARK, &mark(owner, &seen, Mark::Done), place());
    v.done_or_confirmed(answer, &verbs::MARK);
    (agent, [(seen, Some(Mark::Seen)), (fresh, None)].into())
}

#[test]
fn owner_key_inbox() {
    let kept: Rc<OnceCell<(LetIn, Lines)>> = Rc::default();
    let (made, asked, looked) = (kept.clone(), kept.clone(), kept.clone());
    let proved = Openings::of(declaration(), body())
        .beside(notes::declaration(), notes::body())
        .prepared(move |v| made.set(agent_with_an_inbox(v)).unwrap())
        .ordinary(&[verbs::MARK, powers::READ], place())
        .role(roles::MEMBER)
        .verb(verbs::AGENT_INBOX, words::NOT_YOUR_MARK, move |_, _| {
            plain(&inbox(asked.get().unwrap().0.person.0))
        })
        .open(move |_, _, output| assert_eq!(lines(output), looked.get().unwrap().1))
        .hold();
    let (mut v, caller, base) = (proved.vault, proved.person, proved.base);
    let (agent, expected) = kept.get().unwrap();

    // The opening is given to both: a reader's own inbox spends none of it, and it writes no mark of another.
    let key = setting_key_power(&owner_open_key(verbs::AGENT_INBOX.as_str()).unwrap()).unwrap();
    for who in [caller, *agent] {
        let powers = std::slice::from_ref(&key);
        v.grant(Holder::person(who.person), None, powers, Reach::Vault);
    }
    let mut own = inbox(caller.person.0);
    let answer = v.call_as(&caller.key, verbs::AGENT_INBOX, &own, place());
    let (output, receipt) = done(answer, &verbs::AGENT_INBOX);
    assert_eq!(lines(&output).len(), 3);
    assert_eq!(receipt.under, [base.0]);
    let (seen, _) = expected.iter().find(|(_, mark)| mark.is_some()).unwrap();
    let foreign = mark(agent.person.0, seen, Mark::Done);
    let answer = v.call_as(&caller.key, verbs::MARK, &foreign, place());
    assert_eq!(refused(answer).word, words::NOT_YOUR_MARK);

    // An agent reads another's inbox under the opening too, page by page.
    let mut pages = Lines::new();
    own.page = Some(1);
    loop {
        let answer = v.call_as(&agent.key, verbs::AGENT_INBOX, &own, place());
        let output = done(answer, &verbs::AGENT_INBOX).0;
        assert_eq!(lines(&output).len(), 1);
        pages.extend(lines(&output));
        own.after = decode::<ViewPage>(&output).next;
        if own.after.is_none() {
            break;
        }
    }
    assert_eq!(pages.len(), 3);
    own.page = Some(0);
    let answer = v.call_as(&agent.key, verbs::AGENT_INBOX, &own, place());
    assert_eq!(refused(answer).word, words::PAGE_ZERO);
}

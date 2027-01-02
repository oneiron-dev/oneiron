//! An edit request on a note, from the notes pack's delivery through the inbox to the agent's own seat, and away with
//! the note.

use super::seat::*;
use core_grant::Reach;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::rows::store::RowKey;
use pack_agent_dispatch::forms::{
    AdvanceRequest, AdvanceWake, Advanced, InboxArgs, InboxShown, SeatEnd, SeatEnded, SeatRun,
};
use pack_agent_dispatch::{kinds, note_run_id, verbs, words};
use pack_notes::forms::{
    EditMode, EditRequestAnswerArgs, EditRequestArgs, EditRequestListArgs, EditRequestNamed,
    EditRequestSeen, NoteHead, NoteNamed, RequestState,
};
use pack_notes::verbs as notes;
use proofs_host::{KeyHandle, LetIn, Vault, decode, models::id, refused};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

const INSTRUCTION: &str = "Zephyrine: say it in fewer words";

fn ask(vault: &mut Vault, key: &RowKey, agent: &LetIn, once: &str) -> Id {
    let note = Id::from_stored(&key.key).unwrap();
    let head: NoteHead = vault.owner(notes::HEAD_READ, &NoteNamed { note }, home());
    let args = EditRequestArgs {
        note,
        at: head.version,
        offset: 0,
        len: 7,
        addressed: agent.person.0,
        instruction: INSTRUCTION.into(),
        mode: EditMode::Direct,
        follows: None,
        once_for: once.into(),
    };
    let made: EditRequestNamed = vault.owner(notes::EDIT_REQUEST, &args, home());
    made.request
}

fn settle(vault: &mut Vault, agent: &LetIn, request: Id) {
    let args = EditRequestAnswerArgs {
        request,
        words: "It is short.".into(),
    };
    let _: EditRequestNamed =
        vault.done_by(Some(agent.key), notes::EDIT_REQUEST_ANSWER, &args, home());
}

fn inbox(vault: &mut Vault, who: Option<KeyHandle>, agent: Id) -> InboxShown {
    let args = InboxArgs {
        agent,
        cursor: vec![],
        size: None,
    };
    vault.done_by(who, verbs::INBOX, &args, home())
}

const SEAT: Name = Name::new("seatofnotes");

/// A seat of its own: how each of its next tries ends, and every request it was handed.
#[derive(Clone, Default)]
struct Seat {
    ends: Arc<Mutex<VecDeque<SeatEnd>>>,
    seen: Arc<Mutex<Vec<SeatRun>>>,
}

impl Seat {
    fn vault(&self) -> Vault {
        let mut declared = seat_declaration(SEAT, true, &[]);
        let run = entry(&SEAT, "run");
        let verb = declared.verbs.iter_mut().find(|verb| verb.name == run);
        verb.unwrap().answer_not_kept = true;
        let seat = self.clone();
        let body = probe(&declared, move |call| {
            assert_eq!(call.name, &run);
            let frame: ActInput = decode(call.input);
            seat.seen.lock().unwrap().push(decode(&frame.args));
            Ok(answer(&SeatEnded {
                end: seat.ends.lock().unwrap().pop_front().expect("a next end"),
                undone: vec![],
                streams: vec![],
            }))
        });
        let build = scripted(ScriptedSeat::default(), pack_agent_dispatch::body());
        installed(build.with_pack(declared, body))
    }

    fn tries(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
}

#[test]
fn an_edit_request_advances_its_agents_own_seat_and_is_erased_with_its_note() {
    let seat = Seat::default();
    let mut vault = seat.vault();
    let fields = definition_fields("endpoint", vec![powers::READ], Some(SEAT));
    let definition = save(&mut vault, fields, home());
    let agents = ["worker", "other"].map(|name| {
        let who = vault.let_in_agent(name, Some(home()));
        vault.name_agent(who.person);
        bind(&mut vault, who.person.0, &definition.made, home());
        vault.give(
            Holder::person(who.person),
            None,
            &[verbs::ADVANCE],
            Reach::At(home()),
        );
        who
    });
    let [worker, other] = agents;
    let agent = worker.person.0;
    let key = create_note(&mut vault, "State", "The fox jumps over the dog.", home());
    let note = Id::from_stored(&key.key).unwrap();
    let request = ask(&mut vault, &key, &worker, "one");

    let page = inbox(&mut vault, Some(worker.key), agent);
    let [wake] = page.wakes.as_slice() else {
        panic!("one wake: {page:?}")
    };
    assert_eq!(wake.from, Some(key.clone()));
    // A clock learns the request of a wake from the note's open ones: the delivery's id is made from the request's
    // (host-node, `clock::inbox`), for no read of Memory opens the delivery itself.
    let args = EditRequestListArgs {
        note,
        state: Some(RequestState::Open),
        count: 512,
        after: None,
    };
    let open: Vec<EditRequestSeen> =
        vault.done_by(Some(worker.key), notes::EDIT_REQUEST_LIST, &args, home());
    assert_eq!(open[0].request, request);
    let purpose = Purpose::new("notes.edit_delivery");
    assert_eq!(wake.wake, Id::of(purpose, &[&request.to_stored()]));
    let shown = serde_json::to_string(&page).unwrap();
    assert!(!shown.contains("Zephyrine") && !shown.contains("fox"));
    assert_eq!(inbox(&mut vault, None, agent), page);
    assert!(
        inbox(&mut vault, Some(other.key), other.person.0)
            .wakes
            .is_empty()
    );

    let named = |request, delivery_id, note| AdvanceWake::Note {
        delivery_id,
        request,
        note,
    };
    let good = named(request, wake.wake, note);
    let advance = |vault: &mut Vault, who: &LetIn, wake: &AdvanceWake, expected, place| {
        let ask = AdvanceRequest {
            wake: wake.clone(),
            expected,
            facet_id: None,
        };
        vault.call_as(&who.key, verbs::ADVANCE, &ask, place)
    };
    for wrong in [
        named(id("another"), wake.wake, note),
        named(request, id("another"), note),
        named(request, wake.wake, id("another")),
    ] {
        let end = refused(advance(&mut vault, &worker, &wrong, 0, home()));
        assert_eq!(end.word, words::NOT_WOKEN);
    }
    let end = refused(advance(&mut vault, &other, &good, 0, home()));
    assert_eq!(end.word, words::NOT_WOKEN);
    assert_eq!(seat.tries(), 0);

    let run = note_run_id(&agent, &home(), &wake.wake, &request, &note);
    let park = SeatEnd::Parked {
        after_ms: 0,
        left: vec![1],
    };
    seat.ends.lock().unwrap().extend([park, SeatEnd::Ended]);
    let go = |vault: &mut Vault, expected| -> Advanced {
        let ask = AdvanceRequest {
            wake: good.clone(),
            expected,
            facet_id: None,
        };
        vault.done_by(Some(worker.key), verbs::ADVANCE, &ask, home())
    };
    let first = go(&mut vault, 0);
    assert_eq!((first.run, first.landed), (run, 1));
    let sent = seat.seen.lock().unwrap()[0].clone();
    assert_eq!(sent.line, Some(key.clone()));
    assert_eq!(sent.wakes[0].wake, wake.wake);
    assert_eq!(sent.wakes[0].cause, wake.cause);
    // The run that stands ends after its request was settled; then there is nothing to go on with.
    settle(&mut vault, &worker, request);
    assert_eq!(go(&mut vault, 1).seat.end, SeatEnd::Ended);
    let end = refused(advance(&mut vault, &worker, &good, 2, home()));
    assert_eq!(end.word, words::RUN_ENDED);

    // No run begins on a request that was answered before.
    let late = ask(&mut vault, &key, &worker, "two");
    let page = inbox(&mut vault, Some(worker.key), agent);
    assert_eq!(page.wakes.len(), 2);
    settle(&mut vault, &worker, late);
    let wake = named(late, page.wakes[1].wake, note);
    let end = refused(advance(&mut vault, &worker, &wake, 0, home()));
    assert_eq!(end.word, words::STALE_ATTEMPT);
    assert_eq!(seat.tries(), 2);

    let cursors = |vault: &mut Vault| -> Vec<Vec<u8>> {
        let rows = vault.rows_and_reopen().into_iter();
        rows.filter(|(key, _)| key.table == kinds::CURSOR)
            .map(|(_, row)| row.body.to_vec())
            .collect()
    };
    let kept = cursors(&mut vault);
    assert_eq!(kept.len(), 1);
    assert!(
        ![&b"Zephyrine"[..], b"fox"]
            .iter()
            .any(|word| { kept[0].windows(word.len()).any(|at| at == *word) })
    );
    vault.erase(&key, home());
    assert!(cursors(&mut vault).is_empty());
    assert!(inbox(&mut vault, Some(worker.key), agent).wakes.is_empty());
    let end = refused(advance(&mut vault, &worker, &good, 0, home()));
    assert_eq!(end.word, words::NOT_WOKEN);
}

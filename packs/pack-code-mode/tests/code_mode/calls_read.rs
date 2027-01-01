use super::*;
use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::base::hex;
use core_pack_api::rows::store::{Draft, Row};
use pack_code_mode::call_journal::{CallAnswer as Journalled, JournalEntry};
use pack_code_mode::forms::{CallsRead, CallsSlice};
use pack_code_mode::{call_key, kinds, words};
use proofs_host::holds;
use proofs_host::kit::sha256;
use proofs_host::models::{BodyAlone, Rows, call_of_a_person, stamp};
use std::collections::BTreeMap;

fn whole(run: Id) -> CallsRead {
    CallsRead {
        run,
        from: 0,
        count: u64::MAX,
    }
}

#[test]
fn a_runs_calls_are_read_by_those_the_run_is_shown_to() {
    let (mut vault, _) = scripted();
    vault.never_ask_for_reversible_work();
    let starter = vault.let_in("member-home-0001", Some(home()));
    let imports = [notes::LIST, core_pack::verbs::SWITCH_OFF];
    let calls = program("list\ncall pack.switch_off", &imports);
    let ran: RunAnswer = vault.done_by(Some(starter.key), verbs::EXECUTE, &calls, home());

    let own = Some(starter.key);
    let read: CallsSlice = vault.done_by(own, verbs::CALLS_READ, &whole(ran.run), home());
    let answers: Vec<_> = read.entries.into_iter().map(|call| call.answer).collect();
    let word_of_the_gate = Journalled::GateRefused {
        word: "gate.direct_only".into(),
    };
    assert_eq!(answers, [Journalled::AnswerWithheld, word_of_the_gate]);

    let away = vault.let_in("member-away-0001", Some(elsewhere()));
    let none = vault.let_in("member-none-0001", None);
    let nobodys = Id::of(TEST, &[b"no such run"]);
    for (who, run, place, refused) in [
        (away, ran.run, elsewhere(), words::UNKNOWN_RUN),
        (starter, nobodys, home(), words::UNKNOWN_RUN),
        (none, ran.run, home(), Name::new("grant.missing_power")),
    ] {
        let answer = vault.call_as(&who.key, verbs::CALLS_READ, &whole(run), place);
        assert_eq!(word(answer), refused);
    }
}

#[test]
fn a_read_of_the_calls_holds_no_answer_and_no_digest_of_one() {
    let note = "marsh-heron-4417";
    let (mut vault, script) = scripted();
    let calls = program(&format!("put {note}\nlist"), &[notes::PUT, notes::LIST]);
    let ran: RunAnswer = vault.owner(verbs::EXECUTE, &calls, home());
    let handed = script.handed.lock().expect("the handed answers").clone();
    let listed = handed.last().expect("the answer of the list");
    assert!(holds(listed, note.as_bytes()));

    let answer = vault.owner_answer(verbs::CALLS_READ, &whole(ran.run), home());
    let (read, _) = proofs_host::done(answer, &verbs::CALLS_READ);
    let seen: CallsSlice = proofs_host::decode(&read);
    assert_eq!((seen.total, seen.entries.len()), (2, 2));
    for secret in [listed.as_slice(), note.as_bytes()] {
        assert!(!holds(&read, secret));
        for digest in [hex::encode(&file_hash(secret)), sha256(secret)] {
            assert!(!holds(&read, digest.as_bytes()), "{digest}");
            let digest = hex::decode_vec(&digest).expect("a digest in hex");
            assert!(!holds(&read, &digest), "{digest:?}");
        }
    }
}

#[test]
fn every_stored_answer_is_shown_as_it_is_but_for_an_inline_one() {
    let (mut vault, _) = scripted();
    let calls = program("list", &[notes::LIST]);
    let ran: RunAnswer = vault.owner(verbs::EXECUTE, &calls, home());
    let inline = b"marsh-heron-4417";
    let word = || "notes.not_found".to_owned();
    let mut answers = [
        Journalled::Inline(inline.to_vec()),
        Journalled::Kept {
            handle: "5e".repeat(32),
            len: 900_000,
        },
        Journalled::VerbRefused { word: word() },
        Journalled::GateRefused { word: word() },
        Journalled::Failed { word: word() },
        Journalled::Erased,
        Journalled::NotAtHand { word: word() },
        Journalled::AnswerWithheld,
        Journalled::Held,
    ];
    let mut rows: BTreeMap<_, _> = vault.stored_rows().into_iter().collect();
    for (number, answer) in (0..).zip(&answers) {
        let entry = JournalEntry::record(number, "notes.note.list", 10, 20, answer.clone());
        let (key, entry) = (call_key(ran.run, number), entry.expect("one fact"));
        let row = Draft::in_form(key, kinds::CALL, home(), &entry).expect("plain data");
        let stored = Row::new(row.kind, row.place, stamp("call"), row.body);
        rows.insert(row.key, stored);
    }

    let body = pack_code_mode::body();
    let cx = call_of_a_person(home(), 1, Default::default());
    let alone = BodyAlone::new(&body, cx, Rows(rows), []);
    let read = alone.call(&verbs::CALLS_READ, encode(&whole(ran.run)));
    let read = read.expect("the run is among the rows").output;
    assert!(!holds(&read, inline));
    let seen: CallsSlice = proofs_host::decode(&read);
    let shown: Vec<_> = seen.entries.into_iter().map(|call| call.answer).collect();
    answers[0] = Journalled::AnswerWithheld;
    assert_eq!(shown, answers);
}

#[test]
fn a_journal_is_read_in_the_stretches_its_reader_asks_for() {
    let (mut vault, _) = scripted();
    let calls = "list\nfind heron\nput a heron\nfind heron\nlist";
    let calls = program(calls, &reads_and_write());
    let ran: RunAnswer = vault.owner(verbs::EXECUTE, &calls, home());
    let expected = [notes::LIST, notes::FIND, notes::PUT, notes::FIND, notes::LIST];
    for from in [0, 1, 2, 5, 9, u64::MAX] {
        for count in [0, 1, 2, u64::MAX] {
            let asked = CallsRead { run: ran.run, from, count };
            let page: CallsSlice = vault.owner(verbs::CALLS_READ, &asked, home());
            assert_eq!(page.total, 5);
            let calls = page.entries.iter().map(|e| (e.number, e.verb.as_str()));
            let slice = (0..).zip(expected.iter().map(Name::as_str)).skip(from as usize).take(count as usize);
            assert!(calls.eq(slice), "from {from}, count {count}");
        }
    }
}

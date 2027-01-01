//! The sentences of the pack's gate, one test each, named as the sentence.

use super::*;
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_grant::Reach;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use pack_artifacts::{keys, pointer_key, tables, version_key, words};

const HERON: &str = "the heron stands in the reeds";

/// The threads of an artifact, as the Owner reads them.
fn threads(vault: &mut Vault, artifact: &RowKey) -> Vec<ThreadSeen> {
    vault.owner(verbs::THREADS, &ArtifactAsked { artifact: artifact.clone() }, home())
}

/// The locator of the line that holds exactly `words` at one version, as `artifacts.units` answers it.
fn locator_of(vault: &mut Vault, artifact: &RowKey, version: u64, words: &str) -> Vec<u8> {
    let units: Vec<Unit> = vault.owner(verbs::UNITS, &VersionAsked { artifact: artifact.clone(), version }, home());
    units.into_iter().find(|unit| unit.text.as_deref() == Some(words)).expect("the line is a unit of that version").locator
}

/// Sentence 3, the other half of "a person is offered the places where the exact words stand": a detached thread is
/// put back only at a place it was offered.
#[test]
fn a_detached_thread_is_offered_the_places_where_its_exact_words_stand_and_is_put_back_only_at_one_of_them() {
    let mut vault = vault();
    let (file, first) = uploaded(&mut vault, None, &format!("alpha\n{HERON}\nomega\n"));
    // The line is rewritten, and its exact words stand again inside another line, further down.
    uploaded(&mut vault, Some(first.file), &format!("alpha\na bird was here\nomega\nshe wrote: {HERON}\n"));
    let at_1 = locator_of(&mut vault, &file, 1, HERON);
    let commented: Commented = vault.owner(verbs::COMMENT, &CommentAsked { artifact: file.clone(), on: CommentOn::NewThread { version: 1, locator: at_1 }, text: "keep this line".into() }, home());
    let carried: ThreadCarried = vault.owner(verbs::THREAD_CARRY, &CarryThread { artifact: file.clone(), thread: commented.thread, to: 2, pick: None }, home());
    assert_eq!((carried.anchor, carried.offers), (Anchor::Detached, 1));
    let offered = threads(&mut vault, &file)[0].offers[0].clone();
    let elsewhere = postcard::to_allocvec(&TextSpan { start: 0, end: 5 }).expect("plain data");
    let pick = |pick: Vec<u8>| CarryThread { artifact: file.clone(), thread: commented.thread, to: 2, pick: Some(pick) };
    assert_eq!(word(vault.owner_answer(verbs::THREAD_CARRY, &pick(elsewhere), home())), words::CARRY_REFUSED, "a place that was not offered is refused");
    let put_back: ThreadCarried = vault.owner(verbs::THREAD_CARRY, &pick(offered.clone()), home());
    assert_eq!((put_back.anchor, put_back.version, put_back.moved), (Anchor::Attached, 2, true));
    let [thread] = threads(&mut vault, &file).try_into().expect("one thread");
    assert_eq!((thread.locator, thread.detached_text, thread.offers.len()), (offered, None, 0));
}

/// The rows whose content goes into a publish of a file's version: the version's, the artifact's and the pointer's.
fn rows_of_the_publish(publish: &Publish, file: Id) -> Vec<RowKey> {
    vec![version_key(file, publish.version), publish.artifact.clone(), pointer_key(&publish.artifact, publish.pointer)]
}

fn serve_of(artifact: &RowKey) -> Serve {
    Serve {
        artifact: artifact.clone(),
        pointer: Pointer::Published,
        link: None,
        path: String::new(),
        from: 0,
        len: None,
        encoding: None,
        if_none_match: None,
    }
}

/// The Owner's own publish of one version at the tier of the place's members: by the shipped table it goes with no
/// ask, and where it is held for his own confirm he confirms it.
fn publish_for_the_place(vault: &mut Vault, file: Id, version: u64) {
    let publish = Publish { artifact: file_key(file), version, pointer: Pointer::Published, tier: Some(Tier::PlaceMembers) };
    let published = vault.owner_frame(verbs::PUBLISH, ActInput { binds: rows_of_the_publish(&publish, file), ..frame_of(&publish) }, home());
    vault.done_or_confirmed(published, &verbs::PUBLISH);
}

/// Sentence 6.
#[test]
fn after_a_close_a_reopen_and_a_tick_the_pointer_names_the_same_version_and_a_repoint_that_expects_the_old_value_lands_once() {
    let mut vault = vault();
    let (file, first) = uploaded(&mut vault, None, "first draft");
    uploaded(&mut vault, Some(first.file), "second draft");
    publish_for_the_place(&mut vault, first.file, 1);
    vault.close();
    vault.reopen();
    vault.ticks(2);
    let served: BytesRead = vault.owner(verbs::SERVE, &serve_of(&file), home());
    assert_eq!((served.version, served.bytes.as_slice()), (1, b"first draft".as_slice()), "the pointer names the same version after the reopen");

    let repoint = Repoint { artifact: file.clone(), pointer: Pointer::Published, expected: 1, version: 2 };
    let moved = vault.owner_frame(verbs::REPOINT, ActInput { binds: vec![version_key(first.file, 2), pointer_key(&file, Pointer::Published)], ..frame_of(&repoint) }, home());
    vault.done_or_confirmed(moved, &verbs::REPOINT);
    // A second caller who read the pointer at version 1 and asks for the same move: it does not land again.
    let late = vault.let_in("Late", Some(home()));
    vault.give(Holder::person(late.person), None, &[verbs::REPOINT], Reach::At(home()));
    let again = vault.call(Some(late.key), verbs::REPOINT, ActInput { binds: vec![version_key(first.file, 2), pointer_key(&file, Pointer::Published)], ..frame_of(&repoint) }, home());
    let refused_or_held = match again {
        CallAnswer::Held { held, .. } => {
            vault.answer_the_ask_of(held);
            let (receipts, _) = vault.ticks_and_refusals(8);
            receipts.into_iter().find(|receipt| receipt.verb == verbs::REPOINT && receipt.actor.person_id() == Some(late.person.0)).and_then(|receipt| receipt.word)
        }
        other => Some(word(other)),
    };
    assert_eq!(refused_or_held, Some(words::POINTER_MOVED), "the pointer no longer names the version expected");
    let served: BytesRead = vault.owner(verbs::SERVE, &serve_of(&file), home());
    assert_eq!((served.version, served.bytes.as_slice()), (2, b"second draft".as_slice()));
    let pointers = vault.stored_rows().into_iter().filter(|(key, _)| key.table == tables::POINTER).count();
    assert_eq!(pointers, 1, "one pointer, moved once");
}

/// Sentence 7, the owner-alone half against a name the caller hands in: who a call says it is for is the caller's
/// word. The Gate asks that holder's power too and proves nothing more of it, so the serve reads the proved actor.
#[test]
fn a_member_who_names_the_publisher_as_the_one_the_act_is_for_is_not_served_the_private_pointer() {
    let mut vault = Vault::open_hosted(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    let (file, up) = uploaded(&mut vault, None, "for the publisher alone");
    let private = Publish { artifact: file.clone(), version: 1, pointer: Pointer::Published, tier: Some(Tier::Private) };
    let published = vault.owner_frame(verbs::PUBLISH, ActInput { binds: rows_of_the_publish(&private, up.file), ..frame_of(&private) }, home());
    vault.done_or_confirmed(published, &verbs::PUBLISH);
    let owner = vault.host().gate().first_person().expect("a hosted vault has its first person");
    let ned = vault.let_in_by_account("Ned", Some(home()));
    let account = proofs_host::host_account("Ned");
    assert_eq!(word(vault.signed_in_to(account, ned, verbs::SERVE, &serve_of(&file), home())), words::NOT_PUBLISHED, "a member of the place is not the pointer's owner");

    // The same member, proved as himself, says the act is for the publisher.
    let call = CallId::of(&[b"artifacts gate tests: a serve said to be for the publisher"]);
    let challenge = vault.host().challenge(call);
    let presented = vault.host().gate().vouch_for_sign_in(&challenge, ned, account).expect("the hosted machine keeps its host's key");
    let for_another = CallReq { call, verb: verbs::SERVE, input: frame_of(&serve_of(&file)).encode(), presented, for_whom: Some(Holder::person(owner)), place: home() };
    assert_eq!(word(vault.host().call(for_another)), words::NOT_PUBLISHED, "a name the caller hands in proves no owner");
    assert_eq!(vault.owner::<_, BytesRead>(verbs::SERVE, &serve_of(&file), home()).bytes, b"for the publisher alone", "the proved owner is served");
}

/// A restore carries a thread back by its exact stored address, never by a diff: the span shrank at version 2, and
/// at version 3, which holds version 1's bytes again, the thread stands on the whole line as it did at version 1.
#[test]
fn a_restore_of_an_earlier_versions_bytes_puts_a_thread_back_at_the_exact_address_it_held_there() {
    let mut vault = vault();
    let original = format!("alpha\n{HERON}\nomega\n");
    let (file, first) = uploaded(&mut vault, None, &original);
    uploaded(&mut vault, Some(first.file), "alpha\nthe heron stands\nomega\n");
    let (_, restored) = uploaded(&mut vault, Some(first.file), &original);
    assert_eq!((restored.version, restored.hash), (3, first.hash), "version 3 holds version 1's bytes");
    let at_1 = locator_of(&mut vault, &file, 1, HERON);
    let commented: Commented = vault.owner(verbs::COMMENT, &CommentAsked { artifact: file.clone(), on: CommentOn::NewThread { version: 1, locator: at_1.clone() }, text: "the whole line".into() }, home());
    let carry = |to| CarryThread { artifact: file.clone(), thread: commented.thread, to, pick: None };
    let shrunk: ThreadCarried = vault.owner(verbs::THREAD_CARRY, &carry(2), home());
    assert_eq!((shrunk.anchor, shrunk.moved), (Anchor::Attached, true), "a partial delete shrinks the span");
    let at_2 = threads(&mut vault, &file)[0].locator.clone();
    assert_eq!(at_2, locator_of(&mut vault, &file, 2, "the heron stands"));
    let back: ThreadCarried = vault.owner(verbs::THREAD_CARRY, &carry(3), home());
    assert_eq!((back.anchor, back.version, back.moved), (Anchor::Attached, 3, true));
    assert_eq!(threads(&mut vault, &file)[0].locator, at_1, "the address it held at version 1, not the shrunk span carried by a diff");
}

/// The briefing of a task made for a thread: one line that names the thread, then its comments in order, cut at
/// the Setting `artifacts.briefing.max_bytes`; a thread with no task has none.
#[test]
fn a_threads_briefing_names_the_thread_and_carries_its_comments_in_order_within_the_bound() {
    let mut vault = vault();
    let (file, _) = uploaded(&mut vault, None, &format!("{HERON}\n"));
    let at = locator_of(&mut vault, &file, 1, HERON);
    let first: Commented = vault.owner(verbs::COMMENT, &CommentAsked { artifact: file.clone(), on: CommentOn::NewThread { version: 1, locator: at }, text: "first: is it a heron?".into() }, home());
    let named = ThreadNamed { artifact: file.clone(), thread: first.thread };
    assert_eq!(word(vault.owner_answer(verbs::THREAD_BRIEF, &named, home())), words::FORM_REFUSED, "no task, no briefing");
    let _: Commented = vault.owner(verbs::COMMENT, &CommentAsked { artifact: file.clone(), on: CommentOn::Thread(first.thread), text: "second: an egret, I think".into() }, home());
    let task = Id::of(TEST, &[b"a task the caller made"]);
    let _: Assigned = vault.owner(verbs::THREAD_ASSIGN, &Assign { artifact: file.clone(), thread: first.thread, task: Some(task) }, home());
    let briefing: String = vault.owner(verbs::THREAD_BRIEF, &named, home());
    let (head, comments) = briefing.split_once('\n').expect("a head line, then the thread");
    assert!(head.contains(&first.thread.to_hex()) && head.contains(&task.to_hex()) && head.contains("@1 "), "{head}");
    assert_eq!(comments, "first: is it a heron?\nsecond: an egret, I think");
    proofs_host::done(vault.set(None, keys::BRIEFING_MAX_BYTES, Value::Int(head.len() as i64 + 1 + 5)), &Name::new("setting.set"));
    let cut: String = vault.owner(verbs::THREAD_BRIEF, &named, home());
    assert_eq!(cut, format!("{head}\nfirst"), "the briefing is cut at the bound");
    let _: Commented = vault.owner(verbs::COMMENT_REMOVE, &Commented { artifact: file.clone(), thread: first.thread, comment: first.comment }, home());
    assert_eq!(threads(&mut vault, &file)[0].comments.iter().map(|comment| comment.text.as_str()).collect::<Vec<_>>(), ["second: an egret, I think"], "a removed comment is gone");
}

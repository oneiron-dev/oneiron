//! A copy is a direct answer. Only an answered read leaves an id-only release receipt.

mod support;

use core_gate::core_body::part_a::setting;
use core_gate::core_body::part_b::people::{self, PutOutArgs};
use core_gate::types::{CallId, CallReq, Receipt};
use core_grant::Reach;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::form;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActInput, ReadLogged};
use core_people::acts::PutOutHow;
use pack_keepsake::custody::kept_key;
use pack_keepsake::forms::{CopyReply, CopyTaken, Made, ReadReply, Reply, ReplyState, WhichArgs};
use pack_keepsake::{NO_PARENT_COPY, body, declaration, kinds, verbs, words};
use proofs_host::{Build, Vault, decode, done, host_account, refused};
use support::{decision, gguf_v3, proposal, require_yes};

fn place() -> Place {
    core_vault::log::log_place()
}

fn open() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    vault
}

fn file() -> Vec<u8> {
    gguf_v3(b"whole model\0\xff")
}

fn propose(vault: &mut Vault, parent: Id, state: ReplyState) -> WhichArgs {
    let args = proposal("Snowdrop", vec![parent], file());
    let reply: Reply = vault.owner(verbs::PROPOSE, &args, place());
    assert_eq!(reply.state, state);
    WhichArgs { id: reply.id }
}

fn read(vault: &mut Vault, which: &WhichArgs) -> ReadReply {
    vault.owner(verbs::READ, which, place())
}

fn log_count(vault: &mut Vault) -> usize {
    vault
        .host()
        .gate()
        .store_snapshot()
        .scan(&kinds::COPY_RECORD, &[])
        .len()
}

fn check_log(vault: &mut Vault, which: &WhichArgs, receipt: &Receipt, who: Id) -> CopyTaken {
    let key = RowKey::by_id(kinds::COPY_RECORD, receipt.call.0);
    let row = vault.host().gate().store_snapshot().get(&key).unwrap();
    assert_eq!(row.kind, kinds::COPY_RECORD);
    assert_eq!(row.place, place());
    let logged = ReadLogged {
        verb: receipt.verb.clone(),
        actor: Holder::person(who),
        for_whom: Holder::person(who),
        at: receipt.at,
        asked: postcard::to_allocvec(which).unwrap(),
    };
    assert_eq!(row.body, form::encode(&logged).unwrap());
    CopyTaken {
        who,
        at: receipt.at,
    }
}

fn block_parent_copies(vault: &mut Vault) {
    let change = vault.set(None, NO_PARENT_COPY, Value::Bool(true));
    vault.done_or_confirmed(change, &setting::SET);
}

#[test]
fn parent_and_grantee_receive_whole_pairs_and_only_parent_follows_live_policy() {
    for takes_model in [true, false] {
        let mut vault = open();
        if takes_model {
            let change = vault.set(
                None,
                pack_keepsake::PARENT_ERASE_TAKES_IT,
                Value::Bool(true),
            );
            vault.done_or_confirmed(change, &setting::SET);
        }
        let parent = vault.let_in("Vale", Some(place()));
        let guest = vault.let_in("Finch", None);
        vault.give(
            Holder::person(guest.person),
            None,
            &[powers::READ, verbs::COPY],
            Reach::At(place()),
        );
        let which = propose(&mut vault, parent.person.0, ReplyState::Kept);
        done(
            vault.call_as(
                &parent.key,
                verbs::YES,
                &decision(which.id, "  yes\n"),
                place(),
            ),
            &verbs::YES,
        );
        let mut expected = read(&mut vault, &which);
        let owner = vault.owner_person().0;
        assert_eq!(expected.summary.name.as_deref(), Some("Snowdrop"));
        assert_eq!(expected.summary.made, Some(Made { outside: owner }));
        assert_eq!(expected.keeper, Some(owner));
        assert_eq!(expected.summary.parent_count, 1);
        assert_eq!(
            expected.settings_at_keep.as_ref().unwrap()[&NO_PARENT_COPY],
            Value::Bool(false)
        );
        assert_eq!(expected.words, "  yes\n");
        assert!(expected.copies.is_empty());
        assert_eq!(log_count(&mut vault), 0);

        let (saved, receipt) = done(
            vault.call_as(&parent.key, verbs::PARENT_COPY, &which, place()),
            &verbs::PARENT_COPY,
        );
        expected
            .copies
            .push(check_log(&mut vault, &which, &receipt, parent.person.0));
        let first = CopyReply {
            record: expected.clone(),
            bytes: file(),
        };
        assert_eq!(decode::<CopyReply>(&saved), first);
        assert_eq!(read(&mut vault, &which), expected);

        block_parent_copies(&mut vault);
        let denial = refused(vault.call_as(&parent.key, verbs::PARENT_COPY, &which, place()));
        assert_eq!(denial.word, words::UNAVAILABLE);
        assert!(denial.why.contains(NO_PARENT_COPY.as_str()));
        assert_eq!(read(&mut vault, &which), expected);
        assert_eq!(log_count(&mut vault), 1);

        let (output, receipt) = done(
            vault.call_as(&guest.key, verbs::COPY, &which, place()),
            &verbs::COPY,
        );
        expected
            .copies
            .push(check_log(&mut vault, &which, &receipt, guest.person.0));
        let second: CopyReply = decode(&output);
        assert_eq!(second.record, expected);
        assert_eq!(second.bytes, file());
        assert_eq!(log_count(&mut vault), 2);
        vault.close();
        assert_eq!(
            vault.machine.closed_store().blob_uses(&expected.file.hash),
            1
        );
        vault.reopen();
        assert_eq!(read(&mut vault, &which), expected);

        vault.erase(&RowKey::by_id(TABLE_ENTITY, parent.person.0), place());
        if !takes_model {
            let (output_after, _) = done(
                vault.call_as(&guest.key, verbs::COPY, &which, place()),
                &verbs::COPY,
            );
            let after: CopyReply = decode(&output_after);
            assert_eq!(after.bytes, file());
            assert_eq!(after.record, read(&mut vault, &which));
            assert!(after.record.summary.parents.is_empty());
            assert!(after.record.decisions.is_empty());
            assert_eq!(after.record.summary.parent_count, 1);
            assert_eq!(after.record.summary.name, expected.summary.name);
            assert_eq!(after.record.copies.len(), 3);
            vault.erase(&kept_key(which.id), place());
        }
        vault.close();
        let store = vault.machine.closed_store();
        assert!(store.snapshot().get(&kept_key(which.id)).is_none());
        assert!(store.blob(&expected.file.hash).unwrap().is_none());
        assert_eq!(decode::<CopyReply>(&saved), first);
        assert_eq!(decode::<CopyReply>(&output), second);
    }
}

#[test]
fn bystanders_wrong_place_trailing_args_drafts_and_departure_leave_no_release() {
    let mut vault = open();
    let parent = vault.let_in("Fern", Some(place()));
    let member = vault.let_in("Sage", Some(place()));
    let which = propose(&mut vault, parent.person.0, ReplyState::Kept);
    let elsewhere = Place {
        relationship: Axis::One(member.person.0),
        ..place()
    };
    assert_eq!(
        refused(vault.call_as(&member.key, verbs::PARENT_COPY, &which, place())).word,
        words::NOT_PARENT
    );
    refused(vault.call_as(&member.key, verbs::COPY, &which, place()));
    assert_eq!(
        refused(vault.call_as(&member.key, verbs::PARENT_COPY, &which, elsewhere)).word,
        words::UNAVAILABLE
    );
    vault.give(
        Holder::person(parent.person),
        None,
        &[verbs::COPY],
        Reach::Vault,
    );
    require_yes(&mut vault);
    let draft = propose(&mut vault, parent.person.0, ReplyState::Proposed);
    for verb in [verbs::PARENT_COPY, verbs::COPY] {
        assert_eq!(
            refused(vault.call_as(&parent.key, verb.clone(), &which, elsewhere)).word,
            words::UNAVAILABLE
        );
        assert_eq!(
            refused(vault.call_as(&parent.key, verb.clone(), &decision(which.id, ""), place()))
                .word,
            words::INVALID
        );
        assert_eq!(
            refused(vault.call_as(&parent.key, verb, &draft, place())).word,
            words::UNAVAILABLE
        );
    }
    assert!(read(&mut vault, &draft).copies.is_empty());
    let left = vault.owner_answer(
        people::PUT_OUT,
        &PutOutArgs {
            person: parent.person,
            how: PutOutHow::Remove,
        },
        place(),
    );
    vault.done_or_confirmed(left, &people::PUT_OUT);
    refused(vault.call_as(&parent.key, verbs::PARENT_COPY, &which, place()));
    assert!(read(&mut vault, &which).copies.is_empty());
    assert_eq!(log_count(&mut vault), 0);
}

#[test]
fn live_block_precedes_file_verification_and_a_corrupt_file_never_leaves_a_release() {
    let mut vault = open();
    let owner = vault.owner_person().0;
    let which = propose(&mut vault, owner, ReplyState::Kept);
    let record = read(&mut vault, &which);
    let blob = vault
        .machine
        .data()
        .join("blobs")
        .join(record.file.hash.to_hex());
    let mut sealed = std::fs::read(&blob).unwrap();
    *sealed.last_mut().unwrap() ^= 1;
    std::fs::write(blob, sealed).unwrap();
    for verb in [verbs::PARENT_COPY, verbs::COPY] {
        let denial = refused(vault.owner_answer(verb, &which, place()));
        assert_eq!(denial.word, words::UNAVAILABLE);
        assert!(denial.why.contains("file"));
    }
    block_parent_copies(&mut vault);
    let blocked = refused(vault.owner_answer(verbs::PARENT_COPY, &which, place()));
    assert_eq!(blocked.word, words::UNAVAILABLE);
    assert!(blocked.why.contains(NO_PARENT_COPY.as_str()));
    assert_eq!(read(&mut vault, &which), record);
    assert_eq!(log_count(&mut vault), 0);
}

#[test]
fn simultaneous_releases_include_this_act_in_order_and_reject_proxy_calls() {
    let mut vault = Vault::open_hosted(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    let parent = vault.let_in_by_account("Wren", Some(place()));
    let guest = vault.let_in_by_account("Robin", Some(place()));
    vault.give(
        Holder::person(guest),
        None,
        &[verbs::COPY],
        Reach::At(place()),
    );
    let which = propose(&mut vault, parent.0, ReplyState::Kept);
    let other = propose(&mut vault, parent.0, ReplyState::Kept);
    let mut record = read(&mut vault, &which);
    let frame = ActInput {
        args: postcard::to_allocvec(&which).unwrap(),
        ..ActInput::default()
    };
    // Submit in descending act order at a single recording moment, with a repeated parent.
    let mut calls = [
        CallId::of(&[b"one"]),
        CallId::of(&[b"two"]),
        CallId::of(&[b"three"]),
    ];
    calls.sort_by_key(|call| call.0.to_stored());
    for (call, actor, label, verb) in [
        (calls[2], parent, "Wren", verbs::PARENT_COPY),
        (calls[1], guest, "Robin", verbs::COPY),
        (calls[0], parent, "Wren", verbs::PARENT_COPY),
    ] {
        let challenge = vault.host().challenge(call);
        let presented = vault
            .host()
            .gate()
            .vouch_for_sign_in(&challenge, actor, host_account(label))
            .unwrap();
        let answer = vault.host().call(CallReq {
            call,
            verb: verb.clone(),
            input: frame.encode(),
            presented,
            for_whom: None,
            place: place(),
        });
        let (output, receipt) = done(answer, &verb);
        assert_eq!(receipt.call, call);
        let taken = check_log(&mut vault, &which, &receipt, actor.0);
        record.copies.insert(0, taken);
        assert_eq!(decode::<CopyReply>(&output).record, record);
    }
    assert!(record.copies.iter().all(|c| c.at == record.copies[0].at));
    for (actor, label, verb, other_person) in [
        (parent, "Wren", verbs::PARENT_COPY, guest),
        (guest, "Robin", verbs::COPY, parent),
    ] {
        let call = CallId::of(&[b"proxy", verb.as_str().as_bytes()]);
        let challenge = vault.host().challenge(call);
        let presented = vault
            .host()
            .gate()
            .vouch_for_sign_in(&challenge, actor, host_account(label))
            .unwrap();
        refused(vault.host().call(CallReq {
            call,
            verb,
            input: frame.encode(),
            presented,
            for_whom: Some(Holder::person(other_person)),
            place: place(),
        }));
    }
    vault.reopen();
    assert_eq!(log_count(&mut vault), 3);
    assert_eq!(read(&mut vault, &which), record);
    assert!(read(&mut vault, &other).copies.is_empty());
}

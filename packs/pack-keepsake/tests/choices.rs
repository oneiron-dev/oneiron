//! Decision history, settings at keep, and post-keep authority and custody.

mod support;

use core_gate::core_body::part_a::setting::{self, Slot};
use core_gate::core_body::part_b::people::{self, PutOutArgs};
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_grant::Reach;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActInput, SettingsInForce};
use core_people::acts::PutOutHow;
use pack_keepsake::custody::{draft_key, kept_key};
use pack_keepsake::forms::{
    Decision, ListReply, PlaceArgs, ReadReply, Reply, ReplyState, SummaryState, WhichArgs,
};
use pack_keepsake::{
    NO_PARENT_COPY, PARENT_ERASE_TAKES_IT, PARENTS_YES_REQUIRED, STATED_BYTES, body, declaration,
    kinds, verbs, words,
};
use proofs_host::{Build, Vault, decode, done, host_account, refused, setting_key_power};
use support::{decision, gguf_v3, proposal, require_yes};

fn home() -> Place {
    core_vault::log::log_place()
}

fn open() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    vault
}

fn propose(vault: &mut Vault, parents: Vec<Id>) -> Reply {
    vault.owner(
        verbs::PROPOSE,
        &proposal("Keepsake", parents, gguf_v3(b"choices")),
        home(),
    )
}

fn read(vault: &mut Vault, id: Id) -> ReadReply {
    vault.owner(verbs::READ, &WhichArgs { id }, home())
}

#[test]
fn risky_setting_controls_new_proposals_and_votes_but_does_not_rewrite_history() {
    let mut vault = open();
    let owner = vault.owner_person().0;
    let member = vault.let_in("Morgan", Some(home()));
    vault.give(
        Holder::person(member.person),
        None,
        &[setting::SET],
        Reach::Vault,
    );
    let denied = vault.set_signed(Some(member.key), PARENTS_YES_REQUIRED, Value::Bool(true));
    assert_eq!(refused(denied).word, Name::new("setting.risky_needs_owner"));

    let kept = propose(&mut vault, vec![owner]);
    assert_eq!(kept.state, ReplyState::Kept);
    let snap = vault.host().gate().store_snapshot();
    assert!(snap.get(&draft_key(kept.id)).is_none());
    assert!(snap.get(&kept_key(kept.id)).is_some());
    let initial = read(&mut vault, kept.id);
    let off = Some(SettingsInForce::from([
        (PARENTS_YES_REQUIRED, Value::Bool(false)),
        (NO_PARENT_COPY, Value::Bool(false)),
        (PARENT_ERASE_TAKES_IT, Value::Bool(false)),
        (STATED_BYTES, Value::Int(65_536)),
    ]));
    assert_eq!(initial.settings_at_keep, off);
    assert_eq!(initial.kept_at, Some(initial.proposed_at));
    assert!(initial.decisions.is_empty());
    assert!(initial.agreed.is_empty());
    assert_eq!(initial.words, "");

    require_yes(&mut vault);
    for verb in [verbs::YES, verbs::NO] {
        assert_eq!(
            refused(vault.owner_answer(verb, &decision(kept.id, ""), home())).word,
            words::UNAVAILABLE
        );
    }
    assert_eq!(read(&mut vault, kept.id), initial);
    let pending = propose(&mut vault, vec![owner, member.person.0]);
    assert_eq!(pending.state, ReplyState::Proposed);
    let id = pending.id;
    let first: Reply = vault.owner(verbs::YES, &decision(id, "  outside\n"), home());
    assert_eq!(first.state, ReplyState::Proposed);
    let before = read(&mut vault, id);
    assert_eq!(before.settings_at_keep, None);
    assert_eq!(before.kept_at, None);
    assert_eq!(before.agreed, [owner]);
    assert_eq!(before.words, "  outside\n");
    assert_eq!(before.decisions.len(), 1);

    let slot = Slot {
        key: PARENTS_YES_REQUIRED,
        place: SettingPlace::Vault,
    };
    let clear = vault.owner_answer(setting::CLEAR, &slot, home());
    vault.done_or_confirmed(clear, &setting::CLEAR);
    assert_eq!(read(&mut vault, id), before);
    assert_eq!(
        refused(vault.owner_answer(verbs::YES, &decision(id, "again"), home())).word,
        words::UNAVAILABLE
    );
    let (output, receipt) = done(
        vault.call_as(&member.key, verbs::YES, &decision(id, ""), home()),
        &verbs::YES,
    );
    assert_eq!(
        decode::<Reply>(&output),
        Reply {
            id,
            state: ReplyState::Kept
        }
    );
    let promoted = read(&mut vault, id);
    assert_eq!(promoted.kept_at, Some(receipt.at));
    assert_eq!(promoted.settings_at_keep, off);
    assert_eq!(promoted.agreed, promoted.summary.parents);
    assert_eq!(promoted.words, "");
    assert_eq!(promoted.decisions.len(), 2);
    assert_eq!(promoted.decisions[0], before.decisions[0]);
    assert_eq!(
        promoted.decisions[1],
        Decision {
            parent: member.person.0,
            at: receipt.at,
            yes: true,
            words: String::new()
        }
    );

    let last: Reply = vault.owner(verbs::NO, &decision(id, "not anymore"), home());
    assert_eq!(last.state, ReplyState::Kept);
    let after = read(&mut vault, id);
    assert_eq!(after.kept_at, promoted.kept_at);
    assert_eq!(after.decisions.len(), 3);
    assert_eq!(&after.decisions[..2], &promoted.decisions);
    assert_eq!(after.agreed, [member.person.0]);
    assert_eq!(after.words, "not anymore");

    let power = setting_key_power(&PARENTS_YES_REQUIRED).unwrap();
    vault.give(Holder::person(member.person), None, &[power], Reach::Vault);
    let set = vault.set_signed(Some(member.key), PARENTS_YES_REQUIRED, Value::Bool(true));
    vault.done_or_confirmed(set, &setting::SET);
    vault.reopen();
    assert_eq!(read(&mut vault, id), after);
    assert_eq!(propose(&mut vault, vec![owner]).state, ReplyState::Proposed);
}

#[test]
fn replicas_keep_every_act_and_order_simultaneous_reversals_by_stored_act_id() {
    let mut first = open();
    let owner = first.owner_person().0;
    let parent = first.let_in("Sam", Some(home()));
    // Project rows travel with their source lineage; the vault log has separate carriage rules.
    let place = first.start_project("Workshop", home().world);
    let mut second = first.pair_a_second_machine();
    first.give_a_full_copy(&mut second);
    let kept: Reply = first.owner(
        verbs::PROPOSE,
        &proposal(
            "Travelling",
            vec![parent.person.0, owner],
            gguf_v3(b"choices"),
        ),
        place,
    );
    assert_eq!(kept.state, ReplyState::Kept);
    let id = kept.id;
    first.exchange_with(&mut second);
    let initial: ReadReply = first.owner(verbs::READ, &WhichArgs { id }, place);
    let version = first
        .host()
        .gate()
        .store_snapshot()
        .get(&kept_key(id))
        .unwrap()
        .version();

    // Same clock, distinct acts: submit the later-sorting vote first.
    let mut calls = [CallId::of(&[b"one"]), CallId::of(&[b"two"])];
    calls.sort_by_key(|call| call.0.to_stored());
    let mut expected = Vec::new();
    for (call, verb, words) in [(calls[1], verbs::YES, "  yes\n"), (calls[0], verbs::NO, "")] {
        let input = ActInput {
            args: postcard::to_allocvec(&decision(id, words)).unwrap(),
            ..ActInput::default()
        };
        let answer = first
            .host()
            .call_with_this_machines_key(call, verb.clone(), input.encode(), place)
            .unwrap();
        let (output, receipt) = done(answer, &verb);
        assert_eq!(
            decode::<Reply>(&output),
            Reply {
                id,
                state: ReplyState::Kept
            }
        );
        expected.push((
            receipt.call.0,
            Decision {
                parent: owner,
                at: receipt.at,
                yes: verb == verbs::YES,
                words: words.into(),
            },
        ));
    }
    assert_eq!(expected[0].1.at, expected[1].1.at);

    // The same person answers on both machines before either sees the other's rows.
    for (vault, verb, words) in [
        (&mut first, verbs::YES, "okay"),
        (&mut second, verbs::NO, "  actually, no\n"),
    ] {
        let (output, receipt) = done(
            vault.call_as(&parent.key, verb.clone(), &decision(id, words), place),
            &verb,
        );
        assert_eq!(
            decode::<Reply>(&output),
            Reply {
                id,
                state: ReplyState::Kept
            }
        );
        expected.push((
            receipt.call.0,
            Decision {
                parent: parent.person.0,
                at: receipt.at,
                yes: verb == verbs::YES,
                words: words.into(),
            },
        ));
    }
    first.exchange_with(&mut second);
    expected.sort_by_key(|(act, d)| (d.at, act.to_stored()));
    let ordered: Vec<_> = expected.iter().map(|(_, d)| d.clone()).collect();
    for vault in [&mut first, &mut second] {
        let view = vault.host().gate().store_snapshot();
        assert_eq!(view.get(&kept_key(id)).unwrap().version(), version);
        assert_eq!(view.scan(&kinds::DECISION, &[]).len(), 2 + 4);
        for (act, _) in &expected {
            let mut key = id.to_stored().to_vec();
            key.push(b'/');
            key.extend_from_slice(&act.to_stored());
            let row = view.get(&RowKey::new(kinds::DECISION, key)).unwrap();
            assert_eq!(row.kind, kinds::DECISION);
            assert_eq!(row.place, place);
        }
        let (out, _) = done(
            vault.call_as(&parent.key, verbs::READ, &WhichArgs { id }, place),
            &verbs::READ,
        );
        let read: ReadReply = decode(&out);
        assert_eq!(read.kept_at, initial.kept_at);
        assert_eq!(read.decisions, ordered);
        assert_eq!(read.agreed, [owner]);
        assert_eq!(read.words, "  actually, no\n");
        vault.close();
        let store = vault.machine.closed_store();
        assert_eq!(store.blob_uses(&initial.file.hash), 1);
        assert_eq!(
            store.blob(&initial.file.hash).unwrap(),
            Some(gguf_v3(b"choices"))
        );
    }
}

#[test]
fn kept_votes_require_a_visible_keepsake_a_direct_parent_and_the_exact_form() {
    let mut vault = Vault::open_hosted(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    let one = vault.let_in_by_account("River", Some(home()));
    let two = vault.let_in_by_account("Jules", Some(home()));
    let elsewhere = Place {
        relationship: Axis::One(two.0),
        ..home()
    };
    let id = propose(&mut vault, vec![one.0, two.0]).id;
    let args = decision(id, "answer");
    for verb in [verbs::YES, verbs::NO] {
        assert_eq!(
            refused(vault.owner_answer(verb.clone(), &args, home())).word,
            words::NOT_PARENT
        );
        assert_eq!(
            refused(vault.signed_in(one, verb.clone(), &args, elsewhere)).word,
            words::UNAVAILABLE
        );
        assert_eq!(
            refused(vault.signed_in(one, verb.clone(), &WhichArgs { id }, home())).word,
            words::INVALID
        );
        let mut frame = ActInput {
            args: postcard::to_allocvec(&args).unwrap(),
            ..ActInput::default()
        };
        let call = CallId::of(&[b"proxy", verb.as_str().as_bytes()]);
        let challenge = vault.host().challenge(call);
        let presented = vault
            .host()
            .gate()
            .vouch_for_sign_in(&challenge, one, host_account("River"))
            .unwrap();
        let answer = vault.host().call(CallReq {
            call,
            verb: verb.clone(),
            input: frame.encode(),
            presented,
            for_whom: Some(Holder::person(two)),
            place: home(),
        });
        assert!(matches!(answer, CallAnswer::Refused { .. }));
        frame.args.push(0);
        assert_eq!(
            refused(vault.call_signed_in(one, verb, frame, home())).word,
            words::INVALID
        );
    }
    assert!(read(&mut vault, id).decisions.is_empty());
    let list: ListReply = vault.owner(verbs::LIST, &PlaceArgs::default(), home());
    assert_eq!(list.items.len(), 1);
    assert_eq!(list.items[0].state, SummaryState::Kept);
}

#[test]
fn departure_does_not_close_votes_and_parent_erase_takes_other_parents_parts_too() {
    for takes_model in [true, false] {
        let mut vault = open();
        if takes_model {
            let set = vault.set(None, PARENT_ERASE_TAKES_IT, Value::Bool(true));
            vault.done_or_confirmed(set, &setting::SET);
        }
        let one = vault.let_in("Parker", Some(home()));
        let two = vault.let_in("Val", Some(home()));
        let id = propose(&mut vault, vec![one.person.0, two.person.0]).id;
        let initial = read(&mut vault, id);
        done(
            vault.call_as(&one.key, verbs::YES, &decision(id, "yes"), home()),
            &verbs::YES,
        );
        let left = vault.owner_answer(
            people::PUT_OUT,
            &PutOutArgs {
                person: one.person,
                how: PutOutHow::Remove,
            },
            home(),
        );
        vault.done_or_confirmed(left, &people::PUT_OUT);
        assert!(matches!(
            vault.call_as(&one.key, verbs::NO, &decision(id, ""), home()),
            CallAnswer::Refused { .. }
        ));
        done(
            vault.call_as(&two.key, verbs::NO, &decision(id, "no"), home()),
            &verbs::NO,
        );
        let after = read(&mut vault, id);
        assert_eq!(after.decisions.len(), 2);
        assert_eq!(after.agreed, [one.person.0]);
        assert_eq!(after.words, "no");
        assert_eq!(after.kept_at, initial.kept_at);
        let off = Name::new("pack.switch_off");
        done(
            vault.owner_answer(off.clone(), &pack_keepsake::PACK, home()),
            &off,
        );
        vault.erase(&RowKey::by_id(TABLE_ENTITY, one.person.0), home());
        vault.close();
        let store = vault.machine.closed_store();
        if takes_model {
            assert!(store.snapshot().get(&kept_key(id)).is_none());
            assert!(store.snapshot().scan(&kinds::DECISION, &[]).is_empty());
            assert_eq!(store.blob_uses(&initial.file.hash), 0);
            assert!(store.blob(&initial.file.hash).unwrap().is_none());
        } else {
            assert!(store.snapshot().get(&kept_key(id)).is_some());
            assert_eq!(store.snapshot().scan(&kinds::DECISION, &[]).len(), 3);
            assert_eq!(store.blob_uses(&initial.file.hash), 1);
            assert_eq!(
                store.blob(&initial.file.hash).unwrap(),
                Some(gguf_v3(b"choices"))
            );
            drop(store);
            vault.reopen();
            let on = Name::new("pack.switch_on");
            done(
                vault.owner_answer(on.clone(), &pack_keepsake::PACK, home()),
                &on,
            );
            let surviving = read(&mut vault, id);
            assert_eq!(surviving.summary.parents, [two.person.0]);
            assert_eq!(surviving.summary.parent_count, 2);
            assert_eq!(surviving.decisions, after.decisions[1..]);
            assert_eq!(surviving.words, "no");
            assert!(surviving.agreed.is_empty());
        }
    }
}

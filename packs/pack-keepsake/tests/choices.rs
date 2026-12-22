//! Decision history, settings at keep, and post-keep authority and custody.

mod support;

use core_gate::types::{CallAnswer, CallId, CallReq};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::scope::{Axis, Place};
use pack_keepsake::forms::{ListReply, PlaceArgs, ReadReply, Reply, SummaryState, WhichArgs};
use pack_keepsake::{body, declaration, verbs, words};
use proofs_host::{Build, Vault, host_account, refused};
use support::{decision, gguf_v3, proposal};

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

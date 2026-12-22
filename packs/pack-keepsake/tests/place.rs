//! The `Member` role preset holds `keepsake.read`, `keepsake.talk` and `keepsake.propose`. By that
//! role alone either of two members keeps a model of both: at once, or by each parent's own yes
//! where the vault asks for one. `keepsake.copy`, `keepsake.archive`, `keepsake.restore` and
//! `keepsake.delete` stay out of it.

use core_gate::core_body::part_a::scope::{self, Nothing};
use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_grant::words::MISSING_POWER;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Place};
use pack_keepsake::forms::{
    ListReply, PlaceArgs, ReadReply, Reply, ReplyState, SummaryState, WhichArgs,
};
use pack_keepsake::{PARENTS_YES_REQUIRED, body, declaration, verbs, words};
use proofs_host::{Build, LetIn, Vault, decode, done};
use serde::Serialize;

mod support;
use support::{decision, gguf_v3, proposal, require_yes};

fn test_id(label: &str) -> Id {
    Id::of(Purpose::new("keepsake.place_test"), &[label.as_bytes()])
}

fn world_id() -> Id {
    core_vault::log::log_place().world
}

fn home() -> Place {
    Place::whole_world(world_id())
}

fn room_place() -> Place {
    Place {
        relationship: Axis::One(test_id("dedicated-room")),
        ..home()
    }
}

fn refusal_of(answer: CallAnswer) -> Refusal {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal,
        other => panic!("expected refusal, got {other:?}"),
    }
}

fn scope_move(vault: &mut Vault, at: Place, verb: Name, args: &impl Serialize) -> CallAnswer {
    let input = ActInput {
        place: Some(at),
        args: postcard::to_allocvec(args).expect("scope args"),
        ..ActInput::default()
    };
    vault.owner_frame(verb, input, at)
}

fn open_vault() -> (Vault, Place, Place, Id) {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    require_yes(&mut vault);

    let project = vault.start_project("Studio", world_id());
    let room_at = room_place();
    let made = scope_move(&mut vault, room_at, scope::MAKE_ROOM, &Nothing);
    let room_id: Id = decode(&done(made, &scope::MAKE_ROOM).0);
    (vault, project, room_at, room_id)
}

/// The pack in a vault where every setting and every mode of asking is at its default.
fn open_at_defaults() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

/// Two agents, and an agent with a person. The `Member` role at home, with no power by name, is the
/// one Grant each of them holds. Naming this machine for the agents gives them no power: it says that
/// they run here, and on any other machine what an agent writes waits for a yes.
fn pairs(vault: &mut Vault) -> [[LetIn; 2]; 2] {
    let [agent, other] = ["Linnet", "Robin"].map(|label| {
        let agent = vault.let_in_agent(label, Some(home()));
        vault.name_agent(agent.person);
        agent
    });
    let person = vault.let_in("Wren", Some(home()));
    [[agent, other], [agent, person]]
}

/// The two as a record names them: in the order of their ids.
fn parents(pair: [LetIn; 2]) -> Vec<Id> {
    let mut parents = pair.map(|parent| parent.person.0).to_vec();
    parents.sort_by_key(Id::to_stored);
    parents
}

/// `who` proposes a model of both of `pair`.
fn propose(vault: &mut Vault, who: &LetIn, pair: [LetIn; 2], name: &str) -> Reply {
    let args = proposal(name, parents(pair), gguf_v3(name.as_bytes()));
    vault.done_by(Some(who.key), verbs::PROPOSE, &args, home())
}

#[test]
fn by_the_member_role_alone_either_of_two_keeps_a_model_of_both() {
    let mut vault = open_at_defaults();
    for pair in pairs(&mut vault) {
        for who in pair {
            let Reply { id, state } = propose(&mut vault, &who, pair, "Snowdrop");
            assert_eq!(state, ReplyState::Kept);
            let which = WhichArgs { id };
            let kept: ReadReply = vault.done_by(Some(who.key), verbs::READ, &which, home());
            assert_eq!(kept.summary.parents, parents(pair));
            assert_eq!(kept.keeper, Some(who.person.0));
            let settings = kept.settings_at_keep.unwrap();
            assert_eq!(settings[&PARENTS_YES_REQUIRED], Value::Bool(false));
        }
    }
}

#[test]
fn with_parents_yes_required_the_same_call_waits_for_each_parents_own_yes() {
    let mut vault = open_at_defaults();
    let pairs = pairs(&mut vault);
    require_yes(&mut vault);
    for pair in pairs {
        let [one, two] = pair;
        // Whichever parent answers first, the one who proposed or the other.
        for [first, last] in [[one, two], [two, one]] {
            let draft = propose(&mut vault, &one, pair, "Snowdrop");
            assert_eq!(draft.state, ReplyState::Proposed);
            let yes = decision(draft.id, "yes");
            let agreed: Reply = vault.done_by(Some(first.key), verbs::YES, &yes, home());
            assert_eq!(agreed.state, ReplyState::Proposed);
            // The Owner cannot answer for a parent, nor can the first parent answer twice.
            let by_owner = vault.owner_answer(verbs::YES, &yes, home());
            assert_eq!(refusal_of(by_owner).word, words::NOT_PARENT);
            let again = vault.call_as(&first.key, verbs::YES, &yes, home());
            assert_eq!(refusal_of(again).word, words::UNAVAILABLE);
            let kept: Reply = vault.done_by(Some(last.key), verbs::YES, &yes, home());
            assert_eq!(kept.state, ReplyState::Kept);
        }
    }
}

#[test]
fn a_second_model_of_the_same_two_parents_is_kept_beside_the_first() {
    let mut vault = open_at_defaults();
    for pair in pairs(&mut vault) {
        let [one, two] = pair;
        let mut kept = ["First", "Second"].map(|name| {
            let reply = propose(&mut vault, &one, pair, name);
            assert_eq!(reply.state, ReplyState::Kept);
            reply.id
        });
        kept.sort();
        let all = PlaceArgs::default();
        let list: ListReply = vault.done_by(Some(two.key), verbs::LIST, &all, home());
        let of_both = list
            .items
            .iter()
            .filter(|item| item.parents == parents(pair) && item.state == SummaryState::Kept);
        assert_eq!(of_both.map(|item| item.id).collect::<Vec<_>>(), kept);
    }
}

#[test]
fn the_member_role_alone_opens_no_copy_archive_restore_or_delete() {
    let mut vault = open_at_defaults();
    let [[one, keeper], [_, two]] = pairs(&mut vault);
    // Its keeper is a member who is no parent of it.
    let Reply { id, .. } = propose(&mut vault, &keeper, [one, two], "Snowdrop");
    let which = WhichArgs { id };
    let before: ReadReply = vault.owner(verbs::READ, &which, home());
    let by_name = [verbs::COPY, verbs::ARCHIVE, verbs::RESTORE, verbs::DELETE];
    for verb in &by_name {
        for who in [keeper, one, two] {
            let answer = vault.call_as(&who.key, verb.clone(), &which, home());
            assert_eq!(refusal_of(answer).word, MISSING_POWER, "{verb}");
        }
    }
    let as_parent = vault.call_as(&keeper.key, verbs::PARENT_COPY, &which, home());
    assert_eq!(refusal_of(as_parent).word, words::NOT_PARENT);
    let after: ReadReply = vault.owner(verbs::READ, &which, home());
    assert_eq!(after, before);

    // The Grant that names each verb is all that was missing.
    for verb in by_name {
        let holder = Holder::person(keeper.person);
        vault.give(holder, None, &[verb.clone()], Reach::At(home()));
        let answer = vault.call_as(&keeper.key, verb.clone(), &which, home());
        vault.done_or_confirmed(answer, &verb);
    }
}

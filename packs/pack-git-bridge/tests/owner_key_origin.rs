//! Where a repository's origin stands is the Owner's to move (`git.owner_open.origin.move`); a push names the origin it was
//! made for, and one that deletes or rewinds a branch is another verb.

use core_gate::types::CallAnswer;
use core_gate::words::OPENING_REQUIRED;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::{Holder, Reach, owner_open_key, powers};
use core_pack_api::rows::scope::Place;
use pack_code_history::forms::{Kept, RegisterArgs, RepositoryNamed};
use pack_git_bridge::forms::*;
use pack_git_bridge::{body, declaration, verbs, words};
use proofs_host::openings::{Openings, at};
use proofs_host::{Build, Vault, decode, refused};

fn id(label: &str) -> Id {
    Id::of(Purpose::new("git.origin.test"), &[label.as_bytes()])
}

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn repository(v: &mut Vault, name: &str) -> Id {
    let register = RegisterArgs {
        name: name.into(),
        kept: Kept::InVault,
        came_from: String::new(),
    };
    let verb = pack_code_history::verbs::REPO_REGISTER;
    v.owner_at::<_, RepositoryNamed>(verb, &register, home())
        .repository
}

fn origin(v: &mut Vault, repository: Id) -> Option<OriginRow> {
    v.owner_at::<_, RefsSeen>(verbs::REFS, &RefsArgs { repository }, home())
        .origin
}

fn to(repository: Id, machine: &str) -> OriginMoveArgs {
    OriginMoveArgs {
        repository,
        machine: id(machine),
    }
}

#[test]
fn owner_key_origin() {
    Openings::of(declaration(), body())
        .beside(pack_code_history::declaration(), pack_code_history::body())
        .ordinary(&[verbs::REFS, powers::READ], home())
        .verb(verbs::ORIGIN_MOVE, OPENING_REQUIRED, |v, n| {
            let repository = repository(v, &format!("repo-{n}"));
            // every second one has an origin already
            if n % 2 == 0 {
                let _: OriginMoved =
                    v.owner_at(verbs::ORIGIN_MOVE, &to(repository, "first"), home());
            }
            at(home(), &to(repository, "next"))
        })
        .nested_word(words::NOT_THE_OWNER)
        .open(|v, frame, output| {
            let OriginMoved { number } = decode(output);
            let OriginMoveArgs {
                repository,
                machine,
            } = decode(&frame.args);
            let moved = OriginRow {
                repository,
                machine,
                number,
            };
            assert_eq!(origin(v, repository), Some(moved));
            let again: OriginMoved =
                v.owner_at(verbs::ORIGIN_MOVE, &to(repository, "again"), home());
            assert_eq!(again.number, number + 1);
        })
        .hold();
}

#[test]
fn opening_signal_origin() {
    let mut v = Vault::open(
        Build::default()
            .with_pack(pack_code_history::declaration(), pack_code_history::body())
            .with_pack(declaration(), body()),
    );
    v.install(&pack_code_history::declaration());
    v.install(&declaration());
    v.never_ask_for_reversible_work();
    let repository = repository(&mut v, "primary");
    let _: OriginMoved = v.owner_at(verbs::ORIGIN_MOVE, &to(repository, "first"), home());
    let person = v.let_in("Mina", None);
    let own = [
        verbs::ORIGIN_MOVE,
        verbs::PUSH,
        verbs::PUSH_FORCE,
        verbs::REFS,
        powers::READ,
    ];
    v.give(Holder::person(person.person), None, &own, Reach::Vault);

    // Closed, an absent repository and one elsewhere enter Check-in identically without disclosing existence.
    let elsewhere = Place::whole_world(id("elsewhere"));
    let move_held = |v: &mut Vault, repository, place| {
        let asked = to(repository, "next");
        let core_gate::CallAnswer::Held { held, .. } =
            v.call_at(Some(person), verbs::ORIGIN_MOVE, &asked, place)
        else {
            panic!("expected Held when git.power.origin.move is absent");
        };
        let snap = v.host().gate().store.snapshot();
        let (row, _) = core_gate::call::read_held(&snap, &held).unwrap();
        let ask = v
            .open_asks()
            .into_iter()
            .find(|a| a.ask == row.ask)
            .expect("open ask for held git.origin.move");
        assert_eq!(
            ask.opening.as_ref().map(|o| &o.key),
            Some(&core_pack_api::act_power_name(verbs::ORIGIN_MOVE.as_str()).unwrap())
        );
        v.deny_power_ask(row.ask);
        v.tick_after(86_400_001);
        v.ticks(4);
    };
    move_held(&mut v, repository, home());
    move_held(&mut v, id("absent"), home());
    move_held(&mut v, repository, elsewhere);
    v.grant(
        Holder::person(person.person),
        None,
        &[core_pack_api::act_power_name(verbs::ORIGIN_MOVE.as_str()).unwrap()],
        Reach::Vault,
    );
    let mut move_refused = |v: &mut Vault, repository, place| {
        let asked = to(repository, "next");
        refused(v.call_at(Some(person), verbs::ORIGIN_MOVE, &asked, place))
    };
    assert_eq!(
        move_refused(&mut v, id("absent"), home()).word,
        words::NOT_THERE
    );
    assert_eq!(
        move_refused(&mut v, repository, elsewhere).word,
        words::NOT_THERE
    );

    // a push: (the origin it names, the branch's old and new commit) and its refusal
    let oid = |n: u8| Some(format!("{n:02x}").repeat(20));
    let push = |expect_origin, name: &str, old, new| PushArgs {
        repository,
        expect_origin,
        moves: vec![RefUpdate {
            name: name.into(),
            old_oid: old,
            new_oid: new,
        }],
    };
    let delete = push(1, "refs/heads/main", oid(1), None);
    for (args, word) in [
        (
            push(0, "refs/heads/next", None, oid(1)),
            words::NOT_ORIGIN_HERE,
        ),
        (push(1, "refs/heads/next", None, oid(1)), words::REF_REFUSED),
        (
            push(1, "refs/heads/main", oid(1), oid(2)),
            words::NEEDS_PUSH_FORCE,
        ),
        (delete.clone(), words::NEEDS_PUSH_FORCE),
    ] {
        let refusal = refused(v.call_at(Some(person), verbs::PUSH, &args, home()));
        assert_eq!(refusal.word, word, "{args:?}");
        let tells_the_number = refusal.why.chars().any(|c| c.is_ascii_digit());
        assert!(word != words::NOT_ORIGIN_HERE || !tells_the_number);
    }
    // the Owner needs no other verb for it, and a person's own forced push waits for him
    let owners = v.call_at(None, verbs::PUSH, &delete, home());
    assert_eq!(refused(owners).word, words::REF_MOVED);
    let forced = v.call_at(Some(person), verbs::PUSH_FORCE, &delete, home());
    assert!(matches!(forced, CallAnswer::Held { .. }));
    let (refusal, _) = v.settled(forced).unwrap_err();
    assert_eq!(refusal.word, words::REF_MOVED);
}

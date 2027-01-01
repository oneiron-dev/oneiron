use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_checkin::{
    Author::{self, *}, ChangeVerdict::{self, *}, Changer, Mode::{self, *}, ModeRow, RoleDefaults,
    RowChange::{self, *}, Subject, Whom, classes, effects, judge_row_change, mode_row_id,
    read_mode_rows, shipped_role_defaults, words, write_row,
};
use core_decls::grant::roles;
use core_grant::Reach;
use core_people::{PersonId, PersonKind};
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{Change, Stamp};
use core_store::Store;

const TEST_PURPOSE: Purpose = Purpose::new("test.checkin.power_not_writer_kind");

fn project() -> Place {
    Place {
        project: Axis::One(Id::of(TEST_PURPOSE, &[b"p1"])),
        ..Place::whole_world(Id::of(TEST_PURPOSE, &[b"world"]))
    }
}

fn person(label: &str) -> PersonId {
    PersonId::of(&[label.as_bytes()])
}

fn member(name: &str) -> Changer {
    Changer {
        person: person(name),
        kind: PersonKind::Human,
        is_owner: false,
        loosens_guard: false,
        policy_holder: false,
        parent_of: vec![],
    }
}

fn mode_row(about: Subject, at: Reach, whom: Whom, mode: Mode, author: Author) -> ModeRow {
    ModeRow { id: mode_row_id(&about, &at, &whom, &author), about, at, whom, mode, author }
}

fn send(whom: Whom, mode: Mode, author: Author) -> ModeRow {
    mode_row(Subject::Class(classes::OUTBOUND_SEND), Reach::Vault, whom, mode, author)
}

fn both(
    human: &Changer, defaults: &RoleDefaults, change: &RowChange, replaced: Option<&ModeRow>,
) -> ChangeVerdict {
    let agent = Changer { kind: PersonKind::Agent, ..human.clone() };
    let verdict = judge_row_change(change, replaced, human, defaults);
    assert_eq!(
        verdict, judge_row_change(change, replaced, &agent, defaults),
        "{change:?} replacing {replaced:?} by {human:?}",
    );
    assert!(!matches!(&verdict, Asks(r) | Refused(r) if r.word == words::AGENT_LOOSENING_ASKS));
    verdict
}

#[test]
fn member_lacking_power_gets_identical_verdicts_for_human_and_agent() {
    let defaults = shipped_role_defaults();
    let by = member("member");
    let old = send(Whom::Role(roles::MEMBER), AlwaysAsk, PolicyHolder(person("existing-policy-holder")));
    let own = send(Whom::Person(by.person), AlwaysAsk, Itself(by.person));
    let put = Put(own.clone());
    assert_eq!(both(&by, &defaults, &put, None), Lands);
    let loose = ModeRow { mode: NeverAsk, ..own.clone() };
    for (change, before) in [(Clear(old.id), &old), (Put(loose), &own)] {
        let verdict = both(&by, &defaults, &change, Some(before));
        assert!(matches!(verdict, Asks(r) if r.word == words::LOOSENING_OWN_ROW));
    }
    let policy = send(Whom::Role(roles::MEMBER), NeverAsk, PolicyHolder(by.person));
    let verdict = both(&by, &defaults, &Put(policy), None);
    assert!(matches!(verdict, Refused(r) if r.word == words::NOT_A_POLICY_HOLDER));

    let (store, mut write) = Store::open_in_memory();
    let place = project();
    let stamp = Stamp { who: by.person.0, when: Moment(1), basis: own.id.0, machine: place.world };
    for (change, expected) in [(put, vec![own.clone()]), (Clear(own.id), vec![])] {
        let batch = write_row(&store.snapshot(), &change, place).unwrap();
        write.apply(Change::from_batch(batch, &stamp)).unwrap();
        assert_eq!(read_mode_rows(&store.snapshot()).rows, expected);
    }
}

#[test]
fn policy_holder_lands_loosening_and_clear_for_human_and_agent_alike() {
    let defaults = shipped_role_defaults();
    let by = Changer { policy_holder: true, ..member("holder") };
    let judge = |change: RowChange, old: Option<&ModeRow>| both(&by, &defaults, &change, old);
    let policy = |mode| send(Whom::Role(roles::MEMBER), mode, PolicyHolder(by.person));
    for mode in [NeverAsk, AlwaysAsk] {
        assert_eq!(judge(Put(policy(mode)), None), Lands);
    }
    assert_eq!(judge(Put(policy(AskWhenUnsure)), Some(&policy(AlwaysAsk))), Lands);
    let prior = person("prior-holder");
    for author in [PolicyHolder(prior), Itself(prior), Parent(prior), StopAsking(prior)] {
        let old = send(Whom::Person(prior), AlwaysAsk, author);
        assert_eq!(judge(Clear(old.id), Some(&old)), Lands, "{author:?}");
    }
    let erase = mode_row(
        Subject::Effect(effects::ERASE), Reach::Vault, Whom::Everyone, NeverAsk, PolicyHolder(by.person),
    );
    assert!(matches!(judge(Put(erase), None), Refused(r) if r.word == words::FLOOR_NOT_LOOSENED));
}

#[test]
fn loosens_guard_alone_authorizes_only_single_place_owner_loosening_and_clears() {
    let defaults = shipped_role_defaults();
    let (owner, child) = (person("owner"), person("child"));
    let by = Changer { loosens_guard: true, parent_of: vec![child], ..member("loosener") };
    let judge = |change: RowChange, old: Option<&ModeRow>| both(&by, &defaults, &change, old);
    let clear = |r: &ModeRow| judge(Clear(r.id), Some(r));
    let at = Reach::At(project());
    let erase = Subject::Effect(effects::ERASE);
    let loosen = |at, who, mode| mode_row(erase.clone(), at, Whom::Everyone, mode, OwnerLoosening(who));
    let own = loosen(at, by.person, AskWhenUnsure);
    assert_eq!(judge(Put(own.clone()), None), Lands);
    assert_eq!(clear(&own), Lands);
    assert_eq!(clear(&loosen(at, owner, NeverAsk)), Lands);
    let whole = judge(Put(loosen(Reach::Vault, by.person, AskWhenUnsure)), None);
    assert!(matches!(whole, Refused(r) if r.word == words::NEVER_THE_VAULT));

    for reach in [Reach::Vault, at] {
        for (about, mode) in [(Subject::Class(classes::OUTBOUND_SEND), NeverAsk), (erase.clone(), AlwaysAsk)] {
            let policy = mode_row(about, reach, Whom::Everyone, mode, PolicyHolder(by.person));
            let denial = judge(Put(policy), None);
            assert!(matches!(denial, Refused(r) if r.word == words::NOT_A_POLICY_HOLDER));
        }
    }
    let tight = |author| send(Whom::Person(child), AlwaysAsk, author);
    for author in [PolicyHolder(owner), Parent(by.person), Itself(person("other")), StopAsking(owner)] {
        assert!(matches!(clear(&tight(author)), Asks(r) if r.word == words::LOOSENING_OWN_ROW));
    }
    let before = tight(Parent(by.person));
    let loose = judge(Put(ModeRow { mode: NeverAsk, ..before.clone() }), Some(&before));
    assert!(matches!(loose, Asks(r) if r.word == words::LOOSENING_OWN_ROW));
}

fn permissions(actor: PersonId, child: PersonId) -> Vec<Changer> {
    let mut cases = Vec::new();
    for is_owner in [false, true] {
        for loosens_guard in [false, true] {
            for policy_holder in [false, true] {
                for parent_of in [vec![], vec![child]] {
                    cases.push(Changer {
                        person: actor, kind: PersonKind::Human, is_owner, loosens_guard, policy_holder, parent_of,
                    });
                }
            }
        }
    }
    cases
}

#[test]
fn judge_row_change_verdict_is_invariant_under_person_kind() {
    let defaults = shipped_role_defaults();
    let (actor, other, child) = (person("actor"), person("other"), person("child"));
    let changers = permissions(actor, child);
    let invariant = |change: RowChange, before: Option<&ModeRow>| {
        for human in &changers {
            both(human, &defaults, &change, before);
        }
    };
    let project = project();
    let subjects = [
        Subject::Class(classes::OUTBOUND_SEND), Subject::Class(classes::REVERSIBLE_WORK),
        Subject::Effect(effects::ERASE), Subject::Effect(effects::WORLD_WIDENING),
        Subject::Effect(Name::new("custom.unguarded")),
    ];
    let authors = [
        OwnerLoosening(actor), OwnerLoosening(other), PolicyHolder(actor), PolicyHolder(other),
        Itself(actor), Itself(other), Parent(actor), Parent(other), StopAsking(actor), StopAsking(other),
    ];
    let sentinel = send(Whom::Person(other), AlwaysAsk, PolicyHolder(other));
    invariant(Clear(sentinel.id), None);
    for author in authors {
        let old = send(Whom::Person(child), AlwaysAsk, author);
        invariant(Clear(old.id), Some(&old));
    }
    let check_put = |strict: ModeRow| {
        let loose = ModeRow { mode: NeverAsk, ..strict.clone() };
        for mode in [NeverAsk, AskWhenUnsure, AlwaysAsk] {
            for before in [None, Some(&strict), Some(&loose), Some(&sentinel)] {
                invariant(Put(ModeRow { mode, ..strict.clone() }), before);
            }
        }
    };
    let targets = [Whom::Everyone, Whom::Role(roles::MEMBER), Whom::Person(actor), Whom::Person(child)];
    for about in subjects {
        for at in [Reach::Vault, Reach::At(project)] {
            for whom in &targets {
                for author in authors {
                    check_put(mode_row(about.clone(), at, whom.clone(), AlwaysAsk, author));
                }
            }
        }
    }
}

//! On two machines: the erase of a person that ARRIVES from another
//! machine takes Check-in's rows of that person on this machine too (CK23), in the commit that takes the erase in.
//! Check-in's sudo row stays on the machine that judged the login: no other machine's erase reaches it otherwise.

use super::tests::{fixture, raw, write};
use super::*;
use core_grant::Reach;
use core_memory::{erase_begin, purge};
use core_people::PersonId;
use core_rows::scope::Moment;

fn person_key(person: PersonId) -> core_rows::store::RowKey {
    core_rows::store::RowKey::by_id(core_rows::memory::TABLE_ENTITY, person.0)
}

// Loss: the erased person's machine-local sudo row stands, so they stay signed in as sudo there.
#[test]
fn an_erased_persons_sudo_row_on_another_machine_goes_when_the_erase_arrives() {
    let mut f = fixture(true, Reach::Vault);
    let person = f.o.first;
    super::tests::sync(&mut f.a, &mut f.b, 40);
    assert!(
        raw(&f.b, &person_key(person)).is_some(),
        "B holds the person's row"
    );
    let opened = core_checkin::open_sudo(
        &f.b.store.snapshot(),
        person,
        core_checkin::ProofKind::FreshLogin,
        core_people::proof::Strength::HostWord,
        Some(Moment(41)),
        Moment(41),
        log::log_place(),
    )
    .expect("a fresh login opens the mode");
    write(&mut f.b, &f.o, "sudo", opened, 41);
    assert!(core_checkin::read_sudo(&f.b.store.snapshot(), person).is_some());
    let (_, first) = erase_begin(&f.a.store.snapshot(), &f.o.writes(50), &person_key(person))
        .expect("the erase begins");
    write(&mut f.a, &f.o, "erase", first, 50);
    let second =
        purge(&f.a.store.snapshot(), &f.o.writes(51), &person_key(person)).expect("the purge");
    write(&mut f.a, &f.o, "purge", second, 51);
    super::tests::sync(&mut f.a, &mut f.b, 60);
    assert!(
        raw(&f.b, &person_key(person)).is_none(),
        "the person's row is erased on B"
    );
    assert_eq!(
        core_checkin::read_sudo(&f.b.store.snapshot(), person),
        None,
        "the erased person's sudo row on B goes with the erase that arrived"
    );
}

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

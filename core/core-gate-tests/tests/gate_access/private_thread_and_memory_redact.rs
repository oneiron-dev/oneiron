#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_base::fingerprint::Id;
use core_decls::grant::powers;
use core_gate::Gate;
use core_gate::core_body::part_a::scope::{
    ADD_TO_THREAD, History, MAKE_ROOM, Nothing, START_THREAD, ThreadAdd,
};
use core_gate::open::vault_place;
use core_gate::view::run_sight::RunSight;
use core_gate::view::{BodyOf, NarrowedView};
use core_memory::{EntityBody, EntityId, KIND_CONTACT, entity_draft, read_row_by_one_reader};
use core_rows::readers::Readers;
use core_rows::scope::{Axis, Place};
use core_rows::store::{Batch, View};
use laboratory::*;

#[test]
fn two_private_threads_at_same_place_do_not_leak_sights_across_threads() {
    let mut lab = Lab::rooted();
    lab.people_move_without_an_ask();
    let maker = lab.let_in("Hana", &[powers::READ, powers::WORK]);
    let guest = lab.let_in("Mina", &[powers::READ]);
    let place = |name| Place {
        relationship: Axis::One(id(name)),
        ..vault_place()
    };
    let room: Id = decode(&done(lab.call_at(&maker, MAKE_ROOM, &Nothing, place("room"))).0);
    let shared = place("shared");
    let a: Id = decode(&done(lab.call_at(&maker, START_THREAD, &room, shared)).0);
    let b: Id = decode(&done(lab.call_at(&maker, START_THREAD, &room, shared)).0);
    assert_ne!(a, b);
    let add = |thread| ThreadAdd {
        thread,
        who: guest.person.0,
        history: History::FromNow,
    };
    done(lab.call_at(&maker, ADD_TO_THREAD, &add(a), shared));
    let launch = lab.gate.read_state(at(lab.clock));
    let frozen = Gate::freeze_run_reader(&launch, &guest.holder(), launch.folded.role_value());
    let scope = frozen.value_over(&[shared.world].into());
    let held = |name, thread| {
        entity_draft(
            EntityId(id(name)),
            shared,
            &EntityBody::new(KIND_CONTACT, name),
        )
        .with_readers(Some(Readers::roster(thread)))
    };
    let first = held("first", a);
    let second = held("second", b);
    let (ka, kb) = (first.key.clone(), second.key.clone());
    lab.plant(Batch::new().put(first).put(second));
    let rows = lab.rows();
    assert!(read_row_by_one_reader(&rows, &scope, &ka).is_some());
    assert!(read_row_by_one_reader(&rows, &scope, &kb).is_none());

    // Live membership now admits both rows. Only the launch ceiling still excludes B.
    done(lab.call_at(&maker, ADD_TO_THREAD, &add(b), shared));
    let live = lab.gate.read_state(at(lab.clock));
    assert!(read_row_by_one_reader(&live.snapshot, &scope, &kb).is_some());
    let run = NarrowedView::new(&live, BodyOf::Core, frozen.as_reader(), vec![]).with_run_sight(
        RunSight {
            places: None,
            frozen_readers: vec![frozen],
            incarnation: id("launch"),
            case_sources: None,
        },
    );
    assert!(run.run_sight_admits_row(&ka, &rows.get(&ka).unwrap()));
    assert!(!run.run_sight_admits_row(&kb, &rows.get(&kb).unwrap()));
}

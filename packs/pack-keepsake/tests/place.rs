//! Exact-place isolation (vault home, project place, dedicated room place), Member Grant vs room
//! roster enforcement, Member preset scope (`keepsake.read`, not `keepsake.propose`), withheld
//! standing parent reads, the archive selector at each place, room history across an archive and
//! a restore, and Home hook pattern non-interference tests for `pack-keepsake`.

use core_gate::core_body::part_a::scope::{self, Nothing};
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Axis, Place};
use pack_keepsake::{body, declaration};
use proofs_host::{Build, Vault, decode, done};
use serde::Serialize;

mod support;
use support::require_yes;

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

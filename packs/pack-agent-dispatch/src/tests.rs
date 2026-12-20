//! Unit tests for `pack-agent-dispatch`: declaration validity, form walking, body pin agreement,
//! wire form compatibility, and child id determinism.

use crate::forms::*;
use crate::{PACK, body, child_id, declaration, forms, ports, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{Callers, CompiledBody, FormNames, PlaceFrom};

#[test]
fn declaration_validates_and_matches_body_pin() {
    let decl = declaration();
    assert_eq!(decl.name, PACK);
    assert!(core_pack::validate(&decl).is_ok());
    assert_eq!(decl.pin(), body().pin());
    assert_eq!(decl.content_hash(), declaration().content_hash());

    let spawn = decl
        .verbs
        .iter()
        .find(|v| v.name == verbs::SPAWN)
        .expect("dispatch.spawn declared");
    assert!(spawn.is_write());
    assert_eq!(spawn.place, PlaceFrom::Call);
    assert_eq!(spawn.callers, Callers::HoldersOfPower);

    let step = decl
        .verbs
        .iter()
        .find(|v| v.name == verbs::STEP)
        .expect("dispatch.step declared");
    assert!(step.is_write());
    assert_eq!(step.callers, Callers::CoreOnly);

    let seat_port = decl
        .ports_offered
        .iter()
        .find(|p| p.name == ports::SEAT)
        .expect("dispatch.seat offered");
    assert!(seat_port.operation(&ports::SEAT_DESCRIBE).is_some());
    assert!(seat_port.operation(&ports::SEAT_RUN).is_some());
    assert!(seat_port.operation(&ports::SEAT_NOTE).is_some());

    // Requests only its own work entry power and the `agentdef` / `memory.read` setup powers —
    // never `memory.write` or any power over the targets a child forwards.
    let expected_powers: std::collections::BTreeSet<Name> = [
        verbs::STEP,
        crate::outside::AGENTDEF_GET,
        crate::outside::AGENTDEF_SEAT_OF,
        core_pack_api::decls::grant::powers::READ,
    ]
    .into_iter()
    .collect();
    assert_eq!(decl.grant_asked.powers, expected_powers);
    assert!(
        !decl
            .grant_asked
            .powers
            .contains(&core_pack_api::decls::grant::powers::WORK)
    );
}

#[test]
fn every_form_the_declaration_names_is_walked_once() {
    let mut walked = FormNames::default();
    forms(&mut walked);
    let against = walked.against(&declaration());
    assert!(against.is_ok(), "{against:?}");
}

#[test]
fn wire_forms_match_agent_loop_seat_bytes() {
    let p = Purpose::new("dispatch.tests");
    let asker = Id::of(p, &[b"asker"]);
    let child = child_id(&asker, &Id::of(p, &[b"key"]));
    let agent = Id::of(p, &[b"agent"]);
    let def = Id::of(p, &[b"def"]);
    let place = Place::whole_world(Id::of(p, &[b"world"]));
    let prompt = RowKey::by_id(Name::new("memory.record"), Id::of(p, &[b"prompt"]));

    let ours = SeatRun {
        run: RunRef::Child { asker, child },
        id: child,
        agent,
        landed: 2,
        wakes: Vec::new(),
        line: None,
        recipe: None,
        wrap_at: None,
        child: Some(ChildStart {
            definition: def,
            version: 1,
            need: Name::new("dispatch.test_need"),
            prompt: prompt.clone(),
            narrowing: Some(Narrowing {
                verbs: vec![Name::new("notes.create")],
                places: vec![place],
            }),
            parent: Some(Id::of(p, &[b"parent"])),
        }),
        left: Some(b"state".to_vec()),
    };
    let bytes = postcard::to_allocvec(&ours).expect("encodes");
    let loop_run: pack_agent_loop::forms::SeatRun =
        postcard::from_bytes(&bytes).expect("decodes as pack_agent_loop::forms::SeatRun");
    assert_eq!(loop_run.id, child);
    assert_eq!(loop_run.agent, agent);
    assert_eq!(loop_run.landed, 2);
    assert_eq!(loop_run.left.as_deref(), Some(b"state".as_slice()));

    let loop_ended = pack_agent_loop::forms::SeatEnded {
        end: pack_agent_loop::forms::SeatEnd::Parked {
            after_ms: 0,
            left: b"next".to_vec(),
        },
        undone: Vec::new(),
        streams: Vec::new(),
    };
    let ended_bytes = postcard::to_allocvec(&loop_ended).expect("encodes");
    let decoded: SeatEnded = postcard::from_bytes(&ended_bytes).expect("decodes as SeatEnded");
    assert_eq!(
        decoded.end,
        SeatEnd::Parked {
            after_ms: 0,
            left: b"next".to_vec(),
        }
    );
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.1.0 14889d5cb2d3d93d638cbbcd1f760b2a16f5d26f179bea421b97b90cb13abc18",
    );
}

#[rustfmt::skip]
#[path = "../../declaration_pin.rs"]
mod declaration_pin;

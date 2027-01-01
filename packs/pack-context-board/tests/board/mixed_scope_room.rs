//! Every member of a room must be able to see each pin shown in its board.

use crate::set_up::{home, note, step, vault};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::readers::Readers;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use pack_context_board::forms::{Frame, Part, RoomPin, RoomPinPutArgs};
use pack_context_board::verbs::{FRAME_BUILD, FRAME_PEEK, ROOM_PIN_PUT};

fn handle(row: &RowKey) -> String {
    let purpose = Purpose::new("board.row.handle");
    Id::of(purpose, &[row.table.as_str().as_bytes(), &row.key]).short()
}

#[test]
fn building_and_peeking_hide_restricted_rooms_even_within_the_same_project() {
    enum Hidden {
        OutsideProject,
        RestrictedReaders,
    }
    for scope in [Hidden::OutsideProject, Hidden::RestrictedReaders] {
        let mut v = vault(&[]);
        let project = v.start_project("Oneiron App", home().world);
        let agent = v.let_in_agent("lead_a", Some(home()));
        let person = v.let_in("ada", Some(home()));
        let local = v.let_in_agent("helper_a", Some(project));
        let room = v.make_room(project, &[agent.person, person.person, local.person]);
        let shown = note(&mut v, "the project's gate stays shut", project);
        let pin = RoomPinPutArgs {
            room,
            row: shown.clone(),
            reason: "goats".into(),
        };
        let _: RoomPin = v.owner(ROOM_PIN_PUT, &pin, project);

        let others = match scope {
            Hidden::OutsideProject => vec![
                (home(), "heron", "zinnias"),
                (
                    v.start_project("Second Lab", home().world),
                    "bittern",
                    "alders",
                ),
            ],
            Hidden::RestrictedReaders => {
                let sub = Place {
                    facet: Axis::One(person.person.0),
                    ..project
                };
                vec![(sub, "restricted room two", "velvet")]
            }
        };
        let mut absent = vec![];
        for (at, secret, reason) in others {
            let hidden = v.make_room(at, &[agent.person, person.person]);
            let row = note(&mut v, secret, at);
            let (target, where_pinned) = match scope {
                Hidden::OutsideProject => (room, project),
                Hidden::RestrictedReaders => (hidden, at),
            };
            absent.extend([
                secret.to_owned(),
                reason.to_owned(),
                handle(&row),
                hidden.short(),
            ]);
            let pin = RoomPinPutArgs {
                room: target,
                row,
                reason: reason.into(),
            };
            let _: RoomPin = v.owner(ROOM_PIN_PUT, &pin, where_pinned);
            if matches!(scope, Hidden::RestrictedReaders) {
                let key = RowKey::by_id(Name::new("scope.room"), hidden);
                let owner = v.owner_person();
                v.hold_rows(
                    &[key],
                    Readers::named([owner.0, agent.person.0, person.person.0]),
                );
            }
        }
        for (who, verb, label) in [
            (agent.key, FRAME_PEEK, "agent peeks"),
            (person.key, FRAME_PEEK, "person peeks"),
            (person.key, FRAME_BUILD, "person builds"),
        ] {
            let args = step(label, Part::State, None);
            let frame: Frame = v.done_by(Some(who), verb.clone(), &args, project);
            assert_eq!(frame.frame.is_some(), verb == FRAME_BUILD);
            assert!(!frame.none);
            let pins = frame.sections.iter().find(|s| s.key == "pins").unwrap();
            assert_eq!((pins.total, pins.lines.len()), (1, 1));
            assert_eq!(pins.lines[0].row.as_ref(), Some(&shown));
            let text = format!("{frame:?}");
            for secret in &absent {
                assert!(!text.contains(secret), "{label} leaked {secret}: {text}");
            }
        }
    }
}

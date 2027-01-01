//! Read fixtures that vary the place, participant list and turn's stored band.
use crate::history::{child_room, replies_args, span_args, thread_args};
use crate::laboratory::*;
use core_pack_api::decls::grant::Reach;
use pack_talk::forms::*;
use pack_talk::kept_forms::{turn_body, turn_row_key};
use pack_talk::{kinds, powers, verbs};

pub fn room_projection(room: Id) -> ReadRoomInput {
    ReadRoomInput {
        room,
        after: None,
        rows: None,
        order: None,
        limit: None,
        exchange: false,
        speech_only: false,
        roots_only: false,
    }
}

pub fn thread_tip(room: Id, root: Id) -> TurnPlacing {
    TurnPlacing {
        thread: Some(root),
        ..placing(room, None)
    }
}

pub fn models_args(room: Id, thread: Option<Id>, after: Option<Id>) -> ReadTurnModelsArgs {
    ReadTurnModelsArgs {
        room,
        thread,
        after,
    }
}

pub fn sub_reads(room: Id, turn: Id, through: Id) -> [(Name, Vec<u8>); 4] {
    let span = span_args(room, turn, through);
    let models = models_args(room, Some(turn), None);
    [
        (verbs::READ_THREAD, raw(&thread_args(room, turn))),
        (verbs::READ_REPLIES, raw(&replies_args(room, turn))),
        (verbs::READ_SPAN, raw(&span)),
        (verbs::READ_TURN_MODELS, raw(&models)),
    ]
}

/// Grant both people access at home, including sibling private thread places.
pub fn room_with_two_members() -> (Lab, LetIn, LetIn) {
    let (mut lab, [a, b]) = child_room("the room", ["member-a", "member-b"]);
    let talks = &[powers::POST, powers::READ];
    for who in [a, b] {
        lab.grant(who, talks, Reach::At(world("home")));
    }
    (lab, a, b)
}

impl Lab {
    /// The row of a finished turn that follows `after`, at `place` and in a band no post writes, for [`Lab::plant`].
    pub fn turn_row(
        &self,
        turn: Id,
        author: Id,
        after: &Posted,
        to: &[Id],
        place: Place,
        band: u8,
    ) -> Draft {
        let row = Turn {
            addressed_to: to.to_vec(),
            ..self.turn_after(author, after)
        };
        let body = turn_body(&row, String::new(), band).unwrap();
        Draft::in_form(turn_row_key(self.room.id, turn), kinds::TURN, place, &body).unwrap()
    }
}

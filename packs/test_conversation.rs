#![cfg(test)]
//! Roomless turns through the Gate's create-once keeper port. Quoted authors and actual callers can differ.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::conversation::*;
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey};
use core_pack_api::{ActInput, Answer, CompiledBody, Declaration};
use proofs_host::{LetIn, Vault, calling_pack, decode, models::encode, openings::overlaid};
use serde::{Deserialize, Serialize};

pub use calling_pack::CALL as POST;

#[derive(Serialize, Deserialize)]
pub struct Turn {
    pub id: TurnId,
    pub session: u8,
    pub session_kept: Vec<u8>,
    pub author: Option<Id>,
    pub follows: Option<TurnId>,
    pub text: String,
    pub message: Option<String>,
    pub level: u8,
}

#[derive(Serialize, Deserialize)]
enum Write {
    Start(Turn),
    Append {
        turn: TurnId,
        level: u8,
        order: u32,
        text: String,
    },
}

#[derive(Serialize, Deserialize)]
pub struct Posted {
    pub turn: RowKey,
    pub message: Option<RowKey>,
}

impl Turn {
    pub fn new(label: &str, text: &str) -> Self {
        Self {
            id: TurnId::of(&[label.as_bytes()]),
            session: 0,
            session_kept: vec![],
            author: None,
            follows: None,
            text: text.into(),
            message: None,
            level: level::PRIVATE,
        }
    }

    pub fn post(self, vault: &mut Vault, who: Option<LetIn>, place: Place) -> Posted {
        vault.done_by(who.map(|w| w.key), POST, &Write::Start(self), place)
    }
}

pub fn append(
    vault: &mut Vault,
    place: Place,
    turn: TurnId,
    level: u8,
    order: u32,
    text: &str,
) -> RowKey {
    let post: Posted = vault.owner(
        POST,
        &Write::Append {
            turn,
            level,
            order,
            text: text.into(),
        },
        place,
    );
    post.message.unwrap()
}

fn create(batch: Batch, draft: Draft) -> Batch {
    batch.expect(draft.key.clone(), Expected::Absent).put(draft)
}

pub fn keeper() -> (Declaration, impl CompiledBody) {
    let (mut d, body) = calling_pack::calling_any([]);
    d.ports_filled.push(PORT_CONVERSATION_KEEPER);
    let keeper = overlaid(&d, body, |_, _, cx, view, input, _| {
        let frame: ActInput = decode(input);
        let (place, at) = (cx.place, cx.at);
        let conversation = ConversationId::of(&[b"roomless"]);
        let mut batch = Batch::new();
        let (turn, level, message) = match decode::<Write>(&frame.args) {
            Write::Start(turn) => {
                let level = turn.level;
                let session = SessionId::of(&[&[turn.session]]);
                let root = conversation_key(conversation);
                if view.get(&root).is_none() {
                    let thread = ConversationBody {
                        person: cx.actor.id,
                        at,
                        level,
                        within: None,
                        kept: vec![],
                    };
                    batch = create(
                        batch,
                        Draft::in_form(root, TABLE_CONVERSATION, place, &thread).unwrap(),
                    );
                }
                let start = session_key(conversation, session);
                if view.get(&start).is_none() {
                    let opened = SessionBody {
                        conversation,
                        at,
                        anchor: None,
                        seated: None,
                        level,
                        kept: turn.session_kept,
                    };
                    batch = create(
                        batch,
                        Draft::in_form(start, TABLE_SESSION, place, &opened).unwrap(),
                    );
                }
                let body = TurnBody {
                    conversation,
                    session,
                    author: turn.author.unwrap_or(cx.actor.id),
                    at,
                    follows: turn.follows,
                    thread: None,
                    text: turn.text,
                    level,
                    kept: vec![],
                };
                let key = turn_key(conversation, turn.id);
                batch = create(
                    batch,
                    Draft::in_form(key, TABLE_TURN, place, &body).unwrap(),
                );
                (turn.id, level, turn.message.map(|text| (0, text)))
            }
            Write::Append {
                turn,
                level,
                order,
                text,
            } => (turn, level, Some((order, text))),
        };
        let message = if let Some((order, text)) = message {
            let body = MessageBody {
                conversation,
                turn,
                order,
                text,
                level,
                kept: vec![],
            };
            let id = MessageId::of(&[&turn.0.to_stored(), &order.to_be_bytes()]);
            let key = message_key(conversation, turn, id);
            batch = create(
                batch,
                Draft::in_form(key.clone(), TABLE_MESSAGE, place, &body).unwrap(),
            );
            Some(key)
        } else {
            None
        };
        let output = encode(&Posted {
            turn: turn_key(conversation, turn),
            message,
        });
        Some(Ok(Answer {
            batch,
            output,
            ..Answer::default()
        }))
    });
    (d, keeper)
}

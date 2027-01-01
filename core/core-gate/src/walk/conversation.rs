use core_base::fingerprint::Id;
use core_rows::conversation::{
    ConversationBody, ConversationId, MessageBody, MessageId, SessionBody, SessionId,
    TABLE_CONVERSATION, TABLE_MESSAGE, TABLE_SESSION, TABLE_TURN, TurnBody, TurnId, Within,
    conversation_key, message_key, session_key, turn_key,
};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, Expected};

#[derive(Clone, Copy)]
pub(crate) struct Session {
    pub(crate) conv: ConversationId,
    pub(crate) session: SessionId,
    pub(crate) author: Id,
    pub(crate) place: Place,
    pub(crate) at: Moment,
    pub(crate) level: u8,
}

impl Session {
    pub(crate) fn conversation(self, within: Option<Within>) -> Draft {
        let body = ConversationBody {
            person: self.author,
            at: self.at,
            level: self.level,
            within,
            kept: vec![],
        };
        Draft::in_form(
            conversation_key(self.conv),
            TABLE_CONVERSATION,
            self.place,
            &body,
        )
        .unwrap()
    }

    pub(crate) fn session(self) -> Draft {
        let body = SessionBody {
            conversation: self.conv,
            at: self.at,
            anchor: None,
            seated: None,
            level: self.level,
            kept: vec![],
        };
        Draft::in_form(
            session_key(self.conv, self.session),
            TABLE_SESSION,
            self.place,
            &body,
        )
        .unwrap()
    }

    pub(crate) fn turn(
        self,
        turn: TurnId,
        text: &str,
        follows: Option<TurnId>,
        thread: Option<TurnId>,
    ) -> Draft {
        let body = TurnBody {
            conversation: self.conv,
            session: self.session,
            author: self.author,
            at: self.at,
            follows,
            thread,
            text: text.into(),
            level: self.level,
            kept: vec![],
        };
        Draft::in_form(turn_key(self.conv, turn), TABLE_TURN, self.place, &body).unwrap()
    }

    pub(crate) fn message(self, turn: TurnId, text: &str) -> Draft {
        let key = message_key(self.conv, turn, MessageId::of(&[b"m"]));
        let body = MessageBody {
            conversation: self.conv,
            turn,
            order: 0,
            text: text.into(),
            level: self.level,
            kept: vec![],
        };
        Draft::in_form(key, TABLE_MESSAGE, self.place, &body).unwrap()
    }
}

pub(crate) fn insert(drafts: impl IntoIterator<Item = Draft>) -> Batch {
    drafts.into_iter().fold(Batch::new(), |batch, draft| {
        batch.expect(draft.key.clone(), Expected::Absent).put(draft)
    })
}
